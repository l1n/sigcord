package org.signalguilds.signal_guilds

import java.io.File
import java.io.IOException
import java.io.InputStream

/**
 * The copy of everything the old app handed over (MoveIn.kt), until it's
 * restored or set aside. The copy is a file in [dir], encrypted; its recovery
 * key is only ever in memory. If this app ends first the key goes with it, so
 * what's left of the copy is deleted, and the person is asked again: the old
 * app still has everything, and makes another.
 */
class MoveBox(private val dir: File) {
    /** [early]: it came before this app was linked, so what came for the
     * account in between isn't in it. [theme] and [lock] (App lock was on)
     * are the old app's own. */
    class Held(val backup: File, val key: String, val me: String, val demo: Boolean, val early: Boolean, val theme: String?, val lock: Boolean)

    class NoRoom(val need: Long) : Exception("needs $need bytes free")

    @Volatile private var held: Held? = null

    /** The one that's waiting, if any. */
    @Synchronized fun here(): Held? {
        held?.takeIf { it.backup.isFile }?.let { return it }
        clear()
        return null
    }

    /** Copies one in, from [open], [size] bytes long (0: not known). The one
     * before it goes once this one can be read. */
    @Synchronized fun take(size: Long, key: String, me: String, demo: Boolean, early: Boolean, theme: String? = null, lock: Boolean = false, open: () -> InputStream): Held {
        require(key.isNotBlank() && key.length <= 200 && me.isNotBlank() && me.length <= 64) { "no key or account" }
        val need = MoveTrust.room(size, copies = 1)
        val part = File(dir, "backup.sgbackup.part")
        open().use { i ->
            clear()
            dir.mkdirs()
            if (dir.usableSpace < need) throw NoRoom(need)
            try {
                part.outputStream().use { i.copyTo(it) }
            } catch (e: IOException) {
                throw if (dir.usableSpace < 1024 * 1024) NoRoom(need) else e
            }
        }
        check(size <= 0 || part.length() == size) { "${part.length()} of $size bytes came" }
        val whole = File(dir, "backup.sgbackup")
        check(part.renameTo(whole)) { "couldn't keep it" }
        return Held(whole, key, me, demo, early, theme, lock).also { held = it }
    }

    @Synchronized fun clear() {
        held = null
        dir.deleteRecursively()
    }
}
