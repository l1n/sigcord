package org.signalguilds.signal_guilds

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.media.projection.MediaProjection
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import io.flutter.view.TextureRegistry
import org.json.JSONObject
import org.signal.ringrtc.CameraControl
import org.webrtc.Camera2Enumerator
import org.webrtc.CameraVideoCapturer
import org.webrtc.CapturerObserver
import org.webrtc.EglBase
import org.webrtc.EglRenderer
import org.webrtc.GlRectDrawer
import org.webrtc.JavaI420Buffer
import org.webrtc.ScreenCapturerAndroid
import org.webrtc.SurfaceTextureHelper
import org.webrtc.VideoCapturer
import org.webrtc.VideoFrame
import org.webrtc.VideoSink
import org.webrtc.YuvHelper
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.abs

/**
 * Video for calls (see lib/video.dart): each tile is a Flutter texture
 * (a SurfaceTexture) that WebRTC's EglRenderer draws frames into, on the GL
 * context RingRTC decodes with. Frames come by source: "local" (ours, from
 * [LocalVideo]), "peer" (the 1:1 call's other side), "demux:<n>" (a device
 * in the group call) and "pattern:<name>" (a test pattern, for the demo).
 * Each source is a [Hub] that hands its frames to every texture showing it.
 *
 * No camera is ever opened for the demo or the self-test: [Pattern] draws
 * their pictures.
 */
class CallVideo(
    private val app: Context,
    private val textures: TextureRegistry,
    private val event: (JSONObject) -> Unit,
) : RtcEngine.Video {
    private val main = Handler(Looper.getMainLooper())
    private val hubs = HashMap<String, Hub>()
    private val views = HashMap<Long, View>()
    private val patterns = HashMap<String, Pattern>()

    /** Our camera, screen or test pattern, into calls and our preview. */
    val local = LocalVideo(app, hub("local"))

    override val camera: CameraControl get() = local
    override fun sink(source: String): VideoSink = hub(source)
    override fun callEnded() = local.detach()

    /** One source's frames, to every texture showing it. */
    class Hub : VideoSink {
        val views = CopyOnWriteArrayList<View>()
        override fun onFrame(frame: VideoFrame) {
            for (v in views) v.onFrame(frame)
        }
    }

    /** A Flutter texture showing a source. */
    inner class View(val source: String, private val entry: TextureRegistry.SurfaceTextureEntry) {
        private val renderer = EglRenderer("sg-video-${entry.id()}")
        @Volatile private var w = 0
        @Volatile private var h = 0
        val id get() = entry.id()

        init {
            entry.surfaceTexture().setDefaultBufferSize(16, 16)
            renderer.init(RtcEngine.eglBase().eglBaseContext, EglBase.CONFIG_PLAIN, GlRectDrawer())
            renderer.createEglSurface(entry.surfaceTexture())
        }

        fun onFrame(f: VideoFrame) {
            val rw = f.rotatedWidth
            val rh = f.rotatedHeight
            if (rw != w || rh != h) {
                w = rw
                h = rh
                entry.surfaceTexture().setDefaultBufferSize(rw, rh)
                main.post { event(JSONObject().put("type", "video_size").put("texture", entry.id()).put("width", rw).put("height", rh)) }
            }
            renderer.onFrame(f)
        }

        fun release() {
            renderer.release()
            entry.release()
        }
    }

    @Synchronized
    private fun hub(source: String): Hub = hubs.getOrPut(source) { Hub() }

    /** A texture showing [source] (a test pattern as [pattern] says). Main thread. */
    fun create(source: String, pattern: JSONObject?): Long {
        RtcEngine.initialize(app)
        val v = View(source, textures.createSurfaceTexture())
        views[v.id] = v
        hub(source).views.add(v)
        if (source.startsWith("pattern:") && pattern != null && source !in patterns) {
            patterns[source] = Pattern(
                pattern.optString("style", "camera"),
                pattern.optString("label"),
                pattern.optString("seed", source),
                hub(source),
            ).also { it.start() }
        }
        return v.id
    }

    /** Main thread. */
    fun release(id: Long) {
        val v = views.remove(id) ?: return
        val hub = hub(v.source)
        hub.views.remove(v)
        v.release()
        if (hub.views.isEmpty()) patterns.remove(v.source)?.stop()
    }
}

/**
 * Made-up video (the demo, the self-test): a picture drawn with Android's
 * Canvas, converted to I420, a few times a second. "camera": a soft
 * coloured backdrop from [seed] with a light moving across it and [label];
 * "screen": a window of text and a chart; "quadrants": red, green, blue and
 * white quarters, for checking what arrives.
 */
