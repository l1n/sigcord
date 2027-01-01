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
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.Executors

/**
 * The "signal_guilds/notify" channel (see lib/notify.dart): local
 * notifications for new messages, which guild-core has already filtered by
 * the user's settings. Tapping one opens the app and tells Dart which chat
 * ("opened"). Nothing leaves the device.
 *
 * A chat's notification is a conversation, as Signal's are (Android 9+):
 * its recent messages with each sender's photo (or a coloured initial), the
 * chat's name for groups, and Mark As Read and Reply. On Android 11+ a
 * conversation shortcut puts it among Android's conversations, with the
 * photo large and our icon as a badge. The buttons reach Dart as "action"
 * (NotifyActionReceiver; queued if Dart isn't running yet), and the process
 * is held until Dart says a press is done, as on iOS (PressHold).
 */
class Notify(private val app: Context, private val channel: MethodChannel) {
    private val manager = app.getSystemService(NotificationManager::class.java)

    /** Notifications are drawn, posted and taken down here, in order: on the
     * main thread, decoding each sender's photo and pushing the chat's
     * shortcut held up everything else there, touches included. */
    private val posting = Executors.newSingleThreadExecutor { Thread(it, "sg-notify") }

    /** For the few seconds a notification is held back: with the screen off
     * the phone may otherwise sleep right after the message, Dart's timer
     * with it, until something else wakes it. */
    private val awake = app.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "sigcord:notification").apply { setReferenceCounted(false) }
    @Volatile private var holds = 0

    /** [block] on [posting]. What throws is logged: there it would end the
     * app, where the channel used to hand it to Dart. */
    private fun post(block: () -> Unit) = posting.execute {
        try {
            block()
        } catch (e: Exception) {
            DebugLog.w(TAG, "notification: $e")
        }
    }

    init {
        channels(app)
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "request" -> request(result)
                // Another language was chosen in our Settings.
                "words" -> {
                    channels(app)
                    result.success(null)
                }
                "show" -> if (call.argument<Boolean>("away") == true && Native.foreground) result.success(null) else {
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
                    val id = call.argument<Int>("id") ?: 0
                    val title = call.argument<String>("title") ?: ""
                    val body = call.argument<String>("body") ?: ""
                    val group = call.argument<String>("group")
                    val server = call.argument<String>("server")
                    val event = call.argument<String>("event")
                    val map = call.argument<Map<String, Any?>>("map")
                    val number = call.argument<Int>("number") ?: 0
                    val quiet = call.argument<Boolean>("quiet") ?: false
                    val silent = call.argument<Boolean>("silent") ?: false
                    val message = call.argument<Number>("message")?.toLong()
                    val locked = call.argument<Boolean>("locked") ?: false
                    val guarded = AppLock.on
                    val stack = call.argument<String>("stack")
                    post {
                        // Less of the one that's up, in its place; nothing
                        // where none is (the user swept it away).
                        if (!quiet || manager.activeNotifications.any { it.id == id }) show(id, title, body, group, server, event, chat, number, quiet, map, message, silent, locked, guarded, stack)
                    }
                    result.success(null)
                }
                // Android has no number for the icon itself: launchers that
                // show one add up the notifications' (show's `number`), as
                // Signal's app has it, without ShortcutBadger.
                "setBadge" -> result.success(null)
                // The last run's, of which Dart knows nothing (App lock).
                "hush" -> {
                    val text = call.argument<String>("text") ?: ""
                    val map = (call.argument<String>("map_title") ?: "") to (call.argument<String>("map_text") ?: "")
                    post { hush(text, map) }
                    result.success(null)
                }
                "cancel" -> {
                    val id = call.argument<Int>("id") ?: 0
                    post {
                        shown.remove(id)
                        manager.cancel(id)
                    }
                    result.success(null)
                }
                // One is held back for so long, or (0) none is any more:
                // let go once it's up, unless another is held by then. With
                // an end of its own, should Dart never say.
                "hold" -> {
                    val ms = call.argument<Int>("ms") ?: 0
                    if (ms > 0) {
                        holds++
                        awake.acquire(ms + 10_000L)
                    } else {
                        val n = holds
                        post { Handler(Looper.getMainLooper()).post { if (n == holds && awake.isHeld) awake.release() } }
                    }
                    result.success(null)
                }
                // What the system has up of ours, for the on-device tests: a
                // chat's messages, a line each.
                "up" -> post {
                    val up = manager.activeNotifications.map {
                        val extras = it.notification.extras
                        @Suppress("DEPRECATION")
                        val said = extras.getParcelableArray(Notification.EXTRA_MESSAGES)?.map { m -> (m as Bundle).getCharSequence("text") }
                        mapOf("id" to it.id, "body" to (said ?: listOf(extras.getCharSequence(Notification.EXTRA_TEXT))).joinToString("\n"))
                    }
                    Handler(Looper.getMainLooper()).post { result.success(up) }
                }
                // No account here any more: nothing says whom it knew
                // (lib/shut.dart).
                "forget" -> {
                    post {
                        shown.clear()
                        for (up in manager.activeNotifications) if (up.notification.category in ABOUT_CHATS) manager.cancel(up.tag, up.id)
                    }
                    AppLock.noShortcuts(app)
                    result.success(null)
                }
                // Mark read and Reply presses from before Dart was listening.
                "takeActions" -> {
                    dartReady = true
                    result.success(pending.map { it.second })
                    taken += pending.map { it.first }
                    pending.clear()
                }
                // Dart has done what "takeActions" gave it: let them go (PressHold).
                "actionsDone" -> {
                    val done = taken.toList()
                    taken.clear()
                    PressHold.done(done)
                    result.success(null)
                }
                "launchTarget" -> {
                    listening = true
                    result.success(tapped)
                    tapped = null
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

    /** Presses waiting for Dart (it was starting, or not running), by
     * press number (PressHold). */
    private val pending = ArrayList<Pair<Int, Map<String, Any?>>>()

    /** Presses Dart has taken but not yet said are done. */
    private val taken = ArrayList<Int>()

    /** What each notification last showed, so a reply can be added to it
     * (on [posting] only). */
    private val shown = HashMap<Int, Triple<Array<String?>, String, Chat>>()

    private fun show(id: Int, title: String, body: String, group: String?, server: String?, event: String?, chat: Chat?, number: Int = 0, quiet: Boolean = false, map: Map<String, Any?>? = null, message: Long? = null, silent: Boolean = false, locked: Boolean = false, guarded: Boolean = false, stack: String? = null) {
        if (Build.VERSION.SDK_INT >= 33 && app.checkSelfPermission(PERMISSION) != PackageManager.PERMISSION_GRANTED) return
        val open = Intent(app, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            .putExtra(EXTRA_GROUP, group)
            .putExtra(EXTRA_SERVER, server)
            .putExtra(EXTRA_EVENT, event)
            .putExtra(EXTRA_MAP, map?.get("aci") as? String)
        if (message != null) open.putExtra(EXTRA_MESSAGE, message)
        val pi = PendingIntent.getActivity(app, id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(app, if (message != null) REACTIONS else CHANNEL) else Notification.Builder(app)
        b.setSmallIcon(R.drawable.ic_stat_sigcord)
            .setColor(CORAL)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setCategory(Notification.CATEGORY_MESSAGE)
            // One group per chat, but for core's own (stack): Android's
            // automatic bundle of ungrouped notifications would open the
            // app without its target.
            .setGroup("sg-" + (stack ?: group ?: event ?: id.toString()))
        // The chat's share of the app's badge (core's), which launchers
        // that show a number add up.
        if (number > 0) b.setNumber(number)
        // Nothing new in it: no sound, no heads-up.
        if (quiet) b.setOnlyAlertOnce(true)
        // News, but not worth either: as NotificationCompat's setSilent does
        // it, leaving the alert to a summary the group doesn't have.
        if (silent && Build.VERSION.SDK_INT >= 26) b.setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        if (chat != null && group != null && chat.messages.isNotEmpty() && Build.VERSION.SDK_INT >= 28) {
            shown[id] = Triple(arrayOf(title, body, group, server), group, chat)
            conversation(b, id, group, open, chat, locked, guarded)
        } else {
            b.setStyle(Notification.BigTextStyle().bigText(body))
        }
        if (map != null) {
            b.extras.putBoolean(EXTRA_MAP, true)
            answers(b, id, open, map)
        }
        manager.notify(id, b.build())
    }

    /** Whatever is up says [text], without buttons: posted before this
     * process started, it can't be posted again by what's in it. The
     * friend map's say it all in the title: [map]'s title and text. */
    private fun hush(text: String, map: Pair<String, String>) {
        for (up in manager.activeNotifications) {
            val n = up.notification
            if (n.category != Notification.CATEGORY_MESSAGE || shown.containsKey(up.id)) continue
            val b = Notification.Builder.recoverBuilder(app, n)
            b.setStyle(null).setContentText(text).setOnlyAlertOnce(true)
            if (n.extras.getBoolean(EXTRA_MAP)) b.setContentTitle(map.first).setContentText(map.second)
            for (k in listOf(Notification.EXTRA_MESSAGES, Notification.EXTRA_BIG_TEXT, "android.messages.historic")) b.extras.remove(k)
            // (A builder given no buttons keeps the ones it was made from.)
            manager.notify(up.id, b.build().apply { actions = null })
        }
    }

    /** MessagingStyle, the photos, the shortcut and the buttons (Android 9+).
     * [locked]: no buttons. [guarded]: App lock is on: the chat isn't among
     * the launcher's, and a button first has the phone unlocked. */
    @android.annotation.TargetApi(28)
    private fun conversation(b: Notification.Builder, id: Int, group: String, open: Intent, chat: Chat, locked: Boolean, guarded: Boolean) {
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
        if (Build.VERSION.SDK_INT >= 30 && !guarded) {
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
        // Core's words, as every app's notifications say them (Pure.kt).
        if (locked) return
        val words = Pure.notifyButtons
        fun button(b: Notification.Action.Builder) = b.apply { if (guarded && Build.VERSION.SDK_INT >= 31) setAuthenticationRequired(true) }.build()
        b.addAction(button(Notification.Action.Builder(null as Icon?, words.optString("mark_read"), action(id, group, ACTION_READ, mutable = false))))
        if (chat.canReply) {
            val input = RemoteInput.Builder(KEY_REPLY).setLabel(words.optString("reply_placeholder")).build()
            b.addAction(
                button(
                    Notification.Action.Builder(null as Icon?, words.optString("reply"), action(id, group, ACTION_REPLY, mutable = true))
                        .addRemoteInput(input)
                        .setAllowGeneratedReplies(true)
                )
            )
        }
    }

    /** A friend map ask's answers, in core's words. One that goes on in the
     * app opens it with the answer; the rest are given from here. */
    private fun answers(b: Notification.Builder, id: Int, open: Intent, map: Map<String, Any?>) {
        val aci = map["aci"] as? String ?: return
        val ask = map["ask"] as? String ?: return
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        // Android shows three at most.
        (map["answers"] as? List<*>)?.filterIsInstance<Map<*, *>>()?.take(3)?.forEachIndexed { i, a ->
            val answer = a["id"] as? String ?: return@forEachIndexed
            fun Intent.with() = putExtra(EXTRA_MAP, aci).putExtra(EXTRA_ASK, ask).putExtra(EXTRA_ANSWER, answer).putExtra(EXTRA_ID, id)
            val code = id * 4 + i
            // Its own action: extras alone don't set two intents apart.
            val pi = if (a["opens"] == true) PendingIntent.getActivity(app, code, Intent(open).setAction("$ACTION_ANSWER.$i").with(), flags)
            else PendingIntent.getBroadcast(app, code, Intent(app, NotifyActionReceiver::class.java).setAction("$ACTION_ANSWER.$i").with(), flags)
            b.addAction(Notification.Action.Builder(null as Icon?, a["label"] as? String ?: "", pi).build())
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

    /** A Mark read or Reply press, for Dart: press [n] is held until Dart
     * answers "action", or says "actionsDone" for those it took. */
    fun deliver(a: Map<String, Any?>, n: Int) {
        val id = a["id"] as Int
        post {
            if (a["kind"] == "reply") replied(id, a["text"] as String)
            else {
                shown.remove(id)
                manager.cancel(id)
            }
        }
        if (!dartReady) {
            pending.add(n to a)
            return
        }
        channel.invokeMethod("action", a, object : MethodChannel.Result {
            override fun success(result: Any?) = PressHold.done(listOf(n))
            override fun error(code: String, message: String?, details: Any?) = PressHold.done(listOf(n))
            override fun notImplemented() = PressHold.done(listOf(n))
        })
    }

    /** Show our reply in the notification at once (Android waits for that). */
    private fun replied(id: Int, text: String) {
        val (args, group, chat) = shown[id] ?: run {
            manager.cancel(id)
            return
        }
        val now = System.currentTimeMillis()
        val more = chat.copy(messages = (chat.messages + Msg("", "You", text, now, "", 0, null)).takeLast(MAX_MESSAGES))
        show(id, args[0] ?: "", args[1] ?: "", group, args[3], null, more, guarded = AppLock.on)
    }

    /** A tap waiting for Dart to start and ask ("launchTarget"). */
    private var tapped: Map<String, Any?>? = null

    /** Dart has asked: it hears of taps itself from now on ("opened"). */
    private var listening = false

    /**
     * The window was opened or come back to with [intent]: a tap on one of
     * our notifications, maybe. Once each. A window made anew isn't a start
     * of Dart: staying connected, the app outlives a window swiped away, and
     * has long since asked what launched it.
     */
    fun opened(intent: Intent?) {
        val t = target(intent) ?: return
        for (k in listOf(EXTRA_GROUP, EXTRA_EVENT, EXTRA_MAP)) intent?.removeExtra(k)
        if (listening) channel.invokeMethod("opened", t) else tapped = t
    }

    private fun target(intent: Intent?): Map<String, Any?>? {
        intent?.getStringExtra(EXTRA_MAP)?.let { aci ->
            // An answer's button leaves its notification up; the tap doesn't.
            val answer = intent.getStringExtra(EXTRA_ANSWER)
            if (answer != null) manager.cancel(intent.getIntExtra(EXTRA_ID, 0))
            return mapOf("map" to mapOf("aci" to aci, "ask" to intent.getStringExtra(EXTRA_ASK), "answer" to answer))
        }
        val group = intent?.getStringExtra(EXTRA_GROUP)
        val event = intent?.getStringExtra(EXTRA_EVENT)
        if (group == null && event == null) return null
        val message = intent?.getLongExtra(EXTRA_MESSAGE, 0)?.takeIf { it != 0L }
        return mapOf("group" to group, "server" to intent?.getStringExtra(EXTRA_SERVER), "event" to event, "message" to message)
    }

    companion object {
        /** Our channels, which Android lists in its settings: made, or given
         * their names again in another language. What's been set for them
         * there stays. */
        fun channels(app: Context) {
            if (Build.VERSION.SDK_INT < 26) return
            val manager = app.getSystemService(NotificationManager::class.java)
            val words = Pure.notifyChannels
            // Android takes no channel without a name.
            fun name(key: String) = words.optString(key).ifEmpty { "sigcord" }
            val ch = NotificationChannel(CHANNEL, name("messages"), NotificationManager.IMPORTANCE_HIGH)
            ch.description = words.optString("messages_about")
            // The launcher's badge (the default, said here as it's relied
            // on: lib/app_badge.dart).
            ch.setShowBadge(true)
            manager.createNotificationChannel(ch)
            // Apart, so Android's own settings can turn it down by itself;
            // and what's in it is no message, so no badge counts it.
            val reactions = NotificationChannel(REACTIONS, name("reactions"), NotificationManager.IMPORTANCE_HIGH)
            reactions.setShowBadge(false)
            manager.createNotificationChannel(reactions)
        }

        const val CHANNEL = "messages"
        private const val REACTIONS = "reactions"
        const val PERMISSION = "android.permission.POST_NOTIFICATIONS"
        private const val TAG = "SGNotify"
        /** sigcord's coral (assets/brand). */
        const val CORAL = 0xFFE8503A.toInt()
        private const val MAX_MESSAGES = 8
        /** Chats', the friend map's, and scheduled messages' reminders. */
        private val ABOUT_CHATS = setOf(Notification.CATEGORY_MESSAGE, Notification.CATEGORY_REMINDER)
        const val EXTRA_GROUP = "sg_group"
        const val EXTRA_ID = "sg_id"
        const val EXTRA_SERVER = "sg_server"
        private const val EXTRA_EVENT = "sg_event"
        private const val EXTRA_MESSAGE = "sg_message"
        const val EXTRA_MAP = "sg_map"
        const val EXTRA_ASK = "sg_ask"
        const val EXTRA_ANSWER = "sg_answer"
        const val ACTION_ANSWER = "org.signalguilds.notify.ANSWER"
        const val ACTION_READ = "org.signalguilds.notify.READ"
        const val ACTION_REPLY = "org.signalguilds.notify.REPLY"
        const val KEY_REPLY = "reply"

        /** From NotifyActionReceiver, on the main thread: press [n] (PressHold). */
        fun press(context: Context, a: Map<String, Any?>, n: Int) {
            // The process may have been started for this press: start Dart
            // (it opens the account by itself; it takes the press from
            // [pending] when ready). Either way the notification answers at
            // once: a Reply left unanswered spins in it until it's replaced.
            if (Native.notify == null) Native.engine(context)
            Native.notify?.deliver(a, n) ?: PressHold.done(listOf(n))
        }
    }
}

/** Mark read and Reply on a chat's notification. */
class NotifyActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra(Notify.EXTRA_ID, 0)
        if (intent.action?.startsWith(Notify.ACTION_ANSWER) == true) {
            val a = mapOf(
                "kind" to "map", "id" to id, "aci" to intent.getStringExtra(Notify.EXTRA_MAP),
                "ask" to intent.getStringExtra(Notify.EXTRA_ASK), "answer" to intent.getStringExtra(Notify.EXTRA_ANSWER),
            )
            return Notify.press(context, a, PressHold.begin(context) { goAsync() })
        }
        val group = intent.getStringExtra(Notify.EXTRA_GROUP) ?: return
        val a = when (intent.action) {
            Notify.ACTION_READ -> mapOf("kind" to "read", "group" to group, "id" to id)
            Notify.ACTION_REPLY -> {
                val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notify.KEY_REPLY)?.toString()?.trim()
                if (text.isNullOrEmpty()) return
                mapOf("kind" to "reply", "group" to group, "id" to id, "text" to text)
            }
            else -> return
        }
        // Dart does the work (maybe starting first) and says when it's done;
        // the process is held till then, so it isn't dropped before the read
        // is told or the reply goes out (PressHold).
        Notify.press(context, a, PressHold.begin(context) { goAsync() })
    }
}
