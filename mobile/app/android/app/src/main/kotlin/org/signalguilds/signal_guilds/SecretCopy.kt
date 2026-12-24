package org.signalguilds.signal_guilds

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock
import java.util.UUID

/**
 * A secret copied (core's copied.rs: the backup's recovery key, a webhook's
 * address; lib/copied.dart), on the files channel's copySecret: Flutter's
 * Clipboard.setData can't set a clip's extras. See docs/design/navigation.md,
 * Secrets on the clipboard.
 *
 * The clip is marked sensitive, so Android 13's copy confirmation shows no
 * preview of it and keyboards don't offer it as a suggestion (Android's
 * Copy and paste guide, "Add sensitive content to the clipboard";
 * Signal-Android's Util.copyToClipboardSensitive). After core's minute it
 * comes off the clipboard if it's still ours: our own extra on the clip
 * says which copy it is. Since Android 10 only the app in front may look
 * at the clipboard, so when the minute ends with us behind another app,
 * the look (and the clearing) waits until we're in front again. (Signal
 * clears whatever is there then; that would take away something copied
 * since, which core's rule leaves alone.)
 */
object SecretCopy {
    /**
     * ClipDescription.EXTRA_IS_SENSITIVE (API 33), spelled out so it's set
     * on every level, as the guide's "compiled with a lower SDK" sample
     * does; levels before 33 ignore it.
     */
    const val IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"

    /** Which copy of ours a clip is. */
    const val OURS = "org.signalguilds.signal_guilds.COPY"

    private val main = Handler(Looper.getMainLooper())

    /** The copy waiting to come off, and when (uptime ms). */
    private var pending: String? = null
    private var due = 0L

    /** Whether our window has the focus, so we may look at the clipboard. */
    private var front = false

    private fun clipboard(c: Context) = c.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    /** Puts [text] on the clipboard as a secret; off again after [clearAfterSecs] if it's still ours. */
    fun copy(c: Context, text: String, clearAfterSecs: Int?) {
        val cm = clipboard(c) ?: return
        val id = UUID.randomUUID().toString()
        val clip = ClipData.newPlainText(c.applicationInfo.loadLabel(c.packageManager), text)
        clip.description.extras = PersistableBundle().apply {
            putBoolean(IS_SENSITIVE, true)
            putString(OURS, id)
        }
        cm.setPrimaryClip(clip)
        if (clearAfterSecs == null) {
            pending = null
            return
        }
        pending = id
        due = SystemClock.uptimeMillis() + clearAfterSecs * 1000L
        val app = c.applicationContext
        main.postAtTime({ check(app) }, due)
    }

    /** Our window gained or lost the focus (MainActivity). */
    fun focused(c: Context, has: Boolean) {
        front = has
        if (has) check(c.applicationContext)
    }

    /** Clears the pending copy if its time has come, we may look, and it's still there. */
    fun check(c: Context) {
        val id = pending ?: return
        if (SystemClock.uptimeMillis() < due || !front) return
        val cm = clipboard(c) ?: return
        // Only the description: reading it shows no "pasted" notice, and
        // something another app copied isn't read.
        val ours = cm.primaryClipDescription?.extras?.getString(OURS) == id
        pending = null
        if (!ours) return
        if (Build.VERSION.SDK_INT >= 28) {
            cm.clearPrimaryClip()
        } else {
            cm.setPrimaryClip(ClipData.newPlainText("", ""))
        }
    }

    /** What the clipboard holds, for the on-device tests (debug builds): {text, sensitive, ours}. */
    fun describe(c: Context): Map<String, Any?> {
        val cm = clipboard(c) ?: return emptyMap()
        val clip = cm.primaryClip ?: return mapOf("text" to null)
        val extras = clip.description.extras
        return mapOf(
            "text" to (if (clip.itemCount > 0) clip.getItemAt(0).text?.toString() else null),
            "sensitive" to (extras?.getBoolean(IS_SENSITIVE) == true),
            "ours" to (extras?.getString(OURS) != null),
        )
    }
}
