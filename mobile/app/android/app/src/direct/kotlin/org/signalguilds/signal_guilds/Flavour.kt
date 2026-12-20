package org.signalguilds.signal_guilds

import android.content.Context
import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * The direct build's own native parts (the APKs testers install and update
 * from the update group): the updater. Google Play's build has its own
 * Flavour.kt, with none (src/play; docs/release/google-play.md).
 */
object Flavour {
    var updater: Updater? = null
        private set

    /** With the engine, before Dart starts (Native.engine). */
    fun start(app: Context, messenger: BinaryMessenger) {
        updater = Updater(app, MethodChannel(messenger, "signal_guilds/update"))
    }

    /** MainActivity's onNewIntent: the move's handover (Move.kt). */
    fun newIntent(intent: Intent) {
        updater?.newIntent(intent)
    }
}
