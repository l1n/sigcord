package org.signalguilds.signal_guilds

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.Ringtone
import android.media.RingtoneManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import io.flutter.view.TextureRegistry
import org.json.JSONArray
import org.json.JSONObject

/**
 * Calls through Signal's RingRTC (see lib/calls.dart), on the
 * "signal_guilds/calls" method channel and the "signal_guilds/calls/events"
 * event channel. The API is platform-neutral (iOS will implement the same
 * with SignalRingRTC): JSON travels as strings.
 *
 * Methods: available, init {self}, place {peer, device, relays}, accept
 * {call}, hangup, begin {muted}, mute {muted}, canDeafen → bool, deafen {on} (see there),
 * speaker {on}, received {json}, sent {call, ok}, joinGroup {group, sfu,
 * auth}, groupAuth {group, auth}, react {value}, raiseHand {on},
 * remoteMute {aci}, peekGroup {sfu, auth} → [aci],
 * ring_group, decline_ring {group, ring}, alert {on}, quiet {on} (Do Not
 * Disturb: nothing rings), micPermission → bool,
 * playSound {path}, loopback → json.
 * Call links: linkKeys {link} → {root_key, room_id}; newLink → {link,
 * root_key, room_id, admin}; askLink {sfu, link, presentation, admin?,
 * change?} → {info: state}, {deleted} or {fail: {status}}; createLink {sfu,
 * link, admin, name, create, auth} → the same; joinLink {sfu,
 * link, auth, admin?} (a state: {link, name, approval, revoked,
 * expires_at, room}). Core keeps our links' admin passkeys; oldLinkKeys →
 * {room: admin} and dropOldLinkKeys {keys} move an earlier build's there
 * (call_link_keys.dart).
 *
 * Events (JSON strings): the bridge's `call` events, and RingRTC's sends
 * (`send`, `send_group`, `need_auth`; see RtcEngine).
 *
 * Video: videoTexture {source, pattern?} → texture id, releaseTexture {id},
 * video {on, screen, fake} → bool, flipCamera → front, cameraPermission →
 * bool, requestVideo {requests, active_speaker_height}; `video_size` events
 * (see Video.kt and lib/video.dart). The demo's video is test patterns: it
 * never opens the camera or captures the screen. videoReaction {png} → bool:
 * an emoji floats up in the video we send (VideoReactions.kt); false when
 * we send none.
 *
 * Here too: the phone's side of a call. The audio mode (in-communication,
 * earpiece or speaker), the ringtone and vibration for incoming calls, and a
 * foreground service (microphone) while in a call, so it survives the app
 * going to the background.
 */
class Calls(private val app: Context, channel: MethodChannel, events: EventChannel, textures: TextureRegistry) : RtcEngine.Out {
    private val main = Handler(Looper.getMainLooper())
    private var sink: EventChannel.EventSink? = null
    private var engine: RtcEngine? = null
    private val audio = CallAudio(app)

    /** Tiles' textures, test patterns, and our camera or screen. */
    private val video = CallVideo(app, textures) { e -> sink?.success(e.toString()) }

    /** We're sending the camera's picture, or the screen's. */
    private var cameraOn = false
    private var screenOn = false

    /** What the foreground service's notification says. */
    private var title = "Call"
    private var inDirect = false
    private var inGroup = false

    init {
        instance = this
        events.setStreamHandler(object : EventChannel.StreamHandler {
            override fun onListen(arguments: Any?, events: EventChannel.EventSink?) {
                sink = events
            }

            override fun onCancel(arguments: Any?) {
                sink = null
            }
        })
        channel.setMethodCallHandler { call, result ->
            try {
                handle(call, result)
            } catch (e: Exception) {
                result.error("calls", e.message ?: e.toString(), null)
            }
        }
    }

    private fun engine(): RtcEngine = engine ?: throw IllegalStateException("calls haven't started")

