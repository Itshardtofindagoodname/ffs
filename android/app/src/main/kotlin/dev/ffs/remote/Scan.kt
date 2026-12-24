// Reads the code that ffs shows.

package dev.ffs.remote

import android.Manifest
import android.app.Activity
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.LinearLayout
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeCallback
import com.journeyapps.barcodescanner.BarcodeResult
import com.journeyapps.barcodescanner.BarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory

class Scan : Activity() {
    private lateinit var camera: BarcodeView
    private lateinit var about: android.widget.TextView

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        camera = BarcodeView(this).apply { decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE)) }
        camera.decodeContinuous(object : BarcodeCallback {
            override fun barcodeResult(result: BarcodeResult) {
                // Other codes that are in the picture do not end it.
                if (Invitation.parse(result.text) != null) done(result.text)
            }
        })
        val back = tool(R.drawable.back, "Back") { finish() }.apply {
            imageTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
        }
        about = label("Point it at the code that ffs shows", 16, true).apply {
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
        }
        val paste = button("Paste a code instead") { type() }.apply {
            background = pressable(round(0x33ffffff, 16), 16)
            setTextColor(Color.WHITE)
        }
        val bottom = column(about, paste.margin(top = 20))
        val front = FrameLayout(this).apply {
            addView(back, FrameLayout.LayoutParams(dp(48), dp(48)).apply { setMargins(dp(8), dp(8), 0, 0) })
            addView(bottom, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM).apply { setMargins(dp(24), 0, dp(24), dp(28)) })
        }
        val all = FrameLayout(this)
        all.fill(camera)
        all.fill(Finder(this))
        all.fill(front)
        setContentView(all)
        all.setBackgroundColor(Color.BLACK)
        @Suppress("DEPRECATION")
        all.setOnApplyWindowInsetsListener { _, insets ->
            front.setPadding(0, insets.systemWindowInsetTop, 0, insets.systemWindowInsetBottom)
            insets
        }
        if (!allowed()) requestPermissions(arrayOf(Manifest.permission.CAMERA), 1)
    }

    private fun allowed() = checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    override fun onRequestPermissionsResult(request: Int, names: Array<out String>, results: IntArray) {
        if (allowed()) camera.resume() else about.text = "Without the camera, copy the line that ffs prints below its code, and paste it here"
    }

    override fun onResume() {
        super.onResume()
        if (allowed()) camera.resume()
    }

    override fun onPause() {
        super.onPause()
        camera.pause()
    }

    private fun done(text: String) {
        camera.pause()
        window.decorView.buzz()
        setResult(RESULT_OK, Intent().putExtra("code", text))
        finish()
    }

    private fun type() {
        val copied = getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
        val input = field("ffs-remote:1:...").apply { if (Invitation.parse(copied) != null) setText(copied.trim()) }
        sheet(
            label("Paste a code", 21, true),
            label("ffs remote on prints it in the shell, below the picture.", 15, false, R.color.dim).margin(top = 8, bottom = 16),
            input,
            button("Pair") { if (Invitation.parse(input.text.toString()) != null) done(input.text.toString()) else input.error = "It starts with ffs-remote:1:" }.margin(top = 12),
        )
    }

    /** Dims everything but a square in the middle. */
    private class Finder(context: Activity) : View(context) {
        private val shade = Paint().apply { color = 0x99000000.toInt() }
        private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeWidth = context.dp(4).toFloat()
        }

        override fun onDraw(canvas: Canvas) {
            val side = minOf(width, height) * 0.68f
            val radius = context.dp(32).toFloat()
            val top = (height - side) * 0.4f
            val hole = RectF((width - side) / 2, top, (width + side) / 2, top + side)
            canvas.save()
            canvas.clipOutPath(Path().apply { addRoundRect(hole, radius, radius, Path.Direction.CW) })
            canvas.drawPaint(shade)
            canvas.restore()
            // Only the corners.
            val long = side * 0.16f
            for ((x, y, angle) in listOf(Triple(hole.left, hole.top, 0f), Triple(hole.right, hole.top, 90f), Triple(hole.right, hole.bottom, 180f), Triple(hole.left, hole.bottom, 270f))) {
                canvas.save()
                canvas.translate(x, y)
                canvas.rotate(angle)
                canvas.drawPath(Path().apply {
                    moveTo(0f, radius + long)
                    lineTo(0f, radius)
                    arcTo(RectF(0f, 0f, 2 * radius, 2 * radius), 180f, 90f)
                    lineTo(radius + long, 0f)
                }, edge)
                canvas.restore()
            }
        }
    }
}
