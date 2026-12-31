package org.signalguilds.signal_guilds

import android.content.Context
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.dart.DartExecutor
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodChannel
import java.lang.ref.WeakReference

/**
 * What lives as long as the process, not the window: the Flutter engine
 * (so Dart, the bridge and its Signal connection keep going when the app is
 * swiped away, while Background.kt's service keeps the process up), and the
 * native halves of notifications, voice messages, calls and the background
 * connection. MainActivity borrows the engine and lends itself back for
 * what needs a window (permission prompts, system screens). Main thread only.
 */
object Native {
    private var engine: FlutterEngine? = null
    private var hostRef: WeakReference<MainActivity>? = null

    var notify: Notify? = null
        private set
    var calls: Calls? = null
        private set
    var background: Background? = null
        private set

    /** The friend map's home screen widgets (MapWidgets.kt). */
    var widgets: MapWidgets? = null
        private set

    /** The window, while there is one. */
    val host: MainActivity? get() = hostRef?.get()

    /** Whether the window is in front (resumed). */
    var foreground = false
        private set

    /** The engine, made and started once per process. */
    fun engine(context: Context): FlutterEngine {
        engine?.let { return it }
        val app = context.applicationContext
        // The debug log first, so everything after is in it.
        DebugLog.init(app)
        // Before Dart (and the Signal connection) starts.
        Tls.init(app)
        Keys.init()
        BackupFolder.init(app)
        val e = FlutterEngine(app)
        val messenger = e.dartExecutor.binaryMessenger
        AppLock.attach(messenger)
        notify = Notify(app, MethodChannel(messenger, "signal_guilds/notify"))
        Voice(app, MethodChannel(messenger, "signal_guilds/audio"))
        calls = Calls(app, MethodChannel(messenger, "signal_guilds/calls"), EventChannel(messenger, "signal_guilds/calls/events"), e.renderer)
        background = Background(app, MethodChannel(messenger, "signal_guilds/background"))
        // Alarms for scheduled messages (Later.kt).
        Later.start(app, MethodChannel(messenger, "signal_guilds/later"))
        // The build's own: the direct build's updater, nothing on Play's.
        Flavour.start(app, messenger)
        // Moving from the old package to this one (MoveIn.kt).
        MoveIn.start(app, messenger)
        Whereabouts(app, MethodChannel(messenger, "signal_guilds/location"))
        widgets = MapWidgets(app, MethodChannel(messenger, "signal_guilds/widgets"))
        NowPlaying(app, MethodChannel(messenger, "signal_guilds/listening"))
        Feel(app, MethodChannel(messenger, "signal_guilds/feel"))
        // Wi-Fi, mobile data or roaming, for automatic downloads (Connection.kt).
        Connection(app, MethodChannel(messenger, "signal_guilds/connection"))
        // TalkBack on or off (ScreenReader.kt).
        ScreenReader(app, MethodChannel(messenger, "signal_guilds/reader"))
        // Videos and GIFs in the chat and the viewer (Player.kt).
        Player(app, MethodChannel(messenger, "signal_guilds/player"), e.renderer)
        // Files are the window's (MainActivity replaces this handler), but
        // the cache folders are wanted without one: a notification's press
        // can start us windowless, and the demo keeps its data there.
        MethodChannel(messenger, "signal_guilds/files").setMethodCallHandler { call, result ->
            when (call.method) {
                "tempDir" -> result.success(AttachmentProvider.sharedDir(app).path)
                "outgoingDir" -> result.success(AttachmentProvider.outgoingDir(app).path)
                else -> result.notImplemented()
            }
        }
        e.dartExecutor.executeDartEntrypoint(DartExecutor.DartEntrypoint.createDefault())
        engine = e
        return e
    }

    fun attach(activity: MainActivity) {
        hostRef = WeakReference(activity)
    }

    fun detach(activity: MainActivity) {
        if (host === activity) hostRef = null
        if (host == null) setForeground(false)
    }

    fun setForeground(on: Boolean) {
        if (foreground == on) return
        foreground = on
        background?.onForeground()
        // The app's own call screen takes over from the one over the lock screen.
        if (on) CallScreen.appInFront()
    }

    /** Ask for a runtime permission through the window (no window: no). */
    fun ask(context: Context, permission: String, done: (Boolean) -> Unit) {
        if (context.checkSelfPermission(permission) == android.content.pm.PackageManager.PERMISSION_GRANTED) return done(true)
        val h = host ?: return done(false)
        h.askPermission(permission, done)
    }
}
