package org.signalguilds.signal_guilds

import android.app.Activity
import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.appwidget.AppWidgetProviderInfo
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.TypedValue
import android.view.View
import android.widget.ArrayAdapter
import android.widget.ListView
import android.widget.RemoteViews
import io.flutter.plugin.common.MethodChannel
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The friend map's home screen widgets (docs/design/friend-map.md, On the
 * home screen). Dart leaves a copy of what they show (lib/map_widgets.dart;
 * the words are core's, friend_map/widget.rs) while the app is awake for
 * something else; here it's kept, encrypted with a key of the phone's, and
 * drawn. An alarm that doesn't wake the phone moves "as of 10 min ago" on.
 * Main thread only.
 */
class MapWidgets(private val app: Context, private val channel: MethodChannel) {
    private var ready = false
    private val pending = mutableListOf<Pair<String, Map<String, Any?>>>()

    init {
        // Left by a demo that's gone with its process: its friends too.
        if (Copy.read(app)?.demo == true) {
            Copy.clear(app)
            drawAll(app)
        }
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "ready" -> {
                    ready = true
                    result.success(null)
                    pending.toList().also { pending.clear() }.forEach { (m, a) -> channel.invokeMethod(m, a) }
                }
                "state" -> result.success(state())
                "put" -> {
                    val faces = call.argument<Map<String, ByteArray>>("faces").orEmpty()
                    val maps = call.argument<Map<String, Map<String, ByteArray>>>("maps").orEmpty()
                    Copy.write(app, call.argument<String>("json") ?: "{}", faces, maps)
                    drawAll(app)
                    result.success(null)
                }
                "clear" -> {
                    Copy.clear(app)
                    drawAll(app)
                    result.success(null)
                }
                "add" -> result.success(add(call.argument<String>("kind") == "one"))
                "locked" -> {
                    prefs(app).edit().putBoolean(LOCKED, call.argument<Boolean>("on") == true).apply()
                    drawAll(app)
                    result.success(null)
                }
                "buzzed" -> {
                    said(app, call.argument<String>("aci").orEmpty(), call.argument<String>("text").orEmpty())
                    call.argument<Int>("n")?.let { PressHold.done(listOf(it)) }
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun send(method: String, args: Map<String, Any?>) {
        if (ready) channel.invokeMethod(method, args) else pending += method to args
    }

    /** Ask Dart for a fresh copy. */
    fun refresh() = send("refresh", emptyMap())

    private fun state(): Map<String, Any?> {
        val m = AppWidgetManager.getInstance(app)
        val one = m.getAppWidgetIds(ComponentName(app, FriendWidget::class.java))
        val several = m.getAppWidgetIds(ComponentName(app, FriendsWidget::class.java))
        return mapOf(
            "count" to one.size + several.size,
            "acis" to one.map { whose(app, it) },
            "locked" to prefs(app).getBoolean(LOCKED, false),
            "add" to (Build.VERSION.SDK_INT >= 26 && m.isRequestPinAppWidgetSupported),
        )
    }

    private fun add(one: Boolean): Boolean = Build.VERSION.SDK_INT >= 26 &&
        AppWidgetManager.getInstance(app).requestPinAppWidget(ComponentName(app, if (one) FriendWidget::class.java else FriendsWidget::class.java), null, null)

    companion object {
        private const val LOCKED = "locked"
        const val EXTRA_FRIEND = "sg_map_friend"
        const val ACTION_BUZZ = "org.signalguilds.widget.BUZZ"
        const val ACTION_AGE = "org.signalguilds.widget.AGE"
        /** How long a buzz's answer stands in for the line. */
        private const val SAID_MS = 6_000L
        /** The least a friend's row takes, in dp; they share what's over. */
        private const val ROW = 50
        /** Narrower than this, in dp, a line of words doesn't fit. */
        private const val NARROW = 300

        /** aci → (words, until), after Buzz was pressed. */
        private val notes = HashMap<String, Pair<String, Long>>()
        private val main = Handler(Looper.getMainLooper())

        fun prefs(context: Context) = context.getSharedPreferences("map_widgets", Context.MODE_PRIVATE)!!

        /** The friend a widget was given to; "" is whoever is closest. */
        fun whose(context: Context, id: Int): String = prefs(context).getString("friend_$id", "").orEmpty()

        /** MainActivity was opened from a widget. */
        fun opened(i: Intent?) {
            val aci = i?.getStringExtra(EXTRA_FRIEND) ?: return
            i.removeExtra(EXTRA_FRIEND)
            Native.widgets?.send("open", mapOf("aci" to aci))
        }

        fun buzz(context: Context, aci: String, n: Int) {
            said(context, aci, Copy.read(context)?.words?.optString("buzzing").orEmpty(), 60_000L)
            if (Native.widgets == null) Native.engine(context)
            Native.widgets?.send("buzz", mapOf("aci" to aci, "n" to n)) ?: PressHold.done(listOf(n))
        }

        private fun said(context: Context, aci: String, text: String, ms: Long = SAID_MS) {
            val app = context.applicationContext
            if (text.isEmpty()) notes.remove(aci) else notes[aci] = text to SystemClock.elapsedRealtime() + ms
            drawAll(app)
            main.postDelayed({ drawAll(app) }, ms + 100)
        }

        private fun note(aci: String): String? = notes[aci]?.takeIf { SystemClock.elapsedRealtime() < it.second }?.first

        // ------------------------------------------------------- drawing

        fun drawAll(context: Context) {
            val m = AppWidgetManager.getInstance(context) ?: return
            val one = m.getAppWidgetIds(ComponentName(context, FriendWidget::class.java))
            val several = m.getAppWidgetIds(ComponentName(context, FriendsWidget::class.java))
            if (one.isEmpty() && several.isEmpty()) return
            onLocked(context, m)
            val copy = Copy.read(context)
            one.forEach { update(m, it) { one(context, m, it, copy) } }
            several.forEach { update(m, it) { several(context, m, it, copy) } }
            schedule(context, copy)
        }

        private fun update(m: AppWidgetManager, id: Int, views: () -> RemoteViews) = try {
            m.updateAppWidget(id, views())
        } catch (e: Exception) {
            DebugLog.w("SGWidget", "couldn't draw a widget: $e")
        }

        /** Android 16 offers home screen widgets on the locked screen too,
         * unless they say no: ours do until the person chooses it. */
        private fun onLocked(context: Context, m: AppWidgetManager) {
            if (Build.VERSION.SDK_INT < 28) return
            val key = if (prefs(context).getBoolean(LOCKED, false)) "org.signalguilds.widget.locked" else null
            m.updateAppWidgetProviderInfo(ComponentName(context, FriendWidget::class.java), key)
            m.updateAppWidgetProviderInfo(ComponentName(context, FriendsWidget::class.java), key)
        }

        /** The next time the words change, whenever the phone is next awake
         * after it: ELAPSED_REALTIME wakes nothing. */
        fun schedule(context: Context, copy: Copy?) {
            val alarms = context.getSystemService(AlarmManager::class.java)
            val i = PendingIntent.getBroadcast(
                context, 0, Intent(context, WidgetReceiver::class.java).setAction(ACTION_AGE),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val newest = copy?.friends?.maxOfOrNull { it.optLong("at") }
            if (newest == null) return alarms.cancel(i)
            val age = System.currentTimeMillis() - newest
            val wait = if (age < 3_600_000L) 60_000L else 30 * 60_000L
            alarms.set(AlarmManager.ELAPSED_REALTIME, SystemClock.elapsedRealtime() + wait, i)
        }

        private fun hidden(context: Context, m: AppWidgetManager, id: Int): Boolean =
            m.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_HOST_CATEGORY, 0) == AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD &&
                !prefs(context).getBoolean(LOCKED, false)

        private fun open(context: Context, aci: String): PendingIntent = PendingIntent.getActivity(
            context, 0,
            Intent(context, MainActivity::class.java).setAction(Intent.ACTION_VIEW)
                // Makes each friend's its own; it's never looked at.
                .setData(Uri.parse("sigcord-widget:open/" + Uri.encode(aci)))
                .putExtra(EXTRA_FRIEND, aci)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        private fun buzzing(context: Context, aci: String): PendingIntent = PendingIntent.getBroadcast(
            context, 0,
            Intent(context, WidgetReceiver::class.java).setAction(ACTION_BUZZ)
                .setData(Uri.parse("sigcord-widget:buzz/" + Uri.encode(aci))).putExtra(EXTRA_FRIEND, aci),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        /** Words alone: off, nobody yet, locked, or a friend who's gone. */
        private fun plain(context: Context, title: String, body: String) = RemoteViews(context.packageName, R.layout.widget_plain).apply {
            setTextViewText(R.id.title, title)
            setTextViewText(R.id.body, body)
            setViewVisibility(R.id.body, if (body.isEmpty()) View.GONE else View.VISIBLE)
            setOnClickPendingIntent(android.R.id.background, open(context, ""))
        }

        private fun instead(context: Context, m: AppWidgetManager, id: Int, copy: Copy?): RemoteViews? = when {
            // Never filled, or cleared: the account is closed.
            copy == null -> plain(context, "sigcord", "")
            hidden(context, m, id) -> plain(context, copy.words.optString("locked"), "")
            copy.friends.isEmpty() -> plain(context, copy.json.optString("title"), copy.json.optString("body"))
            else -> null
        }

        /** Core's shorter line where the full one would be cut. */
        private fun line(m: AppWidgetManager, id: Int, f: JSONObject): String =
            f.optString(if (m.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0) in 1 until NARROW) "short" else "line")

        /** How far, and how old that is: first where large text cuts the end. */
        private fun age(context: Context, copy: Copy, f: JSONObject): String =
            listOf(f.text("distance"), copy.age(f)).filter { it.isNotEmpty() }.let { if (context.resources.configuration.fontScale > 1.3f) it.reversed() else it }.joinToString(" · ")

        private fun one(context: Context, m: AppWidgetManager, id: Int, copy: Copy?): RemoteViews {
            instead(context, m, id, copy)?.let { return it }
            val aci = whose(context, id)
            val f = copy!!.friends.firstOrNull { it.optString("aci") == aci } ?: copy.friends.first().takeIf { aci.isEmpty() }
                ?: return plain(context, copy.words.optString("gone"), "")
            val v = RemoteViews(context.packageName, R.layout.widget_friend)
            val who = f.optString("aci")
            v.setTextViewText(R.id.name, f.optString("name"))
            v.setTextViewText(R.id.line, note(who) ?: line(m, id, f))
            v.setTextViewText(R.id.aside, f.text("aside"))
            v.setViewVisibility(R.id.aside, if (f.text("aside").isEmpty()) View.GONE else View.VISIBLE)
            v.setTextViewText(R.id.age, age(context, copy, f))
            v.setImageViewBitmap(R.id.face, face(copy.face(who), f, 128))
            val day = copy.map(who, "day")
            val night = copy.map(who, "night")
            val has = day != null && night != null
            v.setViewVisibility(R.id.map, if (has) View.VISIBLE else View.GONE)
            v.setViewVisibility(R.id.credit, if (has) View.VISIBLE else View.GONE)
            v.setTextViewText(R.id.credit, copy.words.optString("credit"))
            if (day != null && night != null) {
                if (Build.VERSION.SDK_INT >= 31) {
                    v.setIcon(R.id.map, "setImageIcon", Icon.createWithBitmap(day), Icon.createWithBitmap(night))
                } else {
                    val dark = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
                    v.setImageViewBitmap(R.id.map, if (dark) night else day)
                }
            }
            v.setTextViewText(R.id.buzz, copy.words.optString("buzz"))
            v.setViewVisibility(R.id.buzz, if (f.optBoolean("can_buzz")) View.VISIBLE else View.GONE)
            v.setOnClickPendingIntent(R.id.buzz, buzzing(context, who))
            v.setOnClickPendingIntent(android.R.id.background, open(context, who))
            return v
        }

        /** A row's height, in dp: its three lines at the phone's text size. */
        private fun row(context: Context): Int {
            val d = context.resources.displayMetrics
            val lines = listOf(14f, 12f, 11f).sumOf { TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, it, d).toDouble() }
            return maxOf(ROW, (lines * 1.35 / d.density).toInt() + 2)
        }

        private fun several(context: Context, m: AppWidgetManager, id: Int, copy: Copy?): RemoteViews {
            instead(context, m, id, copy)?.let { return it }
            val v = RemoteViews(context.packageName, R.layout.widget_friends)
            v.removeAllViews(R.id.rows)
            val high = m.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0).takeIf { it > 0 } ?: 180
            for (f in copy!!.friends.take(((high - 12) / row(context)).coerceIn(1, 6))) {
                val who = f.optString("aci")
                val row = RemoteViews(context.packageName, R.layout.widget_friends_row)
                row.setTextViewText(R.id.name, f.optString("name"))
                row.setTextViewText(R.id.line, note(who) ?: line(m, id, f))
                row.setTextViewText(R.id.age, age(context, copy, f))
                row.setImageViewBitmap(R.id.face, face(copy.face(who), f, 96))
                row.setTextViewText(R.id.buzz, copy.words.optString("buzz"))
                row.setViewVisibility(R.id.buzz, if (f.optBoolean("can_buzz")) View.VISIBLE else View.GONE)
                row.setOnClickPendingIntent(R.id.buzz, buzzing(context, who))
                row.setOnClickPendingIntent(R.id.row, open(context, who))
                v.addView(R.id.rows, row)
            }
            v.setOnClickPendingIntent(android.R.id.background, open(context, ""))
            return v
        }

        /** A round photo, or the first letter on their colour in the app. */
        private fun face(photo: Bitmap?, f: JSONObject, side: Int): Bitmap {
            val name = f.optString("name")
            val out = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
            val c = Canvas(out)
            val r = side / 2f
            val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
            p.color = 0xFFFFFFFF.toInt()
            c.drawCircle(r, r, r, p)
            if (photo != null) {
                val k = side.toFloat() / minOf(photo.width, photo.height)
                p.shader = BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
                    setLocalMatrix(Matrix().apply {
                        setScale(k, k)
                        postTranslate((side - photo.width * k) / 2, (side - photo.height * k) / 2)
                    })
                }
                c.drawCircle(r, r, r * 0.93f, p)
            } else {
                p.color = f.optLong("color", 0xFFE8503A).toInt()
                c.drawCircle(r, r, r * 0.93f, p)
                p.color = 0xFFFFFFFF.toInt()
                p.textSize = side * 0.45f
                p.textAlign = Paint.Align.CENTER
                p.isFakeBoldText = true
                val letter = if (name.isEmpty()) "?" else name.substring(0, name.offsetByCodePoints(0, 1)).uppercase()
                c.drawText(letter, r, r - (p.ascent() + p.descent()) / 2, p)
            }
            return out
        }
    }
}

/** A string that may be null: org.json's optString says "null". */
private fun JSONObject.text(key: String): String = if (isNull(key)) "" else optString(key)

/** What Dart left for the widgets, on disk: encrypted, as it has names and
 * places, and in no backup (nothing of ours is). */
class Copy private constructor(private val all: JSONObject) {
    val json: JSONObject = all.getJSONObject("widget")
    val words: JSONObject = json.optJSONObject("words") ?: JSONObject()
    val friends: List<JSONObject> = (json.optJSONArray("friends") ?: JSONArray()).let { a -> (0 until a.length()).map(a::getJSONObject) }
    private val ages: JSONArray = json.optJSONArray("ages") ?: JSONArray()

    /** Core's words for how old a friend's news is by now. */
    fun age(f: JSONObject): String {
        val ms = System.currentTimeMillis() - f.optLong("at")
        var said = ""
        for (i in 0 until ages.length()) {
            val a = ages.getJSONArray(i)
            if (a.getLong(0) > maxOf(ms, 0)) break
            said = a.getString(1)
        }
        return said
    }

    private fun picture(b64: String?): Bitmap? = b64?.takeIf { it.isNotEmpty() }?.let { s ->
        val b = Base64.decode(s, Base64.NO_WRAP)
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(b, 0, b.size, o)
        // A profile photo is a thousand pixels across; no widget is.
        val size = maxOf(o.outWidth, o.outHeight)
        BitmapFactory.decodeByteArray(b, 0, b.size, BitmapFactory.Options().apply { inSampleSize = maxOf(1, Integer.highestOneBit(maxOf(1, size / 450))) })
    }

    fun face(aci: String): Bitmap? = picture(all.optJSONObject("faces")?.optString(aci))
    fun map(aci: String, look: String): Bitmap? = picture(all.optJSONObject("maps")?.optJSONObject(aci)?.optString(look))
    val demo: Boolean get() = json.optBoolean("demo")

    companion object {
        private const val STORE = "AndroidKeyStore"
        private const val ALIAS = "sigcord widgets"
        private var had: Copy? = null

        private fun file(context: Context) = File(context.noBackupFilesDir, "map-widgets")

        private fun key(): SecretKey = KeyStore.getInstance(STORE).apply { load(null) }.getKey(ALIAS, null) as SecretKey?
            ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
                init(
                    KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .build()
                )
                generateKey()
            }

        fun write(context: Context, widget: String, faces: Map<String, ByteArray>, maps: Map<String, Map<String, ByteArray>>) {
            fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.NO_WRAP)
            val all = JSONObject()
                .put("widget", JSONObject(widget))
                .put("faces", JSONObject(faces.mapValues { b64(it.value) }))
                .put("maps", JSONObject(maps.mapValues { (_, m) -> JSONObject(m.mapValues { b64(it.value) }) }))
            had = Copy(all)
            try {
                val c = Cipher.getInstance("AES/GCM/NoPadding")
                c.init(Cipher.ENCRYPT_MODE, key())
                val tmp = File(context.noBackupFilesDir, "map-widgets.tmp")
                tmp.writeBytes(c.iv + c.doFinal(all.toString().toByteArray()))
                tmp.renameTo(file(context))
            } catch (e: Exception) {
                // Shown while we run; after that the widget says nothing.
                DebugLog.w("SGWidget", "couldn't keep the widgets' copy: $e")
                file(context).delete()
            }
        }

        fun read(context: Context): Copy? {
            had?.let { return it }
            return try {
                val b = file(context).takeIf { it.exists() }?.readBytes() ?: return null
                val c = Cipher.getInstance("AES/GCM/NoPadding")
                c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, b, 0, 12))
                Copy(JSONObject(String(c.doFinal(b, 12, b.size - 12)))).also { had = it }
            } catch (e: Exception) {
                DebugLog.w("SGWidget", "couldn't read the widgets' copy: $e")
                null
            }
        }

        fun clear(context: Context) {
            had = null
            file(context).delete()
        }
    }
}

