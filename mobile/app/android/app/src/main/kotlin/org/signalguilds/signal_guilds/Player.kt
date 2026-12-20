package org.signalguilds.signal_guilds

import android.content.Context
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.view.Surface
import io.flutter.plugin.common.MethodChannel
import io.flutter.view.TextureRegistry
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * The "signal_guilds/player" channel (lib/player.dart; DESIGN.md, Videos
 * and GIFs): our own video player, the platform's MediaPlayer decoding
 * (on its own threads) into a Flutter texture. Only files in our own data
 * (the core's play/ folder), never one another app gave us.
 *
 * "create" {path, loop, muted, play} → texture id; "play", "pause",
 * "seek" {ms}, "mute" {on}, "release" by {id}; "state" {id} →
 * {ready, failed, playing, ended, position_ms, duration_ms}.
 * "probe" {path, max} → {png (the first frame, at most max px), width,
 * height (upright), duration_ms}, read off the main thread.
 * Main thread, as the engine's channels are.
 */
class Player(private val context: Context, channel: MethodChannel, private val textures: TextureRegistry) {
    private val players = HashMap<Long, One>()
    private val probes = HandlerThread("sg-player-probe").apply { start() }
    private val probeHandler = Handler(probes.looper)
    private val main = Handler(Looper.getMainLooper())

    init {
        channel.setMethodCallHandler { call, result ->
            val id = (call.argument<Number>("id"))?.toLong()
            val p = id?.let { players[it] }
            when (call.method) {
                "create" -> {
                    val path = call.argument<String>("path")
                    if (path == null || !ours(path)) return@setMethodCallHandler result.error("not_ours", "only our own files play here", null)
                    try {
                        val one = One(path, call.argument<Boolean>("loop") == true, call.argument<Boolean>("muted") == true, call.argument<Boolean>("play") == true)
                        players[one.id] = one
                        result.success(one.id)
                    } catch (e: Exception) {
                        result.error("player", e.message, null)
                    }
                }
                "play" -> { p?.play(); result.success(null) }
                "pause" -> { p?.pause(); result.success(null) }
                "seek" -> { p?.seek((call.argument<Number>("ms") ?: 0).toInt()); result.success(null) }
                "mute" -> { p?.mute(call.argument<Boolean>("on") == true); result.success(null) }
                "release" -> { id?.let { players.remove(it) }?.release(); result.success(null) }
                "state" -> result.success(p?.state())
                "probe" -> {
                    val path = call.argument<String>("path")
                    val max = (call.argument<Number>("max") ?: 640).toInt()
                    if (path == null || !ours(path)) return@setMethodCallHandler result.error("not_ours", "only our own files play here", null)
                    probeHandler.post {
                        val r = try { probe(path, max) } catch (e: Exception) { null }
                        main.post { if (r == null) result.error("probe", "can't read this video", null) else result.success(r) }
                    }
                }
                else -> result.notImplemented()
            }
        }
    }

    /** A file in this app's own storage (the core writes players' copies there). */
    private fun ours(path: String): Boolean {
        val f = File(path)
        return f.isFile && f.canonicalPath.startsWith(File(context.applicationInfo.dataDir).canonicalPath + File.separator)
    }

    inner class One(path: String, private val loop: Boolean, muted: Boolean, private var want: Boolean) {
        private val entry: TextureRegistry.SurfaceTextureEntry = textures.createSurfaceTexture()
        private val surface = Surface(entry.surfaceTexture())
        private val mp = MediaPlayer()
        val id get() = entry.id()
        private var ready = false
        private var failed = false
        private var ended = false
        private var muted = muted

        init {
            // Plays through the media stream, like any video; a muted one
            // (a GIF) makes no sound at all.
            mp.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
            mp.setDataSource(path)
            mp.setSurface(surface)
            mp.isLooping = loop
            if (muted) mp.setVolume(0f, 0f)
            mp.setOnVideoSizeChangedListener { _, w, h -> if (w > 0 && h > 0) entry.surfaceTexture().setDefaultBufferSize(w, h) }
            mp.setOnPreparedListener {
                ready = true
                if (want) it.start() else it.seekTo(0) // the first frame, shown
            }
            mp.setOnCompletionListener { if (!loop) ended = true }
            mp.setOnErrorListener { _, _, _ -> failed = true; true }
            mp.prepareAsync()
        }

        fun play() {
            want = true
            if (!ready) return
            if (ended) { mp.seekTo(0); ended = false }
            mp.start()
        }

        fun pause() {
            want = false
            if (ready && mp.isPlaying) mp.pause()
        }

        fun seek(ms: Int) {
            if (!ready) return
            ended = false
            if (android.os.Build.VERSION.SDK_INT >= 26) mp.seekTo(ms.toLong(), MediaPlayer.SEEK_CLOSEST) else mp.seekTo(ms)
        }

        fun mute(on: Boolean) {
            muted = on
            val v = if (on) 0f else 1f
            mp.setVolume(v, v)
        }

        fun state(): Map<String, Any> = mapOf(
            "ready" to ready,
            "failed" to failed,
            "playing" to (ready && mp.isPlaying),
            "ended" to ended,
            "muted" to muted,
            "position_ms" to (if (ready) mp.currentPosition else 0),
            "duration_ms" to (if (ready) mp.duration.coerceAtLeast(0) else 0),
        )

        fun release() {
            try { mp.stop() } catch (_: Exception) {}
            mp.release()
            surface.release()
            entry.release()
        }
    }

    /** A video's upright size, length and first frame (PNG, at most [max] px). */
    private fun probe(path: String, max: Int): Map<String, Any>? {
        val r = MediaMetadataRetriever()
        try {
            r.setDataSource(path)
            var w = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            var h = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            val rot = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
            if (rot == 90 || rot == 270) { val t = w; w = h; h = t }
            val ms = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
            val out = HashMap<String, Any>()
            out["width"] = w
            out["height"] = h
            out["duration_ms"] = ms
            r.getFrameAtTime(0)?.let { frame ->
                val k = minOf(1f, max.toFloat() / maxOf(frame.width, frame.height).coerceAtLeast(1))
                val shown = if (k < 1f) Bitmap.createScaledBitmap(frame, (frame.width * k).toInt().coerceAtLeast(1), (frame.height * k).toInt().coerceAtLeast(1), true) else frame
                val png = ByteArrayOutputStream()
                shown.compress(Bitmap.CompressFormat.PNG, 100, png)
                out["png"] = png.toByteArray()
            }
            return out
        } finally {
            r.release()
        }
    }
}
