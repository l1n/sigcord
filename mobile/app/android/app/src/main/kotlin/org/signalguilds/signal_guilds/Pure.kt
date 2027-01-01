package org.signalguilds.signal_guilds

import org.json.JSONObject

/**
 * Core's pure helpers for Kotlin (guild-ffi's sg_pure; lib/pure.dart is
 * Dart's way to the same). For words the native code draws itself, such as
 * a notification's buttons, so they're core's and not a copy here
 * (docs/design/shared-logic.md).
 */
object Pure {
    @JvmStatic private external fun nativeCall(request: String): String

    /** [method]'s answer to [args] (its "ok"), or null if core refused or the library didn't load. */
    fun call(method: String, args: JSONObject = JSONObject()): Any? = try {
        // The same library Dart opens; loading it twice shares it.
        System.loadLibrary("guild_ffi")
        val out = JSONObject(nativeCall(args.put("method", method).toString()))
        if (out.has("err")) {
            DebugLog.w("sigcord", "core refused $method: ${out.optString("err")}")
            null
        } else {
            out.opt("ok")
        }
    } catch (e: Throwable) {
        DebugLog.w("sigcord", "core's $method: $e")
        null
    }

    /** A chat notification's buttons: {mark_read, reply, send, reply_placeholder}. */
    val notifyButtons: JSONObject get() = call("notify_buttons") as? JSONObject ?: JSONObject()

    /** Our notification channels' names: {messages, messages_about, reactions}. */
    val notifyChannels: JSONObject get() = call("notify_channels") as? JSONObject ?: JSONObject()
}
