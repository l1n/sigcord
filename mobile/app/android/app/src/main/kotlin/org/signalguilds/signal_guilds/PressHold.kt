package org.signalguilds.signal_guilds

import android.app.ActivityManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper

/**
 * Keeps the process going while a notification's Mark As Read or Reply is
 * done (docs/design/android-notifications.md, Presses after a restart, and
 * chats open in the background): from the press until Dart says it's done,
 * which is once the read is saved and told (core's mark_read_reported) or the
 * reply has gone. iOS's background task for a press (Notify.swift) is the
 * same; both hear it through "actionsDone" or the answer to "action".
 *
 * The hold is a short foreground service ([PressService]), which a
 * notification's button may start from the background, for up to about 3
 * minutes. The press's broadcast can't be it: a button's is a foreground
 * broadcast (FLAG_RECEIVER_FOREGROUND), which Android gives 10 s counting
 * the cold start, and while one is held it sends us no other, so a second
 * press waited on the first. A reply alone may wait 25 s to go
 * (lib/sending.dart). In an app restricted in the background Android won't
 * make the service a foreground one (it says nothing, and the service runs
 * plain), so the broadcast holds the process there, for as long as it may.
 * Main thread only.
 */
object PressHold {
    private const val TAG = "SGNotify"

    /** A press's limit while the service holds: a reply's 25 s wait, then
     * the read told on a network where one request may take a minute
     * (docs/design/slow-networks.md), and a cold start; under the service's
     * 3 minutes. */
    private const val HOLD_MS = 120_000L

    /** Held by its broadcast instead: under a foreground broadcast's 10 s. */
    private const val BROADCAST_MS = 9_000L

    private val main = Handler(Looper.getMainLooper())

    /** Each unfinished press's own end (its broadcast's, when that holds it). */
    private val waiting = HashMap<Int, () -> Unit>()
    private var presses = 0

    /** A press is still being done. */
    val busy: Boolean get() = waiting.isNotEmpty()

    /** A press from its receiver: held until [done] names the number this
     * returns, or its limit. [broadcast] is the receiver's goAsync, taken
     * only if the service can't hold it. */
    fun begin(context: Context, broadcast: () -> BroadcastReceiver.PendingResult): Int {
        val n = ++presses
        val app = context.applicationContext
        val restricted = Build.VERSION.SDK_INT >= 28 && app.getSystemService(ActivityManager::class.java).isBackgroundRestricted
        val service = !restricted && PressService.start(app)
        waiting[n] = if (service) ({}) else broadcast().let { b -> { b.finish() } }
        val limit = if (service) HOLD_MS else BROADCAST_MS
        main.postDelayed({ end(n, "let go undone after ${limit / 1000} s") }, limit)
        DebugLog.i(TAG, "press $n held by " + if (service) "a short foreground service" else "its broadcast")
        return n
    }

    /** Dart has done these presses. */
    fun done(ns: List<Int>) = ns.forEach { end(it, "done") }

    /** Android's time for the service is up (3 minutes): let them all go. */
    fun timeUp() = waiting.keys.toList().forEach { end(it, "let go undone: the service's time is up") }

    private fun end(n: Int, why: String) {
        val finish = waiting.remove(n) ?: return
        finish()
        DebugLog.i(TAG, "press $n $why")
        if (waiting.isEmpty()) PressService.release()
    }
}

/** The hold for a press ([PressHold]): a foreground service, shortService
 * on Android 14+. Its notice shows only if a press takes over 10 s (Android
 * 12+ waits that long before showing one), or at once before Android 12. */
class PressService : Service() {
    /** The last start's id: [release] mustn't stop a start still coming. */
    private var lastStart = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStart = startId
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(ID, notice(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
            else startForeground(ID, notice())
        } catch (e: Exception) {
            DebugLog.w(TAG, "can't hold for a press: $e")
            stopSelf()
            return START_NOT_STICKY
        }
        running = this
        // The press was done before the service came up.
        if (!PressHold.busy) stopSelfResult(startId)
        return START_NOT_STICKY
    }

    /** Android 14+: shortService's 3 minutes are up; it must stop now. */
    override fun onTimeout(startId: Int) {
        PressHold.timeUp()
        stopSelf()
    }

    override fun onDestroy() {
        if (running === this) running = null
        super.onDestroy()
    }

    private fun notice(): Notification {
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(CHANNEL, "Sending from notifications", NotificationManager.IMPORTANCE_MIN)
            ch.description = "Shown while a reply or Mark As Read from a notification is still going"
            ch.setShowBadge(false)
            getSystemService(NotificationManager::class.java).createNotificationChannel(ch)
        }
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        b.setSmallIcon(R.drawable.ic_stat_sigcord)
            .setContentTitle("Sending")
            .setContentText("Your reply or Mark As Read, from a notification")
            .setOngoing(true)
            .setGroup("sg-press")
        if (Build.VERSION.SDK_INT >= 31) b.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_DEFERRED)
        return b.build()
    }

    companion object {
        private const val TAG = "SGNotify"
        private const val CHANNEL = "presses"
        private const val ID = 0x5312
        private var running: PressService? = null

        /** Whether Android let it start (a notification's button may). */
        fun start(context: Context): Boolean = try {
            val i = Intent(context, PressService::class.java)
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
            true
        } catch (e: Exception) {
            DebugLog.w(TAG, "no service to hold a press: $e")
            false
        }

        /** No press left: stop, unless another start is on its way. */
        fun release() {
            running?.let { it.stopSelfResult(it.lastStart) }
        }
    }
}
