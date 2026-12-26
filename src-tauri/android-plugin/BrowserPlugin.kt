package dev.ferrum.browser

// Android-часть Ferrum: держит по системному WebView на вкладку и сообщает в Rust
// о загрузке страниц, заголовках, адресах и кнопке «Назад». Решения (какую вкладку
// показать, что открыть, история, закладки) принимает Rust-ядро.

import android.annotation.SuppressLint
import android.app.Activity
import android.app.DownloadManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Environment
import android.os.Message
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.webkit.ProfileStore
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayInputStream
import java.util.Locale
import kotlin.math.roundToInt

@InvokeArg
class HandlerArgs {
    lateinit var handler: Channel
}

@InvokeArg
class TabArgs {
    var id: Int = 0
    var url: String? = null
    var action: String? = null
    /** Хранилище входов и cookie; пусто — основной профиль. */
    var profile: String = ""
}

@InvokeArg
class ShowArgs {
    var id: Int? = null
}

@InvokeArg
class ConfigArgs {
    var blockAds: Boolean = true
    var blockThirdPartyCookies: Boolean = true
    var domains: Array<String> = emptyArray()
    var urlParts: Array<String> = emptyArray()
    var script: String = ""
    var lang: String = "auto"
}

@InvokeArg
class DownloadArgs {
    var dmId: Long = 0
    var action: String = ""
}

@InvokeArg
class HttpArgs {
    var url: String = ""
}

@InvokeArg
class ReadArgs {
    var id: Int = 0
    var script: String = ""
}

@InvokeArg
class HiddenArgs {
    var profile: String = ""
    var url: String = ""
    var script: String = ""
    var login: Boolean = false
}

@InvokeArg
class ProxyArgs {
    var port: Int = 0
}

@InvokeArg
class LayoutArgs {
    var top: Double = 0.0
    var bottom: Double = 0.0
}

@TauriPlugin
class BrowserPlugin(private val activity: Activity) : Plugin(activity) {
    private var events: Channel? = null
    private val tabs = HashMap<Int, WebView>()
    private var container: FrameLayout? = null
    private var activeId: Int? = null
    private var topPx = 0
    private var bottomPx = 0

    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var fileLauncher: ActivityResultLauncher<Intent>? = null
    private var fullscreenView: View? = null
    private var fullscreenCallback: WebChromeClient.CustomViewCallback? = null

    // Фильтры (приходят из Rust командой configure). Читаются из потока сети WebView.
    @Volatile private var blockAds = true
    @Volatile private var blockThirdPartyCookies = true
    @Volatile private var blockedHosts: Set<String> = emptySet()
    @Volatile private var urlParts: List<String> = emptyList()
    @Volatile private var pageScript = ""
    private var lang = "uk"

    private fun t(uk: String, ru: String, en: String) = when (lang) {
        "uk" -> uk
        "ru" -> ru
        else -> en
    }

    // Вместо ошибки — пустой ответ 200 нужного типа: по ошибке загрузки сайты замечают блокировщик.
    private val pixelGif = byteArrayOf(
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80.toByte(), 0x00, 0x00, 0x00, 0x00, 0x00,
        0xff.toByte(), 0xff.toByte(), 0xff.toByte(), 0x21, 0xf9.toByte(), 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b
    )

    private fun stubResponse(request: WebResourceRequest): WebResourceResponse {
        val accept = request.requestHeaders.entries.firstOrNull { it.key.equals("Accept", true) }?.value ?: ""
        val path = (request.url.path ?: "").lowercase()
        val (mime, body) = when {
            accept.startsWith("image/") || Regex("\\.(gif|png|jpe?g|webp|svg)$").containsMatchIn(path) -> "image/gif" to pixelGif
            path.endsWith(".js") || accept.contains("javascript") -> "application/javascript" to "/* blocked by Ferrum */".toByteArray()
            else -> "text/plain" to ByteArray(0)
        }
        return WebResourceResponse(
            mime, "utf-8", 200, "OK",
            mapOf("Access-Control-Allow-Origin" to "*", "Cache-Control" to "no-store"),
            ByteArrayInputStream(body)
        )
    }
    private fun isBlocked(uri: Uri): Boolean {
        val scheme = uri.scheme ?: return false
        if (scheme != "http" && scheme != "https") return false
        var host = (uri.host ?: return false).lowercase()
        while (true) {
            if (host in blockedHosts) return true
            val dot = host.indexOf('.')
            if (dot < 0) break
            host = host.substring(dot + 1)
        }
        val s = uri.toString()
        return urlParts.any { s.contains(it) }
    }

