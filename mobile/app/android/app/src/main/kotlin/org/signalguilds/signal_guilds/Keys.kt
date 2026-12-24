package org.signalguilds.signal_guilds

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.UserNotAuthenticatedException
import java.security.KeyStore
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Wraps the key to the account's encrypted files with one Android Keystore
 * holds (docs/design/encryption-at-rest.md): made in the phone's secure
 * hardware, never out of it, in no backup, and gone with the app. Called
 * from Rust (guild-keystore's android.rs), which keeps the wrapped key and
 * reads the first byte of each answer: how it went. It decides nothing.
 */
object Keys {
    private const val STORE = "AndroidKeyStore"
    private const val ALIAS = "sigcord messages"
    private const val OK: Byte = 0
    private const val LOCKED: Byte = 1
    private const val MISSING: Byte = 2
    private const val FAILED: Byte = 3
    private const val IV = 12

    @JvmStatic private external fun nativeInit()

    fun init() {
        try {
            // The same library Dart opens; loading it twice shares it.
            System.loadLibrary("guild_ffi")
            nativeInit()
        } catch (e: Throwable) {
            DebugLog.w("sigcord", "no key store for Rust: $e")
        }
    }

    private fun key(): SecretKey? = KeyStore.getInstance(STORE).apply { load(null) }.getKey(ALIAS, null) as SecretKey?

    private fun make(): SecretKey = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
        init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        generateKey()
    }

    private inline fun answer(work: () -> ByteArray): ByteArray = try {
        byteArrayOf(OK) + work()
    } catch (e: Gone) {
        byteArrayOf(MISSING)
    } catch (e: AEADBadTagException) {
        // Wrapped by another key of this name: another phone's, or an
        // earlier install's.
        byteArrayOf(MISSING)
    } catch (e: UserNotAuthenticatedException) {
        byteArrayOf(LOCKED)
    } catch (e: Exception) {
        byteArrayOf(FAILED) + e.toString().take(300).toByteArray()
    }

    private class Gone : Exception()

    @JvmStatic fun wrap(secret: ByteArray): ByteArray = answer {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key() ?: make())
        c.iv + c.doFinal(secret)
    }

    @JvmStatic fun unwrap(wrapped: ByteArray): ByteArray = answer {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        if (wrapped.size <= IV) throw Gone()
        c.init(Cipher.DECRYPT_MODE, key() ?: throw Gone(), GCMParameterSpec(128, wrapped, 0, IV))
        c.doFinal(wrapped, IV, wrapped.size - IV)
    }
}
