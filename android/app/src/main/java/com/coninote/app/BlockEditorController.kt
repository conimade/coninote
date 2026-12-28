package com.coninote.app

import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputType
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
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

    private data class DocPoint(val block: Int, val pos: Int)
    private data class SelHandlePos(val x: Float, val y: Float)
    private enum class SelectDrag { NONE, WORD, HANDLE }

    private val density = activity.resources.displayMetrics.density
    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    private var title: String = "New Note"
    private val blocks = ArrayList<BlockData>()
    private var focusedEdit: EditText? = null
    private var focusedCtx: EditContext? = null
    private var focusedBlockIndex: Int = -1
    private var slashPopup: PopupMenu? = null
    private var slashTargetIndex: Int = -1

    // In-editor cross-block selection state.
    private var selStart: DocPoint? = null
    private var selEnd: DocPoint? = null
    private var wordStart: DocPoint? = null
    private var wordEnd: DocPoint? = null
    private var dragAnchor: DocPoint? = null
    private var dragMode = SelectDrag.NONE
    private var lastTouchDown = false
    private var tapCandidate = false
    private var longPressTriggered = false
    private var downX = 0f
    private var downY = 0f
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var menuMode = MENU_NONE
    private var builtMenuMode = -1
    private var lastTextColor = Color.parseColor("#1C1C1E")
    private var lastBgColor = Color.parseColor("#FFF3B0")
    private var menuAnchorX = 0f
    private var menuAnchorY = 0f
    private var autoScrollDir = 0
    private var autoScrollPosted = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private val touchSlop = ViewConfiguration.get(activity).scaledTouchSlop
    private val handleRadius = dp(6).toFloat()
    private val selColor = Color.parseColor("#33007AFF")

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
    private val selectionOverlay = SelectionOverlayView(activity)
    private val selectionBar: LinearLayout = buildSelectionBar()
    private val selectionContainer: FrameLayout = FrameLayout(activity).apply {
        addView(recycler, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        addView(selectionOverlay, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        addView(selectionBar, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT).apply {
            gravity = Gravity.TOP or Gravity.START
        })
    }
    val view: View get() = selectionContainer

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

    // ------------------------------------------------------------------
    // In-editor document selection (long press + drag across blocks)
    // ------------------------------------------------------------------

    private fun buildSelectionBar(): LinearLayout {
        return LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(Color.parseColor("#E61C1C1E"), 20f)
            elevation = dp(6).toFloat()
            setPadding(dp(4), 0, dp(4), 0)
            visibility = View.GONE
            isClickable = true
        }
    }

    private fun addFormatButton(
        bar: LinearLayout,
        label: String,
        desc: String,
        textSize: Float,
        active: Boolean = false,
        strike: Boolean = false,
        bgColor: Int? = null,
        underlineColor: Int? = null,
        onClick: (View) -> Unit
    ) {
        val content: View = when {
            underlineColor != null -> LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(dp(7), dp(6), dp(7), dp(4))
                addView(TextView(activity).apply {
                    text = label
                    this.textSize = textSize
                    typeface = Typeface.DEFAULT_BOLD
                    setTextColor(Color.WHITE)
                    gravity = Gravity.CENTER
                    includeFontPadding = false
                })
                addView(View(activity).apply {
                    background = roundedBg(underlineColor, 2f, Color.parseColor("#80FFFFFF"), 1f)
                }, LinearLayout.LayoutParams(dp(15), dp(4)).apply { topMargin = dp(1) })
            }
            bgColor != null -> LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                setPadding(dp(3), 0, dp(3), 0)
                addView(TextView(activity).apply {
                    text = label
                    this.textSize = textSize
                    typeface = Typeface.DEFAULT_BOLD
                    setTextColor(ecText)
                    gravity = Gravity.CENTER
                    includeFontPadding = false
                    setPadding(dp(5), dp(2), dp(5), dp(2))
                    background = roundedBg(bgColor, 4f)
                })
            }
            else -> FrameLayout(activity).apply {
                setPadding(dp(4), dp(4), dp(4), dp(4))
                addView(TextView(activity).apply {
                    text = label
                    this.textSize = textSize
                    typeface = Typeface.DEFAULT_BOLD
                    setTextColor(Color.WHITE)
                    gravity = Gravity.CENTER
                    includeFontPadding = false
                    if (strike) paintFlags = paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
                }, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
            }
        }
        content.minimumWidth = dp(34)
        content.minimumHeight = dp(34)
        if (active && bgColor == null) {
            content.background = roundedBg(Color.parseColor("#40FFFFFF"), 8f)
        }
        content.isClickable = true
        content.contentDescription = desc
        content.setOnClickListener { v -> onClick(v) }
        bar.addView(content, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(38)))
    }

    private fun addBarSeparator(bar: LinearLayout) {
        val sep = View(activity).apply { setBackgroundColor(Color.parseColor("#33FFFFFF")) }
        bar.addView(sep, LinearLayout.LayoutParams(dp(1), dp(20)).apply {
            setMargins(dp(3), dp(9), dp(3), dp(9))
        })
    }

    private fun rebuildFloatingMenu(mode: Int) {
        val bar = selectionBar
        bar.removeAllViews()
        fun addBtn(labelRes: Int, action: () -> Unit) {
            val tv = TextView(activity).apply {
                text = activity.getString(labelRes)
                textSize = 14f
                setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(Color.WHITE)
                gravity = Gravity.CENTER
                setPadding(dp(12), dp(9), dp(12), dp(9))
                isClickable = true
                setOnClickListener {
                    hideFloatingMenu()
                    action()
                }
            }
            bar.addView(tv)
        }
        if (mode == MENU_SELECTION) {
            // Word-style horizontal mini toolbar for the current selection.
            addFormatButton(bar, "B", "Bold", 15f, active = selectionStyleActive("bold")) {
                toggleCharStyle("bold")
            }
            addFormatButton(bar, "I", "Italic", 15f, active = selectionStyleActive("italic")) {
                toggleCharStyle("italic")
            }
            addFormatButton(bar, "S", "Strikethrough", 14f, active = selectionStyleActive("strike"), strike = true) {
                toggleCharStyle("strike")
            }
            addFormatButton(bar, "</>", "Inline Code", 11f, active = selectionStyleActive("code")) {
                toggleCharStyle("code")
            }
            addFormatButton(bar, "A▾", "Font Size", 12f) {
                showFloatingFontSizePicker()
            }
            addFormatButton(bar, "A", "Text Color", 15f, underlineColor = lastTextColor) {
                showFloatingColorPicker("Text Color", textColorPalette()) { color ->
                    lastTextColor = color ?: Color.parseColor("#1C1C1E")
                    setSelectionTextColor(color)
                }
            }
            addFormatButton(bar, "A", "Background Color", 14f, bgColor = lastBgColor) {
                showFloatingColorPicker("Background Color", backgroundPalette()) { color ->
                    lastBgColor = color ?: Color.parseColor("#FFF3B0")
                    setSelectionBackgroundColor(color)
                }
            }
            addBarSeparator(bar)
            addFormatButton(bar, "⋯", "More", 18f) { anchor ->
                showSelectionOverflow(anchor)
            }
        } else {
            addBtn(R.string.edit_menu_paste) { pasteFromClipboard() }
            addBtn(R.string.edit_menu_select) { selectAtMenuAnchor() }
            addBtn(R.string.edit_menu_select_all) { selectAllText() }
        }
        builtMenuMode = mode
    }

    private fun textColorPalette(): List<Int> = listOf(
        Color.parseColor("#1C1C1E"),
        Color.parseColor("#8E8E93"),
        Color.parseColor("#FF3B30"),
        Color.parseColor("#FF9500"),
        Color.parseColor("#E5A900"),
        Color.parseColor("#34C759"),
        Color.parseColor("#30B0C7"),
        Color.parseColor("#007AFF"),
        Color.parseColor("#5856D6"),
        Color.parseColor("#AF52DE"),
        Color.parseColor("#FF2D55")
    )

    private fun backgroundPalette(): List<Int> = listOf(
        Color.parseColor("#FFF3B0"),
        Color.parseColor("#FFE0B2"),
        Color.parseColor("#FFCDD2"),
        Color.parseColor("#F8BBD0"),
        Color.parseColor("#E1BEE7"),
        Color.parseColor("#BBDEFB"),
        Color.parseColor("#B2EBF2"),
        Color.parseColor("#C8E6C9"),
        Color.parseColor("#F0F4C3"),
        Color.parseColor("#E0E0E0")
    )

    private fun showFloatingColorPicker(title: String, colors: List<Int>, onPick: (Int?) -> Unit) {
        val initial = if (title.contains("Background")) lastBgColor else lastTextColor
        showConiColorPicker(activity, title, colors, initial, onPick)
    }

    private fun showFloatingFontSizePicker() {
        val sizes = intArrayOf(12, 14, 16, 18, 20, 24, 28, 32, 40, 48)
        val labels = Array(sizes.size + 1) { i -> if (i == 0) "Default Size" else "${sizes[i - 1]} sp" }
        AlertDialog.Builder(activity)
            .setTitle("Font Size")
            .setItems(labels) { _, which ->
                setSelectionFontSize(if (which == 0) 0 else sizes[which - 1])
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun showSelectionOverflow(anchor: View) {
        val popup = PopupMenu(activity, anchor)
        popup.menu.add("Copy").setOnMenuItemClickListener {
            hideFloatingMenu()
            copySelectionToClipboard()
            true
        }
        popup.menu.add("Cut").setOnMenuItemClickListener {
            hideFloatingMenu()
            cutSelectionToClipboard()
            true
        }
        popup.menu.add("Select All").setOnMenuItemClickListener {
            selectAllText()
            true
        }
        popup.menu.add("Deselect").setOnMenuItemClickListener {
            clearSelection()
            true
        }
        popup.show()
    }

    private fun showFloatingMenu(mode: Int, anchorX: Float, anchorY: Float) {
        menuMode = mode
        menuAnchorX = anchorX
        menuAnchorY = anchorY
        if (builtMenuMode != mode) rebuildFloatingMenu(mode)
        selectionBar.visibility = View.VISIBLE
        positionSelectionBar()
    }

    private fun hideFloatingMenu(keepMode: Boolean = false) {
        selectionBar.visibility = View.GONE
        if (!keepMode) menuMode = MENU_NONE
    }

    private val selectionTouchListener = object : RecyclerView.OnItemTouchListener {
        override fun onInterceptTouchEvent(rv: RecyclerView, e: MotionEvent): Boolean {
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = e.x
                    downY = e.y
                    lastTouchX = e.x
                    lastTouchY = e.y
                    tapCandidate = false
                    longPressTriggered = false
                    hideFloatingMenu()
                    if (hasSelection()) {
                        val ds = handleHitDistance(e.x, e.y, true)
                        val de = handleHitDistance(e.x, e.y, false)
                        val radius = dp(30).toFloat()
                        if (ds <= radius || de <= radius) {
                            val startCloser = ds <= de
                            dragAnchor = if (startCloser) selEnd else selStart
                            if (dragAnchor != null) {
                                dragMode = SelectDrag.HANDLE
                                lastTouchDown = false
                                return true
                            }
                        }
                        clearSelection()
                    }
                    lastTouchDown = true
                    tapCandidate = true
                    scheduleFallbackLongPress()
                    return false
                }
                MotionEvent.ACTION_MOVE -> {
                    lastTouchX = e.x
                    lastTouchY = e.y
                    if (dragMode != SelectDrag.NONE) return true
                    if (lastTouchDown && hypot((e.x - downX).toDouble(), (e.y - downY).toDouble()) > touchSlop) {
                        cancelFallbackLongPress()
                        tapCandidate = false
                    }
                    return false
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    lastTouchX = e.x
                    lastTouchY = e.y
                    cancelFallbackLongPress()
                    val wasTap = e.actionMasked == MotionEvent.ACTION_UP &&
                        tapCandidate && !longPressTriggered && dragMode == SelectDrag.NONE
                    lastTouchDown = false
                    tapCandidate = false
                    if (dragMode != SelectDrag.NONE) return true
                    if (wasTap) {
                        val tx = e.x
                        val ty = e.y
                        recycler.post {
                            if (!hasSelection() && dragMode == SelectDrag.NONE) {
                                showFloatingMenu(MENU_TAP, tx, ty)
                            }
                        }
                    }
                    return false
                }
                MotionEvent.ACTION_POINTER_DOWN -> {
                    cancelFallbackLongPress()
                    lastTouchDown = false
                    tapCandidate = false
                    return dragMode != SelectDrag.NONE
                }
            }
            return false
        }

        override fun onTouchEvent(rv: RecyclerView, e: MotionEvent) {
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    lastTouchX = e.x
                    lastTouchY = e.y
                    if (dragMode == SelectDrag.NONE) {
                        downX = e.x
                        downY = e.y
                        lastTouchDown = true
                        tapCandidate = true
                    }
                }
                MotionEvent.ACTION_MOVE -> {
                    lastTouchX = e.x
                    lastTouchY = e.y
                    if (dragMode != SelectDrag.NONE) updateDrag(e.x, e.y)
                }
                MotionEvent.ACTION_UP -> {
                    lastTouchX = e.x
                    lastTouchY = e.y
                    cancelFallbackLongPress()
                    if (dragMode != SelectDrag.NONE) {
                        updateDrag(e.x, e.y)
                        finishDrag()
                    }
                    lastTouchDown = false
                    tapCandidate = false
                }
                MotionEvent.ACTION_CANCEL -> {
                    cancelFallbackLongPress()
                    lastTouchDown = false
                    tapCandidate = false
                    if (dragMode != SelectDrag.NONE) finishDrag()
                }
            }
        }

        override fun onRequestDisallowInterceptTouchEvent(disallowIntercept: Boolean) {}
    }

    init {
        recycler.addOnItemTouchListener(selectionTouchListener)
        recycler.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(rv: RecyclerView, dx: Int, dy: Int) {
                if (menuMode == MENU_TAP) hideFloatingMenu()
            }
        })
    }

    private val autoScrollRunnable = object : Runnable {
        override fun run() {
            autoScrollPosted = false
            if (dragMode == SelectDrag.NONE || autoScrollDir == 0) return
            recycler.scrollBy(0, autoScrollDir * dp(14))
            if (dragMode != SelectDrag.NONE) updateDrag(lastTouchX, lastTouchY)
        }
    }

    // Fallback long press for areas without an enabled EditText (dividers, table
    // borders, and read-only notes in Recently Deleted).
    private val fallbackLongPressRunnable = object : Runnable {
        override fun run() {
            if (dragMode != SelectDrag.NONE || !lastTouchDown) return
            lastTouchDown = false
            tapCandidate = false
            if (touchOnEditableImage(downX, downY)) return
            longPressTriggered = true
            startSelectionAt(downX, downY)
        }
    }

    private fun scheduleFallbackLongPress() {
        mainHandler.removeCallbacks(fallbackLongPressRunnable)
        mainHandler.postDelayed(fallbackLongPressRunnable, ViewConfiguration.getLongPressTimeout().toLong() + 60L)
    }

    private fun cancelFallbackLongPress() {
        mainHandler.removeCallbacks(fallbackLongPressRunnable)
    }

    private fun touchOnEditableImage(x: Float, y: Float): Boolean {
        if (readOnly) return false
        for (i in 0 until recycler.childCount) {
            val c = recycler.getChildAt(i)
            if (y < c.top || y > c.bottom) continue
            val holder = recycler.getChildViewHolder(c)
            if (holder is ImageHolder) {
                val loc = IntArray(2)
                getViewLocInRecycler(holder.imageView, loc)
                return y >= loc[1] && y <= loc[1] + holder.imageView.height
            }
        }
        return false
    }

    private fun updateAutoScroll(x: Float, y: Float) {
        if (dragMode == SelectDrag.NONE) {
            autoScrollDir = 0
            return
        }
        val top = dp(48).toFloat()
        val bottom = (recycler.height - dp(48)).toFloat()
        val dir = when {
            y < top && recycler.canScrollVertically(-1) -> -1
            y > bottom && recycler.canScrollVertically(1) -> 1
            else -> 0
        }
        autoScrollDir = dir
        if (dir != 0) {
            if (!autoScrollPosted) {
                autoScrollPosted = true
                mainHandler.postDelayed(autoScrollRunnable, 16)
            }
        } else {
            autoScrollPosted = false
            mainHandler.removeCallbacks(autoScrollRunnable)
        }
    }

    private fun cancelAutoScroll() {
        autoScrollDir = 0
        autoScrollPosted = false
        mainHandler.removeCallbacks(autoScrollRunnable)
    }

    private fun hasSelection(): Boolean {
        val s = selStart ?: return false
        val e = selEnd ?: return false
        return cmpDoc(s, e) < 0
    }

    fun clearSelectionIfAny(): Boolean {
        if (selStart != null || selEnd != null || dragMode != SelectDrag.NONE) {
            clearSelection()
            return true
        }
        if (menuMode != MENU_NONE || selectionBar.visibility == View.VISIBLE) {
            hideFloatingMenu()
            return true
        }
        return false
    }

    private fun clearSelection() {
        cancelAutoScroll()
        cancelFallbackLongPress()
        dragMode = SelectDrag.NONE
        dragAnchor = null
        wordStart = null
        wordEnd = null
        selStart = null
        selEnd = null
        lastTouchDown = false
        tapCandidate = false
        hideFloatingMenu()
        selectionOverlay.invalidate()
        applySelectionToVisible()
    }

    private fun clipboardManager(): ClipboardManager? =
        activity.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    private fun copySelectionToClipboard() {
        val text = selectedText()
        if (text.isEmpty()) {
            toast("Select some text first")
            return
        }
        val cm = clipboardManager()
        if (cm == null) {
            toast("Clipboard unavailable")
            return
        }
        cm.setPrimaryClip(ClipData.newPlainText("coninote", text))
        toast("Copied to clipboard")
        clearSelection()
    }

    private fun cutSelectionToClipboard() {
        if (readOnly) {
            toast("This note is read-only")
            return
        }
        val text = selectedText()
        if (text.isEmpty()) {
            toast("Select some text first")
            return
        }
        val cm = clipboardManager()
        if (cm == null) {
            toast("Clipboard unavailable")
            return
        }
        cm.setPrimaryClip(ClipData.newPlainText("coninote", text))
        deleteCurrentSelection()
        toast("Cut to clipboard")
    }

    private fun keepSelectionForAdjust() {
        if (hasSelection()) {
            selectionOverlay.invalidate()
            positionSelectionBar()
        }
    }

    private fun selectAtMenuAnchor() {
        startSelectionAt(menuAnchorX, menuAnchorY)
    }

    private fun pasteFromClipboard() {
        if (readOnly) {
            toast("This note is read-only")
            return
        }
        val cm = clipboardManager()
        val clip = cm?.primaryClip
        if (clip == null || clip.itemCount <= 0) {
            toast("Clipboard is empty")
            return
        }
        val text = clip.getItemAt(0).coerceToText(activity)?.toString() ?: ""
        if (text.isEmpty()) {
            toast("Clipboard is empty")
            return
        }
        val edit = focusedEditAtMenuAnchor()
        if (edit != null) {
            val ed = edit.text
            if (ed != null) {
                val s = edit.selectionStart.coerceAtLeast(0).coerceAtMost(ed.length)
                val e = edit.selectionEnd.coerceAtLeast(s).coerceAtMost(ed.length)
                val singleLine = edit.maxLines == 1 ||
                    (edit.inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE) == 0
                val ins = if (singleLine) text.replace(Regex("[\\r\\n]+"), " ") else text
                ed.replace(s, e, ins)
                return
            }
        }
        insertPastedTextAtPoint(text)
    }

    private fun focusedEditAtMenuAnchor(): EditText? {
        val edit = activity.currentFocus as? EditText ?: return null
        if (!edit.hasFocus() || !edit.isEnabled) return null
        val loc = IntArray(2)
        getViewLocInRecycler(edit, loc)
        return if (menuAnchorX >= loc[0] && menuAnchorX <= loc[0] + edit.width &&
            menuAnchorY >= loc[1] && menuAnchorY <= loc[1] + edit.height) edit else null
    }

    private fun insertPastedTextAtPoint(text: String) {
        val lines = text.replace("\r\n", "\n").replace('\r', '\n').split('\n')
        val pt = hitTestPoint(menuAnchorX, menuAnchorY)
        val target = pt.block
        if (target == -1) {
            val ed = BlockMarkdown.buildEditable(title)
            val pos = pt.pos.coerceIn(0, ed.length)
            ed.insert(pos, text.replace("\r\n", " ").replace('\n', ' '))
            val md = BlockMarkdown.serialize(ed)
            title = md
            NativeCore.blockDocumentSetTitle(md)
        } else if (target in blocks.indices && !isAtomicBlock(target)) {
            val b = blocks[target]
            val len = blockLength(target)
            val pos = pt.pos.coerceIn(0, len)
            val first = lines.firstOrNull() ?: ""
            val rest = if (lines.size > 1) lines.subList(1, lines.size) else emptyList()
            val isRaw = b.type == "code" || b.type == "math" || b.type == "image"
            val newText = if (isRaw) {
                val at = pos.coerceAtMost(b.text.length)
                b.text.substring(0, at) + first + b.text.substring(at)
            } else {
                val ed = BlockMarkdown.buildEditable(b.text)
                ed.insert(pos, first)
                BlockMarkdown.serialize(ed)
            }
            setBlockTextAndNative(target, newText)
            var insertAt = target + 1
            for (line in rest) {
                NativeCore.blockDocumentInsertBlock(insertAt, "paragraph", BlockMarkdown.escapeMd(line))
                insertAt++
            }
        } else {
            val insertAtStart = if (target in blocks.indices) target + 1 else blocks.size
            var insertAt = insertAtStart
            for (line in lines) {
                NativeCore.blockDocumentInsertBlock(insertAt, "paragraph", BlockMarkdown.escapeMd(line))
                insertAt++
            }
        }
        clearSelection()
        onContentChanged()
        refreshFromNative()
    }

    private fun setBlockTextAndNative(idx: Int, md: String) {
        if (idx !in blocks.indices) return
        blocks[idx].text = md
        NativeCore.blockDocumentSetText(idx, md)
    }

    private fun deleteCurrentSelection() {
        val s = selStart
        val e = selEnd
        if (s == null || e == null || cmpDoc(s, e) >= 0) return
        if (s.block == -1) {
            val ed = BlockMarkdown.buildEditable(title)
            val titleEnd = if (e.block == -1) e.pos else ed.length
            val a = s.pos.coerceIn(0, ed.length)
            val z = titleEnd.coerceIn(a, ed.length)
            ed.delete(a, z)
            val newTitle = BlockMarkdown.serialize(ed)
            title = newTitle
            NativeCore.blockDocumentSetTitle(newTitle)
            if (e.block == -1) {
                clearSelection()
                onContentChanged()
                refreshFromNative()
                return
            }
            deleteBlockRange(0, 0, e.block, e.pos)
        } else {
            deleteBlockRange(s.block, s.pos, e.block, e.pos)
        }
        clearSelection()
        onContentChanged()
        refreshFromNative()
    }

    private fun deleteBlockRange(b0: Int, p0: Int, b1: Int, p1: Int) {
        if (b0 !in blocks.indices || b1 !in blocks.indices) return
        if (b0 == b1) {
            val b = blocks[b0]
            if (isAtomicBlock(b0)) {
                NativeCore.blockDocumentRemoveBlock(b0)
                return
            }
            val len = blockLength(b0)
            val a = p0.coerceIn(0, len)
            val z = p1.coerceIn(a, len)
            val raw = b.type == "code" || b.type == "math" || b.type == "image"
            val newMd = if (raw) {
                b.text.removeRange(a.coerceAtMost(b.text.length), z.coerceAtMost(b.text.length))
            } else {
                val ed = BlockMarkdown.buildEditable(b.text)
                ed.delete(a, z)
                BlockMarkdown.serialize(ed)
            }
            setBlockTextAndNative(b0, newMd)
            return
        }
        if (b0 > b1) return
        val startAtomic = isAtomicBlock(b0)
        val endAtomic = isAtomicBlock(b1)
        val prefix = if (startAtomic) "" else blockSliceMd(b0, 0, p0)
        val suffix = if (endAtomic) "" else blockSliceMd(b1, p1, blockLength(b1))
        when {
            !startAtomic && !endAtomic -> {
                setBlockTextAndNative(b0, prefix + suffix)
                for (i in b1 downTo b0 + 1) NativeCore.blockDocumentRemoveBlock(i)
            }
            !startAtomic && endAtomic -> {
                setBlockTextAndNative(b0, prefix)
                for (i in b1 downTo b0 + 1) NativeCore.blockDocumentRemoveBlock(i)
            }
            startAtomic && !endAtomic -> {
                setBlockTextAndNative(b1, suffix)
                for (i in b1 - 1 downTo b0) NativeCore.blockDocumentRemoveBlock(i)
            }
            else -> {
                for (i in b1 downTo b0) NativeCore.blockDocumentRemoveBlock(i)
            }
        }
        val remaining = blocks.size - when {
            !startAtomic && !endAtomic -> b1 - b0
            !startAtomic && endAtomic -> b1 - b0
            startAtomic && !endAtomic -> b1 - b0
            else -> b1 - b0 + 1
        }
        if (remaining <= 0) {
            NativeCore.blockDocumentInsertBlock(0, "paragraph", "")
        }
    }

    private fun blockSliceMd(idx: Int, from: Int, to: Int): String {
        val b = blocks.getOrNull(idx) ?: return ""
        val len = blockLength(idx)
        val a = from.coerceIn(0, len)
        val z = to.coerceIn(a, len)
        if (b.type == "code" || b.type == "math" || b.type == "image") {
            return b.text.substring(a.coerceAtMost(b.text.length), z.coerceAtMost(b.text.length))
        }
        if (b.type == "table" || b.type == "divider") return ""
        val ed = BlockMarkdown.buildEditable(b.text)
        val sub = SpannableStringBuilder(ed.subSequence(a, z))
        return BlockMarkdown.serialize(sub)
    }

    fun selectAllText() {
        val last = blocks.indices.lastOrNull { blockLength(it) > 0 }
        val hasTitle = blockLength(-1) > 0
        if (!hasTitle && last == null) {
            toast("Nothing to copy")
            return
        }
        clearNativeFocusForSelection()
        wordStart = null
        wordEnd = null
        dragAnchor = null
        val s: DocPoint
        val e: DocPoint
        if (hasTitle) {
            s = DocPoint(-1, 0)
            e = if (last != null) DocPoint(last, blockLength(last)) else DocPoint(-1, blockLength(-1))
        } else {
            s = DocPoint(0, 0)
            e = DocPoint(last!!, blockLength(last))
        }
        val (ns, ne) = normalizeSelection(s, e)
        selStart = ns
        selEnd = ne
        dragMode = SelectDrag.NONE
        updateSelectionVisuals()
    }

    private fun wireLongPress(edit: EditText) {
        val be = edit as? BlockEditText ?: return
        be.onLongPress = {
            if (readOnly || dragMode != SelectDrag.NONE || hasSelection() || !lastTouchDown) {
                false
            } else {
                cancelFallbackLongPress()
                lastTouchDown = false
                tapCandidate = false
                longPressTriggered = true
                startSelectionAt(downX, downY)
                true
            }
        }
    }

    private fun clearNativeFocusForSelection() {
        try {
            val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.hideSoftInputFromWindow(recycler.windowToken, 0)
        } catch (_: Throwable) {
        }
        val cur = activity.currentFocus
        if (cur != null) {
            if (cur is EditText) {
                try {
                    val n = cur.text?.length ?: 0
                    val p = cur.selectionEnd.coerceIn(0, n)
                    cur.setSelection(p)
                } catch (_: Throwable) {
                }
            }
            cur.clearFocus()
        }
    }

    private fun startSelectionAt(x: Float, y: Float) {
        cancelAutoScroll()
        val pt = hitTestPoint(x, y)
        clearNativeFocusForSelection()
        dragAnchor = null
        if (pt.block >= 0 && isAtomicBlock(pt.block)) {
            val a = DocPoint(pt.block, 0)
            val b = DocPoint(pt.block, blockLength(pt.block))
            wordStart = a
            wordEnd = b
            val (ns, ne) = normalizeSelection(a, b)
            selStart = ns
            selEnd = ne
        } else {
            val text = selectableText(pt.block)
            val (ws, we) = wordBounds(text, pt.pos)
            val a = DocPoint(pt.block, ws)
            val b = DocPoint(pt.block, we)
            wordStart = a
            wordEnd = b
            val (ns, ne) = normalizeSelection(a, b)
            selStart = ns
            selEnd = ne
        }
        dragMode = SelectDrag.WORD
        updateSelectionVisuals()
        try {
            recycler.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        } catch (_: Throwable) {
        }
    }

    private fun wordBounds(text: String, offset: Int): Pair<Int, Int> {
        if (text.isEmpty()) return 0 to 0
        var i = offset.coerceIn(0, text.length - 1)
        fun isWordChar(c: Char): Boolean {
            if (c.isWhitespace() || c == '\n' || c == '\r') return false
            return Character.isLetterOrDigit(c) || c == '_' || c == '\'' || c == '-'
        }
        if (!isWordChar(text[i])) return i to (i + 1)
        var s = i
        var e = i + 1
        while (s > 0 && isWordChar(text[s - 1])) s--
        while (e < text.length && isWordChar(text[e])) e++
        return s to e
    }

    private fun cmpDoc(a: DocPoint, b: DocPoint): Int {
        if (a.block != b.block) return a.block.compareTo(b.block)
        return a.pos.compareTo(b.pos)
    }

    private fun clampDocPoint(p: DocPoint): DocPoint {
        val len = blockLength(p.block)
        return DocPoint(p.block, p.pos.coerceIn(0, len))
    }

    private fun normalizeSelection(a: DocPoint, b: DocPoint): Pair<DocPoint, DocPoint> {
        val lo = clampDocPoint(if (cmpDoc(a, b) <= 0) a else b)
        val hi = clampDocPoint(if (cmpDoc(a, b) <= 0) b else a)
        val s = if (lo.block >= 0 && isAtomicBlock(lo.block)) DocPoint(lo.block, 0) else lo
        val e = if (hi.block >= 0 && isAtomicBlock(hi.block)) DocPoint(hi.block, blockLength(hi.block)) else hi
        return s to e
    }

    private fun isAtomicBlock(idx: Int): Boolean {
        val b = blocks.getOrNull(idx) ?: return false
        return b.type == "divider" || b.type == "table"
    }

    private fun blockLength(block: Int): Int = selectableText(block).length

    private fun tablePlainText(b: BlockData): String {
        val lines = ArrayList<String>()
        if (b.headers.isNotEmpty()) lines.add(b.headers.joinToString(" | ") { BlockMarkdown.plainInline(it) })
        for (row in b.rows) lines.add(row.joinToString(" | ") { BlockMarkdown.plainInline(it) })
        return lines.joinToString("\r\n")
    }

    private fun selectableText(block: Int): String {
        if (block < 0) return BlockMarkdown.buildEditable(title).toString()
        val b = blocks.getOrNull(block) ?: return ""
        return when (b.type) {
            "code", "math", "image" -> b.text
            "divider" -> "---"
            "table" -> tablePlainText(b)
            else -> BlockMarkdown.buildEditable(b.text).toString()
        }
    }

    private fun selectedText(): String {
        val s = selStart ?: return ""
        val e = selEnd ?: return ""
        if (cmpDoc(s, e) >= 0) return ""
        val out = StringBuilder()
        var prevBlock: Int? = null
        val startB = s.block.coerceAtLeast(-1)
        val endB = e.block
        for (bi in startB..endB) {
            if (bi >= blocks.size) break
            if (bi < 0 && blockLength(-1) == 0) continue
            val len = blockLength(bi)
            val full = if (bi < 0) true else {
                val noStartCut = bi != s.block || s.pos <= 0
                val noEndCut = bi != e.block || e.pos >= len
                noStartCut && noEndCut
            }
            val from = if (bi == s.block) s.pos.coerceIn(0, len) else 0
            val to = if (bi == e.block) e.pos.coerceIn(from, len) else len
            val piece = blockCopyText(bi, full, from, to)
            if (bi < 0 && piece.isEmpty()) continue
            if (prevBlock != null) {
                if (prevBlock == -1 && bi == 0) out.append("\r\n\r\n") else out.append("\r\n")
            }
            out.append(piece)
            prevBlock = bi
        }
        return out.toString()
    }

    private fun blockCopyText(block: Int, full: Boolean, from: Int, to: Int): String {
        if (block < 0) {
            val t = BlockMarkdown.buildEditable(title).toString()
            val a = from.coerceIn(0, t.length)
            val z = to.coerceIn(a, t.length)
            return if (full) t else t.substring(a, z)
        }
        val b = blocks.getOrNull(block) ?: return ""
        if (b.type == "image" && full) {
            val caption = BlockMarkdown.buildEditable(b.text).toString()
            return "[image] " + (if (b.text.trim().isEmpty()) b.src else caption)
        }
        val t = when (b.type) {
            "code", "math", "image" -> b.text
            "divider" -> "---"
            "table" -> tablePlainText(b)
            else -> BlockMarkdown.buildEditable(b.text).toString()
        }
        val a = from.coerceIn(0, t.length)
        val z = to.coerceIn(a, t.length)
        return t.substring(a, z)
    }

    private fun getViewLocInRecycler(v: View, out: IntArray) {
        val r = IntArray(2)
        val l = IntArray(2)
        recycler.getLocationInWindow(r)
        v.getLocationInWindow(l)
        out[0] = l[0] - r[0]
        out[1] = l[1] - r[1]
    }

    private fun editOffsetAt(edit: TextView, x: Float, y: Float): Int {
        val text = edit.text?.toString() ?: ""
        if (text.isEmpty()) return 0
        val loc = IntArray(2)
        getViewLocInRecycler(edit, loc)
        val lx = x - loc[0]
        val ly = y - loc[1]
        val layout = edit.layout
        if (layout == null) return if (lx < edit.width / 2f) 0 else text.length
        val xl = lx - edit.totalPaddingLeft + edit.scrollX
        val maxY = max(0f, layout.height - 1f)
        val yl = (ly - edit.totalPaddingTop + edit.scrollY).coerceIn(0f, maxY)
        val line = layout.getLineForVertical(yl.toInt())
        val off = layout.getOffsetForHorizontal(line, xl)
        return off.coerceIn(0, text.length)
    }

    private fun hitTestPoint(x: Float, y: Float): DocPoint {
        if (blocks.isEmpty()) return DocPoint(-1, 0)
        val cx = x.coerceIn(0f, recycler.width.coerceAtLeast(1).toFloat())
        var bestChild: View? = null
        var bestDist = Float.MAX_VALUE
        var bestAbove = false
        for (i in 0 until recycler.childCount) {
            val c = recycler.getChildAt(i)
            if (c.height <= 0) continue
            if (y >= c.top && y <= c.bottom) {
                bestChild = c
                bestDist = 0f
                bestAbove = false
                break
            }
            val d = if (y < c.top) (c.top - y).toFloat() else (y - c.bottom).toFloat()
            if (d < bestDist) {
                bestDist = d
                bestChild = c
                bestAbove = y < c.top
            }
        }
        val child = bestChild ?: return DocPoint(-1, 0)
        val adapterPos = recycler.getChildAdapterPosition(child)
        if (adapterPos == RecyclerView.NO_POSITION) return DocPoint(-1, 0)
        val holder = recycler.getChildViewHolder(child)
        val hy = if (bestDist > 0f) {
            if (bestAbove) child.top.toFloat() else child.bottom.toFloat()
        } else y
        return when (holder) {
            is HeaderHolder -> DocPoint(-1, editOffsetAt(holder.titleEdit, cx, hy))
            is TextViewHolder -> DocPoint(holder.blockIndex, editOffsetAt(holder.edit, cx, hy))
            is CodeMathHolder -> DocPoint(holder.blockIndex, editOffsetAt(holder.edit, cx, hy))
            is ImageHolder -> {
                val loc = IntArray(2)
                getViewLocInRecycler(holder.caption, loc)
                if (hy < loc[1] - dp(2)) DocPoint(holder.blockIndex, 0)
                else DocPoint(holder.blockIndex, editOffsetAt(holder.caption, cx, hy))
            }
            is DividerHolder -> DocPoint(holder.blockIndex, 0)
            is TableHolder -> DocPoint(holder.blockIndex, 0)
            else -> DocPoint(max(0, adapterPos - 1), 0)
        }
    }

    private fun updateDrag(x: Float, y: Float) {
        updateAutoScroll(x, y)
        val hit = hitTestPoint(x, y)
        when (dragMode) {
            SelectDrag.WORD -> {
                val ws = wordStart ?: hit
                val we = wordEnd ?: hit
                val (s, e) = when {
                    cmpDoc(hit, we) > 0 -> normalizeSelection(ws, hit)
                    cmpDoc(hit, ws) < 0 -> normalizeSelection(hit, we)
                    else -> normalizeSelection(ws, we)
                }
                selStart = s
                selEnd = e
                updateSelectionVisuals()
            }
            SelectDrag.HANDLE -> {
                val anchor = dragAnchor
                val (s, e) = if (anchor == null) {
                    hit to hit
                } else {
                    normalizeSelection(anchor, hit)
                }
                selStart = s
                selEnd = e
                updateSelectionVisuals()
            }
            else -> {}
        }
    }

    private fun finishDrag() {
        cancelAutoScroll()
        dragMode = SelectDrag.NONE
        dragAnchor = null
        wordStart = null
        wordEnd = null
        if (!hasSelection()) {
            clearSelection()
            return
        }
        updateSelectionVisuals()
    }

    private fun updateSelectionVisuals() {
        applySelectionToVisible()
        selectionOverlay.invalidate()
        if (hasSelection() && dragMode == SelectDrag.NONE) {
            // Rebuild so toggled formatting states reflect the current selection.
            builtMenuMode = -1
            val sp = handlePosition(true)
            showFloatingMenu(MENU_SELECTION, sp?.x ?: (recycler.width / 2f), sp?.y ?: (recycler.height / 2f))
        } else {
            hideFloatingMenu()
        }
    }

    private fun positionSelectionBar() {
        if (selectionBar.visibility != View.VISIBLE) return
        val w = recycler.width
        val h = recycler.height
        if (w <= 0 || h <= 0) return
        val unspecified = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        selectionBar.measure(unspecified, unspecified)
        val bw = selectionBar.measuredWidth
        val bh = selectionBar.measuredHeight
        if (bw <= 0 || bh <= 0) return
        val anchorX: Float
        val anchorY: Float
        if (menuMode == MENU_SELECTION) {
            val sp = handlePosition(true)
            val ep = handlePosition(false)
            anchorX = sp?.x ?: (w / 2f)
            anchorY = sp?.y ?: (h / 2f)
            var x = anchorX - bw / 2f
            var y = anchorY - bh - dp(28)
            if (y < dp(6)) y = (ep?.y ?: y) + dp(30)
            x = x.coerceIn(dp(6).toFloat(), max(dp(6).toFloat(), w - bw - dp(6).toFloat()))
            y = y.coerceIn(dp(6).toFloat(), max(dp(6).toFloat(), h - bh - dp(6).toFloat()))
            val lp = selectionBar.layoutParams as? FrameLayout.LayoutParams ?: return
            lp.leftMargin = x.toInt()
            lp.topMargin = y.toInt()
            lp.gravity = Gravity.TOP or Gravity.START
            selectionBar.layoutParams = lp
            return
        }
        anchorX = menuAnchorX
        anchorY = menuAnchorY
        var x = anchorX - bw / 2f
        var y = anchorY - bh - dp(32)
        if (y < dp(6)) y = anchorY + dp(32)
        x = x.coerceIn(dp(6).toFloat(), max(dp(6).toFloat(), w - bw - dp(6).toFloat()))
        y = y.coerceIn(dp(6).toFloat(), max(dp(6).toFloat(), h - bh - dp(6).toFloat()))
        val lp = selectionBar.layoutParams as? FrameLayout.LayoutParams ?: return
        lp.leftMargin = x.toInt()
        lp.topMargin = y.toInt()
        lp.gravity = Gravity.TOP or Gravity.START
        selectionBar.layoutParams = lp
    }

    private fun applySelectionToVisible() {
        if (recycler.childCount == 0) return
        for (i in 0 until recycler.childCount) {
            val child = recycler.getChildAt(i)
            val holder = recycler.getChildViewHolder(child)
            applySelectionToHolder(holder)
        }
    }

    private fun applySelectionToHolder(holder: RecyclerView.ViewHolder) {
        when (holder) {
            is HeaderHolder -> {
                val len = holder.titleEdit.text?.length ?: 0
                val r = blockHighlightRange(-1, len)
                setEditHighlight(holder.titleEdit, r?.first ?: 0, r?.second ?: 0)
            }
            is TextViewHolder -> {
                val len = holder.edit.text?.length ?: 0
                val r = blockHighlightRange(holder.blockIndex, len)
                setEditHighlight(holder.edit, r?.first ?: 0, r?.second ?: 0)
            }
            is CodeMathHolder -> {
                val len = holder.edit.text?.length ?: 0
                val r = blockHighlightRange(holder.blockIndex, len)
                setEditHighlight(holder.edit, r?.first ?: 0, r?.second ?: 0)
            }
            is ImageHolder -> {
                val len = holder.caption.text?.length ?: 0
                val r = blockHighlightRange(holder.blockIndex, len)
                setEditHighlight(holder.caption, r?.first ?: 0, r?.second ?: 0)
                applyRootTint(holder.root, isBlockWhole(holder.blockIndex, len))
            }
            is DividerHolder -> {
                applyRootTint(holder.root, isBlockWhole(holder.blockIndex, blockLength(holder.blockIndex)))
            }
            is TableHolder -> {
                applyRootTint(holder.root, isBlockWhole(holder.blockIndex, blockLength(holder.blockIndex)))
            }
        }
    }

    private fun blockHighlightRange(idx: Int, len: Int): Pair<Int, Int>? {
        val s = selStart ?: return null
        val e = selEnd ?: return null
        if (idx < s.block || idx > e.block) return null
        var from = if (idx == s.block) s.pos else 0
        var to = if (idx == e.block) e.pos else len
        from = from.coerceIn(0, len)
        to = to.coerceIn(0, len)
        if (to <= from) return null
        return from to to
    }

    private fun isBlockWhole(idx: Int, len: Int): Boolean {
        val s = selStart ?: return false
        val e = selEnd ?: return false
        if (idx < s.block || idx > e.block) return false
        if (idx == s.block && s.pos > 0) return false
        if (idx == e.block && e.pos < len) return false
        return true
    }

    private fun setEditHighlight(edit: EditText, from: Int, to: Int) {
        val sp = edit.text as? Spannable ?: return
        for (old in sp.getSpans(0, sp.length, DocSelectionSpan::class.java)) sp.removeSpan(old)
        val n = sp.length
        val a = from.coerceIn(0, n)
        val b = to.coerceIn(0, n)
        if (b > a) sp.setSpan(DocSelectionSpan(), a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        edit.invalidate()
    }

    private fun applyRootTint(root: View, on: Boolean) {
        val bg = root.background
        if (on) {
            if (bg !is ColorDrawable || bg.color != selColor) root.setBackgroundColor(selColor)
        } else if (bg is ColorDrawable && bg.color == selColor) {
            root.background = null
        }
    }

    private fun handlePosition(start: Boolean): SelHandlePos? {
        val p = (if (start) selStart else selEnd) ?: return null
        return pointToHandlePos(p)
    }

    private fun handleHitDistance(x: Float, y: Float, start: Boolean): Float {
        val p = handlePosition(start) ?: return Float.MAX_VALUE
        return hypot((x - p.x).toDouble(), (y - p.y).toDouble()).toFloat()
    }

    private fun pointToHandlePos(p: DocPoint): SelHandlePos? {
        val block = p.block
        val adapterPos = if (block < 0) 0 else block + 1
        val holder = recycler.findViewHolderForAdapterPosition(adapterPos)
        if (holder == null) {
            var minPos = Int.MAX_VALUE
            var maxPos = -1
            for (i in 0 until recycler.childCount) {
                val c = recycler.getChildAt(i)
                val ap = recycler.getChildAdapterPosition(c)
                if (ap == RecyclerView.NO_POSITION) continue
                if (ap < minPos) minPos = ap
                if (ap > maxPos) maxPos = ap
            }
            if (maxPos < 0) return null
            return when {
                adapterPos < minPos -> SelHandlePos(dp(8).toFloat(), 0f)
                adapterPos > maxPos -> SelHandlePos(recycler.width - dp(8).toFloat(), recycler.height.toFloat())
                else -> null
            }
        }
        val start = cmpDoc(p, selStart ?: p) <= 0
        return when (holder) {
            is HeaderHolder -> editHandlePos(holder.titleEdit, p.pos)
            is TextViewHolder -> editHandlePos(holder.edit, p.pos)
            is CodeMathHolder -> editHandlePos(holder.edit, p.pos)
            is ImageHolder -> editHandlePos(holder.caption, p.pos)
            is DividerHolder, is TableHolder -> {
                val loc = IntArray(2)
                getViewLocInRecycler(holder.itemView, loc)
                if (start) SelHandlePos(loc[0] + dp(10).toFloat(), loc[1] + dp(22).toFloat())
                else SelHandlePos(loc[0] + holder.itemView.width - dp(10).toFloat(), loc[1] + holder.itemView.height - dp(4).toFloat())
            }
            else -> null
        }
    }

    private fun editHandlePos(edit: TextView, pos: Int): SelHandlePos {
        val loc = IntArray(2)
        getViewLocInRecycler(edit, loc)
        val n = edit.text?.length ?: 0
        val at = pos.coerceIn(0, n)
        val layout = edit.layout
        if (layout == null) {
            return SelHandlePos(loc[0] + edit.totalPaddingLeft + dp(6).toFloat(), loc[1] + edit.height.toFloat())
        }
        val line = if (n == 0) 0 else layout.getLineForOffset(at)
        val hx = if (n == 0) 0f else layout.getPrimaryHorizontal(at)
        val x = loc[0] + edit.totalPaddingLeft - edit.scrollX + hx
        val y = loc[1] + edit.totalPaddingTop - edit.scrollY + layout.getLineBottom(line) + handleRadius
        return SelHandlePos(x, y)
    }

    private inner class SelectionOverlayView(context: Context) : View(context) {
        private val handleFill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = ecSelectionHandle
            style = Paint.Style.FILL
        }
        private val handleStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            style = Paint.Style.STROKE
            strokeWidth = 1.5f * density
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (!hasSelection()) return
            val s = handlePosition(true) ?: return
            val e = handlePosition(false) ?: s
            drawHandle(canvas, s)
            drawHandle(canvas, e)
        }

        private fun drawHandle(canvas: Canvas, p: SelHandlePos) {
            handleFill.style = Paint.Style.STROKE
            handleFill.strokeWidth = 2.5f * density
            handleFill.strokeCap = Paint.Cap.ROUND
            canvas.drawLine(p.x, p.y - handleRadius - dp(10).toFloat(), p.x, p.y - handleRadius, handleFill)
            handleFill.style = Paint.Style.FILL
            handleFill.strokeWidth = 0f
            canvas.drawCircle(p.x, p.y, handleRadius, handleFill)
            canvas.drawCircle(p.x, p.y, handleRadius, handleStroke)
        }
    }

    fun open(body: String, focusTitle: Boolean, selectAllTitle: Boolean) {
        clearSelection()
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
        clearSelection()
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
        val t = BlockMarkdown.plainInline(title).trimEnd('\r', '\n')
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
        clearSelection()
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
                if (hasSelection()) clearSelection()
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
        if (ctx.suppress) return
        if (menuMode != MENU_NONE && menuMode != MENU_SELECTION) hideFloatingMenu()
        if (readOnly || editable == null) return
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
        if (idx == -1) {
            val md = BlockMarkdown.serialize(ed)
            if (title != md) {
                title = md
                NativeCore.blockDocumentSetTitle(md)
                onContentChanged()
            }
            return
        }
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
        clearSelection()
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
        clearSelection()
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

    private fun isFormattableBlock(type: String): Boolean =
        type != "code" && type != "math" && type != "image" && type != "table" && type != "divider"

    private fun updateBlockTextKeepingSelection(idx: Int, md: String) {
        if (idx !in blocks.indices) return
        blocks[idx].text = md
        NativeCore.blockDocumentSetText(idx, md)
        val holder = recycler.findViewHolderForAdapterPosition(idx + 1)
        if (holder is TextViewHolder) {
            holder.ctx.suppress = true
            holder.edit.setText(BlockMarkdown.buildEditable(md))
            holder.ctx.suppress = false
            applySelectionToHolder(holder)
        }
    }

    private fun updateTitleKeepingSelection(md: String) {
        if (title == md) return
        title = md
        NativeCore.blockDocumentSetTitle(md)
        val holder = recycler.findViewHolderForAdapterPosition(0) as? HeaderHolder
        if (holder != null) {
            holder.setTitleFromMarkdown(md)
            applySelectionToHolder(holder)
        }
    }

    private fun docSelectionRanges(): List<Triple<Int, Int, Int>> {
        val s = selStart ?: return emptyList()
        val e = selEnd ?: return emptyList()
        if (cmpDoc(s, e) >= 0) return emptyList()
        val startB = s.block.coerceAtLeast(-1)
        val endB = e.block.coerceAtMost(blocks.size - 1)
        if (startB > endB) return emptyList()
        val ranges = ArrayList<Triple<Int, Int, Int>>()
        for (bi in startB..endB) {
            if (bi < 0) {
                val len = blockLength(-1)
                val from = if (bi == s.block) s.pos else 0
                val to = if (bi == e.block) e.pos else len
                val a = from.coerceIn(0, len)
                val z = to.coerceIn(a, len)
                if (z > a) ranges.add(Triple(-1, a, z))
                continue
            }
            if (bi !in blocks.indices || !isFormattableBlock(blocks[bi].type)) continue
            val len = blockLength(bi)
            val from = if (bi == s.block) s.pos else 0
            val to = if (bi == e.block) e.pos else len
            val a = from.coerceIn(0, len)
            val z = to.coerceIn(a, len)
            if (z > a) ranges.add(Triple(bi, a, z))
        }
        return ranges
    }

    private fun selectionStyleActive(kind: String): Boolean {
        val ranges = docSelectionRanges()
        if (ranges.isEmpty()) return false
        for ((bi, a, z) in ranges) {
            val md = if (bi < 0) title else blocks.getOrNull(bi)?.text ?: return false
            val ed = BlockMarkdown.buildEditable(md)
            if (z > ed.length) return false
            val ok = when (kind) {
                "bold" -> allCovered(ed, a, z) { it is StyleSpan && (it.style and Typeface.BOLD) != 0 }
                "italic" -> allCovered(ed, a, z) { it is StyleSpan && (it.style and Typeface.ITALIC) != 0 }
                "strike" -> allCovered(ed, a, z) { it is StrikethroughSpan }
                "code" -> allCovered(ed, a, z) { it is CodeSpan }
                else -> false
            }
            if (!ok) return false
        }
        return true
    }

    private fun forEachDocSelectionRange(action: (Editable, Int, Int) -> Boolean): Int {
        val ranges = docSelectionRanges()
        var matched = 0
        var changed = false
        for ((bi, a, z) in ranges) {
            val orig = if (bi < 0) title else blocks.getOrNull(bi)?.text ?: continue
            val ed = BlockMarkdown.buildEditable(orig)
            if (!action(ed, a, z)) continue
            matched++
            val md = BlockMarkdown.serialize(ed)
            if (md != orig) {
                if (bi < 0) updateTitleKeepingSelection(md)
                else updateBlockTextKeepingSelection(bi, md)
                changed = true
            }
        }
        if (changed) {
            onContentChanged()
            applySelectionToVisible()
            selectionOverlay.invalidate()
            if (menuMode == MENU_SELECTION) {
                builtMenuMode = -1
                rebuildFloatingMenu(MENU_SELECTION)
            }
            positionSelectionBar()
        }
        return matched
    }

    private fun applySelectionStyle(action: (Editable, Int, Int) -> Boolean) {
        if (readOnly) {
            toast("This note is read-only")
            return
        }
        if (hasSelection()) {
            if (forEachDocSelectionRange(action) == 0) toast("Select text first")
            return
        }
        val edit = focusedEdit
        val ctx = focusedCtx
        if (edit == null || ctx == null) {
            toast("Select some text first")
            return
        }
        val ed = edit.text ?: return
        val s = edit.selectionStart.coerceAtLeast(0).coerceAtMost(ed.length)
        val e = edit.selectionEnd.coerceAtLeast(s).coerceAtMost(ed.length)
        if (e <= s) {
            toast("Select some text first")
            return
        }
        if (action(ed, s, e)) commitEdit(edit, ctx)
    }

    private fun toggleCharStyle(kind: String) {
        applySelectionStyle { ed, s, e -> toggleEditableCharStyle(ed, s, e, kind) }
    }

    private fun toggleEditableCharStyle(ed: Editable, s: Int, e: Int, kind: String): Boolean {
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
            else -> return false
        }
        return true
    }

    private fun replaceEditableStyle(
        ed: Editable,
        s: Int,
        e: Int,
        cls: Class<*>,
        clone: (Any) -> Any?,
        newSpan: Any?
    ): Boolean {
        val found = ed.getSpans(s, e, cls).toList()
        for (sp in found) {
            val ss = ed.getSpanStart(sp)
            val se = ed.getSpanEnd(sp)
            val flags = ed.getSpanFlags(sp)
            ed.removeSpan(sp)
            if (ss < s) clone(sp)?.let { ed.setSpan(it, ss, s, flags) }
            if (se > e) clone(sp)?.let { ed.setSpan(it, e, se, flags) }
        }
        if (newSpan != null) ed.setSpan(newSpan, s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        return true
    }

    fun setSelectionFontSize(sizeSp: Int) {
        val span = if (sizeSp > 0) FontSizeSpan(sizeSp.coerceIn(8, 96)) else null
        applySelectionStyle { ed, s, e ->
            replaceEditableStyle(
                ed, s, e, FontSizeSpan::class.java,
                { sp -> FontSizeSpan((sp as FontSizeSpan).sizeSp) },
                span
            )
        }
    }

    fun setSelectionTextColor(color: Int?) {
        val span = color?.let { ForegroundColorSpan(it) }
        applySelectionStyle { ed, s, e ->
            replaceEditableStyle(
                ed, s, e, ForegroundColorSpan::class.java,
                { sp -> ForegroundColorSpan((sp as ForegroundColorSpan).foregroundColor) },
                span
            )
        }
    }

    fun setSelectionBackgroundColor(color: Int?) {
        val span = color?.let { BackgroundColorSpan(it) }
        applySelectionStyle { ed, s, e ->
            replaceEditableStyle(
                ed, s, e, BackgroundColorSpan::class.java,
                { sp -> BackgroundColorSpan((sp as BackgroundColorSpan).backgroundColor) },
                span
            )
        }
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
                clearSelection()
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
        val titleEdit: BlockEditText
        private var suppress = false
        private val ctx = EditContext().apply { blockIndex = -1 }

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
            titleEdit = BlockEditText(activity).apply {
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
            wireLongPress(titleEdit)
            wireFocus(titleEdit, ctx)
            titleEdit.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    if (suppress || readOnly) return
                    if (menuMode != MENU_NONE && menuMode != MENU_SELECTION) hideFloatingMenu()
                    if (s == null) return
                    val t = BlockMarkdown.serialize(s)
                    if (title == t) return
                    title = t
                    NativeCore.blockDocumentSetTitle(t)
                    onContentChanged()
                }
            })
        }

        fun bind() {
            suppress = true
            titleEdit.setText(BlockMarkdown.buildEditable(title))
            suppress = false
        }

        fun setTitleFromMarkdown(md: String) {
            suppress = true
            titleEdit.setText(BlockMarkdown.buildEditable(md))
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
            wireLongPress(edit)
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
        val edit: BlockEditText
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
            edit = BlockEditText(activity).apply {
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
            wireLongPress(edit)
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
        val caption: BlockEditText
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
            caption = BlockEditText(activity).apply {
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
            wireLongPress(caption)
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
            val cell = BlockEditText(activity).apply {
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
            wireLongPress(cell)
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
                applySelectionToHolder(holder)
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
            applySelectionToHolder(holder)
        }
    }

    companion object {
        private const val VT_HEADER = 0
        private const val VT_TEXT = 1
        private const val VT_CODE = 2
        private const val VT_DIVIDER = 3
        private const val VT_IMAGE = 4
        private const val VT_TABLE = 5
        private const val MENU_NONE = 0
        private const val MENU_TAP = 1
        private const val MENU_SELECTION = 2
    }
}