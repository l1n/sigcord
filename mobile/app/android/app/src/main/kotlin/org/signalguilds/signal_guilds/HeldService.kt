package org.signalguilds.signal_guilds

import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock

/**
 * A foreground service that can be stopped, and started again, at any
 * moment (StayConnectedService, CallForegroundService, LocationShareService).
 *
 * Android waits for every startForegroundService until that start calls
 * startForeground, and ends the app if the service goes first. Its own
 * stopService does just that to a start still on its way: in to link and
 * straight out again, a call that's over as it begins. So a start is never
 * taken back here: it comes up, sees that it was called off, and goes. A
 * start after a stop wins, as only the newest start's id stops a service.
 */
abstract class HeldService(private val holder: Holder, private val id: Int) : Service() {
    private var shown = false

    /** What's shown while it's up for [intent] (null: Android's own restart). */
    protected abstract fun notice(intent: Intent?): Notification

    /** What it's for (a FOREGROUND_SERVICE_TYPE, Android 10+). */
    protected abstract fun types(intent: Intent?): Int

    /** A press on its notice comes the same way, but isn't a start: nothing
     * waits for a startForeground then. */
    protected open fun pressed(intent: Intent?) = false

    /** It's up; whether Android should bring it back after ending the app. */
    protected open fun up(intent: Intent?): Int = START_NOT_STICKY

    final override fun onBind(intent: Intent?): IBinder? = null

    final override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (pressed(intent)) {
            // It has a start id of its own, which a later stop must name.
            holder.came(this, startId, null, shown)
            return START_NOT_STICKY
        }
        val start = intent?.getLongExtra(START, 0) ?: 0
        shown = try {
            foreground(intent, holder.off(start))
            true
        } catch (e: Exception) {
            // Android won't have it: a permission is missing (14+), or we're
            // not in front (12+). It has stopped waiting for us by then, and
            // lets us go (tried on 14, both).
            DebugLog.w(holder.tag, "no foreground service: $e")
            false
        }
        val stays = holder.came(this, startId, start, shown)
        holder.tell(start, stays)
        return if (stays) up(intent) else START_NOT_STICKY
    }

    private fun foreground(intent: Intent?, off: Boolean) {
        val n = notice(intent)
        // One that was called off holds nothing: no microphone for a call
        // that's over. Android 14+ wants a type, and this one needs no
        // permission; before that, none will do.
        val types = when {
            !off -> types(intent)
            Build.VERSION.SDK_INT >= 34 -> ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE
            else -> 0
        }
        try {
            if (Build.VERSION.SDK_INT >= 29) startForeground(id, n, types) else startForeground(id, n)
            holder.heard?.invoke(types, true)
        } catch (e: Exception) {
            holder.heard?.invoke(types, false)
            throw e
        }
    }

    override fun onDestroy() {
        holder.gone(this)
        super.onDestroy()
    }

    /** Starts and stops one of them, from any thread. */
    class Holder(private val service: Class<out HeldService>, val tag: String) {
        private var up: HeldService? = null
        private var upId = 0

        // Starts are numbered, up from the phone's clock: one that an earlier
        // process of ours made can still come, and is older than ours.
        private var last = SystemClock.elapsedRealtime()
        private var offTo = -1L
        private val waiting = HashMap<Long, (Boolean) -> Unit>()

        /** Each startForeground's types, and whether Android took it: for the
         * on-device tests. */
        var heard: ((Int, Boolean) -> Unit)? = null

        /** Whether Android took it. [ready] is told once: true when it's up
         * for this start, false if it couldn't be or was stopped first. */
        fun start(context: Context, with: Intent = Intent(), ready: ((Boolean) -> Unit)? = null): Boolean {
            val n = synchronized(this) {
                last++
                if (ready != null) waiting[last] = ready
                last
            }
            val i = with.setClass(context, service).putExtra(START, n)
            val took = try {
                (if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)) != null
            } catch (e: Exception) {
                DebugLog.w(tag, "start: $e")
                false
            }
            if (!took) tell(n, false)
            return took
        }

        fun stop() {
            val told = synchronized(this) {
                offTo = last
                up?.stopSelfResult(upId)
                waiting.values.toList().also { waiting.clear() }
            }
            told.forEach { it(false) }
        }

        @Synchronized
        internal fun off(start: Long) = start <= offTo

        /** The service has this start (null: a press); whether it stays. */
        @Synchronized
        internal fun came(s: HeldService, startId: Int, start: Long?, shown: Boolean): Boolean {
            up = s
            upId = startId
            val stays = shown && !off(start ?: last)
            // Not stopSelf: a newer start may be on its way.
            if (!stays) s.stopSelfResult(startId)
            return stays
        }

        @Synchronized
        internal fun gone(s: HeldService) {
            if (up === s) up = null
        }

        /** Outside the lock: whoever is told may start or stop it again. */
        internal fun tell(start: Long, up: Boolean) {
            synchronized(this) { waiting.remove(start) }?.invoke(up)
        }

        /** The types it has now, null if it isn't there: for the on-device tests. */
        @Synchronized
        fun types(): Int? = up?.let { if (Build.VERSION.SDK_INT >= 29) it.foregroundServiceType else 0 }
    }

    private companion object {
        const val START = "org.signalguilds.START"
    }
}