    private fun handle(call: MethodCall, result: MethodChannel.Result) {
        fun str(k: String) = call.argument<String>(k) ?: throw IllegalArgumentException("$k missing")
        fun json(k: String) = JSONObject(str(k))
        // RingRTC's call link state carries a java.time.Instant (Android 8+).
        if (call.method in setOf("readLink", "createLink", "joinLink") && Build.VERSION.SDK_INT < 26) {
            return result.error("calls", "Call links need Android 8 or later.", null)
        }
        when (call.method) {
            "available" -> result.success(true)
            "init" -> {
                engine?.close()
                engine = RtcEngine(app, str("self"), this, video = video).also { it.start() }
                result.success(null)
            }
            "place" -> {
                title = call.argument<String>("title") ?: "Call"
                engine().place(str("peer"), call.argument<Int>("device") ?: 1, call.argument<String>("relays")?.let(::JSONArray))
                result.success(null)
            }
            "accept" -> {
                title = call.argument<String>("title") ?: title
                engine().accept(str("call"))
                result.success(null)
            }
            "drop" -> {
                engine?.drop(str("call"))
                result.success(null)
            }
            "hangup" -> {
                engine?.hangup()
                audio.alert(false)
                result.success(null)
            }
            "begin" -> {
                engine?.begin(call.argument<Boolean>("muted") == true)
                result.success(null)
            }
            "mute" -> {
                engine?.mute(call.argument<Boolean>("muted") == true)
                result.success(null)
            }
            // Deafen through our RingRTC (third_party/ringrtc, built from
            // source by third_party/ringrtc-android): upstream's has no way to
            // stop what a call plays, and Android won't let an app mute call
            // audio (that needs MODIFY_PHONE_STATE).
            "canDeafen" -> result.success(true)
            "deafen" -> {
                engine?.deafen(call.argument<Boolean>("on") == true)
                result.success(null)
            }
            "speaker" -> result.success(audio.speaker(call.argument<Boolean>("on") == true))
            "received" -> {
                engine().received(json("json"))
                result.success(null)
            }
            "sent" -> {
                engine?.sent(call.argument<String>("call"), call.argument<Boolean>("ok") == true)
                result.success(null)
            }
            "joinGroup" -> {
                title = call.argument<String>("title") ?: "Group call"
                engine().joinGroup(str("group"), str("sfu"), json("auth"))
                result.success(null)
            }
            "raiseHand" -> {
                engine?.raiseHand(call.argument<Boolean>("on") == true)
                result.success(null)
            }
            "remoteMute" -> {
                engine?.remoteMute(str("aci"))
                result.success(null)
            }
            "ring_group" -> {
                engine().ringGroup()
                result.success(null)
            }
            "decline_ring" -> {
                engine().declineRing(str("group"), str("ring"))
                result.success(null)
            }
            "linkKeys" -> result.success(engine().linkKeys(str("link")).toString())
            "newLink" -> result.success(engine().newLink().toString())
            "askLink" -> {
                val change = call.argument<String>("change")?.let(::JSONObject)
                engine().askLink(str("sfu"), str("link"), str("presentation"), call.argument<String>("admin"), change) { answer, err -> reply(result, answer, err) }
            }
            "answerRequest" -> {
                engine?.answerRequest(str("aci"), call.argument<Boolean>("let_in") == true)
                result.success(null)
            }
            "removeFromCall" -> {
                engine?.removeFromCall(str("aci"), call.argument<Boolean>("block") == true)
                result.success(null)
            }
            "createLink" -> {
                val link = str("link")
                engine().createLink(str("sfu"), link, str("admin"), call.argument<String>("name") ?: "", json("create"), str("auth")) { state, err ->
                    reply(result, state, err)
                }
            }
            "joinLink" -> {
                title = call.argument<String>("title") ?: "Call link"
                val link = str("link")
                val room = engine().linkKeys(link).getString("room_id")
                engine().joinLink(str("sfu"), link, json("auth"), call.argument<String>("admin"))
                result.success(room)
            }
            "oldLinkKeys" -> result.success(JSONObject(oldLinkKeys().all.filterValues { it is String }).toString())
            "dropOldLinkKeys" -> {
                // Those that still say what core has.
                val keys = json("keys")
                val old = oldLinkKeys()
                val edit = old.edit()
                keys.keys().forEach { if (old.getString(it, null) == keys.getString(it)) edit.remove(it) }
                edit.apply()
                result.success(null)
            }
            "playSound" -> {
                audio.play(str("path"))
                result.success(null)
            }
            "groupAuth" -> {
                engine?.groupAuth(str("group"), json("auth"))
                result.success(null)
            }
            "react" -> {
                engine?.react(str("value"))
                result.success(null)
            }
            "peekGroup" -> engine().peek(str("sfu"), json("auth")) { who -> main.post { result.success(who) } }
            "alert" -> {
                audio.alert(call.argument<Boolean>("on") == true)
                result.success(null)
            }
            // Do Not Disturb: calls ring silently (core's presence says).
            "quiet" -> {
                audio.quiet = call.argument<Boolean>("on") == true
                if (audio.quiet) audio.alert(false)
                result.success(null)
            }
            "videoTexture" -> result.success(video.create(str("source"), call.argument<String>("pattern")?.let(::JSONObject)))
            "releaseTexture" -> {
                call.argument<Number>("id")?.let { video.release(it.toLong()) }
                result.success(null)
            }
            "video" -> video(call.argument<Boolean>("on") == true, call.argument<Boolean>("screen") == true, call.argument<Boolean>("fake") == true, result)
            "flipCamera" -> video.local.flip { front -> main.post { result.success(front) } }
            "videoReaction" -> {
                val png = call.argument<ByteArray>("png") ?: throw IllegalArgumentException("png missing")
                result.success(video.local.isOn && video.local.reactions.add(png))
            }
            "cameraPermission" -> {
                if (app.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) result.success(true)
                else Native.ask(app, Manifest.permission.CAMERA) { result.success(it) }
            }
            "requestVideo" -> {
                engine?.requestVideo(JSONArray(str("requests")), call.argument<Int>("active_speaker_height") ?: 0)
                result.success(null)
            }
            "micPermission" -> {
                if (app.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) result.success(true)
                else Native.ask(app, Manifest.permission.RECORD_AUDIO) { result.success(it) }
            }
            // The glue's self-test: two CallManagers in this process call
            // each other (no network). See Loopback.kt.
            "loopback" -> {
                val done = { r: JSONObject -> main.post { result.success(r.toString()) }; Unit }
                if (call.argument<Boolean>("group") == true) GroupLoopback.run(app, done) else Loopback.run(app, done)
            }
            else -> result.notImplemented()
        }
    }

