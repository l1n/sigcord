package org.signalguilds.signal_guilds

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import java.io.File
import java.security.MessageDigest

/**
 * sigcord's move to a package of its own, com.noblejury.sigcord
 * (docs/design/updates.md, The move; docs/release/google-play.md, Moving
 * testers).
 *
 * Testers' installs are the old package, org.signalguilds.signal_guilds,
 * signed with the Mac's debug key. sigcord is now com.noblejury.sigcord,
 * signed with its own release key, or with Google's when Play installs it.
 * To Android that's another app: it installs beside the old one, no
 * uninstall first, and shares nothing with it. So the two hand over
 * themselves:
 *
 *  1. The old app finds the new one on the phone, however it got there, or
 *     installs the one the update group offers (Updater.kt), and offers the
 *     move (lib/move_offer.dart, lib/move.dart). The new app's first screen
 *     offers it too. Nothing changes in the old one yet: it goes on
 *     receiving.
 *  2. The new app is linked, as a device of its own, and doesn't receive
 *     yet: from here on Signal keeps what comes for it
 *     (guild_core::linking::restore).
 *  3. It asks the old one for everything ([WANT]) and opens it. The old one
 *     catches up with Signal, makes a backup (Settings' own) and starts the
 *     new one with it: a read grant on one content:// URI of the old one's
 *     AttachmentProvider, and its recovery key (Move.open).
 *  4. The new app takes it in (MoveIn), restores it, tells the old one
 *     ([MOVED]), which stops for good, and only then starts receiving. What
 *     came since step 2 is in the backup and comes again: it counts once.
 *
 * In that order nothing is missing, however long any step takes, and
 * whatever is killed in between: until step 4 is done the old one has
 * everything and works as before.
 *
 * A backup holds no Signal keys (Client::export_backup), so the new app is a
 * new linked device and the two never share one device's credentials. The
 * old one stops so the account isn't run twice on one phone (two sets of
 * notifications, two connections), and so nobody keeps using a copy that
 * gets no more updates.
 *
 * Here is what both sides need: who's on the phone, whether it's really
 * them ([MoveTrust]), and what each tells the other. The new app's side is
 * MoveIn.kt, in every build; the old app's is Move.kt, in the direct ones
 * (src/direct): Google Play's build is never the old package.
 */
object Moving {
    /** Where sigcord moved: its package for good, on Google Play too. */
    const val TO = "com.noblejury.sigcord"

    /** The package it moved from (app/build.gradle's SG_APP_ID builds it). */
    const val FROM = "org.signalguilds.signal_guilds"

    // Extras on the other app's launch intent: extras rather than an action,
    // so it matches the launcher's intent filter whatever Android's rules
    // for explicit intents become.
    /** The old app hands the new one its backup, with these. */
    const val EXTRA_IN = "sg_move_in"
    const val EXTRA_ID = "sg_move_id"
    const val EXTRA_KEY = "sg_move_key"
    const val EXTRA_ME = "sg_move_me"
    const val EXTRA_DEMO = "sg_move_demo"

    /** What isn't in the copy, being this app's own: its theme, and whether
     * App lock was on, which the new one says is off there. */
    const val EXTRA_THEME = "sg_move_theme"
    const val EXTRA_LOCK = "sg_move_lock"

    /** The one file the old app's provider serves for it (Move.open). */
    const val HANDED = "/move/sigcord-move.sgbackup"

    /** The new app opens the old one at its move screen. */
    const val EXTRA_SHOW = "sg_move_show"

    // What each calls on the other's MoveProvider.
    /** Either: how it stands ([here]), and with the caller's account,
     * whether it's the same one. */
    const val STATE = "state"

    /** The new one, linked to this account, asks the old one to bring
     * everything over (Move.said). */
    const val WANT = "want"

    /** The new one, once it has restored (with the account). */
    const val MOVED = "moved"

    /** The new one, when it can't take the backup in (why). */
    const val REFUSED = "refused"

    // Why it can't, as lib/move_offer.dart words them.
    const val LINKED = "linked"
    const val SPACE = "space"
    const val FAILED = "failed"

    /** ... or why the old one won't bring anything: it has another account,
     * or none. */
    const val ACCOUNT = "account"
    const val NOTHING = "nothing"