class Pattern(
    private val style: String,
    private val label: String,
    private val seed: String,
    private val out: VideoSink,
) {
    val width = when (style) { "screen" -> 1280; "quadrants" -> 320; else -> 640 }
    // 16:9 for the check: RingRTC crops what a camera sends to that.
    val height = when (style) { "screen" -> 720; "quadrants" -> 180; else -> 480 }
    private val fps = if (style == "screen") 5 else 15
    private var thread: HandlerThread? = null
    @Volatile private var running = false
    private val t0 = SystemClock.elapsedRealtime()

    private val bitmap by lazy { Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888) }
    private val rgba by lazy { ByteBuffer.allocateDirect(width * height * 4) }
    private val hue = (abs(seed.hashCode()) % 360).toFloat()

    @Synchronized
    fun start() {
        if (running) return
        running = true
        val t = HandlerThread("sg-pattern").also { it.start() }
        thread = t
        val h = Handler(t.looper)
        val tick = object : Runnable {
            override fun run() {
                if (!running) return
                try {
                    frame()
                } catch (e: Throwable) {
                    DebugLog.w(RtcEngine.TAG, "test pattern", e)
                }
                h.postDelayed(this, 1000L / fps)
            }
        }
        h.post(tick)
    }

    /** Stops; no frame comes after this returns. */
    fun stop() {
        val t = synchronized(this) {
            running = false
            thread.also { thread = null }
        } ?: return
        t.quitSafely()
        if (Thread.currentThread() !== t) t.join(1000)
    }

    private fun frame() {
        val ms = SystemClock.elapsedRealtime() - t0
        draw(Canvas(bitmap), ms)
        rgba.rewind()
        bitmap.copyPixelsToBuffer(rgba)
        rgba.rewind()
        val buf = JavaI420Buffer.allocate(width, height)
        // Android's ARGB_8888 is R, G, B, A in memory: libyuv's "ABGR".
        YuvHelper.ABGRToI420(rgba, width * 4, buf.dataY, buf.strideY, buf.dataU, buf.strideU, buf.dataV, buf.strideV, width, height)
        val f = VideoFrame(buf, 0, SystemClock.elapsedRealtimeNanos())
        if (running) out.onFrame(f)
        f.release()
    }

    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    private fun draw(c: Canvas, ms: Long) {
        when (style) {
            "quadrants" -> {
                val w2 = width / 2f
                val h2 = height / 2f
                paint.shader = null
                for ((r, color) in listOf(
                    RectF(0f, 0f, w2, h2) to Color.RED, RectF(w2, 0f, width.toFloat(), h2) to Color.GREEN,
                    RectF(0f, h2, w2, height.toFloat()) to Color.BLUE, RectF(w2, h2, width.toFloat(), height.toFloat()) to Color.WHITE,
                )) {
                    paint.color = color
                    c.drawRect(r, paint)
                }
            }
            "screen" -> screen(c, ms)
            else -> camera(c, ms)
        }
    }

    private fun hsv(h: Float, s: Float, v: Float) = Color.HSVToColor(floatArrayOf((h + 360) % 360, s, v))

    private fun camera(c: Canvas, ms: Long) {
        val w = width.toFloat()
        val h = height.toFloat()
        paint.shader = LinearGradient(0f, 0f, w, h, hsv(hue, 0.55f, 0.55f), hsv(hue + 40, 0.65f, 0.22f), Shader.TileMode.CLAMP)
        c.drawRect(0f, 0f, w, h, paint)
        // A light drifting across, so it's plainly moving.
        val x = (((ms / 16) % (width + 200)) - 100).toFloat()
        paint.shader = RadialGradient(x, h * 0.45f, h * 0.45f, Color.argb(110, 255, 255, 255), Color.argb(0, 255, 255, 255), Shader.TileMode.CLAMP)
        c.drawRect(0f, 0f, w, h, paint)
        paint.shader = null
        // Head and shoulders, as a camera would frame someone.
        paint.color = Color.argb(70, 0, 0, 0)
        c.drawCircle(w / 2, h * 0.42f, h * 0.17f, paint)
        c.drawRoundRect(RectF(w / 2 - h * 0.3f, h * 0.64f, w / 2 + h * 0.3f, h * 1.1f), h * 0.2f, h * 0.2f, paint)
        paint.color = Color.WHITE
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textAlign = Paint.Align.CENTER
        paint.textSize = h * 0.12f
        c.drawText(label.ifEmpty { "Camera" }, w / 2, h * 0.47f, paint)
        // Colour bars along the bottom, and what this is.
        val bars = intArrayOf(Color.WHITE, Color.YELLOW, Color.CYAN, Color.GREEN, Color.MAGENTA, Color.RED, Color.BLUE)
        val bw = w / bars.size
        for ((i, col) in bars.withIndex()) {
            paint.color = col
            c.drawRect(i * bw, h - h * 0.035f, (i + 1) * bw, h, paint)
        }
        paint.color = Color.argb(200, 255, 255, 255)
        paint.typeface = Typeface.MONOSPACE
        paint.textAlign = Paint.Align.LEFT
        paint.textSize = h * 0.045f
        val s = ms / 1000
        c.drawText("TEST PATTERN  %02d:%02d".format(s / 60, s % 60), h * 0.04f, h - h * 0.06f, paint)
    }

    private fun screen(c: Canvas, ms: Long) {
        val w = width.toFloat()
        val h = height.toFloat()
        paint.shader = null
        paint.color = Color.rgb(30, 31, 35)
        c.drawRect(0f, 0f, w, h, paint)
        // A window: title bar, its title, three dots.
        val win = RectF(w * 0.05f, h * 0.07f, w * 0.95f, h * 0.93f)
        paint.color = Color.rgb(43, 45, 49)
        c.drawRoundRect(win, 14f, 14f, paint)
        paint.color = Color.rgb(56, 58, 64)
        c.drawRoundRect(RectF(win.left, win.top, win.right, win.top + 44f), 14f, 14f, paint)
        c.drawRect(win.left, win.top + 30f, win.right, win.top + 44f, paint)
        for ((i, col) in listOf(Color.rgb(237, 106, 94), Color.rgb(245, 191, 79), Color.rgb(98, 197, 84)).withIndex()) {
            paint.color = col
            c.drawCircle(win.left + 24f + i * 22f, win.top + 22f, 7f, paint)
        }
        paint.color = Color.rgb(219, 222, 225)
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textAlign = Paint.Align.CENTER
        paint.textSize = 20f
        c.drawText(label.ifEmpty { "Screen" }, w / 2, win.top + 29f, paint)
        // A heading, rows of "text", and a bar chart.
        paint.textAlign = Paint.Align.LEFT
        paint.textSize = 40f
        paint.color = Color.WHITE
        c.drawText("Quarterly plan", win.left + 40f, win.top + 110f, paint)
        val rnd = java.util.Random(seed.hashCode().toLong())
        paint.color = Color.rgb(148, 155, 164)
        for (i in 0 until 9) {
            val y = win.top + 150f + i * 34f
            c.drawRoundRect(RectF(win.left + 40f, y, win.left + 40f + 180f + rnd.nextInt(300), y + 14f), 7f, 7f, paint)
        }
        val chart = RectF(win.left + win.width() * 0.6f, win.top + 140f, win.right - 40f, win.bottom - 50f)
        val accent = intArrayOf(Color.rgb(88, 101, 242), Color.rgb(35, 165, 89), Color.rgb(240, 178, 50), Color.rgb(242, 63, 67), Color.rgb(235, 69, 158))
        val n = accent.size
        val gap = chart.width() / (n * 2f)
        for (i in 0 until n) {
            paint.color = accent[i]
            val v = 0.3f + 0.6f * ((rnd.nextInt(100) + i * 13) % 100) / 100f
            val left = chart.left + gap / 2 + i * 2 * gap
            c.drawRoundRect(RectF(left, chart.bottom - chart.height() * v, left + gap * 1.4f, chart.bottom), 6f, 6f, paint)
        }
        // A pointer that moves, and what this is.
        val px = win.left + 60f + ((ms / 10) % (win.width().toLong() - 120)).toFloat()
        paint.color = Color.WHITE
        val path = android.graphics.Path().apply {
            moveTo(px, h * 0.6f); lineTo(px, h * 0.6f + 30f); lineTo(px + 8f, h * 0.6f + 23f); lineTo(px + 20f, h * 0.6f + 22f); close()
        }
        c.drawPath(path, paint)
        paint.typeface = Typeface.MONOSPACE
        paint.textSize = 18f
        paint.color = Color.argb(170, 255, 255, 255)
        c.drawText("TEST PATTERN", win.left + 40f, win.bottom - 20f, paint)
    }
}

