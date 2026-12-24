// My computers: the paired ones, and a way to pair one more.

package dev.ffs.remote

import android.app.Activity
import android.app.Dialog
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.text.format.DateUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

class Main : Activity() {
    private enum class State { LOOKING, ONLINE, OFFLINE, UNKNOWN }

    private val ui = Handler(Looper.getMainLooper())
    private val states = ConcurrentHashMap<String, State>()
    private val asking = ConcurrentHashMap.newKeySet<String>()
    private lateinit var list: LinearLayout
    private var visible = false

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        Link.start(this)
        list = column()
        val face = image(R.drawable.face, null).apply { layoutParams = LinearLayout.LayoutParams(dp(38), dp(38)) }
        val head = line(face, label("My computers", 26, true).wide().margin(left = 14))
        val page = column(head.margin(4, 22, 4, 20), list).apply { setPadding(dp(18), 0, dp(18), dp(12)) }
        val pair = button("Pair a computer") { startActivityForResult(Intent(this, Scan::class.java), 1) }
        val all = column()
        all.addView(ScrollView(this).apply { addView(page) }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        all.addView(pair.margin(18, 10, 18, 18))
        show(all)
        if (Link.saved().size == 1 && saved == null) enter(Link.saved()[0])
    }

    override fun onStart() {
        super.onStart()
        visible = true
        Link.look(true)
        states.clear()
        draw()
        round.run()
    }

    override fun onStop() {
        super.onStop()
        visible = false
        ui.removeCallbacks(round)
        // The next screen may have started it again already, and goes on looking.
        if (!Computer.visible) Link.look(false)
    }

    /** Asks every computer whether it is there. */
    private val round = object : Runnable {
        override fun run() {
            for (pc in Link.saved()) if (asking.add(pc.id)) thread {
                val now = try {
                    Link.greet(pc)
                    State.ONLINE
                } catch (_: Unknown) {
                    State.UNKNOWN
                } catch (_: Exception) {
                    State.OFFLINE
                }
                asking.remove(pc.id)
                ui.post { if (states.put(pc.id, now) != now && visible) draw() }
            }
            ui.postDelayed(this, 4000)
        }
    }

    private fun draw() {
        list.removeAllViews()
        val all = Link.saved()
        for (pc in all) list.addView(card(pc).margin(bottom = 12))
        if (all.isEmpty()) list.addView(welcome())
    }

    private fun card(pc: Pc): View {
        val state = states[pc.id] ?: State.LOOKING
        val online = state == State.ONLINE
        val about = when (state) {
            State.LOOKING -> "Looking for it"
            State.ONLINE -> "Online"
            State.UNKNOWN -> "It no longer knows this phone"
            State.OFFLINE -> "Offline, seen " + DateUtils.getRelativeTimeSpanString(pc.seen).toString().replaceFirstChar { it.lowercase() }
        }
        val dot = View(this).apply {
            background = round(getColor(if (online) R.color.green else if (state == State.UNKNOWN) R.color.red else R.color.dim), 4)
            alpha = if (state == State.LOOKING) 0.4f else 1f
            layoutParams = LinearLayout.LayoutParams(dp(8), dp(8))
        }
        val badge = image(R.drawable.computer, if (online) R.color.fg else R.color.dim).apply {
            background = round(getColor(R.color.veil), 14)
            setPadding(dp(12), dp(12), dp(12), dp(12))
            layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        }
        val words = column(
            label(pc.name, 17.5, true).oneLine(),
            line(dot, label(about, 13.5, false, R.color.dim).oneLine().wide().margin(left = 8)).margin(top = 5),
        )
        return line(badge, words.wide().margin(left = 14), tool(R.drawable.more, "More about ${pc.name}") { more(pc) }).apply {
            setPadding(dp(16), dp(16), dp(6), dp(16))
            background = pressable(round(getColor(R.color.bg), 20, if (isDark) getColor(R.color.line) else 0), 20)
            elevation = if (isDark) 0f else dp(1.5).toFloat()
            isClickable = true
            isFocusable = true
            setOnClickListener { if (state == State.UNKNOWN) more(pc) else enter(pc) }
        }
    }

