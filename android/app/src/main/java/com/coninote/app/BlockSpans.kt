package com.coninote.app

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.widget.EditText
import android.graphics.Typeface
import android.text.Editable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.style.BackgroundColorSpan
import android.text.style.CharacterStyle
import android.text.style.ForegroundColorSpan
import android.text.style.MetricAffectingSpan
import android.text.style.ReplacementSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.UpdateAppearance
import org.json.JSONArray
import java.util.Locale

internal val ecText = Color.parseColor("#1C1C1E")
internal val ecSecondary = Color.parseColor("#8E8E93")
internal val ecTertiary = Color.parseColor("#C7C7CC")
internal val ecSeparator = Color.parseColor("#E5E5EA")
internal val ecGold = Color.parseColor("#E5A900")
internal val ecPill = Color.parseColor("#F5F5F7")
internal val ecCard = Color.parseColor("#F6F6F8")
internal val ecCodeBg = Color.parseColor("#EDEDF0")
internal val ecLink = Color.parseColor("#B8860B")
internal val ecTag = Color.parseColor("#D49600")
internal val ecMath = Color.parseColor("#7B5EA7")
internal val ecBannerBg = Color.parseColor("#FFF4E5")
internal val ecBannerLine = Color.parseColor("#FFD8A8")
internal val ecBannerText = Color.parseColor("#7A4A00")
internal val ecRed = Color.parseColor("#FF3B30")

internal class CodeSpan : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.typeface = Typeface.MONOSPACE
        tp.bgColor = ecCodeBg
        tp.setColor(ecText)
    }
}

internal val ecSelection = Color.parseColor("#33007AFF")
internal val ecSelectionHandle = Color.parseColor("#0A84FF")

internal class DocSelectionSpan : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.bgColor = ecSelection
    }
}

internal class FontSizeSpan(val sizeSp: Int) : MetricAffectingSpan() {
    override fun updateDrawState(tp: TextPaint) {
        tp.textSize = sizeSp * android.content.res.Resources.getSystem().displayMetrics.scaledDensity
    }

    override fun updateMeasureState(p: TextPaint) {
        p.textSize = sizeSp * android.content.res.Resources.getSystem().displayMetrics.scaledDensity
    }
}

internal fun parseHexColor(raw: String): Int? {
    val s = raw.trim()
    if (!s.startsWith("#")) return null
    val hex = s.substring(1)
    if (hex.length != 6 && hex.length != 8) return null
    val v = hex.toLongOrNull(16) ?: return null
    return if (hex.length == 6) (0xFF000000L or v).toInt() else v.toInt()
}

internal fun formatHexColor(color: Int): String =
    String.format(Locale.US, "#%06X", color and 0xFFFFFF)

internal class LinkSpan(val url: String) : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.setColor(ecLink)
        tp.isUnderlineText = true
    }
}

internal class WikiSpan(val target: String) : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.setColor(ecGold)
        tp.bgColor = Color.parseColor("#1FE5A900")
    }
}

internal class TagSpan : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.setColor(ecTag)
    }
}

internal class MathSpan(val latex: String) : ReplacementSpan() {
    private var prettyCache: String? = null

    private fun pretty(): String {
        val cached = prettyCache
        if (cached != null) return cached
        val p = NativeCore.prettyLatex(latex)
        prettyCache = p
        return p
    }

    private fun styledPaint(paint: Paint): TextPaint {
        val tp = TextPaint(paint)
        tp.setColor(ecMath)
        tp.typeface = Typeface.create(Typeface.SERIF, Typeface.ITALIC)
        return tp
    }

    override fun getSize(paint: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        val tp = styledPaint(paint)
        if (fm != null) {
            val m = tp.fontMetricsInt
            fm.top = m.top
            fm.ascent = m.ascent
            fm.descent = m.descent
            fm.bottom = m.bottom
            fm.leading = m.leading
        }
        return tp.measureText(pretty()).toInt().coerceAtLeast(1)
    }

    override fun draw(canvas: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
        canvas.drawText(pretty(), x, y.toFloat(), styledPaint(paint))
    }
}

internal class InlineImgSpan(val src: String) : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.setColor(ecSecondary)
        tp.typeface = Typeface.create(Typeface.DEFAULT, Typeface.ITALIC)
    }
}

internal object BlockMarkdown {

