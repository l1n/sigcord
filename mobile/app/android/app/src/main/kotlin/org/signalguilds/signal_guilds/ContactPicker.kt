package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Phone
import io.flutter.plugin.common.MethodChannel

/**
 * Someone from the phone's own contacts, for a contact card
 * (lib/share_contact.dart, docs/design/contact-cards.md). Android's own list
 * shows, and hands over the one number picked with its name: no permission,
 * and nothing else of the contacts reaches us.
 */
object ContactPicker {
    /** Answers {name, numbers: [{value, label}]}, or null if none was picked. */
    fun pick(activity: MainActivity, result: MethodChannel.Result) {
        activity.askActivity(Intent(Intent.ACTION_PICK, Phone.CONTENT_URI)) { code, data ->
            val uri = data?.data
            if (code != Activity.RESULT_OK || uri == null) {
                result.success(null)
                return@askActivity
            }
            try {
                result.success(read(activity, uri))
            } catch (e: RuntimeException) {
                // Not its row, or the grant didn't come with it. What it
                // was isn't written down.
                DebugLog.w("sigcord", "a picked contact couldn't be read: ${e.javaClass.simpleName}")
                result.error("unread", "That contact couldn't be read.", null)
            }
        }
    }

    private fun read(activity: Activity, uri: Uri): Map<String, Any?>? {
        val columns = arrayOf(Phone.DISPLAY_NAME, Phone.NUMBER, Phone.TYPE, Phone.LABEL)
        return activity.contentResolver.query(uri, columns, null, null, null)?.use { c ->
            if (!c.moveToFirst()) return null
            val number = mapOf("value" to (c.getString(1) ?: ""), "label" to label(activity, c.getInt(2), c.getString(3)))
            mapOf("name" to (c.getString(0) ?: ""), "numbers" to listOf(number))
        }
    }

    /** Signal's three kinds by the names core knows them by, else the phone's. */
    private fun label(activity: Activity, type: Int, own: String?): String = when (type) {
        Phone.TYPE_HOME -> "Home"
        Phone.TYPE_MOBILE -> "Mobile"
        Phone.TYPE_WORK -> "Work"
        else -> Phone.getTypeLabel(activity.resources, type, own ?: "").toString()
    }
}
