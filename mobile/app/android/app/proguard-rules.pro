# Called only from Rust, over JNI, by name (see CertificateVerifier.kt,
# Tls.kt, Keys.kt and BackupFolder.kt): R8 can't see that, and would drop or rename them.
-keep class org.rustls.platformverifier.** { *; }
-keep class org.signalguilds.signal_guilds.Tls { *; }
-keep class org.signalguilds.signal_guilds.Keys { *; }
-keep class org.signalguilds.signal_guilds.BackupFolder { *; }

# Not in RingRTC's libwebrtc.jar, like the JniZeroJni its own rules skip:
# the old R8 under AGP 7 only warned about it, newer ones fail the build.
-dontwarn org.jni_zero.CommonApisJni