    private fun welcome(): View {
        val steps = listOf(
            "On your computer, open ffs and run" to "ffs remote on",
            "Scan the code that it shows" to null,
            "Allow this phone at the computer" to null,
        )
        val card = column().apply {
            background = round(getColor(R.color.bg), 22, if (isDark) getColor(R.color.line) else 0)
            setPadding(dp(20), dp(8), dp(20), dp(20))
        }
        steps.forEachIndexed { i, (text, command) ->
            val number = label("${i + 1}", 14, true).apply {
                gravity = Gravity.CENTER
                background = round(getColor(R.color.veil), 10)
                layoutParams = LinearLayout.LayoutParams(dp(32), dp(32))
            }
            val words = column(label(text, 15.5))
            if (command != null) words.addView(label(command, 14.5).apply {
                typeface = android.graphics.Typeface.MONOSPACE
                background = round(getColor(R.color.veil), 8)
                setPadding(dp(10), dp(7), dp(10), dp(7))
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(8) })
            card.addView(line(number, words.wide().margin(left = 14)).margin(top = 14))
        }
        val about = label("Your coding agents, files and pages, from the computer to your phone. Both have to be in the same Wi-Fi. Nothing goes through the internet.", 15, false, R.color.dim)
        return column(about.margin(4, 0, 4, 20), card)
    }

    private fun more(pc: Pc) {
        lateinit var dialog: Dialog
        val address = field("192.168.1.20").apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setText(pc.place.replace('/', ':'))
        }
        dialog = sheet(
            label(pc.name, 21, true),
            label("The phone finds it by itself. In a network that does not allow that, type its address. ffs shows it in its settings, under Phone.", 14.5, false, R.color.dim).margin(top = 8, bottom = 16),
            address,
            button("Save the address") {
                val typed = address.text.toString()
                if (place(typed) == null) address.error = "Like 192.168.1.20" else {
                    Link.save(pc.copy(place = typed.trim()))
                    states.remove(pc.id)
                    draw()
                    dialog.dismiss()
                }
            }.margin(top = 12),
            button("Forget this computer", true) {
                Link.forget(pc)
                draw()
                dialog.dismiss()
            }.margin(top = 10),
        )
    }

    private fun enter(pc: Pc) = startActivity(Intent(this, Computer::class.java).putExtra("id", pc.id))

    // Pairing

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        val text = data?.getStringExtra("code") ?: return
        val invitation = Invitation.parse(text)
        if (invitation == null) {
            sheet(label("This is not a code of ffs", 21, true), label("On your computer, run: ffs remote on", 15, false, R.color.dim).margin(top = 8))
        } else {
            pair(invitation, invitation.places)
        }
    }

    private fun pair(invitation: Invitation, places: List<String>) {
        val title = label("Looking for the computer", 21, true)
        val about = label("Both have to be in the same Wi-Fi.", 15, false, R.color.dim)
        val number = label("", 40, true).apply {
            gravity = Gravity.CENTER
            letterSpacing = 0.04f
            background = round(getColor(R.color.veil), 18)
            setPadding(0, dp(22), 0, dp(22))
            visibility = View.GONE
        }
        val busy = ProgressBar(this).apply { layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, dp(32)) }
        val dialog = sheet(title, about.margin(top = 8, bottom = 18), number.margin(bottom = 18), busy)
        dialog.setCanceledOnTouchOutside(false)
        thread {
            var answered = false
            try {
                val pc = Link.pair(invitation, places) { digits ->
                    answered = true
                    ui.post {
                        title.text = "Allow it on the computer"
                        about.text = "ffs asks there whether this phone may connect. It has to show the same number:"
                        number.text = digits
                        number.visibility = View.VISIBLE
                    }
                }
                ui.post {
                    if (isDestroyed) return@post
                    dialog.dismiss()
                    draw()
                    enter(pc)
                }
            } catch (e: Exception) {
                ui.post {
                    if (isDestroyed || !dialog.isShowing) return@post
                    dialog.dismiss()
                    // An answer of the computer is a sentence, everything else means that it was not reached.
                    val said = e.message.takeIf { answered || e.javaClass == IOException::class.java && e.cause == null }
                    if (said != null) sheet(label("Not paired", 21, true), label(said, 15, false, R.color.dim).margin(top = 8)) else unreachable(invitation)
                }
            }
        }
    }

    private fun unreachable(invitation: Invitation) {
        lateinit var dialog: Dialog
        val address = field("192.168.1.20").apply { inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI }
        invitation.places.firstOrNull()?.let(address::setText)
        dialog = sheet(
            label("The computer does not answer", 21, true),
            label(
                "Is the phone in the same Wi-Fi? Guest networks often keep devices apart. On Windows, ffs also has to be allowed " +
                    "in the firewall: Windows Security, Firewall, Allow an app.\n\nIf the computer has another address, type it here.",
                15, false, R.color.dim,
            ).margin(top = 8, bottom = 16),
            address,
            button("Try again") {
                val typed = address.text.toString()
                if (place(typed) == null) address.error = "Like 192.168.1.20" else {
                    dialog.dismiss()
                    pair(invitation, listOf(typed.trim()) + invitation.places)
                }
            }.margin(top = 12),
        )
    }
}
