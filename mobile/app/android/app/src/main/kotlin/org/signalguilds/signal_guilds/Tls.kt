package org.signalguilds.signal_guilds

import android.content.Context

/**
 * HTTPS made in Rust (presage's link previews) checks certificates with
 * Android's trust store: rustls-platform-verifier calls our
 * CertificateVerifier over JNI, and needs the app's context first. Without
 * it, it panics, and a message with a link fails to send. Once per process,
 * before Dart starts (Native.engine).
 */
object Tls {
    private var done = false

    @JvmStatic private external fun initVerifier(context: Context)

    fun init(context: Context) {
        if (done) return
        done = true
        try {
            // The same library Dart opens; loading it twice shares it.
            System.loadLibrary("guild_ffi")
            initVerifier(context.applicationContext)
        } catch (e: Throwable) {
            // A demo-only build has no Signal (and no verifier) in it.
            DebugLog.w("signal-guilds", "no certificate verifier for Rust: $e")
        }
    }
}
