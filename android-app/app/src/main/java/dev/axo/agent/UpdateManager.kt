package dev.axo.agent

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.webkit.WebView
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Streams a new APK into the app's own cache and hands it to the package
 * installer. Nothing here goes through the system DownloadManager: the sheet in
 * the web app needs a byte-accurate progress bar, and the file must stay
 * readable by our own FileProvider so the install dialog can open it.
 */
class UpdateManager(private val activity: Activity, private val web: WebView) {
    private val worker = Executors.newSingleThreadExecutor()
    private val running = AtomicBoolean(false)

    fun canInstall(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            activity.packageManager.canRequestPackageInstalls()
        } else {
            true
        }

    fun openInstallSettings() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        runCatching {
            activity.startActivity(
                Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:${activity.packageName}"),
                ),
            )
        }
    }

    /** Returns "started" or a message the sheet can show as-is. */
    fun start(apkUrl: String, versionName: String): String {
        if (!running.compareAndSet(false, true)) return "unduhan lain sedang berjalan"
        if (!apkUrl.startsWith("https://")) {
            running.set(false)
            return "tautan pembaruan harus https"
        }
        worker.execute {
            try {
                val file = download(apkUrl)
                report("install", 100, "membuka pemasang paket")
                install(file)
            } catch (error: Throwable) {
                report("error", 0, error.message ?: "unduhan gagal")
            } finally {
                running.set(false)
            }
        }
        return "started"
    }

    private fun download(apkUrl: String): File {
        val dir = File(activity.cacheDir, "updates").apply { mkdirs() }
        // A stale copy would make the installer offer an old build.
        dir.listFiles()?.forEach { it.delete() }
        val target = File(dir, "axo-update.apk")
        val connection = (URL(apkUrl).openConnection() as HttpURLConnection).apply {
            instanceFollowRedirects = true
            connectTimeout = 20_000
            readTimeout = 30_000
            setRequestProperty("User-Agent", "axo-agent")
        }
        connection.connect()
        val code = connection.responseCode
        if (code !in 200..299) throw IllegalStateException("server menjawab HTTP $code")
        val total = connection.contentLengthLong
        var written = 0L
        var lastPercent = -1
        connection.inputStream.use { input ->
            target.outputStream().use { output ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    output.write(buffer, 0, read)
                    written += read
                    if (total > 0) {
                        val percent = ((written * 100) / total).toInt().coerceIn(0, 99)
                        if (percent != lastPercent) {
                            lastPercent = percent
                            report("download", percent, "mengunduh ${percent}%")
                        }
                    }
                }
            }
        }
        if (written < 1024) throw IllegalStateException("berkas pembaruan kosong")
        // An HTML error page would otherwise reach the installer.
        val magic = target.inputStream().use { input -> ByteArray(2).also { input.read(it) } }
        if (magic[0] != 'P'.code.toByte() || magic[1] != 'K'.code.toByte()) {
            target.delete()
            throw IllegalStateException("berkas yang diunduh bukan APK")
        }
        return target
    }

    private fun install(file: File) {
        if (!canInstall()) {
            report("error", 0, "izinkan pemasangan dari AXO AGENT dulu")
            openInstallSettings()
            return
        }
        val uri = Uri.parse("content://${activity.packageName}.updates/updates/${file.name}")
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activity.startActivity(intent)
    }

    private fun report(phase: String, percent: Int, message: String) {
        val payload = JSONObject()
            .put("phase", phase)
            .put("percent", percent)
            .put("message", message)
            .toString()
        activity.runOnUiThread {
            web.evaluateJavascript("window.__axoUpdate && window.__axoUpdate($payload)", null)
        }
    }

    fun shutdown() {
        worker.shutdownNow()
    }
}
