// The look of the app, the same as that of ffs. Views are made here instead of in layout files.

package dev.ffs.remote

import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.Window
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView

fun Context.dp(value: Number) = (value.toFloat() * resources.displayMetrics.density + 0.5f).toInt()
val Context.isDark get() = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

private var medium: Typeface? = null
private var semibold: Typeface? = null
fun Context.font(strong: Boolean): Typeface = if (strong) {
    semibold ?: Typeface.createFromAsset(assets, "InstrumentSans-SemiBold.ttf").also { semibold = it }
} else {
    medium ?: Typeface.createFromAsset(assets, "InstrumentSans-Medium.ttf").also { medium = it }
}

fun Context.round(color: Int, radius: Number, line: Int = 0) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = dp(radius).toFloat()
    if (line != 0) setStroke(dp(1), line)
}

/** Shows where it was touched. */
fun Context.pressable(face: Drawable, radius: Number) =
    RippleDrawable(ColorStateList.valueOf(getColor(R.color.fg) and 0x22ffffff), face, round(Color.WHITE, radius))

fun Context.label(text: CharSequence, size: Number, strong: Boolean = false, color: Int = R.color.fg) = TextView(this).apply {
    this.text = text
    textSize = size.toFloat()
    typeface = font(strong)
    setTextColor(getColor(color))
    includeFontPadding = false
    setLineSpacing(0f, 1.18f)
}

fun TextView.oneLine() = apply {
    isSingleLine = true
    ellipsize = TextUtils.TruncateAt.END
}

fun Context.image(id: Int, color: Int? = R.color.dim) = ImageView(this).apply {
    setImageResource(id)
    if (color != null) imageTintList = ColorStateList.valueOf(getColor(color))
}

fun Context.tool(id: Int, name: String, act: () -> Unit) = image(id).apply {
    contentDescription = name
    scaleType = ImageView.ScaleType.CENTER
    background = pressable(round(Color.TRANSPARENT, 14), 14)
    setOnClickListener { act() }
    layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
}

fun Context.button(text: String, quiet: Boolean = false, act: () -> Unit) =
    label(text, 15.5, true, if (quiet) R.color.fg else R.color.on).apply {
        gravity = Gravity.CENTER
        minHeight = dp(54)
        setPadding(dp(20), 0, dp(20), 0)
        background = pressable(round(getColor(if (quiet) R.color.veil else R.color.fg), 16), 16)
        isClickable = true
        isFocusable = true
        setOnClickListener { act() }
    }

fun Context.field(hint: String) = EditText(this).apply {
    this.hint = hint
    textSize = 16f
    typeface = Typeface.MONOSPACE
    setTextColor(getColor(R.color.fg))
    setHintTextColor(getColor(R.color.dim))
    background = round(getColor(R.color.field), 14, getColor(R.color.line))
    setPadding(dp(16), dp(14), dp(16), dp(14))
}

fun Context.column(vararg inside: View) = LinearLayout(this).apply {
    orientation = LinearLayout.VERTICAL
    inside.forEach { addView(it, it.layoutParams ?: LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)) }
}

fun Context.line(vararg inside: View) = LinearLayout(this).apply {
    gravity = Gravity.CENTER_VERTICAL
    inside.forEach(::addView)
}

fun <V : View> V.margin(left: Number = 0, top: Number = 0, right: Number = 0, bottom: Number = 0): V {
    val old = layoutParams
    val now = LinearLayout.LayoutParams(old?.width ?: MATCH_PARENT, old?.height ?: WRAP_CONTENT)
    now.setMargins(context.dp(left), context.dp(top), context.dp(right), context.dp(bottom))
    (old as? LinearLayout.LayoutParams)?.let { now.weight = it.weight }
    layoutParams = now
    return this
}

fun <V : View> V.wide(weight: Float = 1f): V = apply { layoutParams = LinearLayout.LayoutParams(0, WRAP_CONTENT, weight) }
fun View.buzz() = performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)

/** Shows it below the bars of the system and above the keyboard. */
fun Activity.show(content: View, color: Int = R.color.desk) {
    content.setBackgroundColor(getColor(color))
    setContentView(content)
    window.keepClear(content)
}

private fun Window.keepClear(content: View) {
    val all = decorView
    if (Build.VERSION.SDK_INT >= 30) {
        setDecorFitsSystemWindows(false)
        content.setOnApplyWindowInsetsListener { view, insets ->
            val kinds = WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime()
            insets.getInsets(kinds).let { view.setPadding(it.left, it.top, it.right, it.bottom) }
            WindowInsets.CONSUMED
        }
        val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        all.post { insetsController?.setSystemBarsAppearance(if (context.isDark) 0 else light, light) }
    } else {
        @Suppress("DEPRECATION")
        all.systemUiVisibility = if (context.isDark) 0 else View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        content.fitsSystemWindows = true
    }
}

/** A sheet from the bottom. */
fun Activity.sheet(vararg inside: View): Dialog {
    val paper = column(*inside).apply {
        background = GradientDrawable().apply {
            setColor(getColor(R.color.desk))
            val r = dp(28).toFloat()
            cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
        }
        setPadding(dp(22), dp(26), dp(22), dp(24))
    }
    return Dialog(this).apply {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setContentView(android.widget.ScrollView(this@sheet).apply { addView(paper) })
        window?.apply {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            setLayout(minOf(resources.displayMetrics.widthPixels, dp(560)), WRAP_CONTENT)
            setGravity(Gravity.BOTTOM)
            setDimAmount(0.4f)
            setWindowAnimations(android.R.style.Animation_InputMethod)
            // Above the keyboard, and down to the edge without one.
            setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            if (Build.VERSION.SDK_INT >= 30) {
                attributes = attributes.apply { fitInsetsTypes = WindowInsets.Type.statusBars() or WindowInsets.Type.ime() }
                paper.setOnApplyWindowInsetsListener { view, insets ->
                    val below = insets.getInsets(WindowInsets.Type.navigationBars()).bottom
                    view.setPadding(dp(22), dp(26), dp(22), dp(24) + below)
                    insets
                }
            }
        }
        setOwnerActivity(this@sheet)
        show()
    }
}

fun ViewGroup.fill(view: View) = addView(view, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