    private fun reply(result: MethodChannel.Result, state: JSONObject?, err: String?) = main.post {
        if (state != null) result.success(state.toString()) else result.error("calls", err ?: "the call server didn't answer", null)
    }

    /** Where builds before December 2026 kept the admin passkeys of the call
     * links we made (by room id). Core keeps them now. */
    private fun oldLinkKeys() = app.getSharedPreferences("call_links", Context.MODE_PRIVATE)

    // RtcEngine.Out: everything goes to Dart; the phone's side of the call
    // follows the events.
    override fun event(e: JSONObject) {
        main.post {
            when (e.optString("event")) {
                // The ringtone starts when core's call state says (Dart's
                // alert): not for a call turned away busy, nor on Do Not
                // Disturb. It stops here too, in case.
                "phase" -> when (e.optString("phase")) {
                    "outgoing" -> begin(direct = true)
                    "connected" -> {
                        audio.alert(false)
                        begin(direct = true)
                    }
                    // Not "rejected": an offer turned away never began, and
                    // the call we have (ringing or on) goes on.
                    "ended" -> {
                        audio.alert(false)
                        if (inDirect) end(direct = true)
                    }
                }
                "group" -> when (e.optString("phase")) {
                    "connecting" -> begin(direct = false)
                    "left", "ended" -> end(direct = false)
                }
            }
            sink?.success(e.toString())
        }
    }

