package org.signalguilds.signal_guilds

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/connection" channel (lib/downloads.dart): what the
 * phone is on, "wifi", "mobile" or "roaming", as core's automatic downloads
 * go by it (docs/design/storage-and-downloads.md). Asked with "now", and
 * said with "on" whenever it changes; nothing while there's no connection,
 * when nothing downloads anyway. Told apart as Signal does: Wi-Fi is Wi-Fi,
 * metered or not, and a cable is as good. A VPN has what's under it.
 */
class Connection(context: Context, private val channel: MethodChannel) {
    private val main = Handler(Looper.getMainLooper())
    private val networks = context.getSystemService(ConnectivityManager::class.java)
    private var said: String? = null

    init {
        channel.setMethodCallHandler { call, result ->
            if (call.method == "now") {
                said = of(networks?.getNetworkCapabilities(networks.activeNetwork))
                result.success(said)
            } else {
                result.notImplemented()
            }
        }
        try {
            networks?.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, can: NetworkCapabilities) {
                    main.post { say(of(can)) }
                }
            })
        } catch (e: RuntimeException) {
            // Too many callbacks, or refused: what "now" said stands.
            DebugLog.w("SGConnection", "can't watch the connection: $e")
        }
    }

    private fun say(on: String?) {
        if (on == null || on == said) return
        said = on
        channel.invokeMethod("on", on)
    }

    companion object {
        fun of(c: NetworkCapabilities?): String? = when {
            c == null -> null
            c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "wifi"
            !c.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING) -> "roaming"
            else -> "mobile"
        }
    }
}
