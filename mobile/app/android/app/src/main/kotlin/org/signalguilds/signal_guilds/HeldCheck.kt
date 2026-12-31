package org.signalguilds.signal_guilds

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * The services of HeldService.kt for integration_test/held_service_test.dart,
 * in debug builds only (MainActivity's debug channel). No call, no link and
 * no location is behind them.
 */
object HeldCheck {
    private val heard = ArrayList<Int>()
    private val refused = ArrayList<Int>()
    private val told = ArrayList<Boolean>()

    /** False if [call] isn't ours. */
    fun handle(context: Context, call: MethodCall, result: MethodChannel.Result): Boolean {
        val of = call.argument<String>("of") ?: return false
        val holder = when (of) {
            "call" -> CallForegroundService.holder
            "connected" -> StayConnectedService.holder
            else -> LocationShareService.holder
        }
        when (call.method) {
            // All in one go on the main thread, where a start also comes up:
            // each stop finds the start before it still on its way.
            "held" -> {
                heard.clear()
                refused.clear()
                told.clear()
                holder.heard = { types, took -> heard.add(types); if (!took) refused.add(types) }
                for (step in call.argument<List<String>>("steps").orEmpty()) when (step) {
                    "start" -> when (of) {
                        "call" -> CallForegroundService.start(context, "A made-up call") { told.add(it) }
                        "connected" -> told.add(StayConnectedService.start(context, linking = true))
                        else -> told.add(LocationShareService.start(context))
                    }
                    // Without the person's yes, which Android 14+ wants first.
                    "share the screen" -> CallForegroundService.start(context, "A made-up call", screen = true) { told.add(it) }
                    "press" -> context.startService(CallForegroundService.hangup(context))
                    "stop" -> holder.stop()
                    else -> return result.error("args", "no step $step", null).let { true }
                }
                result.success(null)
            }
            "heldState" -> result.success(
                mapOf(
                    "types" to holder.types(),
                    "heard" to heard.toList(),
                    "refused" to refused.toList(),
                    "told" to told.toList(),
                    "located" to granted(context, Manifest.permission.ACCESS_COARSE_LOCATION),
                    "microphone" to granted(context, Manifest.permission.RECORD_AUDIO),
                ),
            )
            else -> return false
        }
        return true
    }

    private fun granted(context: Context, p: String) = context.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
}
