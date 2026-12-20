package com.coninote.app

import android.app.AlertDialog
import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.Editable
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

internal class BlockEditorController(
    private val activity: AppCompatActivity,
    private val noteId: String,
    private val readOnly: Boolean,
    private val deleted: Boolean,
    private val dateLabel: String,
    private val onContentChanged: () -> Unit,
    private val onPickImage: () -> Unit,
    private val onWiki: (String) -> Unit,
    private val onRestore: () -> Unit,
    private val onPurge: () -> Unit
) {
    private data class BlockData(
        var type: String = "paragraph",
        var text: String = "",
        var checked: Boolean = false,
        var indent: Int = 0,
        var language: String = "",
        var src: String = "",
        val headers: MutableList<String> = ArrayList(),
        val rows: MutableList<MutableList<String>> = ArrayList()
    )

    private class EditContext {
        var blockIndex: Int = -1
        var isCell: Boolean = false
        var header: Boolean = false
        var row: Int = 0
        var col: Int = 0
        var suppress: Boolean = false
        var newlinePos: Int = -1
        var onAfterCommit: ((EditText) -> Unit)? = null
    }

    private val density = activity.resources.displayMetrics.density
    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    private var title: String = "New Note"
    private val blocks = ArrayList<BlockData>()
    private var focusedEdit: EditText? = null
    private var focusedCtx: EditContext? = null
    private var focusedBlockIndex: Int = -1
    private var slashPopup: PopupMenu? = null
    private var slashTargetIndex: Int = -1

    private val adapter = BlockAdapter()
    val recycler: RecyclerView = RecyclerView(activity).apply {
        layoutManager = LinearLayoutManager(activity)
        adapter = this@BlockEditorController.adapter
        setBackgroundColor(Color.WHITE)
        clipToPadding = false
        setPadding(0, 0, 0, dp(104))
        itemAnimator = null
        overScrollMode = View.OVER_SCROLL_ALWAYS
    }
    val view: View get() = recycler

    private fun toast(msg: String) {
        Toast.makeText(activity, msg, Toast.LENGTH_SHORT).show()
    }

    private fun roundedBg(color: Int, radiusDp: Float, strokeColor: Int? = null, strokeDp: Float = 0f): GradientDrawable {
        return GradientDrawable().apply {
            setColor(color)
            cornerRadius = radiusDp * density
            if (strokeColor != null && strokeDp > 0f) setStroke((strokeDp * density + 0.5f).toInt().coerceAtLeast(1), strokeColor)
        }
    }

    private fun showIme(v: View) {
        try {
            v.requestFocus()
            val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            v.postDelayed({ imm?.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT) }, 80)
        } catch (_: Throwable) {
        }
    }

    fun open(body: String, focusTitle: Boolean, selectAllTitle: Boolean) {
        parseDoc(NativeCore.blockDocumentOpen(noteId, body))
        focusedBlockIndex = -1
        focusedEdit = null
        focusedCtx = null
        adapter.notifyDataSetChanged()
        if (focusTitle) {
            recycler.post { focusTitleField(selectAllTitle) }
        }
    }

    fun reloadFromBody(body: String) {
        parseDoc(NativeCore.blockDocumentOpen(noteId, body))
        focusedBlockIndex = -1
        focusedEdit = null
        focusedCtx = null
        adapter.notifyDataSetChanged()
    }

    fun exportMarkdown(): String = NativeCore.blockDocumentExport()

    fun notePlainText(): String {
        val fe = focusedEdit
        val fc = focusedCtx
        if (fe != null && fc != null && fe.hasFocus() && !fc.suppress && !readOnly) {
            try { commitEdit(fe, fc) } catch (_: Throwable) {}
        }
        val lines = ArrayList<String>()
        var num = 0
        for (b in blocks) {
            if (b.type != "numbered") num = 0
            val line = when (b.type) {
                "paragraph", "heading1", "heading2", "heading3", "bullet", "numbered", "todo", "quote" -> {
                    var t = BlockMarkdown.plainInline(b.text)
                    when (b.type) {
                        "bullet" -> t = "\u2022 $t"
                        "numbered" -> {
                            num += 1
                            t = "$num. $t"
                        }
                        "todo" -> t = (if (b.checked) "\u2611" else "\u2610") + " " + t
                        "quote" -> t = "> $t"
                    }
                    if (b.indent > 0) t = "  ".repeat(b.indent.coerceAtMost(8)) + t
                    t
                }
                "code" -> b.text
                "math" -> b.text.split("\n").joinToString("\r\n") { BlockMarkdown.prettyMath(it) }
                "image" -> "[image] " + (if (b.text.trim().isEmpty()) b.src else b.text)
                "divider" -> "---"
                "table" -> {
                    val rows = ArrayList<String>()
                    if (b.headers.isNotEmpty()) rows.add(b.headers.joinToString(" | ") { BlockMarkdown.plainInline(it) })
                    for (row in b.rows) rows.add(row.joinToString(" | ") { BlockMarkdown.plainInline(it) })
                    rows.joinToString("\r\n")
                }
                else -> BlockMarkdown.plainInline(b.text)
            }
            lines.add(line)
        }
        while (lines.isNotEmpty() && lines.last().isEmpty()) lines.removeAt(lines.size - 1)
        val t = title.trimEnd('\r', '\n')
        val body = lines.joinToString("\r\n")
        return when {
            t.isEmpty() -> body
            body.isEmpty() -> t
            else -> t + "\r\n\r\n" + body
        }
    }

    fun currentTitle(): String = title.trim().ifEmpty { "New Note" }

    private fun parseDoc(json: String) {
        if (json.isBlank() || json == "{}") return
        val o = try { JSONObject(json) } catch (_: Throwable) { return }
        title = o.optString("title", "New Note")
        blocks.clear()
        val arr = o.optJSONArray("blocks") ?: JSONArray()
        for (i in 0 until arr.length()) {
            val b = arr.optJSONObject(i) ?: continue
            val headers = ArrayList<String>()
            val ha = b.optJSONArray("headers")
            if (ha != null) for (k in 0 until ha.length()) headers.add(ha.optString(k, ""))
            val rows = ArrayList<MutableList<String>>()
            val ra = b.optJSONArray("rows")
            if (ra != null) {
                for (r in 0 until ra.length()) {
                    val row = ArrayList<String>()
                    val ca = ra.optJSONArray(r)
                    if (ca != null) for (c in 0 until ca.length()) row.add(ca.optString(c, ""))
                    rows.add(row)
                }
            }
            blocks.add(BlockData(
                type = b.optString("type", "paragraph"),
                text = b.optString("text", ""),
                checked = b.optBoolean("checked", false),
                indent = b.optInt("indent", 0),
                language = b.optString("language", ""),
                src = b.optString("src", ""),
                headers = headers,
                rows = rows
            ))
        }
        if (blocks.isEmpty()) blocks.add(BlockData())
    }

    private fun refreshFromNative(focusBlockIndex: Int = -1, cursorAtStart: Boolean = false) {
        parseDoc(NativeCore.blockDocumentJson())
        adapter.notifyDataSetChanged()
        if (focusBlockIndex in blocks.indices) {
            val pos = focusBlockIndex + 1
            recycler.scrollToPosition(pos)
            recycler.post {
                val vh = recycler.findViewHolderForAdapterPosition(pos) as? BlockHolder
                if (vh != null) vh.focusInput(cursorAtStart)
                else recycler.post {
                    (recycler.findViewHolderForAdapterPosition(pos) as? BlockHolder)?.focusInput(cursorAtStart)
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Focus / title
    // ------------------------------------------------------------------

    fun focusTitleField(selectAll: Boolean) {
        if (adapter.itemCount == 0) return
        recycler.scrollToPosition(0)
        recycler.post {
            val vh = recycler.findViewHolderForAdapterPosition(0) as? HeaderHolder
            if (vh != null) vh.focus(selectAll)
            else recycler.post {
                (recycler.findViewHolderForAdapterPosition(0) as? HeaderHolder)?.focus(selectAll)
            }
        }
    }

    fun focusBodyEnd() {
        if (blocks.isEmpty()) return
        val idx = blocks.size - 1
        val pos = idx + 1
        recycler.scrollToPosition(pos)
        recycler.post {
            (recycler.findViewHolderForAdapterPosition(pos) as? BlockHolder)?.focusInput(false)
        }
    }

    private fun wireFocus(edit: EditText, ctx: EditContext) {
        edit.setOnFocusChangeListener { _, hasFocus ->
            if (hasFocus) {
                focusedEdit = edit
                focusedCtx = ctx
                focusedBlockIndex = ctx.blockIndex
            }
        }
    }

    private fun attachWatcher(edit: EditText, ctx: EditContext) {
        edit.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                if (ctx.suppress) {
                    ctx.newlinePos = -1
                    return
                }
                if (count > 0 && s != null && start >= 0 && start + count <= s.length) {
                    val ins = s.subSequence(start, start + count).toString()
                    val k = ins.indexOf('\n')
                    ctx.newlinePos = if (k >= 0) start + k else -1
                } else {
                    ctx.newlinePos = -1
                }
            }
            override fun afterTextChanged(s: Editable?) {
                handleAfterTextChanged(edit, ctx, s)
            }
        })
    }

    private fun handleAfterTextChanged(edit: EditText, ctx: EditContext, editable: Editable?) {
        if (ctx.suppress || readOnly || editable == null) return
        val idx = ctx.blockIndex
        if (idx !in blocks.indices) return
        if (ctx.isCell) {
            commitEdit(edit, ctx)
            return
        }
        val b = blocks[idx]
        if (b.type == "code" || b.type == "math" || b.type == "image") {
            val raw = editable.toString()
            if (b.text != raw) {
                b.text = raw
                NativeCore.blockDocumentSetText(idx, raw)
                ctx.onAfterCommit?.invoke(edit)
                onContentChanged()
            }
            return
        }
        val nlPos = ctx.newlinePos
        ctx.newlinePos = -1
        if (nlPos >= 0) {
            val plain = editable.toString()
            val pos = if (nlPos < editable.length && editable[nlPos] == '\n') nlPos else plain.indexOf('\n')
            if (pos >= 0) {
                val beforeEd = SpannableStringBuilder(editable.subSequence(0, pos))
                val afterEd = SpannableStringBuilder(editable.subSequence(pos + 1, editable.length))
                val beforeMd = BlockMarkdown.serialize(beforeEd)
                val afterMd = BlockMarkdown.serialize(afterEd)
                ctx.suppress = true
                NativeCore.blockDocumentSplitBlock(idx, beforeMd, afterMd)
                b.text = beforeMd
                onContentChanged()
                recycler.post { refreshFromNative(focusBlockIndex = idx + 1, cursorAtStart = true) }
                return
            }
        }
        val md = BlockMarkdown.serialize(editable)
        if (b.text != md) {
            b.text = md
            NativeCore.blockDocumentSetText(idx, md)
            onContentChanged()
        }
        checkShortcutOrSlash(edit, idx, editable.toString())
    }

    private fun handleBlockDeleteKey(edit: EditText, idx: Int): Boolean {
        if (readOnly) return false
        val ed = edit.text ?: return false
        val s = edit.selectionStart
        val e = edit.selectionEnd
        if (s != 0 || e != 0 || idx !in blocks.indices) return false
        val textTypes = setOf("paragraph", "heading1", "heading2", "heading3", "bullet", "numbered", "todo", "quote")
        val b = blocks[idx]
        val curMd = BlockMarkdown.serialize(ed)
        if (b.type in textTypes && curMd.isEmpty()) {
            if (b.type != "paragraph") {
                NativeCore.blockDocumentSetType(idx, "paragraph")
                b.type = "paragraph"
                b.text = ""
                onContentChanged()
                recycler.post { refreshFromNative(focusBlockIndex = idx, cursorAtStart = true) }
                return true
            }
            if (idx > 0) {
                val prev = blocks[idx - 1]
                if (prev.type in textTypes) {
                    NativeCore.blockDocumentMergeBlocks(idx - 1, idx, prev.text)
                } else {
                    NativeCore.blockDocumentRemoveBlock(idx)
                }
                onContentChanged()
                recycler.post { refreshFromNative(focusBlockIndex = idx - 1, cursorAtStart = false) }
                return true
            }
            return false
        }
        if (idx > 0 && b.type in textTypes) {
            val prev = blocks[idx - 1]
            if (prev.type in textTypes) {
                NativeCore.blockDocumentMergeBlocks(idx - 1, idx, prev.text + curMd)
                onContentChanged()
                recycler.post { refreshFromNative(focusBlockIndex = idx - 1, cursorAtStart = false) }
                return true
            }
        }
        return false
    }

    private fun commitEdit(edit: EditText, ctx: EditContext) {
        if (ctx.suppress || readOnly) return
        val ed = edit.text ?: return
        val idx = ctx.blockIndex
        if (idx !in blocks.indices) return
        if (ctx.isCell) {
            val md = BlockMarkdown.serialize(ed)
            val b = blocks[idx]
            if (ctx.header) {
                while (b.headers.size <= ctx.col) b.headers.add("")
                b.headers[ctx.col] = md
            } else {
                while (b.rows.size <= ctx.row) b.rows.add(ArrayList())
                val row = b.rows[ctx.row]
                while (row.size <= ctx.col) row.add("")
                row[ctx.col] = md
            }
            NativeCore.blockDocumentSetTableCell(idx, ctx.row, ctx.col, md, ctx.header)
        } else {
            val b = blocks[idx]
            val raw = ed.toString()
            val md = if (b.type == "code" || b.type == "math" || b.type == "image") raw else BlockMarkdown.serialize(ed)
            if (b.text == md) return
            b.text = md
            NativeCore.blockDocumentSetText(idx, md)
            ctx.onAfterCommit?.invoke(edit)
        }
        onContentChanged()
    }

    private fun checkShortcutOrSlash(edit: EditText, idx: Int, plain: String) {
        val blk = blocks.getOrNull(idx) ?: return
        if (blk.type == "code" || blk.type == "math" || blk.type == "image" ||
            blk.type == "table" || blk.type == "divider") return
        if (plain == "/") {
            showSlashMenu(edit, idx)
            return
        }
        val sc = try { JSONObject(NativeCore.blockDetectShortcutJson(plain)) } catch (_: Throwable) { return }
        if (!sc.optBoolean("matched")) return
        val type = sc.optString("type", "paragraph")
        val consumed = sc.optInt("consumed", 0).coerceIn(0, plain.length)
        val rest = plain.substring(consumed)
        NativeCore.blockDocumentSetText(idx, rest)
        NativeCore.blockDocumentSetType(idx, type)
        if (type == "todo" && sc.optBoolean("checked")) NativeCore.blockDocumentSetChecked(idx, true)
        blk.type = type
        blk.text = rest
        if (type == "todo") blk.checked = sc.optBoolean("checked")
        onContentChanged()
        recycler.post { refreshFromNative(focusBlockIndex = idx, cursorAtStart = false) }
    }

    private fun showSlashMenu(anchor: View, idx: Int) {
        if (slashPopup != null) return
        val items = listOf(
            "Paragraph" to "paragraph",
            "Heading 1" to "heading1",
            "Heading 2" to "heading2",
            "Heading 3" to "heading3",
            "To-do" to "todo",
            "Bulleted List" to "bullet",
            "Numbered List" to "numbered",
            "Quote" to "quote",
            "Code Block" to "code",
            "Math Block" to "math",
            "Table" to "table",
            "Divider" to "divider"
        )
        val popup = PopupMenu(activity, anchor)
        items.forEachIndexed { i, (label, _) -> popup.menu.add(0, i, i, label) }
        slashTargetIndex = idx
        popup.setOnMenuItemClickListener { item ->
            val type = items.getOrNull(item.itemId)?.second ?: return@setOnMenuItemClickListener false
            applySlashChoice(slashTargetIndex, type)
            true
        }
        popup.setOnDismissListener { slashPopup = null }
        slashPopup = popup
        popup.show()
    }

    private fun applySlashChoice(idx: Int, type: String) {
        if (idx !in blocks.indices || readOnly) return
        NativeCore.blockDocumentSetText(idx, "")
        val b = blocks[idx]
        if (type == "table") {
            NativeCore.blockDocumentRemoveBlock(idx)
            NativeCore.blockDocumentInsertTable(idx, 2)
        } else {
            NativeCore.blockDocumentSetType(idx, type)
        }
        b.text = ""
        b.type = type
        onContentChanged()
        recycler.post { refreshFromNative(focusBlockIndex = idx, cursorAtStart = false) }
    }

    // ------------------------------------------------------------------
    // Block insertion / conversion
    // ------------------------------------------------------------------

    fun insertBlock(type: String) {
        if (readOnly) return
        if (type == "image") {
            onPickImage()
            return
        }
        val cur = focusedBlockIndex
        var idx = blocks.size
        var replace = false
        if (cur in blocks.indices && blocks[cur].type == "paragraph" && blocks[cur].text.isEmpty()) {
            idx = cur
            replace = true
        } else if (cur !in blocks.indices && blocks.size == 1 && blocks[0].type == "paragraph" && blocks[0].text.isEmpty()) {
            idx = 0
            replace = true
        } else if (cur in blocks.indices) {
            idx = cur + 1
        }
        val newIdx: Int
        if (type == "table") {
            if (replace) NativeCore.blockDocumentRemoveBlock(idx)
            newIdx = NativeCore.blockDocumentInsertTable(idx, 2)
        } else if (replace) {
            NativeCore.blockDocumentSetType(idx, type)
            NativeCore.blockDocumentSetText(idx, "")
            newIdx = idx
        } else {
            newIdx = NativeCore.blockDocumentInsertBlock(idx, type, "")
        }
        onContentChanged()
        recycler.post { refreshFromNative(focusBlockIndex = newIdx, cursorAtStart = false) }
    }

    fun insertImage(src: String, alt: String) {
        if (readOnly || src.isEmpty()) return
        val cur = focusedBlockIndex
        var idx = blocks.size
        var replace = false
        if (cur in blocks.indices && blocks[cur].type == "paragraph" && blocks[cur].text.isEmpty()) {
            idx = cur
            replace = true
        } else if (cur !in blocks.indices && blocks.size == 1 && blocks[0].type == "paragraph" && blocks[0].text.isEmpty()) {
            idx = 0
            replace = true
        } else if (cur in blocks.indices) {
            idx = cur + 1
        }
        if (replace) NativeCore.blockDocumentRemoveBlock(idx)
        val ni = NativeCore.blockDocumentInsertBlock(idx, "image", alt)
        NativeCore.blockDocumentSetImageSrc(ni, src)
        NativeCore.blockDocumentInsertBlock(ni + 1, "paragraph", "")
        onContentChanged()
        recycler.post { refreshFromNative(focusBlockIndex = ni + 1, cursorAtStart = false) }
    }

    private fun normalizeType(raw: String): String = when (raw.lowercase()) {
        "paragraph", "text", "p" -> "paragraph"
        "heading1", "h1", "title" -> "heading1"
        "heading2", "h2", "heading" -> "heading2"
        "heading3", "h3", "subheading" -> "heading3"
        "bullet", "bulleted", "ul", "bulleted_list" -> "bullet"
        "numbered", "ordered", "ol", "number" -> "numbered"
        "todo", "checklist" -> "todo"
        "quote", "blockquote" -> "quote"
        "code", "codeblock" -> "code"
        "math", "mathblock", "latex" -> "math"
        "table" -> "table"
        "divider", "hr" -> "divider"
        else -> raw
    }

    private fun convertTo(rawType: String) {
        val type = normalizeType(rawType)
        if (type == "image") {
            onPickImage()
            return
        }
        val textTypes = setOf("paragraph", "heading1", "heading2", "heading3", "bullet", "numbered", "todo", "quote")
        val cur = focusedBlockIndex
        val blk = blocks.getOrNull(cur)
        if (blk == null) {
            insertBlock(type)
            return
        }
        if (type == "table") {
            if (blk.type == "table") return
            NativeCore.blockDocumentRemoveBlock(cur)
            val ni = NativeCore.blockDocumentInsertTable(cur, 2)
            onContentChanged()
            recycler.post { refreshFromNative(focusBlockIndex = ni) }
            return
        }
        if ((blk.type == "table" || blk.type == "image" || blk.type == "divider") && type in textTypes) {
            val ni = NativeCore.blockDocumentInsertBlock(cur + 1, type, "")
            onContentChanged()
            recycler.post { refreshFromNative(focusBlockIndex = ni, cursorAtStart = false) }
            return
        }
        if (blk.type == type) return
        NativeCore.blockDocumentSetType(cur, type)
        blk.type = type
        onContentChanged()
        recycler.post { refreshFromNative(focusBlockIndex = cur, cursorAtStart = false) }
    }

    // ------------------------------------------------------------------
    // Inline formatting / undo / redo
    // ------------------------------------------------------------------

    fun exec(cmd: String) {
        if (readOnly) return
        when (cmd.lowercase()) {
            "bold" -> toggleCharStyle("bold")
            "italic" -> toggleCharStyle("italic")
            "strike", "strikethrough" -> toggleCharStyle("strike")
            "inlinecode", "code_inline", "inline_code" -> toggleCharStyle("code")
            "link" -> promptLink()
            "undo" -> undo()
            "redo" -> redo()
            else -> convertTo(cmd)
        }
    }

    private fun allCovered(ed: Editable, s: Int, e: Int, pred: (Any) -> Boolean): Boolean {
        for (i in s until e) {
            var ok = false
            for (sp in ed.getSpans(i, i + 1, Any::class.java)) {
                if (pred(sp)) { ok = true; break }
            }
            if (!ok) return false
        }
        return true
    }

    private fun toggleCharStyle(kind: String) {
        val edit = focusedEdit
        val ctx = focusedCtx
        if (edit == null || ctx == null) {
            toast("Tap a block first")
            return
        }
        val ed = edit.text ?: return
        val s = edit.selectionStart.coerceAtLeast(0).coerceAtMost(ed.length)
        val e = edit.selectionEnd.coerceAtLeast(s).coerceAtMost(ed.length)
        if (e <= s) {
            toast("Select some text first")
            return
        }
        val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        when (kind) {
            "bold" -> {
                val pred: (Any) -> Boolean = { it is StyleSpan && (it.style and Typeface.BOLD) != 0 }
                if (allCovered(ed, s, e, pred)) removeMatching(ed, s, e, pred) { sp -> styleWithBit(sp as StyleSpan, Typeface.BOLD) }
                else ed.setSpan(StyleSpan(Typeface.BOLD), s, e, flags)
            }
            "italic" -> {
                val pred: (Any) -> Boolean = { it is StyleSpan && (it.style and Typeface.ITALIC) != 0 }
                if (allCovered(ed, s, e, pred)) removeMatching(ed, s, e, pred) { sp -> styleWithBit(sp as StyleSpan, Typeface.ITALIC) }
                else ed.setSpan(StyleSpan(Typeface.ITALIC), s, e, flags)
            }
            "strike" -> {
                val pred: (Any) -> Boolean = { it is StrikethroughSpan }
                if (allCovered(ed, s, e, pred)) removeMatching(ed, s, e, pred) { StrikethroughSpan() }
                else ed.setSpan(StrikethroughSpan(), s, e, flags)
            }
            "code" -> {
                val pred: (Any) -> Boolean = { it is CodeSpan }
                if (allCovered(ed, s, e, pred)) removeMatching(ed, s, e, pred) { CodeSpan() }
                else ed.setSpan(CodeSpan(), s, e, flags)
            }
        }
        commitEdit(edit, ctx)
    }

    private fun styleWithBit(sp: StyleSpan, removeBit: Int): StyleSpan? {
        val remaining = sp.style and removeBit.inv()
        return if (remaining == 0) null else StyleSpan(remaining)
    }

    private fun removeMatching(ed: Editable, s: Int, e: Int, pred: (Any) -> Boolean, factory: (Any) -> Any?) {
        val found = ed.getSpans(s, e, Any::class.java).filter(pred)
        for (sp in found) {
            val ss = ed.getSpanStart(sp)
            val se = ed.getSpanEnd(sp)
            val flags = ed.getSpanFlags(sp)
            ed.removeSpan(sp)
            if (ss < s) {
                val left = factory(sp)
                if (left != null) ed.setSpan(left, ss, s, flags)
            }
            if (se > e) {
                val right = factory(sp)
                if (right != null) ed.setSpan(right, e, se, flags)
            }
        }
    }

    private fun promptLink() {
        val edit = focusedEdit
        val ctx = focusedCtx
        if (edit == null || ctx == null) {
            toast("Tap a block first")
            return
        }
        val ed = edit.text ?: return
        val s = edit.selectionStart.coerceAtLeast(0).coerceAtMost(ed.length)
        val e = edit.selectionEnd.coerceAtLeast(s).coerceAtMost(ed.length)
        if (e <= s) {
            toast("Select text to link")
            return
        }
        val input = EditText(activity).apply {
            hint = "https://example.com"
            textSize = 16f
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        }
        val wrap = FrameLayout(activity).apply {
            setPadding(dp(20), dp(8), dp(20), 0)
            addView(input, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(46)))
        }
        AlertDialog.Builder(activity)
            .setTitle("Add Link")
            .setView(wrap)
            .setPositiveButton("OK") { _, _ ->
                val url = input.text?.toString()?.trim() ?: ""
                if (url.isEmpty()) return@setPositiveButton
                if (url.lowercase().startsWith("javascript:")) {
                    toast("Invalid link")
                    return@setPositiveButton
                }
                val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
                for (sp in ed.getSpans(s, e, LinkSpan::class.java)) ed.removeSpan(sp)
                ed.setSpan(LinkSpan(url), s, e, flags)
                commitEdit(edit, ctx)
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    fun undo() {
        if (readOnly) return
        if (NativeCore.blockDocumentUndo()) {
            onContentChanged()
            refreshFromNative()
        } else {
            toast("Nothing to undo")
        }
    }

    fun redo() {
        if (readOnly) return
        if (NativeCore.blockDocumentRedo()) {
            onContentChanged()
            refreshFromNative()
        } else {
            toast("Nothing to redo")
        }
    }

    internal fun editCodeLanguage(index: Int) {
        if (readOnly || index !in blocks.indices) return
        val b = blocks[index]
        val input = EditText(activity).apply {
            hint = "e.g. cpp, python, kotlin"
            textSize = 16f
            setSingleLine(true)
            setText(b.language)
        }
        val wrap = FrameLayout(activity).apply {
            setPadding(dp(20), dp(8), dp(20), 0)
            addView(input, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(46)))
        }
        AlertDialog.Builder(activity)
            .setTitle("Code Language")
            .setView(wrap)
            .setPositiveButton("OK") { _, _ ->
                val lang = input.text?.toString()?.trim()?.lowercase() ?: ""
                NativeCore.blockDocumentSetCodeLanguage(index, lang)
                b.language = lang
                onContentChanged()
                adapter.notifyItemChanged(index + 1)
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    internal fun removeBlockConfirm(index: Int) {
        if (readOnly || index !in blocks.indices) return
        AlertDialog.Builder(activity)
            .setTitle("Remove Block")
            .setMessage("Remove this block?")
            .setPositiveButton("Remove") { _, _ ->
                NativeCore.blockDocumentRemoveBlock(index)
                if (focusedBlockIndex == index) focusedBlockIndex = -1
                onContentChanged()
                refreshFromNative()
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    // ------------------------------------------------------------------
    // Adapter & holders
    // ------------------------------------------------------------------

    private abstract inner class BlockHolder(view: View) : RecyclerView.ViewHolder(view) {
        abstract fun focusInput(atStart: Boolean)
    }

    private inner class HeaderHolder : RecyclerView.ViewHolder(LinearLayout(activity)) {
        private val titleEdit: EditText
        private var suppress = false

        init {
            val col = itemView as LinearLayout
            col.orientation = LinearLayout.VERTICAL
            col.setPadding(dp(20), dp(4), dp(20), dp(8))
            if (deleted) {
                val banner = LinearLayout(activity).apply {
                    orientation = LinearLayout.VERTICAL
                    background = roundedBg(ecBannerBg, 12f, ecBannerLine, 1f)
                    setPadding(dp(14), dp(12), dp(14), dp(12))
                }
                val msg = TextView(activity).apply {
                    text = "This note is in Recently Deleted."
                    textSize = 14f
                    setTextColor(ecBannerText)
                }
                banner.addView(msg)
                val row = LinearLayout(activity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    setPadding(0, dp(10), 0, 0)
                }
                val restoreBtn = TextView(activity).apply {
                    text = "Restore"
                    gravity = Gravity.CENTER
                    textSize = 15f
                    setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    setTextColor(Color.WHITE)
                    background = roundedBg(ecGold, 10f)
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    setOnClickListener { onRestore() }
                }
                val purgeBtn = TextView(activity).apply {
                    text = "Delete Permanently"
                    gravity = Gravity.CENTER
                    textSize = 15f
                    setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    setTextColor(ecText)
                    background = roundedBg(Color.WHITE, 10f)
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    setOnClickListener { onPurge() }
                }
                row.addView(restoreBtn, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { rightMargin = dp(5) })
                row.addView(purgeBtn, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(5) })
                banner.addView(row)
                col.addView(banner, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(12)
                })
            }
            if (dateLabel.isNotBlank()) {
                val date = TextView(activity).apply {
                    text = dateLabel
                    textSize = 13f
                    gravity = Gravity.CENTER
                    setTextColor(ecSecondary)
                }
                col.addView(date, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(12)
                })
            }
            titleEdit = EditText(activity).apply {
                hint = "Title"
                textSize = 27f
                setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(ecText)
                setHintTextColor(ecTertiary)
                background = null
                setPadding(0, 0, 0, 0)
                includeFontPadding = false
                setSingleLine(true)
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                isEnabled = !readOnly
                isFocusable = !readOnly
                isFocusableInTouchMode = !readOnly
                isCursorVisible = !readOnly
            }
            col.addView(titleEdit, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            titleEdit.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    if (suppress || readOnly) return
                    val t = s?.toString() ?: ""
                    if (title == t) return
                    title = t
                    NativeCore.blockDocumentSetTitle(t)
                    onContentChanged()
                }
            })
        }

        fun bind() {
            suppress = true
            titleEdit.setText(title)
            suppress = false
        }

        fun focus(selectAll: Boolean) {
            showIme(titleEdit)
            if (selectAll) titleEdit.selectAll() else titleEdit.setSelection(titleEdit.text?.length ?: 0)
        }
    }

    private inner class TextViewHolder : BlockHolder(LinearLayout(activity)) {
        val root: LinearLayout = itemView as LinearLayout
        val marker: TextView
        val checkbox: TextView
        val edit: EditText
        val ctx = EditContext()
        var blockIndex = -1

        init {
            root.orientation = LinearLayout.HORIZONTAL
            root.gravity = Gravity.TOP
            root.setPadding(dp(16), dp(2), dp(16), dp(2))
            marker = TextView(activity).apply {
                gravity = Gravity.TOP
                setTextColor(ecSecondary)
                textSize = 17f
                visibility = View.GONE
                includeFontPadding = false
                setPadding(0, dp(4), dp(8), 0)
            }
            checkbox = TextView(activity).apply {
                gravity = Gravity.CENTER
                textSize = 13f
                visibility = View.GONE
                includeFontPadding = false
                isClickable = true
                setOnClickListener {
                    val idx = blockIndex
                    if (idx !in blocks.indices || readOnly) return@setOnClickListener
                    val b = blocks[idx]
                    val next = !b.checked
                    b.checked = next
                    NativeCore.blockDocumentSetChecked(idx, next)
                    bindCheckedStyle(b)
                    onContentChanged()
                }
            }
            edit = BlockEditText(activity).apply {
                background = null
                setPadding(0, dp(3), 0, dp(3))
                includeFontPadding = false
                isVerticalScrollBarEnabled = false
                overScrollMode = View.OVER_SCROLL_NEVER
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                setLineSpacing(0f, 1.22f)
                setTextColor(ecText)
                setHintTextColor(ecTertiary)
                isEnabled = !readOnly
                isFocusable = !readOnly
                isFocusableInTouchMode = !readOnly
                isCursorVisible = !readOnly
            }
            root.addView(marker, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            root.addView(checkbox, LinearLayout.LayoutParams(dp(24), dp(26)).apply { topMargin = dp(2); rightMargin = dp(8) })
            root.addView(edit, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            attachWatcher(edit, ctx)
            wireFocus(edit, ctx)
            edit.onDeleteAtStart = { handleBlockDeleteKey(edit, blockIndex) }
            edit.setOnKeyListener { _, keyCode, event ->
                if (keyCode == KeyEvent.KEYCODE_DEL && event.action == KeyEvent.ACTION_DOWN) {
                    handleBlockDeleteKey(edit, blockIndex)
                } else false
            }
        }

        private fun configureType(b: BlockData) {
            marker.visibility = View.GONE
            checkbox.visibility = View.GONE
            edit.background = null
            edit.setPadding(0, dp(3), 0, dp(3))
            edit.setTypeface(Typeface.DEFAULT, Typeface.NORMAL)
            edit.setTextColor(ecText)
            edit.textSize = 17f
            edit.hint = BlockMarkdown.placeholderFor(b.type)
            when (b.type) {
                "heading1" -> {
                    edit.textSize = 25f
                    edit.setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    edit.setPadding(0, dp(6), 0, dp(4))
                }
                "heading2" -> {
                    edit.textSize = 21f
                    edit.setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    edit.setPadding(0, dp(5), 0, dp(3))
                }
                "heading3" -> {
                    edit.textSize = 18f
                    edit.setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    edit.setPadding(0, dp(4), 0, dp(3))
                }
                "bullet", "numbered" -> {
                    marker.visibility = View.VISIBLE
                    marker.setTextColor(ecSecondary)
                    marker.textSize = 17f
                    marker.typeface = Typeface.DEFAULT
                }
                "todo" -> {
                    checkbox.visibility = View.VISIBLE
                }
                "quote" -> {
                    edit.setTypeface(Typeface.DEFAULT, Typeface.ITALIC)
                    edit.setTextColor(ecSecondary)
                    edit.background = roundedBg(ecCard, 8f)
                    edit.setPadding(dp(12), dp(8), dp(12), dp(8))
                }
            }
        }

        private fun bindCheckedStyle(b: BlockData) {
            if (b.type != "todo") {
                edit.paintFlags = edit.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
                return
            }
            val checked = b.checked
            if (checked) {
                edit.paintFlags = edit.paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
                edit.setTextColor(ecSecondary)
            } else {
                edit.paintFlags = edit.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
                edit.setTextColor(ecText)
            }
            checkbox.text = if (checked) "✓" else ""
            checkbox.setBackground(if (checked) roundedBg(ecGold, 11f) else roundedBg(Color.TRANSPARENT, 11f, ecTertiary, 1.7f))
            checkbox.setTextColor(Color.WHITE)
        }

        private fun numberedMarker(index: Int): String {
            var n = 1
            var i = index - 1
            while (i >= 0) {
                val p = blocks[i]
                if (p.type == "numbered" && p.indent == blocks[index].indent) {
                    n++
                    i--
                } else break
            }
            return "$n."
        }

        fun bind(index: Int, b: BlockData) {
            blockIndex = index
            ctx.blockIndex = index
            ctx.isCell = false
            ctx.suppress = true
            ctx.newlinePos = -1
            configureType(b)
            val indent = b.indent.coerceIn(0, 6)
            root.setPadding(dp(16 + indent * 20), dp(2), dp(16), dp(2))
            if (b.type == "bullet") marker.text = "•"
            else if (b.type == "numbered") marker.text = numberedMarker(index)
            bindCheckedStyle(b)
            edit.tag = ctx
            edit.setText(BlockMarkdown.buildEditable(b.text))
            ctx.suppress = false
            if (b.type == "todo" && readOnly) checkbox.isClickable = false else checkbox.isClickable = !readOnly
        }

        override fun focusInput(atStart: Boolean) {
            showIme(edit)
            val len = edit.text?.length ?: 0
            edit.setSelection(if (atStart) 0 else len)
        }
    }

    private inner class CodeMathHolder : BlockHolder(LinearLayout(activity)) {
        val root: LinearLayout = itemView as LinearLayout
        val card: LinearLayout
        val label: TextView
        val edit: EditText
        val mathPreview: TextView
        val ctx = EditContext()
        var blockIndex = -1

        init {
            root.orientation = LinearLayout.VERTICAL
            root.setPadding(dp(16), dp(4), dp(16), dp(4))
            card = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                background = roundedBg(ecCard, 10f)
                setPadding(dp(12), dp(10), dp(12), dp(10))
            }
            label = TextView(activity).apply {
                textSize = 12f
                setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(ecSecondary)
                setPadding(0, 0, 0, dp(4))
                isClickable = true
                setOnClickListener { editCodeLanguage(blockIndex) }
            }
            edit = EditText(activity).apply {
                background = null
                setPadding(0, 0, 0, 0)
                includeFontPadding = false
                isVerticalScrollBarEnabled = false
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                setTextColor(ecText)
                setHintTextColor(ecTertiary)
                setLineSpacing(0f, 1.25f)
                isEnabled = !readOnly
                isFocusable = !readOnly
                isFocusableInTouchMode = !readOnly
                isCursorVisible = !readOnly
            }
            mathPreview = TextView(activity).apply {
                textSize = 19f
                setTypeface(Typeface.SERIF, Typeface.NORMAL)
                setTextColor(ecText)
                setPadding(0, dp(8), 0, 0)
                visibility = View.GONE
            }
            card.addView(label)
            card.addView(edit, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            card.addView(mathPreview, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            root.addView(card, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            card.setOnLongClickListener {
                removeBlockConfirm(blockIndex)
                true
            }
            attachWatcher(edit, ctx)
            wireFocus(edit, ctx)
            ctx.onAfterCommit = { e ->
                if (blockIndex in blocks.indices) {
                    val b = blocks[blockIndex]
                    if (b.type == "math") {
                        mathPreview.text = BlockMarkdown.prettyMath(e.text?.toString() ?: "")
                    }
                }
            }
        }

        fun bind(index: Int, b: BlockData) {
            blockIndex = index
            ctx.blockIndex = index
            ctx.isCell = false
            ctx.suppress = true
            ctx.newlinePos = -1
            if (b.type == "code") {
                val lang = b.language.trim()
                label.text = if (lang.isEmpty()) "CODE" else lang.uppercase()
                label.setTextColor(ecSecondary)
                edit.hint = "Write code…"
                edit.textSize = 14f
                edit.setTypeface(Typeface.MONOSPACE, Typeface.NORMAL)
                edit.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                mathPreview.visibility = View.GONE
                label.isClickable = !readOnly
            } else {
                label.text = "MATH"
                label.setTextColor(ecMath)
                edit.hint = "LaTeX expression…"
                edit.textSize = 16f
                edit.setTypeface(Typeface.SERIF, Typeface.ITALIC)
                edit.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                mathPreview.visibility = View.VISIBLE
                mathPreview.text = BlockMarkdown.prettyMath(b.text)
                label.isClickable = false
            }
            edit.tag = ctx
            edit.setText(b.text)
            ctx.suppress = false
        }

        override fun focusInput(atStart: Boolean) {
            showIme(edit)
            val len = edit.text?.length ?: 0
            edit.setSelection(if (atStart) 0 else len)
        }
    }

    private inner class DividerHolder : BlockHolder(FrameLayout(activity)) {
        val root: FrameLayout = itemView as FrameLayout
        val line: View
        var blockIndex = -1

        init {
            root.setPadding(dp(20), dp(12), dp(20), dp(12))
            root.setOnLongClickListener {
                removeBlockConfirm(blockIndex)
                true
            }
            line = View(activity).apply {
                setBackgroundColor(ecSeparator)
            }
            root.addView(line, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(1), Gravity.CENTER_VERTICAL))
        }

        fun bind(index: Int) {
            blockIndex = index
        }

        override fun focusInput(atStart: Boolean) {}
    }

    private inner class ImageHolder : BlockHolder(LinearLayout(activity)) {
        val root: LinearLayout = itemView as LinearLayout
        val imageView: ImageView
        val caption: EditText
        val ctx = EditContext()
        var blockIndex = -1

        init {
            root.orientation = LinearLayout.VERTICAL
            root.setPadding(dp(20), dp(8), dp(20), dp(8))
            imageView = ImageView(activity).apply {
                adjustViewBounds = true
                scaleType = ImageView.ScaleType.FIT_CENTER
                setBackgroundColor(ecPill)
                minimumHeight = dp(40)
                setOnLongClickListener {
                    removeBlockConfirm(blockIndex)
                    true
                }
            }
            caption = EditText(activity).apply {
                hint = "Add a caption…"
                textSize = 13f
                gravity = Gravity.CENTER
                setTextColor(ecSecondary)
                setHintTextColor(ecTertiary)
                background = null
                setPadding(0, dp(6), 0, dp(2))
                includeFontPadding = false
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                isEnabled = !readOnly
                isFocusable = !readOnly
                isFocusableInTouchMode = !readOnly
                isCursorVisible = !readOnly
            }
            root.addView(imageView, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            root.addView(caption, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            attachWatcher(caption, ctx)
            wireFocus(caption, ctx)
        }

        private fun loadImage(src: String) {
            imageView.setImageDrawable(null)
            if (src.isEmpty()) return
            if (src.startsWith("http://") || src.startsWith("https://")) return
            val name = if (src.startsWith("attachments/")) src.removePrefix("attachments/") else src
            val file = File(File(activity.filesDir, "coninote/attachments"), name)
            if (!file.exists()) return
            try {
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeFile(file.absolutePath, bounds)
                var sample = 1
                while (bounds.outWidth / sample > 1400 || bounds.outHeight / sample > 1400) sample *= 2
                val opts = BitmapFactory.Options().apply { inSampleSize = sample }
                val bmp = BitmapFactory.decodeFile(file.absolutePath, opts)
                if (bmp != null) imageView.setImageBitmap(bmp)
            } catch (_: Throwable) {
            }
        }

        fun bind(index: Int, b: BlockData) {
            blockIndex = index
            ctx.blockIndex = index
            ctx.isCell = false
            ctx.suppress = true
            ctx.newlinePos = -1
            loadImage(b.src)
            caption.tag = ctx
            caption.setText(b.text)
            ctx.suppress = false
        }

        override fun focusInput(atStart: Boolean) {
            showIme(caption)
            caption.setSelection(caption.text?.length ?: 0)
        }
    }

    private inner class TableHolder : BlockHolder(LinearLayout(activity)) {
        val root: LinearLayout = itemView as LinearLayout
        val scroll: HorizontalScrollView
        val tableCol: LinearLayout
        val buttons: LinearLayout
        var blockIndex = -1

        init {
            root.orientation = LinearLayout.VERTICAL
            root.setPadding(dp(16), dp(6), dp(16), dp(6))
            scroll = HorizontalScrollView(activity).apply {
                isHorizontalScrollBarEnabled = false
            }
            tableCol = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
            }
            scroll.addView(tableCol, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT))
            buttons = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, dp(6), 0, 0)
            }
            root.addView(scroll, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            root.addView(buttons, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        }

        private fun makeCell(text: String, header: Boolean, row: Int, col: Int): EditText {
            val cell = EditText(activity).apply {
                textSize = 14f
                minWidth = dp(112)
                maxWidth = dp(210)
                minHeight = dp(40)
                setPadding(dp(8), dp(6), dp(8), dp(6))
                includeFontPadding = false
                background = roundedBg(if (header) ecPill else Color.WHITE, 0f, ecSeparator, 1f)
                setTextColor(ecText)
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
                if (header) setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                isEnabled = !readOnly
                isFocusable = !readOnly
                isFocusableInTouchMode = !readOnly
                isCursorVisible = !readOnly
            }
            val ctx = EditContext().apply {
                blockIndex = this@TableHolder.blockIndex
                isCell = true
                this.header = header
                this.row = row
                this.col = col
            }
            cell.tag = ctx
            attachWatcher(cell, ctx)
            wireFocus(cell, ctx)
            ctx.suppress = true
            cell.setText(BlockMarkdown.buildEditable(text))
            ctx.suppress = false
            if (header && !readOnly) {
                val placeholder = "Column " + (col + 1)
                cell.setOnClickListener {
                    if (cell.text?.toString() == placeholder) {
                        cell.post {
                            if (cell.hasFocus() && cell.text?.toString() == placeholder) cell.selectAll()
                        }
                    }
                }
            }
            return cell
        }

        private fun makeActionButton(label: String, action: () -> Unit): TextView {
            return TextView(activity).apply {
                text = label
                textSize = 13f
                setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(ecGold)
                gravity = Gravity.CENTER
                background = roundedBg(ecPill, 8f)
                setPadding(dp(12), dp(7), dp(12), dp(7))
                isClickable = true
                setOnClickListener { action() }
            }
        }

        fun bind(index: Int, b: BlockData) {
            blockIndex = index
            tableCol.removeAllViews()
            buttons.removeAllViews()
            val width = maxOf(b.headers.size, 1)
            if (b.headers.isNotEmpty()) {
                val rowView = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
                for (c in 0 until width) {
                    val t = b.headers.getOrElse(c) { "" }
                    rowView.addView(makeCell(t, true, -1, c), LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
                }
                tableCol.addView(rowView)
            }
            for (r in b.rows.indices) {
                val row = b.rows[r]
                val rowView = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
                for (c in 0 until width) {
                    rowView.addView(makeCell(row.getOrElse(c) { "" }, false, r, c), LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
                }
                tableCol.addView(rowView)
            }
            if (!readOnly) {
                buttons.addView(makeActionButton("+ Row") {
                    NativeCore.blockDocumentAddTableRow(blockIndex)
                    onContentChanged()
                    refreshFromNative()
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { rightMargin = dp(8) })
                buttons.addView(makeActionButton("+ Column") {
                    NativeCore.blockDocumentAddTableColumn(blockIndex)
                    onContentChanged()
                    refreshFromNative()
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
                buttons.addView(makeActionButton("Delete") {
                    removeBlockConfirm(blockIndex)
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { leftMargin = dp(8) })
            }
        }

        override fun focusInput(atStart: Boolean) {}
    }

    private inner class BlockAdapter : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
        override fun getItemCount(): Int = 1 + blocks.size

        override fun getItemViewType(position: Int): Int {
            if (position == 0) return VT_HEADER
            val t = blocks.getOrNull(position - 1)?.type ?: "paragraph"
            return when (t) {
                "code", "math" -> VT_CODE
                "divider" -> VT_DIVIDER
                "image" -> VT_IMAGE
                "table" -> VT_TABLE
                else -> VT_TEXT
            }
        }

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
            val holder = when (viewType) {
                VT_HEADER -> HeaderHolder()
                VT_CODE -> CodeMathHolder()
                VT_DIVIDER -> DividerHolder()
                VT_IMAGE -> ImageHolder()
                VT_TABLE -> TableHolder()
                else -> TextViewHolder()
            }
            val lp = holder.itemView.layoutParams as? RecyclerView.LayoutParams
                ?: RecyclerView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            lp.width = ViewGroup.LayoutParams.MATCH_PARENT
            lp.height = ViewGroup.LayoutParams.WRAP_CONTENT
            holder.itemView.layoutParams = lp
            return holder
        }

        override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
            if (holder is HeaderHolder) {
                holder.bind()
                return
            }
            val idx = position - 1
            val b = blocks.getOrNull(idx) ?: return
            when (holder) {
                is TextViewHolder -> holder.bind(idx, b)
                is CodeMathHolder -> holder.bind(idx, b)
                is DividerHolder -> holder.bind(idx)
                is ImageHolder -> holder.bind(idx, b)
                is TableHolder -> holder.bind(idx, b)
            }
        }
    }

    companion object {
        private const val VT_HEADER = 0
        private const val VT_TEXT = 1
        private const val VT_CODE = 2
        private const val VT_DIVIDER = 3
        private const val VT_IMAGE = 4
        private const val VT_TABLE = 5
    }
}