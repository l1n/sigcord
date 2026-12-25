package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import io.flutter.plugin.common.MethodChannel
import java.io.FileNotFoundException

/**
 * The folder with Signal's own backup, chosen in Android's folder picker, so
 * with no storage permission: only that folder, and only to read. Rust
 * (guild-ffi's backup_import.rs) lists it and opens its files by path
 * through here, and decides everything.
 */
object BackupFolder {
    private const val MISSING = -1
    private const val FAILED = -2

    /** More than Signal keeps in any one folder of a backup. */
    private const val MAX_ENTRIES = 100_000

    private class Doc(val id: String, val dir: Boolean, val size: Long)

    private lateinit var app: Context

    /** What's in each folder looked at, by its path under the tree: a document is only found by listing its folder. */
    private val seen = HashMap<String, Map<String, Doc>>()

    @JvmStatic private external fun nativeInit()

    /** After [Keys.init], which loads the library. */
    fun init(context: Context) {
        app = context.applicationContext
        try {
            nativeInit()
        } catch (e: Throwable) {
            DebugLog.w("sigcord", "no backup folders for Rust: $e")
        }
        // No import outlives the app, so neither does its folder's grant.
        letGo()
    }

    private fun letGo() {
        for (p in app.contentResolver.persistedUriPermissions) {
            if (DocumentsContract.isTreeUri(p.uri)) app.contentResolver.releasePersistableUriPermission(p.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }

    /** Answers the folder's address, or null if none was chosen. */
    fun pick(activity: MainActivity, result: MethodChannel.Result) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        activity.askActivity(intent) { code, data ->
            val uri = data?.data
            if (code != Activity.RESULT_OK || uri == null) {
                result.success(null)
                return@askActivity
            }
            synchronized(seen) { seen.clear() }
            try {
                letGo()
                // Else the grant ends with the activity, perhaps mid-import.
                app.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            } catch (e: SecurityException) {
                DebugLog.w("sigcord", "this folder's permission can't be kept")
            }
            result.success(uri.toString())
        }
    }

    private fun children(tree: Uri, path: String): Map<String, Doc>? = synchronized(seen) {
        val key = "$tree\n$path"
        seen[key]?.let { return it }
        val id = if (path.isEmpty()) DocumentsContract.getTreeDocumentId(tree) else find(tree, path)?.takeIf { it.dir }?.id ?: return null
        val columns = arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_DOCUMENT_ID, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE)
        val out = HashMap<String, Doc>()
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
        val cursor = app.contentResolver.query(uri, columns, null, null, null) ?: return null
        cursor.use { c ->
            while (c.moveToNext() && out.size < MAX_ENTRIES) {
                val name = c.getString(0) ?: continue
                out[name] = Doc(c.getString(1) ?: continue, c.getString(2) == Document.MIME_TYPE_DIR, if (c.isNull(3)) 0 else c.getLong(3))
            }
        }
        seen[key] = out
        out
    }

    private fun find(tree: Uri, path: String): Doc? = children(tree, path.substringBeforeLast('/', ""))?.get(path.substringAfterLast('/'))

    /** A line for each thing in it: "d" or "f", its size and its name, with tabs between. Null: it can't be read. */
    @JvmStatic
    fun list(tree: String, path: String): String? = try {
        children(Uri.parse(tree), path)?.entries
            ?.filter { (name, _) -> name.none { it == '\n' || it == '\r' || it == '\t' } }
            ?.joinToString("\n") { (name, d) -> "${if (d.dir) "d" else "f"}\t${d.size}\t$name" }
    } catch (e: Exception) {
        DebugLog.w("sigcord", "couldn't list a backup folder: ${e.javaClass.simpleName}")
        null
    }

    /** A file's descriptor, the caller's to close; or [MISSING] or [FAILED]. */
    @JvmStatic
    fun open(tree: String, path: String): Int = try {
        val uri = Uri.parse(tree)
        val doc = find(uri, path)
        if (doc == null || doc.dir) MISSING
        else app.contentResolver.openFileDescriptor(DocumentsContract.buildDocumentUriUsingTree(uri, doc.id), "r")?.detachFd() ?: FAILED
    } catch (e: FileNotFoundException) {
        MISSING
    } catch (e: Exception) {
        FAILED
    }
}
