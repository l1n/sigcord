package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.OsConstants
import java.io.File
import java.util.UUID

/**
 * Where Android's share sheet sends things (text, links, photos, files).
 * It opens in the sharing app's task, and a second Flutter window there
 * couldn't use the app's one engine (Native.kt), so it hands the share on to
 * MainActivity. The sharer's read access belongs to this activity and ends
 * with it, so the files are copied in here first (up to ten), then passed
 * on as paths. Dart takes them with takeShare.
 */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val src = intent
        val action = src.action
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) {
            finish()
            return
        }
        val text = (src.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() }
            ?: src.getStringExtra(Intent.EXTRA_SUBJECT) ?: "").trim()
        val uris = mutableListOf<Uri>()
        src.clipData?.let { cd -> for (k in 0 until cd.itemCount) cd.getItemAt(k).uri?.let { uris += it } }
        if (uris.isEmpty()) {
            @Suppress("DEPRECATION")
            if (action == Intent.ACTION_SEND) (src.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri)?.let { uris += it }
            else src.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)?.let { uris += it }
        }
        val main = Handler(Looper.getMainLooper())
        Thread {
            val picked = ArrayList<HashMap<String, Any>>()
            var failed = maxOf(0, uris.size - 10)
            for (u in uris.distinct().take(10)) {
                try {
                    picked += HashMap(copyIntoCache(this, u))
                } catch (e: Exception) {
                    DebugLog.w("SGShare", "couldn't read a shared file: $e")
                    failed++
                }
            }
            main.post {
                startActivity(
                    Intent(this, MainActivity::class.java)
                        .putExtra(SHARED, true)
                        .putExtra(TEXT, text)
                        .putExtra(FILES, picked)
                        .putExtra(FAILED, failed)
                        // Over a picker of ours, say, which closes: only bringing
                        // the app forward lost the share.
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                )
                finish()
            }
        }.start()
    }

    companion object {
        const val SHARED = "sg_shared"
        const val TEXT = "sg_share_text"
        const val FILES = "sg_share_files"
        const val FAILED = "sg_share_failed"
    }
}

private const val MAX_BYTES = 100L * 1024 * 1024
private const val NO_SPACE = "There isn't enough free space on this phone for a copy of it"

/** Copy a document someone gave us into the cache (while we may read it):
 * path, name, size and type, as the file picker answers. One to be sent has
 * Signal's limit; our own [backup] may be any size, and waits elsewhere
 * (AttachmentProvider.backupDir). Nothing is left of one that couldn't be
 * copied whole. */
fun copyIntoCache(context: Context, uri: Uri, backup: Boolean = false): Map<String, Any> {
    val resolver = context.contentResolver
    var name: String? = null
    var size = 0L
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
        if (c.moveToFirst()) {
            c.getColumnIndex(OpenableColumns.DISPLAY_NAME).let { if (it >= 0 && !c.isNull(it)) name = c.getString(it) }
            c.getColumnIndex(OpenableColumns.SIZE).let { if (it >= 0 && !c.isNull(it)) size = c.getLong(it) }
        }
    }
    val safe = MainActivity.safeName(name ?: uri.lastPathSegment ?: "file")
    val dir = File(if (backup) AttachmentProvider.backupDir(context) else AttachmentProvider.outgoingDir(context), UUID.randomUUID().toString()).apply { mkdirs() }
    val out = File(dir, safe)
    var total = 0L
    try {
        // Said before the phone is filled up with half of it.
        if (backup && dir.usableSpace in 1 until size) throw IllegalStateException(NO_SPACE)
        val input = resolver.openInputStream(uri) ?: throw IllegalStateException("Couldn't open the file")
        input.use { src ->
            out.outputStream().use { dst ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = src.read(buf)
                    if (n < 0) break
                    total += n
                    if (!backup && total > MAX_BYTES) throw IllegalStateException("Files over 100 MB can't be sent on Signal")
                    dst.write(buf, 0, n)
                }
            }
        }
    } catch (e: Exception) {
        dir.deleteRecursively()
        val full = (e.cause as? ErrnoException)?.errno.let { it == OsConstants.ENOSPC || it == OsConstants.EDQUOT }
        throw if (full) IllegalStateException(NO_SPACE) else e
    }
    return mapOf("path" to out.path, "name" to safe, "size" to total, "mime" to (resolver.getType(uri) ?: ""))
}
