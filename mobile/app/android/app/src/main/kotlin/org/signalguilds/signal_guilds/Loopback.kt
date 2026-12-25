package org.signalguilds.signal_guilds

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import org.signal.ringrtc.CameraControl
import org.webrtc.VideoFrame
import org.webrtc.VideoSink
import java.security.SecureRandom
import java.util.UUID

/**
 * A self-test of the calling glue, with no network and no Signal: two
 * [RtcEngine]s (two RingRTC CallManagers) in this process, each sending its
 * signaling straight into the other in the bridge's JSON, as Dart would pass
 * it on. A calls B; B answers at once, before its RingRTC has rung (so the
 * glue must hold the answer until it rings, or RingRTC drops it); both
 * connect. A muted and deafened as the call was being placed, as while the
 * app asks for the microphone: from its first moment B hears nothing of A
 * and is told, and A plays nothing, until A undoes both. B's engine was left
 * muted, as by a call before, and answering starts it afresh. Then, each step waiting for the one before to show:
 *  - each hears the other (debug builds: LoopbackSound.kt's made-up tones,
 *    in place of the microphones' sound);
 *  - A turns on video, a test pattern of red, green, blue and white quarters
 *    (never a camera), and B's side checks the frames that arrive (their
 *    size, and each quarter's colour);
 *  - A's video says it's a screen share, then that it isn't;
 *  - B deafens: its speaker stops, A's sound still arrives, A still hears
 *    B; then undeafens;
 *  - A mutes: B is told, and hears nothing;
 *  - A hangs up, and both calls end.
 * Host candidates only (hideIp off, no relays), so the media goes over the
 * device's own address. A group call's part: GroupLoopback.kt.
 *
 * Run from Dart (lib/calls.dart: `callLoopback`) by the debug hook
 * `call-loopback`, or at start with `--dart-define=SG_CALL_SELFTEST=true`.
 * The result is logged under the tag SGLoopback too.
 */
object Loopback {
    private const val TAG = "SGLoopback"
    private const val PASSED = "both ended"

    /** Long enough for the tones' pauses (they come every half second). */
    private const val HEARD_MS = 900L

