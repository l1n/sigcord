package org.signalguilds.signal_guilds

import android.app.NotificationManager
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.format.Formatter
import java.io.File
import java.util.UUID

/**
 * The old app's side of the move to com.noblejury.sigcord (Moving.kt says
 * what that is, and has what both sides need): finding the new app, handing
 * it a backup, and stopping for good once it has restored. In the direct
 * build only, the one the old package is built from (lib/move.dart,
 * lib/move_offer.dart; Updater.kt has the channel).
 *
 * The new app may have come from the update group, installed by us (Updater.kt,
 * our key only), or from Google Play, signed with Google's: [Moving.trusted]
 * takes either, already installed.
 *
 * Until then this one works as ever, and has everything: the new app may be
 * killed, unlinked or uninstalled half-way, and nothing is lost.
 *
 * How we learn the move is done: the new app tells us, through our provider,
 * once it has restored, and we believe it only from com.noblejury.sigcord
 * signed as it should be (the caller's uid, checked by Android), about the
 * account we handed over. A file the new app left somewhere couldn't say
 * that: it can't write into our storage, and seeing com.noblejury.sigcord
 * installed says nothing about whether it's set up. Anyone who sets the new
 * app up some other way stops this one themselves (lib/move.dart).
 */
object Move {
    // In the "updates" preferences (Updater.kt), where they always were.
    private const val KEY_MOVED = "moved"
    private const val KEY_ME = "move_me"
    private const val KEY_LATER = "move_later"
    private const val KEY_REFUSED = "move_refused"
    private const val KEY_NEED = "move_need"
    private const val KEY_STAY_OFF = "move_stay_off"

    /** The account a linked new app asked us to bring over, until Dart takes
     * it ([takeWanted]). In memory: if we end first, the move screen's button
     * does the same. */
    @Volatile private var wanted: String? = null

    /** What the last messages out of here may take. */
    private const val LAST_MS = 60_000L

    fun prefs(app: Context) = app.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** The new app installed here, signed with our key or Google's. */
    private fun ready(app: Context) = Moving.isOld(app) && Moving.trusted(app)

    /** Why a file of the new app, signed by [theirs], isn't the move (its
     * package, version and post were checked already), or null if it is. */
    fun problem(app: Context, theirs: Set<String>): String? {
        if (!Moving.isOld(app)) return "The file is another app (${Moving.TO}), not sigcord."
        val ours = Moving.ours(app)
        if (ours.isEmpty()) return "The file says it's the new sigcord (${Moving.TO}), but this build doesn't know sigcord's key to check it."
        if (!MoveTrust.mayInstall(theirs, ours)) return "The file says it's the new sigcord (${Moving.TO}), but isn't signed with sigcord's key."
        if (Moving.installed(app, Moving.TO) != null && !Moving.trusted(app)) return "Another app called ${Moving.TO} is installed here, not signed with sigcord's key. Remove it first."
        return null
    }

    /** Why the update group's new app can't be installed here, or null: one
     * from Google Play is there already, which ours can't replace. */
    fun taken(app: Context, theirs: Set<String>): String? {
        val there = Moving.installed(app, Moving.TO) ?: return null
        return if (Moving.signers(there) == theirs) null else "The new sigcord is on this phone already, from Google Play."
    }

    /** For lib/move_offer.dart: whether we've moved, and the new app here. */
    fun state(app: Context): Map<String, Any?> {
        val p = if (Moving.isOld(app)) Moving.installed(app, Moving.TO) else null
        val s = prefs(app)
        return mapOf(
            "old" to Moving.isOld(app),
            "moved" to moved(app),
            "installed" to (p != null),
            "pinned" to (p != null && ready(app)),
            "takes" to (p != null && Moving.knows(app)),
            "play" to (p != null && fromPlay(app)),
            "code" to p?.let { if (Build.VERSION.SDK_INT >= 28) it.longVersionCode else @Suppress("DEPRECATION") it.versionCode.toLong() },
            "later" to s.getLong(KEY_LATER, 0),
            "refused" to s.getString(KEY_REFUSED, null),
            "need" to Formatter.formatShortFileSize(app, s.getLong(KEY_NEED, 0)),
        )
    }

