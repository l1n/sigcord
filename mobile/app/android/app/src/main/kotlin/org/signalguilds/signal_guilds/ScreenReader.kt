package org.signalguilds.signal_guilds

import android.content.Context
import android.view.accessibility.AccessibilityManager
import io.flutter.plugin.common.MethodChannel

/**
 * The "signal_guilds/reader" channel (lib/screen_reader.dart, ReaderOn):
 * whether touches explore the screen, as TalkBack makes them. Asked with
 * "now", and said with "on" whenever it changes.
 */
class ScreenReader(context: Context, channel: MethodChannel) {
    private val access = context.getSystemService(AccessibilityManager::class.java)

    init {
        channel.setMethodCallHandler { call, result ->
            if (call.method == "now") result.success(access?.isTouchExplorationEnabled == true) else result.notImplemented()
        }
        access?.addTouchExplorationStateChangeListener { on -> channel.invokeMethod("on", on) }
    }
}