    // ------------------------------------------------------------ запуск

    override fun load(webView: WebView) {
        super.load(webView)
        val root = activity.findViewById<FrameLayout>(android.R.id.content)

        // Слой со страницами лежит поверх интерфейса, ниже адресной строки.
        val layer = FrameLayout(activity)
        layer.visibility = View.GONE
        root.addView(layer, FrameLayout.LayoutParams(MATCH, MATCH))
        container = layer

        // Не залезать под строку состояния, вырез камеры, навигацию и клавиатуру.
        WindowCompat.setDecorFitsSystemWindows(activity.window, false)
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            v.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(root)

        // Ссылка, с которой нас запустили (Ferrum выбран браузером по умолчанию).
        openFromIntent(activity.intent)
        activity.intent = Intent()

        val component = activity as? ComponentActivity
        if (component != null) {
            fileLauncher = component.activityResultRegistry.register(
                "ferrum-file-chooser",
                ActivityResultContracts.StartActivityForResult()
            ) { result ->
                fileCallback?.onReceiveValue(
                    WebChromeClient.FileChooserParams.parseResult(result.resultCode, result.data)
                )
                fileCallback = null
            }
            component.onBackPressedDispatcher.addCallback(component, object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() = onBack()
            })
        }
    }

    override fun onNewIntent(intent: Intent) {
        openFromIntent(intent)
    }

    private val pendingUrls = mutableListOf<String>()

    private fun openFromIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_VIEW) return
        val url = intent.dataString ?: return
        if (!url.startsWith("http://") && !url.startsWith("https://")) return
        if (events == null) pendingUrls.add(url) else send("newTab", 0, "url" to url)
    }

    override fun onPause() {
        tabs.values.forEach { it.onPause() }
        CookieManager.getInstance().flush()
        if (multiProfile) ProfileStore.getInstance().allProfileNames.forEach { n ->
            ProfileStore.getInstance().getProfile(n)?.cookieManager?.flush()
        }
    }

    override fun onResume() {
        tabs.values.forEach { it.onResume() }
    }

    // ------------------------------------------------------------ события в Rust

    private fun send(type: String, id: Int, vararg fields: Pair<String, Any?>) {
        val o = JSObject()
        o.put("type", type)
        o.put("id", id)
        for ((k, v) in fields) o.put(k, v)
        try {
            events?.send(o)
        } catch (_: Exception) {
        }
    }

    private fun sendHistory(id: Int, view: WebView) {
        send("history", id, "back" to view.canGoBack(), "forward" to view.canGoForward())
    }

    private fun onBack() {
        if (fullscreenView != null) {
            exitFullscreen()
            return
        }
        val wv = activeId?.let { tabs[it] }
        if (wv != null && container?.visibility == View.VISIBLE && wv.canGoBack()) {
            wv.goBack()
            return
        }
        // Дальше решает интерфейс: закрыть меню, уйти на стартовую или свернуться.
        val o = JSObject()
        o.put("type", "back")
        try {
            events?.send(o)
        } catch (_: Exception) {
        }
    }

    // ------------------------------------------------------------ вкладки

    /** Отдельные хранилища для профилей: есть в системном WebView примерно с 2023 года. */
    private val multiProfile: Boolean by lazy { WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE) }

    /** Новый WebView в хранилище профиля. Назначать профиль нужно до любого обращения к WebView. */
    private fun newWebView(profile: String): WebView {
        val wv = WebView(activity)
        if (profile.isNotEmpty()) {
            // Без отдельного хранилища страница открылась бы с чужими входами — лучше ошибка.
            check(multiProfile) { "profiles are not supported by this WebView" }
            ProfileStore.getInstance().getOrCreateProfile(profile)
            WebViewCompat.setProfile(wv, profile)
        }
        return wv
    }

    private fun cookiesOf(profile: String): CookieManager =
        if (profile.isEmpty() || !multiProfile) CookieManager.getInstance()
        else ProfileStore.getInstance().getOrCreateProfile(profile).cookieManager

    @SuppressLint("SetJavaScriptEnabled")
    private fun makeWebView(id: Int, profile: String): WebView {
        val wv = newWebView(profile)
        wv.setBackgroundColor(Color.WHITE)
        val s = wv.settings
        s.javaScriptEnabled = true
        s.domStorageEnabled = true
        s.loadWithOverviewMode = true
        s.useWideViewPort = true
        s.builtInZoomControls = true
        s.displayZoomControls = false
        s.setSupportZoom(true)
        s.setSupportMultipleWindows(true)
        s.javaScriptCanOpenWindowsAutomatically = true
        s.mediaPlaybackRequiresUserGesture = false
        s.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
        // Убираем пометку «wv», чтобы сайты не считали нас встроенным окном приложения.
        s.userAgentString = s.userAgentString.replace("; wv)", ")")
        val cookies = cookiesOf(profile)
        cookies.setAcceptCookie(true)
        cookies.setAcceptThirdPartyCookies(wv, !blockThirdPartyCookies)
        // Скрипт блокировщика — в начале каждой страницы и каждого фрейма.
        val script = pageScript
        val earlyScript = script.isNotEmpty() && WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
        if (earlyScript) WebViewCompat.addDocumentStartJavaScript(wv, script, setOf("*"))

        wv.webViewClient = object : WebViewClient() {
            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                send("started", id, "url" to (url ?: ""))
                sendHistory(id, view)
                if (!earlyScript && script.isNotEmpty()) view.evaluateJavascript(script, null)
            }

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                if (!blockAds || request.isForMainFrame || !isBlocked(request.url)) return null
                return stubResponse(request)
            }

            override fun onPageFinished(view: WebView, url: String?) {
                send("finished", id, "url" to (url ?: ""))
                view.title?.let { if (it.isNotBlank()) send("title", id, "title" to it) }
                sendHistory(id, view)
            }

            override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
                if (url != null) send("url", id, "url" to url)
                sendHistory(id, view)
            }

            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                return openExternal(view, request.url)
            }
        }

        wv.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                send("progress", id, "progress" to newProgress)
            }

            override fun onReceivedTitle(view: WebView, title: String?) {
                if (!title.isNullOrBlank()) send("title", id, "title" to title)
            }

            // target=_blank и window.open: узнаём адрес через временный WebView и
            // просим ядро открыть его новой вкладкой.
            override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
                val temp = newWebView(profile) // то же хранилище, что у страницы, иначе WebView откажет
                var done = false
                fun take(url: String?) {
                    if (done || url.isNullOrEmpty() || url == "about:blank") return
                    done = true
                    send("newTab", id, "url" to url)
                    temp.post { temp.stopLoading(); temp.destroy() }
                }
                temp.webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                        take(r.url.toString())
                        return true
                    }

                    override fun onPageStarted(v: WebView, url: String?, favicon: Bitmap?) {
                        take(url)
                    }
                }
                val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
                transport.webView = temp
                resultMsg.sendToTarget()
                return true
            }

            override fun onShowFileChooser(
                webView: WebView,
                callback: ValueCallback<Array<Uri>>,
                params: FileChooserParams
            ): Boolean {
                val launcher = fileLauncher ?: return false
                fileCallback?.onReceiveValue(null)
                fileCallback = callback
                return try {
                    launcher.launch(params.createIntent())
                    true
                } catch (e: Exception) {
                    fileCallback = null
                    false
                }
            }

            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                if (fullscreenView != null) {
                    callback.onCustomViewHidden()
                    return
                }
                fullscreenView = view
                fullscreenCallback = callback
                val decor = activity.window.decorView as ViewGroup
                decor.addView(view, FrameLayout.LayoutParams(MATCH, MATCH))
                val ctl = WindowInsetsControllerCompat(activity.window, decor)
                ctl.hide(WindowInsetsCompat.Type.systemBars())
                ctl.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }

            override fun onHideCustomView() = exitFullscreen()

            override fun onPermissionRequest(request: PermissionRequest) {
                // Защищённое видео (DRM) разрешаем, камеру и микрофон — нет.
                val allowed = request.resources.filter { it == PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID }
                if (allowed.isNotEmpty()) request.grant(allowed.toTypedArray()) else request.deny()
            }

            override fun onGeolocationPermissionsShowPrompt(origin: String?, callback: GeolocationPermissions.Callback) {
                callback.invoke(origin, false, false)
            }
        }

        wv.setDownloadListener { url, userAgent, contentDisposition, mimeType, _ ->
            download(url, userAgent, contentDisposition, mimeType, cookies)
        }
        return wv
    }

    /** Ссылки не для браузера (tel:, mailto:, intent:, market:…) отдаём другим приложениям. */
    private fun openExternal(view: WebView, uri: Uri): Boolean {
        val scheme = (uri.scheme ?: return false).lowercase()
        if (scheme in setOf("http", "https", "about", "data", "blob", "javascript", "file")) return false
        try {
            val intent = if (scheme == "intent") {
                Intent.parseUri(uri.toString(), Intent.URI_INTENT_SCHEME).apply {
                    addCategory(Intent.CATEGORY_BROWSABLE)
                    component = null
                    selector = null
                }
            } else {
                Intent(Intent.ACTION_VIEW, uri)
            }
            try {
                activity.startActivity(intent)
            } catch (e: Exception) {
                val fallback = intent.getStringExtra("browser_fallback_url")
                if (fallback != null) view.loadUrl(fallback)
                else Toast.makeText(activity, t("Немає застосунку для цього посилання", "Нет приложения для этой ссылки", "No app can open this link"), Toast.LENGTH_SHORT).show()
            }
        } catch (_: Exception) {
        }
        return true
    }

    private fun download(url: String, userAgent: String?, contentDisposition: String?, mimeType: String?, cookies: CookieManager) {
        if (!url.startsWith("http")) {
            Toast.makeText(activity, t("Цей файл не можна завантажити", "Этот файл нельзя скачать", "This file cannot be downloaded"), Toast.LENGTH_SHORT).show()
            return
        }
        try {
            val name = URLUtil.guessFileName(url, contentDisposition, mimeType)
            val req = DownloadManager.Request(Uri.parse(url))
                .setTitle(name)
                .setMimeType(mimeType)
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
            if (userAgent != null) req.addRequestHeader("User-Agent", userAgent)
            cookies.getCookie(url)?.let { req.addRequestHeader("Cookie", it) }
            val dm = activity.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            val dmId = dm.enqueue(req)
            val o = JSObject()
            o.put("type", "download")
            o.put("dmId", dmId)
            o.put("url", url)
            o.put("name", name)
            try { events?.send(o) } catch (_: Exception) {}
            tracked.add(dmId)
            pollDownloads()
            Toast.makeText(activity, t("Завантаження: ", "Загрузка: ", "Downloading: ") + name, Toast.LENGTH_SHORT).show()
        } catch (e: Exception) {
            Toast.makeText(activity, t("Не вдалося завантажити: ", "Не удалось скачать: ", "Download failed: ") + e.message, Toast.LENGTH_LONG).show()
        }
    }

    // ------------------------------------------------------------ ход загрузок

    private val tracked = mutableSetOf<Long>()
    private val pollHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private var polling = false

    /// Раз в 0,7 с спрашивает DownloadManager о ходе загрузок и шлёт его в Rust.
    private fun pollDownloads() {
        if (polling) return
        polling = true
        pollHandler.postDelayed(object : Runnable {
            override fun run() {
                val dm = activity.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                for (id in tracked.toList()) {
                    var status = "failed"
                    var received = 0L
                    var total = -1L
                    try {
                        dm.query(DownloadManager.Query().setFilterById(id))?.use { c ->
                            if (c.moveToFirst()) {
                                received = c.getLong(c.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR))
                                total = c.getLong(c.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES))
                                status = when (c.getInt(c.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS))) {
                                    DownloadManager.STATUS_SUCCESSFUL -> "done"
                                    DownloadManager.STATUS_FAILED -> "failed"
                                    DownloadManager.STATUS_PAUSED -> "paused"
                                    else -> "progress"
                                }
                            } else {
                                status = "canceled"
                            }
                        }
                    } catch (_: Exception) {
                    }
                    val o = JSObject()
                    o.put("type", "downloadProgress")
                    o.put("dmId", id)
                    o.put("received", received)
                    o.put("total", total)
                    o.put("status", status)
                    try { events?.send(o) } catch (_: Exception) {}
                    if (status == "done" || status == "failed" || status == "canceled") tracked.remove(id)
                }
                if (tracked.isEmpty()) polling = false else pollHandler.postDelayed(this, 700)
            }
        }, 300)
    }

    @Command
    fun downloadAction(invoke: Invoke) {
        val args = invoke.parseArgs(DownloadArgs::class.java)
        activity.runOnUiThread {
            val dm = activity.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            try {
                when (args.action) {
                    "cancel" -> dm.remove(args.dmId)
                    "open", "show" -> {
                        val uri = dm.getUriForDownloadedFile(args.dmId)
                        if (uri == null) {
                            activity.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        } else {
                            val i = Intent(Intent.ACTION_VIEW).setDataAndType(uri, dm.getMimeTypeForDownloadedFile(args.dmId))
                                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
                            activity.startActivity(Intent.createChooser(i, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        }
                    }
                }
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "error")
            }
        }
    }

    private fun exitFullscreen() {
        val v = fullscreenView ?: return
        (activity.window.decorView as ViewGroup).removeView(v)
        fullscreenView = null
        fullscreenCallback?.onCustomViewHidden()
        fullscreenCallback = null
        WindowInsetsControllerCompat(activity.window, activity.window.decorView)
            .show(WindowInsetsCompat.Type.systemBars())
    }

    private fun applyLayout() {
        val layer = container ?: return
        val lp = layer.layoutParams as FrameLayout.LayoutParams
        lp.topMargin = topPx
        lp.bottomMargin = bottomPx
        layer.layoutParams = lp
    }

    private inline fun ui(invoke: Invoke, crossinline block: () -> Unit) {
        activity.runOnUiThread {
            try {
                block()
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: e.toString())
            }
        }
    }

    // ------------------------------------------------------------ команды из Rust

    @Command
    fun setEventHandler(invoke: Invoke) {
        events = invoke.parseArgs(HandlerArgs::class.java).handler
        invoke.resolve()
        val urls = pendingUrls.toList()
        pendingUrls.clear()
        // После ответа: ядро уже не ждёт эту команду и может открыть вкладки.
        activity.runOnUiThread { urls.forEach { send("newTab", 0, "url" to it) } }
    }

    @Command
    fun configure(invoke: Invoke) {
        val a = invoke.parseArgs(ConfigArgs::class.java)
        blockAds = a.blockAds
        blockThirdPartyCookies = a.blockThirdPartyCookies
        blockedHosts = a.domains.map { it.lowercase() }.toHashSet()
        urlParts = a.urlParts.toList()
        pageScript = a.script
        lang = if (a.lang == "auto") {
            when (Locale.getDefault().language) { "uk" -> "uk"; "ru" -> "ru"; else -> "en" }
        } else a.lang
        invoke.resolve()
    }

    @Command
    fun create(invoke: Invoke) {
        val args = invoke.parseArgs(TabArgs::class.java)
        ui(invoke) {
            tabs.remove(args.id)?.let { container?.removeView(it); it.destroy() }
            val wv = makeWebView(args.id, args.profile)
            wv.visibility = View.GONE
            tabs[args.id] = wv
            container?.addView(wv, FrameLayout.LayoutParams(MATCH, MATCH))
            args.url?.let { wv.loadUrl(it) }
        }
    }

    @Command
    fun navigate(invoke: Invoke) {
        val args = invoke.parseArgs(TabArgs::class.java)
        ui(invoke) {
            val wv = tabs[args.id]
            val url = args.url
            if (wv != null && url != null) {
                wv.loadUrl(url)
                wv.requestFocus()
            }
        }
    }

    @Command
    fun destroy(invoke: Invoke) {
        val args = invoke.parseArgs(TabArgs::class.java)
        ui(invoke) {
            tabs.remove(args.id)?.let {
                container?.removeView(it)
                it.stopLoading()
                it.destroy()
            }
            if (activeId == args.id) activeId = null
        }
    }

    @Command
    fun show(invoke: Invoke) {
        val args = invoke.parseArgs(ShowArgs::class.java)
        ui(invoke) {
            activeId = args.id
            for ((id, wv) in tabs) wv.visibility = if (id == args.id) View.VISIBLE else View.GONE
            val visible = args.id != null && tabs.containsKey(args.id)
            container?.visibility = if (visible) View.VISIBLE else View.GONE
        }
    }

    @Command
    fun action(invoke: Invoke) {
        val args = invoke.parseArgs(TabArgs::class.java)
        ui(invoke) {
            val wv = tabs[args.id]
            if (wv != null) {
                when (args.action) {
                    "back" -> if (wv.canGoBack()) wv.goBack()
                    "forward" -> if (wv.canGoForward()) wv.goForward()
                    "reload" -> wv.reload()
                    "stop" -> wv.stopLoading()
                }
            }
        }
    }

    @Command
    fun layout(invoke: Invoke) {
        val args = invoke.parseArgs(LayoutArgs::class.java)
        ui(invoke) {
            val d = activity.resources.displayMetrics.density
            topPx = (args.top * d).roundToInt()
            bottomPx = (args.bottom * d).roundToInt()
            applyLayout()
        }
    }

    /** GET-запрос не из интерфейса (там CORS): подсказки поиска. Отдаёт тело как текст. */
    @Command
    fun httpGet(invoke: Invoke) {
        val args = invoke.parseArgs(HttpArgs::class.java)
        if (!args.url.startsWith("https://")) { invoke.reject("https only"); return }
        Thread {
            try {
                val c = java.net.URL(args.url).openConnection() as java.net.HttpURLConnection
                c.connectTimeout = 4000
                c.readTimeout = 4000
                c.setRequestProperty("User-Agent", "Mozilla/5.0 (Linux; Android) Ferrum")
                val body = c.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }
                c.disconnect()
                invoke.resolve(JSObject().put("body", body))
            } catch (e: Exception) {
                invoke.reject(e.toString())
            }
        }.start()
    }

    /**
     * Адрес в невидимом WebView профиля: ждём, пока выражение JS даст не null (секунд двенадцать).
     * login — только если вход в Google в профиле уже есть (по имени cookie), иначе сразу null.
     */
    @SuppressLint("SetJavaScriptEnabled")
    @Command
    fun hiddenRead(invoke: Invoke) {
        val args = invoke.parseArgs(HiddenArgs::class.java)
        activity.runOnUiThread {
            try {
                val names = (cookiesOf(args.profile).getCookie("https://www.google.com/") ?: "").split(";").map { it.trim().substringBefore("=") }
                if (args.login && names.none { it == "SID" || it == "__Secure-1PSID" || it == "__Secure-3PSID" }) {
                    invoke.resolve(JSObject().put("value", "null"))
                    return@runOnUiThread
                }
                val wv = newWebView(args.profile)
                wv.settings.javaScriptEnabled = true
                wv.settings.domStorageEnabled = true
                wv.settings.userAgentString = wv.settings.userAgentString.replace("; wv)", ")")
                wv.webViewClient = WebViewClient() // переходы остаются здесь, а не уходят в другой браузер
                wv.layout(0, 0, 1080, 1920)
                wv.loadUrl(args.url)
                val main = android.os.Handler(android.os.Looper.getMainLooper())
                var left = 15
                fun poll() {
                    wv.evaluateJavascript(args.script) { r ->
                        if ((r != null && r != "null") || --left <= 0) {
                            invoke.resolve(JSObject().put("value", r ?: "null"))
                            wv.destroy()
                        } else main.postDelayed({ poll() }, 800)
                    }
                }
                main.postDelayed({ poll() }, 800)
            } catch (e: Exception) {
                invoke.reject(e.message ?: e.toString())
            }
        }
    }

    @Command
    fun profileSupport(invoke: Invoke) {
        activity.runOnUiThread { invoke.resolve(JSObject().put("value", multiProfile)) }
    }

    /** Удалённый профиль: стереть cookie, входы и данные сайтов. Его вкладки уже закрыты. */
    @Command
    fun deleteProfile(invoke: Invoke) {
        val profile = invoke.parseArgs(TabArgs::class.java).profile
        ui(invoke) { if (multiProfile && profile.isNotEmpty()) ProfileStore.getInstance().deleteProfile(profile) }
    }

    /** Значение выражения JS на странице вкладки (JSON). Нет вкладки — null. */
    @Command
    fun readPage(invoke: Invoke) {
        val args = invoke.parseArgs(ReadArgs::class.java)
        activity.runOnUiThread {
            val wv = tabs[args.id]
            if (wv == null) invoke.resolve(JSObject().put("value", "null"))
            else wv.evaluateJavascript(args.script) { invoke.resolve(JSObject().put("value", it ?: "null")) }
        }
    }

    @Command
    fun clearData(invoke: Invoke) {
        val profile = invoke.parseArgs(TabArgs::class.java).profile
        ui(invoke) {
            val cookies = cookiesOf(profile)
            cookies.removeAllCookies(null)
            cookies.flush()
            if (profile.isEmpty() || !multiProfile) WebStorage.getInstance().deleteAllData()
            else ProfileStore.getInstance().getOrCreateProfile(profile).webStorage.deleteAllData()
            tabs.values.forEach { it.clearCache(true); it.clearFormData() }
        }
    }

    /// Режим Tor: все WebView приложения ходят через локальный HTTP-прокси встроенного Tor
    /// (port = 0 — снова напрямую). Отвечаем, когда WebView уже применил настройку.
    @Command
    fun setProxy(invoke: Invoke) {
        val args = invoke.parseArgs(ProxyArgs::class.java)
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
            invoke.reject("WebView на этом телефоне не поддерживает прокси — обновите Android System WebView")
            return
        }
        val done = Runnable { invoke.resolve() }
        val direct = java.util.concurrent.Executor { it.run() }
        if (args.port > 0) {
            val config = ProxyConfig.Builder().addProxyRule("127.0.0.1:${args.port}").build()
            ProxyController.getInstance().setProxyOverride(config, direct, done)
        } else {
            ProxyController.getInstance().clearProxyOverride(direct, done)
        }
    }

    @Command
    fun minimize(invoke: Invoke) {
        ui(invoke) { activity.moveTaskToBack(true) }
    }

    companion object {
        private const val MATCH = ViewGroup.LayoutParams.MATCH_PARENT
    }
}
