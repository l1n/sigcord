package org.signalguilds.signal_guilds

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONObject
import java.lang.ref.WeakReference

/**
 * The call over the lock screen, as Signal's own app has it: a screen of
 * its own, shown over the keyguard and turning the screen on, with only
 * the call. Who's calling, Decline and Accept (Join for a group's ring),
 * then the call's Mute, Speaker and End, then why it ended.
 *
 * Never MainActivity over the keyguard: the rest of the app (chats,
 * servers, settings) stays behind the lock, and "Open sigcord" asks for
 * the phone to be unlocked first (requestDismissKeyguard). Unlocked, a
 * tap on the ring's notification (or its Answer) goes to the app as it
 * always did; only the full-screen intent, and taps while locked, stay
 * here.
 *
 * It draws what the call state in guild-core says (calls::screen, sent by
 * lib/lock_call.dart: [CallScreen.update]) and hands each press back to
 * Dart, which does it as the app's own buttons do. No call logic here.
 */
class CallScreenActivity : Activity() {
    private lateinit var title: TextView
    private lateinit var status: TextView
    private lateinit var buttons: LinearLayout
    /** The buttons drawn (core's, as JSON): redrawn only when they change,
     * so the timer's tick doesn't take a screen reader's focus off them. */
    private var drawn: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val full = intent?.getBooleanExtra(EXTRA_FULL_SCREEN, false) == true
        // Unlocked: the app itself, as a tap on the notification always
        // opened it (its call screen has video and the rest).
        if (!full && !locked()) return openApp()
        if (CallScreen.model == null) {
            DebugLog.i(TAG, "call screen: no call to show")
            return finish()
        }
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
        setContentView(layout())
        CallScreen.shown = WeakReference(this)
        DebugLog.i(TAG, "call screen up (${if (full) "full screen" else "tapped"}, locked ${locked()})")
        draw()
        answer(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        answer(intent)
    }

    override fun onDestroy() {
        if (CallScreen.shown?.get() === this) CallScreen.shown = null
        super.onDestroy()
    }

    /** Answer on the ring's notification: the ring's own answer button. */
    private fun answer(i: Intent?) {
        if (i?.getStringExtra(Background.EXTRA_CALL_ACTION) != "answer") return
        i.removeExtra(Background.EXTRA_CALL_ACTION)
        val b = CallScreen.model?.optJSONArray("buttons") ?: return
        (0 until b.length()).map { b.getJSONObject(it).optString("id") }.firstOrNull { it == "accept" || it == "join" }?.let(::press)
    }

    private fun locked() = getSystemService(KeyguardManager::class.java).isKeyguardLocked

    private fun press(id: String) {
        DebugLog.i(TAG, "call screen: $id")
        val bg = Native.background ?: return finish()
        bg.screenPress(id)
    }

