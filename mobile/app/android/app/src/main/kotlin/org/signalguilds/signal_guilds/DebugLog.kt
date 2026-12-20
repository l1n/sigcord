package org.signalguilds.signal_guilds

import android.content.Context
import android.os.Build
import android.util.Log
import java.io.File

/**
 * The debug log (docs/design/debug-log.md). Rust's guild-log writes it,
 * scrubbed, to no_backup/logs (kept out of Google's backups) and to logcat
 * under the tag "sigcord". Started first thing in the process
 * (Native.engine), before Dart, linking or the Signal connection, so their
 * trouble is in it. Kotlin's warnings go in through here, the same calls as
 * android.util.Log's; before it starts, or if the library can't load, they
 * go to logcat alone, as before.
 */
object DebugLog {
    @Volatile private var on = false

    @JvmStatic private external fun nativeInit(dir: String, app: String): Boolean

    @JvmStatic private external fun nativeLog(level: Int, tag: String, msg: String)

    fun init(context: Context) {
        if (on) return
        try {
            // The same library Dart opens; loading it twice shares it.
            System.loadLibrary("guild_ffi")
            on = nativeInit(File(context.noBackupFilesDir, "logs").path, version(context))
        } catch (e: Throwable) {
            Log.w("sigcord", "no debug log: $e")
        }
    }

    /** "1.0.0 (1001)": versionName (versionCode), as the header shows it. */
    private fun version(context: Context): String = try {
        @Suppress("DEPRECATION")
        val p = context.packageManager.getPackageInfo(context.packageName, 0)
        @Suppress("DEPRECATION")
        val code = if (Build.VERSION.SDK_INT >= 28) p.longVersionCode else p.versionCode.toLong()
        "${p.versionName} ($code)"
    } catch (e: Exception) {
        "unknown"
    }

    fun e(tag: String, msg: String, t: Throwable? = null) = log(1, Log.ERROR, tag, msg, t)

    fun w(tag: String, msg: String, t: Throwable? = null) = log(2, Log.WARN, tag, msg, t)

    fun i(tag: String, msg: String, t: Throwable? = null) = log(3, Log.INFO, tag, msg, t)

    private fun log(level: Int, priority: Int, tag: String, msg: String, t: Throwable?) {
        // What threw and where, cut short: not pages of frames.
        val text = if (t == null) msg else "$msg: ${Log.getStackTraceString(t).ifEmpty { t.toString() }.take(2000)}"
        if (on) {
            try {
                nativeLog(level, tag, text)
                return
            } catch (e: Throwable) {
                // Fall through to logcat.
            }
        }
        Log.println(priority, tag, text)
    }
}