    override fun send(s: JSONObject) {
        main.post { sink?.success(s.toString()) }
    }

    private fun begin(direct: Boolean) {
        if (direct) inDirect = true else inGroup = true
        audio.begin()
        service()
    }

    private fun end(direct: Boolean) {
        if (direct) inDirect = false else inGroup = false
        if (inDirect || inGroup) return
        audio.end()
        service()
    }

    private fun granted(p: String) = app.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    /**
     * The foreground service, with what's in use: the microphone (in a
     * call), the camera, a screen share. [ready]: once it's in the
     * foreground (MediaProjection needs that first), or false if not.
     */
    private fun service(ready: ((Boolean) -> Unit)? = null) {
        val mic = (inDirect || inGroup) && granted(Manifest.permission.RECORD_AUDIO)
        val cam = cameraOn && granted(Manifest.permission.CAMERA)
        if (!mic && !cam && !screenOn) {
            CallForegroundService.stop(app)
            ready?.invoke(false)
            return
        }
        CallForegroundService.start(app, title, mic, cam, screenOn, ready)
    }

    /**
     * Our camera, or [screen] (MediaProjection: the system asks first), on
     * or off; [fake]: a test pattern instead (the demo). Into the call we're
     * in, and our preview. Answers false if the screen share was turned
     * down.
     */
    private fun video(on: Boolean, screen: Boolean, fake: Boolean, result: MethodChannel.Result) {
        val local = video.local
        // WebRTC's native side, for frames (the demo never starts RingRTC).
        RtcEngine.initialize(app)
        if (!on) {
            local.stop()
            engine?.setVideo(false, false)
            cameraOn = false
            screenOn = false
            service()
            return result.success(true)
        }
        if (screen && !fake) {
            val mpm = app.getSystemService(MediaProjectionManager::class.java)
            val host = Native.host ?: return result.success(false)
            host.askActivity(mpm.createScreenCaptureIntent()) { code, data ->
                if (code != Activity.RESULT_OK || data == null) return@askActivity result.success(false)
                cameraOn = false
                screenOn = true
                service { up ->
                    try {
                        if (!up) throw IllegalStateException("Android didn't allow sharing the screen now.")
                        local.stop()
                        local.kind = LocalVideo.Kind.SCREEN
                        local.screenIntent = data
                        local.onScreenStopped = { main.post { screenStopped() } }
                        local.start()
                        engine?.setVideo(true, true)
                        result.success(true)
                    } catch (e: Exception) {
                        screenOn = false
                        service()
                        result.error("calls", e.message ?: "The screen share didn't start.", null)
                    }
                }
            }
            return
        }
        local.stop()
        local.kind = if (fake) LocalVideo.Kind.PATTERN else LocalVideo.Kind.CAMERA
        local.patternStyle = if (screen) "screen" else "camera"
        local.patternLabel = if (screen) "Your screen" else "You"
        try {
            local.start()
        } catch (e: Exception) {
            return result.error("calls", "The camera didn't start: ${e.message}", null)
        }
        cameraOn = !fake
        screenOn = false
        engine?.setVideo(true, screen)
        service()
        result.success(true)
    }

    /** The system stopped our screen share (its own Stop). */
    private fun screenStopped() {
        if (!screenOn) return
        video.local.stop()
        engine?.setVideo(false, false)
        screenOn = false
        service()
        sink?.success(JSONObject().put("type", "call_ui").put("action", "video_stopped").toString())
    }

    /** "Hang up" on the call's notification. */
    fun hangupFromNotification() {
        main.post {
            engine?.hangup()
            audio.alert(false)
            sink?.success(JSONObject().put("type", "call_ui").put("action", "hangup").toString())
        }
    }