    private const val KEY_ACCOUNT = "account"
    private const val KEY_WAITING = "waiting"
    private const val KEY_WHO = "who"
    private const val KEY_DEMO = "demo"

    fun prefs(app: Context) = app.getSharedPreferences("move", Context.MODE_PRIVATE)

    /** This install is the old package, which moves. */
    fun isOld(app: Context) = app.packageName == FROM

    /** The one across: the new app for the old, the old for the new. */
    fun other(app: Context) = if (isOld(app)) TO else FROM

    private fun meta(app: Context, pkg: String): Bundle? = try {
        @Suppress("DEPRECATION")
        app.packageManager.getApplicationInfo(pkg, PackageManager.GET_META_DATA).metaData
    } catch (e: PackageManager.NameNotFoundException) {
        null
    }

    /** Our own key, as this build knows it (app/build.gradle). */
    fun ours(app: Context) = MoveTrust.pins(meta(app, app.packageName)?.getString("org.signalguilds.app_signer"))

    private fun play(app: Context): Set<String> {
        val m = meta(app, app.packageName)
        val debuggable = (app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        return MoveTrust.play(m?.getString("org.signalguilds.play_signers"), m?.getString("org.signalguilds.test_play_signer"), debuggable)
    }

    /** SHA-256 of each certificate a package (or a file's) is signed with
     * now. With key rotation or Google's hybrid that's the last one, not the
     * ones before it; [PackageInfo.signatures] would give the first
     * (AOSP's PackageInfoCommonUtils), so it's only for Android before 9,
     * and for a file whose signingInfo Android left out. */
    @Suppress("DEPRECATION")
    fun signers(p: PackageInfo): Set<String>? {
        val info = if (Build.VERSION.SDK_INT >= 28) p.signingInfo else null
        val sigs = info?.apkContentsSigners ?: p.signatures
        if (sigs.isNullOrEmpty()) return null
        return sigs.map { s -> MessageDigest.getInstance("SHA-256").digest(s.toByteArray()).joinToString("") { "%02x".format(it) } }.toSet()
    }

    /** [pkg], if it's installed for this Android user: another user's, or a
     * work profile's, isn't there for us, and neither can hand over. */
    @Suppress("DEPRECATION")
    fun installed(app: Context, pkg: String): PackageInfo? = try {
        app.packageManager.getPackageInfo(pkg, if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES)
    } catch (e: PackageManager.NameNotFoundException) {
        null
    }

    /** The other app is installed here and is really it. */
    fun trusted(app: Context): Boolean {
        val s = signers(installed(app, other(app)) ?: return false)
        return if (isOld(app)) MoveTrust.isNew(s, ours(app), play(app))
        else MoveTrust.isOld(s, MoveTrust.pins(meta(app, app.packageName)?.getString("org.signalguilds.old_signer")))
    }

    /** The other app's build knows this move (its manifest says so). */
    fun knows(app: Context) = (meta(app, other(app))?.getInt("org.signalguilds.move", 0) ?: 0) >= 1

    /** Whether a call from [uid] is the other app's, and it's really it. */
    fun fromOther(app: Context, uid: Int): Boolean =
        app.packageManager.getPackagesForUid(uid)?.contains(other(app)) == true && trusted(app)

    /** An account has opened here ([open]), or is linked and [waiting] for
     * what it's to start with, or there's none: Dart says so
     * (lib/move_in.dart). [who] it is stays in this app; the other one only
     * hears whether it's the same as its own ([here]). */
    fun account(app: Context, open: Boolean, waiting: Boolean, who: String?, demo: Boolean) = prefs(app).edit()
        .putBoolean(KEY_ACCOUNT, open).putBoolean(KEY_WAITING, waiting)
        .putString(KEY_WHO, who?.takeIf { open || waiting }).putBoolean(KEY_DEMO, demo).commit()

    /** Linked, and asking what to start with. */
    fun waiting(app: Context) = prefs(app).getBoolean(KEY_WAITING, false)

    /** The account here, once Dart has said. */
    fun who(app: Context): String? = prefs(app).getString(KEY_WHO, null)

    /** An account is set up here, so a backup can't go in. Never said yet
     * (updated from a build before this and not opened since, when the other
     * app asks): whether one has opened, by its data. */
    fun linked(app: Context): Boolean {
        val p = prefs(app)
        return if (p.contains(KEY_ACCOUNT)) p.getBoolean(KEY_ACCOUNT, false) else hasData(app.filesDir)
    }

    /** What an account that has opened leaves in signal/guild, by any of
     * these: what core goes by too (guild_core::linking::restore), before it
     * lets a backup in. Not signal/presage.db: showing the code to link makes that,
     * scanned or not. */
    val DATA = listOf("guild-state.json.z", "guild-state.json", "messages.redb")

    fun hasData(files: File) = DATA.any { File(files, "signal/guild/$it").exists() }

    /** What the other app, whose account is [theirs], may know of this one. */
    fun here(app: Context, theirs: String?) = Bundle().apply {
        putBoolean("linked", linked(app))
        putBoolean("moved", Flavour.moved(app))
        putBoolean("waiting", waiting(app))
        val ours = who(app)
        if (ours != null && theirs != null) putBoolean("same", ours == theirs)
        // The itest can't link: its new app stands for an install linked to
        // the old one's demo account (lib/main.dart). Not in a release.
        val debuggable = (app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        if (debuggable && isOld(app) && prefs(app).getBoolean(KEY_DEMO, false)) putString("demo_account", ours)
    }

    /** [method] on the other app's provider (starting it if need be, so not
     * on the main thread), or null: it isn't there, isn't it, or is too old.
     * That the provider is its own is checked too: one too old to have it
     * leaves the name free for any app to take. An unstable client: with the
     * usual one Android ends us too, should the other app end meanwhile. */
    fun tell(app: Context, method: String, arg: String? = null, extras: Bundle? = null): Bundle? {
        val name = "${other(app)}.move"
        if (!trusted(app) || app.packageManager.resolveContentProvider(name, 0)?.packageName != other(app)) return null
        return try {
            app.contentResolver.acquireUnstableContentProviderClient(name)?.use { it.call(method, arg, extras) }
        } catch (e: Exception) {
            DebugLog.w("SGMove", "${other(app)} didn't answer \"$method\": $e")
            null
        }
    }

    /** The other app from its icon, [with] what it should do: "" or why not. */
    fun open(app: Context, with: (Intent) -> Unit = {}): String {
        val h = Native.host ?: return "Open sigcord first."
        if (!trusted(app)) return "It isn’t on this phone any more."
        val launch = app.packageManager.getLaunchIntentForPackage(other(app)) ?: return "It can’t be opened."
        return try {
            h.startActivity(launch.apply(with).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            ""
        } catch (e: Exception) {
            "It didn’t open: ${e.message}"
        }
    }

    /** Android's App info for [pkg] (ours or the other's): Uninstall and
     * Storage are there. */
    fun info(app: Context, pkg: String): Boolean {
        val h = Native.host ?: return false
        return try {
            h.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$pkg")))
            true
        } catch (e: Exception) {
            false
        }
    }

    /** sigcord's page in Google Play. */
    fun store(app: Context): Boolean {
        val h = Native.host ?: return false
        for (u in listOf("market://details?id=$TO", "https://play.google.com/store/apps/details?id=$TO")) {
            try {
                h.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(u)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return true
            } catch (e: Exception) {
                // No Play Store: the browser.
            }
        }
        return false
    }
}

/**
 * Where the two sigcords hear each other: "state" from either; "want",
 * "moved" and "refused" from the new one. Exported, since they're signed with different
 * keys (no signature permission covers both): [Moving.fromOther] checks the
 * caller is the other sigcord, signed as it should be. It serves no data.
 */
class MoveProvider : ContentProvider() {
    override fun onCreate() = true

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle? {
        val app = context?.applicationContext ?: return null
        val uid = Binder.getCallingUid()
        if (!Moving.fromOther(app, uid)) {
            DebugLog.w("SGMove", "\"$method\" from someone else (${app.packageManager.getPackagesForUid(uid)?.joinToString()}): ignored")
            return null
        }
        return if (method == Moving.STATE) Moving.here(app, arg) else Flavour.moveSaid(app, method, arg, extras)
    }

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, args: Array<String>?, sort: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<String>?): Int = 0
    override fun delete(uri: Uri, selection: String?, args: Array<String>?): Int = 0
}
