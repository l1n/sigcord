package org.signalguilds.signal_guilds

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.provider.Settings
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/background" channel (lib/background.dart).
 *
 * Stay connected: Signal's own app wakes for messages and calls through
 * Google's push, which Signal's servers only send to Signal's app. So, as
 * Molly-FOSS does without push, a foreground service (StayConnectedService)
 * keeps our process, with its Flutter engine (Native.kt) and the bridge's
 * Signal connection, running while the app is closed. It's a setting: on
 * by itself once an account is linked, off in the demo.
 *
 * Rings: when a call rings us and the app isn't in front, an incoming-call
 * notification with Answer and Decline. When the phone's locked its
 * full-screen intent shows the call over the lock screen (CallScreen.kt),
 * never the app; unlocked, Answer opens the app, which answers. Decline
 * declines without opening anything. Dart says what's ringing (`ring`,
 * with core's key for the ring) and what the call screen shows
 * (`callScreen`); we hear back `callAction`. Each ring alerts once: taken
 * down while the app's in front, it comes back quietly (a full-screen
 * intent each time once opened the app under the lock screen, which paused
 * it at once and put the ring back, twice a second, for hours).
 */
class Background(private val app: Context, private val channel: MethodChannel) {
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val prefs = prefs(app)
    private var ring: Ring? = null

    /** The ring that has alerted (heads-up, full screen): only once. */
    private var alerted: String? = null

    /** The ring up now, and whether it went up loud: changed in place, it
     * keeps its look (Android takes a heads-up down that turns quiet). */
    private var shown: Pair<String, Boolean>? = null

    /** An account is open in this process (the demo's never counts). */
    private var accountOpen = false

    /** The link screen is open: its code has to outlive a switch of apps. */
    private var linking = false

