package org.signalguilds.signal_guilds

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/later" channel (lib/scheduled_alarms.dart): an alarm
 * for each scheduled message, as core sends one only while it runs
 * (docs/design/scheduled-messages.md).
 *
 * Staying connected (Background.kt), the alarm keeps the phone awake until
 * core has sent what's due. Otherwise nothing of ours may be running, or
 * connected, so the alarm is a reminder to open the app, which sends it.
 *
 * Exact where Android lets us with no permission more: before Android 12,
 * and for an app spared battery optimisation, which staying connected asks
 * for. Else Android rings when it likes within a window, as a rule at its
 * end: three quarters of the wait, an hour at the most. So the window ends
 * at the time ([aim]), and one that rings early is set again.
 *
 * Alarms go at a restart, so when each is due is kept (never where or what:
 * that's encrypted, and core's); after one, a reminder names no chat until
 * the app has been open. Main thread only.
 */
object Later {
    private const val TAG = "SGLater"
    private const val PREFS = "later"
    private const val KEY_TIMES = "times"
    private const val EXTRA_TITLE = "title"
    private const val EXTRA_BODY = "body"
    private const val EXTRA_AT = "at"

    /** Android takes 500 alarms from an app; the soonest are enough. */
    private const val MOST = 50

    /** Rung this early will do, where setting it again might cost more:
     * Android gives an app that's seldom open one alarm an hour. */
    private const val SOON_MS = 2 * 60_000L
    private const val HOUR_MS = 60 * 60_000L

    /** Awake at the most for one: over [SOON_MS], the 75 s core gives a
     * connection from before a sleep to come back (guild_core's AWAKE), and
     * the send. */
    private const val AWAKE_MS = 4 * 60_000L

    /** And this long after the last has left the schedule, to go out. */
    private const val TAIL_MS = 30_000L

    /** Started for one, the app has this long to open the account. */
    private const val OPEN_MS = 2 * 60_000L

    /** Running already, core may be connected and send it by itself. */
    private const val MAYBE_MS = 5_000L

    private val main = Handler(Looper.getMainLooper())

    /** When each is due, as Dart said last; null until it has. */
    private var waiting: Map<Long, Long>? = null
    private var awake: PowerManager.WakeLock? = null
    private var wakes = 0

    fun start(app: Context, channel: MethodChannel) = channel.setMethodCallHandler { call, result ->
        when (call.method) {
            "set" -> {
                set(app, call.argument<List<Map<String, Any?>>>("items") ?: emptyList())
                result.success(null)
            }
            "allowed" -> result.success(allowed(app))
            else -> result.notImplemented()
        }
    }

