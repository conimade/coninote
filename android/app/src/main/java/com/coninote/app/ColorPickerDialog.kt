package com.coninote.app

import android.app.AlertDialog
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.Typeface
import android.view.MotionEvent
import android.view.View
import androidx.appcompat.app.AppCompatActivity
import java.util.Locale
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.roundToInt

/** Persistent recent colour list shared by the text / background pickers. */
internal object RecentColors {
    private const val MAX_RECENTS = 32
    private const val PREFS_NAME = "coninote_color_picker"
    private const val KEY_RECENTS = "recent_colors"
    private val defaults = intArrayOf(
        0xFF0A1FFF.toInt(), 0xFFFFFF00.toInt(), 0xFF0B1A45.toInt(), 0xFFFFFFFF.toInt(),
        0xFFFF3B30.toInt(), 0xFF1C1C1E.toInt(), 0xFF8B5A2B.toInt(), 0xFFF27D72.toInt(),
        0xFFF4A6A6.toInt(), 0xFFF5821F.toInt(), 0xFF4B2BFF.toInt(), 0xFF3B2416.toInt()
    )
    private val items = ArrayList<Int>()
    private var prefs: SharedPreferences? = null
    private var loaded = false

    fun ensureLoaded(context: Context) {
        if (loaded) return
        loaded = true
        val p = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs = p
        val raw = p.getString(KEY_RECENTS, null)
        if (raw != null) {
            raw.split(',').forEach { token ->
                val v = token.trim().toLongOrNull(16) ?: return@forEach
                val c = (v.toInt() and 0x00FFFFFF) or 0xFF000000.toInt()
                if (!items.contains(c) && items.size < MAX_RECENTS) items.add(c)
            }
        }
        if (items.isEmpty()) defaults.forEach { items.add(it) }
    }

    fun snapshot(): List<Int> = items.toList()

    fun add(color: Int) {
        items.remove(color)
        items.add(0, color)
        while (items.size > MAX_RECENTS) items.removeAt(items.size - 1)
        val encoded = items.joinToString(",") { String.format(Locale.US, "%08X", it) }
        prefs?.edit()?.putString(KEY_RECENTS, encoded)?.apply()
    }
}

/**
 * Apple-style colour picker matching the Windows implementation:
 * segmented Grid / Wheel / Sliders control, hue ring + saturation/value square,
 * RGB sliders and recent colours.
 */
internal class ColorPickerView(context: Context) : View(context) {
    var palette: List<Int> = emptyList()
        set(value) {
            field = value
            invalidate()
        }
    var onImmediatePick: ((Int) -> Unit)? = null

    private val u = resources.displayMetrics.density
    private fun dp(v: Float): Float = v * u

    companion object {
        private const val MODE_GRID = 0
        private const val MODE_WHEEL = 1
        private const val MODE_SLIDERS = 2
        private const val DRAG_NONE = 0
        private const val DRAG_HUE = 1
        private const val DRAG_SV = 2
        private const val DRAG_SLIDER = 3
    }

