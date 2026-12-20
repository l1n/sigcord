package org.signalguilds.signal_guilds

import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import java.io.ByteArrayOutputStream

/**
 * A picture copied in another app, for the composer's Paste image
 * (lib/paste.dart): Flutter's clipboard is text only.
 */
object ClipboardPictures {
    /** Signal's apps show these as pictures; others go as PNG. */
    private val KEPT = setOf("image/png", "image/jpeg", "image/gif", "image/webp")
    private const val MAX = 100L * 1024 * 1024

    private fun clipboard(c: Context) = c.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    /**
     * Whether the clipboard holds a picture. Only its description, which
     * doesn't read it, so Android shows no "pasted" notice.
     */
    fun has(c: Context): Boolean = clipboard(c)?.primaryClipDescription?.hasMimeType("image/*") == true

    /** The clipboard's picture as {mime, data}, or null. Off the main thread. */
    fun read(c: Context): Map<String, Any>? {
        val clip = clipboard(c)?.primaryClip ?: return null
        for (i in 0 until clip.itemCount) {
            val uri = clip.getItemAt(i).uri ?: continue
            val type = c.contentResolver.getType(uri) ?: continue
            if (!type.startsWith("image/")) continue
            val bytes = c.contentResolver.openInputStream(uri)?.use { s ->
                val b = s.readBytes()
                if (b.size > MAX) null else b
            } ?: continue
            if (type in KEPT) return mapOf("mime" to type, "data" to bytes)
            val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return mapOf("mime" to type, "data" to bytes)
            val png = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.PNG, 100, png)
            return mapOf("mime" to "image/png", "data" to png.toByteArray())
        }
        return null
    }
}
