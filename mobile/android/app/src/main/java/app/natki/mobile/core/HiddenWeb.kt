package app.natki.mobile.core

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.net.toUri
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.json.JSONObject

/** How a browser on this phone names itself, without what marks an app's own web page: some services turn those away. */
internal fun browserAgent(webViewAgent: String): String = webViewAgent.replace("; wv", "").replace(Regex("""\s?Version/\d+(\.\d+)*"""), "")

/** The same browser on a computer, for sites that only ask phones to get their app. */
internal fun desktopAgent(webViewAgent: String): String =
    browserAgent(webViewAgent).replaceFirst(Regex("""\([^)]*\)"""), "(Windows NT 10.0; Win64; x64)").replace(" Mobile ", " ")

/** A page nobody sees, for what only a browser can do. It is there for a few seconds, about once an hour. Nothing here is called from the main thread. */
private class HiddenWeb(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())
    private val said = LinkedBlockingQueue<String>()

    /** Only touched on the main thread. */
    private var view: WebView? = null

    /** [scriptBefore] runs before the page's own scripts, [scriptAfter] once it is there. Whatever was open is closed. */
    fun open(url: String, agent: String?, scriptBefore: String? = null, scriptAfter: String? = null) {
        said.clear()
        main.post {
            view?.destroy()
            view = attempt { page(url, agent, scriptBefore, scriptAfter) }.onFailure { NatkiLog.warn(LogCategory.CORE, "No hidden page", throwable = it) }.getOrNull()
        }
    }

    fun run(script: String) {
        said.clear()
        main.post { view?.evaluateJavascript(script, null) }
    }

    /** The next thing the page posts to window.ipc. */
    fun hear(patienceMs: Long): String? = said.poll(patienceMs, TimeUnit.MILLISECONDS)

    fun close() {
        main.post {
            view?.destroy()
            view = null
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun page(url: String, agent: String?, scriptBefore: String?, scriptAfter: String?): WebView {
        val needed = listOfNotNull(WebViewFeature.WEB_MESSAGE_LISTENER, WebViewFeature.DOCUMENT_START_SCRIPT.takeIf { scriptBefore != null })
        check(needed.all(WebViewFeature::isFeatureSupported)) { "this phone's WebView is too old" }
        return WebView(context).apply {
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.userAgentString = agent ?: desktopAgent(WebSettings.getDefaultUserAgent(context))
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            val site = setOf("https://${url.toUri().host}")
            WebViewCompat.addWebMessageListener(this, "ipc", site) { _, message, _, isMainFrame, _ ->
                if (isMainFrame) message.data?.let(said::offer)
            }
            if (scriptBefore != null) WebViewCompat.addDocumentStartJavaScript(this, scriptBefore, site)
            webViewClient = object : WebViewClient() {
                private var isThere = false

                override fun onPageFinished(page: WebView, at: String?) {
                    if (!isThere && scriptAfter != null) page.evaluateJavascript(scriptAfter, null)
                    isThere = true
                }

                override fun onRenderProcessGone(page: WebView, detail: RenderProcessGoneDetail): Boolean {
                    close()
                    return true
                }
            }
            loadUrl(url)
        }
    }
}

/** Makes the token that songs played with an account need. */
class ProofWeb(context: Context) {
    private val web = HiddenWeb(context)
    private var isOpen = false

    /** Runs [script] on the page at [url], which stays open until [close], and waits for what it posts. */
    fun ask(url: String, agent: String, script: String): String? {
        val started = System.currentTimeMillis()
        if (isOpen) web.run(script) else web.open(url, agent, scriptAfter = script)
        isOpen = true
        val answer = web.hear(patienceMs = 12_000)
        // Never the answer itself, songs could be asked for with it
        val how = attempt { JSONObject(answer.orEmpty()).run { "${getString("kind")} ${optString("message")}" } }.getOrDefault("no answer")
        NatkiLog.info(LogCategory.CORE, "Proof page: $how", "${System.currentTimeMillis() - started}ms")
        return answer
    }

    fun close() {
        isOpen = false
        web.close()
    }
}

/** Spotify's own player, which is the only one that gets new tokens for an account that is signed in. */
class SpotifyPlayerWeb(context: Context) {
    private val web = HiddenWeb(context)
    private var site = ""
    private var started = 0L

    fun open(url: String, cookie: String, script: String) {
        started = System.currentTimeMillis()
        site = url
        CookieManager.getInstance().setCookie(url, cookie)
        web.open(url, agent = null, scriptBefore = script)
    }

    fun hear(): String? = web.hear(patienceMs = 500)

    fun close(noCookie: String) {
        web.close()
        CookieManager.getInstance().run {
            setCookie(site, noCookie)
            flush()
        }
        NatkiLog.info(LogCategory.CORE, "Spotify's player was open", "${System.currentTimeMillis() - started}ms")
    }
}
