package org.signalguilds.signal_guilds

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/**
 * Which language core's words are in, for this process
 * (docs/design/languages.md): started with it, before anything here or in
 * Dart has words, because Android may start us for a notification's button or
 * a widget with no Dart at all. Android's languages for us come in order, the
 * app's own (Settings, App languages; Android 13) before the phone's; a
 * choice in sigcord's own Settings goes before both (core keeps it).
 */
object Words {
    fun start(app: Context) {
        val theirs = app.resources.configuration.locales
        val system = JSONArray((0 until theirs.size()).map { theirs[it].toLanguageTag() })
        Pure.call("language_start", JSONObject().put("dir", app.filesDir.path).put("system", system))
    }
}