    private fun fromPlay(app: Context) = try {
        val by = if (Build.VERSION.SDK_INT >= 30) app.packageManager.getInstallSourceInfo(Moving.TO).installingPackageName
        else @Suppress("DEPRECATION") app.packageManager.getInstallerPackageName(Moving.TO)
        by == "com.android.vending"
    } catch (e: Exception) {
        false
    }

    /** Not now: the banner comes back a day later (lib/move_offer.dart). */
    fun later(app: Context, at: Long) = prefs(app).edit().putLong(KEY_LATER, at).apply()

    fun moved(app: Context) = Moving.isOld(app) && prefs(app).getBoolean(KEY_MOVED, false)

    /** Moved, from now on: at its next start this copy opens nothing but
     * where sigcord went. */
    private fun mark(app: Context) {
        // Said twice, it's off by our own doing, not the person's.
        val stayOff = if (moved(app)) prefs(app).getBoolean(KEY_STAY_OFF, false) else Background.chosenOff(app)
        prefs(app).edit().putBoolean(KEY_MOVED, true).putBoolean(KEY_STAY_OFF, stayOff).commit()
        handed(app).deleteRecursively()
        File(app.filesDir, "move").deleteRecursively()
    }

    /** Stop for good: the new app has restored, or the person says it's set
     * up. Stay connected off (a reboot doesn't start it either); Dart, if
     * it's running, has stopped the account (lib/move.dart's stopHere). */
    fun stop(app: Context) {
        if (!Moving.isOld(app)) return
        mark(app)
        Background.off(app)
        // Nothing left up to press or to reply in: that would go nowhere.
        app.getSystemService(NotificationManager::class.java).cancelAll()
        DebugLog.i("SGMove", "moved to ${Moving.TO}: this copy has stopped")
    }

    /** The new app has restored: Dart, if it's running, lets what's still on
     * its way out go first, and then calls [stop]. We stay up for that, but
     * not for long. */
    private fun restored(app: Context) {
        if (Flavour.updater == null) return stop(app)
        mark(app)
        Handler(Looper.getMainLooper()).postDelayed({ if (moved(app)) Background.off(app) }, LAST_MS)
    }

    /** Start this copy again, only while the new app is gone or has no
     * account: uninstalled or cleared after the move (the two look alike),
     * and all there was is still here. True if it may run. */
    fun again(app: Context): Boolean {
        if (!moved(app)) return true
        if (Moving.trusted(app) && newState(app)?.get("linked") != false) return false
        val s = prefs(app)
        if (!s.getBoolean(KEY_STAY_OFF, false)) Background.offUndone(app)
        s.edit().remove(KEY_MOVED).remove(KEY_LATER).commit()
        DebugLog.i("SGMove", "the new app has no account: this copy runs again")
        return true
    }

    /** The new app has asked for everything, for this account: once. */
    fun takeWanted(): String? = wanted.also { wanted = null }

    /** How the new app stands, by its own word: {linked, waiting, same}. */
    fun newState(app: Context): Map<String, Any?>? = Moving.tell(app, Moving.STATE, Moving.who(app))?.let {
        mapOf("linked" to it.getBoolean("linked"), "waiting" to it.getBoolean("waiting"), "same" to if (it.containsKey("same")) it.getBoolean("same") else null)
    }

    /** The person came back to this copy: what was handed over goes. */
    fun back(app: Context) {
        if (Moving.isOld(app)) handed(app).deleteRecursively()
    }

    /** The backup's copy for the new app, where our provider serves it
     * (cache/shared, read-only, to whoever an intent grants it). */
    private fun handed(app: Context) = File(AttachmentProvider.sharedDir(app), Moving.HANDED).parentFile!!

