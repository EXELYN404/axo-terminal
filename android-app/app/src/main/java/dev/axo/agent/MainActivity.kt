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
import android.view.View
import android.webkit.CookieManager
import android.webkit.DownloadListener
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextView
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

/**
 * The whole UI is the engine's own web app: this activity waits for the daemon
 * to answer /health, then loads the shell the Rust binary embeds. Nothing about
 * the interface is rebuilt here.
 */
class MainActivity : android.app.Activity() {
    private lateinit var web: WebView
    private lateinit var splash: TextView
    private val main = Handler(Looper.getMainLooper())
    private val poller = Executors.newSingleThreadExecutor()
    private var loaded = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = FrameLayout(this)
        web = WebView(this)
        web.visibility = View.INVISIBLE
        splash = TextView(this).apply {
            text = getString(R.string.app_name)
            textSize = 18f
            gravity = android.view.Gravity.CENTER
        }
        root.addView(web, FrameLayout.LayoutParams(-1, -1))
        root.addView(splash, FrameLayout.LayoutParams(-1, -1))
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

        AxoDaemonService.start(this)
        requestNotificationPermission()
        waitForEngine()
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
                    web.visibility = View.VISIBLE
                    splash.visibility = View.GONE
                } else {
                    splash.text = "${getString(R.string.app_name)}\n\nstarting engine…"
                    main.postDelayed({ waitForEngine() }, 700)
                }
            }
        }
    }

    private fun enqueueDownload(url: String, contentDisposition: String?, mimeType: String?) {
        val name = contentDisposition
            ?.substringAfter("filename=", "")
            ?.trim('"', ' ')
            ?.takeIf { it.isNotEmpty() }
            ?: url.substringAfterLast('/', "axo-download")
        val request = DownloadManager.Request(Uri.parse(url))
            .setMimeType(mimeType)
            .setTitle(name)
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
        CookieManager.getInstance().getCookie(url)?.let { request.addRequestHeader("Cookie", it) }
        (getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager).enqueue(request)
    }

    override fun onBackPressed() {
        if (::web.isInitialized && web.canGoBack()) {
            web.goBack()
            return
        }
        super.onBackPressed()
    }

    override fun onDestroy() {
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
    }
}
