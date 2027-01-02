package dev.axo.agent

import android.Manifest
import android.annotation.SuppressLint
import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.DownloadListener
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.Toast
import java.net.HttpURLConnection
import java.net.URLDecoder
import java.net.URL
import java.util.concurrent.Executors

/**
 * The whole UI is the engine's own web app: this activity waits for the daemon
 * to answer /health, then loads the shell the Rust binary embeds. Nothing about
 * the interface is rebuilt here.
 */
class MainActivity : android.app.Activity() {
    private companion object {
        /** Matches the shell's own background, so no frame is ever light. */
        val SURFACE = 0xFF09090B.toInt()
    }

    private lateinit var web: WebView
    private val main = Handler(Looper.getMainLooper())
    private val poller = Executors.newSingleThreadExecutor()
    private var loaded = false
    private var startedWorkspace = ""
    private lateinit var updates: UpdateManager

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        window.setFlags(
            WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
            WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
        )

        window.statusBarColor = SURFACE
        window.navigationBarColor = SURFACE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.insetsController?.setSystemBarsAppearance(
                0,
                WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS,
            )
        } else {
            @Suppress("DEPRECATION")
            run { window.decorView.systemUiVisibility = 0 }
        }

        val root = FrameLayout(this)
        // The status bar is translucent; padding the shell keeps the app's own
        // header clear of it instead of drawing text under the clock. The
        // status_bar_height resource reports 0 on several Android 13+ builds, so
        // on API 30+ the window goes edge to edge and the real inset is used.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            root.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
                )
                view.setPadding(0, bars.top, 0, 0)
                insets
            }
        } else {
            root.setPadding(0, statusBarHeight(), 0, 0)
        }
        root.setBackgroundColor(SURFACE)
        web = WebView(this)
        web.visibility = View.INVISIBLE
        web.setBackgroundColor(SURFACE)
        root.addView(web, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)

        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = false
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = false
            allowFileAccess = false
            allowContentAccess = true
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            userAgentString = "$userAgentString AxoAndroid"
        }
        CookieManager.getInstance().setAcceptCookie(true)
        web.addJavascriptInterface(Bridge(), "AxoNative")
        web.webChromeClient = WebChromeClient()
        web.webViewClient = object : WebViewClient() {
            override fun onPageCommitVisible(view: WebView, url: String) {
                revealWeb()
            }

            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val url = request.url
                if (url.host == "127.0.0.1" || url.host == "localhost") return false
                startActivity(Intent(Intent.ACTION_VIEW, url))
                return true
            }
        }
        web.setDownloadListener(DownloadListener { url, _, contentDisposition, mimeType, _ ->
            enqueueDownload(url, contentDisposition, mimeType)
        })

        updates = UpdateManager(this, web)
        startedWorkspace = AxoPrefs.workspace(this).absolutePath
        AxoDaemonService.start(this)
        requestNotificationPermission()
        requestStoragePermission()
        waitForEngine()
    }

    private fun statusBarHeight(): Int {
        val id = resources.getIdentifier("status_bar_height", "dimen", "android")
        return if (id > 0) resources.getDimensionPixelSize(id) else 0
    }

    /**
     * The agent writes into Download/axo/workspace so the user can open what it
     * built with any app. Android 11+ needs "All files access" for that; the
     * request is a one-time trip to Settings, and the engine keeps working from
     * private storage if the user declines.
     */
    private fun requestStoragePermission() {
        if (AxoPrefs.storageAsked(this)) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            if (Environment.isExternalStorageManager()) return
            AxoPrefs.markStorageAsked(this)
            runCatching {
                startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:$packageName"),
                    ),
                )
            }
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            if (checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
            ) {
                return
            }
            AxoPrefs.markStorageAsked(this)
            requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), 2)
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, results)
        if (requestCode == 2) AxoDaemonService.restart(this)
    }

    override fun onResume() {
        super.onResume()
        // Back from the All-files-access screen: if the workspace is now a
        // different directory, restart the engine once so it moves with it.
        if (!loaded) return
        val workspace = AxoPrefs.workspace(this).absolutePath
        if (workspace != startedWorkspace) {
            startedWorkspace = workspace
            AxoDaemonService.restart(this)
        }
    }

    /**
     * A 2 GB phone keeps the daemon alive all day. When the system asks for
     * memory back, drop the WebView's caches rather than let the app be killed.
     */
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (!::web.isInitialized) return
        when (level) {
            TRIM_MEMORY_COMPLETE,
            TRIM_MEMORY_RUNNING_CRITICAL,
            TRIM_MEMORY_MODERATE,
            -> {
                web.clearCache(true)
                web.clearFormData()
                web.freeMemory()
            }
            TRIM_MEMORY_UI_HIDDEN -> web.clearCache(false)
        }
    }

    private fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
    }

    /** Poll until the engine answers, then hand the screen to the web app. */
    private fun waitForEngine() {
        if (loaded) return
        val token = AxoPrefs.token(this)
        poller.execute {
            val ready = runCatching {
                val connection = URL("http://127.0.0.1:${AxoPrefs.PORT}/health").openConnection() as HttpURLConnection
                connection.setRequestProperty("Authorization", "Bearer $token")
                connection.connectTimeout = 1500
                connection.readTimeout = 1500
                val code = connection.responseCode
                connection.disconnect()
                code == HttpURLConnection.HTTP_OK
            }.getOrDefault(false)
            main.post {
                if (ready) {
                    loaded = true
                    web.loadUrl(AxoPrefs.url(this))
                } else {
                    main.postDelayed({ waitForEngine() }, 700)
                }
            }
        }
    }

    /**
     * Hand the screen to the web app on the first paint. The WebView stays
     * invisible until then so no white frame is ever drawn; there is no text
     * splash on top, which used to sit over the shell and swallow every tap.
     */
    private fun revealWeb() {
        if (!loaded) return
        main.post {
            if (web.visibility != View.VISIBLE) web.visibility = View.VISIBLE
        }
    }

    private fun enqueueDownload(url: String, contentDisposition: String?, mimeType: String?) {
        val name = downloadName(url, contentDisposition)
        CookieManager.getInstance().flush()
        val manager = getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
        val request = DownloadManager.Request(Uri.parse(url))
            .setMimeType(mimeType)
            .setTitle(name)
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            .setAllowedOverMetered(true)
            .setAllowedOverRoaming(false)
        CookieManager.getInstance().getCookie(url)?.let { request.addRequestHeader("Cookie", it) }
        try {
            request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
            manager.enqueue(request)
            toast("Mengunduh $name")
        } catch (error: Exception) {
            // Public storage can refuse the destination (locked-down Chromebook,
            // a file with the same name, no all-files access). The app's own
            // Downloads folder always works.
            request.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, name)
            try {
                manager.enqueue(request)
                toast("Mengunduh $name")
            } catch (retry: Exception) {
                toast("Unduhan gagal: ${retry.message ?: "tidak diketahui"}")
            }
        }
    }

    /**
     * The server answers with `attachment; filename="x.zip"; filename*=UTF-8''x.zip`.
     * The extended form wins because it carries non-ASCII names intact; the plain
     * form is only read up to its closing quote, never into the next parameter.
     */
    private fun downloadName(url: String, contentDisposition: String?): String {
        val header = contentDisposition.orEmpty()
        val extended = Regex("filename\\*\\s*=\\s*UTF-8''([^;]+)", RegexOption.IGNORE_CASE)
            .find(header)?.groupValues?.get(1)
            ?.let { runCatching { URLDecoder.decode(it.trim(), "UTF-8") }.getOrNull() }
        val plain = Regex("filename\\s*=\\s*\"?([^\";]+)", RegexOption.IGNORE_CASE)
            .find(header)?.groupValues?.get(1)?.trim()
        val fromUrl = url.substringBefore('?').substringAfterLast('/', "")
        val raw = extended ?: plain ?: fromUrl.ifEmpty { "axo-download" }
        val clean = raw.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim()
        return clean.ifEmpty { "axo-download" }
    }

    private fun toast(message: String) {
        main.post { Toast.makeText(this, message, Toast.LENGTH_SHORT).show() }
    }

    override fun onBackPressed() {
        if (::web.isInitialized && web.canGoBack()) {
            web.goBack()
            return
        }
        super.onBackPressed()
    }

    override fun onDestroy() {
        if (::updates.isInitialized) updates.shutdown()
        poller.shutdownNow()
        if (::web.isInitialized) web.destroy()
        super.onDestroy()
    }

    /** Clipboard and share hooks the web app can call when a browser API is blocked. */
    inner class Bridge {
        @JavascriptInterface
        fun copy(text: String) {
            main.post {
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("AXO AGENT", text))
            }
        }

        @JavascriptInterface
        fun engineUrl(): String = AxoPrefs.url(this@MainActivity)

        /** `{"name":"0.1.42","code":42}` for the update sheet and Settings. */
        @JavascriptInterface
        fun appVersion(): String {
            val info = packageManager.getPackageInfo(packageName, 0)
            val name = info.versionName ?: "0.0.0"
            val code = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                info.longVersionCode.toInt()
            } else {
                @Suppress("DEPRECATION")
                info.versionCode
            }
            return "{\"name\":\"$name\",\"code\":$code}"
        }

        @JavascriptInterface
        fun canInstallPackages(): String = if (updates.canInstall()) "true" else "false"

        @JavascriptInterface
        fun openInstallSettings() {
            main.post { updates.openInstallSettings() }
        }

        /** Streams the APK and opens the installer; progress arrives in JS. */
        @JavascriptInterface
        fun installUpdate(url: String, versionName: String): String =
            updates.start(url, versionName)
    }
}
