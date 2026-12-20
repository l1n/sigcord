package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.VideoView
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/view_once" channel (see lib/view_once.dart; DESIGN.md,
 * View-once media): keep a view-once photo private while it shows, and
 * play a view-once video, once.
 *
 * "secure" {on}: FLAG_SECURE on the app's window while the photo shows,
 * so it can't be screenshotted or recorded, nor shown in Recents.
 * "playVideo" {path}: [ViewOnceActivity] plays the file (the core's, in our
 * private data) once, full screen, under FLAG_SECURE; it answers when the
 * player closes, and Dart then has the core delete the file.
 */
object ViewOnce {
    private var playing: MethodChannel.Result? = null

    fun register(activity: Activity, messenger: BinaryMessenger) {
        MethodChannel(messenger, "signal_guilds/view_once").setMethodCallHandler { call, result ->
            when (call.method) {
                "secure" -> {
                    if (call.argument<Boolean>("on") == true) {
                        activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    } else {
                        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    }
                    // Android has no "being captured" to watch: it's blocked.
                    result.success(false)
                }
                "playVideo" -> {
                    val path = call.argument<String>("path")
                    if (path == null) {
                        result.error("no_path", "no video to play", null)
                        return@setMethodCallHandler
                    }
                    playing?.success(null)
                    playing = result
                    activity.startActivity(Intent(activity, ViewOnceActivity::class.java).putExtra(ViewOnceActivity.EXTRA_PATH, path))
                }
                else -> result.notImplemented()
            }
        }
    }

    fun closed() {
        playing?.success(null)
        playing = null
    }
}

/**
 * A view-once video, played once over everything, with nothing but a close
 * button: no controls, no save or share. It ends when the video does, on
 * Back or ✕, or when the app goes out of view (as Signal's viewer does).
 */
class ViewOnceActivity : Activity() {
    companion object {
        const val EXTRA_PATH = "path"
    }

    private var video: VideoView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE or WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val path = intent.getStringExtra(EXTRA_PATH)
        // Recreated after the process died: the file is gone, so is the view.
        if (path == null || savedInstanceState != null) {
            finish()
            return
        }
        val root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }
        val v = VideoView(this)
        root.addView(v, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
        val close = ImageButton(this).apply {
            setImageResource(android.R.drawable.ic_menu_close_clear_cancel)
            setBackgroundColor(Color.TRANSPARENT)
            contentDescription = "Close"
            setOnClickListener { finish() }
        }
        val pad = (16 * resources.displayMetrics.density).toInt()
        root.addView(close, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.END).apply { setMargins(pad, pad * 2, pad, pad) })
        // Edge to edge (Android 15 on, for apps targeting 35+): this window
        // spans the system bars and the camera cutout, so ✕ is kept clear of
        // them (and of a navigation bar at the side, in landscape).
        root.setOnApplyWindowInsetsListener { view, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            } else {
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            }
            insets
        }
        root.contentDescription = "View-once video"
        root.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        setContentView(root)
        v.setOnPreparedListener { it.isLooping = false; v.start() }
        v.setOnCompletionListener { finish() }
        v.setOnErrorListener { _, _, _ -> finish(); true }
        v.setVideoPath(path)
        video = v
    }

    override fun onStop() {
        super.onStop()
        finish()
    }

    override fun onDestroy() {
        video?.stopPlayback()
        video = null
        ViewOnce.closed()
        super.onDestroy()
    }
}
