package org.signalguilds.signal_guilds

import android.content.Context
import android.util.Base64
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import org.signal.ringrtc.AudioConfig
import org.signal.ringrtc.CallException
import org.signal.ringrtc.CallId
import org.signal.ringrtc.CallLinkRootKey
import org.signal.ringrtc.CallLinkState
import org.signal.ringrtc.CallManager
import org.signal.ringrtc.CallSummary
import org.signal.ringrtc.CameraControl
import org.signal.ringrtc.GroupCall
import org.signal.ringrtc.HttpHeader
import org.signal.ringrtc.NetworkRoute
import org.signal.ringrtc.Remote
import org.signal.ringrtc.VideoConfig
import org.webrtc.CapturerObserver
import org.webrtc.EglBase
import org.webrtc.PeerConnection
import org.webrtc.VideoFrame
import org.webrtc.VideoSink
import java.net.URL
import java.time.Instant
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import javax.net.ssl.HttpsURLConnection

/**
 * One RingRTC CallManager (Signal's own calling library, as Signal's app
 * uses it), signalled in the bridge's JSON (mobile/rust/guild-ffi/src/calls.rs):
 *
 *  - What RingRTC wants sent comes out of [Out.send]:
 *    `{"type":"send","peer","to_device"?,"call"?,"signal":{...}}` (answer it
 *    with [sent]), `{"type":"send_group","group","recipients":[aci],"signal"}`
 *    and `{"type":"need_auth","group"}` (answer with [groupAuth]).
 *  - Incoming call messages (the bridge's `call_signal` events, with
 *    `keys` from `call_keys` for offers and answers, and `relays` from
 *    `call_relays` for offers) go in through [received].
 *  - What happens comes out of [Out.event] in the bridge's `call` event shape,
 *    so the app shows RingRTC's calls and the demo's the same way: phase,
 *    group, group_people, reactions, raised_hands, muted_by, speaking (who's
 *    talking, from audio levels) and group_ring (as the iOS RtcEngine.swift).
 *
 * Audio only for now. Every CallManager call runs on one thread.
 *
 * An accept that comes before RingRTC rings (LOCAL_RINGING) is held until
 * then: RingRTC drops an earlier one.
 *
 * Call links (Signal's https://signal.link/call/#key=…) as Signal-Android
 * uses them: [readLink], [createLink] and [joinLink], with the credentials
 * the bridge makes (`call_link_auth`, `call_link_create_auth`). A link's
 * call goes by its room id (b64) in the `group` events, as in the bridge.
 */
