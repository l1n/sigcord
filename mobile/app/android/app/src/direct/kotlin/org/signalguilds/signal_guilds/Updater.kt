package org.signalguilds.signal_guilds

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.Executors

/**
 * The "signal_guilds/update" channel (lib/updates.dart): installing a newer
 * signal-guilds that its publisher posted in the update group. Dart finds
 * the post and downloads the APK; here we check that it's this app, newer,
 * and signed with the same key, then hand it to Android's PackageInstaller,
 * which asks the person, unless the app is installing it by itself
 * (AutoUpdate.kt) and Android allows that. Android refuses an update signed with
 * another key anyway; checking first means junk never gets that far and
 * the person is told why. One other package is taken, by the old one
 * only: app.sigcord signed with the pinned app signing key
 * (app-signing-cert.sha256), which is sigcord moving there ([MOVE]; Move.kt,
 * lib/move.dart). Nothing here touches the network. The direct build's only
 * (Flavour.kt): Google Play's has no updater.
 */
class Updater(private val app: Context, private val channel: MethodChannel) {
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    /** Android's question, when it came while we weren't in front. */
    private var pending: Intent? = null

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "installed" -> {
                    val me = ours(0)
                    // Running a version at least as new: its notice is done.
                    if (prefs.getLong(KEY_NOTIFIED, 0) <= versionCode(me)) manager.cancel(NOTICE_ID)
                    result.success(mapOf("name" to me.versionName, "code" to versionCode(me)))
                }
                "dir" -> result.success(dir().path)
                "notify" -> {
                    notice(call.argument<String>("name") ?: "", call.argument<Number>("code")?.toLong() ?: 0, call.argument<Boolean>("quiet") == true)
                    result.success(null)
                }
                "takeLaunch" -> {
                    val i = Native.host?.intent
                    val code = i?.getLongExtra(EXTRA_INSTALL, 0) ?: 0
                    i?.removeExtra(EXTRA_INSTALL)
                    result.success(if (code > 0) code else null)
                }
                // Settings → Install updates automatically (AutoUpdate.kt).
                "auto" -> result.success(mapOf("on" to AutoUpdate.on(prefs), "can" to AutoUpdate.possible))
                "setAuto" -> {
                    AutoUpdate.set(prefs, call.argument<Boolean>("on") == true)
                    result.success(null)
                }
                "check", "install" -> {
                    val path = call.argument<String>("path") ?: ""
                    val code = call.argument<Number>("code")?.toLong() ?: 0
                    val install = call.method == "install"
                    val auto = call.argument<Boolean>("auto") == true
                    io.execute {
                        val why = try {
                            problem(File(path), code) ?: when {
                                !install -> ""
                                auto -> quietly(File(path), code)
                                else -> commit(File(path), code)
                            }
                        } catch (e: Exception) {
                            e.message ?: "Couldn't read the update"
                        }
                        main.post { result.success(why) }
                    }
                }
                // The move (Move.kt): install the new app beside us. Only
                // what checks out as the move again, here and now, gets an
                // install session: never another package, never another key.
                "moveInstall" -> {
                    val path = call.argument<String>("path") ?: ""
                    val code = call.argument<Number>("code")?.toLong() ?: 0
                    io.execute {
                        val why = try {
                            when (val p = problem(File(path), code)) {
                                MOVE -> commit(File(path), code, Move.TO)
                                null -> "That's an update of this app, not the move."
                                else -> p
                            }
                        } catch (e: Exception) {
                            e.message ?: "Couldn't read the new app"
                        }
                        main.post { result.success(why) }
                    }
                }
                "moveState" -> result.success(Move.state(app))
                "moveOpen" -> {
                    val backup = File(call.argument<String>("backup") ?: "")
                    val key = call.argument<String>("key") ?: ""
                    val me = call.argument<String>("me") ?: ""
                    val demo = call.argument<Boolean>("demo") == true
                    val h = Native.host
                    // Off the main thread: it copies the backup.
                    io.execute {
                        val r = try {
                            Move.open(app, h, backup, key, me, demo)
                        } catch (e: Exception) {
                            e.message ?: "Couldn't open the new sigcord"
                        }
                        main.post { result.success(r) }
                    }
                }
                // The person says the new app is set up.
                "moveStop" -> {
                    Move.stop(app)
                    result.success(null)
                }
                "openNew" -> result.success(Move.openNew(app, Native.host))
                "takeMoveIn" -> {
                    val i = Native.host?.intent
                    io.execute {
                        val r = try {
                            Move.takeIn(app, i)
                        } catch (e: Exception) {
                            null
                        }
                        main.post { result.success(r) }
                    }
                }
                "moveInDone" -> {
                    val restored = call.argument<Boolean>("restored") == true
                    io.execute {
                        val r = Move.doneIn(app, restored)
                        main.post { result.success(r) }
                    }
                }
                "canInstall" -> result.success(Build.VERSION.SDK_INT < 26 || app.packageManager.canRequestPackageInstalls())
                // Settings → Install unknown apps, for this app (Android 8+;
                // before that it's a setting for the whole phone).
                "allowInstalls" -> {
                    val intent = if (Build.VERSION.SDK_INT >= 26) {
                        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + app.packageName))
                    } else {
                        Intent(Settings.ACTION_SECURITY_SETTINGS)
                    }
                    val h = Native.host
                    result.success(
                        h != null && try {
                            h.startActivity(intent)
                            true
                        } catch (e: Exception) {
                            false
                        }
                    )
                }
                "resumed" -> {
                    pending?.let { confirm(it) }
                    result.success(null)
                }
                // Android's App info for us, where Uninstall is.
                "appInfo" -> {
                    val h = Native.host
                    result.success(
                        h != null && try {
                            h.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + app.packageName)))
                            true
                        } catch (e: Exception) {
                            false
                        }
                    )
                }
                else -> result.notImplemented()
            }
        }
    }

    /** Where downloads wait: our private cache, nothing another app can read. */
    private fun dir() = File(app.cacheDir, "update").apply { mkdirs() }

    @Suppress("DEPRECATION")
    private fun ours(flags: Int): PackageInfo = app.packageManager.getPackageInfo(app.packageName, flags)

    /** Why [apk] isn't an update of this app to [code], or null if it is;
     * [MOVE] if it's the new app, app.sigcord, signed with the pinned key
     * and we're the old package (Move.kt). */
    private fun problem(apk: File, code: Long): String? {
        if (!apk.isFile || !apk.canonicalPath.startsWith(dir().canonicalPath + File.separator)) return "That isn't a downloaded update."
        // Both: some Android versions leave signingInfo out for a file.
        @Suppress("DEPRECATION")
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES else PackageManager.GET_SIGNATURES
        @Suppress("DEPRECATION")
        val theirs = app.packageManager.getPackageArchiveInfo(apk.path, flags) ?: return "The file isn't an app Android can read."
        // The new app, offered to the old one: the move, if its key is ours.
        val move = theirs.packageName == Move.TO && Move.isOld(app)
        if (theirs.packageName != app.packageName && !move) return "The file is another app (${theirs.packageName}), not sigcord."
        val me = ours(flags)
        if (versionCode(theirs) <= versionCode(me)) return "The file isn't newer than the sigcord installed here."
        if (code > 0 && versionCode(theirs) != code) return "The file is version ${theirs.versionName} (${versionCode(theirs)}), not the ($code) its post names."
        val a = Move.signers(theirs) ?: return "The file's signature couldn't be read."
        if (move) return Move.problem(app, a) ?: MOVE
        val b = Move.signers(me) ?: return "This app's own signature couldn't be read."
        if (a != b) return "The file is signed with a different key from this app, so Android won't install it over this one."
        return null
    }

    /** [apk], already checked, installed with no question if Android allows
     * it (AutoUpdate.kt): "" once committed, [LATER] while the app is in
     * front, [ASK] where only the person can say yes (Android before 12,
     * "Install unknown apps" not allowed, the setting off). */
    private fun quietly(apk: File, code: Long): String {
        if (!AutoUpdate.possible || !AutoUpdate.on(prefs) || (Build.VERSION.SDK_INT >= 26 && !app.packageManager.canRequestPackageInstalls())) return ASK
        if (AutoUpdate.inFront(app)) return LATER
        return commit(apk, code, auto = true)
    }

    /** Write [apk] (version [code]) into an install session for [pkg] (this
     * app, or the new one for the move) and commit it: "" once Android is
     * asking ([auto]: installing, or asking after all), else why not. The
     * answer comes to UpdateReceiver. */
    private fun commit(apk: File, code: Long, pkg: String = app.packageName, auto: Boolean = false): String {
        val installer = app.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(pkg)
        params.setSize(apk.length())
        // No question, where Android allows it (Android 12+, an app updating
        // itself, declaring UPDATE_PACKAGES_WITHOUT_USER_ACTION, a recent
        // targetSdk, no other installer owning our updates). Otherwise it
        // answers STATUS_PENDING_USER_ACTION, and UpdateReceiver drops it.
        // No setRequestUpdateOwnership: it only counts on a first install,
        // which for us is only the move, where it would make the old app
        // own app.sigcord's updates (docs/design/updates.md, Installing by
        // itself). Nor setInstallerPackageName: it's us by default.
        if (auto && Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { s ->
                apk.inputStream().use { input ->
                    s.openWrite("signal-guilds.apk", 0, apk.length()).use { out ->
                        input.copyTo(out)
                        s.fsync(out)
                    }
                }
                // Mutable: the installer adds the status. Explicit, so only
                // our receiver gets it.
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                val done = PendingIntent.getBroadcast(app, id, Intent(app, UpdateReceiver::class.java).putExtra(EXTRA_AUTO, auto), flags)
                // What the new version, started for the answer, checks
                // before it says it updated (updated()), and what it starts
                // again (AutoUpdate.replaced). On disk before Android can
                // end this process. The move replaces nothing.
                if (pkg == app.packageName) prefs.edit().putLong(KEY_INSTALLING, code).also { AutoUpdate.note(app, it, code) }.commit()
                s.commit(done.intentSender)
            }
        } catch (e: Exception) {
            installer.abandonSession(id)
            return "Android's installer refused it: ${e.message}"
        }
        return ""
    }

    /** Android's own "Update this app?". From the window while we're in
     * front; otherwise when we're next resumed (Android won't start an
     * activity from the background). */
    fun confirm(question: Intent) {
        val h = Native.host
        if (h == null || !Native.foreground) {
            pending = question
            return
        }
        pending = null
        try {
            h.startActivity(question)
        } catch (e: Exception) {
            finished(PackageInstaller.STATUS_FAILURE, e.message)
        }
    }

    /** The new app has restored and we've stopped (MoveProvider): Dart
     * stops the account and shows where sigcord went (lib/move.dart). */
    fun moved() {
        channel.invokeMethod("moved", null)
    }

    /** The old app opened us again, already running, with its backup: Dart's
     * start screen takes it in, if it's still showing (lib/main.dart). */
    fun newIntent(intent: Intent) {
        if (Move.handedIn(intent)) channel.invokeMethod("moveIn", null)
    }

    /** How the install ended (a successful update ends this process first). */
    fun finished(status: Int, message: String?) {
        val s = when (status) {
            PackageInstaller.STATUS_SUCCESS -> "success"
            PackageInstaller.STATUS_FAILURE_ABORTED -> "aborted"
            else -> "failed"
        }
        if (status != PackageInstaller.STATUS_SUCCESS) AutoUpdate.forget(prefs)
        channel.invokeMethod("result", mapOf("status" to s, "message" to message))
    }

    /** Installing by itself, Android wanted the person after all, and the
     * session was dropped (AutoUpdate.declined): Install asks as before. */
    fun asked() {
        AutoUpdate.forget(prefs)
        channel.invokeMethod("result", mapOf("status" to ASK))
    }

    /** "Update available", once per version; tapping it installs. [quiet]:
     * no heads-up and no sound, as NotificationCompat's setSilent does it. */
    private fun notice(name: String, code: Long, quiet: Boolean) {
        if (code <= prefs.getLong(KEY_NOTIFIED, 0)) return
        if (!channel(app, manager)) return
        val open = Intent(app, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            .putExtra(EXTRA_INSTALL, code)
        val pi = PendingIntent.getActivity(app, NOTICE_ID, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, CHANNEL) else Notification.Builder(app)
        b.setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("Update available: $name")
            .setContentText("Tap to install it")
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setGroup("sg-update")
        if (quiet && Build.VERSION.SDK_INT >= 26) b.setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        manager.notify(NOTICE_ID, b.build())
        prefs.edit().putLong(KEY_NOTIFIED, code).apply()
    }

    companion object {
        /** What check answers for the new app, app.sigcord, signed with the
         * pinned key, offered to the old package (lib/updates.dart's
         * UpdateNative.move): not an update, the move (Move.kt). */
        const val MOVE = "move"

        /** What an install by itself answers while the app is in front:
         * try again at the next safe moment (UpdateNative.later). */
        const val LATER = "later"

        /** ... and where only the person can say yes: the offer waits for
         * Install, as before (UpdateNative.ask). Also a result's status. */
        const val ASK = "ask"

        /** On a session's answer: it was meant to go by itself. */
        const val EXTRA_AUTO = "sg_update_auto"
        private const val CHANNEL = "updates"
        // Even: Notify.kt's ids (and so its PendingIntents' codes) are odd.
        private const val NOTICE_ID = 0x5500
        private const val UPDATED_ID = 0x5502
        private const val EXTRA_INSTALL = "sg_update_install"
        private const val KEY_NOTIFIED = "notified_code"
        private const val KEY_INSTALLING = "installing_code"
        private const val CORAL = 0xFFE8503A.toInt()

        @Suppress("DEPRECATION")
        private fun versionCode(p: PackageInfo): Long = if (Build.VERSION.SDK_INT >= 28) p.longVersionCode else p.versionCode.toLong()

        /** The Updates channel, if we may notify. Made when first needed,
         * not at start: with no update group configured, there's no
         * Updates category in the app's notification settings either. */
        private fun channel(app: Context, manager: NotificationManager): Boolean {
            if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(Notify.PERMISSION) != PackageManager.PERMISSION_GRANTED) return false
            if (Build.VERSION.SDK_INT >= 26) {
                val ch = NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_DEFAULT)
                ch.description = "When a newer sigcord is ready to install, and when it has installed"
                manager.createNotificationChannel(ch)
            }
            return true
        }

        /** Our own install session ended in success: "sigcord updated to
         * 1.2.3", whose tap opens it, as Signal's own APK says "Signal
         * successfully updated" (ApkUpdateNotifications.showUpdateSuccess).
         * Android ends the app as it replaces it and leaves the person on
         * the home screen, so this is the only word that it worked. Runs in
         * the new version, which Android starts for the answer. Only when
         * the version now running is the one we committed, and once: a
         * repeated or stray success says nothing. Installs by adb or a
         * store never reach UpdateReceiver at all. */
        fun updated(context: Context) {
            val app = context.applicationContext
            DebugLog.init(app)
            val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
            val code = prefs.getLong(KEY_INSTALLING, 0)
            @Suppress("DEPRECATION")
            val me = app.packageManager.getPackageInfo(app.packageName, 0)
            if (code <= 0 || versionCode(me) != code) {
                DebugLog.w("SGUpdate", "install succeeded, but running ${versionCode(me)}, not the $code we installed; not saying it updated")
                return
            }
            prefs.edit().remove(KEY_INSTALLING).apply()
            DebugLog.i("SGUpdate", "updated to ${me.versionName} ($code)")
            val manager = app.getSystemService(NotificationManager::class.java)
            if (!channel(app, manager)) return
            val open = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            val pi = PendingIntent.getActivity(app, UPDATED_ID, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            @Suppress("DEPRECATION")
            val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, CHANNEL) else Notification.Builder(app)
            b.setSmallIcon(R.drawable.ic_stat_sigcord)
                .setColor(CORAL)
                .setContentTitle("sigcord updated to ${me.versionName}")
                .setContentText("Tap to open it")
                .setAutoCancel(true)
                .setContentIntent(pi)
                .setGroup("sg-update")
            manager.notify(UPDATED_ID, b.build())
        }
    }
}

/** PackageInstaller's answers about our session. Not exported. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            // Meant to go by itself: not Android's question in front of
            // whoever is using the phone. Dropped; the offer stays.
            if (intent.getBooleanExtra(Updater.EXTRA_AUTO, false)) {
                AutoUpdate.declined(context, intent)
                Flavour.updater?.asked()
                return
            }
            val question: Intent? = if (Build.VERSION.SDK_INT >= 33) {
                intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
            }
            question?.let { Flavour.updater?.confirm(it) }
            return
        }
        // Success replaced this app: we're the new version, in a process
        // started for this, usually with no Updater (or Dart) yet. Unless
        // it was the new app installed beside us (the move: Move.kt).
        val pkg = intent.getStringExtra(PackageInstaller.EXTRA_PACKAGE_NAME)
        if (status == PackageInstaller.STATUS_SUCCESS && (pkg == null || pkg == context.packageName)) Updater.updated(context)
        Flavour.updater?.finished(status, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE))
    }
}