    fun run(context: Context, done: (JSONObject) -> Unit) {
        val main = Handler(Looper.getMainLooper())
        val lock = Any()
        val t0 = System.currentTimeMillis()
        val began = SystemClock.elapsedRealtime()
        val steps = JSONArray()
        val rnd = SecureRandom()
        val a = UUID.randomUUID().toString()
        val b = UUID.randomUUID().toString()
        val keyA = ByteArray(32).also(rnd::nextBytes)
        val keyB = ByteArray(32).also(rnd::nextBytes)
        var finished = false
        var aConnected = false
        var bConnected = false
        var aEnded: String? = null
        var bEnded: String? = null
        var muteHeard = false
        var sharing: Boolean? = null
        // When A's sound last arrived at B, whether or not B plays it.
        var arrivedAt = 0L
        var aSpeaker: Long? = null
        val sound = LoopbackSound.orNull()
        var signals = 0
        // B's view of A's video.
        var videoHeard = false
        var frames = 0
        var size = ""
        var colors: JSONObject? = null
        var colorsOk = false
        lateinit var ea: RtcEngine
        lateinit var eb: RtcEngine

        fun finish(why: String) {
            synchronized(lock) {
                if (finished) return
                finished = true
            }
            val pat = Pattern("quadrants", "", "", VideoSink {})
            val videoOk = videoHeard && frames >= 10 && size == "${pat.width}x${pat.height}" && colorsOk
            val ok = why == PASSED && aConnected && bConnected && aEnded != null && bEnded != null && videoOk
            val r = JSONObject()
                .put("ok", ok)
                .put("why", why)
                .put("a_connected", aConnected)
                .put("b_connected", bConnected)
                .put("a_ended", aEnded ?: JSONObject.NULL)
                .put("b_ended", bEnded ?: JSONObject.NULL)
                .put("mute_heard", muteHeard)
                .put("sound", if (sound != null) "checked" else "not checked: not a debug build")
                .put("video", JSONObject().put("ok", videoOk).put("heard", videoHeard).put("frames", frames).put("size", size)
                    .put("colors", colors ?: JSONObject.NULL))
                .put("signals", signals)
                .put("ms", System.currentTimeMillis() - t0)
                .put("steps", steps)
            DebugLog.i(TAG, "LOOPBACK ${if (ok) "PASS" else "FAIL"} $r")
            // Let RingRTC conclude before the managers close.
            main.postDelayed({
                sound?.stop()
                ea.close()
                eb.close()
                done(r)
            }, 1500)
        }

        fun note(what: String) {
            synchronized(lock) { steps.put("${System.currentTimeMillis() - t0}ms $what") }
            DebugLog.i(TAG, what)
        }

        fun step(who: String, e: JSONObject) {
            synchronized(lock) {
                val what = when (e.optString("event")) {
                    "phase" -> e.optString("phase") + (if (e.has("reason")) "(${e.optString("reason")})" else "")
                    else -> e.optString("event") + "=" + e.opt("on")
                }
                steps.put("${System.currentTimeMillis() - t0}ms $who $what")
                DebugLog.i(TAG, "$who $what")
            }
        }

        /** What [from] sent, as the bridge would hand it to [to]'s side. */
        fun deliver(from: String, s: JSONObject, to: RtcEngine, ours: ByteArray, theirs: ByteArray) {
            if (s.optString("type") != "send") return
            synchronized(lock) { signals++ }
            val j = JSONObject()
                .put("type", "call_signal")
                .put("peer", from)
                .put("device", 1)
                .put("at", System.currentTimeMillis())
                .put("signal", s.getJSONObject("signal"))
                .put("keys", JSONObject().put("ours", RtcEngine.b64(ours)).put("theirs", RtcEngine.b64(theirs)).put("device", 1))
            if (s.has("to_device")) j.put("to_device", s.getInt("to_device"))
            to.received(j)
            // B answers the moment the offer is in: before it rings.
            val sig = s.getJSONObject("signal")
            if (to === eb && sig.optString("kind") == "offer") {
                synchronized(lock) { steps.put("${System.currentTimeMillis() - t0}ms B accepts before ringing") }
                eb.begin(false)
                eb.accept(sig.getString("id"))
            }
        }

        /** The two speakers, each playing just the other side's tone. */
        fun bothHear(): Boolean {
            val h = sound!!.heard(HEARD_MS)
            return h.size == 2 && h.values.all { it.size == 1 } && h.values.flatten().toSet().size == 2
        }

        val script = LoopbackSteps(::note)
        script.step("both connected, B told A's muted") { aConnected && bConnected && muteHeard }
        if (sound != null) {
            // All of the call so far: not a moment of A's sound.
            var since = 0L
            script.step("A muted and deafened from the start: B plays, but nothing of A's; A plays nothing", { since = SystemClock.elapsedRealtime() }) {
                val h = sound.heard(SystemClock.elapsedRealtime() - began)
                h.size == 1 && h.values.single().isEmpty() && SystemClock.elapsedRealtime() - since > 2 * HEARD_MS
            }
        }
        script.step("A unmutes and undeafens", {
            muteHeard = false
            ea.mute(false)
            ea.deafen(false)
        }) { true }
        if (sound != null) script.step("each hears the other") { bothHear() }
        script.step("A's video at B", { ea.setVideo(true, false) }) { videoHeard && frames >= 10 && colorsOk }
        script.step("A's screen share said", { ea.setVideo(true, true) }) { sharing == true }
        script.step("back to A's camera", { ea.setVideo(true, false) }) { sharing == false && videoHeard }
        if (sound != null) {
            script.step("B deafened: its speaker stops, A's sound still arrives, A still hears", { eb.deafen(true) }) {
                val h = sound.heard(HEARD_MS)
                (h.size == 1 && h.values.single().size == 1 && SystemClock.elapsedRealtime() - arrivedAt < HEARD_MS).also {
                    if (it) aSpeaker = h.keys.single()
                }
            }
            script.step("B undeafened: each hears the other again", { eb.deafen(false) }) { bothHear() }
        }
        script.step("A's mute heard", { ea.mute(true) }) { muteHeard }
        if (sound != null) script.step("A muted: B hears nothing, A still hears") {
            val h = sound.heard(HEARD_MS)
            h.size == 2 && h.entries.all { (speaker, tones) -> tones.isEmpty() != (speaker == aSpeaker) }
        }
        script.step("both ended", { ea.hangup() }) { aEnded != null && bEnded != null }

        // A's "camera": the quarters pattern. B's: never on.
        val camA = LocalVideo(context, VideoSink {}).apply { kind = LocalVideo.Kind.PATTERN; patternStyle = "quadrants" }
        val videoA = object : RtcEngine.Video {
            override val camera: CameraControl = camA
            override fun sink(source: String) = VideoSink {}
            override fun callEnded() = camA.detach()
        }
        val camB = LocalVideo(context, VideoSink {})
        /** A frame of A's video at B: its size, and every 5th its colours. */
        fun check(f: VideoFrame) {
            val n = synchronized(lock) {
                frames++
                size = "${f.rotatedWidth}x${f.rotatedHeight}"
                frames
            }
            if (n % 5 != 0) return
            val i420 = f.buffer.toI420() ?: return
            try {
                val w = i420.width
                val h = i420.height
                // BT.601 (limited range) back to RGB, at each quarter's middle.
                fun rgb(x: Int, y: Int): IntArray {
                    val yy = (i420.dataY.get(y * i420.strideY + x).toInt() and 0xff) - 16
                    val u = (i420.dataU.get((y / 2) * i420.strideU + x / 2).toInt() and 0xff) - 128
                    val v = (i420.dataV.get((y / 2) * i420.strideV + x / 2).toInt() and 0xff) - 128
                    fun c(d: Double) = d.toInt().coerceIn(0, 255)
                    return intArrayOf(c(1.164 * yy + 1.596 * v), c(1.164 * yy - 0.392 * u - 0.813 * v), c(1.164 * yy + 2.017 * u))
                }
                val want = mapOf(
                    "top_left" to Triple(w / 4, h / 4, intArrayOf(255, 0, 0)),
                    "top_right" to Triple(3 * w / 4, h / 4, intArrayOf(0, 255, 0)),
                    "bottom_left" to Triple(w / 4, 3 * h / 4, intArrayOf(0, 0, 255)),
                    "bottom_right" to Triple(3 * w / 4, 3 * h / 4, intArrayOf(255, 255, 255)),
                )
                val got = JSONObject()
                var all = true
                for ((name, t) in want) {
                    val px = rgb(t.first, t.second)
                    got.put(name, JSONArray(px.toList()))
                    if ((0..2).any { kotlin.math.abs(px[it] - t.third[it]) > 60 }) all = false
                }
                synchronized(lock) {
                    colors = got
                    colorsOk = all
                }
            } finally {
                i420.release()
            }
        }

        val seen = VideoSink { f -> check(f) }
        val videoB = object : RtcEngine.Video {
            override val camera: CameraControl = camB
            override fun sink(source: String) = if (source == "peer") seen else VideoSink {}
            override fun callEnded() = camB.detach()
        }

        ea = RtcEngine(context, a, object : RtcEngine.Out {
            override fun event(e: JSONObject) {
                step("A", e)
                if (e.optString("event") != "phase") return
                when (e.optString("phase")) {
                    "connected" -> aConnected = true
                    "ended" -> aEnded = e.optString("reason")
                    "rejected" -> finish("A rejected: ${e.optString("reason")}")
                }
            }

            override fun send(s: JSONObject) {
                deliver(a, s, eb, keyB, keyA)
                ea.sent(s.optString("call", "").ifEmpty { null }, true)
            }
        }, hideIp = false, video = videoA)

        eb = RtcEngine(context, b, object : RtcEngine.Out {
            override fun event(e: JSONObject) {
                step("B", e)
                when (e.optString("event")) {
                    "remote_audio" -> if (!e.optBoolean("on")) muteHeard = true
                    "remote_video" -> if (e.optBoolean("on")) videoHeard = true
                    "remote_sharing_screen" -> sharing = e.optBoolean("on")
                    "phase" -> when (e.optString("phase")) {
                        "connected" -> bConnected = true
                        "ended" -> bEnded = e.optString("reason")
                        "rejected" -> finish("B rejected: ${e.optString("reason")}")
                    }
                }
            }

            override fun send(s: JSONObject) {
                deliver(b, s, ea, keyA, keyB)
                eb.sent(s.optString("call", "").ifEmpty { null }, true)
            }
        }, hideIp = false, video = videoB, levels = { _, received -> if (received > 300) arrivedAt = SystemClock.elapsedRealtime() })

        try {
            sound?.start()
            ea.start()
            eb.start()
        } catch (e: Throwable) {
            DebugLog.e(TAG, "couldn't start RingRTC", e)
            done(JSONObject().put("ok", false).put("why", "RingRTC didn't start: $e"))
            return
        }
        eb.mute(true)
        ea.begin(false)
        ea.mute(true)
        ea.deafen(true)
        ea.place(b, 1, null)
        script.run { missing -> finish(if (missing == null) PASSED else "never: $missing") }
    }
}
