// The sessions, files and pages of one computer. ffs serves what is shown here, this is the phone around it.

package dev.ffs.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.MimeTypeMap
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.Toast
import androidx.core.content.FileProvider
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import kotlin.concurrent.thread

class Computer : Activity() {
    companion object {
        var visible = false

        /** The ports that the user has opened, for as long as they are at this computer. */
        val doors = sortedMapOf<Int, Link.Door>()
    }

    private val ui = Handler(Looper.getMainLooper())
    private lateinit var pc: Pc
    private lateinit var door: Link.Door
    private lateinit var web: Screen
    private lateinit var all: FrameLayout
    private var reply: JavaScriptReplyProxy? = null
    private var loaded = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        Link.start(this)
        pc = Link.saved().find { it.id == intent.getStringExtra("id") } ?: return finish()
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            Toast.makeText(this, "Update Android System WebView in the Play Store first.", Toast.LENGTH_LONG).show()
            return finish()
        }
        val secret = Link.secret()
        door = Link.web(pc, secret)
        val home = "http://127.0.0.1:${door.port}"
        CookieManager.getInstance().setCookie(home, "ffs=$secret; Path=/; HttpOnly; SameSite=Strict")
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)

        all = FrameLayout(this)
        web = Screen(this)
        web.setBackgroundColor(getColor(R.color.desk))
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mediaPlaybackRequiresUserGesture = false
            cacheMode = WebSettings.LOAD_NO_CACHE
            textZoom = 100
        }
        // Only our own page can talk to the phone, not an HTML file that it shows.
        WebViewCompat.addWebMessageListener(web, "ffs", setOf(home)) { _, message, origin, main, proxy ->
            if (main && origin.toString() == home) {
                reply = proxy
                message.data?.let { hear(JSONObject(it)) }
            }
        }
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                !request.url.toString().startsWith("$home/")

            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: android.webkit.WebResourceError) {
                if (request.isForMainFrame) loaded = false
            }

            override fun onPageCommitVisible(view: WebView, url: String) {
                if (loaded) view.visibility = View.VISIBLE
            }

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                recreate()
                return true
            }
        }
        web.webChromeClient = Full()
        web.visibility = View.INVISIBLE
        all.addView(waiting())
        all.fill(web)
        show(all)
        load(home)
        ui.postDelayed(watch, 3000)
    }

    /** Until the page is there. */
    private fun waiting() = column(
        line(tool(R.drawable.back, "My computers") { finish() }, label(pc.name, 17, true).oneLine().wide().margin(left = 4)).apply { setPadding(dp(6), dp(6), dp(16), 0) },
        android.widget.ProgressBar(this).margin(top = 150),
        label("Looking for ${pc.name}", 17, true).apply { gravity = android.view.Gravity.CENTER }.margin(24, 22, 24),
        label("It has to be on, with ffs running, in the same Wi-Fi as this phone.", 14.5, false, R.color.dim)
            .apply { gravity = android.view.Gravity.CENTER }.margin(40, 8, 40),
    )

    private fun load(home: String) {
        if (isDestroyed || loaded) return
        thread {
            val there = runCatching { Link.greet(pc) }
            ui.post {
                if (isDestroyed) return@post
                val error = there.exceptionOrNull()
                if (error is Unknown) return@post unknown()
                if (there.isSuccess) {
                    loaded = true
                    web.loadUrl("$home/")
                }
                ui.postDelayed({ load(home) }, if (there.isSuccess) 5000 else 1500)
            }
        }
    }

    /** The page finds its way back by itself. This only notices that the phone was removed. */
    private val watch = object : Runnable {
        override fun run() {
            if (visible) thread {
                if (runCatching { Link.greet(pc) }.exceptionOrNull() is Unknown) ui.post(::unknown)
            }
            ui.postDelayed(this, 5000)
        }
    }

    private fun unknown() {
        if (isFinishing) return
        Toast.makeText(this, "${pc.name} no longer knows this phone. Pair it again.", Toast.LENGTH_LONG).show()
        finish()
    }

    // What the page asks the phone for

    private fun hear(said: JSONObject) {
        when (said.getString("do")) {
            "leave" -> finish()
            "buzz" -> web.buzz()
            "typing" -> web.type(said.getBoolean("on"), said.optBoolean("keyboard"))
            "copy" -> clipboard().setPrimaryClip(ClipData.newPlainText("ffs", said.getString("text")))
            "paste" -> tell("pasted", clipboard().primaryClip?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty())
            "ports" -> tellPorts()
            "localhost" -> openPort(said.getInt("port"), said.getString("path"))
            "closePort" -> {
                doors.remove(said.getInt("port"))?.close()
                tellPorts()
            }
            "open" -> openFile(said.getString("path"), said.getString("name"))
            "web" -> {
                val address = Uri.parse(said.getString("url"))
                if (address.scheme in listOf("http", "https", "mailto")) start(Intent(Intent.ACTION_VIEW, address), "No app can open this.")
            }
        }
    }

    private fun clipboard() = getSystemService(ClipboardManager::class.java)
    private fun tell(name: String, value: Any) = runCatching { reply?.postMessage(JSONObject().put(name, value).toString()) }
    private fun tellPorts() = tell("ports", JSONArray(doors.map { JSONObject().put("port", it.key).put("local", it.value.port) }))

    private fun openPort(port: Int, path: String) {
        if (port !in 1..65535) return
        val to = doors.getOrPut(port) { Link.tunnel(pc, port) }
        if (to.port != port) tell("toast", "$port is taken on this phone, so it is at ${to.port}.")
        tellPorts()
        startActivity(Intent(this, Page::class.java).putExtra("port", port).putExtra("path", path.takeIf { it.startsWith("/") } ?: "/"))
    }

    private fun openFile(path: String, name: String) = thread {
        val file = runCatching { Link.fetch(pc, path, name) }
        ui.post {
            if (isDestroyed) return@post
            file.onFailure { tell("toast", it.message ?: "The file did not arrive.") }.onSuccess {
                val kind = MimeTypeMap.getSingleton().getMimeTypeFromExtension(it.extension.lowercase()) ?: "application/octet-stream"
                val address = FileProvider.getUriForFile(this, "$packageName.files", it)
                val view = Intent(Intent.ACTION_VIEW).setDataAndType(address, kind).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                start(view, "No app on this phone opens ${it.extension.ifEmpty { "this kind of" }} files.")
            }
        }
    }

    private fun start(intent: Intent, without: String) = try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        tell("toast", without)
    }

    // Life

    override fun onStart() {
        super.onStart()
        visible = true
        Link.look(true)
        if (::web.isInitialized) web.onResume()
    }

    override fun onStop() {
        super.onStop()
        visible = false
        // Hidden pages let go of their session, so the computer has its own size again.
        if (::web.isInitialized) web.onPause()
        Link.look(false)
    }

    override fun onDestroy() {
        super.onDestroy()
        ui.removeCallbacksAndMessages(null)
        if (!::door.isInitialized) return
        door.close()
        web.destroy()
        doors.values.forEach { it.close() }
        doors.clear()
    }

    override fun onConfigurationChanged(now: android.content.res.Configuration) {
        super.onConfigurationChanged(now)
        web.setBackgroundColor(getColor(R.color.desk))
        show(all)
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (web.webChromeClient.let { it is Full && it.leave() }) return
        if (web.visibility != View.VISIBLE) return finish()
        web.evaluateJavascript("window.back ? window.back() : false") { if (it != "true") finish() }
    }

    /** Videos can have the whole screen. */
    private inner class Full : WebChromeClient() {
        private var shown: View? = null
        private var done: CustomViewCallback? = null

        override fun onShowCustomView(view: View, callback: CustomViewCallback) {
            leave()
            shown = view
            done = callback
            view.setBackgroundColor(android.graphics.Color.BLACK)
            (window.decorView as ViewGroup).fill(view)
            bars(false)
        }

        override fun onHideCustomView() {
            leave()
        }

        fun leave(): Boolean {
            val view = shown ?: return false
            shown = null
            (window.decorView as ViewGroup).removeView(view)
            done?.onCustomViewHidden()
            bars(true)
            return true
        }

        private fun bars(on: Boolean) {
            if (android.os.Build.VERSION.SDK_INT < 30) return
            window.insetsController?.run { if (on) show(WindowInsets.Type.systemBars()) else hide(WindowInsets.Type.systemBars()) }
        }
    }
}

