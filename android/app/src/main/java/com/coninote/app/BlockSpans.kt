package com.coninote.app

import android.content.Context
import android.graphics.Color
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
import android.text.style.CharacterStyle
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.UpdateAppearance
import org.json.JSONArray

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

internal class MathSpan(val latex: String) : CharacterStyle(), UpdateAppearance {
    override fun updateDrawState(tp: TextPaint) {
        tp.setColor(ecMath)
        tp.typeface = Typeface.create(Typeface.SERIF, Typeface.ITALIC)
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

    fun prettyMath(latex: String): String {
        var s = latex
        val reps = listOf(
            "\\alpha" to "α", "\\beta" to "β", "\\gamma" to "γ", "\\delta" to "δ",
            "\\epsilon" to "ε", "\\theta" to "θ", "\\lambda" to "λ", "\\mu" to "μ",
            "\\pi" to "π", "\\sigma" to "σ", "\\phi" to "φ", "\\omega" to "ω",
            "\\Delta" to "Δ", "\\Sigma" to "Σ", "\\Omega" to "Ω", "\\infty" to "∞",
            "\\partial" to "∂", "\\nabla" to "∇", "\\sum" to "∑", "\\prod" to "∏",
            "\\int" to "∫", "\\sqrt" to "√", "\\cdot" to "·", "\\times" to "×",
            "\\pm" to "±", "\\leq" to "≤", "\\le" to "≤", "\\geq" to "≥",
            "\\ge" to "≥", "\\neq" to "≠", "\\approx" to "≈", "\\rightarrow" to "→",
            "\\to" to "→", "\\Rightarrow" to "⇒", "\\left" to "", "\\right" to "",
            "\\in" to "∈", "\\forall" to "∀", "\\exists" to "∃"
        )
        for ((k, v) in reps) s = s.replace(k, v)
        val fracRegex = Regex("\\\\frac\\{([^{}]*)\\}\\{([^{}]*)\\}")
        s = fracRegex.replace(s) { "(${it.groupValues[1]}) / (${it.groupValues[2]})" }
        s = s.replace("{", "").replace("}", "")
        val subMap = mapOf(
            '0' to '₀', '1' to '₁', '2' to '₂', '3' to '₃', '4' to '₄', '5' to '₅',
            '6' to '₆', '7' to '₇', '8' to '₈', '9' to '₉', '+' to '₊', '-' to '₋',
            '=' to '₌', '(' to '₍', ')' to '₎', 'a' to 'ₐ', 'e' to 'ₑ', 'h' to 'ₕ',
            'i' to 'ᵢ', 'j' to 'ⱼ', 'k' to 'ₖ', 'l' to 'ₗ', 'm' to 'ₘ', 'n' to 'ₙ',
            'o' to 'ₒ', 'p' to 'ₚ', 'r' to 'ᵣ', 's' to 'ₛ', 't' to 'ₜ', 'u' to 'ᵤ',
            'v' to 'ᵥ', 'x' to 'ₓ'
        )
        val supMap = mapOf(
            '0' to '⁰', '1' to '¹', '2' to '²', '3' to '³', '4' to '⁴', '5' to '⁵',
            '6' to '⁶', '7' to '⁷', '8' to '⁸', '9' to '⁹', '+' to '⁺', '-' to '⁻',
            '=' to '⁼', '(' to '⁽', ')' to '⁾', 'n' to 'ⁿ', 'i' to 'ⁱ'
        )
        val out = StringBuilder()
        var i = 0
        while (i < s.length) {
            val c = s[i]
            if ((c == '_' || c == '^') && i + 1 < s.length) {
                val m = (if (c == '_') subMap else supMap)[s[i + 1]]
                if (m != null) {
                    out.append(m)
                    i += 2
                    continue
                }
            }
            out.append(c)
            i++
        }
        return out.toString()
    }
}

internal class BlockEditText(context: Context) : EditText(context) {
    var onDeleteAtStart: (() -> Boolean)? = null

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
