package dev.axo.agent

import android.content.Context
import android.os.Environment
import java.io.File
import java.security.SecureRandom

/**
 * The bearer token that guards the loopback engine. Generated once and kept, so
 * the WebView cookie survives a restart and a new install starts clean.
 */
object AxoPrefs {
    const val PORT = 8787
    private const val FILE = "axo"
    private const val KEY_TOKEN = "token"
    private const val KEY_STORAGE_ASKED = "storage_asked"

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

    /**
     * Where the agent keeps the files it writes.
     *
     * Shared storage is the point: a page the agent builds has to be openable in
     * the phone's browser. That needs "All files access" on Android 11+, which
     * the user grants once. Without it — or on a locked-down Chromebook — the
     * app falls back to private storage instead of failing to start.
     */
    fun workspace(context: Context): File {
        val shared = File(Environment.getExternalStorageDirectory(), "Download/axo/workspace")
        if (shared.isDirectory || shared.mkdirs()) {
            if (shared.canWrite()) return shared
        }
        return File(context.filesDir, "workspace").apply { mkdirs() }
    }

    fun storageAsked(context: Context): Boolean =
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).getBoolean(KEY_STORAGE_ASKED, false)

    fun markStorageAsked(context: Context) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_STORAGE_ASKED, true)
            .apply()
    }
}