/** While a terminal is open, what is typed goes there as it is. Web pages would correct words and hold them back. */
class Screen(context: Context) : WebView(context) {
    private var typing = false
    private val keyboard get() = context.getSystemService(InputMethodManager::class.java)

    fun type(on: Boolean, show: Boolean) {
        if (typing != on) {
            typing = on
            keyboard.restartInput(this)
        }
        if (on) requestFocus()
        if (on && show) keyboard.showSoftInput(this, 0)
        if (!on) keyboard.hideSoftInputFromWindow(windowToken, 0)
    }

    override fun onCheckIsTextEditor() = typing || super.onCheckIsTextEditor()

    override fun onCreateInputConnection(about: EditorInfo): InputConnection? {
        if (!typing) return super.onCreateInputConnection(about)
        about.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        about.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        about.initialSelStart = 0
        about.initialSelEnd = 0
        return Typed()
    }

    private inner class Typed : BaseInputConnection(this, false) {
        /** A word that a keyboard has not finished, for those that insist on it. */
        private var word = ""

        private fun send(text: String) {
            if (text.isNotEmpty()) evaluateJavascript("window.type && window.type(${JSONObject.quote(text)})", null)
        }

        override fun commitText(text: CharSequence, position: Int): Boolean {
            word = ""
            send(text.toString())
            return true
        }

        override fun setComposingText(text: CharSequence, position: Int): Boolean {
            word = text.toString()
            return true
        }

        override fun finishComposingText(): Boolean {
            send(word)
            word = ""
            return true
        }

        override fun deleteSurroundingText(before: Int, after: Int): Boolean {
            send("\u007f".repeat(before.coerceIn(0, 100)))
            return true
        }

        override fun performEditorAction(action: Int): Boolean {
            send("\n")
            return true
        }

        override fun sendKeyEvent(event: KeyEvent): Boolean {
            val text = when (event.keyCode) {
                KeyEvent.KEYCODE_DEL -> "\u007f"
                KeyEvent.KEYCODE_ENTER -> "\n"
                else -> event.unicodeChar.takeIf { it > 0 }?.let { String(Character.toChars(it)) } ?: return super.sendKeyEvent(event)
            }
            if (event.action == KeyEvent.ACTION_DOWN) send(text)
            return true
        }
    }
}
