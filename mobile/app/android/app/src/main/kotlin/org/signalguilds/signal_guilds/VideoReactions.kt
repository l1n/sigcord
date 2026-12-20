package org.signalguilds.signal_guilds

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.SystemClock
import org.webrtc.JavaI420Buffer
import org.webrtc.VideoFrame
import org.webrtc.YuvHelper
import kotlin.math.PI
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Reactions drawn into our own video, as Google Meet does (a 1:1 call has
 * no reactions of its own): an emoji floats up from the bottom of the
 * picture and fades, for [LIFE_MS]. It's in the pixels we send, so whoever
 * we call sees it in any app, and our preview shows it too. The emoji is
 * Twemoji's PNG (from Dart), decoded to a Bitmap once.
 *
 * Frames pass through untouched unless a reaction is on. While one is, each
 * frame is read as I420 (a camera's or screen's texture costs a GPU read; a
 * test pattern's is I420 already), copied, and the emoji blended into the
 * copy's planes, turned for the frame's rotation so it's upright as shown.
 * The same motion as the desktop's (apps/desktop/src/video_reactions.rs).
 */
class VideoReactions {
    /** An emoji at one size, as Y, U, V and alpha (video-range BT.601, as WebRTC's I420). */
    private class Planes(val side: Int, val y: ByteArray, val u: ByteArray, val v: ByteArray, val a: ByteArray)

    private class Live(val emoji: Bitmap, val start: Long, val lane: Float) {
        @Volatile var planes: Planes? = null
    }

    private val live = ArrayList<Live>()
    private var count = 0

    /** Float [png] (an emoji's picture) up our video. False: it isn't a picture. */
    fun add(png: ByteArray): Boolean {
        val bmp = BitmapFactory.decodeByteArray(png, 0, png.size) ?: return false
        synchronized(this) {
            val now = SystemClock.elapsedRealtime()
            live.removeAll { now - it.start >= LIFE_MS }
            if (live.size >= MAX) live.removeAt(0)
            live.add(Live(bmp, now, LANES[count++ % LANES.size]))
        }
        return true
    }

    @Synchronized
    fun clear() = live.clear()

    /**
     * [frame] with what's live drawn in: a new frame (the caller releases
     * it), or [frame] itself when there's nothing to draw.
     */
    fun draw(frame: VideoFrame): VideoFrame {
        val now = SystemClock.elapsedRealtime()
        val on = synchronized(this) {
            live.removeAll { now - it.start >= LIFE_MS }
            if (live.isEmpty()) return frame
            live.toList()
        }
        val src = frame.buffer.toI420() ?: return frame
        var out: JavaI420Buffer? = null
        return try {
            val w = src.width
            val h = src.height
            val o = JavaI420Buffer.allocate(w, h)
            out = o
            YuvHelper.I420Copy(
                src.dataY, src.strideY, src.dataU, src.strideU, src.dataV, src.strideV,
                o.dataY, o.strideY, o.dataU, o.strideU, o.dataV, o.strideV, w, h,
            )
            for (r in on) blend(o, frame.rotation, r, now)
            VideoFrame(o, frame.rotation, frame.timestampNs)
        } catch (e: Exception) {
            DebugLog.w(RtcEngine.TAG, "reaction not drawn: ${e.message}")
            out?.release()
            frame
        } finally {
            src.release()
        }
    }

    private fun blend(buf: JavaI420Buffer, rotation: Int, r: Live, now: Long) {
        val bw = buf.width
        val bh = buf.height
        val rot = ((rotation % 360) + 360) % 360
        val turned = rot == 90 || rot == 270
        // The picture as shown (rotated), where the emoji is placed.
        val dw = if (turned) bh else bw
        val dh = if (turned) bw else bh
        val p = place(now - r.start, r.lane, dw, dh) ?: return
        val s = planes(r, p.side)
        val alpha = p.alpha
        // The emoji's square, in the buffer's own coordinates.
        val (x0, x1, y0, y1) = when (rot) {
            90 -> intArrayOf(p.top, p.top + s.side, bh - p.left - s.side, bh - p.left)
            180 -> intArrayOf(bw - p.left - s.side, bw - p.left, bh - p.top - s.side, bh - p.top)
            270 -> intArrayOf(bw - p.top - s.side, bw - p.top, p.left, p.left + s.side)
            else -> intArrayOf(p.left, p.left + s.side, p.top, p.top + s.side)
        }.let { b -> intArrayOf(max(0, b[0]), min(bw, b[1]), max(0, b[2]), min(bh, b[3])) }
        if (x0 >= x1 || y0 >= y1) return

        /** Where buffer pixel (x, y) is in the emoji, or -1. */
        fun at(x: Int, y: Int): Int {
            val dx: Int
            val dy: Int
            when (rot) {
                90 -> { dx = bh - 1 - y; dy = x }
                180 -> { dx = bw - 1 - x; dy = bh - 1 - y }
                270 -> { dx = y; dy = bw - 1 - x }
                else -> { dx = x; dy = y }
            }
            val sx = dx - p.left
            val sy = dy - p.top
            return if (sx < 0 || sy < 0 || sx >= s.side || sy >= s.side) -1 else sy * s.side + sx
        }

        fun mix(plane: java.nio.ByteBuffer, i: Int, value: Byte, a: Float) {
            val d = plane.get(i).toInt() and 0xff
            val v = value.toInt() and 0xff
            plane.put(i, (d + (v - d) * a).roundToInt().coerceIn(0, 255).toByte())
        }

        val yp = buf.dataY
        val ys = buf.strideY
        for (y in y0 until y1) for (x in x0 until x1) {
            val i = at(x, y)
            if (i < 0) continue
            val a = (s.a[i].toInt() and 0xff) * alpha / 255f
            if (a > 0f) mix(yp, y * ys + x, s.y[i], a)
        }
        // Chroma: one sample per 2×2, taken at its top-left pixel.
        val up = buf.dataU
        val vp = buf.dataV
        val us = buf.strideU
        val vs = buf.strideV
        for (cy in y0 / 2..(y1 - 1) / 2) for (cx in x0 / 2..(x1 - 1) / 2) {
            val i = at(cx * 2, cy * 2)
            if (i < 0) continue
            val a = (s.a[i].toInt() and 0xff) * alpha / 255f
            if (a <= 0f) continue
            mix(up, cy * us + cx, s.u[i], a)
            mix(vp, cy * vs + cx, s.v[i], a)
        }
    }

    /** The emoji at [side] pixels, made once per size. */
    private fun planes(r: Live, side: Int): Planes {
        r.planes?.takeIf { it.side == side }?.let { return it }
        val scaled = Bitmap.createScaledBitmap(r.emoji, side, side, true)
        val px = IntArray(side * side)
        scaled.getPixels(px, 0, side, 0, 0, side, side)
        if (scaled !== r.emoji) scaled.recycle()
        val y = ByteArray(px.size)
        val u = ByteArray(px.size)
        val v = ByteArray(px.size)
        val a = ByteArray(px.size)
        for ((i, c) in px.withIndex()) {
            val rr = (c shr 16) and 0xff
            val gg = (c shr 8) and 0xff
            val bb = c and 0xff
            a[i] = (c ushr 24).toByte()
            y[i] = (16 + (65.481f * rr + 128.553f * gg + 24.966f * bb) / 255f).roundToInt().coerceIn(0, 255).toByte()
            u[i] = (128 + (-37.797f * rr - 74.203f * gg + 112f * bb) / 255f).roundToInt().coerceIn(0, 255).toByte()
            v[i] = (128 + (112f * rr - 93.786f * gg - 18.214f * bb) / 255f).roundToInt().coerceIn(0, 255).toByte()
        }
        return Planes(side, y, u, v, a).also { r.planes = it }
    }

    /** Where a reaction is in a [w]×[h] picture: its square's corner and side, and how opaque. */
    private class Place(val left: Int, val top: Int, val side: Int, val alpha: Float)

    companion object {
        /** How long a reaction shows. */
        const val LIFE_MS = 2500L
        /** At most this many at once (the oldest goes). */
        private const val MAX = 6
        /** Across the picture, so ones close together don't sit on each other. */
        private val LANES = floatArrayOf(0.12f, 0.62f, 0.32f, 0.82f, 0.22f, 0.72f)

        private fun place(age: Long, lane: Float, w: Int, h: Int): Place? {
            if (age < 0 || age >= LIFE_MS || w < 2 || h < 2) return null
            val p = age.toFloat() / LIFE_MS
            val side = min(min(w, h), max(8, (min(w, h) * 0.22f).toInt()))
            val ease = 1 - (1 - p) * (1 - p) * (1 - p)
            val sway = sin(p * 2 * PI).toFloat() * side * 0.12f
            val left = (lane * (w - side) + sway).roundToInt().coerceIn(0, w - side)
            val top = (h - side - side * 0.1f - h * 0.45f * ease).roundToInt().coerceIn(0, h - side)
            val alpha = min(1f, p / 0.08f) * (if (p < 0.7f) 1f else (1 - p) / 0.3f)
            return Place(left, top, side, alpha)
        }
    }
}