/**
 * What we send: the camera (Camera2, front first), the screen
 * (MediaProjection) or a test pattern. RingRTC asks for it as a
 * [CameraControl]: [initCapturer] hands us the call's video source, and a
 * 1:1 call switches us on and off with [setEnabled] (group calls through
 * Calls.kt). Our preview gets every frame too.
 */
class LocalVideo(private val app: Context, private val preview: VideoSink) : CameraControl {
    enum class Kind { CAMERA, PATTERN, SCREEN }

    @Volatile var kind = Kind.CAMERA
    /** A pattern's look ("camera" or "screen") and words. */
    @Volatile var patternStyle = "camera"
    @Volatile var patternLabel = "You"
    /** The MediaProjection permission (for [Kind.SCREEN]). */
    @Volatile var screenIntent: Intent? = null
    /** The screen share stopped by itself (the system's Stop). */
    @Volatile var onScreenStopped: (() -> Unit)? = null
    @Volatile var front = true
        private set

    private val lock = Any()
    private var ringrtc: CapturerObserver? = null
    private var on = false
    private var capturer: VideoCapturer? = null
    private var helper: SurfaceTextureHelper? = null
    private var pattern: Pattern? = null

    /** Reactions drawn into what we send, and so into our preview (VideoReactions.kt). */
    val reactions = VideoReactions()

