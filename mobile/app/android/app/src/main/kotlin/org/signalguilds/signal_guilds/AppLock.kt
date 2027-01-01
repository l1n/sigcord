package org.signalguilds.signal_guilds

import android.app.Activity
import android.app.AlarmManager
import android.app.Application
import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ShortcutManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import org.json.JSONObject
import java.lang.ref.WeakReference
import java.util.WeakHashMap

/** The process. App lock has to see every window of ours from its first
 * moment, so it starts here, not with the first of them. */
class App : Application() {
    override fun onCreate() {
        super.onCreate()
        Words.start(this)
        AppLock.watch(this)
    }

    /** Android's languages changed, or ours among them: Dart is told itself. */
    override fun onConfigurationChanged(now: android.content.res.Configuration) {
        super.onConfigurationChanged(now)
        Words.start(this)
        Notify.channels(this)
    }
}

/**
 * App lock and hiding sigcord, Android's part (docs/design/app-lock.md). Core
 * decides (guild_core::app_lock, one for the process, asked through Pure);
 * the "signal_guilds/app_lock" channel is Dart's (lib/app_lock.dart), which
 * draws the lock. Here:
 *
 * - every window of ours says what Android may show of it (FLAG_SECURE, and
 *   the app switcher's picture);
 * - core hears when the app goes out of sight and comes back, and is asked
 *   again when it's time to lock;
 * - the phone's own check is raised: fingerprint, face, or its PIN;
 * - a window that comes back locked is covered until Dart has drawn the
 *   lock: what it showed last was a chat;
 * - a window is covered as the app switcher opens over it: Android shows
 *   the app live there till it's left, FLAG_SECURE or not.
 *
 * Main thread only, but for [on].
 */
object AppLock : Application.ActivityLifecycleCallbacks {
    private lateinit var app: Application
    private var channel: MethodChannel? = null
    private val main = Handler(Looper.getMainLooper())

    /** How it stands (core's View); null until it's opened. Notifications
     * are posted on a thread of their own, and look at it. */
    @Volatile private var view: JSONObject? = null

    /** Core gave no answer when it was last asked: to open it, or ([missed])
     * to something that happened with App lock on. */
    private var refused = false
    private var missed = false

    /** Our windows, and those the app shows in (the call over the lock
     * screen is out of sight, for this). */
    private val windows = LinkedHashSet<Activity>()
    private val inSight = LinkedHashSet<Activity>()
    private val dialogs = ArrayList<WeakReference<android.app.Dialog>>()
    private var front: MainActivity? = null

    private val covers = WeakHashMap<Activity, View>()

    /** Why a window is covered: Dart hasn't drawn the lock in it yet, or
     * it's in the app switcher. The cover goes with the last of them. */
    private val undrawn = HashSet<Activity>()
    private val switching = HashSet<Activity>()
    private var coverColour: Int? = null

    /** A view-once photo shows (ViewOnce.kt): its window is kept out of
     * pictures whatever the setting, and the setting's after it's closed. */
    var viewOnce = false
        set(on) {
            field = on
            windows.forEach { dress(it) }
        }

    private var inCall = false
    private var up: Long? = null
    private var takeDown: CancellationSignal? = null

    /** The question asked again, as Android took it away, and how often. */
    private var again = 0L to 0

    /** App lock is on, or may be: it isn't opened yet. */
    val on: Boolean get() = (if (Looper.myLooper() == Looper.getMainLooper()) open() else view ?: SHUT).optBoolean("on")

