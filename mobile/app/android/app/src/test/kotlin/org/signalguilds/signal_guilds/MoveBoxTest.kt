package org.signalguilds.signal_guilds

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream

/** The old app's copy, as the new one keeps it (MoveBox): its key is never in
 * a file, and an app that ended has neither. */
class MoveBoxTest {
    @get:Rule val app = TemporaryFolder()
    private val dir get() = File(app.root, "files/move-in")
    private val key = "ABCDE-FGHJK-MNPQR-STVWX"
    private val copy = ByteArray(300_000) { (it % 251).toByte() }

    private fun files() = app.root.walk().filter { it.isFile }.toList()
    private fun noKey(at: String) = files().forEach { f ->
        val s = String(f.readBytes(), Charsets.ISO_8859_1)
        for (k in listOf(key, key.replace("-", ""), key.substring(0, 11))) assertFalse("$at: ${f.name}", s.contains(k) || f.path.contains(k))
    }

    private fun take(b: MoveBox, data: ByteArray = copy, size: Long = data.size.toLong(), k: String = key, me: String = "ACI", open: () -> InputStream = { ByteArrayInputStream(data) }) =
        b.take(size, k, me, demo = false, early = false, open = open)

    @Test fun `no file has the key, at any stage`() {
        val b = MoveBox(dir)
        var during = 0
        // While it's opened, at every piece of it, and as it's closed.
        take(b) {
            noKey("opening")
            object : ByteArrayInputStream(copy) {
                override fun read(to: ByteArray, at: Int, n: Int): Int {
                    during += files().size
                    noKey("copying")
                    return super.read(to, at, minOf(n, 8192))
                }

                override fun close() = noKey("closing")
            }
        }
        assertTrue("looked while it was being written", during > 30)
        noKey("here")
        assertEquals(key, b.here()!!.key)
        assertArrayEquals(copy, b.here()!!.backup.readBytes())
        // Another one, while that waits.
        take(b)
        noKey("again")
        b.clear()
        noKey("done with")
        assertEquals(emptyList<File>(), files())
    }

    @Test fun `an app that ends has neither the copy nor the key at its next start`() {
        take(MoveBox(dir))
        assertEquals(1, files().size)
        val next = MoveBox(dir)
        assertNull(next.here())
        assertFalse("the copy went with it", dir.exists())
        // Half-way in, too; and what a build before this one left, key and all.
        dir.mkdirs()
        File(dir, "backup.sgbackup.part").writeBytes(copy)
        File(dir, "move.json").writeText("{\"key\":\"$key\"}")
        assertNull(next.here())
        assertFalse(dir.exists())
    }

    @Test fun `it breaks off, or isn't all there, or has no key or account - nothing is kept`() {
        val b = MoveBox(dir)
        fun fails(what: String, f: () -> Unit) {
            try { f() } catch (e: Exception) { assertNull(what, b.here()); assertEquals(what, emptyList<File>(), files()); return }
            throw AssertionError("$what: taken")
        }
        fails("breaks off") {
            take(b) { object : InputStream() { private var n = 0; override fun read(): Int = if (n++ < 9000) 1 else throw IOException("gone") } }
        }
        fails("short") { take(b, size = copy.size + 1L) }
        fails("no key") { take(b, k = " ") }
        fails("no account") { take(b, me = "") }
        fails("no room") { take(b, size = Long.MAX_VALUE / 4) }
    }

    @Test fun `one that can't be opened leaves the one before it`() {
        val b = MoveBox(dir)
        take(b)
        try { take(b) { throw IOException("no such file") } } catch (e: IOException) { }
        assertNotNull(b.here())
        assertArrayEquals(copy, b.here()!!.backup.readBytes())
    }

    /** What sends it: the key goes in the intent, to the one app, and Move.kt
     * and MoveIn.kt put it nowhere else. */
    @Test fun `neither side's code writes the key`() {
        val src = File("src").walk().filter { it.isFile && it.extension == "kt" && !it.path.contains("/test/") }
        val uses = src.flatMap { f -> f.readLines().filter { it.contains("EXTRA_KEY") }.map { "${f.name}: ${it.trim()}" } }.toSet()
        assertEquals(
            setOf(
                "Moving.kt: const val EXTRA_KEY = \"sg_move_key\"",
                "Move.kt: .putExtra(Moving.EXTRA_KEY, key)",
                "MoveIn.kt: key = intent.getStringExtra(Moving.EXTRA_KEY) ?: \"\",",
                "MoveIn.kt: intent.removeExtra(Moving.EXTRA_KEY)",
            ),
            uses,
        )
        assertFalse(src.any { it.readText().contains("move.json") })
    }
}
