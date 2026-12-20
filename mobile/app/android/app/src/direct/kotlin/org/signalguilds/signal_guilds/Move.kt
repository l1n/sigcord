package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.ClipData
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/**
 * sigcord's move to a package of its own, app.sigcord (docs/design/updates.md,
 * "The move"; docs/release/google-play.md, "Moving testers").
 *
 * Testers' installs are the old package, org.signalguilds.signal_guilds,
 * signed with the Mac's debug key. sigcord is now app.sigcord, signed with its
 * own release key. To Android that's another app: it installs beside the old
 * one, no uninstall first, and shares nothing with it. So the old app (the
 * bridge build, ./dev apk bridge) moves people itself:
 *
 *  1. Updater.kt sees the update group offer app.sigcord signed with the
 *     pinned key (app-signing-cert.sha256), the one other package it takes,
 *     and says [Updater.MOVE]: lib/move.dart's screen.
 *  2. A backup (Settings' own), then a PackageInstaller session for
 *     app.sigcord (Android asks), made only after the same checks again.
 *  3. [open]: the new app, checked to be installed and signed with the pinned
 *     key, is started with the backup (a read grant on one content:// URI of
 *     our AttachmentProvider) and its recovery key.
 *  4. The new app takes it in ([takeIn]), links as a new device, restores,
 *     and tells us ([MoveProvider], from [doneIn]).
 *  5. We stop for good ([stop]): no account opens, Stay connected is off, and
 *     the app only says where sigcord went.
 *
 * A backup holds no Signal keys (Client::export_backup), so the new app is a
 * new linked device and the two never share one device's credentials. The
 * old one stops so the account isn't run twice on one phone (two sets of
 * notifications, two connections), and so nobody keeps using a copy that
 * gets no more updates.
 *
 * How the old app learns the move is done: the new one tells it, through our
 * provider, once it has restored, and we believe it only from app.sigcord
 * signed with the pinned key (the caller's uid, checked by Android), about
 * the account we handed over. A file the new app left somewhere couldn't
 * say that: it can't write into our storage, and seeing app.sigcord
 * installed says nothing about whether it's set up. Anyone who sets the new
 * app up some other way stops this one themselves (lib/move.dart).
 */
object Move {
    /** Where sigcord moved: its package for good, on Google Play too. */
    const val TO = "app.sigcord"

    /** The package it moved from (app/build.gradle's SG_APP_ID builds it). */
    const val FROM = "org.signalguilds.signal_guilds"

    // The new app's launch intent, with these: the move is an extra rather
    // than an action, so it matches the launcher's intent filter whatever
    // Android's rules for explicit intents become.
    private const val EXTRA_IN = "sg_move_in"
    private const val EXTRA_KEY = "sg_move_key"
    private const val EXTRA_ME = "sg_move_me"
    private const val EXTRA_DEMO = "sg_move_demo"

    /** What the new app calls on ours once it has restored. */
    const val MOVED = "moved"

    // In the old app's "updates" preferences (Updater.kt).
    private const val KEY_MOVED = "moved"
    private const val KEY_ME = "move_me"

    fun prefs(app: Context) = app.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** This install is the old package, which moves. */
    fun isOld(app: Context) = app.packageName == FROM

    /** The new app's signing key as this build knows it (SHA-256 of its
     * certificate, from app/build.gradle), or null. */
    fun pinned(app: Context): String? {
        @Suppress("DEPRECATION")
        val meta = app.packageManager.getApplicationInfo(app.packageName, PackageManager.GET_META_DATA).metaData
        val v = meta?.getString("org.signalguilds.app_signer")?.removePrefix("sha256:") ?: return null
        return if (Regex("[0-9a-f]{64}").matches(v)) v else null
    }

    /** SHA-256 of each certificate a package (or a file's) is signed with now. */
    @Suppress("DEPRECATION")
    fun signers(p: PackageInfo): Set<String>? {
        val info = if (Build.VERSION.SDK_INT >= 28) p.signingInfo else null
        val sigs = info?.apkContentsSigners ?: p.signatures
        if (sigs.isNullOrEmpty()) return null
        return sigs.map { s -> MessageDigest.getInstance("SHA-256").digest(s.toByteArray()).joinToString("") { "%02x".format(it) } }.toSet()
    }

    @Suppress("DEPRECATION")
    private fun installed(app: Context, pkg: String): PackageInfo? = try {
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES else PackageManager.GET_SIGNATURES
        app.packageManager.getPackageInfo(pkg, flags)
    } catch (e: PackageManager.NameNotFoundException) {
        null
    }

    /** The new app installed here and signed with the pinned key. */
    private fun ready(app: Context): Boolean {
        val pin = pinned(app) ?: return false
        val p = installed(app, TO) ?: return false
        return signers(p) == setOf(pin)
    }

