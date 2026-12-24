package org.webrtc.audio

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

/**
 * Sound for the calls' self-test (LoopbackSound.kt), in debug builds only.
 * Each microphone's samples are replaced with a tone of its own as WebRTC
 * takes them, and what WebRTC gives each speaker is listened to for those
 * tones. The microphone and speaker are opened as in any call, but nobody's
 * voice goes into the test, and an emulator without a microphone (./dev emu)
 * has sound to send.
 *
 * In WebRTC's package, since the seam it uses (its JNI calls, replaceable
 * for tests) is private to it. Its microphones and speakers go by their
 * native pointers.
 */
internal class MadeUpSound : WebRtcAudioRecord.Natives {
    private val real: WebRtcAudioRecord.Natives = WebRtcAudioRecordJni()
    private val microphones = HashMap<Long, ByteBuffer>()
    private val tones = HashMap<Long, Int>()
    private val speakers = Speakers()

    /** When each tone was last heard, by speaker; and when each last asked for sound. */
    private val heard = HashMap<Long, HashMap<Int, Long>>()
    private val playedAt = HashMap<Long, Long>()

    fun start() {
        WebRtcAudioRecordJni.setInstanceForTesting(this)
        WebRtcAudioTrackJni.setInstanceForTesting(speakers)
    }

    fun stop() {
        WebRtcAudioRecordJni.setInstanceForTesting(null)
        WebRtcAudioTrackJni.setInstanceForTesting(null)
    }

    /** Which tones each speaker still playing has played since [since] (System.nanoTime). */
    @Synchronized
    fun heardSince(since: Long): Map<Long, Set<Int>> =
        playedAt.filterValues { it >= since }.mapValues { (speaker, _) -> heard[speaker].orEmpty().filterValues { it >= since }.keys.toSet() }

    override fun cacheDirectBufferAddress(nativePtr: Long, caller: WebRtcAudioRecord?, buffer: ByteBuffer) {
        synchronized(this) {
            microphones[nativePtr] = buffer
            tones.getOrPut(nativePtr) { TONES[tones.size % TONES.size] }
        }
        real.cacheDirectBufferAddress(nativePtr, caller, buffer)
    }

    override fun dataIsRecorded(nativePtr: Long, caller: WebRtcAudioRecord?, bytes: Int, captureNs: Long) {
        val (buffer, tone) = synchronized(this) { microphones.getValue(nativePtr) to tones.getValue(nativePtr) }
        // On 300 ms, off 200 ms: noise suppression takes a steady tone away.
        val on = System.nanoTime() / 1_000_000 % 500 < 300
        val b = buffer.duplicate().order(ByteOrder.nativeOrder())
        val n = bytes / 2
        for (i in 0 until n) b.putShort(2 * i, if (on) (8000 * sin(angle(tone, i, n))).toInt().toShort() else 0)
        real.dataIsRecorded(nativePtr, caller, bytes, captureNs)
    }

    private inner class Speakers : WebRtcAudioTrack.Natives {
        private val real: WebRtcAudioTrack.Natives = WebRtcAudioTrackJni()
        private val buffers = HashMap<Long, ByteBuffer>()

        override fun cacheDirectBufferAddress(nativePtr: Long, buffer: ByteBuffer) {
            synchronized(this@MadeUpSound) { buffers[nativePtr] = buffer }
            real.cacheDirectBufferAddress(nativePtr, buffer)
        }

        override fun getPlayoutData(nativePtr: Long, bytes: Int) {
            real.getPlayoutData(nativePtr, bytes)
            synchronized(this@MadeUpSound) {
                val now = System.nanoTime()
                playedAt[nativePtr] = now
                val b = buffers.getValue(nativePtr).duplicate().order(ByteOrder.nativeOrder())
                for (t in TONES) if (has(b, bytes / 2, t)) heard.getOrPut(nativePtr) { HashMap() }[t] = now
            }
        }
    }

    private companion object {
        /** In Hz: whole cycles in 10 ms, WebRTC's buffer. */
        val TONES = intArrayOf(500, 1100)

        fun angle(tone: Int, i: Int, n: Int) = 2 * PI * tone * i / (n * 100.0)

        /** Whether [tone] is most of what these 10 ms carry. */
        fun has(b: ByteBuffer, n: Int, tone: Int): Boolean {
            var re = 0.0
            var im = 0.0
            var all = 0.0
            for (i in 0 until n) {
                val v = b.getShort(2 * i).toDouble()
                re += v * cos(angle(tone, i, n))
                im += v * sin(angle(tone, i, n))
                all += v * v
            }
            // A pure tone's re² + im² is n / 2 times its energy.
            return all / n > 200 * 200 && re * re + im * im > 0.6 * all * n / 2
        }
    }
}