    init {
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(RINGS, "Incoming calls", NotificationManager.IMPORTANCE_HIGH)
            ch.description = "Calls ringing you while the app is closed"
            // The ringtone and vibration come from CallAudio (Calls.kt).
            ch.setSound(null, null)
            ch.enableVibration(false)
            ch.lockscreenVisibility = Notification.VISIBILITY_PRIVATE
            manager.createNotificationChannel(ch)
        }
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "state" -> result.success(state())
                "setStay" -> {
                    accountOpen = true
                    prefs.edit().putBoolean(KEY_STAY, call.argument<Boolean>("on") == true).putBoolean(KEY_CHOSEN, true).apply()
                    sync()
                    result.success(state())
                }
                // A linked account opened: on, unless the user chose.
                "defaultOn" -> {
                    accountOpen = true
                    if (!prefs.getBoolean(KEY_CHOSEN, false)) prefs.edit().putBoolean(KEY_STAY, true).apply()
                    sync()
                    result.success(state())
                }
                // Started with no linked account to open: nothing to stay
                // connected for (the setting stays as it is).
                "idle" -> {
                    if (!accountOpen) StayConnectedService.stop(app)
                    result.success(null)
                }
                // Without this, Android pauses the app soon after it leaves
                // the screen and Signal closes the code's socket, so a code
                // shown on another screen, or scanned by Signal on this
                // phone, never links.
                "linking" -> {
                    linking = call.argument<Boolean>("on") == true
                    // Done with nothing open yet: nothing to stay up for.
                    if (!linking && !accountOpen) StayConnectedService.stop(app) else sync()
                    result.success(null)
                }
                "ring" -> {
                    val title = call.argument<String>("title")
                    ring = if (title == null) null else Ring(
                        call.argument<String>("key") ?: title,
                        title,
                        call.argument<String>("body") ?: "",
                        call.argument<Number>("until")?.toLong() ?: (System.currentTimeMillis() + RING_MS),
                    )
                    update()
                    result.success(null)
                }
                // The call over the lock screen: core's, as Dart sends it (null: none).
                "callScreen" -> {
                    CallScreen.update(call.argument<String>("screen"))
                    result.success(null)
                }
                "askBatteryExempt" -> result.success(askBatteryExempt())
                "fullScreenSettings" -> result.success(fullScreenSettings())
                else -> result.notImplemented()
            }
        }
    }

    private fun state(): Map<String, Any> = mapOf(
        "stay" to prefs.getBoolean(KEY_STAY, false),
        "battery_exempt" to batteryExempt(),
        "full_screen" to (Build.VERSION.SDK_INT < 34 || manager.canUseFullScreenIntent()),
    )

    private fun batteryExempt() = app.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(app.packageName)

    /** Start or stop the service to match the setting. */
    fun sync() {
        if (linking) StayConnectedService.start(app, linking = true)
        else if (!prefs.getBoolean(KEY_STAY, false)) StayConnectedService.stop(app)
        else if (accountOpen) StayConnectedService.start(app)
    }

    fun onForeground() {
        // In front is when Android lets a foreground service start.
        if (Native.foreground) sync()
        update()
    }

    /** Answer or decline the ring, from the notification. */
    fun callAction(action: String) {
        manager.cancel(RING_ID)
        shown = null
        channel.invokeMethod("callAction", action)
    }

    /** A button on the call screen (its id, core's): the ring's own take
     * its notification down, as the notification's do. */
    fun screenPress(id: String) {
        if (id == "decline" || id == "accept" || id == "join") {
            manager.cancel(RING_ID)
            shown = null
        }
        channel.invokeMethod("callAction", id)
    }

    private fun update() {
        val r = ring
        val left = (r?.until ?: 0) - System.currentTimeMillis()
        if (r == null || Native.foreground || left <= 0) {
            // Seen in the app: it has rung.
            if (r != null && Native.foreground) alerted = r.key
            manager.cancel(RING_ID)
            shown = null
            return
        }
        val loud = shown?.takeIf { it.first == r.key }?.second ?: (alerted != r.key)
        alerted = r.key
        try {
            manager.notify(RING_ID, ringNotice(r, loud, left))
            shown = r.key to loud
        } catch (e: Exception) {
            DebugLog.w("SGBackground", "ring notice: $e")
        }
    }

    /** [loud]: its first showing, heads-up and full screen (changed in
     * place, it doesn't alert again); put back after it was taken down,
     * it's quiet. It goes by itself at the ring's end ([left] ms). */
    private fun ringNotice(r: Ring, loud: Boolean, left: Long): Notification {
        val title = r.title
        val body = r.body
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        // Through the call screen, which goes on to the app unless the
        // phone's locked; the full-screen intent always shows the call.
        val open = PendingIntent.getActivity(app, 0x5301, CallScreenActivity.intent(app), flags)
        val full = PendingIntent.getActivity(app, 0x5308, CallScreenActivity.intent(app, full = true), flags)
        val answer = PendingIntent.getActivity(app, 0x5302, CallScreenActivity.intent(app, action = "answer"), flags)
        val decline = PendingIntent.getBroadcast(app, 0x5303, Intent(app, CallActionReceiver::class.java).setAction(ACTION_DECLINE), flags)
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, RINGS) else Notification.Builder(app).setPriority(Notification.PRIORITY_MAX)
        b.setSmallIcon(android.R.drawable.sym_call_incoming)
            .setContentTitle(title)
            .setContentText(body)
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            // Its own group: Android bundles ungrouped notifications together.
            .setGroup("sg-ring")
            .setContentIntent(open)
            .setOnlyAlertOnce(true)
        if (loud) b.setFullScreenIntent(full, true)
        // A child of its group that alerts only through a summary (it has
        // none): no heads-up, no sound, as NotificationCompat's setSilent.
        else if (Build.VERSION.SDK_INT >= 26) b.setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        if (Build.VERSION.SDK_INT >= 26) b.setTimeoutAfter(left)
        // Android takes a call's style only with a full-screen intent (or
        // from a foreground service): put back quietly, it's plain.
        if (Build.VERSION.SDK_INT >= 31 && loud) {
            val who = Person.Builder().setName(title).setImportant(true).build()
            b.setStyle(Notification.CallStyle.forIncomingCall(who, decline, answer))
        } else {
            b.addAction(Notification.Action.Builder(null, "Decline", decline).build())
            b.addAction(Notification.Action.Builder(null, "Answer", answer).build())
        }
        return b.build()
    }

    /** Android's "let it run in the background" question (Doze would cut
     * the connection otherwise). */
    private fun askBatteryExempt(): Boolean {
        if (batteryExempt()) return true
        val h = Native.host ?: return false
        return try {
            @Suppress("BatteryLife")
            h.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + app.packageName)))
            true
        } catch (e: Exception) {
            false
        }
    }

    /** Android 14+: the setting that lets a ring take the locked screen. */
    private fun fullScreenSettings(): Boolean {
        if (Build.VERSION.SDK_INT < 34) return false
        val h = Native.host ?: return false
        return try {
            h.startActivity(Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, Uri.parse("package:" + app.packageName)))
            true
        } catch (e: Exception) {
            false
        }
    }

    /** What rings: core's [key] for the ring, its words, and when it's over
     * at the latest (ms). */
    private data class Ring(val key: String, val title: String, val body: String, val until: Long)

    companion object {
        const val EXTRA_CALL_ACTION = "sg_call_action"
        const val ACTION_DECLINE = "org.signalguilds.DECLINE"
        private const val RINGS = "rings"
        private const val RING_ID = 0x5300
        private const val RING_MS = 65_000L
        private const val KEY_STAY = "stay_connected"
        private const val KEY_CHOSEN = "stay_connected_chosen"

        fun prefs(context: Context) = context.getSharedPreferences("background", Context.MODE_PRIVATE)
        fun wanted(context: Context) = prefs(context).getBoolean(KEY_STAY, false)

        /** Off for good, as if the person chose it, and stopped now: this
         * copy has moved (the direct build's Move.kt), maybe with no Dart
         * running to say so. Nothing starts it again, not even a reboot. */
        fun off(context: Context) {
            prefs(context).edit().putBoolean(KEY_STAY, false).putBoolean(KEY_CHOSEN, true).apply()
            StayConnectedService.stop(context)
        }

        /** The person had turned it off themselves (before [off] does). */
        fun chosenOff(context: Context) = prefs(context).getBoolean(KEY_CHOSEN, false) && !wanted(context)

        /** [off] taken back, as this copy runs again (Move.again): on with
         * the account, as for anyone who hasn't said. */
        fun offUndone(context: Context) = prefs(context).edit().remove(KEY_CHOSEN).apply()
    }
}

