package org.signalguilds.signal_guilds

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Whom the move believes (MoveTrust.kt), with the certificates this repo
 * pins (the .sha256 files in mobile/app/android) and strangers'. */
class MoveTrustTest {
    /** A pin file as app/build.gradle reads it (tests run in app/). */
    private fun certs(name: String) = File("../$name").readLines().map { it.trim() }.filter { it.isNotEmpty() && !it.startsWith("#") }
    private fun meta(certs: List<String>) = "sha256:" + certs.joinToString(",")

    private val ours = MoveTrust.pins(meta(certs("app-signing-cert.sha256")))
    private val google = certs("play-signing-certs.sha256")
    private val play = MoveTrust.play(meta(google), "sha256:", debuggable = false)
    private val debug = MoveTrust.pins(meta(certs("old-signing-cert.sha256")))
    private val stranger = "0123456789abcdef".repeat(4)
    private val test = "fedcba9876543210".repeat(4)

    // Play Console's names for them.
    private val deployment = "a4b54870bd779290926492235efc5d40eb8009c09f65e68cd4fdaf3c0c7cc47f"
    private val classical = "47084a1fd176533dd50ef9017e601fb9b202e64b8c8dbbba5a24fc361b56163d"
    private val pqc = "464ec398c2523c83c8ad7420552acc67723bc978b8d2b6e49f859dcba2441d1f"

    private fun new(vararg s: String) = MoveTrust.isNew(s.toSet(), ours, play)

    @Test fun `the pins are what they should be`() {
        assertEquals(setOf("5b3e177f71ed32515dcd30af2caaa59200f8965ef696a88c551f8af43b671b7b"), ours)
        assertEquals(setOf(deployment, classical, pqc), play)
        assertEquals(setOf("ad250cdd365fa9020cd57bd7f73986f4c806f33816768339282ca893f386acd3"), debug)
    }

    @Test fun `the new app signed with our key`() = assertTrue(new(ours.single()))

    @Test fun `from Play, as phones before Android 17 see it`() = assertTrue(new(deployment))

    @Test fun `from Play, as Android 17 sees it, and any of Google's together`() {
        // Measured on Android 17: the post-quantum one alone.
        assertTrue(new(pqc))
        assertTrue(new(classical))
        assertTrue(new(classical, pqc))
        assertTrue(new(deployment, classical, pqc))
    }

    @Test fun `one of Google's, or ours, beside a stranger's`() {
        for (s in google + ours) assertFalse(new(s, stranger))
        assertFalse(new(deployment, classical, pqc, stranger))
    }

    @Test fun `ours beside Google's isn't either's way of signing`() {
        assertFalse(new(ours.single(), deployment))
        assertFalse(new(ours.single(), pqc))
    }

    @Test fun `none, a stranger's, the debug key`() {
        assertFalse(MoveTrust.isNew(null, ours, play))
        assertFalse(new())
        assertFalse(new(stranger))
        assertFalse(new(debug.single()))
    }

    @Test fun `with nothing pinned, no one`() {
        assertFalse(MoveTrust.isNew(setOf(stranger), emptySet(), emptySet()))
        assertFalse(MoveTrust.isNew(emptySet(), emptySet(), emptySet()))
        assertFalse(MoveTrust.mayInstall(emptySet(), emptySet()))
        assertFalse(MoveTrust.isOld(emptySet(), emptySet()))
    }

    @Test fun `only our key installs`() {
        assertTrue(MoveTrust.mayInstall(ours, ours))
        for (s in listOf(setOf(deployment), setOf(pqc), play, debug, setOf(stranger), ours + stranger, ours + deployment, emptySet(), null)) assertFalse("$s", MoveTrust.mayInstall(s, ours))
    }

    @Test fun `the old app only with the key it always had`() {
        assertTrue(MoveTrust.isOld(debug, debug))
        for (s in listOf(ours, play, setOf(deployment), setOf(stranger), debug + stranger, emptySet(), null)) assertFalse("$s", MoveTrust.isOld(s, debug))
    }

    @Test fun `the itest's key counts only in a debuggable build`() {
        val line = "sha256:$test"
        assertFalse(MoveTrust.isNew(setOf(test), ours, MoveTrust.play(meta(google), line, debuggable = false)))
        val debuggable = MoveTrust.play(meta(google), line, debuggable = true)
        assertTrue(MoveTrust.isNew(setOf(test), ours, debuggable))
        // ... and never to install, nor beside a stranger's.
        assertFalse(MoveTrust.mayInstall(setOf(test), ours))
        assertFalse(MoveTrust.isNew(setOf(test, stranger), ours, debuggable))
        // None given: the line is there, empty.
        assertEquals(play, MoveTrust.play(meta(google), "sha256:", debuggable = true))
        assertEquals(play, MoveTrust.play(meta(google), null, debuggable = true))
    }

    @Test fun `only src debug's and src profile's manifests name the test key`() {
        val with = File("src").walk().filter { it.name == "AndroidManifest.xml" && it.readText().contains("test_play_signer") }.map { it.parentFile.name }.toSet()
        assertEquals(setOf("debug", "profile"), with)
    }

    @Test fun `a list of pins with anything wrong in it is none`() {
        assertEquals(emptySet<String>(), MoveTrust.pins(null))
        assertEquals(emptySet<String>(), MoveTrust.pins("sha256:"))
        assertEquals(emptySet<String>(), MoveTrust.pins("sha256:$pqc,"))
        assertEquals(emptySet<String>(), MoveTrust.pins("sha256:$pqc,nonsense"))
        assertEquals(emptySet<String>(), MoveTrust.pins(pqc.uppercase()))
        assertEquals(setOf(pqc), MoveTrust.pins("sha256:$pqc"))
    }

    @Test fun `everything goes only to the account it's of`() {
        assertNull(MoveTrust.sameAccount("ACI-1", "ACI-1"))
        assertEquals("account", MoveTrust.sameAccount("ACI-1", "ACI-2"))
        assertEquals("account", MoveTrust.sameAccount("ACI-1", "aci-1"))
        for (theirs in listOf(null, "", " ", "x".repeat(65))) assertEquals("failed", MoveTrust.sameAccount("ACI-1", theirs))
        // Updated and not opened since, it doesn't know its own yet: it's
        // opened, and compares them before it copies (lib/move.dart).
        assertNull(MoveTrust.sameAccount(null, "ACI-2"))
        assertEquals("failed", MoveTrust.sameAccount(null, null))
    }

    @Test fun `room for the copies and the restore`() {
        val mb = 1024L * 1024
        assertEquals(332 * mb, MoveTrust.room(100 * mb, copies = 2))
        assertEquals(232 * mb, MoveTrust.room(100 * mb, copies = 1))
    }
}
