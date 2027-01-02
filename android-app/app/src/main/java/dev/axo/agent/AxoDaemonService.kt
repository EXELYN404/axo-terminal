package dev.axo.agent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import java.io.File

/**
 * Runs `libaxo.so serve` for as long as the app is installed. One process, one
 * foreground notification, no wake locks held: the engine sleeps between turns
 * and the scheduler ticks on its own timer.
 */
class AxoDaemonService : Service() {
    companion object {
        private const val CHANNEL_ID = "axo-daemon"
        private const val NOTIFICATION_ID = 8787

        fun start(context: Context) {
            val intent = Intent(context, AxoDaemonService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        /** Restart after the workspace moved, so the engine picks the new path. */
        fun restart(context: Context) {
            context.stopService(Intent(context, AxoDaemonService::class.java))
            start(context)
        }
    }

    private var process: Process? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startForeground(NOTIFICATION_ID, notification())
        if (process?.isAlive != true) {
            runCatching { startEngine() }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        process?.destroy()
        process = null
        super.onDestroy()
    }

    private fun startEngine() {
        val binary = File(applicationInfo.nativeLibraryDir, "libaxo.so")
        if (!binary.exists()) {
            log("engine binary missing at ${binary.absolutePath}")
            return
        }
        val home = File(filesDir, "axo").apply { mkdirs() }
        val workspace = AxoPrefs.workspace(this)
        val bin = File(filesDir, "bin").apply { mkdirs() }
        installShell(bin)

        val command = listOf(
            binary.absolutePath, "serve",
            "--bind", "127.0.0.1:${AxoPrefs.PORT}",
            "--token", AxoPrefs.token(this),
            "--home", home.absolutePath,
            "--workspace", workspace.absolutePath,
        )
        val builder = ProcessBuilder(command)
        builder.environment().apply {
            put("PATH", "${bin.absolutePath}:/system/bin:/system/xbin")
            // The bundled proot is a native library so the loader gives it the
            // right ABI directory; the engine copies it out before running it.
            put("AXO_PROOT", File(applicationInfo.nativeLibraryDir, "libproot.so").absolutePath)
            put("HOME", home.absolutePath)
            put("TMPDIR", cacheDir.absolutePath)
            put("LANG", "en_US.UTF-8")
        }
        builder.redirectErrorStream(true)
        builder.redirectOutput(ProcessBuilder.Redirect.appendTo(File(filesDir, "axo.log")))
        process = builder.start()
        log("engine started on 127.0.0.1:${AxoPrefs.PORT}")
    }

    /**
     * Android ships a toybox build, but it lacks awk, wget and friends. A static
     * aarch64 toybox in filesDir/bin is first on PATH so shell and cron jobs
     * behave the same as on a Chromebook.
     */
    private fun installShell(bin: File) {
        val target = File(bin, "toybox")
        if (!target.exists()) {
            runCatching {
                assets.open("toybox").use { input ->
                    target.outputStream().use { output -> input.copyTo(output) }
                }
            }.onFailure { log("no bundled shell: ${it.message}") }
        }
        if (!target.exists()) return
        target.setExecutable(true, false)
        runCatching {
            ProcessBuilder(target.absolutePath, "--install", "-s", bin.absolutePath)
                .redirectErrorStream(true)
                .start()
                .waitFor()
        }.onFailure { log("shell install failed: ${it.message}") }
    }

    private fun log(line: String) {
        runCatching { File(filesDir, "axo.log").appendText("[service] $line\n") }
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.daemon_channel),
            NotificationManager.IMPORTANCE_MIN,
        )
        channel.setShowBadge(false)
        manager.createNotificationChannel(channel)
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setContentTitle(getString(R.string.daemon_title))
            .setContentText(getString(R.string.daemon_text))
            .setSmallIcon(R.drawable.notification_icon)
            .setOngoing(true)
            .setContentIntent(open)
            .build()
    }
}
