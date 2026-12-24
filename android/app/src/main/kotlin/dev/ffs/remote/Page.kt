// A page that runs on the computer, at a port that the user opened.

package dev.ffs.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.LinearLayout

class Page : Activity() {
    private lateinit var web: WebView
    private lateinit var all: LinearLayout

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val port = intent.getIntExtra("port", 0)
        val local = Computer.doors[port]?.port ?: return finish()
        // By name, not by number: cookies do not tell ports apart, and those of our own page are for 127.0.0.1.
        val home = "http://localhost:$local"
        val address = label("localhost:$port", 15.5, true).oneLine()
        val about = label(if (local == port) "On your computer" else "$port is taken on this phone, so it is at $local", 12.5, false, R.color.dim).oneLine()
        web = WebView(this)
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = true
            displayZoomControls = false
        }
        val nothing = column(
            label("Nothing answers at port $port", 18, true).apply { gravity = android.view.Gravity.CENTER },
            label("Is the server running on your computer?", 15, false, R.color.dim).apply { gravity = android.view.Gravity.CENTER }.margin(top = 8, bottom = 20),
            button("Try again") { web.reload() },
        ).apply {
            gravity = android.view.Gravity.CENTER
            setPadding(dp(40), 0, dp(40), dp(80))
            setBackgroundColor(getColor(R.color.bg))
            visibility = View.GONE
        }
        web.webViewClient = object : WebViewClient() {
            private var failed = false

            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val url = request.url
                if (url.host in listOf("localhost", "127.0.0.1")) return false
                if (url.scheme in listOf("http", "https") && request.isForMainFrame) runCatching { startActivity(Intent(Intent.ACTION_VIEW, url)) }
                return request.isForMainFrame
            }

            override fun onPageStarted(view: WebView, url: String, icon: android.graphics.Bitmap?) {
                failed = false
            }

            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (request.isForMainFrame) failed = true
            }

            override fun onPageFinished(view: WebView, url: String) {
                nothing.visibility = if (failed) View.VISIBLE else View.GONE
                address.text = url.removePrefix("http://").replaceFirst("localhost:$local", "localhost:$port").trimEnd('/')
            }
        }
        web.webChromeClient = WebChromeClient()
        val bar = line(
            tool(R.drawable.back, "Back") { onBackPressed() },
            column(address, about.margin(top = 3)).wide().margin(left = 4),
            tool(R.drawable.reload, "Reload") { web.reload() },
            tool(R.drawable.close, "Close the page") { finish() },
        ).apply { setPadding(dp(4), dp(5), dp(4), dp(5)) }
        val body = FrameLayout(this)
        body.fill(web)
        body.fill(nothing)
        all = column(bar)
        all.addView(body, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        show(all, R.color.bg)
        web.loadUrl(home + (intent.getStringExtra("path") ?: "/"))
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (web.canGoBack()) web.goBack() else finish()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (::web.isInitialized) web.destroy()
    }
}