    companion object {
        var instance: Calls? = null
    }
}

/** The audio side of a call: mode, route, and the incoming ring. */
class CallAudio(private val context: Context) {
    private val am = context.getSystemService(AudioManager::class.java)
    private var ringtone: Ringtone? = null
    private var vibrating = false

    /** Do Not Disturb: nothing rings. */
    var quiet = false
    private var focus: AudioFocusRequest? = null
    private var active = false

    private val vibrator: Vibrator? by lazy {
        if (Build.VERSION.SDK_INT >= 31) context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        else @Suppress("DEPRECATION") context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    /** In a call: voice-call mode, the earpiece, audio focus. */
    fun begin() {
        if (active) return
        active = true
        if (Build.VERSION.SDK_INT >= 26) {
            val attrs = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()
            val f = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT).setAudioAttributes(attrs).build()
            focus = f
            am.requestAudioFocus(f)
        }
        am.mode = AudioManager.MODE_IN_COMMUNICATION
        speaker(false)
    }

    fun end() {
        if (!active) return
        active = false
        speaker(false)
        if (Build.VERSION.SDK_INT >= 31) am.clearCommunicationDevice()
        am.mode = AudioManager.MODE_NORMAL
        if (Build.VERSION.SDK_INT >= 26) focus?.let { am.abandonAudioFocusRequest(it) }
        focus = null
    }

    /** The loudspeaker (on) or the earpiece; whether it's on now. */
    fun speaker(on: Boolean): Boolean {
        if (Build.VERSION.SDK_INT >= 31) {
            if (on) {
                val dev = am.availableCommunicationDevices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
                if (dev != null) am.setCommunicationDevice(dev)
            } else {
                val ear = am.availableCommunicationDevices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE }
                if (ear != null) am.setCommunicationDevice(ear) else am.clearCommunicationDevice()
            }
            return am.communicationDevice?.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER
        }
        @Suppress("DEPRECATION")
        am.isSpeakerphoneOn = on
        @Suppress("DEPRECATION")
        return am.isSpeakerphoneOn
    }

    /** Ring (and vibrate) for an incoming call, as the ringer mode allows. */
    fun alert(on: Boolean) {
        if (!on) {
            ringtone?.stop()
            ringtone = null
            if (vibrating) vibrator?.cancel()
            vibrating = false
            return
        }
        if (quiet || ringtone != null || vibrating) return
        val mode = am.ringerMode
        if (mode == AudioManager.RINGER_MODE_NORMAL) {
            val uri = RingtoneManager.getActualDefaultRingtoneUri(context, RingtoneManager.TYPE_RINGTONE) ?: Settings.System.DEFAULT_RINGTONE_URI
            ringtone = RingtoneManager.getRingtone(context, uri)?.also { r ->
                r.audioAttributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
                if (Build.VERSION.SDK_INT >= 28) r.isLooping = true
                r.play()
            }
        }
        if (mode != AudioManager.RINGER_MODE_SILENT) {
            val v = vibrator ?: return
            if (!v.hasVibrator()) return
            vibrating = true
            val pattern = longArrayOf(0, 1000, 1000)
            if (Build.VERSION.SDK_INT >= 26) v.vibrate(VibrationEffect.createWaveform(pattern, 0))
            else @Suppress("DEPRECATION") v.vibrate(pattern, 0)
        }
    }

    /** A soundboard sound (a WAV file), heard where the call is. */
    fun play(path: String) {
        val p = MediaPlayer()
        try {
            p.setAudioAttributes(
                AudioAttributes.Builder().setUsage(if (active) AudioAttributes.USAGE_VOICE_COMMUNICATION else AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build(),
            )
            p.setDataSource(path)
            p.setOnCompletionListener { it.release() }
            p.setOnErrorListener { mp, _, _ -> mp.release(); true }
            p.prepare()
            p.start()
        } catch (e: Exception) {
            p.release()
        }
    }
}
