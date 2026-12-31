package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.Executor
import java.util.concurrent.Executors

/**
 * The new app's side of the move (Moving.kt says what that is), in Google
 * Play's build as in ours: finding the old app, opening it at its move
 * screen, taking in the backup it hands over, and telling it how that went.
 * And the "signal_guilds/move" channel (lib/move_in.dart), which also says
 * when the other app comes or goes, for the old app too.
 */
object MoveIn {
    private const val KEY_LAST = "last_in"
    private const val KEY_CLOSED = "closed"

    /** The old app's copy, of this account, is being restored: with an
     * account open at a later start, it was. */
    private const val KEY_RESTORING = "restoring"

    /** Restored, for this account, and the old app hasn't heard yet. */
    private const val KEY_OWED = "owed"

    /** App lock was on in the old app: it's off here, and that's said until
     * the person has dealt with it. */
    private const val KEY_UNLOCKED = "unlocked"

    private var box: MoveBox? = null
    private fun box(app: Context) = box ?: MoveBox(File(app.filesDir, "move-in")).also { box = it }

    private var channel: MethodChannel? = null
    private val io = Executors.newSingleThreadExecutor()

    /** Calls to the other app: one that hangs doesn't answer until it's
     * killed, and nothing of ours may wait behind that (a restore did). */
    private val talk = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    /** With the engine, before Dart starts (Native.engine). */
    fun start(app: Context, messenger: BinaryMessenger) {
        val ch = MethodChannel(messenger, "signal_guilds/move")
        channel = ch
        // Off the main thread: copying a backup, waiting for the other app.
        fun <T> tried(what: () -> T?): T? = try { what() } catch (e: Exception) { DebugLog.w("SGMove", "$e"); null }
        fun later(result: MethodChannel.Result, on: Executor = io, what: () -> Any?) = on.execute {
            val r = tried(what)
            // Flutter can't send a Unit, and crashes the app over one.
            main.post { result.success(if (r == Unit) null else r) }
        }
        ch.setMethodCallHandler { call, result ->
            when (call.method) {
                "take" -> { val h = Native.host; later(result) { takeIn(app, h) } }
                "done" -> {
                    val restored = call.argument<Boolean>("restored") == true
                    io.execute {
                        val me = tried { done(app, restored) }
                        later(result, talk) { me != null && moved(app, me) }
                    }
                }
                "refuse" -> later(result) { refuse(app, call.argument<String>("why") ?: Moving.FAILED) }
                "old" -> result.success(old(app))
                "ask" -> later(result, talk) { ask(app) }
                "want" -> later(result, talk) { want(app) }
                "restoring" -> later(result) { restoring(app, call.argument<Boolean>("on") == true) }
                "begun" -> result.success(Moving.prefs(app).getString(KEY_RESTORING, null) != null)
                "unlocked" -> result.success(Moving.prefs(app).getBoolean(KEY_UNLOCKED, false))
                "unlockedSaid" -> {
                    Moving.prefs(app).edit().remove(KEY_UNLOCKED).apply()
                    result.success(null)
                }
                "openOld" -> result.success(openOld(app))
                "close" -> {
                    Moving.prefs(app).edit().putString(KEY_CLOSED, call.argument<String>("what")).apply()
                    result.success(null)
                }
                "account" -> {
                    val open = call.argument<Boolean>("open") == true
                    val waiting = call.argument<Boolean>("waiting") == true
                    // Asking again, so nothing was restored.
                    if (waiting) restoring(app, false)
                    result.success(Moving.account(app, open, waiting, call.argument<String>("who"), call.argument<Boolean>("demo") == true))
                }
                "show" -> result.success(takeShow(Native.host))
                "info" -> result.success(Moving.info(app, if (call.argument<Boolean>("other") == true) Moving.other(app) else app.packageName))
                "store" -> result.success(Moving.store(app))
                else -> result.notImplemented()
            }
        }
        // The other app installed, updated or gone while we run.
        val changes = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addAction(Intent.ACTION_PACKAGE_FULLY_REMOVED)
            addDataScheme("package")
        }
        val heard = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.data?.schemeSpecificPart == Moving.other(app)) ch.invokeMethod("changed", null)
            }
        }
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(heard, changes, Context.RECEIVER_NOT_EXPORTED)
        else app.registerReceiver(heard, changes)
    }

    /** MainActivity's onNewIntent: opened again, already running, by the
     * other app. */
    fun newIntent(intent: Intent) {
        if (intent.getBooleanExtra(Moving.EXTRA_IN, false)) channel?.invokeMethod("in", null)
        if (intent.getBooleanExtra(Moving.EXTRA_SHOW, false)) channel?.invokeMethod("show", null)
    }

    /** Opened to show the move screen (the old app), once: a window Android
     * makes again from Recents has the intent it was first opened with. */
    private fun takeShow(host: Activity?): Boolean {
        val i = host?.intent ?: return false
        if (!i.getBooleanExtra(Moving.EXTRA_SHOW, false)) return false
        i.removeExtra(Moving.EXTRA_SHOW)
        return (i.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0
    }

    /** The old app, for the new one: whether it's here, whether its build
     * knows this move, and what the person has closed ("running", "stopped"). */
    private fun old(app: Context): Map<String, Any?> {
        val here = !Moving.isOld(app) && Moving.trusted(app)
        return mapOf("here" to here, "knows" to (here && Moving.knows(app)), "closed" to Moving.prefs(app).getString(KEY_CLOSED, null))
    }

    private fun openOld(app: Context): String =
        if (Moving.isOld(app)) "This is the old sigcord." else Moving.open(app) { it.putExtra(Moving.EXTRA_SHOW, true) }

    /** How the old app stands, by its own word: {linked, moved, same,
     * demo_account}. */
    private fun ask(app: Context): Map<String, Any?>? {
        // It didn't hear that we've restored: now.
        Moving.prefs(app).getString(KEY_OWED, null)?.let { moved(app, it) }
        return Moving.tell(app, Moving.STATE, Moving.who(app))?.let {
            mapOf(
                "linked" to it.getBoolean("linked"),
                "moved" to it.getBoolean("moved"),
                "same" to if (it.containsKey("same")) it.getBoolean("same") else null,
                "demo_account" to it.getString("demo_account"),
            )
        }
    }

    /** Linked here and waiting: ask the old app for everything, for this
     * account. It doesn't do anything yet: it's opened next ([openOld]), and
     * its person sees it happen. {ok, why}, or null if it can't be asked. */
    private fun want(app: Context): Map<String, Any?>? {
        val who = Moving.who(app) ?: return null
        return Moving.tell(app, Moving.WANT, who)?.let { mapOf("ok" to it.getBoolean("ok"), "why" to it.getString("why")) }
    }

    // ---- taking the backup in

    /** From just before the restore until it's done or has failed, so that a
     * kill right after it doesn't leave the old app running. */
    private fun restoring(app: Context, on: Boolean) {
        val h = if (on) box(app).here() else null
        Moving.prefs(app).edit().putString(KEY_RESTORING, h?.me).putBoolean(KEY_UNLOCKED, h?.lock == true).commit()
    }

    /** Tell the old app that we've restored, for [me]: it stops. Owed until
     * it has heard. True if it did, and it was its account. */
    private fun moved(app: Context, me: String): Boolean {
        val said = Moving.tell(app, Moving.MOVED, me)
        if (said != null) Moving.prefs(app).edit().remove(KEY_OWED).commit()
        return (said?.getBoolean("ok") == true).also { DebugLog.i("SGMove", "restored; the old app ${if (it) "has stopped" else "didn't answer"}") }
    }

    /** The copy the old app handed us, taken in (the read grant ends with the
     * window), and kept until it's restored or set aside: {path, name, size,
     * key, me, demo, early, theme}; {refused, need} if it couldn't be, which the old
     * app hears too; or null, none. */
    private fun takeIn(app: Context, host: Activity?): Map<String, Any?>? {
        if (Moving.isOld(app)) return null
        val intent = host?.intent
        if (intent?.getBooleanExtra(Moving.EXTRA_IN, false) == true) {
            intent.removeExtra(Moving.EXTRA_IN)
            // Once each: Android opens a window from Recents with the intent
            // it first had, long after that backup was dealt with. (An old
            // app from before the id says nothing: then by the window.)
            val id = intent.getStringExtra(Moving.EXTRA_ID)
            val again = if (id != null) id == Moving.prefs(app).getString(KEY_LAST, null)
            else (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
            val uri = if (again) null else fromOld(app, intent)
            if (uri != null) {
                Moving.prefs(app).edit().putString(KEY_LAST, id).commit()
                try {
                    if (Moving.linked(app)) return refuse(app, Moving.LINKED)
                    take(app, intent, uri)
                } catch (e: MoveBox.NoRoom) {
                    return refuse(app, Moving.SPACE, e.need)
                } catch (e: Exception) {
                    DebugLog.w("SGMove", "couldn't take the old app's backup in: $e")
                    return refuse(app, Moving.FAILED)
                }
            }
        }
        val h = box(app).here() ?: return null
        return mapOf("path" to h.backup.path, "name" to "sigcord-move.sgbackup", "size" to h.backup.length(), "key" to h.key, "me" to h.me, "demo" to h.demo, "early" to h.early, "theme" to h.theme)
    }

    /** The backup [intent] hands over, if the old app sent it: any app can
     * start our window, with these extras too. So it's the one file Move.open
     * serves for this, from the old app's own provider, really the old app's,
     * and we were let read it, which only the old app can do. Anything else
     * does nothing here: no word, and a backup waiting for its turn stays. */
    private fun fromOld(app: Context, intent: Intent): Uri? {
        val uri = intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
        val owner = uri?.authority?.let { app.packageManager.resolveContentProvider(it, 0)?.packageName }
        if (uri != null && uri.scheme == "content" && uri.path == Moving.HANDED && owner == Moving.FROM && Moving.trusted(app) &&
            app.checkCallingOrSelfUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED
        ) return uri
        DebugLog.w("SGMove", "a backup that isn't the old app's ($owner): ignored")
        return null
    }

    private fun take(app: Context, intent: Intent, uri: Uri) {
        val size = app.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { if (it.moveToFirst()) it.getLong(0) else 0 } ?: 0
        val h = box(app).take(
            size,
            key = intent.getStringExtra(Moving.EXTRA_KEY) ?: "",
            me = intent.getStringExtra(Moving.EXTRA_ME) ?: "",
            demo = intent.getBooleanExtra(Moving.EXTRA_DEMO, false),
            early = !Moving.waiting(app),
            theme = intent.getStringExtra(Moving.EXTRA_THEME)?.takeIf { it.length <= 40 },
            lock = intent.getBooleanExtra(Moving.EXTRA_LOCK, false),
        ) { app.contentResolver.openInputStream(uri) ?: throw IllegalStateException("can't read it") }
        // Its key is in the box now, and nowhere else.
        intent.removeExtra(Moving.EXTRA_KEY)
        DebugLog.i("SGMove", "took in the old app's copy (${h.backup.length()} bytes)")
    }

    /** It can't go in ([why]): our copy goes, and the old app hears, so its
     * move screen says what to do. */
    private fun refuse(app: Context, why: String, need: Long = 0): Map<String, Any?> {
        box(app).clear()
        Moving.tell(app, Moving.REFUSED, why, Bundle().apply { putLong("need", need) })
        DebugLog.i("SGMove", "the old app's backup can't go in: $why")
        return mapOf("refused" to why, "need" to need)
    }

    /** Done with the handed-over copy: ours goes. [restored]: the account it
     * was of, for the old app to hear about ([moved]); noted first, since we
     * may be killed before it has. */
    private fun done(app: Context, restored: Boolean): String? {
        if (Moving.isOld(app)) return null
        val me = if (restored) Moving.prefs(app).getString(KEY_RESTORING, null) else null
        val note = Moving.prefs(app).edit().remove(KEY_RESTORING)
        if (me != null) note.putString(KEY_OWED, me)
        note.commit()
        box(app).clear()
        return me
    }
}