    /** Why a file of the new app, signed by [theirs], isn't the move (its
     * package, version and post were checked already), or null if it is. */
    fun problem(app: Context, theirs: Set<String>): String? {
        if (!isOld(app)) return "The file is another app ($TO), not sigcord."
        val pin = pinned(app) ?: return "The file says it's the new sigcord ($TO), but this build doesn't know sigcord's key to check it."
        if (theirs != setOf(pin)) return "The file says it's the new sigcord ($TO), but isn't signed with sigcord's key."
        val there = installed(app, TO)
        if (there != null && signers(there) != setOf(pin)) return "Another app called $TO is installed here, not signed with sigcord's key. Remove it first."
        return null
    }

    /** For lib/move.dart: whether we've moved, and the new app here. */
    fun state(app: Context): Map<String, Any?> {
        val p = if (isOld(app)) installed(app, TO) else null
        return mapOf(
            "old" to isOld(app),
            "moved" to moved(app),
            "installed" to (p != null),
            "pinned" to (p != null && ready(app)),
            "code" to p?.let { if (Build.VERSION.SDK_INT >= 28) it.longVersionCode else @Suppress("DEPRECATION") it.versionCode.toLong() },
        )
    }

    fun moved(app: Context) = isOld(app) && prefs(app).getBoolean(KEY_MOVED, false)

    /** Stop for good: the new app has restored, or the person says it's set
     * up. Stay connected off (a reboot doesn't start it either); Dart stops
     * the account and shows where sigcord went (lib/move.dart). */
    fun stop(app: Context) {
        if (!isOld(app)) return
        prefs(app).edit().putBoolean(KEY_MOVED, true).commit()
        Background.off(app)
        DebugLog.i("SGMove", "moved to $TO: this copy has stopped")
    }

    /** Start the new app with [backup] (its recovery key [key], the account
     * [me]; [demo]: made in the demo): "" once it's started, else why not. */
    fun open(app: Context, host: Activity?, backup: File, key: String, me: String, demo: Boolean): String {
        if (!isOld(app)) return "This is the new sigcord already."
        if (!ready(app)) return "The new sigcord isn't installed yet, or isn't signed with sigcord's key."
        val data = File(app.applicationInfo.dataDir).canonicalPath + File.separator
        if (!backup.isFile || !backup.canonicalPath.startsWith(data)) return "That backup isn't one of this app's."
        if (key.isBlank() || me.isBlank()) return "The backup's key or account is missing."
        val h = host ?: return "Open sigcord first."
        val launch = app.packageManager.getLaunchIntentForPackage(TO) ?: return "The new sigcord can't be opened."
        // Where our provider serves it (cache/shared, read-only, to whoever
        // an intent grants it).
        val dir = File(AttachmentProvider.sharedDir(app), "move").apply { deleteRecursively(); mkdirs() }
        val copy = File(dir, "sigcord-move.sgbackup")
        backup.copyTo(copy, overwrite = true)
        val uri = AttachmentProvider.uriFor(app, copy) ?: return "Couldn't hand the backup over."
        launch.putExtra(EXTRA_IN, true)
            .putExtra(EXTRA_KEY, key)
            .putExtra(EXTRA_ME, me)
            .putExtra(EXTRA_DEMO, demo)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        launch.clipData = ClipData.newRawUri("backup", uri)
        // Whose account the new app's word is about (MoveProvider).
        prefs(app).edit().putString(KEY_ME, me).commit()
        return try {
            h.startActivity(launch)
            DebugLog.i("SGMove", "opened $TO with the backup")
            ""
        } catch (e: Exception) {
            "The new sigcord didn't open: ${e.message}"
        }
    }

    /** The new app, plain (the stopped copy's "Open the new sigcord"). */
    fun openNew(app: Context, host: Activity?): Boolean {
        val h = host ?: return false
        val launch = app.packageManager.getLaunchIntentForPackage(TO) ?: return false
        if (!ready(app)) return false
        return try {
            h.startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        } catch (e: Exception) {
            false
        }
    }

    /** From [MoveProvider]: the new app (Android says who called) says it has
     * restored [me]'s backup. True if that's the move we started. */
    fun heard(app: Context, uid: Int, me: String?): Boolean {
        if (!isOld(app)) return false
        val caller = app.packageManager.getPackagesForUid(uid)?.toList() ?: emptyList()
        if (TO !in caller || !ready(app)) {
            DebugLog.w("SGMove", "a \"moved\" from someone else (${caller.joinToString()}): ignored")
            return false
        }
        val ours = prefs(app).getString(KEY_ME, null)
        if (ours == null || me == null || ours != me) {
            DebugLog.w("SGMove", "the new app restored another account than the one handed over: not stopping")
            return false
        }
        stop(app)
        return true
    }

