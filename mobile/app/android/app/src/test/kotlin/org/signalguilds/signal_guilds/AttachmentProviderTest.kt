package org.signalguilds.signal_guilds

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** What other apps may be handed: attachments, and the backups made here,
 * which nobody could get off the phone. Nothing else of the account's. */
class AttachmentProviderTest {
    @get:Rule val app = TemporaryFolder()
    private val shared get() = File(app.root, "cache/shared")
    private val made get() = File(app.root, "files/backups")

    private fun put(path: String) = File(app.root, path).apply { parentFile!!.mkdirs(); writeText(path) }
    private fun name(f: File) = AttachmentProvider.named(shared, made, f)
    private fun file(vararg name: String) = AttachmentProvider.file(shared, made, name.toList())

    @Before fun folders() {
        shared.mkdirs()
        made.mkdirs()
    }

    @Test fun attachmentsAndBackupsGoOutAndComeBackAsTheSameFile() {
        for (path in listOf("cache/shared/owl.png", "cache/shared/a1/owl.png", "files/backups/sigcord-2026-12-31-0848.sgbackup")) {
            val f = put(path)
            assertEquals(path, f.canonicalFile, AttachmentProvider.file(shared, made, name(f)!!))
        }
    }

    @Test fun nothingElseDoes() {
        for (path in listOf("files/presage.db", "files/guild/messages.redb", "files/backups/half.part", "files/backups/in/deep.sgbackup", "files/other.sgbackup", "cache/outgoing/x.png")) {
            assertNull(path, name(put(path)))
        }
        assertNull(name(File(made, "../presage.db")))
        assertNull(file(":backups", "..", "presage.db"))
        assertNull(file(":backups", "../presage.db"))
        assertNull(file("..", "outgoing", "x.png"))
        assertNull(file(":backups"))
        assertNull(file())
        assertNull(file(":backups", "none.sgbackup"))
    }
}
