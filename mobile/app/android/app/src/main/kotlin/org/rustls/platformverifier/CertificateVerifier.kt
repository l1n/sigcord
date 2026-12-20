package org.rustls.platformverifier

import android.content.Context
import android.net.http.X509TrustManagerExtensions
import java.io.ByteArrayInputStream
import java.security.KeyStore
import java.security.cert.CertificateException
import java.security.cert.CertificateExpiredException
import java.security.cert.CertificateFactory
import java.security.cert.CertificateNotYetValidException
import java.security.cert.X509Certificate
import java.util.Date
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager

/**
 * The Android half of the Rust crate rustls-platform-verifier (0.7), which
 * reqwest uses to check HTTPS certificates: the crate calls
 * [CertificateVerifier.verifyCertificateChain] over JNI, by these exact
 * names, and reads [VerificationResult.code] and [VerificationResult.message]
 * back. Written here instead of taking the crate's prebuilt AAR (a Maven
 * repository on GitHub, found by a Gradle script that parses Cargo.lock).
 * Android's own trust manager decides, with the hostname, as for any app's
 * HTTPS: the system's and user-added CAs, and the app's network security
 * config. Revocation isn't checked, as Android's own HTTPS doesn't by
 * default. Kept from R8 by proguard-rules.pro.
 */
class VerificationResult(@JvmField val code: Int, @JvmField val message: String?)

object CertificateVerifier {
    // The codes the crate's Rust side expects.
    private const val OK = 0
    private const val UNAVAILABLE = 1
    private const val EXPIRED = 2
    private const val UNKNOWN_CERT = 3
    private const val INVALID_ENCODING = 5
    private const val INVALID_EXTENSION = 6

    private val trust: X509TrustManagerExtensions? by lazy {
        val f = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
        f.init(null as KeyStore?)
        f.trustManagers.filterIsInstance<X509TrustManager>().firstOrNull()?.let { X509TrustManagerExtensions(it) }
    }

    @JvmStatic
    fun verifyCertificateChain(
        @Suppress("UNUSED_PARAMETER") context: Context,
        serverName: String,
        authType: String,
        allowedEkus: Array<String>,
        @Suppress("UNUSED_PARAMETER") ocspResponse: ByteArray?,
        now: Long,
        chain: Array<ByteArray>,
    ): VerificationResult {
        val certs = try {
            val f = CertificateFactory.getInstance("X.509")
            chain.map { f.generateCertificate(ByteArrayInputStream(it)) as X509Certificate }
        } catch (e: Exception) {
            return VerificationResult(INVALID_ENCODING, e.toString())
        }
        if (certs.isEmpty()) return VerificationResult(INVALID_ENCODING, "no certificates")
        val leaf = certs[0]
        try {
            leaf.checkValidity(Date(now))
        } catch (e: CertificateExpiredException) {
            return VerificationResult(EXPIRED, e.toString())
        } catch (e: CertificateNotYetValidException) {
            return VerificationResult(EXPIRED, e.toString())
        }
        // A leaf limited to other uses (code signing, say) isn't a server's.
        val ekus = try {
            leaf.extendedKeyUsage
        } catch (e: CertificateException) {
            return VerificationResult(INVALID_ENCODING, e.toString())
        }
        if (ekus != null && ekus.none { it in allowedEkus }) {
            return VerificationResult(INVALID_EXTENSION, "not a server certificate")
        }
        val tm = trust ?: return VerificationResult(UNAVAILABLE, "no system trust manager")
        return try {
            tm.checkServerTrusted(certs.toTypedArray(), authType, serverName)
            VerificationResult(OK, null)
        } catch (e: CertificateException) {
            VerificationResult(UNKNOWN_CERT, e.toString())
        }
    }
}