    private var mode = MODE_WHEEL
    private var h = 225f
    private var s = 1f
    private var v = 1f
    private var drag = DRAG_NONE
    private var dragChannel = 0

    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG)

    init {
        RecentColors.ensureLoaded(context)
    }

    private val textPrimary = Color.parseColor("#1D1D1F")
    private val textSecondary = Color.parseColor("#6E6E73")
    private val hair = Color.parseColor("#E2E2E7")
    private val pillBg = Color.parseColor("#ECECF0")

    val currentColor: Int
        get() = hsvToColor(h, s, v)

    fun setColor(color: Int) {
        val hsv = colorToHsv(color)
        h = hsv[0]
        s = hsv[1]
        v = hsv[2]
        invalidate()
    }

    private fun hsvToColor(hh: Float, ss: Float, vv: Float): Int =
        Color.HSVToColor(floatArrayOf(((hh % 360f) + 360f) % 360f, ss.coerceIn(0f, 1f), vv.coerceIn(0f, 1f)))

    private fun colorToHsv(color: Int): FloatArray {
        val out = FloatArray(3)
        Color.colorToHSV(color, out)
        return out
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val measured = MeasureSpec.getSize(widthMeasureSpec)
        val w = if (measured > 0) measured else dp(300f).roundToInt()
        setMeasuredDimension(w, dp(507f).roundToInt())
    }

    private class Geo(
        val w: Float,
        val u: Float,
        val curCx: Float,
        val curCy: Float,
        val curR: Float,
        val dropCx: Float,
        val dropCy: Float,
        val tabsBg: RectF,
        val tabs: Array<RectF>,
        val content: RectF,
        val wheelCx: Float,
        val wheelCy: Float,
        val outerR: Float,
        val innerR: Float,
        val ringW: Float,
        val sv: RectF,
        val trackX1: Float,
        val trackX2: Float,
        val sliderY: FloatArray,
        val recents: Array<RectF>
    )

    private fun geometry(w: Float): Geo {
        val margin = dp(16f)
        val contentW = (w - margin * 2f).coerceAtLeast(0f)
        val content = RectF(margin, dp(98f), w - margin, dp(328f))
        val wheelCx = w * 0.5f
        val wheelCy = content.centerY()
        val outerR = dp(112f)
        val ringW = dp(22f)
        val innerR = outerR - ringW
        val svSide = dp(120f)
        val sv = RectF(
            wheelCx - svSide * 0.5f, wheelCy - svSide * 0.5f,
            wheelCx + svSide * 0.5f, wheelCy + svSide * 0.5f
        )
        val tabW = contentW / 3f
        val tabs = Array(3) { i ->
            RectF(margin + i * tabW, dp(58f), margin + (i + 1) * tabW, dp(88f))
        }
        val gap = dp(4f)
        val cell = ((contentW - gap * 7f) / 8f).coerceAtLeast(dp(16f))
        val rowGap = dp(5f)
        val recents = Array(32) { i ->
            val cx = i % 8
            val cy = i / 8
            val x = margin + cx * (cell + gap)
            val y = dp(356f) + cy * (cell + rowGap)
            RectF(x, y, x + cell, y + cell)
        }
        return Geo(
            w = w,
            u = u,
            curCx = margin + dp(14f),
            curCy = dp(32f),
            curR = dp(13f),
            dropCx = w - margin - dp(14f),
            dropCy = dp(32f),
            tabsBg = RectF(margin, dp(58f), w - margin, dp(88f)),
            tabs = tabs,
            content = content,
            wheelCx = wheelCx,
            wheelCy = wheelCy,
            outerR = outerR,
            innerR = innerR,
            ringW = ringW,
            sv = sv,
            trackX1 = dp(42f),
            trackX2 = (w - margin - dp(46f)).coerceAtLeast(dp(42f) + dp(40f)),
            sliderY = floatArrayOf(dp(150f), dp(213f), dp(276f)),
            recents = recents
        )
    }

    private fun gridSwatchRects(g: Geo): List<RectF> {
        val count = palette.size
        if (count == 0) return emptyList()
        val cols = 4
        val rows = (count + cols - 1) / cols
        val sw = dp(46f)
        val gap = dp(14f)
        val totalW = cols * sw + (cols - 1) * gap
        val totalH = rows * sw + (rows - 1) * gap
        val x0 = g.content.left + (g.content.width() - totalW) * 0.5f
        val y0 = g.content.top + (g.content.height() - totalH) * 0.5f
        return List(count) { i ->
            val cx = i % cols
            val cy = i / cols
            val x = x0 + cx * (sw + gap)
            val y = y0 + cy * (sw + gap)
            RectF(x, y, x + sw, y + sw)
        }
    }

    private fun centerText(canvas: Canvas, text: String, cx: Float, cy: Float, size: Float, color: Int, bold: Boolean) {
        textPaint.textSize = size
        textPaint.color = color
        textPaint.typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        textPaint.textAlign = Paint.Align.CENTER
        val fm = textPaint.fontMetrics
        canvas.drawText(text, cx, cy - (fm.ascent + fm.descent) * 0.5f, textPaint)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val g = geometry(width.toFloat())
        canvas.drawColor(Color.WHITE)

        // Current colour circle (tap to apply).
        fill.color = currentColor
        canvas.drawCircle(g.curCx, g.curCy, g.curR, fill)
        stroke.color = hair
        stroke.strokeWidth = dp(1f)
        canvas.drawCircle(g.curCx, g.curCy, g.curR, stroke)
        drawDropper(canvas, g.dropCx, g.dropCy)

        // Segmented control.
        fill.color = pillBg
        canvas.drawRoundRect(g.tabsBg, dp(10f), dp(10f), fill)
        val labels = arrayOf("Grid", "Wheel", "Sliders")
        for (i in 0 until 3) {
            val r = g.tabs[i]
            if (mode == i) {
                val pill = RectF(r.left + dp(2f), r.top + dp(2f), r.right - dp(2f), r.bottom - dp(2f))
                fill.color = Color.WHITE
                canvas.drawRoundRect(pill, dp(8f), dp(8f), fill)
                stroke.color = Color.argb(28, 0, 0, 0)
                stroke.strokeWidth = dp(1f)
                canvas.drawRoundRect(pill, dp(8f), dp(8f), stroke)
                centerText(canvas, labels[i], r.centerX(), r.centerY(), dp(13f), textPrimary, true)
            } else {
                centerText(canvas, labels[i], r.centerX(), r.centerY(), dp(13f), textSecondary, false)
            }
        }

        when (mode) {
            MODE_GRID -> drawGrid(canvas, g)
            MODE_WHEEL -> drawWheel(canvas, g)
            else -> drawSliders(canvas, g)
        }

        // Recent colours.
        textPaint.textSize = dp(13f)
        textPaint.color = textSecondary
        textPaint.typeface = Typeface.DEFAULT
        textPaint.textAlign = Paint.Align.LEFT
        val fm = textPaint.fontMetrics
        canvas.drawText("Recent colors", dp(16f), dp(343f) - (fm.ascent + fm.descent) * 0.5f, textPaint)
        val recent = RecentColors.snapshot()
        for (i in g.recents.indices) {
            val r = g.recents[i]
            val c = recent.getOrNull(i)
            if (c != null) {
                fill.color = c
                canvas.drawRoundRect(r, dp(6f), dp(6f), fill)
                stroke.color = hair
                stroke.strokeWidth = dp(1f)
                canvas.drawRoundRect(r, dp(6f), dp(6f), stroke)
            } else {
                stroke.color = Color.parseColor("#EEEEF1")
                stroke.strokeWidth = dp(1f)
                canvas.drawRoundRect(r, dp(6f), dp(6f), stroke)
            }
        }
    }

    private fun drawDropper(canvas: Canvas, cx: Float, cy: Float) {
        stroke.color = textSecondary
        stroke.strokeWidth = dp(1.8f)
        stroke.strokeCap = Paint.Cap.ROUND
        canvas.drawLine(cx - dp(6f), cy + dp(6f), cx + dp(4f), cy - dp(4f), stroke)
        canvas.drawLine(cx - dp(6f), cy + dp(6f), cx - dp(4f), cy + dp(2f), stroke)
        fill.color = textSecondary
        canvas.drawCircle(cx + dp(4f), cy - dp(4f), dp(3.5f), fill)
        stroke.strokeCap = Paint.Cap.BUTT
    }

    private fun drawGrid(canvas: Canvas, g: Geo) {
        val rects = gridSwatchRects(g)
        for (i in rects.indices) {
            val r = rects[i]
            fill.color = palette[i]
            canvas.drawRoundRect(r, dp(11f), dp(11f), fill)
            stroke.color = hair
            stroke.strokeWidth = dp(1f)
            canvas.drawRoundRect(r, dp(11f), dp(11f), stroke)
        }
    }

    private fun drawWheel(canvas: Canvas, g: Geo) {
        // Hue ring.
        val midR = (g.outerR + g.innerR) * 0.5f
        val colors = IntArray(73) { i -> hsvToColor((i * 5f) % 360f, 1f, 1f) }
        val pos = FloatArray(73) { i -> i / 72f }
        stroke.shader = SweepGradient(g.wheelCx, g.wheelCy, colors, pos)
        stroke.strokeWidth = g.ringW
        stroke.color = Color.WHITE
        canvas.drawCircle(g.wheelCx, g.wheelCy, midR, stroke)
        stroke.shader = null

        // Saturation / value square.
        val path = Path()
        val radius = dp(10f)
        path.addRoundRect(g.sv, radius, radius, Path.Direction.CW)
        val save = canvas.save()
        canvas.clipPath(path)
        fill.shader = LinearGradient(
            g.sv.left, 0f, g.sv.right, 0f,
            Color.WHITE, hsvToColor(h, 1f, 1f), Shader.TileMode.CLAMP
        )
        canvas.drawRect(g.sv, fill)
        fill.shader = LinearGradient(
            0f, g.sv.top, 0f, g.sv.bottom,
            0x00000000, 0xFF000000.toInt(), Shader.TileMode.CLAMP
        )
        canvas.drawRect(g.sv, fill)
        fill.shader = null
        canvas.restoreToCount(save)
        stroke.shader = null
        stroke.color = Color.argb(36, 0, 0, 0)
        stroke.strokeWidth = dp(1f)
        canvas.drawRoundRect(g.sv, radius, radius, stroke)

        // Hue marker.
        val ang = Math.toRadians(h.toDouble())
        val hx = g.wheelCx + kotlin.math.cos(ang).toFloat() * midR
        val hy = g.wheelCy + kotlin.math.sin(ang).toFloat() * midR
        fill.color = hsvToColor(h, 1f, 1f)
        canvas.drawCircle(hx, hy, dp(8f), fill)
        stroke.color = Color.argb(70, 0, 0, 0)
        stroke.strokeWidth = dp(1f)
        canvas.drawCircle(hx, hy, dp(8.5f), stroke)
        stroke.color = Color.WHITE
        stroke.strokeWidth = dp(2.5f)
        canvas.drawCircle(hx, hy, dp(7f), stroke)

        // SV marker.
        val sx = g.sv.left + s * g.sv.width()
        val sy = g.sv.top + (1f - v) * g.sv.height()
        fill.color = currentColor
        canvas.drawCircle(sx, sy, dp(6.5f), fill)
        stroke.color = Color.argb(80, 0, 0, 0)
        stroke.strokeWidth = dp(1f)
        canvas.drawCircle(sx, sy, dp(7.5f), stroke)
        stroke.color = Color.WHITE
        stroke.strokeWidth = dp(2.5f)
        canvas.drawCircle(sx, sy, dp(6.5f), stroke)
    }

    private fun drawSliders(canvas: Canvas, g: Geo) {
        val cur = currentColor
        val r = Color.red(cur)
        val gr = Color.green(cur)
        val b = Color.blue(cur)
        val vals = intArrayOf(r, gr, b)
        val labels = arrayOf("R", "G", "B")
        for (i in 0 until 3) {
            val cy = g.sliderY[i]
            // Label
            textPaint.textSize = dp(13f)
            textPaint.color = textPrimary
            textPaint.typeface = Typeface.DEFAULT_BOLD
            textPaint.textAlign = Paint.Align.LEFT
            val fm = textPaint.fontMetrics
            canvas.drawText(labels[i], dp(16f), cy - (fm.ascent + fm.descent) * 0.5f, textPaint)

            // Gradient track.
            val startC: Int
            val endC: Int
            when (i) {
                0 -> {
                    startC = Color.rgb(0, gr, b)
                    endC = Color.rgb(255, gr, b)
                }
                1 -> {
                    startC = Color.rgb(r, 0, b)
                    endC = Color.rgb(r, 255, b)
                }
                else -> {
                    startC = Color.rgb(r, gr, 0)
                    endC = Color.rgb(r, gr, 255)
                }
            }
            stroke.strokeWidth = dp(10f)
            stroke.strokeCap = Paint.Cap.ROUND
            stroke.shader = LinearGradient(
                g.trackX1, 0f, g.trackX2, 0f, startC, endC, Shader.TileMode.CLAMP
            )
            canvas.drawLine(g.trackX1, cy, g.trackX2, cy, stroke)
            stroke.shader = null
            stroke.strokeCap = Paint.Cap.BUTT

            // Thumb.
            val frac = vals[i] / 255f
            val tx = g.trackX1 + frac * (g.trackX2 - g.trackX1)
            fill.color = Color.WHITE
            canvas.drawCircle(tx, cy, dp(9f), fill)
            stroke.color = Color.rgb(174, 174, 178)
            stroke.strokeWidth = dp(1.5f)
            canvas.drawCircle(tx, cy, dp(9f), stroke)

            // Value.
            textPaint.textSize = dp(13f)
            textPaint.color = textSecondary
            textPaint.typeface = Typeface.DEFAULT
            textPaint.textAlign = Paint.Align.RIGHT
            canvas.drawText(vals[i].toString(), g.w - dp(16f), cy - (fm.ascent + fm.descent) * 0.5f, textPaint)
        }
    }

    private fun applyHue(g: Geo, x: Float, y: Float) {
        var ang = Math.toDegrees(Math.atan2((y - g.wheelCy).toDouble(), (x - g.wheelCx).toDouble())).toFloat()
        if (ang < 0f) ang += 360f
        h = ang
    }

    private fun applySv(g: Geo, x: Float, y: Float) {
        s = ((x - g.sv.left) / g.sv.width()).coerceIn(0f, 1f)
        v = (1f - (y - g.sv.top) / g.sv.height()).coerceIn(0f, 1f)
    }

    private fun applySlider(g: Geo, ch: Int, x: Float) {
        val f = ((x - g.trackX1) / (g.trackX2 - g.trackX1)).coerceIn(0f, 1f)
        val value = (f * 255f).roundToInt()
        val cur = currentColor
        val nr = if (ch == 0) value else Color.red(cur)
        val ng = if (ch == 1) value else Color.green(cur)
        val nb = if (ch == 2) value else Color.blue(cur)
        val hsv = colorToHsv(Color.rgb(nr, ng, nb))
        h = hsv[0]
        s = hsv[1]
        v = hsv[2]
    }

    private fun updateDrag(g: Geo, x: Float, y: Float) {
        when (drag) {
            DRAG_HUE -> applyHue(g, x, y)
            DRAG_SV -> applySv(g, x, y)
            DRAG_SLIDER -> applySlider(g, dragChannel, x)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val g = geometry(width.toFloat())
        val x = event.x
        val y = event.y
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                // Current colour circle = apply.
                if (hypot(x - g.curCx, y - g.curCy) <= g.curR + dp(6f)) {
                    onImmediatePick?.invoke(currentColor)
                    return true
                }
                // Segmented tabs.
                for (i in 0 until 3) {
                    if (g.tabs[i].contains(x, y)) {
                        mode = i
                        invalidate()
                        return true
                    }
                }
                // Recent colours.
                val recent = RecentColors.snapshot()
                for (i in g.recents.indices) {
                    if (g.recents[i].contains(x, y)) {
                        val c = recent.getOrNull(i) ?: return true
                        setColor(c)
                        RecentColors.add(c)
                        onImmediatePick?.invoke(c)
                        return true
                    }
                }
                when (mode) {
                    MODE_GRID -> {
                        val rects = gridSwatchRects(g)
                        for (i in rects.indices) {
                            if (rects[i].contains(x, y)) {
                                val c = palette[i]
                                setColor(c)
                                RecentColors.add(c)
                                onImmediatePick?.invoke(c)
                                return true
                            }
                        }
                    }
                    MODE_WHEEL -> {
                        if (g.sv.contains(x, y)) {
                            drag = DRAG_SV
                            updateDrag(g, x, y)
                            parent?.requestDisallowInterceptTouchEvent(true)
                            invalidate()
                            return true
                        }
                        val dist = hypot(x - g.wheelCx, y - g.wheelCy)
                        if (dist >= g.innerR - dp(4f) && dist <= g.outerR + dp(4f)) {
                            drag = DRAG_HUE
                            updateDrag(g, x, y)
                            parent?.requestDisallowInterceptTouchEvent(true)
                            invalidate()
                            return true
                        }
                    }
                    else -> {
                        for (i in 0 until 3) {
                            if (x >= g.trackX1 - dp(14f) && x <= g.trackX2 + dp(14f) &&
                                kotlin.math.abs(y - g.sliderY[i]) <= dp(20f)
                            ) {
                                drag = DRAG_SLIDER
                                dragChannel = i
                                updateDrag(g, x, y)
                                parent?.requestDisallowInterceptTouchEvent(true)
                                invalidate()
                                return true
                            }
                        }
                    }
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (drag != DRAG_NONE) {
                    updateDrag(g, x, y)
                    invalidate()
                    return true
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (drag != DRAG_NONE) {
                    drag = DRAG_NONE
                    parent?.requestDisallowInterceptTouchEvent(false)
                    return true
                }
            }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}

/**
 * Show the Apple-style colour picker dialog.
 * [onPick] receives the chosen colour, `null` for Default; Cancel dismisses without calling it.
 */
internal fun showConiColorPicker(
    activity: AppCompatActivity,
    title: String,
    palette: List<Int>,
    initialColor: Int,
    onPick: (Int?) -> Unit
) {
    val view = ColorPickerView(activity).apply {
        this.palette = palette
        setColor(initialColor)
    }
    val dialog = AlertDialog.Builder(activity)
        .setView(view)
        .setNeutralButton("Default", null)
        .setNegativeButton("Cancel", null)
        .setPositiveButton("Apply", null)
        .create()
    view.onImmediatePick = { color ->
        RecentColors.add(color)
        onPick(color)
        dialog.dismiss()
    }
    dialog.setOnShowListener {
        dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setOnClickListener {
            onPick(null)
            dialog.dismiss()
        }
        dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setOnClickListener { dialog.dismiss() }
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val color = view.currentColor
            RecentColors.add(color)
            onPick(color)
            dialog.dismiss()
        }
        val dm = activity.resources.displayMetrics
        val w = min((dm.widthPixels * 0.92f).toInt(), (320f * dm.density).toInt())
        dialog.window?.setLayout(w, android.view.ViewGroup.LayoutParams.WRAP_CONTENT)
    }
    dialog.show()
}
