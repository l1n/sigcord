package org.signalguilds.signal_guilds

/**
 * The self-test's made-up sound (Loopback.kt): a tone from each microphone,
 * and which tones each speaker plays. Its other half is in debug builds only
 * (src/debug, org.webrtc.audio.MadeUpSound); without it, null, and the
 * self-test says it checked no sound.
 */
class LoopbackSound private constructor(private val made: Any) {
    private fun call(name: String) {
        made.javaClass.getMethod(name).invoke(made)
    }

    fun start() = call("start")
    fun stop() = call("stop")

    /** Each speaker playing in the last [ms], and the tones in it. */
    @Suppress("UNCHECKED_CAST")
    fun heard(ms: Long): Map<Long, Set<Int>> =
        made.javaClass.getMethod("heardSince", Long::class.java).invoke(made, System.nanoTime() - ms * 1_000_000) as Map<Long, Set<Int>>

    companion object {
        fun orNull(): LoopbackSound? = try {
            LoopbackSound(Class.forName("org.webrtc.audio.MadeUpSound").getDeclaredConstructor().newInstance())
        } catch (_: ClassNotFoundException) {
            null
        }
    }
}

/** The self-tests' script: steps one after another, each until it shows. */
class LoopbackSteps(private val log: (String) -> Unit) {
    private class Step(val what: String, val act: () -> Unit, val until: () -> Boolean)

    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val steps = ArrayDeque<Step>()

    fun step(what: String, act: () -> Unit = {}, until: () -> Boolean) {
        steps.add(Step(what, act, until))
    }

    /** [done] gets what never came, or null if everything did. */
    fun run(done: (String?) -> Unit) {
        val s = steps.removeFirstOrNull() ?: return done(null)
        s.act()
        val end = android.os.SystemClock.elapsedRealtime() + LONGEST_MS
        fun look() {
            if (s.until()) {
                log("ok: ${s.what}")
                run(done)
            } else if (android.os.SystemClock.elapsedRealtime() > end) {
                steps.clear()
                log("never: ${s.what}")
                done(s.what)
            } else {
                main.postDelayed(::look, 50)
            }
        }
        look()
    }

    companion object {
        private const val LONGEST_MS = 20_000
    }
}