    /** Whether a reminder would show: ours, and messages', aren't turned off. */
    private fun allowed(app: Context): Boolean {
        val m = app.getSystemService(NotificationManager::class.java)
        return m.areNotificationsEnabled() && (Build.VERSION.SDK_INT < 26 || m.getNotificationChannel(Notify.CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE)
    }

    /** What waits now, soonest first: {id, at, remind, title, body, group,
     * server}. `at`: when it's due; `remind`: when to wake for it or remind
     * of it, later than now for one that's due and hasn't gone. */
    private fun set(app: Context, all: List<Map<String, Any?>>) {
        val now = System.currentTimeMillis()
        val soon = now + SOON_MS
        val items = all.take(MOST)
        val times = items.associate { (it["id"] as Number).toLong() to (it["at"] as Number).toLong() }
        for (id in kept(app).keys - times.keys) alarms(app).cancel(alarm(app, id, 0, null, null, null, null))
        for (i in items) {
            val id = (i["id"] as Number).toLong()
            val remind = (i["remind"] as Number).toLong()
            if (remind > now) arm(app, remind, alarm(app, id, remind, i["title"] as? String, i["body"] as? String, i["group"] as? String, i["server"] as? String))
        }
        prefs(app).edit().putString(KEY_TIMES, times.entries.joinToString(",") { "${it.key}:${it.value}" }).apply()
        waiting = times
        // Sent, put off or deleted: nothing to remind of.
        val manager = app.getSystemService(NotificationManager::class.java)
        for (n in manager.activeNotifications) if (n.tag == TAG && times.none { it.key.toInt() == n.id && it.value <= soon }) manager.cancel(TAG, n.id)
        if (times.values.none { it <= soon }) rest()
    }

    /** One is due ([LaterReceiver]). [broadcast]: its goAsync. */
    fun due(context: Context, intent: Intent, broadcast: () -> BroadcastReceiver.PendingResult) {
        val app = context.applicationContext
        val id = intent.data?.schemeSpecificPart?.toLongOrNull() ?: return
        // Sent or deleted as it rang.
        if (id !in kept(app)) return
        val stay = Background.wanted(app)
        // Early (see [aim]): again, nearer. Running already, core may send it
        // by itself at the time, with nothing to remind of till then.
        val at = intent.getLongExtra(EXTRA_AT, 0)
        val early = at - System.currentTimeMillis()
        if (early > if (stay || waiting == null) SOON_MS else 0) return arm(app, at, pending(app, Intent(intent)))
        if (stay) {
            wake(app)
            // Up already, as a rule; an alarm may start it if not.
            val up = StayConnectedService.start(app)
            if (waiting != null) return
            if (up) {
                // The account is still to open, and core sends it then. If
                // it can't (its files are locked, say), nobody else would tell.
                main.postDelayed({ if (waiting == null && !Native.foreground) remind(app, id, intent) }, OPEN_MS)
                return
            }
        }
        when {
            // In front, core sends it. Left before it has, Dart sets another.
            Native.foreground -> {}
            waiting == null -> remind(app, id, intent)
            else -> {
                val held = broadcast()
                main.postDelayed({
                    if (waiting?.containsKey(id) == true && !Native.foreground) remind(app, id, intent)
                    held.finish()
                }, MAYBE_MS)
            }
        }
    }

    /** After a restart: the alarms again, from the times kept. */
    fun restarted(context: Context) {
        val app = context.applicationContext
        val now = System.currentTimeMillis()
        // Staying connected, the app opens now and sets them itself.
        if (Background.wanted(app)) return
        for ((id, at) in kept(app)) arm(app, maxOf(at, now + 1_000), alarm(app, id, maxOf(at, now + 1_000), null, null, null, null))
    }

    private fun alarms(app: Context) = app.getSystemService(AlarmManager::class.java)
    private fun prefs(app: Context) = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun kept(app: Context): Map<Long, Long> = (prefs(app).getString(KEY_TIMES, null) ?: "").split(",").mapNotNull {
        val (id, at) = it.split(":").takeIf { p -> p.size == 2 } ?: return@mapNotNull null
        (id.toLongOrNull() ?: return@mapNotNull null) to (at.toLongOrNull() ?: return@mapNotNull null)
    }.toMap()

    /** The same one for an [id], whatever it carries: set again, it moves. */
    private fun alarm(app: Context, id: Long, at: Long, title: String?, body: String?, group: String?, server: String?): PendingIntent =
        pending(app, Intent(app, LaterReceiver::class.java).setData(Uri.fromParts("sigcord-later", id.toString(), null)).putExtra(EXTRA_AT, at)
            .putExtra(EXTRA_TITLE, title).putExtra(EXTRA_BODY, body).putExtra(Notify.EXTRA_GROUP, group).putExtra(Notify.EXTRA_SERVER, server))

    private fun pending(app: Context, i: Intent) =
        PendingIntent.getBroadcast(app, 0, i, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    /** When to set one for [at] that Android may put off by three quarters
     * of the wait, or an hour if that's less: so that it's late by then. */
    private fun aim(at: Long, now: Long): Long {
        val wait = at - now
        return if (wait <= SOON_MS) at else maxOf(at - HOUR_MS, now + wait * 4 / 7)
    }

    private fun arm(app: Context, at: Long, alarm: PendingIntent) {
        val m = alarms(app)
        val exact = Build.VERSION.SDK_INT < 31 || m.canScheduleExactAlarms()
        try {
            if (exact) m.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm)
            else m.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, aim(at, System.currentTimeMillis()), alarm)
            DebugLog.i(TAG, "alarm set" + if (exact) "" else ", inexact")
        } catch (e: Exception) {
            // Exact alarms stopped being allowed in between, or too many.
            DebugLog.w(TAG, "no alarm: $e")
        }
    }

    private fun wake(app: Context) {
        val lock = awake ?: app.getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "sigcord:scheduled").apply { setReferenceCounted(false) }.also { awake = it }
        wakes++
        lock.acquire(AWAKE_MS)
        DebugLog.i(TAG, "awake for one that's due")
    }

    /** Nothing's due any more. */
    private fun rest() {
        val lock = awake?.takeIf { it.isHeld } ?: return
        val n = wakes
        main.postDelayed({ if (n == wakes && lock.isHeld) lock.release() }, TAIL_MS)
    }

    /** "Scheduled message": which chat, never what it says. Core's words. */
    private fun remind(app: Context, id: Long, intent: Intent) {
        if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(Notify.PERMISSION) != PackageManager.PERMISSION_GRANTED) return
        val plain by lazy { Pure.call("schedule_reminder") as? org.json.JSONObject }
        val open = Intent(app, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            // One of its own for each: what differs in the extras alone is the same to Android.
            .setAction("org.signalguilds.later.$id")
            .putExtra(Notify.EXTRA_GROUP, intent.getStringExtra(Notify.EXTRA_GROUP))
            .putExtra(Notify.EXTRA_SERVER, intent.getStringExtra(Notify.EXTRA_SERVER))
        val pi = PendingIntent.getActivity(app, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, Notify.CHANNEL) else Notification.Builder(app)
        b.setSmallIcon(R.drawable.ic_stat_sigcord)
            .setColor(Notify.CORAL)
            .setContentTitle(intent.getStringExtra(EXTRA_TITLE) ?: plain?.optString("title"))
            .setContentText(intent.getStringExtra(EXTRA_BODY) ?: plain?.optString("body"))
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setCategory(Notification.CATEGORY_REMINDER)
            .setGroup("sg-later")
        app.getSystemService(NotificationManager::class.java).notify(TAG, id.toInt(), b.build())
        DebugLog.i(TAG, "reminded of one that's due")
    }
}

/** A scheduled message's time ([Later]). */
class LaterReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = Later.due(context, intent) { goAsync() }
}
