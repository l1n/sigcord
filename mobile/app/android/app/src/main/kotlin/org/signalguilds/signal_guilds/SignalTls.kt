package org.signalguilds.signal_guilds

import android.content.Context
import java.net.URL
import java.security.KeyStore
import java.security.cert.Certificate
import java.security.cert.CertificateFactory
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.TrustManager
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

    /** The root in use, and its successors (crates/guild-calls/certs/README.md). */
    private val ROOTS = listOf("signal-root-ca-2022-01-26.pem", "signal-root-ca-2026-06-16.pem", "signal-root-ca-2026-12-04.pem")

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
        val roots = mutableMapOf<String, Certificate>()
        for (name in ROOTS) {
            // A root this Android can't use (the newer ones are Ed25519 and
            // ML-DSA) mustn't cost us the others: each is tried alone first.
            try {
                val root = context.assets.open(name).use { x509.generateCertificate(it) }
                checkNotNull(root.publicKey)
                trusting(mapOf(name to root))
                roots[name] = root
            } catch (e: Exception) {
                DebugLog.w(TAG, "Signal root $name unusable here: $e")
            }
        }
        check(roots.isNotEmpty()) { "none of Signal's roots loaded" }
        return SSLContext.getInstance("TLS").apply { init(null, trusting(roots), null) }.socketFactory
    }

    private fun trusting(roots: Map<String, Certificate>): Array<TrustManager> {
        val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null, null) }
        for ((name, root) in roots) store.setCertificateEntry(name, root)
        return TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }.trustManagers
    }

    /**
     * Debug builds (`am start --es sg_check sfu-tls`): one unauthenticated GET
     * to Signal's SFU the way calls connect, its status in the log. Any HTTP
     * status means the handshake against Signal's roots worked. With
     * `--es sg_at https://10.0.2.2:<port>/` it asks a server on the computer
     * instead, which can read what this Android offers.
     */
    fun selfCheck(context: Context, at: String?) {
        val app = context.applicationContext
        val url = URL(at ?: "https://sfu.voip.signal.org/")
        Thread {
            val result = try {
                val c = url.openConnection() as HttpsURLConnection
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
            DebugLog.i(TAG, "${url.host} check: $result")
        }.start()
    }
}