class RtcEngine(
    context: Context,
    /** Our ACI. */
    private val self: String,
    private val out: Out,
    /** Relay-only (Signal's default): the other side never learns our IP. */
    private val hideIp: Boolean = true,
    /** Where video goes and comes from (Video.kt; none: voice only). */
    private val video: Video = Video.NONE,
    /** Stands in for the call server (the self-test's; null: Signal's, over HTTPS). */
    private val server: Server? = null,
    /** Hears a 1:1 call's sound levels, ours and theirs (the self-test). */
    private val levels: ((captured: Int, received: Int) -> Unit)? = null,
) {
    fun interface Server {
        /** The answer's status and body. */
        fun ask(method: String, url: String, body: ByteArray?): Pair<Int, ByteArray>
    }

    interface Out {
        fun event(e: JSONObject)
        fun send(s: JSONObject)
    }

    /**
     * Our video into calls ([camera]: RingRTC's way in) and others' out
     * ([sink] by source: "peer", "demux:<n>").
     */
    interface Video {
        val camera: CameraControl
        fun sink(source: String): VideoSink
        /** A call ended: its video source is gone. */
        fun callEnded() {}

        companion object {
            val NONE = object : Video {
                override val camera: CameraControl = NoCamera
                override fun sink(source: String): VideoSink = NoVideo
            }
        }
    }

    private val app = context.applicationContext
    private val rtc = Executors.newSingleThreadScheduledExecutor { Thread(it, "sg-ringrtc") }
    private val http = Executors.newCachedThreadPool()
    private var manager: CallManager? = null

    /** The 1:1 call now. */
    private class Direct(val peer: String, val outgoing: Boolean, val device: Int) {
        var id: CallId? = null
        var relays: JSONArray? = null
        var video = false

        /** We answered it. */
        var accepted = false

        /** It connected; our microphone's sound was seen going out (logged once). */
        var connected = false
        var heardMic = false

        /** Placed or answered (core's DirectLive::ours): else it only rings us, and gives way to a call we start. */
        val ours get() = outgoing || accepted || connected
    }

    private var direct: Direct? = null

    /** A call accepted before it rang: accepted when it does. */
    private var acceptWhenRinging: String? = null
    private val rang = HashSet<String>()

    /** Relays sent along with offers, until RingRTC starts the call. */
    private val offerRelays = HashMap<String, JSONArray>()

    private class Group(val id: String, val call: GroupCall, val link: Boolean = false, val admin: Boolean = false) {
        var auth: JSONObject? = null
        var phase = ""
        var leaving = false

        /** Who each device in the call is (its demux id). */
        val demux = HashMap<Long, String>()

        /** Each device's video track we show (by demux id). */
        val tracks = HashMap<Long, org.webrtc.VideoTrack>()

        /** Who was last loud when (by ACI, elapsed ms), and who counts as talking now. */
        val loudAt = HashMap<String, Long>()
        var speaking = emptySet<String>()
        var speakCheck = 0
    }

    private var group: Group? = null
    private var muted = false

    /**
     * Deafened: nothing of the call plays, through our RingRTC's Deafen
     * (third_party/ringrtc/SIGCORD-PATCH.md), as on desktop. Kept, as
     * [muted] is, through a call's setup, since RingRTC makes the call a
     * moment after we ask, and given to the call once it's there: only
     * [begin] starts them afresh.
     */
    private var deafened = false

    /** We send video (our camera or, [screenShare], our screen). */
    private var sending = false
    private var screenShare = false

    fun start() = rtc.execute {
        try {
            initialize(app)
            val m = CallManager.createCallManager(observer, eglBase(), audioConfig()) ?: throw IllegalStateException("no CallManager")
            m.setSelfUuid(UUID.fromString(self))
            manager = m
        } catch (e: Throwable) {
            DebugLog.e(TAG, "RingRTC didn't start", e)
        }
    }

    val started: Boolean get() = manager != null

    fun close() = rtc.execute {
        try {
            manager?.close()
        } catch (e: Exception) {
            DebugLog.w(TAG, "close", e)
        }
        manager = null
        rtc.shutdown()
    }

    // ------------------------------------------------------------ 1:1 calls

    /** Call [peer] (voice). [device] is our device id. */
    fun place(peer: String, device: Int, relays: JSONArray?) = rtc.execute {
        val m = manager ?: return@execute phase(peer, "0", "rejected", reason = "NotStarted")
        if (direct?.ours == true || group != null) return@execute phase(peer, "0", "rejected", reason = "AlreadyInCall")
        giveWay()
        direct = Direct(peer, true, device).also { it.relays = relays }
        guard { m.call(Peer(peer), CallManager.CallMediaType.AUDIO_CALL, device) }
    }

    /**
     * The call only ringing us gives way to one of ours. Core sends its
     * busy if it has heard of the call (it rang); otherwise we do, as in
     * onStartCall. Never the group call's or placed call's end: RingRTC's
     * word that this one ended no longer finds it in [direct].
     */
    private fun giveWay() {
        val d = direct?.takeIf { !it.ours } ?: return
        direct = null
        video.callEnded()
        val id = d.id ?: return
        if (idString(id) !in rang) sendBusy(Peer(d.peer), id)
        guard { manager?.drop(id) }
    }

    /** Let go of a call core has turned away busy, telling them nothing. */
    fun drop(call: String) = rtc.execute {
        val id = idOf(call)
        val d = direct?.takeIf { it.id == id }
        if (d?.ours == true) return@execute
        if (d != null) {
            direct = null
            video.callEnded()
        }
        guard { manager?.drop(id) }
    }

    fun accept(call: String) = rtc.execute {
        direct?.takeIf { it.id == idOf(call) }?.accepted = true
        if (call !in rang) {
            acceptWhenRinging = call
            return@execute
        }
        guard { manager?.acceptCall(idOf(call)) }
    }

    /** Hang up or decline the 1:1 call, or leave the group call. */
    fun hangup() = rtc.execute {
        if (group != null) return@execute leave()
        guard { manager?.hangup() }
    }

    /** A reaction (an emoji) in the group call. */
    fun react(value: String) = rtc.execute {
        group?.let { g -> guard { g.call.react(value) } }
    }

    /**
     * The app starts a call of ours, or answers one: heard, and [startMuted]
     * or not, however the last ended. Before it asks for the microphone or
     * anything else, so a [mute] or [deafen] since then holds.
     */
    fun begin(startMuted: Boolean) = rtc.execute {
        muted = startMuted
        deafened = false
    }

    /** Whether the group call has our microphone off, as the others see it (the self-test). */
    val mutedInGroup: Boolean? get() = group?.call?.localDeviceState?.audioMuted

    fun mute(on: Boolean) = rtc.execute {
        muted = on
        val g = group
        if (g != null) guard { g.call.setOutgoingAudioMuted(on) } else if (direct != null) guard { manager?.setAudioEnable(!on) }
    }

    /**
     * Hear nothing of the call (on), or hear it again. Only what plays: the
     * microphone is [mute]'s. A 1:1 call RingRTC hasn't made yet gets it
     * when it has (onStartCall).
     */
    fun deafen(on: Boolean) = rtc.execute {
        deafened = on
        val g = group
        if (g != null) guard { g.call.setDeafened(on) } else if (direct != null) guard { manager?.setDeafened(on) }
    }

    /** What happened to a message RingRTC asked us to send. */
    fun sent(call: String?, ok: Boolean) = rtc.execute {
        val id = call?.let(::idOf) ?: return@execute
        guard { if (ok) manager?.messageSent(id) else manager?.messageSendFailure(id) }
    }

    /** An incoming call message: a `call_signal` event (+ keys, relays). */
    fun received(j: JSONObject) = rtc.execute {
        val m = manager ?: return@execute
        val peer = j.getString("peer")
        val remote = Peer(peer)
        val device = j.optInt("device", 1)
        val sig = j.getJSONObject("signal")
        val keys = j.optJSONObject("keys")
        val local = keys?.optInt("device", 1) ?: j.optInt("to_device", 1)
        val age = maxOf(0L, (System.currentTimeMillis() - j.optLong("at", System.currentTimeMillis())) / 1000)
        guard {
            when (sig.getString("kind")) {
                "offer" -> {
                    val k = keys ?: throw IllegalArgumentException("an offer needs keys")
                    val id = idOf(sig.getString("id"))
                    j.optJSONArray("relays")?.let { offerRelays[idString(id)] = it }
                    val type = if (sig.optBoolean("video")) CallManager.CallMediaType.VIDEO_CALL else CallManager.CallMediaType.AUDIO_CALL
                    // The offer's id goes with it: RingRTC names only the
                    // remote when it turns the offer away (onCallEvent).
                    m.receivedOffer(id, Peer(peer, offer = idString(id)), device, bytes(sig, "opaque"), age, type, local, bytes(k, "theirs"), bytes(k, "ours"))
                }
                "answer" -> {
                    val k = keys ?: throw IllegalArgumentException("an answer needs keys")
                    m.receivedAnswer(idOf(sig.getString("id")), remote, device, bytes(sig, "opaque"), bytes(k, "theirs"), bytes(k, "ours"))
                }
                "ice" -> {
                    val c = sig.getJSONArray("candidates")
                    m.receivedIceCandidates(idOf(sig.getString("id")), remote, device, (0 until c.length()).map { unb64(c.getString(it)) })
                }
                "hangup" -> {
                    val kind = CallManager.HangupType.valueOf(sig.optString("hangup", "normal").uppercase())
                    m.receivedHangup(idOf(sig.getString("id")), remote, device, kind, sig.optInt("device", 0))
                }
                "busy" -> m.receivedBusy(idOf(sig.getString("id")), remote, device)
                "opaque" -> m.receivedCallMessage(UUID.fromString(peer), device, local, bytes(sig, "data"), age)
                else -> DebugLog.w(TAG, "unknown call signal ${sig.optString("kind")}")
            }
        }
    }

    /**
     * A 1:1 call connected: our microphone on (unless muted) and our video
     * as it is now. RingRTC makes a 1:1 call's audio track switched off
     * (CallManager.CallContext) and only setAudioEnable turns it on, which
     * can't take before there's a connection; Signal's apps (and our iOS
     * RtcEngine.swift) do this here. Without it the other side hears
     * nothing until mute is toggled.
     */
    private fun connectedMedia(d: Direct) {
        val m = manager ?: return
        d.connected = true
        guard { m.setAudioEnable(!muted) }
        if (sending) directVideo(m)
        val mic = app.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) == android.content.pm.PackageManager.PERMISSION_GRANTED
        DebugLog.i(TAG, "1:1 call connected: sending audio ${!muted}, video $sending, microphone permission $mic")
    }

    private fun proceed(id: CallId, relays: JSONArray?) {
        val m = manager ?: return
        try {
            // Audio levels: only to log whether our microphone's sound goes out.
            m.proceed(
                id, NoVideo, video.sink("peer"), video.camera, iceServers(relays), hideIp,
                CallManager.DataMode.NORMAL, LEVELS_EVERY_MS, VideoConfig(), null, false, sending, null,
            )
        } catch (e: CallException) {
            DebugLog.w(TAG, "proceed", e)
            guard { m.drop(id) }
        }
    }

    // ----------------------------------------------------------- group calls

    /**
     * Join [groupB64]'s call on the SFU at [sfu], with `group_call_auth`'s
     * answer ({proof, members:[{aci,id}]}).
     */
    fun joinGroup(groupB64: String, sfu: String, auth: JSONObject) = rtc.execute {
        val m = manager ?: return@execute groupPhase(groupB64, "ended", "NotStarted")
        if (direct?.ours == true || group != null) return@execute groupPhase(groupB64, "ended", "AlreadyInCall")
        giveWay()
        val gc = m.createGroupCall(unb64(groupB64), sfu, ByteArray(0), LEVELS_EVERY_MS, null, null, groupObserver)
            ?: return@execute groupPhase(groupB64, "ended", "InternalFailure")
        val g = Group(groupB64, gc).also { it.auth = auth }
        enter(g) { applyAuth(gc, auth) }
    }

    private fun enter(g: Group, before: () -> Unit) {
        group = g
        groupPhase(g.id, "connecting")
        guard {
            // Our preview comes straight from the capturer (Video.kt).
            g.call.setOutgoingVideoSource(NoVideo, video.camera)
            g.call.setOutgoingVideoMuted(!sending, screenShare)
            // Muted or deafened while the app set the call up: silent from the start.
            g.call.setOutgoingAudioMuted(muted)
            if (deafened) g.call.setDeafened(true)
            before()
            g.call.connect()
            g.call.join()
        }
    }

    /**
     * Send video (our camera, or [screen]) into the call we're in, or stop.
     * The capturer itself is Calls.kt's (LocalVideo); in a 1:1 call RingRTC
     * switches it too.
     */
    fun setVideo(on: Boolean, screen: Boolean) = rtc.execute {
        sending = on
        screenShare = on && screen
        val g = group
        if (g != null) {
            guard {
                g.call.setOutgoingVideoMuted(!on, screenShare)
                g.call.setPresenting(screenShare)
            }
        } else if (direct != null) {
            manager?.let(::directVideo)
        }
    }

    /**
     * Our video in the 1:1 call as it is now. RingRTC's setVideoEnable takes
     * whether it's a screen, but only for the encoder; the other side is
     * told by setOutgoingVideoIsScreenShare (GroupCall's setOutgoingVideoMuted
     * does both).
     */
    private fun directVideo(m: CallManager) {
        guard { m.setVideoEnable(sending, screenShare) }
        guard { m.setOutgoingVideoIsScreenShare(screenShare) }
    }

    /**
     * The group call's video we want: [requests] [{demux, width, height}]
     * (each tile's size in pixels), and the active speaker's height.
     */
    fun requestVideo(requests: JSONArray, activeSpeakerHeight: Int) = rtc.execute {
        val g = group ?: return@execute
        val list = (0 until requests.length()).map {
            val r = requests.getJSONObject(it)
            GroupCall.VideoRequest(r.getLong("demux"), r.getInt("width"), r.getInt("height"), null)
        }
        guard { g.call.requestVideo(list, activeSpeakerHeight) }
    }

    /** Raise or lower our hand in the group call. */
    fun raiseHand(on: Boolean) = rtc.execute {
        group?.let { g -> guard { g.call.raiseHand(on) } }
    }

    /** Ask [aci] to mute (each of their devices in the group call). */
    fun remoteMute(aci: String) = rtc.execute {
        val g = group ?: return@execute
        for ((demux, who) in g.demux) if (who == aci.lowercase()) guard { g.call.sendRemoteMuteRequest(demux) }
    }

    /** Ring the group's members for the group call we're in. */
    fun ringGroup() = rtc.execute {
        group?.let { g -> guard { g.call.ringAll() } }
    }

    /** Turn down a group call's ring (a `group_ring` "requested"). */
    fun declineRing(groupB64: String, ring: String) = rtc.execute {
        val id = ring.toLongOrNull()
        if (id == null) {
            DebugLog.w(TAG, "bad ring id")
            return@execute
        }
        guard { manager?.cancelGroupRing(unb64(groupB64), id, CallManager.RingCancelReason.DeclinedByUser) }
    }

    // ------------------------------------------------------------ call links

    /** A link's root key and room id (b64), for `call_link_auth`. */
    fun linkKeys(link: String): JSONObject {
        val key = rootKey(link)
        return JSONObject().put("root_key", b64(key.keyBytes)).put("room_id", b64(key.deriveRoomId()))
    }

    /** A new link's keys (not yet made on the server): see [createLink]. */
    fun newLink(): JSONObject {
        val key = CallLinkRootKey.generate()
        return JSONObject()
            .put("link", LINK_PREFIX + key.toUnredactedString())
            .put("root_key", b64(key.keyBytes))
            .put("room_id", b64(key.deriveRoomId()))
            .put("admin", b64(CallLinkRootKey.generateAdminPasskey()))
    }

    /**
     * Look [link] up, or make [change] (core's LinkChange) to it with its
     * [admin] passkey. [done] gets the call server's answer as core takes it
     * (its LinkAnswer): {info}, {deleted} or {fail: {status}}.
     */
    fun askLink(sfu: String, link: String, presentation: String, admin: String?, change: JSONObject?, done: (JSONObject?, String?) -> Unit) = rtc.execute {
        val m = manager ?: return@execute done(null, "calls haven't started")
        try {
            val key = rootKey(link)
            val auth = unb64(presentation)
            val pass = admin?.let(::unb64) ?: ByteArray(0)
            val told = { r: CallManager.HttpResult<CallLinkState> -> done(r.value?.let { JSONObject().put("info", linkJson(link, key, it)) } ?: linkFail(r.status), null) }
            when (change?.getString("change")) {
                null -> m.readCallLink(sfu, auth, key, told)
                "rename" -> m.updateCallLinkName(sfu, auth, key, pass, change.getString("name"), told)
                "approval" -> {
                    val to = if (change.getBoolean("on")) CallLinkState.Restrictions.ADMIN_APPROVAL else CallLinkState.Restrictions.NONE
                    m.updateCallLinkRestrictions(sfu, auth, key, pass, to, told)
                }
                "delete" -> m.deleteCallLink(sfu, auth, key, pass) { r -> done(if (r.isSuccess) JSONObject().put("deleted", true) else linkFail(r.status), null) }
                else -> done(null, "unknown change to a call link")
            }
        } catch (e: Exception) {
            done(null, e.message)
        }
    }

    /** What core makes words of (LinkFail). */
    private fun linkFail(status: Short) = JSONObject().put("fail", JSONObject().put("status", status.toInt()))

    /**
     * Make [link] (from [newLink]) on the server, with admin approval on as
     * Signal makes them, then name it. [done]: as [askLink].
     */
    fun createLink(sfu: String, link: String, admin: String, name: String, create: JSONObject, auth: String, done: (JSONObject?, String?) -> Unit) =
        rtc.execute {
            val m = manager ?: return@execute done(null, "calls haven't started")
            val key = rootKey(link)
            val pass = unb64(admin)
            try {
                m.createCallLink(sfu, bytes(create, "presentation"), key, pass, bytes(create, "public_params"), CallLinkState.Restrictions.ADMIN_APPROVAL) { r ->
                    val state = r.value
                    if (state == null) return@createCallLink done(linkFail(r.status), null)
                    val made = { s: CallLinkState -> done(JSONObject().put("info", linkJson(link, key, s)), null) }
                    if (name.isBlank()) return@createCallLink made(state)
                    rtc.execute {
                        try {
                            m.updateCallLinkName(sfu, unb64(auth), key, pass, name) { n ->
                                made(n.value ?: state)
                            }
                        } catch (e: CallException) {
                            made(state)
                        }
                    }
                }
            } catch (e: CallException) {
                done(null, e.message)
            }
        }

    /** Join [link]'s call ([admin]: its passkey, if it's ours). */
    fun joinLink(sfu: String, link: String, auth: JSONObject, admin: String?) = rtc.execute {
        val key = rootKey(link)
        val room = b64(key.deriveRoomId())
        val m = manager ?: return@execute groupPhase(room, "ended", "NotStarted")
        if (direct?.ours == true || group != null) return@execute groupPhase(room, "ended", "AlreadyInCall")
        giveWay()
        val gc = try {
            m.createCallLinkCall(sfu, bytes(auth, "endorsement_public_key"), bytes(auth, "presentation"), key, admin?.let(::unb64), ByteArray(0), LEVELS_EVERY_MS, null, null, groupObserver)
        } catch (e: Exception) {
            DebugLog.w(TAG, "call link", e)
            null
        } ?: return@execute groupPhase(room, "ended", "InternalFailure")
        enter(Group(room, gc, link = true, admin = admin != null)) {}
    }

    /** Let [aci] into the call on our link, or refuse them. */
    fun answerRequest(aci: String, letIn: Boolean) = rtc.execute {
        val g = group?.takeIf { it.admin } ?: return@execute
        val who = UUID.fromString(aci)
        guard { if (letIn) g.call.approveUser(who) else g.call.denyUser(who) }
    }

    /** Put [aci] out of the call on our link (each of their devices); [block]: for good. */
    fun removeFromCall(aci: String, block: Boolean) = rtc.execute {
        val g = group?.takeIf { it.admin } ?: return@execute
        for ((demux, who) in g.demux) if (who == aci.lowercase()) guard { if (block) g.call.blockClient(demux) else g.call.removeClient(demux) }
    }

    /** Who's asking to join: only the link's admin hears, once in the call. */
    private fun sayAsking(g: Group) {
        if (!g.admin || g.phase != "joined") return
        val who = g.call.peekInfo?.pendingUsers ?: emptyList<UUID>()
        emit(JSONObject().put("event", "join_requests").put("group", g.id).put("who", JSONArray(who.map { it.toString().lowercase() }.distinct())))
    }

    private fun linkJson(link: String, key: CallLinkRootKey, s: CallLinkState) = JSONObject()
        .put("link", link)
        .put("name", s.name ?: "")
        .put("approval", s.restrictions == CallLinkState.Restrictions.ADMIN_APPROVAL)
        .put("revoked", s.hasBeenRevoked())
        .put("expires_at", s.expiration?.toEpochMilli() ?: 0)
        .put("room", b64(key.deriveRoomId()))

    /** Fresh `group_call_auth` for the group call (after `need_auth`). */
    fun groupAuth(groupB64: String, auth: JSONObject) = rtc.execute {
        val g = group?.takeIf { it.id == groupB64 } ?: return@execute
        g.auth = auth
        guard { applyAuth(g.call, auth) }
    }

    private fun applyAuth(gc: GroupCall, auth: JSONObject) {
        gc.setMembershipProof(bytes(auth, "proof"))
        gc.setGroupMembers(members(auth))
    }

    private fun leave() {
        val g = group ?: return
        g.leaving = true
        g.speakCheck++
        dropVideo(g)
        guard {
            g.call.leave()
            g.call.disconnect()
        }
        group = null
        groupPhase(g.id, "left")
    }

    /** Who's in [groupB64]'s call (ACIs), without joining; null: failed. */
    fun peek(sfu: String, auth: JSONObject, done: (List<String>?) -> Unit) = rtc.execute {
        val m = manager ?: return@execute done(null)
        try {
            m.peekGroupCall(sfu, bytes(auth, "proof"), members(auth)) { info -> done(info?.joinedMembers?.map { it.toString() }) }
        } catch (e: Exception) {
            DebugLog.w(TAG, "peek", e)
            done(null)
        }
    }

    private fun members(auth: JSONObject): List<GroupCall.GroupMemberInfo> {
        val a = auth.optJSONArray("members") ?: JSONArray()
        return (0 until a.length()).map {
            val o = a.getJSONObject(it)
            GroupCall.GroupMemberInfo(UUID.fromString(o.getString("aci")), unb64(o.getString("id")))
        }
    }

    // --------------------------------------------------------------- events

    private fun emit(e: JSONObject) = out.event(e.put("type", "call"))

    private fun phase(peer: String, call: String, phase: String, video: Boolean? = null, reason: String? = null) {
        val e = JSONObject().put("event", "phase").put("peer", peer).put("call", call).put("phase", phase)
        if (video != null) e.put("video", video)
        if (reason != null) e.put("reason", reason)
        emit(e)
    }

    private fun groupPhase(g: String, phase: String, reason: String? = null) {
        val e = JSONObject().put("event", "group").put("group", g).put("phase", phase)
        if (reason != null) e.put("reason", reason)
        emit(e)
    }

    private fun remoteFlag(kind: String, peer: String, on: Boolean) =
        emit(JSONObject().put("event", kind).put("peer", peer).put("on", on))

    private fun send(remote: Remote?, toDevice: Int?, id: CallId?, signal: JSONObject) {
        val j = JSONObject().put("type", "send").put("peer", (remote as Peer).aci).put("signal", signal)
        if (toDevice != null) j.put("to_device", toDevice)
        if (id != null) j.put("call", idString(id))
        out.send(j)
    }

    /** A call we turn away, before it has rung here. */
    private fun sendBusy(remote: Remote, id: CallId) = send(remote, null, id, JSONObject().put("kind", "busy").put("id", idString(id)))

    /**
     * The call RingRTC means, if it's still ours: an incoming one by its
     * offer's id, since one from the same person may have given way to the
     * call we placed to them.
     */
    private fun directOf(remote: Peer) =
        direct?.takeIf { it.peer == remote.aci && if (remote.offer == null) it.outgoing else it.id?.let(::idString) == remote.offer }

    private val observer = object : CallManager.Observer {
        override fun onStartCall(remote: Remote?, callId: CallId?, isOutgoing: Boolean?, type: CallManager.CallMediaType?) = rtc.execute {
            val peer = (remote as Peer).aci
            val id = callId ?: return@execute
            if (isOutgoing == true) {
                val d = direct
                if (d == null || d.peer != peer) return@execute guard { manager?.drop(id) }
                d.id = id
                phase(peer, idString(id), "outgoing", video = false)
                // Deafened before RingRTC made the call: it's the active call now.
                if (deafened) guard { manager?.setDeafened(true) }
                proceed(id, d.relays)
            } else {
                val relays = offerRelays.remove(idString(id))
                offerRelays.clear()
                if (direct != null || group != null) {
                    // Busy with another call (RingRTC knows only its own 1:1).
                    sendBusy(remote, id)
                    return@execute guard { manager?.drop(id) }
                }
                direct = Direct(peer, false, 1).also {
                    it.id = id
                    it.relays = relays
                    it.video = type == CallManager.CallMediaType.VIDEO_CALL
                    it.accepted = acceptWhenRinging == idString(id)
                }
                proceed(id, relays)
            }
        }

        override fun onCallEvent(remote: Remote?, event: CallManager.CallEvent?) = rtc.execute {
            val peer = (remote as Peer).aci
            val d = directOf(remote)
            val id = d?.id?.let(::idString) ?: remote.offer ?: "0"
            when (event) {
                CallManager.CallEvent.LOCAL_RINGING -> {
                    // It has given way to a call of ours.
                    if (d == null) return@execute
                    rang.add(id)
                    phase(peer, id, "incoming", video = d?.video ?: false)
                    if (acceptWhenRinging == id) {
                        acceptWhenRinging = null
                        guard { manager?.acceptCall(idOf(id)) }
                    }
                }
                CallManager.CallEvent.REMOTE_RINGING -> phase(peer, id, "ringing")
                CallManager.CallEvent.LOCAL_CONNECTED, CallManager.CallEvent.REMOTE_CONNECTED -> {
                    if (d != null) connectedMedia(d)
                    phase(peer, id, "connected")
                }
                CallManager.CallEvent.RECONNECTED -> phase(peer, id, "connected")
                CallManager.CallEvent.RECONNECTING -> phase(peer, id, "connecting")
                CallManager.CallEvent.REMOTE_AUDIO_ENABLE -> remoteFlag("remote_audio", peer, true)
                CallManager.CallEvent.REMOTE_AUDIO_DISABLE -> remoteFlag("remote_audio", peer, false)
                CallManager.CallEvent.REMOTE_VIDEO_ENABLE -> remoteFlag("remote_video", peer, true)
                CallManager.CallEvent.REMOTE_VIDEO_DISABLE -> remoteFlag("remote_video", peer, false)
                CallManager.CallEvent.REMOTE_SHARING_SCREEN_ENABLE -> remoteFlag("remote_sharing_screen", peer, true)
                CallManager.CallEvent.REMOTE_SHARING_SCREEN_DISABLE -> remoteFlag("remote_sharing_screen", peer, false)
                null -> {}
                // Offers turned away (old, while busy, both calling at once):
                // said with the offer's own id, never the call we have
                // (an expired re-send from the same person once ended a
                // real ring), and not at all without one.
                else -> remote.offer?.let { phase(peer, it, "rejected", reason = camel(event)) }
            }
        }

        override fun onCallEnded(remote: Remote?, reason: CallManager.CallEndReason, summary: CallSummary) = rtc.execute {
            val peer = (remote as Peer).aci
            val d = directOf(remote)
            val id = d?.id?.let(::idString) ?: remote.offer ?: "0"
            if (d != null) {
                if (d.connected && !d.heardMic) DebugLog.w(TAG, "1:1 call ended: no sound from our microphone went out (muted: $muted)")
                direct = null
                video.callEnded()
                sending = false
                screenShare = false
            }
            rang.remove(id)
            if (acceptWhenRinging == id) acceptWhenRinging = null
            phase(peer, id, "ended", reason = camel(reason))
        }

        override fun onCallConcluded(remote: Remote?) = rtc.execute {
            phase((remote as Peer).aci, "0", "concluded")
        }

        override fun onNetworkRouteChanged(remote: Remote?, route: NetworkRoute?) {}

        // Only for the log: whether what we send ever has sound in it.
        override fun onAudioLevels(remote: Remote?, captured: Int, received: Int) {
            levels?.invoke(captured, received)
            if (captured <= 0) return
            rtc.execute {
                val d = direct ?: return@execute
                if (d.heardMic) return@execute
                d.heardMic = true
                DebugLog.i(TAG, "1:1 call: our microphone's sound is going out")
            }
        }
        override fun onLowBandwidthForVideo(remote: Remote?, low: Boolean) {}

        override fun onSendOffer(id: CallId?, remote: Remote?, device: Int?, broadcast: Boolean?, opaque: ByteArray, type: CallManager.CallMediaType?) =
            send(remote, if (broadcast == true) null else device, id, JSONObject().put("kind", "offer").put("id", idString(id!!))
                .put("video", type == CallManager.CallMediaType.VIDEO_CALL).put("opaque", b64(opaque)))

        override fun onSendAnswer(id: CallId?, remote: Remote?, device: Int?, broadcast: Boolean?, opaque: ByteArray) =
            send(remote, if (broadcast == true) null else device, id, JSONObject().put("kind", "answer").put("id", idString(id!!)).put("opaque", b64(opaque)))

        override fun onSendIceCandidates(id: CallId?, remote: Remote?, device: Int?, broadcast: Boolean?, candidates: MutableList<ByteArray>?) =
            send(remote, if (broadcast == true) null else device, id, JSONObject().put("kind", "ice").put("id", idString(id!!))
                .put("candidates", JSONArray((candidates ?: emptyList<ByteArray>()).map(::b64))))

        override fun onSendHangup(id: CallId?, remote: Remote?, device: Int?, broadcast: Boolean?, type: CallManager.HangupType?, deviceId: Int?) =
            send(remote, if (broadcast == true) null else device, id, JSONObject().put("kind", "hangup").put("id", idString(id!!))
                .put("hangup", (type ?: CallManager.HangupType.NORMAL).name.lowercase()).put("device", deviceId ?: 0))

        override fun onSendBusy(id: CallId?, remote: Remote?, device: Int?, broadcast: Boolean?) =
            send(remote, if (broadcast == true) null else device, id, JSONObject().put("kind", "busy").put("id", idString(id!!)))

        override fun onSendCallMessage(to: UUID, message: ByteArray, urgency: CallManager.CallMessageUrgency) {
            val signal = JSONObject().put("kind", "opaque").put("data", b64(message)).put("urgent", urgency == CallManager.CallMessageUrgency.HANDLE_IMMEDIATELY)
            out.send(JSONObject().put("type", "send").put("peer", to.toString()).put("signal", signal))
        }

        override fun onSendCallMessageToGroup(groupId: ByteArray, message: ByteArray, urgency: CallManager.CallMessageUrgency, only: MutableList<UUID>) {
            val signal = JSONObject().put("kind", "opaque").put("data", b64(message)).put("urgent", urgency == CallManager.CallMessageUrgency.HANDLE_IMMEDIATELY)
            out.send(
                JSONObject().put("type", "send_group").put("group", b64(groupId)).put("signal", signal)
                    // Empty: everyone in the group (but us).
                    .put("recipients", JSONArray(only.map { it.toString() })),
            )
        }

        // A call link's. Our media key among them: unsent, nobody there
        // could hear us. One by one, as RingRTC itself sends them to people
        // it has no endorsement for.
        override fun onSendCallMessageToAdhocGroup(message: ByteArray, urgency: CallManager.CallMessageUrgency, expiration: Instant?, recipients: MutableMap<UUID, ByteArray>) {
            for (to in recipients.keys) if (to.toString().lowercase() != self) onSendCallMessage(to, message, urgency)
        }

        override fun onSendHttpRequest(requestId: Long, url: String, method: CallManager.HttpMethod, headers: MutableList<HttpHeader>?, body: ByteArray?) {
            http.execute {
                val res = try {
                    server?.ask(method.name, url, body) ?: request(url, method, headers ?: emptyList(), body)
                } catch (e: Exception) {
                    DebugLog.w(TAG, "call HTTP request failed: ${e.message}")
                    null
                }
                rtc.execute {
                    guard { if (res == null) manager?.httpRequestFailed(requestId) else manager?.receivedHttpResponse(requestId, res.first, res.second) }
                }
            }
        }

        /** A group call's ring, as it changes: `group_ring`. */
        override fun onGroupCallRingUpdate(groupId: ByteArray, ringId: Long, sender: UUID, update: CallManager.RingUpdate?) {
            val name = ringUpdateName(update ?: return)
            emit(
                JSONObject().put("event", "group_ring").put("group", b64(groupId)).put("ring", ringId.toString())
                    .put("from", sender.toString().lowercase()).put("update", name),
            )
        }
    }

    private val groupObserver = object : GroupCall.Observer {
        override fun requestMembershipProof(gc: GroupCall?) = needAuth(gc)
        override fun requestGroupMembers(gc: GroupCall?) = needAuth(gc)

        private fun needAuth(gc: GroupCall?) = rtc.execute {
            // A link's call needs none (its credentials came with it).
            val g = group?.takeIf { it.call === gc && !it.link } ?: return@execute
            g.auth?.let { a -> guard { applyAuth(g.call, a) } }
            out.send(JSONObject().put("type", "need_auth").put("group", g.id))
        }

        override fun onLocalDeviceStateChanged(gc: GroupCall?) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            val s = g.call.localDeviceState
            val p = when {
                s.connectionState == GroupCall.ConnectionState.RECONNECTING -> "reconnecting"
                s.joinState == GroupCall.JoinState.JOINED -> "joined"
                s.joinState == GroupCall.JoinState.PENDING -> "waiting"
                s.connectionState == GroupCall.ConnectionState.CONNECTED -> "joining"
                s.connectionState == GroupCall.ConnectionState.CONNECTING -> "connecting"
                else -> ""
            }
            if (p.isNotEmpty() && p != g.phase) {
                g.phase = p
                groupPhase(g.id, p)
                sayAsking(g)
            }
        }

        override fun onRemoteDeviceStatesChanged(gc: GroupCall?) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            val states = g.call.remoteDeviceStates ?: return@execute
            // One entry per device in the call, as the bridge gives them.
            val list = JSONArray()
            g.demux.clear()
            val seen = HashSet<Long>()
            for (i in 0 until states.size()) {
                val d = states.valueAt(i)
                // Their video to its tiles ("demux:<n>"), as the track comes.
                seen.add(d.demuxId)
                val track = d.videoTrack
                val had = g.tracks[d.demuxId]
                if (track != null && had !== track) {
                    guard { had?.removeSink(video.sink("demux:${d.demuxId}")) }
                    guard { track.addSink(video.sink("demux:${d.demuxId}")) }
                    g.tracks[d.demuxId] = track
                }
                val who = d.userId?.toString() ?: continue
                g.demux[d.demuxId] = who
                list.put(
                    JSONObject().put("aci", who).put("demux", d.demuxId).put("muted", d.audioMuted ?: false)
                        .put("video", d.videoMuted == false).put("presenting", d.presenting == true || d.sharingScreen == true),
                )
            }
            // Gone: their track goes with them.
            for (demux in g.tracks.keys.filter { it !in seen }) {
                val t = g.tracks.remove(demux)
                guard { t?.removeSink(video.sink("demux:$demux")) }
            }
            emit(JSONObject().put("event", "group_people").put("group", g.id).put("people", list))
        }

        override fun onEnded(gc: GroupCall?, reason: CallManager.CallEndReason, summary: CallSummary) = rtc.execute {
            val g = group?.takeIf { it.call === gc }
            if (g != null) {
                group = null
                g.speakCheck++
                dropVideo(g)
                groupPhase(g.id, "ended", camel(reason))
            }
            guard { gc?.dispose() }
        }

        override fun onPeekChanged(gc: GroupCall?) = rtc.execute { group?.takeIf { it.call === gc }?.let(::sayAsking) }
        override fun onSpeakingNotification(gc: GroupCall?, e: GroupCall.SpeechEvent?) {}

        /**
         * Who's talking: anyone (us too) whose level reached [TALKING_LEVEL]
         * in the last [TALKING_HOLD_MS]; `speaking` when that set changes.
         */
        override fun onAudioLevels(gc: GroupCall?) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            val now = android.os.SystemClock.elapsedRealtime()
            val local = g.call.localDeviceState
            val ours = local?.demuxId
            if ((local?.audioLevel ?: 0) >= TALKING_LEVEL) g.loudAt[self] = now
            val states = g.call.remoteDeviceStates
            if (states != null) {
                for (i in 0 until states.size()) {
                    val d = states.valueAt(i)
                    if (d.audioLevel < TALKING_LEVEL) continue
                    val who = if (d.demuxId == ours) self else g.demux[d.demuxId] ?: continue
                    g.loudAt[who] = now
                }
            }
            updateSpeaking(g)
        }
        override fun onLowBandwidthForVideo(gc: GroupCall?, low: Boolean) {}
        override fun onReactions(gc: GroupCall?, r: MutableList<GroupCall.Reaction>?) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            val ours = g.call.localDeviceState?.demuxId
            val list = JSONArray()
            for (x in r ?: emptyList<GroupCall.Reaction>()) {
                val who = if (x.demuxId == ours) self else g.demux[x.demuxId] ?: continue
                list.put(JSONObject().put("aci", who).put("value", x.value))
            }
            if (list.length() > 0) emit(JSONObject().put("event", "reactions").put("group", g.id).put("reactions", list))
        }
        override fun onRaisedHands(gc: GroupCall?, h: MutableList<Long>?) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            val ours = g.call.localDeviceState?.demuxId
            val hands = JSONArray()
            for (d in h ?: emptyList<Long>()) {
                val who = if (d == ours) self else g.demux[d] ?: continue
                hands.put(who)
            }
            emit(JSONObject().put("event", "raised_hands").put("group", g.id).put("hands", hands))
        }

        // Someone asked us to mute: we do, as Signal's apps do (RingRTC tells
        // the others who muted us), and say who.
        override fun onRemoteMuteRequest(gc: GroupCall?, source: Long) = rtc.execute {
            val g = group?.takeIf { it.call === gc } ?: return@execute
            if (!muted) {
                muted = true
                guard { g.call.setOutgoingAudioMutedRemotely(source) }
            }
            // Who asked, if we know them yet.
            val e = JSONObject().put("event", "muted_by").put("group", g.id)
            g.demux[source]?.let { e.put("by", it) }
            emit(e)
        }
        override fun onObservedRemoteMute(gc: GroupCall?, source: Long, target: Long) {}
    }

    /** Out of the group call: no more frames from its tracks, or into it. */
    private fun dropVideo(g: Group) {
        for ((demux, t) in g.tracks) guard { t.removeSink(video.sink("demux:$demux")) }
        g.tracks.clear()
        video.callEnded()
        sending = false
        screenShare = false
    }

    private fun updateSpeaking(g: Group) {
        val now = android.os.SystemClock.elapsedRealtime()
        g.loudAt.values.removeAll { now - it >= TALKING_HOLD_MS }
        val who = g.loudAt.keys.toSet()
        if (who != g.speaking) {
            g.speaking = who
            emit(JSONObject().put("event", "speaking").put("group", g.id).put("who", JSONArray(who.sorted())))
        }
        // Look again when the first of them lapses, should the levels stop.
        val check = ++g.speakCheck
        val first = g.loudAt.values.minOrNull() ?: return
        val wait = maxOf(20L, TALKING_HOLD_MS - (now - first) + 10)
        try {
            rtc.schedule(Runnable { if (group === g && g.speakCheck == check) updateSpeaking(g) }, wait, TimeUnit.MILLISECONDS)
        } catch (e: java.util.concurrent.RejectedExecutionException) {
            // Closed.
        }
    }

    /** RingRTC's HTTP (the SFU), over HTTPS only, off RingRTC's thread. */
    private fun request(url: String, method: CallManager.HttpMethod, headers: List<HttpHeader>, body: ByteArray?): Pair<Int, ByteArray> {
        require(url.startsWith("https://")) { "calls only talk HTTPS" }
        val c = URL(url).openConnection() as HttpsURLConnection
        try {
            // Signal's SFU: only Signal's roots vouch for it (SignalTls.kt).
            SignalTls.pin(app, c)
            c.requestMethod = method.name
            c.connectTimeout = 15_000
            c.readTimeout = 15_000
            c.instanceFollowRedirects = false
            for (h in headers) c.setRequestProperty(h.name, h.value)
            if (body != null && (method == CallManager.HttpMethod.PUT || method == CallManager.HttpMethod.POST)) {
                c.doOutput = true
                c.outputStream.use { it.write(body) }
            }
            val code = c.responseCode
            val stream = if (code >= 400) c.errorStream else c.inputStream
            return code to (stream?.use { it.readBytes() } ?: ByteArray(0))
        } finally {
            c.disconnect()
        }
    }

    private fun guard(f: () -> Unit) {
        try {
            f()
        } catch (e: Exception) {
            DebugLog.w(TAG, "RingRTC: ${e.message}", e)
        }
    }

    /** Who RingRTC calls: an ACI; for an offer coming in, its call id too
     * (RingRTC hands this back when it turns the offer away). */
    class Peer(val aci: String, val offer: String? = null) : Remote {
        override fun recipientEquals(other: Remote?): Boolean = other is Peer && other.aci == aci
    }

    private object NoVideo : VideoSink {
        override fun onFrame(frame: VideoFrame?) {}
    }

    /**
     * A camera that never captures. It says it has a capturer, so RingRTC
     * makes a (disabled) video track: a 1:1 offer without one has no video
     * codecs, and the other side's RingRTC can't build its SDP from it
     * ("Unable to munge SDP"). Signal's apps always have that track; calls
     * here stay voice.
     */
    private object NoCamera : CameraControl {
        override fun hasCapturer() = true
        override fun initCapturer(observer: CapturerObserver) {}
        override fun setEnabled(enable: Boolean) {}
        override fun flip() {}
        override fun setOrientation(orientation: Int?) {}
    }

    private object RingLog : org.signal.ringrtc.Log.Logger {
        override fun v(tag: String?, message: String?, t: Throwable?) {}
        override fun d(tag: String?, message: String?, t: Throwable?) {}
        override fun i(tag: String?, message: String?, t: Throwable?) {
            Log.i("RingRTC", "$tag: $message", t)
        }
        override fun w(tag: String?, message: String?, t: Throwable?) {
            DebugLog.w("RingRTC", "$tag: $message", t)
        }
        override fun e(tag: String?, message: String?, t: Throwable?) {
            DebugLog.e("RingRTC", "$tag: $message", t)
        }
    }

    companion object {
        const val TAG = "SGCalls"
        const val LINK_PREFIX = "https://signal.link/call/#key="

        /**
         * Audio level (of 32767) at which someone counts as talking, how long
         * they stay talking after, and how often RingRTC reports levels.
         */
        const val TALKING_LEVEL = 1000
        const val TALKING_HOLD_MS = 600L
        const val LEVELS_EVERY_MS = 200

        /** The bridge's name for a ring's update (as iOS gives it). */
        fun ringUpdateName(u: CallManager.RingUpdate): String = when (u) {
            CallManager.RingUpdate.REQUESTED -> "requested"
            CallManager.RingUpdate.EXPIRED_REQUEST -> "expired"
            CallManager.RingUpdate.ACCEPTED_ON_ANOTHER_DEVICE -> "acceptedelsewhere"
            CallManager.RingUpdate.DECLINED_ON_ANOTHER_DEVICE -> "declinedelsewhere"
            CallManager.RingUpdate.BUSY_LOCALLY, CallManager.RingUpdate.BUSY_ON_ANOTHER_DEVICE -> "busy"
            CallManager.RingUpdate.CANCELLED_BY_RINGER -> "cancelled"
        }

        /** A call link's root key, from its URL's `#key=…` (or the bare key). */
        fun rootKey(link: String): CallLinkRootKey {
            val fragment = link.substringAfter('#', link)
            val key = fragment.split('&').firstOrNull { it.startsWith("key=") }?.removePrefix("key=") ?: fragment
            return CallLinkRootKey(key)
        }
        private var initialized = false
        private var egl: EglBase? = null

        /** RingRTC's one-time setup (loads its native libraries). */
        @Synchronized
        fun initialize(context: Context) {
            if (initialized) return
            CallManager.initialize(context.applicationContext, RingLog, emptyMap())
            initialized = true
        }

        @Synchronized
        fun eglBase(): EglBase = egl ?: EglBase.create().also { egl = it }

        private fun audioConfig() = AudioConfig().apply {
            useOboe = false
            useSoftwareAec = false
            useSoftwareNs = false
            useInputLowLatency = true
            useInputVoiceComm = true
        }

        /** Signal's relays: the IP-literal URLs (with the TLS name), then the named ones. */
        fun iceServers(relays: JSONArray?): List<PeerConnection.IceServer> {
            val list = ArrayList<PeerConnection.IceServer>()
            if (relays == null) return list
            for (i in 0 until relays.length()) {
                val r = relays.getJSONObject(i)
                val user = r.optString("username")
                val pass = r.optString("password")
                val host = r.optString("hostname")
                val withIps = strings(r.optJSONArray("urls_with_ips"))
                if (withIps.isNotEmpty()) {
                    val b = PeerConnection.IceServer.builder(withIps).setUsername(user).setPassword(pass)
                    if (host.isNotEmpty()) b.setHostname(host)
                    list.add(b.createIceServer())
                }
                val urls = strings(r.optJSONArray("urls"))
                if (urls.isNotEmpty()) list.add(PeerConnection.IceServer.builder(urls).setUsername(user).setPassword(pass).createIceServer())
            }
            return list
        }

        private fun strings(a: JSONArray?): List<String> = if (a == null) emptyList() else (0 until a.length()).map { a.getString(it) }

        /** Call ids are unsigned 64-bit numbers, kept as decimal strings. */
        fun idOf(s: String): CallId = CallId(java.lang.Long.parseUnsignedLong(s))
        fun idString(id: CallId): String = java.lang.Long.toUnsignedString(id.longValue())

        /** LOCAL_HANGUP → LocalHangup, as core names reasons. */
        fun camel(e: Enum<*>): String = e.name.lowercase().split('_').joinToString("") { w -> w.replaceFirstChar { it.uppercase() } }

        fun b64(b: ByteArray?): String = Base64.encodeToString(b ?: ByteArray(0), Base64.NO_WRAP)
        fun unb64(s: String): ByteArray = Base64.decode(s, Base64.DEFAULT)
        private fun bytes(o: JSONObject, k: String): ByteArray = unb64(o.getString(k))
    }
}
