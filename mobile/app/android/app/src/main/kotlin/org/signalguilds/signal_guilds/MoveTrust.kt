package org.signalguilds.signal_guilds

/**
 * Whom each side of the move believes, by the SHA-256 of the certificates a
 * package is signed with *now* (never one it was signed with before). Only
 * the deciding, with no Android in it (src/test); Moving.kt asks Android.
 *
 * The new package, com.noblejury.sigcord, is sigcord's when all its current
 * signers are pinned, and they're either exactly our own key (the APKs we
 * post) or all Google's (Play's installs). Google signs those with a hybrid
 * (APK Signature Scheme v3.2): Android 17 and later see its post-quantum
 * certificate as the one signer, the classical ones as the package's past;
 * phones before that skip that block and see the deployment certificate
 * (docs/release/google-play.md, Signing). So any of Google's three will do,
 * alone or together, and one of Google's beside anyone else's won't.
 */
object MoveTrust {
    private val HEX = Regex("[0-9a-f]{64}")

    /** A manifest's list of pins, "sha256:…,…": none if any of it is wrong. */
    fun pins(meta: String?): Set<String> {
        val all = meta?.removePrefix("sha256:")?.split(",") ?: return emptySet()
        return if (all.all { HEX.matches(it) }) all.toSet() else emptySet()
    }

    /** Google's keys as this build counts them: [test], the itest's
     * stand-in, only in a [debuggable] build (a release build has no such
     * line in its manifest either: src/debug, src/profile). */
    fun play(pinned: String?, test: String?, debuggable: Boolean): Set<String> =
        pins(pinned) + if (debuggable) pins(test) else emptySet()

    /** Whether the new package's [signers] are sigcord's: [ours], or Google
     * [play]'s. */
    fun isNew(signers: Set<String>?, ours: Set<String>, play: Set<String>): Boolean =
        !signers.isNullOrEmpty() && ((ours.size == 1 && signers == ours) || play.containsAll(signers))

    /** Whether a file is the new app we may install: our key and no other.
     * Google's only counts for what Play has installed. */
    fun mayInstall(signers: Set<String>?, ours: Set<String>): Boolean = ours.size == 1 && signers == ours

    /** Whether the old package's [signers] are the one it always had. */
    fun isOld(signers: Set<String>?, old: Set<String>): Boolean = old.size == 1 && signers == old

    /** Whether the old app may hand everything to a new one linked to
     * [theirs]: only the account it has itself, [ours]. Null, or why not.
     * [ours] unknown (updated and not opened since): the old app, once open,
     * compares them itself before it copies anything (lib/move.dart). */
    fun sameAccount(ours: String?, theirs: String?): String? = when {
        theirs.isNullOrBlank() || theirs.length > 64 -> "failed"
        ours != null && ours != theirs -> "account"
        else -> null
    }

    /** Free space a backup of [size] needs: [copies] of it still to be
     * made, as much again to restore it, and a little to run in. */
    fun room(size: Long, copies: Int): Long = size * (copies + 1) + 32L * 1024 * 1024
}
