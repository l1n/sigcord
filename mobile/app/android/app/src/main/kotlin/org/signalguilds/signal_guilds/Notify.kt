package org.signalguilds.signal_guilds

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.drawable.Icon
import android.os.Build
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/notify" channel (see lib/notify.dart): local
 * notifications for new messages, which guild-core has already filtered by
 * the user's settings. Tapping one opens the app and tells Dart which chat
 * ("opened"). Nothing leaves the device.
 *
 * A chat's notification is a conversation, as Signal's are (Android 9+):
 * its recent messages with each sender's photo (or a coloured initial), the
 * chat's name for groups, and Mark read and Reply. On Android 11+ a
 * conversation shortcut puts it among Android's conversations, with the
 * photo large and our icon as a badge. The buttons reach Dart as "action"
 * (NotifyActionReceiver; queued if Dart isn't running yet).
 */
class Notify(private val app: Context, private val channel: MethodChannel) {
    private val manager = app.getSystemService(NotificationManager::class.java)

    init {
        if (Build.VERSION.SDK_INT >= 26) {
            val ch = NotificationChannel(CHANNEL, "Messages", NotificationManager.IMPORTANCE_HIGH)
            ch.description = "New messages and mentions"
            manager.createNotificationChannel(ch)
        }
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "request" -> request(result)
                "show" -> {
                    val chat = call.argument<List<Map<String, Any?>>>("messages")?.let { msgs ->
                        Chat(
                            name = call.argument<String>("conversation") ?: "",
                            groupChat = call.argument<Boolean>("groupChat") ?: false,
                            canReply = call.argument<Boolean>("canReply") ?: false,
                            messages = msgs.map {
                                Msg(
                                    it["author"] as? String ?: "",
                                    it["name"] as? String ?: "",
                                    it["text"] as? String ?: "",
                                    (it["at"] as? Number)?.toLong() ?: System.currentTimeMillis(),
                                    it["initial"] as? String ?: "?",
                                    (it["color"] as? Number)?.toInt() ?: 0xFF5865F2.toInt(),
                                    it["avatar"] as? ByteArray,
                                )
                            },
                        )
                    }
                    show(
                        call.argument<Int>("id") ?: 0,
                        call.argument<String>("title") ?: "",
                        call.argument<String>("body") ?: "",
                        call.argument<String>("group"),
                        call.argument<String>("server"),
                        call.argument<String>("event"),
                        chat,
                    )
                    result.success(null)
                }
                "cancel" -> {
                    val id = call.argument<Int>("id") ?: 0
                    shown.remove(id)
                    manager.cancel(id)
                    result.success(null)
                }
                // Mark read and Reply presses from before Dart was listening.
                "takeActions" -> {
                    dartReady = true
                    result.success(pending.toList())
                    pending.clear()
                }
                "launchTarget" -> {
                    val i = Native.host?.intent
                    result.success(
                        target(i).also {
                            i?.removeExtra(EXTRA_GROUP)
                            i?.removeExtra(EXTRA_EVENT)
                        }
                    )
                }
                else -> result.notImplemented()
            }
        }
    }

    /** Android 13+ asks; before that notifications are on unless turned off. */
    private fun request(result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < 33 ||
            app.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED
        ) {
            result.success(manager.areNotificationsEnabled())
            return
        }
        Native.ask(app, PERMISSION) { granted -> result.success(granted) }
    }

    /** One message line in a chat's notification. */
    data class Msg(val author: String, val name: String, val text: String, val at: Long, val initial: String, val color: Int, val avatar: ByteArray?)

    /** What a chat's notification shows; null author = us (a reply). */
    data class Chat(val name: String, val groupChat: Boolean, val canReply: Boolean, val messages: List<Msg>)

    /** Dart has its "action" handler (it asked for [pending]). */
    private var dartReady = false

    /** What each notification last showed, so a reply can be added to it. */
    private val shown = HashMap<Int, Triple<Array<String?>, String, Chat>>()

    private fun show(id: Int, title: String, body: String, group: String?, server: String?, event: String?, chat: Chat?) {
        if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(PERMISSION) != PackageManager.PERMISSION_GRANTED) return
        val open = Intent(app, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            .putExtra(EXTRA_GROUP, group)
            .putExtra(EXTRA_SERVER, server)
            .putExtra(EXTRA_EVENT, event)
        val pi = PendingIntent.getActivity(app, id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, CHANNEL) else Notification.Builder(app)
        b.setSmallIcon(R.drawable.ic_stat_sigcord)
            .setColor(CORAL)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setCategory(Notification.CATEGORY_MESSAGE)
            // One group per chat: Android's automatic bundle of ungrouped
            // notifications would open the app without its target.
            .setGroup("sg-" + (group ?: event ?: id.toString()))
        if (chat != null && group != null && chat.messages.isNotEmpty() && Build.VERSION.SDK_INT >= 28) {
            shown[id] = Triple(arrayOf(title, body, group, server), group, chat)
            conversation(b, id, group, open, chat)
        } else {
            b.setStyle(Notification.BigTextStyle().bigText(body))
        }
        manager.notify(id, b.build())
    }

    /** MessagingStyle, the photos, the shortcut and the buttons (Android 9+). */
    @android.annotation.TargetApi(28)
    private fun conversation(b: Notification.Builder, id: Int, group: String, open: Intent, chat: Chat) {
        if (Build.VERSION.SDK_INT < 28) return
        val people = HashMap<String, Person>()
        fun person(m: Msg): Person = people.getOrPut(m.author) {
            Person.Builder().setName(m.name.ifEmpty { "Someone" }).setKey(m.author).setIcon(Icon.createWithBitmap(face(m))).build()
        }
        val me = Person.Builder().setName("You").setKey("me").build()
        val style = Notification.MessagingStyle(me)
        if (chat.groupChat) style.setConversationTitle(chat.name)
        style.setGroupConversation(chat.groupChat)
        for (m in chat.messages) {
            style.addMessage(Notification.MessagingStyle.Message(m.text, m.at, if (m.author.isEmpty()) null else person(m)))
        }
        b.setStyle(style)
        // The chat's picture: a 1:1's photo, a group's last sender's.
        val face = chat.messages.lastOrNull { it.author.isNotEmpty() }?.let { person(it) }
        if (Build.VERSION.SDK_INT >= 30) {
            try {
                val sid = "chat-" + group
                val sc = ShortcutInfo.Builder(app, sid)
                    .setShortLabel(chat.name.ifEmpty { face?.name ?: "Chat" })
                    .setLongLived(true)
                    .setIntent(Intent(open).setAction(Intent.ACTION_VIEW))
                    .setCategories(setOf("org.signalguilds.category.CHAT"))
                if (face != null) {
                    sc.setPerson(face)
                    face.icon?.let { sc.setIcon(it) }
                }
                app.getSystemService(ShortcutManager::class.java)?.pushDynamicShortcut(sc.build())
                b.setShortcutId(sid)
            } catch (e: Exception) {
                DebugLog.w(TAG, "conversation shortcut: $e")
            }
        }
        b.addAction(Notification.Action.Builder(null as Icon?, "Mark read", action(id, group, ACTION_READ, mutable = false)).build())
        if (chat.canReply) {
            val input = RemoteInput.Builder(KEY_REPLY).setLabel("Reply").build()
            b.addAction(
                Notification.Action.Builder(null as Icon?, "Reply", action(id, group, ACTION_REPLY, mutable = true))
                    .addRemoteInput(input)
                    .setAllowGeneratedReplies(true)
                    .build()
            )
        }
    }

    private fun action(id: Int, group: String, what: String, mutable: Boolean): PendingIntent {
        val i = Intent(app, NotifyActionReceiver::class.java).setAction(what).putExtra(EXTRA_ID, id).putExtra(EXTRA_GROUP, group)
        // Reply's text is filled in by Android, so that one must be mutable.
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (mutable && Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE)
        return PendingIntent.getBroadcast(app, id * 4 + (if (what == ACTION_REPLY) 1 else 2), i, flags)
    }

    /** A round picture: their photo, or their initial on their colour. */
    private fun face(m: Msg): Bitmap {
        val size = 128
        val out = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val c = Canvas(out)
        val clip = Path().apply { addCircle(size / 2f, size / 2f, size / 2f, Path.Direction.CW) }
        c.clipPath(clip)
        val photo = m.avatar?.let { runCatching { BitmapFactory.decodeByteArray(it, 0, it.size) }.getOrNull() }
        if (photo != null) {
            val side = minOf(photo.width, photo.height)
            val src = Rect((photo.width - side) / 2, (photo.height - side) / 2, (photo.width + side) / 2, (photo.height + side) / 2)
            c.drawBitmap(photo, src, Rect(0, 0, size, size), Paint(Paint.FILTER_BITMAP_FLAG))
        } else {
            c.drawColor(m.color)
            val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFFFFFFF.toInt(); textSize = size * 0.45f; textAlign = Paint.Align.CENTER }
            val y = size / 2f - (p.descent() + p.ascent()) / 2
            c.drawText(m.initial, size / 2f, y, p)
        }
        return out
    }

    /** A Mark read or Reply press, for Dart. */
    fun deliver(a: Map<String, Any?>) {
        if (a["kind"] == "reply") replied(a["id"] as Int, a["text"] as String)
        else {
            shown.remove(a["id"] as Int)
            manager.cancel(a["id"] as Int)
        }
        if (dartReady) channel.invokeMethod("action", a) else pending.add(a)
    }

    /** Show our reply in the notification at once (Android waits for that). */
    private fun replied(id: Int, text: String) {
        val (args, group, chat) = shown[id] ?: run {
            manager.cancel(id)
            return
        }
        val now = System.currentTimeMillis()
        val more = chat.copy(messages = (chat.messages + Msg("", "You", text, now, "", 0, null)).takeLast(MAX_MESSAGES))
        show(id, args[0] ?: "", args[1] ?: "", group, args[3], null, more)
    }

    /** A tap on one of our notifications while the app runs. */
    fun onNewIntent(intent: Intent) {
        target(intent)?.let { channel.invokeMethod("opened", it) }
    }

    private fun target(intent: Intent?): Map<String, String?>? {
        val group = intent?.getStringExtra(EXTRA_GROUP)
        val event = intent?.getStringExtra(EXTRA_EVENT)
        if (group == null && event == null) return null
        return mapOf("group" to group, "server" to intent?.getStringExtra(EXTRA_SERVER), "event" to event)
    }

    companion object {
        const val CHANNEL = "messages"
        const val PERMISSION = "android.permission.POST_NOTIFICATIONS"
        private const val TAG = "SGNotify"
        /** sigcord's coral (assets/brand). */
        private const val CORAL = 0xFFE8503A.toInt()
        private const val MAX_MESSAGES = 8
        const val EXTRA_GROUP = "sg_group"
        const val EXTRA_ID = "sg_id"
        private const val EXTRA_SERVER = "sg_server"
        private const val EXTRA_EVENT = "sg_event"
        const val ACTION_READ = "org.signalguilds.notify.READ"
        const val ACTION_REPLY = "org.signalguilds.notify.REPLY"
        const val KEY_REPLY = "reply"

        /** Presses waiting for Dart (it was starting, or not running). */
        val pending = ArrayList<Map<String, Any?>>()

        /** From NotifyActionReceiver, on the main thread. */
        fun press(context: Context, a: Map<String, Any?>) {
            // The process may have been started for this press: start Dart
            // (it opens the account by itself; it takes the press from
            // [pending] when ready). Either way the notification answers at
            // once: a Reply left unanswered spins in it until it's replaced.
            if (Native.notify == null) Native.engine(context)
            Native.notify?.deliver(a)
        }
    }
}

/** Mark read and Reply on a chat's notification. */
class NotifyActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val group = intent.getStringExtra(Notify.EXTRA_GROUP) ?: return
        val id = intent.getIntExtra(Notify.EXTRA_ID, 0)
        // Dart does the work (maybe starting first): keep the process in
        // the foreground for a while, as a receiver may, so it isn't
        // dropped before the reply goes out.
        val busy = goAsync()
        android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ busy.finish() }, 9_000)
        when (intent.action) {
            Notify.ACTION_READ -> Notify.press(context, mapOf("kind" to "read", "group" to group, "id" to id))
            Notify.ACTION_REPLY -> {
                val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notify.KEY_REPLY)?.toString()?.trim()
                if (!text.isNullOrEmpty()) Notify.press(context, mapOf("kind" to "reply", "group" to group, "id" to id, "text" to text))
            }
        }
    }
}
