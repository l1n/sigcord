package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * Shake to open the debug log (lib/shake.dart; docs/design/debug-log.md,
 * Shake to open): the "signal_guilds/shake" channel. Dart says whether it
 * wants shakes ("listen"); we say "shake". The accelerometer runs only
 * while the window is resumed and the setting is on, so nothing runs in
 * the background or with it off. A shake while the window has lost focus
 * (the notification shade, a system dialog) says nothing.
 */
class Shake(private val activity: Activity, messenger: BinaryMessenger) : SensorEventListener {
    private val channel = MethodChannel(messenger, "signal_guilds/shake")
    private val sensors = activity.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    private val accelerometer = sensors?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private val detector = ShakeDetector()
    private var resumed = false
    private var listening = false

    init {
        channel.setMethodCallHandler { call, result ->
            if (call.method == "listen") {
                wanted = call.argument<Boolean>("on") == true
                update()
                // Whether this phone can tell at all.
                result.success(accelerometer != null)
            } else {
                result.notImplemented()
            }
        }
    }

    fun resumed(on: Boolean) {
        resumed = on
        update()
    }

    private fun update() {
        val want = wanted && resumed && accelerometer != null
        if (want == listening) return
        listening = want
        detector.reset()
        // About 50 a second: enough to see a shake's swings. The
        // accelerometer costs next to nothing, and only while we're in front.
        if (want) sensors?.registerListener(this, accelerometer, SensorManager.SENSOR_DELAY_GAME)
        else sensors?.unregisterListener(this)
    }

    override fun onSensorChanged(e: SensorEvent) {
        if (e.sensor.type != Sensor.TYPE_ACCELEROMETER || e.values.size < 3) return
        if (detector.add(e.timestamp, e.values[0], e.values[1], e.values[2]) && activity.hasWindowFocus()) {
            channel.invokeMethod("shake", null)
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}

    companion object {
        /**
         * What Dart last asked. The process's, as the Flutter engine is
         * (Native.kt): a window made again starts from it.
         */
        @Volatile
        private var wanted = false
    }
}

/**
 * A shake, from accelerometer samples (m/s², gravity included). The test
 * Square's Seismic uses for their own shake to report a bug: over the last
 * half second, at least a quarter of a second of samples, and three in
 * four of them stronger than [THRESHOLD], about 1.3 g. A bump, a step, a
 * phone put down or picked up is strong for a moment, never that long;
 * walking stays near 1 g. One shake counts once, then nothing for a second.
 * No Android in here, so it reads the same anywhere.
 */
class ShakeDetector {
    private val times = ArrayDeque<Long>()
    private val strong = ArrayDeque<Boolean>()
    private var strongCount = 0
    private var quietUntil = Long.MIN_VALUE

    /** A sample at [t] (ns); true if it ends a shake. */
    fun add(t: Long, x: Float, y: Float, z: Float): Boolean {
        if (t < quietUntil) return false
        val hard = x * x + y * y + z * z > THRESHOLD * THRESHOLD
        times.addLast(t)
        strong.addLast(hard)
        if (hard) strongCount++
        while (t - times.first() > WINDOW_NS) {
            times.removeFirst()
            if (strong.removeFirst()) strongCount--
        }
        val shake = times.size >= MIN_SAMPLES && t - times.first() >= MIN_SPAN_NS && strongCount * 4 >= times.size * 3
        if (shake) {
            reset()
            quietUntil = t + QUIET_NS
        }
        return shake
    }

    fun reset() {
        times.clear()
        strong.clear()
        strongCount = 0
    }

    companion object {
        const val THRESHOLD = 13f
        const val WINDOW_NS = 500_000_000L
        const val MIN_SPAN_NS = 250_000_000L
        const val MIN_SAMPLES = 4
        const val QUIET_NS = 1_000_000_000L
    }
}