    /** Out to the app: unlocked first, if the phone's locked. */
    private fun openApp() {
        val go = {
            val i = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            intent?.getStringExtra(Background.EXTRA_CALL_ACTION)?.let { i.putExtra(Background.EXTRA_CALL_ACTION, it) }
            startActivity(i)
            finish()
        }
        val km = getSystemService(KeyguardManager::class.java)
        DebugLog.i(TAG, "call screen: to the app (locked ${km.isKeyguardLocked})")
        if (Build.VERSION.SDK_INT >= 26 && km.isKeyguardLocked) {
            km.requestDismissKeyguard(this, object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() = go()
            })
        } else {
            go()
        }
    }

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private fun layout(): View {
        val root = FrameLayout(this).apply { setBackgroundColor(NIGHT) }
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(24), dp(48), dp(24), dp(56))
        }
        val open = TextView(this).apply {
            text = "Open sigcord"
            setTextColor(MUTED)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            setPadding(dp(12), dp(8), dp(12), dp(8))
            setOnClickListener { openApp() }
        }
        col.addView(open, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { gravity = Gravity.END })
        col.addView(View(this), LinearLayout.LayoutParams(1, 0, 1f))
        title = TextView(this).apply {
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 30f)
            typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
        }
        col.addView(title)
        status = TextView(this).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
            gravity = Gravity.CENTER
            setPadding(0, dp(10), 0, 0)
        }
        col.addView(status)
        col.addView(View(this), LinearLayout.LayoutParams(1, 0, 2f))
        buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        col.addView(buttons, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        root.addView(col, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        return root
    }

    /** Core's screen, as it is now (none: the call's over, so this goes). */
    fun draw() {
        val m = CallScreen.model ?: return finish()
        title.text = m.optString("title")
        status.text = m.optString("status")
        status.setTextColor(if (m.optBoolean("bad")) WARNING else MUTED)
        // A ring keeps the screen on until it's answered or over.
        if (m.optBoolean("ringing")) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val list = m.optJSONArray("buttons") ?: return
        if (list.toString() == drawn) return
        drawn = list.toString()
        buttons.removeAllViews()
        for (i in 0 until list.length()) {
            val b = list.getJSONObject(i)
            buttons.addView(button(b.optString("id"), b.optString("label"), b.optBoolean("on")), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        }
    }

    /** A round button with its label under it; lit ones white. */
    private fun button(id: String, label: String, on: Boolean): View {
        val (fill, icon, turn) = when (id) {
            "decline", "hangup" -> Triple(RED, android.R.drawable.sym_action_call, 225f)
            "accept", "join" -> Triple(GREEN, android.R.drawable.sym_action_call, 0f)
            "mute" -> Triple(if (on) Color.WHITE else GREY, android.R.drawable.ic_btn_speak_now, 0f)
            "speaker" -> Triple(if (on) Color.WHITE else GREY, android.R.drawable.ic_lock_silent_mode_off, 0f)
            else -> Triple(GREY, android.R.drawable.ic_menu_help, 0f)
        }
        val size = dp(if (id in setOf("decline", "accept", "join")) 72 else 60)
        val circle = ImageView(this).apply {
            setImageResource(icon)
            setColorFilter(if (on) NIGHT else Color.WHITE)
            rotation = turn
            scaleType = ImageView.ScaleType.CENTER_INSIDE
            setPadding(size / 4, size / 4, size / 4, size / 4)
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(fill)
            }
        }
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            contentDescription = label
            isClickable = true
            setOnClickListener { press(id) }
            addView(circle, LinearLayout.LayoutParams(size, size))
            addView(TextView(context).apply {
                text = label
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                gravity = Gravity.CENTER
                setPadding(0, dp(8), 0, 0)
            })
        }
    }

    companion object {
        const val EXTRA_FULL_SCREEN = "sg_full_screen"
        private const val TAG = "SGCallScreen"
        private val NIGHT = Color.rgb(0x17, 0x18, 0x1B)
        private val GREY = Color.rgb(0x3A, 0x3C, 0x42)
        private val MUTED = Color.rgb(0xB5, 0xBA, 0xC1)
        private val WARNING = Color.rgb(0xF0, 0xB2, 0x32)
        private val RED = Color.rgb(0xDA, 0x37, 0x3C)
        private val GREEN = Color.rgb(0x24, 0x80, 0x46)

        /** To the call screen: [full] for the ring's full-screen intent. */
        fun intent(context: Context, full: Boolean = false, action: String? = null): Intent {
            val i = Intent(context, CallScreenActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (full) i.putExtra(EXTRA_FULL_SCREEN, true)
            if (action != null) i.putExtra(Background.EXTRA_CALL_ACTION, action)
            return i
        }
    }
}

/** What the call screen draws, from Dart (Background's `callScreen`). Main thread only. */
object CallScreen {
    /** Core's call screen (null: no call to show). */
    var model: JSONObject? = null
        private set
    internal var shown: WeakReference<CallScreenActivity>? = null
    private var logged: String? = null

    fun update(json: String?) {
        model = json?.let { try { JSONObject(it) } catch (e: Exception) { null } }
        // What it shows, not who: its buttons, as they change (not the
        // timer's every second).
        val ids = model?.optJSONArray("buttons")?.let { b -> (0 until b.length()).joinToString(",") { b.getJSONObject(it).optString("id") } }
        val said = if (model == null) "none" else "[$ids]"
        if (said != logged) DebugLog.i("SGCallScreen", "call screen now: $said")
        logged = said
        shown?.get()?.draw()
    }

    /** The app's own window is in front: its call screen takes over. */
    fun appInFront() {
        shown?.get()?.finish()
    }
}