    fun watch(app: Application) {
        this.app = app
        app.registerActivityLifecycleCallbacks(this)
        @Suppress("DEPRECATION")
        val closing = IntentFilter(Intent.ACTION_CLOSE_SYSTEM_DIALOGS)
        val hears = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.getStringExtra("reason") == "recentapps") switcher()
            }
        }
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(hears, closing, Context.RECEIVER_NOT_EXPORTED) else app.registerReceiver(hears, closing)
    }

    /** Dart's engine starts. */
    fun attach(messenger: BinaryMessenger) {
        open()
        channel = MethodChannel(messenger, "signal_guilds/app_lock").apply {
            setMethodCallHandler { call, result ->
                // Refused before, Dart may have had it opened since.
                open()
                when (call.method) {
                    // Dart told core something: our part of what follows.
                    "follow" -> ask("look")?.let { follow(it) }
                    // The lock is on the glass.
                    "drawn" -> undrawn.toList().forEach { uncover(it, undrawn) }
                    "colour" -> coverColour = call.argument<Number>("colour")?.toInt()
                    // There's a call: its buttons are on the lock.
                    "call" -> inCall = call.argument<Boolean>("on") == true
                    // Back, on the lock.
                    "away" -> front?.moveTaskToBack(true)
                    else -> return@setMethodCallHandler result.notImplemented()
                }
                result.success(null)
            }
        }
    }

    /** How it stands, opened now if it isn't yet. Refused, it counts as
     * locked, as it may be on, and isn't kept: core is asked again at every
     * turn. (Settings that can't be read don't refuse it: that's core's
     * lock too, with its words. This is core itself not to be reached.) */
    private fun open(): JSONObject {
        view?.let { return it }
        val start = JSONObject().put("dir", app.filesDir.path).put("os", "android").put("sdk", Build.VERSION.SDK_INT).put("missed", missed)
        var v = Pure.call("app_lock_start", start) as? JSONObject
        // Told in vain before. No answer again matters with App lock on.
        if (v != null && refused && inSight.isNotEmpty()) v = core("in_sight", JSONObject().put("call", inCall)) ?: v.takeIf { !it.optBoolean("on") }
        if (v == null) return SHUT.also { refused = true }
        val again = refused
        refused = false
        missed = false
        view = v
        follow(v)
        if (again) say(v)
        return v
    }

    private fun core(what: String, more: JSONObject = JSONObject()) = Pure.call("app_lock", more.put("do", what)) as? JSONObject

    private fun ask(what: String, more: JSONObject = JSONObject()): JSONObject? {
        open()
        val v = core(what, more)
        if (v == null && view?.optBoolean("on") == true) shut()
        return v
    }

    /** Core gave no answer to something that happened with App lock on. It
     * may have been that we were left, and core still think it's open: so it
     * counts as locked from now on, as one it didn't open ([open]), and is
     * locked before core's word counts again. (With it off, all stays as it
     * was: nobody's locked out by a fault that isn't about them.) */
    private fun shut() {
        view = null
        refused = true
        missed = true
        windows.forEach { dress(it, SHUT) }
        closeDialogs()
        // No question of ours stays up.
        raise()
        say(JSONObject().put("missed", true))
    }

    /** [what] happened: do our part of what core says, and give Dart its. */
    private fun tell(what: String, more: JSONObject = JSONObject()) {
        val v = ask(what, more) ?: return
        follow(v)
        say(v)
    }

    private fun say(v: JSONObject) = channel?.invokeMethod("view", v.toString())

    private fun follow(v: JSONObject) {
        val was = view
        view = v
        windows.forEach { dress(it) }
        if (v.optBoolean("locked")) {
            closeDialogs()
        } else {
            undrawn.toList().forEach { uncover(it, undrawn) }
        }
        lockLater(v)
        raise()
        // The launcher and the share sheet name nobody, either (Notify.kt).
        if (v.optBoolean("on") && was?.optBoolean("on") != true) noShortcuts(app)
    }

    /** The chats the launcher and the share sheet offer go (Notify.kt). */
    fun noShortcuts(app: Context) {
        if (Build.VERSION.SDK_INT < 25) return
        try {
            val shortcuts = app.getSystemService(ShortcutManager::class.java)
            if (Build.VERSION.SDK_INT >= 30) shortcuts?.removeLongLivedShortcuts(shortcuts.dynamicShortcuts.map { it.id })
            shortcuts?.removeAllDynamicShortcuts()
        } catch (e: Exception) {
            DebugLog.w(TAG, "shortcuts: $e")
        }
    }

    /** Nothing over the lock. */
    private fun closeDialogs() {
        dialogs.forEach { it.get()?.dismiss() }
        dialogs.clear()
    }

    // ---- when it locks by itself

    private val time = AlarmManager.OnAlarmListener { tell("look") }

    /** Core counts the phone's sleep, which a Handler's delay doesn't: the
     * alarm goes once the phone is next awake. Only for what's up already
     * (notifications) to be locked in time: whoever comes back asks core. */
    private fun lockLater(v: JSONObject) {
        val alarms = app.getSystemService(AlarmManager::class.java)
        alarms.cancel(time)
        if (v.has("locks_in")) {
            alarms.setExact(AlarmManager.ELAPSED_REALTIME, SystemClock.elapsedRealtime() + v.getLong("locks_in") + 50, "sigcord:app-lock", time, main)
        }
    }

    // ---- what Android may show of us

    private fun dress(a: Activity, v: JSONObject = open()) {
        secure(a.window, v.optBoolean("block_shots") || a is ViewOnceActivity || (viewOnce && a is MainActivity))
        if (Build.VERSION.SDK_INT >= 33) a.setRecentsScreenshotEnabled(!v.optBoolean("hide_switcher"))
    }

    private fun secure(w: Window, on: Boolean) {
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        if (on) w.addFlags(flag) else w.clearFlags(flag)
    }

    /** A window that isn't an activity's (Captcha.kt), before it shows. */
    fun dialog(d: android.app.Dialog) {
        d.window?.let { secure(it, open().optBoolean("block_shots")) }
        dialogs += WeakReference(d)
    }

    /** Something of a chat's going to another app. With App lock on, its
     * screen is a task of its own: in ours it's over the lock, and comes up
     * by itself with our icon. */
    fun apart(i: Intent): Intent = if (on) i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_MULTIPLE_TASK) else i

    // ---- the cover

    /** The app switcher opens, by its button or the start of a swipe: over
     * every window, the call screen's too. Not one beside another app's,
     * which stays in use. */
    private fun switcher() {
        if (!open().optBoolean("hide_switcher")) return
        windows.filter { !it.isInMultiWindowMode }.forEach { a ->
            cover(a, switching)
            // The swipe may come to nothing, and our window never have lost
            // the keyboard: then nothing says it's back.
            main.postDelayed({ if (a.hasWindowFocus()) uncover(a, switching) }, 1500)
        }
    }

    private fun cover(a: Activity, why: MutableSet<Activity>) {
        why += a
        if (covers[a] != null) return
        val root = a.window.decorView as? ViewGroup ?: return
        val c = View(a).apply {
            // The lock's own colour once Dart has said it, till then the
            // window's before anything's drawn.
            val colour = coverColour
            if (colour != null) setBackgroundColor(colour) else background = root.background?.constantState?.newDrawable() ?: android.graphics.drawable.ColorDrawable(NIGHT)
            // Pressed, it's in front of somebody after all.
            setOnClickListener { uncover(a, switching) }
        }
        root.addView(c, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        covers[a] = c
        // A screen reader would still find the chat behind it.
        a.findViewById<View>(android.R.id.content)?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    private fun uncover(a: Activity, why: MutableSet<Activity>) {
        why -= a
        if (a in undrawn || a in switching) return
        val c = covers.remove(a) ?: return
        (c.parent as? ViewGroup)?.removeView(c)
        a.findViewById<View>(android.R.id.content)?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
    }

    // ---- the phone's own check

    /** Raise the check core wants, once, with the app in front; take ours
     * down when it wants none. In front is with the keyboard: resumed is
     * too soon after a notification's tap, as Android still counts the
     * launcher as in front and takes the question away. */
    private fun raise() {
        val want = view?.optJSONObject("ask")
        val id = want?.optLong("id")
        if (id == up) return
        takeDown?.cancel()
        takeDown = null
        up = null
        val a = front
        if (id == null || a == null || !a.hasWindowFocus()) return
        up = id
        val reason = want.optString("reason")
        // Only once the phone itself says so: anything else isn't "no lock".
        if (!secured()) return answered(id, "not_set_up")
        if (Build.VERSION.SDK_INT >= 30) return prompt(a, id, reason)
        // Before Android 11 the check that takes the PIN too is a screen of
        // the system's own.
        @Suppress("DEPRECATION")
        val screen = app.getSystemService(KeyguardManager::class.java).createConfirmDeviceCredentialIntent(reason, null) ?: return answered(id, "not_set_up")
        a.askActivity(screen) { code, _ -> answered(id, if (code == Activity.RESULT_OK) "yes" else "no") }
    }

    /** The phone has a lock of its own. */
    private fun secured() = app.getSystemService(KeyguardManager::class.java).isDeviceSecure

    @android.annotation.TargetApi(30)
    private fun prompt(a: Activity, id: Long, reason: String) {
        val signal = CancellationSignal()
        takeDown = signal
        val since = SystemClock.uptimeMillis()
        try {
            BiometricPrompt.Builder(a)
                .setTitle(reason)
                .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
                .build()
                .authenticate(signal, a.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = answered(id, "yes")

                    // One wrong finger isn't the end: the prompt says so
                    // itself, and stays.
                    override fun onAuthenticationError(code: Int, message: CharSequence?) {
                        DebugLog.i(TAG, "the check: $code")
                        // Gone before anyone could have read it: Android
                        // took it (see raise). Once more, twice at most.
                        val gone = code == BiometricPrompt.BIOMETRIC_ERROR_CANCELED || code == BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED
                        val tries = if (again.first == id) again.second else 0
                        if (gone && !signal.isCanceled && SystemClock.uptimeMillis() - since < 1000 && tries < 2) {
                            again = id to tries + 1
                            main.postDelayed({ if (up == id) { up = null; raise() } }, 300)
                            return
                        }
                        answered(
                            id,
                            when (code) {
                                BiometricPrompt.BIOMETRIC_ERROR_CANCELED, BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT -> "no"
                                BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL -> "not_set_up"
                                else -> "later"
                            },
                        )
                    }
                })
        } catch (e: Exception) {
            DebugLog.w(TAG, "the check: $e")
            answered(id, "later")
        }
    }

    private fun answered(id: Long, answer: String) {
        if (up == id) takeDown = null
        // Not from inside core's last answer.
        main.post { tell("answer", JSONObject().put("id", id).put("answer", answer)) }
    }

    // ---- our windows' comings and goings

    private fun shows(a: Activity) = a is MainActivity || a is ViewOnceActivity

    override fun onActivityCreated(a: Activity, saved: Bundle?) {
        windows += a
        dress(a)
        a.window.decorView.viewTreeObserver.addOnWindowFocusChangeListener {
            if (it) {
                uncover(a, switching)
                raise()
            }
        }
    }

    override fun onActivityStarted(a: Activity) {
        if (!shows(a)) return
        inSight += a
        // The phone may have been given a lock, or lost it, in its settings.
        ask("able", JSONObject().put("able", if (secured()) "yes" else "not_set_up"))
        tell("in_sight", JSONObject().put("call", inCall))
        if (open().optBoolean("locked")) if (a is MainActivity) cover(a, undrawn) else a.finish()
    }

    override fun onActivityResumed(a: Activity) {
        // Beside another app's it may be seen and not have the keyboard.
        if (a.isInMultiWindowMode) uncover(a, switching)
        if (a !is MainActivity) return
        front = a
        raise()
    }

    override fun onActivityPaused(a: Activity) {
        if (front === a) front = null
    }

    override fun onActivityStopped(a: Activity) {
        inSight -= a
        // Turned, or made anew for a new setting of the phone's: not away.
        if (shows(a) && inSight.isEmpty() && !a.isChangingConfigurations) tell("out_of_sight")
    }

    override fun onActivitySaveInstanceState(a: Activity, out: Bundle) {}

    override fun onActivityDestroyed(a: Activity) {
        windows -= a
        inSight -= a
        undrawn -= a
        switching -= a
        covers.remove(a)
    }

    private const val TAG = "SGAppLock"

    /** How it counts while core hasn't opened it. */
    private val SHUT = JSONObject().put("on", true).put("locked", true).put("hide_switcher", true).put("block_shots", true)

    /** The app's darkest, for a theme without a window colour. */
    private const val NIGHT = 0xFF17181B.toInt()
}
