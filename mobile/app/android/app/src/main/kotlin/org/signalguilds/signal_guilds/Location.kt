package org.signalguilds.signal_guilds

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import io.flutter.plugin.common.MethodChannel

/**
 * The friend map's half on the phone ("signal_guilds/location", see
 * lib/friend_map.dart): the platform's own LocationManager (no Google Play
 * services), the battery, and a buzz's vibration. Dart says how much to
 * capture (core's Capture: off, foreground, background, live) and gets
 * fixes back; nothing runs while the map is off, or in the demo until it's
 * allowed there (lib/friend_map.dart, FriendMapHub). While
 * sharing in the background, a foreground service of type "location"
 * keeps updates coming, with its notice in the shade. Main thread only.
 */
class Whereabouts(private val app: Context, private val channel: MethodChannel) : LocationListener {
    private val lm = app.getSystemService(LocationManager::class.java)
    private var mode = "off"

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "state" -> result.success(state())
                "ask" -> ask(call.argument<String>("which") ?: "", result)
                "capture" -> {
                    capture(call.argument<String>("mode") ?: "off")
                    result.success(null)
                }
                "vibrate" -> {
                    vibrate()
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun granted(p: String) = app.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    private fun state(): Map<String, Any> = mapOf(
        "precise" to granted(Manifest.permission.ACCESS_FINE_LOCATION),
        "coarse" to granted(Manifest.permission.ACCESS_COARSE_LOCATION),
        // Before Android 10 there was no separate background permission.
        "background" to (Build.VERSION.SDK_INT < 29 || granted(Manifest.permission.ACCESS_BACKGROUND_LOCATION)),
    )

    /**
     * One step at a time, as Android wants: while-in-use first (the system
     * offers precise or approximate), then, separately, all the time
     * (Android 11+ sends the person to Settings for that).
     */
    private fun ask(which: String, result: MethodChannel.Result) {
        when (which) {
            "foreground" -> {
                if (granted(Manifest.permission.ACCESS_FINE_LOCATION)) return result.success(true)
                val h = Native.host ?: return result.success(false)
                // Android 12+ ignores a request for precise alone; asked
                // together, the person picks precise or approximate.
                h.askPermissions(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)) {
                    result.success(granted(Manifest.permission.ACCESS_FINE_LOCATION) || granted(Manifest.permission.ACCESS_COARSE_LOCATION))
                }
            }
            "background" -> {
                if (Build.VERSION.SDK_INT < 29) return result.success(true)
                val h = Native.host ?: return result.success(false)
                Native.ask(h, Manifest.permission.ACCESS_BACKGROUND_LOCATION) { result.success(it) }
            }
            else -> result.error("args", "which: foreground or background", null)
        }
    }

    @SuppressLint("MissingPermission")
    private fun capture(want: String) {
        // Sharing (background) or watched (live): keep getting fixes with
        // the app closed, as a location foreground service. Anything else
        // stops it, even with no change here: after an update the new
        // version starts it before Dart has said a word (AutoUpdate.kt,
        // replaced), and if sharing ended meanwhile that word is "off".
        val service = want == "background" || want == "live"
        if (!service) LocationShareService.stop()
        if (want == mode) return
        val lm = lm ?: return
        lm.removeUpdates(this)
        mode = want
        if (want == "off") return
        val fine = granted(Manifest.permission.ACCESS_FINE_LOCATION)
        if (!fine && !granted(Manifest.permission.ACCESS_COARSE_LOCATION)) {
            DebugLog.i("SGLocation", "the map wants a location but none is allowed")
            return
        }
        val usable = lm.getProviders(true)
        // Live: GPS every few seconds. Otherwise cheaper fixes, only after
        // moving a good way (core sends a heartbeat on its own schedule):
        // the fused provider's (Android 12+), as cheap as the network
        // provider's but also taking satellite fixes the phone already has
        // and starting from the last one, else the network provider's,
        // which alone can stay silent (no Wi-Fi or cell fix to give).
        val cheap = if (Build.VERSION.SDK_INT >= 31 && LocationManager.FUSED_PROVIDER in usable) LocationManager.FUSED_PROVIDER
        else LocationManager.NETWORK_PROVIDER
        val (provider, ms, metres) = when (want) {
            "live" -> Triple(if (fine) LocationManager.GPS_PROVIDER else LocationManager.NETWORK_PROVIDER, 3_000L, 5f)
            "foreground" -> Triple(cheap, 10_000L, 25f)
            else -> Triple(cheap, 60_000L, 100f)
        }
        val p = if (provider in usable) provider else usable.firstOrNull { it != LocationManager.PASSIVE_PROVIDER } ?: return
        try {
            lm.requestLocationUpdates(p, ms, metres, this, Looper.getMainLooper())
            lm.getLastKnownLocation(p)?.let { onLocationChanged(it) }
        } catch (e: Exception) {
            DebugLog.w("SGLocation", "updates: $e")
        }
        if (service) LocationShareService.start(app)
    }

    override fun onLocationChanged(l: Location) {
        val (battery, charging) = battery()
        val fix = mutableMapOf<String, Any?>(
            "lat" to l.latitude,
            "lon" to l.longitude,
            "acc" to (if (l.hasAccuracy()) l.accuracy.toDouble() else 0.0),
            "at" to l.time,
            "speed" to (if (l.hasSpeed()) l.speed.toDouble() else null),
            "heading" to (if (l.hasBearing()) l.bearing.toDouble() else null),
            "battery" to battery,
            "charging" to charging,
        )
        channel.invokeMethod("fix", fix)
    }

    // Older Androids call these; nothing to do.
    @Deprecated("Deprecated in Java")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
    override fun onProviderEnabled(provider: String) {}
    override fun onProviderDisabled(provider: String) {}

    private fun battery(): Pair<Int?, Boolean> {
        val bm = app.getSystemService(BatteryManager::class.java)
        val level = bm?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)?.takeIf { it in 0..100 }
        val status = app.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        return level to (status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL)
    }

    private fun vibrate() {
        val v = if (Build.VERSION.SDK_INT >= 31) {
            app.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            app.getSystemService(Vibrator::class.java)
        } ?: return
        // Two short taps.
        val pattern = longArrayOf(0, 120, 90, 120)
        if (Build.VERSION.SDK_INT >= 26) v.vibrate(VibrationEffect.createWaveform(pattern, -1))
        else @Suppress("DEPRECATION") v.vibrate(pattern, -1)
    }
}

/** Shown while the friend map shares in the background. Android 12+ refuses
 * to start it from the background, and 14+ without the location permission:
 * updates then come while the app is open (or kept running by the
 * background connection). */
class LocationShareService : HeldService(holder, ID) {
    override fun notice(intent: Intent?): Notification {
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(CHANNEL, "Sharing your location", NotificationManager.IMPORTANCE_LOW)
            ch.description = "Shown while friends on the friend map can see where you are"
            ch.setShowBadge(false)
            manager.createNotificationChannel(ch)
        }
        val open = PendingIntent.getActivity(
            this, 0x5306,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        return b.setSmallIcon(android.R.drawable.ic_menu_mylocation)
            .setContentTitle("Sharing your location")
            .setContentText("With the friends you chose on the friend map")
            .setOngoing(true)
            .setContentIntent(open)
            .build()
    }

    override fun types(intent: Intent?) = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0

    companion object {
        private const val CHANNEL = "location"
        private const val ID = 0x5307
        val holder = Holder(LocationShareService::class.java, "SGLocation")

        fun start(context: Context) = holder.start(context)
        fun stop() = holder.stop()
    }
}
