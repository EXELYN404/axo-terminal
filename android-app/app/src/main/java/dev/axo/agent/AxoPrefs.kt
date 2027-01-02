package dev.axo.agent

import android.content.Context
import java.security.SecureRandom

/**
 * The bearer token that guards the loopback engine. Generated once and kept, so
 * the WebView cookie survives a restart and a new install starts clean.
 */
object AxoPrefs {
    const val PORT = 8787
    private const val FILE = "axo"
    private const val KEY_TOKEN = "token"

    fun token(context: Context): String {
        val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        prefs.getString(KEY_TOKEN, null)?.let { return it }
        val bytes = ByteArray(24)
        SecureRandom().nextBytes(bytes)
        val token = bytes.joinToString("") { "%02x".format(it.toInt() and 0xff) }
        prefs.edit().putString(KEY_TOKEN, token).apply()
        return token
    }

    fun url(context: Context): String = "http://127.0.0.1:$PORT/?token=${token(context)}"
}
