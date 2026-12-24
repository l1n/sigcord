package org.signalguilds.signal_guilds

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

/**
 * Keeps a call going while the app is in the background: a foreground
 * service of type microphone (and camera while it's on, mediaProjection
 * while sharing the screen), with an ongoing notification (tap: back to the
 * app, or to the call over the lock screen while locked; "Hang up").
 * Started when a call starts (after the microphone permission), stopped
 * when it ends; see Calls.kt.
 */
class CallForegroundService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_HANGUP) {
            Calls.instance?.hangupFromNotification()
            return START_NOT_STICKY
        }
        val title = intent?.getStringExtra(EXTRA_TITLE) ?: "Call"
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(CHANNEL, "Calls", NotificationManager.IMPORTANCE_LOW)
            ch.description = "While you're in a call"
            manager.createNotificationChannel(ch)
        }
        // Back to the call: the app, or while the phone's locked the call
        // over the lock screen (CallScreen.kt), never the app over it.
        val open = PendingIntent.getActivity(
            this, 0,
            CallScreenActivity.intent(this),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val hangup = PendingIntent.getService(
            this, 1, Intent(this, CallForegroundService::class.java).setAction(ACTION_HANGUP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        val n = b.setSmallIcon(android.R.drawable.stat_sys_phone_call)
            .setContentTitle(title)
            .setContentText("Tap to return to the call")
            .setContentIntent(open)
            .setOngoing(true)
            .setCategory(Notification.CATEGORY_CALL)
            .addAction(Notification.Action.Builder(null, "Hang up", hangup).build())
            .build()
        val mic = intent?.getBooleanExtra(EXTRA_MIC, true) ?: true
        val camera = intent?.getBooleanExtra(EXTRA_CAMERA, false) ?: false
        val screen = intent?.getBooleanExtra(EXTRA_SCREEN, false) ?: false
        var types = 0
        if (Build.VERSION.SDK_INT >= 30) {
            if (mic) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            if (camera) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
        } else if (Build.VERSION.SDK_INT >= 29) {
            types = ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        }
        if (screen && Build.VERSION.SDK_INT >= 29) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
        val ok = try {
            if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, types) else startForeground(ID, n)
            // Without the microphone type, Android silences the microphone
            // once the app leaves the screen.
            DebugLog.i(RtcEngine.TAG, "call foreground service: microphone $mic, camera $camera, screen $screen")
            true
        } catch (e: Exception) {
            // Android won't start it (a permission missing, or from the
            // background): the call goes on while the app is open.
            DebugLog.w(RtcEngine.TAG, "no call foreground service: ${e.message}")
            stopSelf()
            false
        }
        ready?.let { r ->
            ready = null
            r(ok)
        }
        return START_NOT_STICKY
    }

    companion object {
        private const val CHANNEL = "calls"
        private const val ID = 0x5311
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_MIC = "mic"
        private const val EXTRA_CAMERA = "camera"
        private const val EXTRA_SCREEN = "screen"

        /** Told once the service is in the foreground (or couldn't be). */
        private var ready: ((Boolean) -> Unit)? = null
        private const val ACTION_HANGUP = "org.signalguilds.signal_guilds.HANGUP"

        fun start(context: Context, title: String, mic: Boolean = true, camera: Boolean = false, screen: Boolean = false, onReady: ((Boolean) -> Unit)? = null) {
            val i = Intent(context, CallForegroundService::class.java).putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_MIC, mic).putExtra(EXTRA_CAMERA, camera).putExtra(EXTRA_SCREEN, screen)
            ready?.invoke(false)
            ready = onReady
            try {
                if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
            } catch (e: Exception) {
                DebugLog.w(RtcEngine.TAG, "no call foreground service: ${e.message}")
                ready = null
                onReady?.invoke(false)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, CallForegroundService::class.java))
        }
    }
}