/** Keeps the process (and so the Signal connection) up; see Background. */
class StayConnectedService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(CHANNEL, "Background connection", NotificationManager.IMPORTANCE_MIN)
            ch.description = "Shown while the app stays connected for messages and calls"
            ch.setShowBadge(false)
            manager.createNotificationChannel(ch)
        }
        val open = PendingIntent.getActivity(
            this, 0x5304,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        val linking = intent?.getBooleanExtra(LINKING, false) == true
        val n = b.setSmallIcon(R.drawable.ic_stat_sigcord)
            .setContentTitle(if (linking) "Waiting for Signal to link" else "Connected for messages and calls")
            .setContentText(if (linking) "Keeps the link code working while you scan it" else "Turn this off in the app's settings")
            .setOngoing(true)
            .setGroup("sg-connection")
            .setContentIntent(open)
            .build()
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
            else startForeground(ID, n)
        } catch (e: Exception) {
            DebugLog.w("SGBackground", "can't stay connected: $e")
            stopSelf()
            return START_NOT_STICKY
        }
        // Started by Android (after a restart, or at boot): bring the app up
        // without a window; it opens the linked account by itself.
        Native.engine(this)
        // A restart has no link screen to come back to.
        return if (linking) START_NOT_STICKY else START_STICKY
    }

    companion object {
        private const val CHANNEL = "connection"
        private const val ID = 0x5305
        private const val LINKING = "linking"

        /** Whether Android let it start. */
        fun start(context: Context, linking: Boolean = false): Boolean = try {
            val i = Intent(context, StayConnectedService::class.java).putExtra(LINKING, linking)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
            true
        } catch (e: Exception) {
            DebugLog.w("SGBackground", "start: $e")
            false
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, StayConnectedService::class.java))
        }
    }
}

/** At boot, and after an update, start staying connected if it's on. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        if (Background.wanted(context)) StayConnectedService.start(context)
        // An update leaves alarms as they were.
        if (intent.action == Intent.ACTION_BOOT_COMPLETED) Later.restarted(context)
    }
}

/** Decline on the ring notification. */
class CallActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Background.ACTION_DECLINE) Native.background?.callAction("decline")
    }
}