    private val fork = object : CapturerObserver {
        override fun onCapturerStarted(ok: Boolean) {
            synchronized(lock) { ringrtc?.onCapturerStarted(ok) }
        }

        override fun onCapturerStopped() {
            synchronized(lock) { ringrtc?.onCapturerStopped() }
        }

        override fun onFrameCaptured(frame: VideoFrame) {
            val f = reactions.draw(frame)
            preview.onFrame(f)
            synchronized(lock) { ringrtc?.onFrameCaptured(f) }
            if (f !== frame) f.release()
        }
    }

    val isOn get() = synchronized(this) { on }

    override fun hasCapturer() = true

    override fun initCapturer(observer: CapturerObserver) {
        synchronized(lock) { ringrtc = observer }
    }

    override fun setEnabled(enable: Boolean) {
        try {
            if (enable) start() else stop()
        } catch (e: Exception) {
            // Said in start(); the call goes on without our video.
        }
    }

    override fun flip() = flip {}

    override fun setOrientation(orientation: Int?) {}

    /** The call's over: nothing more goes into its (disposed) source. */
    fun detach() {
        stop()
        synchronized(lock) { ringrtc = null }
    }

    @Synchronized
    fun start() {
        if (on) return
        on = true
        try {
            when (kind) {
                Kind.PATTERN -> pattern = Pattern(patternStyle, patternLabel, "you", VideoSink { fork.onFrameCaptured(it) }).also { it.start() }
                Kind.CAMERA -> camera()
                Kind.SCREEN -> screen()
            }
        } catch (e: Exception) {
            DebugLog.w(RtcEngine.TAG, "no video: ${e.message}", e)
            stop()
            throw e
        }
    }

    @Synchronized
    fun stop() {
        reactions.clear()
        if (!on) return
        on = false
        pattern?.stop()
        pattern = null
        capturer?.let {
            try {
                it.stopCapture()
            } catch (_: InterruptedException) {
            }
            it.dispose()
        }
        capturer = null
        helper?.dispose()
        helper = null
    }

    /** The other camera; [done] says whether it's the front one. */
    fun flip(done: (Boolean) -> Unit) {
        val c = synchronized(this) { capturer as? CameraVideoCapturer }
        if (c == null) {
            front = !front
            return done(front)
        }
        c.switchCamera(object : CameraVideoCapturer.CameraSwitchHandler {
            override fun onCameraSwitchDone(isFront: Boolean) {
                front = isFront
                done(isFront)
            }

            override fun onCameraSwitchError(error: String?) {
                DebugLog.w(RtcEngine.TAG, "flip: $error")
                done(front)
            }
        })
    }

    private fun camera() {
        if (!Camera2Enumerator.isSupported(app)) throw IllegalStateException("no camera here")
        val e = Camera2Enumerator(app)
        val names = e.deviceNames
        val name = names.firstOrNull { e.isFrontFacing(it) == front } ?: names.firstOrNull() ?: throw IllegalStateException("no camera here")
        front = e.isFrontFacing(name)
        val h = SurfaceTextureHelper.create("sg-camera", RtcEngine.eglBase().eglBaseContext)
        val c = e.createCapturer(name, null)
        c.initialize(h, app, fork)
        c.startCapture(1280, 720, 30)
        helper = h
        capturer = c
    }

    private fun screen() {
        val intent = screenIntent ?: throw IllegalStateException("no screen capture permission")
        val c = ScreenCapturerAndroid(intent, object : MediaProjection.Callback() {
            override fun onStop() {
                onScreenStopped?.invoke()
            }
        })
        val h = SurfaceTextureHelper.create("sg-screen", RtcEngine.eglBase().eglBaseContext)
        c.initialize(h, app, fork)
        // The screen's shape, its longer side at most 1280.
        val dm = app.resources.displayMetrics
        val scale = minOf(1f, 1280f / maxOf(dm.widthPixels, dm.heightPixels))
        c.startCapture((dm.widthPixels * scale).toInt() and 1.inv(), (dm.heightPixels * scale).toInt() and 1.inv(), 15)
        helper = h
        capturer = c
    }
}
