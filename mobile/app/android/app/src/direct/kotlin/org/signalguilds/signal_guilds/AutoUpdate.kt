package org.signalguilds.signal_guilds

import android.app.ActivityManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.PowerManager

/**
 * Installing updates by themselves (Settings → Install updates
 * automatically; lib/updates.dart, docs/design/updates.md, Installing by
 * itself). Android 12+ lets an app that holds REQUEST_INSTALL_PACKAGES and
 * declares UPDATE_PACKAGES_WITHOUT_USER_ACTION update itself without asking
 * (PackageInstaller.SessionParams.setRequireUserAction), when the new APK
 * targets a recent enough SDK and no other installer owns its updates.
 * Otherwise Android still asks, and we leave it for the person: the offer
 * waits for Install, as before. Updater.kt makes the session; here is when
 * it may, and what comes back afterwards. The direct build's only.
 */
object AutoUpdate {
    private const val KEY_ON = "auto_install"

    /** The versionCode being installed while the friend map shared in the
     * background (LocationShareService running), so the new version starts
     * it again ([replaced]). */
    private const val KEY_LOCATION = "location_for_code"

    /** On unless the person turned it off. */
    fun on(prefs: SharedPreferences) = prefs.getBoolean(KEY_ON, true)

    fun set(prefs: SharedPreferences, on: Boolean) = prefs.edit().putBoolean(KEY_ON, on).apply()

    /** Whether this Android can install an update without asking at all. */
    val possible get() = Build.VERSION.SDK_INT >= 31

    /**
     * Whether installing now would pull the app out from under the person:
     * our window in front, or another app's screen we opened (a picker, the
     * share sheet) on top of it in our task. With the screen off, never.
     */
    fun inFront(app: Context): Boolean {
        if (!app.getSystemService(PowerManager::class.java).isInteractive) return false
        if (Native.foreground) return true
        if (Build.VERSION.SDK_INT >= 32) {
            val tasks = try {
                app.getSystemService(ActivityManager::class.java).appTasks
            } catch (e: Exception) {
                emptyList()
            }
            if (tasks.any { t -> try { t.taskInfo.isVisible } catch (e: Exception) { false } }) return true
        }
        return false
    }

    /** Before an install of version [code] of this app: what to start
     * again in the new version. Written with the rest before committing. */
    fun note(app: Context, edit: SharedPreferences.Editor, code: Long) {
        edit.putLong(KEY_LOCATION, if (sharingLocation(app)) code else 0)
    }

    /** The install didn't happen: nothing to start again. */
    fun forget(prefs: SharedPreferences) = prefs.edit().remove(KEY_LOCATION).apply()

    /** The friend map's background sharing (Location.kt) is running. */
    private fun sharingLocation(app: Context): Boolean = try {
        // Deprecated for other apps' services; still lists our own.
        @Suppress("DEPRECATION")
        app.getSystemService(ActivityManager::class.java).getRunningServices(Int.MAX_VALUE)
            .any { it.service.packageName == app.packageName && it.service.className == LocationShareService::class.java.name && it.foreground }
    } catch (e: Exception) {
        false
    }

    /**
     * Android wanted the person for a session we meant to go by itself
     * (another installer owns our updates, too many in a row, a new rule):
     * drop it rather than put Android's question in front of someone who
     * didn't ask. The offer stays, and Install asks as before.
     */
    fun declined(context: Context, intent: Intent) {
        val id = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
        DebugLog.init(context.applicationContext)
        DebugLog.i("SGUpdate", "Android asks before installing this update: leaving it for the person")
        if (id < 0) return
        try {
            context.packageManager.packageInstaller.abandonSession(id)
        } catch (e: Exception) {
            DebugLog.w("SGUpdate", "abandoning the session: $e")
        }
    }

    /**
     * MY_PACKAGE_REPLACED, in the new version: Android ended the old one,
     * with its foreground services. Stay connected comes back by itself
     * (BootReceiver, Background.kt). Sharing on the friend map comes back
     * here, if it ran when we installed this version: its service through
     * its own start (Location.kt), now, while Android allows a foreground
     * service to start after an update; then the app without a window, as
     * Stay connected does, so the map goes on sharing, or stops it.
     */
    fun replaced(context: Context) {
        val app = context.applicationContext
        val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
        val code = prefs.getLong(KEY_LOCATION, 0)
        if (code <= 0) return
        prefs.edit().remove(KEY_LOCATION).apply()
        @Suppress("DEPRECATION")
        val me = app.packageManager.getPackageInfo(app.packageName, 0)
        @Suppress("DEPRECATION")
        val running = if (Build.VERSION.SDK_INT >= 28) me.longVersionCode else me.versionCode.toLong()
        if (running != code) return
        DebugLog.init(app)
        DebugLog.i("SGUpdate", "updated while sharing on the friend map: starting it again")
        LocationShareService.start(app)
        Native.engine(app)
    }
}

/** MY_PACKAGE_REPLACED: what ran before our own update ([AutoUpdate.replaced]). */
class ReplacedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) AutoUpdate.replaced(context)
    }
}
