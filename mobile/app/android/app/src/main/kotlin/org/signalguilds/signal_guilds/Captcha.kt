package org.signalguilds.signal_guilds

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.graphics.Color
import android.graphics.Typeface
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/captcha" channel (lib/captcha.dart; DESIGN.md, Spam
 * checks): Signal's captcha page in a web view of our own, full screen, as
 * Signal-Android's RecaptchaProofActivity shows it. The page's last step
 * opens `signalcaptcha://<answer>`; the web view catches that rather than
 * follow it, so no other app (Signal itself) gets the answer, and hands
 * the link back to Dart. Closing it answers null. The demo passes a page of
 * its own (`html`), never Signal's URL.
 */
object Captcha {
    private const val SCHEME = "signalcaptcha:"

    fun register(activity: Activity, messenger: BinaryMessenger) {
        MethodChannel(messenger, "signal_guilds/captcha").setMethodCallHandler { call, result ->
            when (call.method) {
                "open" -> open(activity, call.argument<String>("url"), call.argument<String>("html"), result)
                else -> result.notImplemented()
            }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun open(activity: Activity, url: String?, html: String?, result: MethodChannel.Result) {
        if (url.isNullOrEmpty() && html.isNullOrEmpty()) {
            result.error("no_page", "no page to show", null)
            return
        }
        val dp = { n: Int -> TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, n.toFloat(), activity.resources.displayMetrics).toInt() }
        val dialog = Dialog(activity, android.R.style.Theme_DeviceDefault_NoActionBar)
        val web = WebView(activity)
        var answered = false
        val finish = { link: String? ->
            if (!answered) {
                answered = true
                result.success(link)
            }
        }
        // The captcha needs scripts and storage, nothing else.
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.settings.allowFileAccess = false
        web.settings.allowContentAccess = false
        web.clearCache(true)
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val u = request.url.toString()
                if (u.startsWith(SCHEME, ignoreCase = true)) {
                    finish(u)
                    dialog.dismiss()
                    return true
                }
                // Web pages load here; other links (another app's) go nowhere.
                return !(u.startsWith("https://") || u.startsWith("http://"))
            }
        }

        val title = TextView(activity).apply {
            text = "Verify you’re human"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.DEFAULT_BOLD
        }
        val cancel = Button(activity).apply {
            text = "Cancel"
            isAllCaps = false
            setTextColor(Color.WHITE)
            setBackgroundColor(Color.TRANSPARENT)
            setOnClickListener { dialog.dismiss() }
        }
        val bar = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.rgb(0x17, 0x18, 0x1C))
            setPadding(dp(16), dp(8), dp(4), dp(8))
            addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(cancel)
        }
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.rgb(0x17, 0x18, 0x1C))
            fitsSystemWindows = true
            addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(web, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        dialog.setContentView(root)
        // Back, Cancel, or the answer: either way the page goes.
        dialog.setOnDismissListener {
            finish(null)
            web.destroy()
        }
        if (!html.isNullOrEmpty()) web.loadDataWithBaseURL(null, html, "text/html", "utf-8", null) else web.loadUrl(url!!)
        AppLock.dialog(dialog)
        dialog.show()
        dialog.window?.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    }
}
