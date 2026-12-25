package org.signalguilds.signal_guilds

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject
import org.webrtc.VideoSink
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * A group call as far as it goes without Signal's call server, as
 * [Loopback]: two [RtcEngine]s in this process join the same group's call,
 * with the call server's HTTP answered here ([FakeServer]). It lets them
 * in and says who's there, but carries no media, so what the others see of
 * mute, video, a share, hands and reactions (which travel through it) isn't
 * checked, only that asking for each goes through.
 *
 * First C calls A, who joins the group's call while it rings: the join goes
 * ahead and C's call is let go, as when a call comes in while the app asks
 * for the microphone or the group's credentials. A muted and deafened before
 * that ring, and joins so. C hears busy, then, and at
 * once when calling again during the group call.
 *
 * Both join; each sees the other (their ACI, from the server's hidden id);
 * their media keys go to each other as call messages; their speakers run,
 * and stop while deafened (debug builds); every button is pressed; A
 * leaves, then B. Then a join the server refuses ends saying so, and A
 * calls B while C's call rings.
 */
object GroupLoopback {
    private const val TAG = "SGLoopback"
    private const val SFU = "https://call-server.invalid"

    fun run(context: Context, done: (JSONObject) -> Unit) {
        val main = Handler(Looper.getMainLooper())
        val t0 = System.currentTimeMillis()
        val steps = JSONArray()
        fun note(what: String) {
            synchronized(steps) { steps.put("${System.currentTimeMillis() - t0}ms $what") }
            DebugLog.i(TAG, "group: $what")
        }

        val group = RtcEngine.b64(ByteArray(32) { 7 })
        val server = FakeServer()
        val sound = LoopbackSound.orNull()

        class Side(val name: String) {
            val aci = UUID.randomUUID().toString()
            /** The group's encrypted id for them: 65 bytes, as Signal's are. */
            val hidden = aci.toByteArray().copyOf(65)
            @Volatile var phase = ""
            @Volatile var reason: String? = null
            @Volatile var people = emptyList<String>()
            @Volatile var keysCame = 0
            lateinit var other: Side
            val key = ByteArray(32).also(SecureRandom()::nextBytes)
            /** The 1:1 calls: how each person's stands, and its id. */
            val calls = ConcurrentHashMap<String, String>()
            val ids = ConcurrentHashMap<String, String>()
            lateinit var byAci: (String) -> Side

            /** What the app does once core says a call is busy (lib/calls.dart, busy). */
            fun turnAway(who: Side) {
                val id = ids.getValue(who.aci)
                engine.drop(id)
                signal(who, JSONObject().put("kind", "busy").put("id", id))
            }

            private fun signal(to: Side, signal: JSONObject) = to.engine.received(
                JSONObject().put("peer", aci).put("device", 1).put("at", System.currentTimeMillis()).put("signal", signal)
                    .put("keys", JSONObject().put("ours", RtcEngine.b64(to.key)).put("theirs", RtcEngine.b64(key)).put("device", 1)),
            )

            val camera = LocalVideo(context, VideoSink {}).apply { kind = LocalVideo.Kind.PATTERN; patternStyle = "screen" }
            val engine: RtcEngine = RtcEngine(context, aci, object : RtcEngine.Out {
                override fun event(e: JSONObject) {
                    when (e.optString("event")) {
                        "group" -> {
                            phase = e.optString("phase")
                            reason = if (e.has("reason")) e.optString("reason") else null
                            note("$name $phase${reason?.let { "($it)" } ?: ""}")
                        }
                        "phase" -> if (e.optString("phase") != "concluded") {
                            val who = e.getString("peer")
                            val how = e.optString("phase") + (if (e.has("reason")) "(${e.optString("reason")})" else "")
                            if (e.getString("call") != "0") ids[who] = e.getString("call")
                            calls[who] = how
                            note("$name with ${byAci(who).name}: $how")
                        }
                        "group_people" -> {
                            val p = e.getJSONArray("people")
                            people = (0 until p.length()).map { p.getJSONObject(it).getString("aci") }
                        }
                    }
                }

                override fun send(s: JSONObject) {
                    val signal = s.optJSONObject("signal")
                    // To the other one, whether it's named or the group is.
                    if (signal?.optString("kind") == "opaque") {
                        other.keysCame++
                        other.engine.received(
                            JSONObject().put("peer", aci).put("device", 1).put("at", System.currentTimeMillis()).put("signal", signal),
                        )
                    } else if (signal != null) {
                        signal(byAci(s.getString("peer")), signal)
                        engine.sent(s.optString("call", "").ifEmpty { null }, true)
                    }
                }
            }, hideIp = false, video = object : RtcEngine.Video {
                override val camera get() = this@Side.camera
                override fun sink(source: String) = VideoSink {}
                override fun callEnded() = this@Side.camera.detach()
            }, server = { method, _, body -> server.ask(this@Side.hidden, method, body) })
        }

        val a = Side("A")
        val b = Side("B")
        val c = Side("C")
        a.other = b
        b.other = a
        c.other = a
        for (s in listOf(a, b, c)) s.byAci = { aci -> listOf(a, b, c).first { it.aci == aci } }
        fun auth(s: Side) = JSONObject().put("proof", RtcEngine.b64("${s.aci}:made-up".toByteArray())).put(
            "members", JSONArray(listOf(a, b).map { JSONObject().put("aci", it.aci).put("id", RtcEngine.b64(it.hidden)) }),
        )

        val script = LoopbackSteps(::note)
        script.step("A muted and deafened as it asks to join; C's call rings it", {
            a.engine.begin(false)
            a.engine.mute(true)
            a.engine.deafen(true)
            c.engine.place(a.aci, 1, null)
        }) { a.calls[c.aci] == "incoming" }
        script.step("A joined, letting it go", { a.engine.joinGroup(group, SFU, auth(a)) }) { a.phase == "joined" && a.calls[c.aci] == "ended(AppDroppedCall)" }
        script.step("A in it muted") { a.engine.mutedInGroup == true }
        script.step("C hears busy", { a.turnAway(c) }) { c.calls[a.aci] == "ended(RemoteBusy)" && a.phase == "joined" }
        script.step("C calls again: busy at once", {
            c.calls.clear()
            c.engine.place(a.aci, 1, null)
        }) { c.calls[a.aci] == "ended(RemoteBusy)" && a.phase == "joined" }
        script.step("B joined", { b.engine.joinGroup(group, SFU, auth(b)) }) { b.phase == "joined" }
        script.step("each sees the other") { a.people == listOf(b.aci) && b.people == listOf(a.aci) }
        script.step("media keys both ways") { a.keysCame > 0 && b.keysCame > 0 }
        if (sound != null) {
            script.step("B's speaker runs, A's never has") { sound.heard(60_000).size == 1 }
        }
        script.step("A unmutes and undeafens", {
            a.engine.mute(false)
            a.engine.deafen(false)
        }) { a.engine.mutedInGroup == false }
        if (sound != null) {
            script.step("both speakers run") { sound.heard(500).size == 2 }
            script.step("A deafened: its speaker stops", { a.engine.deafen(true) }) { sound.heard(500).size == 1 }
            script.step("A undeafened", { a.engine.deafen(false) }) { sound.heard(500).size == 2 }
        }
        script.step("every button", {
            a.camera.start()
            a.engine.setVideo(true, false)
            a.engine.setVideo(true, true)
            a.engine.setVideo(false, false)
            a.camera.stop()
            a.engine.mute(true)
            a.engine.mute(false)
            a.engine.react("👍")
            a.engine.raiseHand(true)
            a.engine.raiseHand(false)
            a.engine.ringGroup()
            a.engine.requestVideo(JSONArray("""[{"demux":${server.demux(b.hidden)},"width":640,"height":360}]"""), 360)
            a.engine.remoteMute(b.aci)
        }) { a.phase == "joined" && b.phase == "joined" }
        script.step("A left", {
            server.gone(a.hidden)
            a.engine.hangup()
        }) { a.phase == "left" }
        script.step("B alone") { b.people.isEmpty() }
        script.step("B left", { b.engine.hangup() }) { b.phase == "left" }
        script.step("a refused join says so", {
            server.refuse = 403
            a.engine.begin(false)
            a.engine.joinGroup(group, SFU, auth(a))
        }) { a.phase == "ended" && a.reason?.startsWith("SfuClientFailedToJoin") == true }
        script.step("C's call rings A again", { c.engine.place(a.aci, 1, null) }) { a.calls[c.aci] == "incoming" }
        script.step("A calls B instead", { a.engine.place(b.aci, 1, null) }) { b.calls[a.aci] == "incoming" && a.calls[c.aci] == "ended(AppDroppedCall)" }
        script.step("C hears busy, A's call goes on", { a.turnAway(c) }) { c.calls[a.aci] == "ended(RemoteBusy)" && a.calls[b.aci] == "ringing" }
        script.step("B's call dropped: it rings no more", {
            b.turnAway(a)
        }) { a.calls[b.aci] == "ended(RemoteBusy)" && b.calls[a.aci] == "ended(AppDroppedCall)" }
        script.step("C calls B", { c.engine.place(b.aci, 1, null) }) { b.calls[c.aci] == "incoming" }
        script.step("C hangs up", { c.engine.hangup() }) { b.calls[c.aci] == "ended(RemoteHangup)" }

        try {
            sound?.start()
            a.engine.start()
            b.engine.start()
            c.engine.start()
        } catch (e: Throwable) {
            DebugLog.e(TAG, "couldn't start RingRTC", e)
            return done(JSONObject().put("ok", false).put("why", "RingRTC didn't start: $e"))
        }
        script.run { missing ->
            val r = JSONObject().put("ok", missing == null).put("why", missing?.let { "never: $it" } ?: "done")
                .put("sound", if (sound != null) "checked" else "not checked: not a debug build")
                .put("a_reason", a.reason ?: JSONObject.NULL).put("ms", System.currentTimeMillis() - t0).put("steps", steps)
            DebugLog.i(TAG, "GROUP ${if (missing == null) "PASS" else "FAIL"} $r")
            main.postDelayed({
                sound?.stop()
                a.engine.close()
                b.engine.close()
                c.engine.close()
                done(r)
            }, 1000)
        }
    }

    /**
     * Signal's call server's answers, for one room (RingRTC's lite/sfu.rs has
     * the shapes): who's in it (GET), and a way in (PUT) to an address where
     * nothing listens.
     */
    private class FakeServer {
        @Volatile var refuse = 0
        private val here = LinkedHashMap<String, Long>()
        private var next = 16L

        private fun hide(id: ByteArray) = MessageDigest.getInstance("SHA-256").digest(id).joinToString("") { "%02x".format(it) }

        @Synchronized fun demux(id: ByteArray): Long = here[hide(id)] ?: 0

        @Synchronized fun gone(id: ByteArray) {
            here.remove(hide(id))
        }

        @Synchronized
        fun ask(id: ByteArray, method: String, body: ByteArray?): Pair<Int, ByteArray> {
            if (refuse != 0) return refuse to ByteArray(0)
            if (method == "PUT") {
                val asked = JSONObject(String(body!!))
                check(asked.getString("dhePublicKey").length == 64 && asked.getString("iceUfrag").isNotEmpty())
                // Demux ids go up in sixteens.
                val demux = here.getOrPut(hide(id)) { next.also { next += 16 } }
                return 200 to JSONObject().put("demuxId", demux).put("udpAddresses", JSONArray(listOf("127.0.0.1:9")))
                    .put("iceUfrag", "madeup").put("icePwd", "madeupmadeupmadeupmadeup").put("dhePublicKey", "09".padEnd(64, '0'))
                    .put("callCreator", here.keys.first()).put("conferenceId", "made up").put("clientStatus", "ACTIVE").toString().toByteArray()
            }
            if (here.isEmpty()) return 404 to ByteArray(0)
            val people = JSONArray(here.map { (who, demux) -> JSONObject().put("opaqueUserId", who).put("demuxId", demux) })
            return 200 to JSONObject().put("conferenceId", "made up").put("maxDevices", 40).put("participants", people)
                .put("creator", here.keys.first()).toString().toByteArray()
        }
    }
}
