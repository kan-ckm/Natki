package app.natki.mobile.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.view.ContextThemeWrapper
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.natki.mobile.R
import app.natki.mobile.core.MusicService
import app.natki.mobile.core.SignInNext
import app.natki.mobile.core.SignInSession
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.ui.components.PlanetNote
import app.natki.mobile.ui.theme.NatkiTheme
import app.natki.mobile.ui.theme.NatkiTypography
import kotlinx.coroutines.delay

/** How a browser on this phone names itself, without what marks an app's own web page: some services turn those away. */
internal fun browserAgent(webViewAgent: String): String = webViewAgent.replace("; wv", "").replace(Regex("""\s?Version/\d+(\.\d+)*"""), "")

/** The same browser on a computer, for sites that only ask phones to get their app. */
internal fun desktopAgent(webViewAgent: String): String =
    browserAgent(webViewAgent).replaceFirst(Regex("""\([^)]*\)"""), "(Windows NT 10.0; Win64; x64)").replace(" Mobile ", " ")

private const val LOOK_EVERY_MS = 500L

/** The service's own page, and nothing of this app on it but the bar above. Closes by itself once someone is signed in. */
@Composable
fun SignInPage(session: SignInSession, done: () -> Unit, close: () -> Unit) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.accounts
    val context = LocalContext.current
    val web = remember(session) { SignInWeb(context, session) }
    val isDone by rememberUpdatedState(done)
    DisposableEffect(web) { onDispose(web::destroy) }
    BackHandler { if (!web.goBack()) close() }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(web) {
        // Pages sign in without loading anew, so it has to be looked at again and again
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (!web.look()) delay(LOOK_EVERY_MS)
            isDone()
        }
    }
    Column(Modifier.fillMaxSize().background(colors.canvas).safeDrawingPadding()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(start = 8.dp, end = TEXT_EDGE, top = 8.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            GlassDisc(R.drawable.ic_close, NatkiTheme.strings.close, close)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(words.signInTo(session.service.label), style = NatkiTypography.display(17f, colors.textPrimary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                // Whose page it is, before anyone types a password into it
                Text(web.host, style = NatkiTypography.mono(12f, colors.textSecondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Glyph(session.service.icon, null, colors.textPrimary, 22.dp)
        }
        val loaded by animateFloatAsState(web.progress, label = "loaded")
        Box(
            Modifier.fillMaxWidth().height(2.dp).drawBehind {
                if (web.progress < 1f) drawRect(colors.accent, size = Size(size.width * loaded, size.height))
            },
        )
        Box(Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)).background(colors.surface)) {
            val shown = web.popup ?: web.main
            if (shown != null) key(shown) { AndroidView(factory = { shown }, modifier = Modifier.fillMaxSize()) }
            if (web.hasFailed) {
                Box(Modifier.fillMaxSize().background(colors.canvas), contentAlignment = Alignment.Center) {
                    PlanetNote(words.pageFailed) { NatkiPill(web::reload, label = NatkiTheme.strings.retry, icon = R.drawable.ic_update, tone = PillTone.MAIN) }
                }
            }
        }
    }
}

internal val MusicService.icon: Int
    get() = when (this) {
        MusicService.SPOTIFY -> R.drawable.ic_spotify
        MusicService.APPLE_MUSIC -> R.drawable.ic_apple_music
        MusicService.YOUTUBE_MUSIC -> R.drawable.ic_youtube_music
    }

/** Every sign-in starts with nobody signed in, and leaves nobody signed in: what the app needs it keeps sealed. No other page of the app has cookies. */
private fun forgetWebSession() {
    CookieManager.getInstance().run {
        removeAllCookies(null)
        flush()
    }
    WebStorage.getInstance().deleteAllData()
}

/** The web view behind a [SignInPage], and the second window that signing in with Apple or Google opens. */
@Stable
private class SignInWeb(context: Context, private val session: SignInSession) {
    // These pages draw dark words on their own light ground, and an app that is dark would have some of them mixed up
    private val lit = ContextThemeWrapper(context, android.R.style.Theme_DeviceDefault_Light_NoActionBar)
    private val agent: String = WebSettings.getDefaultUserAgent(context)
    var main by mutableStateOf<WebView?>(null)
        private set
    var popup by mutableStateOf<WebView?>(null)
        private set
    var host by mutableStateOf(session.startUrl.toUri().host.orEmpty())
        private set
    var progress by mutableStateOf(0f)
        private set
    var hasFailed by mutableStateOf(false)
        private set

    init {
        forgetWebSession()
        // Apple's player has no site for phones to sign in on
        main = window(asOnComputer = session.service == MusicService.APPLE_MUSIC).apply {
            listen(this)
            loadUrl(session.startUrl)
        }
    }

    /** True once it is done. */
    fun look(): Boolean {
        val view = main ?: return false
        val cookies = session.cookiesWanted().mapNotNull { CookieManager.getInstance().getCookie(it) }
        return session.look(view.url.orEmpty(), cookies) { url ->
            showAsOnComputer(view.settings)
            view.loadUrl(url)
        } == SignInNext.DONE
    }

    fun goBack(): Boolean {
        val (window, main) = popup to main
        when {
            window != null -> if (window.canGoBack()) window.goBack() else closePopup()
            main != null && main.canGoBack() -> main.goBack()
            else -> return false
        }
        return true
    }

    fun reload() {
        hasFailed = false
        // One whose process is gone can't load anything any more
        (popup ?: main)?.reload()
    }

    fun destroy() {
        listOfNotNull(popup, main).forEach(::destroyLater)
        popup = null
        main = null
        forgetWebSession()
    }

    private fun closePopup() {
        popup?.let(::destroyLater)
        popup = null
        host = main?.url?.toUri()?.host.orEmpty()
        hasFailed = false
    }

    /** One that is still on screen must not be destroyed. */
    private fun destroyLater(view: WebView) {
        view.stopLoading()
        Handler(Looper.getMainLooper()).postDelayed(view::destroy, 500)
    }

    private fun showAsOnComputer(settings: WebSettings) {
        settings.userAgentString = desktopAgent(agent)
        settings.loadWithOverviewMode = true
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun window(asOnComputer: Boolean) = WebView(lit).apply {
        // Without this some sign-in pages are laid out with no height at all
        layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        settings.run {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            javaScriptCanOpenWindowsAutomatically = true
            setSupportMultipleWindows(true)
            useWideViewPort = true
            builtInZoomControls = true
            displayZoomControls = false
            userAgentString = browserAgent(agent)
            if (asOnComputer) showAsOnComputer(this)
            if (WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) WebSettingsCompat.setAlgorithmicDarkeningAllowed(this, false)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) isForceDarkAllowed = false
        // Services ask each other who is signed in
        CookieManager.getInstance().setAcceptThirdPartyCookies(this, true)
        // White until there is a page would be a flash in the dark
        setBackgroundColor(Color.TRANSPARENT)
        webViewClient = Pages()
        webChromeClient = Windows()
    }

    /** Only the service's own player is listened to, never the page a password is typed into. */
    private fun listen(view: WebView) {
        val features = listOf(WebViewFeature.WEB_MESSAGE_LISTENER, WebViewFeature.DOCUMENT_START_SCRIPT)
        if (!features.all(WebViewFeature::isFeatureSupported)) {
            NatkiLog.warn(LogCategory.APP, "This phone's WebView is too old to sign in with")
            return
        }
        val site = setOf(session.playerOrigin)
        WebViewCompat.addWebMessageListener(view, "ipc", site) { _, message, _, isMainFrame, _ ->
            if (isMainFrame) message.data?.let(session::heard)
        }
        WebViewCompat.addDocumentStartJavaScript(view, session.script, site)
    }

    private inner class Pages : WebViewClient() {
        /** Links into other apps would lead away from the page that is listened to. */
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
            request.url.scheme?.lowercase() != "https" && request.url.toString() != "about:blank"

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
            if (view !== (popup ?: main)) return
            hasFailed = false
            host = url?.toUri()?.host.orEmpty()
        }

        override fun onPageCommitVisible(view: WebView, url: String?) = view.setBackgroundColor(Color.WHITE)

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (!request.isForMainFrame) return
            NatkiLog.warn(LogCategory.APP, "A sign-in page failed", "${request.url.host}, ${error.errorCode} ${error.description}")
            hasFailed = true
        }

        override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, response: WebResourceResponse) {
            // The page says what is wrong itself
            if (request.isForMainFrame) NatkiLog.warn(LogCategory.APP, "A sign-in page answered HTTP ${response.statusCode}", request.url.host)
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            NatkiLog.warn(LogCategory.APP, "A sign-in page was ended by the phone", "crashed=${detail.didCrash()}")
            if (view === popup) {
                closePopup()
            } else if (view === main) {
                destroyLater(view)
                main = window(asOnComputer = session.service == MusicService.APPLE_MUSIC).also {
                    listen(it)
                    it.loadUrl(session.startUrl)
                }
            }
            return true
        }
    }

    private inner class Windows : WebChromeClient() {
        override fun onProgressChanged(view: WebView, newProgress: Int) {
            if (view === (popup ?: main)) progress = newProgress / 100f
        }

        /** Only one that somebody asked for, a page could cover itself with others otherwise. */
        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, result: Message): Boolean {
            val transport = result.obj as? WebView.WebViewTransport
            if (!isUserGesture || transport == null) return false
            closePopup()
            popup = window(asOnComputer = false)
            transport.webView = popup
            result.sendToTarget()
            return true
        }

        override fun onCloseWindow(window: WebView) {
            if (window === popup) closePopup()
        }

        /** The players check whether they could play before they start, and give their session away only then. */
        override fun onPermissionRequest(request: PermissionRequest) {
            val isPlayer = request.origin.toString().trimEnd('/') == session.playerOrigin
            val media = PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID
            if (isPlayer && media in request.resources) request.grant(arrayOf(media)) else request.deny()
        }
    }
}
