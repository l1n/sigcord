package org.signalguilds.signal_guilds

import android.content.Context
import android.os.Bundle
import io.flutter.plugin.common.BinaryMessenger

/**
 * Google Play's build: Play updates the app, and its policy forbids an app
 * updating itself any other way, so there's no updater here (no
 * "signal_guilds/update" channel: lib/updates.dart then does nothing, as
 * on iOS) and no REQUEST_INSTALL_PACKAGES. The direct build's Flavour.kt
 * has it (src/direct; docs/release/google-play.md). It's never the old
 * package, so of the move it has only the new app's side (MoveIn.kt).
 */
object Flavour {
    /** With the engine, before Dart starts (Native.engine). */
    fun start(app: Context, messenger: BinaryMessenger) {}

    /** The old app's alone (src/direct/Move.kt). */
    fun moved(app: Context) = false
    fun moveSaid(app: Context, method: String, arg: String?, extras: Bundle?): Bundle? = null
}