/** One friend. */
class FriendWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, m: AppWidgetManager, ids: IntArray) = MapWidgets.drawAll(context)
    override fun onAppWidgetOptionsChanged(context: Context, m: AppWidgetManager, id: Int, o: Bundle) = MapWidgets.drawAll(context)
    override fun onDeleted(context: Context, ids: IntArray) {
        MapWidgets.prefs(context).edit().apply { ids.forEach { remove("friend_$it") } }.apply()
    }
}

/** Several, closest first. */
class FriendsWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, m: AppWidgetManager, ids: IntArray) = MapWidgets.drawAll(context)
    override fun onAppWidgetOptionsChanged(context: Context, m: AppWidgetManager, id: Int, o: Bundle) = MapWidgets.drawAll(context)
}

/** Buzz on a widget, and the alarm that keeps its words right. */
class WidgetReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            MapWidgets.ACTION_AGE -> MapWidgets.drawAll(context)
            MapWidgets.ACTION_BUZZ -> {
                val aci = intent.getStringExtra(MapWidgets.EXTRA_FRIEND) ?: return
                // Dart buzzes, maybe starting first: held as a
                // notification's button is.
                MapWidgets.buzz(context, aci, PressHold.begin(context) { goAsync() })
            }
        }
    }
}

/** Whose widget it is, asked as it's put on the home screen (and again from
 * its own settings). Closing it leaves whoever is closest. */
class WidgetFriendActivity : Activity() {
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val done = Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
        setResult(RESULT_OK, done)
        val copy = if (AppLock.on) null else Copy.read(this)
        if (id == AppWidgetManager.INVALID_APPWIDGET_ID || copy == null || copy.friends.isEmpty()) return finish()
        title = copy.words.optString("choose")
        val list = ListView(this)
        list.adapter = ArrayAdapter(this, android.R.layout.simple_list_item_1, copy.friends.map { it.optString("name") })
        list.setOnItemClickListener { _, _, at, _ ->
            MapWidgets.prefs(this).edit().putString("friend_$id", copy.friends[at].optString("aci")).apply()
            MapWidgets.drawAll(this)
            // Their map may not be drawn yet.
            Native.widgets?.refresh()
            finish()
        }
        setContentView(list)
    }
}