    fun buildEditable(markdown: String): Editable {
        val sb = SpannableStringBuilder()
        if (markdown.isEmpty()) return sb
        val arr = JSONArray(NativeCore.blockParseInlineJson(markdown))
        for (i in 0 until arr.length()) {
            val r = arr.optJSONObject(i) ?: continue
            val text = r.optString("text", "")
            if (text.isEmpty() && !r.optBoolean("image")) continue
            val start = sb.length
            sb.append(text)
            val end = sb.length
            if (start >= end) continue
            val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
            if (r.optBoolean("image")) {
                sb.setSpan(InlineImgSpan(r.optString("src", "")), start, end, flags)
                continue
            }
            if (r.optBoolean("bold")) sb.setSpan(StyleSpan(Typeface.BOLD), start, end, flags)
            if (r.optBoolean("italic")) sb.setSpan(StyleSpan(Typeface.ITALIC), start, end, flags)
            if (r.optBoolean("strike")) sb.setSpan(StrikethroughSpan(), start, end, flags)
            parseHexColor(r.optString("color", ""))?.let {
                sb.setSpan(ForegroundColorSpan(it), start, end, flags)
            }
            parseHexColor(r.optString("bg", ""))?.let {
                sb.setSpan(BackgroundColorSpan(it), start, end, flags)
            }
            val fontSize = r.optInt("fontSize", 0)
            if (fontSize > 0) {
                sb.setSpan(FontSizeSpan(fontSize.coerceIn(8, 96)), start, end, flags)
            }
            if (r.optBoolean("code")) sb.setSpan(CodeSpan(), start, end, flags)
            if (r.optBoolean("link")) sb.setSpan(LinkSpan(r.optString("href", "")), start, end, flags)
            if (r.optBoolean("wiki")) sb.setSpan(WikiSpan(text), start, end, flags)
            if (r.optBoolean("tag")) sb.setSpan(TagSpan(), start, end, flags)
            if (r.optBoolean("math")) sb.setSpan(MathSpan(text), start, end, flags)
        }
        return sb
    }

    private fun fill(arr: BooleanArray, s: Int, e: Int) {
        for (i in s until e) arr[i] = true
    }

    private fun fill(arr: Array<String?>, s: Int, e: Int, value: String) {
        for (i in s until e) arr[i] = value
    }

    private fun fill(arr: IntArray, s: Int, e: Int, value: Int) {
        for (i in s until e) arr[i] = value
    }

    fun escapeMd(s: String): String {
        val out = StringBuilder(s.length + 8)
        for (c in s) {
            if ("\\`*_~[]\$#|>".indexOf(c) >= 0) out.append('\\')
            out.append(c)
        }
        return out.toString()
    }

