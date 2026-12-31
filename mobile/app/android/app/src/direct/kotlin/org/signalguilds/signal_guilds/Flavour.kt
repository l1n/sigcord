package org.signalguilds.signal_guilds

import android.content.Context
import android.os.Bundle
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * The direct build's own native parts (the APKs testers install and update
 * from the update group): the updater, and the old app's side of the move
 * (Move.kt). Google Play's build has its own Flavour.kt, with neither
 * (src/play; docs/release/google-play.md).
 */
object Flavour {
    var updater: Updater? = null
        private set

    /** With the engine, before Dart starts (Native.engine). */
    fun start(app: Context, messenger: BinaryMessenger) {
        updater = Updater(app, MethodChannel(messenger, "signal_guilds/update"))
    }

    /** The old app has moved, and stopped for good. */
    fun moved(app: Context) = Move.moved(app)

    /** What the new app told the old one (MoveProvider, Moving.kt). */
    fun moveSaid(app: Context, method: String, arg: String?, extras: Bundle?) = Move.said(app, method, arg, extras)
}
