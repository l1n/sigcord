package org.signalguilds.signal_guilds

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** Whether a sigcord that was updated and not opened since has an account,
 * when the other one asks (Moving.linked): by its files alone. */
class MovingTest {
    @get:Rule val files = TemporaryFolder()

    private fun has(name: String) = File(files.root, name).apply { parentFile!!.mkdirs() }.writeText("made up")

    @Test fun `opened as far as the code to link, never linked`() {
        assertFalse("never opened", Moving.hasData(files.root))
        // Showing the code makes presage's database (guild-presage's link_in
        // opens it first), and SQLite's beside it.
        for (f in listOf("presage.db", "presage.db-wal", "presage.db-shm")) has("signal/$f")
        assertFalse(Moving.hasData(files.root))
        // The folder alone, or a file that says nothing of an account.
        has("signal/guild/device.json")
        assertFalse(Moving.hasData(files.root))
    }

    @Test fun `linked and opened, by any of its data`() {
        has("signal/presage.db")
        for (name in Moving.DATA) {
            has("signal/guild/$name")
            assertTrue(name, Moving.hasData(files.root))
            File(files.root, "signal/guild/$name").delete()
        }
        assertFalse(Moving.hasData(files.root))
    }

    @Test fun `the same files core goes by before it lets a backup in`() {
        val rust = File("../../../../crates/guild-core-signal/src/linking/restore.rs").readText()
        val list = Regex("pub const DATA: \\[&str; \\d+] = \\[([^\\]]*)]").find(rust)?.groupValues?.get(1) ?: error("no DATA")
        assertEquals(Regex("\"([^\"]+)\"").findAll(list).map { it.groupValues[1] }.toList(), Moving.DATA)
    }
}