    /** Start the new app with [backup] (its recovery key [key], the account
     * [me]; [demo]: made in the demo), which goes to it alone and not until
     * it's linked to that account: "" once it's started, else why not.
     * [theme] and [lock]: this app's own (Moving.EXTRA_THEME). */
    fun open(app: Context, backup: File, key: String, me: String, demo: Boolean, theme: String?, lock: Boolean): String {
        if (!Moving.isOld(app)) return "This is the new sigcord already."
        if (!ready(app)) return "The new sigcord isn't installed yet, or isn't signed with sigcord's key."
        if (!Moving.knows(app)) return "The new sigcord here is too old to take your backup. Update it first."
        val data = File(app.applicationInfo.dataDir).canonicalPath + File.separator
        if (!backup.isFile || !backup.canonicalPath.startsWith(data)) return "That backup isn't one of this app's."
        if (key.isBlank() || me.isBlank()) return "The backup's key or account is missing."
        val there = Moving.tell(app, Moving.STATE, me) ?: return "The new sigcord didn't answer. Open it, then come back here."
        if (there.getBoolean("linked")) return "The new sigcord is set up already: a backup can't go in."
        if (!there.getBoolean("waiting")) return "The new sigcord isn't linked yet. Link it first, then come back here."
        if (!there.getBoolean("same")) return "The new sigcord is linked to another Signal account."
        val dir = handed(app).apply { deleteRecursively(); mkdirs() }
        // The new app's own copy: ours only changes folders.
        val need = MoveTrust.room(backup.length(), copies = 1)
        if (dir.usableSpace < need) {
            fun say(n: Long) = Formatter.formatShortFileSize(app, n)
            return "This phone is too full: the move needs about ${say(need)} free, and there's ${say(dir.usableSpace)}. Make room, then open it again."
        }
        val copy = File(AttachmentProvider.sharedDir(app), Moving.HANDED)
        if (!backup.renameTo(copy)) backup.copyTo(copy, overwrite = true)
        val uri = AttachmentProvider.uriFor(app, copy) ?: return "Couldn't hand the backup over."
        // Whose account the new app's word is about ([said]).
        prefs(app).edit().putString(KEY_ME, me).remove(KEY_REFUSED).remove(KEY_NEED).commit()
        val why = Moving.open(app) {
            it.putExtra(Moving.EXTRA_IN, true)
                .putExtra(Moving.EXTRA_ID, UUID.randomUUID().toString())
                .putExtra(Moving.EXTRA_KEY, key)
                .putExtra(Moving.EXTRA_ME, me)
                .putExtra(Moving.EXTRA_DEMO, demo)
                .putExtra(Moving.EXTRA_THEME, theme)
                .putExtra(Moving.EXTRA_LOCK, lock)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .clipData = ClipData.newRawUri("backup", uri)
        }
        if (why.isEmpty()) DebugLog.i("SGMove", "opened ${Moving.TO} with the backup")
        return why
    }

    /** [who]: the account the new app is linked to. Whether we'd bring ours
     * over, {ok, why}; it's Dart, once we're opened, that does it. */
    private fun want(app: Context, who: String?): Bundle {
        val why = MoveTrust.sameAccount(Moving.who(app), who) ?: if (moved(app) || Moving.linked(app)) null else Moving.NOTHING
        wanted = if (why == null) who else null
        DebugLog.i("SGMove", "the new app is linked and asks for everything: ${why ?: "yes"}")
        return Bundle().apply {
            putBoolean("ok", why == null)
            putString("why", why)
        }
    }

    /** The new app, plain (the stopped copy's "Open the new sigcord"). */
    fun openNew(app: Context): Boolean = ready(app) && Moving.open(app).isEmpty()

    /** From [MoveProvider], the new app's word (Moving.fromOther checked it
     * is): it's linked and wants everything, it has restored, or it can't
     * take the backup in. */
    fun said(app: Context, method: String, arg: String?, extras: Bundle?): Bundle? {
        if (!Moving.isOld(app)) return null
        if (method == Moving.WANT) return want(app, arg)
        val ours = prefs(app).getString(KEY_ME, null)
        val ok = when (method) {
            Moving.MOVED -> (ours != null && ours == arg).also { if (it) restored(app) else DebugLog.w("SGMove", "the new app restored another account than the one handed over: not stopping") }
            // Kept for the move screen, should this process have been
            // started only to hear it.
            Moving.REFUSED -> {
                prefs(app).edit().putString(KEY_REFUSED, arg).putLong(KEY_NEED, extras?.getLong("need") ?: 0).commit()
                handed(app).deleteRecursively()
                DebugLog.i("SGMove", "the new app can't take the backup in: $arg")
                true
            }
            else -> return null
        }
        // Dart, if it's running, stops the account or says why.
        if (ok) Handler(Looper.getMainLooper()).post { Flavour.updater?.moveSaid(method) }
        return Bundle().apply { putBoolean("ok", ok) }
    }
}
