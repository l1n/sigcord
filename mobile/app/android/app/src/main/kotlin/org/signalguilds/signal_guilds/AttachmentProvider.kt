package org.signalguilds.signal_guilds

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File
import java.io.FileNotFoundException

/**
 * Hands attachments to other apps (open with, share) as read-only
 * content:// URIs. Serves only files under cacheDir/shared and the backups
 * made here, and only to apps the intent grants access to (not exported).
 */
class AttachmentProvider : ContentProvider() {
    companion object {
        fun authority(ctx: Context) = ctx.packageName + ".files"

        fun sharedDir(ctx: Context): File = File(ctx.cacheDir, "shared").apply { mkdirs() }

        /** Where what's to be sent waits, picked, shared or recorded, each
         * in a folder of its own. Core takes it from there once it's sent,
         * and clears what's left at a start (client/picked.rs). */
        fun outgoingDir(ctx: Context): File = File(ctx.cacheDir, "outgoing")

        /** Where a picked backup waits to be restored. Not in the cache: a
         * phone short of space empties that, under a big one of all things. */
        fun backupDir(ctx: Context): File = File(ctx.noBackupFilesDir, "picked-backup")

        /** The backups made here, till they're deleted (lib/backups.dart,
         * backupsDir): the rest of that folder is the account. */
        private fun madeDir(ctx: Context): File = File(ctx.filesDir, "backups")

        /** Their place in a URI; no attachment's folder has the name. */
        private const val MADE = ":backups"
        private const val BACKUP = ".sgbackup"

        /** What names [file] in a URI, if it's one we hand out. */
        fun named(shared: File, made: File, file: File): List<String>? {
            val f = file.canonicalFile
            if (f.parentFile == made.canonicalFile) return if (f.name.endsWith(BACKUP)) listOf(MADE, f.name) else null
            val root = shared.canonicalPath + File.separator
            return if (f.path.startsWith(root)) f.path.substring(root.length).split(File.separatorChar) else null
        }

        /** And the file that's named so. */
        fun file(shared: File, made: File, name: List<String>): File? {
            val f = if (name.firstOrNull() == MADE) File(made, name.drop(1).joinToString(File.separator)) else File(shared, name.joinToString(File.separator))
            return f.canonicalFile.takeIf { it.isFile && named(shared, made, it) == name }
        }

        fun uriFor(ctx: Context, file: File): Uri? {
            val name = named(sharedDir(ctx), madeDir(ctx), file) ?: return null
            val b = Uri.Builder().scheme("content").authority(authority(ctx))
            name.forEach { b.appendPath(it) }
            return b.build()
        }

        fun typeOf(name: String): String {
            val ext = name.substringAfterLast('.', "").lowercase()
            return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        }
    }

    private fun fileFor(uri: Uri): File? {
        val ctx = context ?: return null
        return file(sharedDir(ctx), madeDir(ctx), uri.pathSegments)
    }

    override fun onCreate() = true

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw SecurityException("read-only")
        val f = fileFor(uri) ?: throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String = typeOf(uri.lastPathSegment ?: "")

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, args: Array<String>?, sort: String?): Cursor? {
        val f = fileFor(uri) ?: return null
        val cols = (projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE))
            .filter { it == OpenableColumns.DISPLAY_NAME || it == OpenableColumns.SIZE }
            .toTypedArray()
        return MatrixCursor(cols, 1).apply {
            addRow(cols.map { if (it == OpenableColumns.DISPLAY_NAME) f.name else f.length() })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<String>?): Int = throw UnsupportedOperationException()
    override fun delete(uri: Uri, selection: String?, args: Array<String>?): Int = throw UnsupportedOperationException()
}
