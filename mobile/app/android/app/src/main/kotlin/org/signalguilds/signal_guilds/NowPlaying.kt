package org.signalguilds.signal_guilds

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.service.notification.NotificationListenerService
import io.flutter.plugin.common.MethodChannel

/**
 * What the phone's music app is playing, for friends picked in Listening
 * (lib/map_listening.dart; docs/design/friend-map.md, What we're listening
 * to). Android tells an app about others' media sessions only with
 * notification access, so [MediaAccess] is a notification listener, one
 * that never listens. Only the app, title and artist go to Dart; core
 * decides which apps count, and whether anything is sent.
 */
class NowPlaying(private val app: Context, private val channel: MethodChannel) {
    private val main = Handler(Looper.getMainLooper())
    private val sessions = app.getSystemService(MediaSessionManager::class.java)
    private val us = ComponentName(app, MediaAccess::class.java)
    private var watching = false
    private val hooked = mutableListOf<Pair<MediaController, MediaController.Callback>>()
    private var last: Map<String, Any>? = null

    private val changed = MediaSessionManager.OnActiveSessionsChangedListener { hook(it ?: emptyList()) }

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "allowed" -> result.success(allowed())
                "settings" -> {
                    settings()
                    result.success(null)
                }
                "watch" -> result.success(watch(call.argument<Boolean>("on") == true))
                else -> result.notImplemented()
            }
        }
    }

    private fun allowed(): Boolean =
        Settings.Secure.getString(app.contentResolver, "enabled_notification_listeners").orEmpty()
            .split(':').any { ComponentName.unflattenFromString(it) == us }

    /** Our own switch where Android has a page for it (11+), else the list. */
    private fun settings() {
        val list = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
        val own = if (Build.VERSION.SDK_INT >= 30) {
            Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, us.flattenToString())
        } else list
        for (i in listOf(own, list)) {
            try {
                (Native.host ?: app).startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return
            } catch (e: Exception) {
                DebugLog.w(TAG, "no notification access settings: $e")
            }
        }
    }

    /** Whether we now watch: not without access, and Dart asks again. */
    private fun watch(on: Boolean): Boolean {
        if (on == watching) return watching
        if (!on) {
            watching = false
            sessions.removeOnActiveSessionsChangedListener(changed)
            hook(emptyList())
            return false
        }
        if (!allowed()) return false
        try {
            sessions.addOnActiveSessionsChangedListener(changed, us, main)
            watching = true
            hook(sessions.getActiveSessions(us))
        } catch (e: SecurityException) {
            DebugLog.w(TAG, "no access to media sessions: $e")
        }
        return watching
    }

    private fun hook(now: List<MediaController>) {
        hooked.forEach { (c, cb) -> c.unregisterCallback(cb) }
        hooked.clear()
        for (c in now) {
            val cb = object : MediaController.Callback() {
                override fun onPlaybackStateChanged(state: PlaybackState?) = tell()
                override fun onMetadataChanged(metadata: MediaMetadata?) = tell()
            }
            c.registerCallback(cb, main)
            hooked += c to cb
        }
        tell()
    }

    /** The first playing session of a music app, if core will take it for one;
     * they come most important first. */
    private fun tell() {
        val playing = hooked.map { it.first }.filter { it.playbackState?.state == PlaybackState.STATE_PLAYING }.mapNotNull(::read)
        val now = playing.firstOrNull { it["audio"] == true } ?: playing.firstOrNull()
        if (now == last) return
        last = now
        channel.invokeMethod("playing", now)
    }

    private fun read(c: MediaController): Map<String, Any>? {
        val m = c.metadata ?: return null
        val title = m.getString(MediaMetadata.METADATA_KEY_TITLE) ?: return null
        val artist = m.getString(MediaMetadata.METADATA_KEY_ARTIST) ?: m.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST) ?: ""
        val audio = Build.VERSION.SDK_INT >= 26 && try {
            app.packageManager.getApplicationInfo(c.packageName, 0).category == ApplicationInfo.CATEGORY_AUDIO
        } catch (e: Exception) {
            false
        }
        return mapOf("app" to c.packageName, "audio" to audio, "title" to title, "artist" to artist)
    }

    private companion object {
        const val TAG = "SGListening"
    }
}

/**
 * Only there to be allowed: with notification access given to it, Android
 * lets [NowPlaying] see media sessions. It takes no notifications (the
 * manifest turns every kind off, on Android 12 and later) and lets go as
 * soon as it's connected, so none reach it on older ones either.
 */
class MediaAccess : NotificationListenerService() {
    override fun onListenerConnected() = requestUnbind()
}
