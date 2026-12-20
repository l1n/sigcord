package org.signalguilds.signal_guilds

import android.content.Context
import java.net.URL
import java.security.KeyStore
import java.security.cert.CertificateFactory
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.TrustManagerFactory

/**
 * Signal's call server (SFU) has a certificate from Signal's own root, which
 * no public trust store has, so calls' requests to Signal's hosts trust
 * exactly Signal's roots, as Signal's apps do (docs/design/calls.md, Signal's
 * roots). Other hosts keep the system's trust. The roots are assets from
 * crates/guild-calls/certs/signal (build.gradle).
 */
object SignalTls {
    private const val TAG = "SignalTls"

    /** The root in use, and its successor (crates/guild-calls/certs/README.md). */
    private val ROOTS = listOf("signal-root-ca-2022-01-26.pem", "signal-root-ca-2026-06-16.pem")

    @Volatile private var factory: SSLSocketFactory? = null

    /** Whether [host] is one of Signal's (`*.signal.org`). */
    fun isSignalHost(host: String?): Boolean = host != null && host.trimEnd('.').lowercase().endsWith(".signal.org")

    /** [c], if it's to one of Signal's hosts, trusts only Signal's roots. Its hostname check stays. */
    fun pin(context: Context, c: HttpsURLConnection) {
        if (isSignalHost(c.url.host)) c.sslSocketFactory = socketFactory(context)
    }

    private fun socketFactory(context: Context): SSLSocketFactory =
        factory ?: synchronized(this) { factory ?: build(context).also { factory = it } }

    private fun build(context: Context): SSLSocketFactory {
        val x509 = CertificateFactory.getInstance("X.509")
        val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null, null) }
        for (name in ROOTS) {
            // A root this Android can't read (the newer one is Ed25519) mustn't
            // cost us the other.
            try {
                context.assets.open(name).use { store.setCertificateEntry(name, x509.generateCertificate(it)) }
            } catch (e: Exception) {
                DebugLog.w(TAG, "Signal root $name unusable here: $e")
            }
        }
        check(store.size() > 0) { "none of Signal's roots loaded" }
        val trust = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }
        return SSLContext.getInstance("TLS").apply { init(null, trust.trustManagers, null) }.socketFactory
    }

    /**
     * Debug builds (`am start --es sg_check sfu-tls`): one unauthenticated GET
     * to Signal's SFU the way calls connect, its status in the log. Any HTTP
     * status means the handshake against Signal's roots worked.
     */
    fun selfCheck(context: Context) {
        val app = context.applicationContext
        Thread {
            val result = try {
                val c = URL("https://sfu.voip.signal.org/").openConnection() as HttpsURLConnection
                try {
                    pin(app, c)
                    c.connectTimeout = 15_000
                    c.readTimeout = 15_000
                    "HTTP ${c.responseCode}"
                } finally {
                    c.disconnect()
                }
            } catch (e: Exception) {
                "failed: $e"
            }
            DebugLog.i(TAG, "sfu.voip.signal.org check: $result")
        }.start()
    }
}
