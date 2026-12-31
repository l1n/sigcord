package org.signalguilds.signal_guilds

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File

/**
 * Linking, the parts only the phone can do ("signal_guilds/linking", see
 * lib/link_native.dart; docs/design/linking.md): whether Signal's app is
 * here, opening it at its linked devices, and sharing the code. Staying up
 * while a code is out is Background.kt's ("linking").
 */
class Linking(private val activity: MainActivity, channel: MethodChannel) : MethodChannel.MethodCallHandler {
    init {
        channel.setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "signal" -> result.success(SIGNALS.any(::isHere))
            // Named, so that no other app can take the link.
            "open" -> {
                val url = Uri.parse(call.argument<String>("url") ?: "")
                val view = Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE)
                result.success(url.scheme == "sgnl" && toSignal(view))
            }
            // To Signal's own share screen, where Note to Self is one search
            // away (`signal`), or to any app.
            "share" -> {
                val text = call.argument<String>("text")
                val picture = call.argument<String>("picture")?.let { AttachmentProvider.uriFor(activity, File(it)) }
                if (text == null && picture == null) return result.success(false)
                val send = Intent(Intent.ACTION_SEND).setType(if (picture != null) "image/png" else "text/plain")
                text?.let { send.putExtra(Intent.EXTRA_TEXT, it) }
                picture?.let {
                    send.putExtra(Intent.EXTRA_STREAM, it).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    send.clipData = ClipData.newRawUri("code.png", it)
                }
                if (call.argument<Boolean>("signal") == true) return result.success(toSignal(send))
                activity.startActivity(AppLock.apart(Intent.createChooser(send, null)))
                result.success(true)
            }
            else -> result.notImplemented()
        }
    }

    private fun isHere(name: String) = activity.packageManager.getLaunchIntentForPackage(name) != null

    /** Signal, or Molly if that's what's here. */
    private fun toSignal(i: Intent): Boolean = SIGNALS.any { name ->
        try {
            activity.startActivity(AppLock.apart(Intent(i).setPackage(name)))
            true
        } catch (e: ActivityNotFoundException) {
            false
        }
    }

    private companion object {
        val SIGNALS = listOf("org.thoughtcrime.securesms", "im.molly.app")
    }
}
