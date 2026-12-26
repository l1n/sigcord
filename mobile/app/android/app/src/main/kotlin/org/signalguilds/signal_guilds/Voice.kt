package org.signalguilds.signal_guilds

import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.UUID

/**
 * The "signal_guilds/audio" channel (see lib/voice.dart): record a voice
 * message as AAC in an .m4a (what Signal's apps send), and play one back.
 * The microphone permission is asked for the first time recording starts.
 */
class Voice(private val app: Context, channel: MethodChannel) {
    private var recorder: MediaRecorder? = null
    private var recording: File? = null
    private var startedAt = 0L
    private var player: MediaPlayer? = null
    private var playing: String? = null

    init {
        channel.setMethodCallHandler { call, result ->
            try {
                when (call.method) {
                    "record" -> record(result)
                    "stopRecord" -> result.success(stopRecord())
                    "cancelRecord" -> {
                        stopRecord()?.let { File(it["path"] as String).delete() }
                        result.success(null)
                    }
                    "play" -> result.success(play(call.argument<String>("path") ?: ""))
                    "pause" -> {
                        player?.takeIf { it.isPlaying }?.pause()
                        result.success(null)
                    }
                    "seek" -> {
                        player?.seekTo(call.argument<Int>("ms") ?: 0)
                        result.success(null)
                    }
                    "status" -> result.success(status())
                    "stop" -> {
                        release()
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            } catch (e: Exception) {
                result.error("audio", e.message ?: e.toString(), null)
            }
        }
    }

    private fun record(result: MethodChannel.Result) {
        if (app.checkSelfPermission(MIC) == PackageManager.PERMISSION_GRANTED) {
            result.success(startRecording())
            return
        }
        Native.ask(app, MIC) { granted ->
            // The press that asked is over by now: report, don't record.
            if (granted) result.success(null) else result.error("denied", "Microphone access is off for sigcord", null)
        }
    }

    private fun startRecording(): String {
        stopRecord()
        release()
        val dir = File(AttachmentProvider.outgoingDir(app), UUID.randomUUID().toString()).apply { mkdirs() }
        val out = File(dir, "voice-message.m4a")
        @Suppress("DEPRECATION")
        val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(app) else MediaRecorder()
        r.setAudioSource(MediaRecorder.AudioSource.MIC)
        r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        r.setAudioChannels(1)
        r.setAudioSamplingRate(44100)
        r.setAudioEncodingBitRate(64000)
        r.setOutputFile(out.path)
        r.prepare()
        r.start()
        recorder = r
        recording = out
        startedAt = SystemClock.elapsedRealtime()
        return out.path
    }

    private fun stopRecord(): Map<String, Any>? {
        val r = recorder ?: return null
        val file = recording
        val ms = SystemClock.elapsedRealtime() - startedAt
        recorder = null
        recording = null
        val ok = try {
            r.stop()
            true
        } catch (e: RuntimeException) {
            false // stopped before any audio arrived
        } finally {
            r.release()
        }
        if (file == null) return null
        if (!ok) {
            file.delete()
            return null
        }
        return mapOf("path" to file.path, "ms" to ms)
    }

    private fun play(path: String): Map<String, Any> {
        val p = player
        if (p != null && playing == path) {
            if (!p.isPlaying) p.start()
            return status()
        }
        release()
        val f = File(path)
        if (!f.isFile || !f.canonicalPath.startsWith(app.cacheDir.canonicalPath)) throw IllegalArgumentException("not a cached file")
        val mp = MediaPlayer()
        mp.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
        mp.setDataSource(f.path)
        mp.prepare()
        mp.setOnCompletionListener { it.seekTo(0) }
        mp.start()
        player = mp
        playing = path
        return status()
    }

    private fun status(): Map<String, Any> {
        val p = player ?: return mapOf("playing" to false, "position" to 0, "duration" to 0, "path" to "")
        return mapOf("playing" to p.isPlaying, "position" to p.currentPosition, "duration" to p.duration, "path" to (playing ?: ""))
    }

    private fun release() {
        player?.release()
        player = null
        playing = null
    }

    companion object {
        const val MIC = "android.permission.RECORD_AUDIO"
    }
}