    // ---- the new app's side

    private fun inDir(app: Context) = File(app.filesDir, "move-in")

    /** [intent] is the old app's, handing a backup over (not yet taken in). */
    fun handedIn(intent: Intent) = intent.getBooleanExtra(EXTRA_IN, false)

    /** The backup the old app handed us, copied in (the read grant ends with
     * the window), and kept until it's restored or set aside, so a restart
     * before linking still has it: {path, name, size, key, me, demo}, or
     * null. [intent]: what we were opened with. */
    fun takeIn(app: Context, intent: Intent?): Map<String, Any?>? {
        if (app.packageName != TO) return null
        val dir = inDir(app)
        if (intent?.getBooleanExtra(EXTRA_IN, false) == true) {
            intent.removeExtra(EXTRA_IN)
            try {
                take(app, intent, dir)
            } catch (e: Exception) {
                DebugLog.w("SGMove", "couldn't take the old app's backup in: $e")
                dir.deleteRecursively()
            }
        }
        val about = File(dir, "move.json")
        val backup = File(dir, "backup.sgbackup")
        if (!about.isFile || !backup.isFile) return null
        val j = JSONObject(about.readText())
        return mapOf(
            "path" to backup.path,
            "name" to j.optString("name", "sigcord-move.sgbackup"),
            "size" to backup.length(),
            "key" to j.optString("key"),
            "me" to j.optString("me"),
            "demo" to j.optBoolean("demo"),
        )
    }

    private fun take(app: Context, intent: Intent, dir: File) {
        val uri = intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri ?: throw IllegalStateException("no backup")
        // Only the old app's own provider: the bytes are what it handed over.
        val owner = uri.authority?.let { app.packageManager.resolveContentProvider(it, 0)?.packageName }
        if (uri.scheme != "content" || owner != FROM) throw SecurityException("not the old sigcord's (${uri.authority}, $owner)")
        val key = intent.getStringExtra(EXTRA_KEY) ?: ""
        val me = intent.getStringExtra(EXTRA_ME) ?: ""
        if (key.isBlank() || key.length > 200 || me.isBlank() || me.length > 64) throw IllegalStateException("no key or account")
        dir.deleteRecursively()
        dir.mkdirs()
        val part = File(dir, "backup.sgbackup.part")
        (app.contentResolver.openInputStream(uri) ?: throw IllegalStateException("can't read it")).use { i -> part.outputStream().use { i.copyTo(it) } }
        part.renameTo(File(dir, "backup.sgbackup"))
        val j = JSONObject().put("key", key).put("me", me).put("demo", intent.getBooleanExtra(EXTRA_DEMO, false)).put("name", "sigcord-move.sgbackup")
        File(dir, "move.json").writeText(j.toString())
        DebugLog.i("SGMove", "took in the old app's backup (${File(dir, "backup.sgbackup").length()} bytes)")
    }

    /** Done with the handed-over backup: [restored], so tell the old app
     * (it stops); either way, delete our copy and its key. True if the old
     * app heard. */
    fun doneIn(app: Context, restored: Boolean): Boolean {
        if (app.packageName != TO) return false
        val dir = inDir(app)
        val me = try {
            JSONObject(File(dir, "move.json").readText()).optString("me")
        } catch (e: Exception) {
            ""
        }
        var heard = false
        if (restored && me.isNotEmpty()) {
            heard = try {
                app.contentResolver.call(Uri.parse("content://$FROM.move"), MOVED, me, null)?.getBoolean("ok") == true
            } catch (e: Exception) {
                // The old app is gone already, or too old to have the provider.
                DebugLog.w("SGMove", "couldn't tell the old app: $e")
                false
            }
            DebugLog.i("SGMove", "restored; the old app ${if (heard) "has stopped" else "didn't answer"}")
        }
        dir.deleteRecursively()
        return heard
    }
}

/**
 * The old app's ear for the new one (Move.kt): "moved", once it has
 * restored. Exported, since the two are signed with different keys (no
 * signature permission covers both); Move.heard checks the caller is
 * app.sigcord signed with the pinned key. It serves no data.
 */
class MoveProvider : ContentProvider() {
    override fun onCreate() = true

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle? {
        val app = context?.applicationContext ?: return null
        if (method != Move.MOVED) return null
        val ok = Move.heard(app, Binder.getCallingUid(), arg)
        // Dart, if it's running, stops the account and shows where we went.
        if (ok) Handler(Looper.getMainLooper()).post { Flavour.updater?.moved() }
        return Bundle().apply { putBoolean("ok", ok) }
    }

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, args: Array<String>?, sort: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<String>?): Int = 0
    override fun delete(uri: Uri, selection: String?, args: Array<String>?): Int = 0
}