    fun serialize(ed: Editable): String {
        val n = ed.length
        if (n == 0) return ""
        val bold = BooleanArray(n)
        val italic = BooleanArray(n)
        val strike = BooleanArray(n)
        val code = BooleanArray(n)
        val wiki = BooleanArray(n)
        val tag = BooleanArray(n)
        val math = BooleanArray(n)
        val color = arrayOfNulls<String>(n)
        val bg = arrayOfNulls<String>(n)
        val fontSize = IntArray(n)
        val img = arrayOfNulls<String>(n)
        val link = arrayOfNulls<String>(n)
        for (sp in ed.getSpans(0, n, Any::class.java)) {
            val s = ed.getSpanStart(sp).coerceIn(0, n)
            val e = ed.getSpanEnd(sp).coerceIn(0, n)
            if (s >= e) continue
            when (sp) {
                is StyleSpan -> {
                    if (sp.style and Typeface.BOLD != 0) fill(bold, s, e)
                    if (sp.style and Typeface.ITALIC != 0) fill(italic, s, e)
                }
                is StrikethroughSpan -> fill(strike, s, e)
                is ForegroundColorSpan -> fill(color, s, e, formatHexColor(sp.foregroundColor))
                is BackgroundColorSpan -> fill(bg, s, e, formatHexColor(sp.backgroundColor))
                is FontSizeSpan -> fill(fontSize, s, e, sp.sizeSp)
                is CodeSpan -> fill(code, s, e)
                is WikiSpan -> fill(wiki, s, e)
                is TagSpan -> fill(tag, s, e)
                is MathSpan -> fill(math, s, e)
                is InlineImgSpan -> fill(img, s, e, sp.src)
                is LinkSpan -> fill(link, s, e, sp.url)
            }
        }
        val out = StringBuilder(n + 16)
        var i = 0
        while (i < n) {
            var j = i + 1
            while (j < n &&
                bold[j] == bold[i] && italic[j] == italic[i] && strike[j] == strike[i] &&
                color[j] == color[i] && bg[j] == bg[i] && fontSize[j] == fontSize[i] &&
                code[j] == code[i] && wiki[j] == wiki[i] && tag[j] == tag[i] &&
                math[j] == math[i] && img[j] == img[i] && link[j] == link[i]
            ) j++
            val raw = ed.subSequence(i, j).toString()
            val src = img[i]
            if (src != null) {
                out.append("![").append(raw).append("](").append(src).append(")")
            } else if (math[i]) {
                out.append('$').append(raw).append('$')
            } else if (wiki[i]) {
                out.append("[[").append(raw).append("]]")
            } else if (tag[i]) {
                out.append(raw)
            } else {
                var body = if (code[i]) "`" + raw + "`" else escapeMd(raw)
                val url = link[i]
                if (!url.isNullOrEmpty()) body = "[$body]($url)"
                if (strike[i]) body = "~~$body~~"
                body = when {
                    bold[i] && italic[i] -> "***$body***"
                    bold[i] -> "**$body**"
                    italic[i] -> "*$body*"
                    else -> body
                }
                color[i]?.let { body = "[color=$it]$body[/color]" }
                bg[i]?.let { body = "[bg=$it]$body[/bg]" }
                if (fontSize[i] > 0) body = "[size=${fontSize[i]}]$body[/size]"
                out.append(body)
            }
            i = j
        }
        return out.toString()
    }

    fun placeholderFor(type: String): String = when (type) {
        "heading1" -> "Heading 1"
        "heading2" -> "Heading 2"
        "heading3" -> "Heading 3"
        "todo" -> "To-do"
        "bullet", "numbered" -> "List item"
        "quote" -> "Quote"
        "paragraph" -> "Start writing…"
        else -> ""
    }

    fun prettyMath(latex: String): String = NativeCore.prettyLatex(latex)

    fun plainInline(markdown: String): String {
        if (markdown.isEmpty()) return ""
        val arr = try { JSONArray(NativeCore.blockParseInlineJson(markdown)) } catch (_: Throwable) { return markdown }
        val out = StringBuilder()
        for (i in 0 until arr.length()) {
            val r = arr.optJSONObject(i) ?: continue
            val text = r.optString("text", "")
            when {
                r.optBoolean("math") -> out.append(NativeCore.prettyLatex(text))
                r.optBoolean("image") -> out.append(text.ifEmpty { r.optString("src", "") })
                else -> out.append(text)
            }
        }
        return out.toString()
    }
}

internal class BlockEditText(context: Context) : EditText(context) {
    var onDeleteAtStart: (() -> Boolean)? = null
    var onLongPress: (() -> Boolean)? = null

    override fun performLongClick(): Boolean {
        val handler = onLongPress
        if (handler != null) {
            try {
                if (handler()) return true
            } catch (_: Throwable) {
            }
        }
        return super.performLongClick()
    }

    private fun tryDeleteAtStart(): Boolean {
        val s = selectionStart
        val e = selectionEnd
        if (s != 0 || e != 0) return false
        val h = onDeleteAtStart ?: return false
        return h()
    }

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val base = super.onCreateInputConnection(outAttrs) ?: return null
        return object : InputConnectionWrapper(base, true) {
            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                if (beforeLength > 0 && afterLength == 0 && this@BlockEditText.tryDeleteAtStart()) return true
                return super.deleteSurroundingText(beforeLength, afterLength)
            }

            override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
                if (beforeLength > 0 && afterLength == 0 && this@BlockEditText.tryDeleteAtStart()) return true
                return super.deleteSurroundingTextInCodePoints(beforeLength, afterLength)
            }

            override fun sendKeyEvent(event: KeyEvent?): Boolean {
                if (event != null && event.keyCode == KeyEvent.KEYCODE_DEL && event.action == KeyEvent.ACTION_DOWN) {
                    if (this@BlockEditText.tryDeleteAtStart()) return true
                }
                return super.sendKeyEvent(event)
            }
        }
    }
}
