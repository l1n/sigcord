package org.signalguilds.signal_guilds

import android.app.NotificationManager
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import io.flutter.plugin.common.MethodChannel

/**
 * What the friend map feels like ("signal_guilds/feel", see
 * lib/map_play/feel.dart): a tap of some strength, a hum while a buzz is
 * held, and the rise and thump of two phones meeting. What the person does
 * goes out as touch feedback, so Android's own setting for that applies.
 * What a friend sends goes out as a notification's vibration would, and not
 * at all on Do Not Disturb or silent: an app in front may otherwise vibrate
 * through both. Main thread only.
 */
class Feel(private val app: Context, channel: MethodChannel) {
    private val vibrator: Vibrator? = if (Build.VERSION.SDK_INT >= 31) {
        app.getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        app.getSystemService(Vibrator::class.java)
    }

    init {
        channel.setMethodCallHandler { call, result ->
            val from = call.argument<Boolean>("from") ?: false
            when (call.method) {
                "tap" -> {
                    val s = (call.argument<Double>("strength") ?: 0.5).coerceIn(0.0, 1.0)
                    // A little longer as well as stronger: a motor with one
                    // strength only still builds.
                    play(longArrayOf(0, 8 + (s * 18).toLong()), intArrayOf(0, 40 + (s * 215).toInt()), from)
                }
                "hum" -> {
                    val ms = (call.argument<Int>("ms") ?: 1_000).toLong().coerceIn(20, 60_000)
                    // In over a tenth of a second, then steady with a throb.
                    val times = arrayListOf(0L, 50L, 50L)
                    val strengths = arrayListOf(0, 90, 150)
                    var left = ms - 100
                    while (left > 0) {
                        times += minOf(left, 110L); strengths += 230
                        left -= 110
                        if (left <= 0) break
                        times += minOf(left, 40L); strengths += 140
                        left -= 40
                    }
                    play(times.toLongArray(), strengths.toIntArray(), from)
                }
                "still" -> vibrator?.cancel()
                "meet" -> play(longArrayOf(0, 60, 60, 60, 60, 90, 130), intArrayOf(0, 40, 80, 120, 170, 0, 255), from)
                else -> return@setMethodCallHandler result.notImplemented()
            }
            result.success(null)
        }
    }

    /** Do Not Disturb, or the ringer on silent. */
    private fun hushed(): Boolean {
        val dnd = app.getSystemService(NotificationManager::class.java)?.currentInterruptionFilter ?: 0
        if (dnd > NotificationManager.INTERRUPTION_FILTER_ALL) return true
        return app.getSystemService(AudioManager::class.java)?.ringerMode == AudioManager.RINGER_MODE_SILENT
    }

    private fun play(times: LongArray, strengths: IntArray, from: Boolean) {
        val v = vibrator?.takeIf { it.hasVibrator() } ?: return
        if (from && hushed()) return
        if (Build.VERSION.SDK_INT < 26) {
            @Suppress("DEPRECATION")
            v.vibrate(times.sum())
            return
        }
        val effect = VibrationEffect.createWaveform(times, strengths, -1)
        if (Build.VERSION.SDK_INT >= 33) {
            v.vibrate(effect, VibrationAttributes.createForUsage(if (from) VibrationAttributes.USAGE_NOTIFICATION else VibrationAttributes.USAGE_TOUCH))
        } else {
            val usage = if (from) AudioAttributes.USAGE_NOTIFICATION else AudioAttributes.USAGE_ASSISTANCE_SONIFICATION
            @Suppress("DEPRECATION")
            v.vibrate(effect, AudioAttributes.Builder().setUsage(usage).build())
        }
    }
}
