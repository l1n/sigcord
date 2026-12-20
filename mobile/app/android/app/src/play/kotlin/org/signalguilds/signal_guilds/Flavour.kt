package org.signalguilds.signal_guilds

import android.content.Context
import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger

/**
 * Google Play's build: Play updates the app, and its policy forbids an app
 * updating itself any other way, so there's no updater here (no
 * "signal_guilds/update" channel: lib/updates.dart then does nothing, as
 * on iOS) and no REQUEST_INSTALL_PACKAGES. The direct build's Flavour.kt
 * has it (src/direct; docs/release/google-play.md).
 */
object Flavour {
    /** With the engine, before Dart starts (Native.engine). */
    fun start(app: Context, messenger: BinaryMessenger) {}

    /** MainActivity's onNewIntent: nothing here (the move is the direct
     * build's, src/direct/Move.kt). */
    fun newIntent(intent: Intent) {}
}
