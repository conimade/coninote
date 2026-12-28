package com.coninote.app

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.DialogInterface
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.Editable
import android.text.InputType
import android.text.Spannable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.google.android.material.bottomsheet.BottomSheetDialog
import org.json.JSONArray
import org.json.JSONObject
import java.net.URLDecoder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : AppCompatActivity(), NativeEventListener {

    private enum class Screen { FOLDERS, NOTES, EDITOR }

    private data class NoteItem(
        val id: String,
        val title: String,
        val snippet: String,
        val date: String,
        val bucket: String,
        val pinned: Boolean,
        val locked: Boolean,
        val folder: String,
        val deleted: Boolean,
        val createdAt: Long,
        val updatedAt: Long,
        val tags: List<String>,
        val body: String
    )

    private lateinit var rootContainer: FrameLayout

    // iOS Apple Notes palette
    private val cBg = Color.parseColor("#F2F2F7")
    private val cWhite = Color.WHITE
    private val cText = Color.parseColor("#1C1C1E")
    private val cSecondary = Color.parseColor("#8E8E93")
    private val cTertiary = Color.parseColor("#C7C7CC")
    private val cSeparator = Color.parseColor("#E5E5EA")
    private val cGold = Color.parseColor("#E5A900")
    private val cFolderYellow = Color.parseColor("#FFCC00")
    private val cComposeYellow = Color.parseColor("#FFC300")
    private val cPill = Color.parseColor("#F5F5F7")
    private val cCircleButton = Color.parseColor("#E9E9EB")
    private val cRed = Color.parseColor("#FF3B30")
    private val cGreen = Color.parseColor("#34C759")
    private val cBannerBg = Color.parseColor("#FFF4E5")
    private val cBannerLine = Color.parseColor("#FFD8A8")

    // State
    private var screen = Screen.FOLDERS
    private var activeFolder = "All Notes"
    private var activeTag = ""
    private var activeNoteId = ""
    private var activeNote: NoteItem? = null
    private var searchQuery = ""
    private var sortMode = "Date Edited"
    private var pinnedExpanded = true
    private var notesScrollY = 0
    private val unlockedNotes = mutableSetOf<String>()
    private var suppressWatcher = false
    private var multicastLock: WifiManager.MulticastLock? = null

    // Editors & current screen views
    private var editorController: BlockEditorController? = null
    private var editorToolbar: LinearLayout? = null
    private var lastSavedBody: String = ""

    private var foldersScrollView: ScrollView? = null
    private var foldersCompactTitle: TextView? = null

    private var notesScrollView: ScrollView? = null
    private var notesLargeTitle: TextView? = null
    private var notesCompactTitle: TextView? = null
    private var notesRows: LinearLayout? = null
    private var searchInput: EditText? = null
    private var searchClear: ImageView? = null

    private val mainHandler = Handler(Looper.getMainLooper())
    private var pendingSave: Runnable? = null
    private var pendingListRefresh: Runnable? = null

    private val imagePicker = registerForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) importPhotoFromUri(uri)
    }

    private fun preferredDeviceName(): String {
        val systemName = try {
            Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
        } catch (_: Throwable) {
            null
        }
        val candidates = listOf(systemName, Build.MODEL, Build.DEVICE, Build.PRODUCT)
        for (candidate in candidates) {
            val name = candidate?.trim().orEmpty()
            if (name.isNotEmpty() && !name.equals("Android-Device", ignoreCase = true)) {
                return name
            }
        }
        return "Android-Device"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 29) {
            window.isNavigationBarContrastEnforced = false
        }
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.isAppearanceLightStatusBars = true
        controller.isAppearanceLightNavigationBars = true
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)

        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        multicastLock = wifi?.createMulticastLock("coninote_lan_discovery")?.apply {
            setReferenceCounted(true)
            acquire()
        }

        rootContainer = FrameLayout(this).apply { setBackgroundColor(cBg) }
        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            v.setPadding(0, bars.top, 0, maxOf(bars.bottom, ime.bottom))
            insets
        }
        setContentView(rootContainer)

        val dataDir = filesDir.resolve("coninote").absolutePath
        NativeCore.initEngine(dataDir, this, preferredDeviceName())

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                when (screen) {
                    Screen.EDITOR -> {
                        if (editorController?.clearSelectionIfAny() != true) leaveEditor()
                    }
                    Screen.NOTES -> showFolders()
                    Screen.FOLDERS -> finish()
                }
            }
        })

        showFolders()
    }

    override fun onPause() {
        super.onPause()
        if (screen == Screen.EDITOR) flushSave()
    }

    override fun onDestroy() {
        if (screen == Screen.EDITOR) flushSave()
        mainHandler.removeCallbacksAndMessages(null)
        pendingSave = null
        pendingListRefresh = null
        disposeWebView()
        multicastLock?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    override fun onNativeEvent(eventType: String, payload: String) {
        // Never call back into native code while a JNI call is still on the stack:
        // always defer to the next main-loop turn to avoid re-entrant deadlocks.
        mainHandler.post {
            when (eventType) {
                "note_updated" -> {
                    when (screen) {
                        Screen.NOTES -> scheduleListRefresh()
                        Screen.EDITOR -> {
                            if (payload == activeNoteId) handleRemoteNoteUpdated(payload)
                        }
                        Screen.FOLDERS -> Unit
                    }
                }
                "status_changed", "peers_changed", "cursor_updated" -> Unit
            }
        }
    }

    // ---------------------------------------------------------------------
    // Common UI helpers
    // ---------------------------------------------------------------------

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()
    private fun dp(v: Float): Float = v * resources.displayMetrics.density

    private fun roundedBg(color: Int, radiusDp: Float, strokeColor: Int? = null, strokeDp: Float = 0f): GradientDrawable {
        return GradientDrawable().apply {
            setColor(color)
            cornerRadius = dp(radiusDp)
            if (strokeColor != null && strokeDp > 0f) setStroke(dp(strokeDp).toInt().coerceAtLeast(1), strokeColor)
        }
    }

    private fun rippleForeground(): RippleDrawable {
        return RippleDrawable(ColorStateList.valueOf(Color.parseColor("#16000000")), null, null)
    }

    private fun sans(bold: Boolean = false, medium: Boolean = false): Typeface {
        return when {
            bold -> Typeface.create("sans-serif", Typeface.BOLD)
            medium -> Typeface.create("sans-serif-medium", Typeface.NORMAL)
            else -> Typeface.create("sans-serif", Typeface.NORMAL)
        }
    }

    private fun makeText(text: String, sizeSp: Float, color: Int, bold: Boolean = false, medium: Boolean = false): TextView {
        return TextView(this).apply {
            this.text = text
            textSize = sizeSp
            setTextColor(color)
            typeface = sans(bold, medium)
            includeFontPadding = false
        }
    }

    private fun iconView(resName: String, sizeDp: Int = 22, tint: Int = cText): ImageView {
        val resId = resources.getIdentifier(resName, "drawable", packageName)
        return ImageView(this).apply {
            setImageResource(resId)
            setColorFilter(tint)
            scaleType = ImageView.ScaleType.FIT_CENTER
            layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        }
    }

    private fun circleIconButton(
        resName: String,
        sizeDp: Int = 32,
        bgColor: Int = cCircleButton,
        tint: Int = cText,
        iconDp: Int = 20,
        onClick: () -> Unit
    ): FrameLayout {
        val box = FrameLayout(this).apply {
            background = roundedBg(bgColor, sizeDp / 2f)
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { onClick() }
        }
        val icon = ImageView(this).apply {
            setImageResource(resources.getIdentifier(resName, "drawable", packageName))
            setColorFilter(tint)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        box.addView(icon, FrameLayout.LayoutParams(dp(iconDp), dp(iconDp), Gravity.CENTER))
        box.layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        return box
    }

    private fun flatIconButton(resName: String, sizeDp: Int = 40, iconDp: Int = 22, tint: Int = cGold, onClick: () -> Unit): FrameLayout {
        val box = FrameLayout(this).apply {
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { onClick() }
        }
        val icon = ImageView(this).apply {
            setImageResource(resources.getIdentifier(resName, "drawable", packageName))
            setColorFilter(tint)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        box.addView(icon, FrameLayout.LayoutParams(dp(iconDp), dp(iconDp), Gravity.CENTER))
        box.layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        return box
    }

    private fun hairline(): View {
        return View(this).apply {
            setBackgroundColor(cSeparator)
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(0.6f).toInt().coerceAtLeast(1))
        }
    }

    private fun setRoot(view: View, bgColor: Int) {
        rootContainer.removeAllViews()
        rootContainer.setBackgroundColor(bgColor)
        rootContainer.addView(view, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT
        ))
    }

    private fun hideKeyboard() {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        val focus = currentFocus
        if (focus != null) imm.hideSoftInputFromWindow(focus.windowToken, 0)
    }

    private fun showKeyboard(view: View) {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.showSoftInput(view, InputMethodManager.SHOW_IMPLICIT)
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }

    // ---------------------------------------------------------------------
    // Data helpers
    // ---------------------------------------------------------------------

    private fun parseNoteItem(o: JSONObject, withBody: Boolean = false): NoteItem {
        val tags = mutableListOf<String>()
        val arr = o.optJSONArray("tags")
        if (arr != null) {
            for (i in 0 until arr.length()) tags.add(arr.optString(i))
        }
        return NoteItem(
            id = o.optString("id"),
            title = o.optString("title", "New Note").ifEmpty { "New Note" },
            snippet = o.optString("snippet", ""),
            date = o.optString("date", ""),
            bucket = o.optString("bucket", ""),
            pinned = o.optBoolean("pinned", false),
            locked = o.optBoolean("locked", false),
            folder = o.optString("folder", "Notes"),
            deleted = o.optBoolean("deleted", false),
            createdAt = o.optLong("created_at", 0),
            updatedAt = o.optLong("updated_at", 0),
            tags = tags,
            body = if (withBody) o.optString("body", "") else ""
        )
    }

    private fun plainNoteTitle(raw: String?): String {
        val t = BlockMarkdown.plainInline(raw ?: "").trim()
        return t.ifEmpty { "New Note" }
    }

    private fun splitNoteBody(raw: String?): Pair<String, String> {
        val body = (raw ?: "").replace("\r\n", "\n").replace('\r', '\n')
        val lines = body.split("\n")
        var idx = 0
        while (idx < lines.size && lines[idx].trim().isEmpty()) idx++
        var title = ""
        if (idx < lines.size) {
            var t = lines[idx].trim()
            var p = 0
            while (p < t.length && t[p] == '#') p++
            if (p > 0 && (p == t.length || t[p] == ' ')) t = t.substring(p).trim()
            when {
                t.startsWith("- [ ] ") || t.startsWith("- [x] ") || t.startsWith("- [X] ") -> t = t.substring(6).trim()
                t.startsWith("- ") || t.startsWith("* ") || t.startsWith("+ ") -> t = t.substring(2).trim()
                else -> {
                    val m = Regex("^\\d+\\.\\s+").find(t)
                    if (m != null) t = t.substring(m.range.last + 1).trim()
                }
            }
            title = BlockMarkdown.plainInline(t).trim()
            idx++
        }
        while (idx < lines.size && lines[idx].trim().isEmpty()) idx++
        val rest = if (idx < lines.size) lines.subList(idx, lines.size).joinToString("\n") else ""
        if (title.isEmpty()) title = "New Note"
        return title to rest
    }

    private fun joinNoteBody(title: String, rest: String): String {
        val t = title.trim().ifEmpty { "New Note" }
        return "# " + t + "\n\n" + rest
    }

    private fun formatNoteDate(epochMs: Long): String {
        if (epochMs <= 0) return ""
        val fmt = SimpleDateFormat("MMMM d, yyyy 'at' h:mm a", Locale.US)
        return fmt.format(Date(epochMs))
    }

    private fun escapeHtml(s: String): String {
        return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    }

    private fun displayListTitle(): String {
        return when {
            activeTag.isNotEmpty() -> "#$activeTag"
            activeFolder == "Locked" -> "Locked Notes"
            activeFolder.isEmpty() -> "Notes"
            else -> activeFolder
        }
    }

    private fun defaultNoteFolder(): String {
        if (activeTag.isNotEmpty()) return "Notes"
        return when (activeFolder) {
            "", "All Notes", "Pinned", "Locked", "Recently Deleted" -> "Notes"
            else -> activeFolder
        }
    }

    // ---------------------------------------------------------------------
    // Folders screen
    // ---------------------------------------------------------------------

    private fun disposeWebView() {
        pendingSave?.let { mainHandler.removeCallbacks(it) }
        pendingSave = null
        editorController = null
        editorToolbar = null
        lastSavedBody = ""
    }

    private fun showFolders() {
        disposeWebView()
        screen = Screen.FOLDERS
        activeNoteId = ""
        activeNote = null
        activeTag = ""
        searchQuery = ""
        notesScrollY = 0
        hideKeyboard()
        setRoot(buildFoldersScreen(), cBg)
    }

    private fun buildFoldersScreen(): View {
        foldersScrollView = null
        foldersCompactTitle = null
        val root = FrameLayout(this).apply { setBackgroundColor(cBg) }
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Fixed compact navigation bar
        val topNav = FrameLayout(this)
        val compact = makeText("Folders", 17f, cText, bold = true).apply {
            gravity = Gravity.CENTER
            alpha = 0f
        }
        topNav.addView(compact, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.CENTER
        ))
        foldersCompactTitle = compact
        val more = circleIconButton("ic_more_horiz", 32, cCircleButton, cText, 20) { showFoldersMoreMenu() }
        topNav.addView(more, FrameLayout.LayoutParams(dp(32), dp(32), Gravity.END or Gravity.CENTER_VERTICAL).apply {
            rightMargin = dp(16)
        })
        column.addView(topNav, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44)))

        val scroll = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_ALWAYS
            clipToPadding = false
        }
        foldersScrollView = scroll
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 0, 0, dp(112))
        }
        scroll.addView(content, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        column.addView(scroll, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))

        // Large title
        val largeTitle = makeText("Folders", 34f, cText, bold = true).apply {
            setPadding(dp(20), dp(2), dp(20), dp(8))
        }
        content.addView(largeTitle, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

        // Parse folders
        val foldersArr = JSONArray(NativeCore.listFoldersJson())
        val counts = linkedMapOf<String, Int>()
        for (i in 0 until foldersArr.length()) {
            val o = foldersArr.optJSONObject(i) ?: continue
            counts[o.optString("name")] = o.optInt("count", 0)
        }
        val systemNames = setOf("All Notes", "Pinned", "Locked", "Recently Deleted")
        val customFolders = mutableListOf<String>()
        for ((name, _) in counts) {
            if (name !in systemNames && name.isNotEmpty()) customFolders.add(name)
        }

        // coninote header
        val cloudHeader = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(20), dp(12), dp(20), dp(6))
        }
        cloudHeader.addView(iconView("ic_cloud", 15, cSecondary))
        cloudHeader.addView(makeText("coninote", 13f, cSecondary, medium = true).apply {
            setPadding(dp(5), 0, 0, 0)
        })
        content.addView(cloudHeader)

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedBg(cWhite, 12f)
            clipToOutline = true
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                leftMargin = dp(16); rightMargin = dp(16)
            }
        }

        data class FolderEntry(val label: String, val folder: String, val icon: String, val tint: Int, val count: Int)
        val entries = mutableListOf<FolderEntry>()
        entries.add(FolderEntry("All Notes", "All Notes", "ic_folder_filled", cFolderYellow, counts["All Notes"] ?: 0))
        for (f in customFolders) {
            entries.add(FolderEntry(f, f, "ic_folder_filled", cFolderYellow, counts[f] ?: 0))
        }
        val lockedCount = counts["Locked"] ?: 0
        if (lockedCount > 0) {
            entries.add(FolderEntry("Locked Notes", "Locked", "ic_lock", cFolderYellow, lockedCount))
        }
        entries.add(FolderEntry("Recently Deleted", "Recently Deleted", "ic_delete", cSecondary, counts["Recently Deleted"] ?: 0))

        entries.forEachIndexed { idx, entry ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(46)
                setPadding(dp(16), 0, dp(12), 0)
                isClickable = true
                foreground = rippleForeground()
                setOnClickListener { openNotesList(entry.folder, "") }
            }
            row.addView(iconView(entry.icon, 22, entry.tint))
            row.addView(makeText(entry.label, 17f, cText).apply {
                setPadding(dp(13), 0, dp(8), 0)
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(makeText(entry.count.toString(), 15f, cSecondary).apply {
                setPadding(0, 0, dp(6), 0)
            })
            row.addView(iconView("ic_chevron_right", 16, cTertiary))
            card.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(46)))
            if (idx < entries.size - 1) {
                card.addView(View(this).apply {
                    setBackgroundColor(cSeparator)
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(0.6f).toInt().coerceAtLeast(1)).apply {
                    leftMargin = dp(51)
                })
            }
        }
        content.addView(card)

        // Tags section
        val tagsArr = JSONArray(NativeCore.listTagsJson())
        if (tagsArr.length() > 0) {
            val tagsHeader = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(20), dp(20), dp(20), dp(6))
            }
            tagsHeader.addView(iconView("ic_tag", 15, cSecondary))
            tagsHeader.addView(makeText("Tags", 13f, cSecondary, medium = true).apply {
                setPadding(dp(5), 0, 0, 0)
            })
            content.addView(tagsHeader)

            val tagCard = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                background = roundedBg(cWhite, 12f)
                clipToOutline = true
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    leftMargin = dp(16); rightMargin = dp(16)
                }
            }
            for (i in 0 until tagsArr.length()) {
                val o = tagsArr.optJSONObject(i) ?: continue
                val tag = o.optString("tag")
                if (tag.isEmpty()) continue
                val count = o.optInt("count", 0)
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(dp(16), 0, dp(12), 0)
                    isClickable = true
                    foreground = rippleForeground()
                    setOnClickListener { openNotesList("All Notes", tag) }
                }
                row.addView(iconView("ic_tag", 21, cGold))
                row.addView(makeText("#$tag", 17f, cText).apply {
                    setPadding(dp(13), 0, dp(8), 0)
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                row.addView(makeText(count.toString(), 15f, cSecondary).apply {
                    setPadding(0, 0, dp(6), 0)
                })
                row.addView(iconView("ic_chevron_right", 16, cTertiary))
                tagCard.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(46)))
                if (i < tagsArr.length() - 1) {
                    tagCard.addView(View(this).apply {
                        setBackgroundColor(cSeparator)
                    }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(0.6f).toInt().coerceAtLeast(1)).apply {
                        leftMargin = dp(50)
                    })
                }
            }
            content.addView(tagCard)
        }

        scroll.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            val start = dp(18)
            val range = dp(28).coerceAtLeast(1)
            val a = ((scrollY - start).toFloat() / range).coerceIn(0f, 1f)
            compact.alpha = a
        }

        // Floating bottom bar: New Folder pill + yellow compose button
        val bottomBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), 0, dp(16), dp(10))
        }
        val newFolderBtn = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), 0, dp(18), 0)
            background = roundedBg(cWhite, 24f)
            elevation = dp(3).toFloat()
            clipToOutline = true
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { newFolderDialog() }
        }
        newFolderBtn.addView(iconView("ic_folder_plus", 22, cGold))
        newFolderBtn.addView(makeText("New Folder", 16f, cText, medium = true).apply {
            setPadding(dp(8), 0, 0, 0)
        })
        bottomBar.addView(newFolderBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(48)))

        bottomBar.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))

        val compose = FrameLayout(this).apply {
            background = roundedBg(cComposeYellow, 24f)
            elevation = dp(4).toFloat()
            clipToOutline = true
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { createNewNote("Notes") }
        }
        val composeIcon = ImageView(this).apply {
            setImageResource(resources.getIdentifier("ic_compose", "drawable", packageName))
            setColorFilter(cText)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        compose.addView(composeIcon, FrameLayout.LayoutParams(dp(23), dp(23), Gravity.CENTER))
        bottomBar.addView(compose, LinearLayout.LayoutParams(dp(48), dp(48)))

        root.addView(column, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        root.addView(bottomBar, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM))
        return root
    }

    private fun newFolderDialog() {
        val edit = styledEditText("Folder Name", false)
        val wrap = FrameLayout(this).apply {
            setPadding(dp(22), dp(6), dp(22), 0)
        }
        wrap.addView(edit, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(46)))
        val dlg = AlertDialog.Builder(this)
            .setTitle("New Folder")
            .setView(wrap)
            .setPositiveButton("Create", null)
            .setNegativeButton("Cancel", null)
            .create()
        dlg.setOnShowListener {
            edit.requestFocus()
            dlg.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
            dlg.getButton(DialogInterface.BUTTON_POSITIVE).setOnClickListener {
                val name = edit.text.toString().trim()
                if (name.isEmpty()) {
                    toast("Enter a folder name")
                    return@setOnClickListener
                }
                if (NativeCore.createFolder(name)) {
                    dlg.dismiss()
                    showFolders()
                } else {
                    toast("A folder with that name already exists")
                }
            }
        }
        dlg.show()
    }

    private fun showFoldersMoreMenu() {
        showActionSheet(null, listOf(
            "New Folder" to { newFolderDialog() },
            "New Note" to { createNewNote("Notes") },
            "Sync & SSH Settings" to { showSyncDialog() }
        ))
    }

    // ---------------------------------------------------------------------
    // Notes list screen
    // ---------------------------------------------------------------------

    private fun openNotesList(folder: String, tag: String) {
        disposeWebView()
        screen = Screen.NOTES
        activeFolder = folder
        activeTag = tag
        activeNoteId = ""
        activeNote = null
        searchQuery = ""
        notesScrollY = 0
        hideKeyboard()
        setRoot(buildNotesScreen(), cWhite)
    }

    private fun showNotesList() {
        disposeWebView()
        screen = Screen.NOTES
        activeNoteId = ""
        activeNote = null
        hideKeyboard()
        setRoot(buildNotesScreen(), cWhite)
    }

    private fun buildNotesScreen(): View {
        notesScrollView = null
        notesLargeTitle = null
        notesCompactTitle = null
        notesRows = null
        searchInput = null
        searchClear = null

        val root = FrameLayout(this).apply { setBackgroundColor(cWhite) }
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Top navigation bar (back + compact title + ellipsis)
        val topNav = FrameLayout(this)
        val back = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(6), 0, dp(12), 0)
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { showFolders() }
        }
        back.addView(iconView("ic_chevron_left", 26, cGold))
        back.addView(makeText("Folders", 17f, cGold))
        topNav.addView(back, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.MATCH_PARENT, Gravity.START or Gravity.CENTER_VERTICAL))

        val compact = makeText(displayListTitle(), 17f, cText, bold = true).apply {
            gravity = Gravity.CENTER
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            alpha = 0f
        }
        notesCompactTitle = compact
        topNav.addView(compact, FrameLayout.LayoutParams(dp(190), FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER))

        val more = circleIconButton("ic_more_horiz", 32, cCircleButton, cText, 20) { showNotesMoreMenu() }
        topNav.addView(more, FrameLayout.LayoutParams(dp(32), dp(32), Gravity.END or Gravity.CENTER_VERTICAL).apply {
            rightMargin = dp(14)
        })
        column.addView(topNav, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44)))

        // Scrollable list
        val scroll = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            clipToPadding = false
        }
        notesScrollView = scroll
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 0, 0, dp(24))
        }
        scroll.addView(content, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))

        val large = makeText(displayListTitle(), 34f, cText, bold = true).apply {
            setPadding(dp(20), dp(2), dp(20), dp(8))
        }
        notesLargeTitle = large
        content.addView(large, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

        val rows = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        notesRows = rows
        content.addView(rows, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

        scroll.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            val start = dp(10)
            val range = dp(30).coerceAtLeast(1)
            val a = ((scrollY - start).toFloat() / range).coerceIn(0f, 1f)
            compact.alpha = a
        }
        column.addView(scroll, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))

        // Bottom search pill + compose button
        val bottomBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(6), dp(16), dp(10))
            setBackgroundColor(cWhite)
        }
        val searchPill = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(cBg, 23f)
            setPadding(dp(12), 0, dp(6), 0)
        }
        searchPill.addView(iconView("ic_search", 20, cSecondary))
        val et = EditText(this).apply {
            hint = "Search"
            textSize = 17f
            setTextColor(cText)
            setHintTextColor(cSecondary)
            background = null
            setPadding(dp(8), 0, dp(4), 0)
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            includeFontPadding = false
            setText(searchQuery)
            setSelection(text.length)
        }
        searchPill.addView(et, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f))
        val clear = ImageView(this).apply {
            setImageResource(resources.getIdentifier("ic_close", "drawable", packageName))
            setColorFilter(cSecondary)
            scaleType = ImageView.ScaleType.FIT_CENTER
            setPadding(dp(6), dp(6), dp(6), dp(6))
            isClickable = true
            visibility = if (searchQuery.isEmpty()) View.GONE else View.VISIBLE
            setOnClickListener {
                et.setText("")
            }
        }
        searchClear = clear
        searchPill.addView(clear, LinearLayout.LayoutParams(dp(32), dp(32)))
        searchInput = et
        bottomBar.addView(searchPill, LinearLayout.LayoutParams(0, dp(46), 1f))

        val compose = FrameLayout(this).apply {
            background = roundedBg(cComposeYellow, 23f)
            elevation = dp(3).toFloat()
            clipToOutline = true
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { createNewNote(defaultNoteFolder()) }
        }
        val composeIcon = ImageView(this).apply {
            setImageResource(resources.getIdentifier("ic_compose", "drawable", packageName))
            setColorFilter(cText)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        compose.addView(composeIcon, FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER))
        bottomBar.addView(compose, LinearLayout.LayoutParams(dp(46), dp(46)).apply {
            leftMargin = dp(10)
        })
        if (activeFolder == "Recently Deleted") compose.visibility = View.INVISIBLE

        column.addView(bottomBar, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        root.addView(column, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))

        et.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                searchQuery = s?.toString() ?: ""
                clear.visibility = if (searchQuery.isEmpty()) View.GONE else View.VISIBLE
                notesScrollY = 0
                scroll.scrollTo(0, 0)
                pendingListRefresh?.let { mainHandler.removeCallbacks(it) }
                val r = Runnable { refreshNoteRows() }
                pendingListRefresh = r
                mainHandler.postDelayed(r, 70)
            }
            override fun afterTextChanged(s: Editable?) {}
        })
        et.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                hideKeyboard()
                et.clearFocus()
                pendingListRefresh?.let { mainHandler.removeCallbacks(it) }
                refreshNoteRows()
                true
            } else false
        }

        refreshNoteRows()
        scroll.post {
            scroll.scrollTo(0, notesScrollY)
        }
        return root
    }

    private fun scheduleListRefresh() {
        pendingListRefresh?.let { mainHandler.removeCallbacks(it) }
        val r = Runnable {
            if (screen == Screen.NOTES) refreshNoteRows()
        }
        pendingListRefresh = r
        mainHandler.postDelayed(r, 60)
    }

    private fun refreshNoteRows() {
        if (screen != Screen.NOTES) return
        val container = notesRows ?: return
        container.removeAllViews()

        val arr = JSONArray(NativeCore.listNotesFilteredJson(activeFolder, activeTag, searchQuery))
        val items = mutableListOf<NoteItem>()
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            items.add(parseNoteItem(o))
        }
        items.sortWith(Comparator { a, b ->
            if (a.pinned != b.pinned) return@Comparator if (a.pinned) -1 else 1
            when (sortMode) {
                "Title" -> plainNoteTitle(a.title).lowercase(Locale.getDefault()).compareTo(plainNoteTitle(b.title).lowercase(Locale.getDefault()))
                "Date Created" -> b.createdAt.compareTo(a.createdAt)
                else -> b.updatedAt.compareTo(a.updatedAt)
            }
        })

        val trimmedQuery = searchQuery.trim()
        notesLargeTitle?.text = if (trimmedQuery.isNotEmpty()) "Search" else displayListTitle()
        notesCompactTitle?.text = notesLargeTitle?.text ?: displayListTitle()

        if (items.isEmpty()) {
            val empty = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(dp(32), dp(110), dp(32), dp(40))
            }
            val emptyIcon = ImageView(this).apply {
                setImageResource(resources.getIdentifier(if (trimmedQuery.isNotEmpty()) "ic_search" else "ic_folder_outline", "drawable", packageName))
                setColorFilter(cTertiary)
                scaleType = ImageView.ScaleType.FIT_CENTER
            }
            empty.addView(emptyIcon, LinearLayout.LayoutParams(dp(52), dp(52)))
            val headline = when {
                trimmedQuery.isNotEmpty() -> "No Results"
                activeFolder == "Recently Deleted" -> "No Recently Deleted Notes"
                else -> "No Notes"
            }
            empty.addView(makeText(headline, 21f, cText, bold = true).apply {
                setPadding(0, dp(14), 0, 0)
                gravity = Gravity.CENTER
            })
            val sub = when {
                trimmedQuery.isNotEmpty() -> "Try a new search."
                activeFolder == "Recently Deleted" -> "Deleted notes will appear here."
                else -> "Tap the compose button to create a new note."
            }
            empty.addView(makeText(sub, 15f, cSecondary).apply {
                setPadding(0, dp(6), 0, 0)
                gravity = Gravity.CENTER
            })
            container.addView(empty, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            return
        }

        // Group by iOS date buckets (or Pinned + flat list when sorting by title)
        val groups = LinkedHashMap<String, MutableList<NoteItem>>()
        for (item in items) {
            val key = if (sortMode == "Title") {
                if (item.pinned) "Pinned" else ""
            } else {
                when {
                    item.pinned -> "Pinned"
                    item.bucket.isNotBlank() -> item.bucket
                    else -> "Today"
                }
            }
            groups.getOrPut(key) { mutableListOf() }.add(item)
        }

        for ((bucket, groupItems) in groups) {
            if (bucket.isNotEmpty()) {
                if (bucket == "Pinned") {
                    val header = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(20), dp(14), dp(16), dp(4))
                        isClickable = true
                        foreground = rippleForeground()
                        setOnClickListener {
                            pinnedExpanded = !pinnedExpanded
                            refreshNoteRows()
                        }
                    }
                    header.addView(makeText("Pinned", 15f, cText, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                    val chev = iconView("ic_expand_more", 18, cSecondary)
                    chev.rotation = if (pinnedExpanded) 180f else 0f
                    header.addView(chev)
                    container.addView(header, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(38)))
                } else {
                    val header = makeText(bucket, 15f, cText, bold = true).apply {
                        setPadding(dp(20), dp(14), dp(20), dp(4))
                    }
                    container.addView(header, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(36)))
                }
            }
            if (bucket == "Pinned" && !pinnedExpanded) continue

            groupItems.forEachIndexed { idx, item ->
                val row = buildNoteRow(item)
                container.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
                if (idx < groupItems.size - 1) {
                    container.addView(View(this).apply { setBackgroundColor(cSeparator) },
                        LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(0.6f).toInt().coerceAtLeast(1)).apply {
                            leftMargin = dp(20)
                        })
                }
            }
        }
    }

    private fun buildNoteRow(item: NoteItem): SwipeNoteRow {
        val deleted = activeFolder == "Recently Deleted" || item.deleted
        val row = SwipeNoteRow(
            context = this,
            pinned = item.pinned,
            deleted = deleted,
            onTap = { handleNoteTap(item) },
            onLongPress = { showNoteActionSheet(item) },
            onPinAction = {
                if (deleted) restoreNote(item.id) else togglePin(item)
            },
            onDeleteAction = {
                if (deleted) confirmPermanentDelete(item) else deleteNoteFromSwipe(item)
            }
        )
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(10), dp(18), dp(10))
        }
        val titleRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        titleRow.addView(makeText("", 17f, cText, bold = true).apply {
            setText(BlockMarkdown.buildEditable(item.title.ifEmpty { "New Note" }), TextView.BufferType.SPANNABLE)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        if (item.pinned) {
            titleRow.addView(iconView("ic_pin", 13, cGold), LinearLayout.LayoutParams(dp(13), dp(13)).apply {
                leftMargin = dp(6)
            })
        }
        if (item.locked) {
            titleRow.addView(iconView("ic_lock", 14, cSecondary), LinearLayout.LayoutParams(dp(14), dp(14)).apply {
                leftMargin = dp(6)
            })
        }
        body.addView(titleRow)

        val snippetText = if (item.locked) "Locked Note" else item.snippet.trim()
        val secondLine = listOf(item.date, snippetText).filter { it.isNotBlank() }.joinToString("   ")
        if (secondLine.isNotBlank()) {
            body.addView(makeText(secondLine, 15f, cSecondary).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                setPadding(0, dp(2), 0, 0)
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        }
        row.content.addView(body, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        return row
    }

    private fun handleNoteTap(item: NoteItem) {
        if (item.locked && !unlockedNotes.contains(item.id)) {
            promptUnlockNote(item.id)
        } else {
            openEditor(item.id, true, false)
        }
    }

    private fun showNotesMoreMenu() {
        val items = mutableListOf<Pair<String, () -> Unit>>()
        items.add("New Note" to { createNewNote(defaultNoteFolder()) })
        if (activeFolder != "Recently Deleted") {
            items.add("New Folder" to { newFolderDialog() })
        }
        items.add((if (sortMode == "Date Edited") "✓ Sort by Date Edited" else "Sort by Date Edited") to {
            sortMode = "Date Edited"; refreshNoteRows()
        })
        items.add((if (sortMode == "Date Created") "✓ Sort by Date Created" else "Sort by Date Created") to {
            sortMode = "Date Created"; refreshNoteRows()
        })
        items.add((if (sortMode == "Title") "✓ Sort by Title" else "Sort by Title") to {
            sortMode = "Title"; refreshNoteRows()
        })
        items.add("Sync & SSH Settings" to { showSyncDialog() })
        showActionSheet(null, items)
    }

    // ---------------------------------------------------------------------
    // Editor screen
    // ---------------------------------------------------------------------

    private fun createNewNote(folder: String) {
        val targetFolder = if (folder in setOf("", "Recently Deleted", "Pinned", "Locked", "All Notes")) "Notes" else folder
        val id = NativeCore.createNote(targetFolder, "New Note", "# New Note\n\n")
        if (id.isEmpty()) {
            toast("Could not create note")
            return
        }
        openEditor(id, startPreview = false, selectTitle = true)
    }

    private fun openEditor(noteId: String, startPreview: Boolean, selectTitle: Boolean) {
        val obj = JSONObject(NativeCore.getNoteJson(noteId))
        if (obj.length() == 0) {
            toast("Note not found")
            scheduleListRefresh()
            return
        }
        disposeWebView()
        hideKeyboard()
        activeNoteId = noteId
        val note = parseNoteItem(obj, true)
        activeNote = note
        lastSavedBody = note.body
        val controller = BlockEditorController(
            activity = this,
            noteId = noteId,
            readOnly = note.deleted,
            deleted = note.deleted,
            dateLabel = formatNoteDate(note.updatedAt),
            onContentChanged = { scheduleSave() },
            onPickImage = { pickPhoto() },
            onWiki = { title -> openWikiNote(title) },
            onRestore = { if (activeNoteId.isNotEmpty()) restoreNote(activeNoteId) },
            onPurge = { confirmPermanentDelete(activeNote) }
        )
        editorController = controller
        screen = Screen.EDITOR
        setRoot(buildEditorScreen(selectTitle), cWhite)
        controller.open(note.body, focusTitle = selectTitle, selectAllTitle = selectTitle)
    }

    private fun editorBackLabel(): String {
        return displayListTitle()
    }

    private fun buildEditorScreen(selectTitle: Boolean): View {
        val root = FrameLayout(this).apply { setBackgroundColor(cWhite) }
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val topNav = FrameLayout(this)
        val back = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(6), 0, dp(10), 0)
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener {
                if (editorController?.clearSelectionIfAny() != true) leaveEditor()
            }
        }
        back.addView(iconView("ic_chevron_left", 26, cGold))
        val backText = makeText(editorBackLabel(), 17f, cGold).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            maxWidth = dp(150)
        }
        back.addView(backText)
        topNav.addView(back, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.MATCH_PARENT, Gravity.START or Gravity.CENTER_VERTICAL))

        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val shareBtn = flatIconButton("ic_share", 38, 22, cGold) { activeNote?.let { shareNote(it) } }
        actions.addView(shareBtn)
        val moreBtn = circleIconButton("ic_more_horiz", 32, cCircleButton, cText, 20) { showEditorMoreMenu() }
        actions.addView(moreBtn, LinearLayout.LayoutParams(dp(32), dp(32)).apply { leftMargin = dp(2) })
        actions.layoutParams = FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.MATCH_PARENT, Gravity.END or Gravity.CENTER_VERTICAL).apply {
            rightMargin = dp(12)
        }
        topNav.addView(actions)
        column.addView(topNav, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44)))

        val stack = FrameLayout(this)
        column.addView(stack, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        val controller = editorController
        if (controller != null) {
            stack.addView(controller.view, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        }

        val toolbar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), 0, dp(4), 0)
            background = roundedBg(cPill, 25f, Color.parseColor("#E4E4E9"), 0.7f)
            elevation = dp(4).toFloat()
            clipToOutline = true
        }
        editorToolbar = toolbar
        root.addView(toolbar, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, dp(50), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = dp(12)
        })
        root.addView(column, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        populateEditorToolbar()
        toolbar.visibility = if (activeNote?.deleted == true) View.GONE else View.VISIBLE
        return root
    }

    private fun openWikiNote(title: String) {
        val target = title.trim()
        if (target.isEmpty()) return
        val arr = JSONArray(NativeCore.listNotesFilteredJson("All Notes", "", target))
        var found: NoteItem? = null
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            val item = parseNoteItem(o)
            if (plainNoteTitle(item.title).equals(target, ignoreCase = true)) {
                found = item
                break
            }
        }
        if (found == null) {
            toast("Note not found: $target")
            return
        }
        flushSave()
        val item = found
        if (item.locked && !unlockedNotes.contains(item.id)) {
            promptUnlockNote(item.id)
        } else {
            openEditor(item.id, true, false)
        }
    }

    private fun populateEditorToolbar() {
        val bar = editorToolbar ?: return
        bar.removeAllViews()
        if (activeNote?.deleted == true) return
        addToolText(bar, "+", "Insert block") { showInsertBlockSheet() }
        addToolIcon(bar, "ic_checklist", "Insert Checklist") { editorController?.insertBlock("todo") }
        addToolIcon(bar, "ic_table", "Insert Table") { editorController?.insertBlock("table") }
        addToolIcon(bar, "ic_photo", "Add Photo") { pickPhoto() }
        addToolText(bar, "Aa", "Format") { showFormatSheet() }
    }

    private fun addToolIcon(bar: LinearLayout, resName: String, desc: String, onClick: () -> Unit) {
        val box = FrameLayout(this).apply {
            isClickable = true
            foreground = rippleForeground()
            contentDescription = desc
            setOnClickListener { onClick() }
        }
        val icon = ImageView(this).apply {
            setImageResource(resources.getIdentifier(resName, "drawable", packageName))
            setColorFilter(cText)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        box.addView(icon, FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER))
        bar.addView(box, LinearLayout.LayoutParams(dp(48), dp(48)))
    }

    private fun addToolText(bar: LinearLayout, text: String, desc: String, onClick: () -> Unit) {
        val tv = makeText(text, 18f, cText, bold = true).apply {
            gravity = Gravity.CENTER
            contentDescription = desc
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { onClick() }
        }
        bar.addView(tv, LinearLayout.LayoutParams(dp(48), dp(48)))
    }

    private fun scheduleSave() {
        pendingSave?.let { mainHandler.removeCallbacks(it) }
        val r = Runnable { flushSave() }
        pendingSave = r
        mainHandler.postDelayed(r, 160)
    }

    private fun flushSave() {
        pendingSave?.let { mainHandler.removeCallbacks(it) }
        pendingSave = null
        if (screen != Screen.EDITOR || activeNoteId.isEmpty()) return
        val controller = editorController ?: return
        val md = controller.exportMarkdown()
        if (md.isEmpty() || md == lastSavedBody) return
        NativeCore.updateNoteRealtime(activeNoteId, md, 0)
        lastSavedBody = md
        activeNote = activeNote?.copy(title = controller.currentTitle(), body = md)
    }

    private fun leaveEditor() {
        if (screen != Screen.EDITOR) return
        editorController?.clearSelectionIfAny()
        flushSave()
        pendingSave?.let { mainHandler.removeCallbacks(it) }
        pendingSave = null
        hideKeyboard()
        disposeWebView()
        activeNoteId = ""
        activeNote = null
        screen = Screen.NOTES
        setRoot(buildNotesScreen(), cWhite)
    }

    private fun handleRemoteNoteUpdated(noteId: String) {
        if (screen != Screen.EDITOR || noteId != activeNoteId) return
        val obj = JSONObject(NativeCore.getNoteJson(noteId))
        if (obj.length() == 0) return
        val note = parseNoteItem(obj, true)
        val wasDeleted = activeNote?.deleted == true
        activeNote = note
        if (note.deleted && !wasDeleted) {
            openEditor(noteId, false, false)
            return
        }
        val controller = editorController ?: return
        if (note.body != lastSavedBody && note.body != controller.exportMarkdown()) {
            pendingSave?.let { mainHandler.removeCallbacks(it) }
            pendingSave = null
            lastSavedBody = note.body
            controller.reloadFromBody(note.body)
        } else {
            lastSavedBody = note.body
        }
    }

    private fun showInsertBlockSheet() {
        val c = editorController ?: return
        if (activeNote?.deleted == true) return
        val actions = listOf<Pair<String, () -> Unit>>(
            "Text" to { c.insertBlock("paragraph") },
            "Heading 1" to { c.insertBlock("heading1") },
            "Heading 2" to { c.insertBlock("heading2") },
            "Heading 3" to { c.insertBlock("heading3") },
            "To-do" to { c.insertBlock("todo") },
            "Bulleted List" to { c.insertBlock("bullet") },
            "Numbered List" to { c.insertBlock("numbered") },
            "Quote" to { c.insertBlock("quote") },
            "Code Block" to { c.insertBlock("code") },
            "Math Block" to { c.insertBlock("math") },
            "Table" to { c.insertBlock("table") },
            "Divider" to { c.insertBlock("divider") },
            "Image" to { pickPhoto() }
        )
        showActionSheet("Insert Block", actions)
    }

    private fun showFormatSheet() {
        val c = editorController ?: return
        if (activeNote?.deleted == true) return
        val actions = listOf<Pair<String, () -> Unit>>(
            "Bold" to { c.exec("bold") },
            "Italic" to { c.exec("italic") },
            "Strikethrough" to { c.exec("strike") },
            "Font Size" to { showFontSizeSheet() },
            "Text Color" to { showColorPicker("Text Color", textColorPalette()) { c.setSelectionTextColor(it) } },
            "Background Color" to { showColorPicker("Background Color", backgroundPalette()) { c.setSelectionBackgroundColor(it) } },
            "Inline Code" to { c.exec("inlinecode") },
            "Link" to { c.exec("link") },
            "Title" to { c.exec("heading1") },
            "Heading" to { c.exec("heading2") },
            "Subheading" to { c.exec("heading3") },
            "Body Text" to { c.exec("paragraph") },
            "Bulleted List" to { c.exec("bullet") },
            "Numbered List" to { c.exec("numbered") },
            "Checklist" to { c.exec("todo") },
            "Block Quote" to { c.exec("quote") },
            "Code Block" to { c.exec("code") },
            "LaTeX Math" to { c.exec("math") },
            "Table" to { c.exec("table") },
            "Undo" to { c.undo() },
            "Redo" to { c.redo() }
        )
        showActionSheet("Format", actions)
    }

    private fun showFontSizeSheet() {
        val c = editorController ?: return
        if (activeNote?.deleted == true) return
        val sizes = listOf(12, 14, 16, 18, 20, 24, 28, 32, 40, 48)
        val actions = ArrayList<Pair<String, () -> Unit>>()
        actions.add("Default Size" to { c.setSelectionFontSize(0) })
        sizes.forEach { size -> actions.add("$size sp" to { c.setSelectionFontSize(size) }) }
        showActionSheet("Font Size", actions)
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

    private fun showColorPicker(title: String, colors: List<Int>, onPick: (Int?) -> Unit) {
        val initial = colors.firstOrNull() ?: Color.parseColor("#1C1C1E")
        showConiColorPicker(this, title, colors, initial, onPick)
    }

    // ---------------------------------------------------------------------
    // Photos & attachments
    // ---------------------------------------------------------------------

    private fun pickPhoto() {
        if (activeNoteId.isEmpty() || activeNote?.deleted == true) return
        flushSave()
        try {
            imagePicker.launch("image/*")
        } catch (_: Throwable) {
            toast("No photo picker available")
        }
    }

    private fun importPhotoFromUri(uri: Uri) {
        if (activeNoteId.isEmpty() || activeNote?.deleted == true) return
        val bytes = try {
            contentResolver.openInputStream(uri)?.use { it.readBytes() }
        } catch (_: Throwable) {
            null
        }
        if (bytes == null || bytes.isEmpty()) {
            toast("Could not read photo")
            return
        }
        val mime = contentResolver.getType(uri) ?: "image/png"
        val ext = when {
            mime.contains("jpeg", true) || mime.contains("jpg", true) -> "jpg"
            mime.contains("gif", true) -> "gif"
            mime.contains("webp", true) -> "webp"
            mime.contains("bmp", true) -> "bmp"
            else -> "png"
        }
        val name = NativeCore.importAttachment(activeNoteId, "image.$ext", bytes)
        if (name.isEmpty()) {
            toast("Could not add photo")
            return
        }
        val c = editorController
        if (screen == Screen.EDITOR && c != null) {
            c.insertImage("attachments/$name", "")
            flushSave()
            toast("Photo Added")
        }
    }

    // ---------------------------------------------------------------------
    // Note operations
    // ---------------------------------------------------------------------

    private fun togglePin(item: NoteItem) {
        if (!NativeCore.togglePin(item.id)) return
        if (screen == Screen.EDITOR && activeNoteId == item.id) {
            activeNote = activeNote?.copy(pinned = !item.pinned)
        }
        if (screen == Screen.NOTES) refreshNoteRows()
    }

    private fun deleteNoteFromSwipe(item: NoteItem) {
        if (NativeCore.deleteNote(item.id)) {
            toast("Note moved to Recently Deleted")
            if (screen == Screen.NOTES) refreshNoteRows()
        }
    }

    private fun confirmSoftDelete(item: NoteItem) {
        AlertDialog.Builder(this)
            .setTitle("Delete Note")
            .setMessage("Move \"${plainNoteTitle(item.title)}\" to Recently Deleted?")
            .setPositiveButton("Delete") { _, _ ->
                if (NativeCore.deleteNote(item.id)) {
                    toast("Note moved to Recently Deleted")
                    if (screen == Screen.EDITOR && activeNoteId == item.id) {
                        leaveEditor()
                    } else if (screen == Screen.NOTES) {
                        refreshNoteRows()
                    }
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun confirmPermanentDelete(item: NoteItem?) {
        val id = item?.id ?: activeNoteId
        val title = item?.title ?: activeNote?.title ?: "This note"
        val plainTitle = plainNoteTitle(title)
        if (id.isEmpty()) return
        AlertDialog.Builder(this)
            .setTitle("Delete Permanently")
            .setMessage("\"${plainTitle}\" will be deleted permanently.\nThis action cannot be undone.")
            .setPositiveButton("Delete") { _, _ ->
                if (NativeCore.deleteNotePermanent(id)) {
                    toast("Note deleted")
                    if (screen == Screen.EDITOR && activeNoteId == id) {
                        leaveEditor()
                    } else if (screen == Screen.NOTES) {
                        refreshNoteRows()
                    }
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun restoreNote(noteId: String) {
        if (NativeCore.restoreNote(noteId)) {
            toast("Note restored")
            if (screen == Screen.EDITOR && activeNoteId == noteId) {
                leaveEditor()
            } else if (screen == Screen.NOTES) {
                refreshNoteRows()
            }
        }
    }

    private fun moveNoteFlow(item: NoteItem) {
        val foldersArr = JSONArray(NativeCore.listFoldersJson())
        val system = setOf("All Notes", "Pinned", "Locked", "Recently Deleted")
        val targets = mutableListOf<String>()
        for (i in 0 until foldersArr.length()) {
            val o = foldersArr.optJSONObject(i) ?: continue
            val name = o.optString("name")
            if (name !in system && name.isNotEmpty()) targets.add(name)
        }
        if (targets.isEmpty()) {
            toast("No folders available")
            return
        }
        val actions = targets.map { folder ->
            (if (folder == item.folder) "✓ $folder" else folder) to {
                if (folder != item.folder) {
                    if (NativeCore.moveNote(item.id, folder)) {
                        toast("Moved to $folder")
                        if (screen == Screen.EDITOR && activeNoteId == item.id) {
                            activeNote = activeNote?.copy(folder = folder)
                        } else if (screen == Screen.NOTES) {
                            refreshNoteRows()
                        }
                    }
                }
            }
        }
        showActionSheet("Move Note", actions)
    }

    private fun shareNote(item: NoteItem) {
        val body = NativeCore.getNoteBody(item.id)
        val (title, rest) = splitNoteBody(body)
        val text = if (rest.isBlank()) title else title + "\n\n" + rest
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, title)
            putExtra(Intent.EXTRA_TEXT, text)
        }
        try {
            startActivity(Intent.createChooser(intent, "Share Note"))
        } catch (_: Throwable) {
            toast("Unable to share note")
        }
    }

    private fun copyPlainText(label: String, text: String) {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        if (cm == null) {
            toast("Clipboard unavailable")
            return
        }
        cm.setPrimaryClip(ClipData.newPlainText(label, text))
        toast("Copied to clipboard")
    }

    private fun copyNoteFromList(item: NoteItem) {
        val body = NativeCore.getNoteBody(item.id)
        val (title, rest) = splitNoteBody(body)
        val text = if (rest.isBlank()) title else title + "\n\n" + rest
        copyPlainText("coninote", text)
    }

    private fun copyActiveNoteText() {
        val controller = editorController ?: return
        val text = controller.notePlainText()
        if (text.isEmpty()) {
            toast("Nothing to copy")
            return
        }
        copyPlainText("coninote", text)
    }

    private fun showNoteActionSheet(item: NoteItem) {
        val actions = mutableListOf<Pair<String, () -> Unit>>()
        var destructive = -1
        if (item.deleted || activeFolder == "Recently Deleted") {
            actions.add("Restore" to { restoreNote(item.id) })
            destructive = actions.size
            actions.add("Delete Permanently" to { confirmPermanentDelete(item) })
            if (!item.locked || unlockedNotes.contains(item.id)) {
                actions.add("Copy Note" to { copyNoteFromList(item) })
                actions.add("Share" to { shareNote(item) })
            }
        } else {
            actions.add((if (item.pinned) "Unpin" else "Pin") to { togglePin(item) })
            if (item.locked) {
                actions.add("Remove Lock" to { removeLockFlow(item.id) })
            } else {
                actions.add("Lock Note" to { lockNoteFlow(item.id) })
            }
            actions.add("Move to Folder" to { moveNoteFlow(item) })
            if (!item.locked || unlockedNotes.contains(item.id)) {
                actions.add("Copy Note" to { copyNoteFromList(item) })
                actions.add("Share" to { shareNote(item) })
            }
            destructive = actions.size
            actions.add("Delete" to { confirmSoftDelete(item) })
        }
        showActionSheet(plainNoteTitle(item.title), actions, destructive)
    }

    private fun showEditorMoreMenu() {
        val note = activeNote ?: return
        val actions = mutableListOf<Pair<String, () -> Unit>>()
        var destructive = -1
        if (note.deleted) {
            actions.add("Restore Note" to { restoreNote(note.id) })
            destructive = actions.size
            actions.add("Delete Permanently" to { confirmPermanentDelete(note) })
        } else {
            if (note.locked) {
                actions.add("Remove Lock" to { removeLockFlow(note.id) })
            } else {
                actions.add("Lock Note" to { lockNoteFlow(note.id) })
            }
            actions.add((if (note.pinned) "Unpin Note" else "Pin Note") to { togglePin(note) })
            actions.add("Move to Folder" to { moveNoteFlow(note) })
        }
        actions.add("Copy Note" to { copyActiveNoteText() })
        actions.add("Select All" to { editorController?.selectAllText() })
        if (!note.locked || unlockedNotes.contains(note.id)) {
            actions.add("Share" to { shareNote(note) })
        }
        actions.add("Sync & SSH Settings" to { showSyncDialog() })
        if (!note.deleted) {
            destructive = actions.size
            actions.add("Delete Note" to { confirmSoftDelete(note) })
        }
        showActionSheet(null, actions, destructive)
    }

    // ---------------------------------------------------------------------
    // Lock flows
    // ---------------------------------------------------------------------

    private fun promptUnlockNote(noteId: String) {
        showInputDialog(
            title = "Enter Passcode",
            message = "This note is locked.",
            hint = "Passcode",
            password = true,
            positiveLabel = "Unlock"
        ) { value, dlg ->
            if (NativeCore.verifyNoteLock(noteId, value)) {
                dlg.dismiss()
                unlockedNotes.add(noteId)
                openEditor(noteId, true, false)
            } else {
                toast("Incorrect passcode")
            }
        }
    }

    private fun lockNoteFlow(noteId: String) {
        showInputDialog(
            title = "Lock Note",
            message = "Enter a passcode to lock this note.",
            hint = "Passcode",
            password = true,
            positiveLabel = "Lock"
        ) { value, dlg ->
            if (value.isEmpty()) {
                toast("Enter a passcode")
                return@showInputDialog
            }
            if (NativeCore.setNoteLock(noteId, value)) {
                dlg.dismiss()
                toast("Note locked")
                if (screen == Screen.EDITOR && activeNoteId == noteId) {
                    unlockedNotes.add(noteId)
                    activeNote = activeNote?.copy(locked = true)
                } else if (screen == Screen.NOTES) {
                    refreshNoteRows()
                }
            } else {
                toast("Could not lock note")
            }
        }
    }

    private fun removeLockFlow(noteId: String) {
        showInputDialog(
            title = "Remove Lock",
            message = "Enter the current passcode.",
            hint = "Passcode",
            password = true,
            positiveLabel = "Remove"
        ) { value, dlg ->
            if (NativeCore.removeNoteLock(noteId, value)) {
                dlg.dismiss()
                unlockedNotes.remove(noteId)
                toast("Lock removed")
                if (screen == Screen.EDITOR && activeNoteId == noteId) {
                    activeNote = activeNote?.copy(locked = false)
                } else if (screen == Screen.NOTES) {
                    refreshNoteRows()
                }
            } else {
                toast("Incorrect passcode")
            }
        }
    }

    // ---------------------------------------------------------------------
    // Dialogs, action sheets & sync / SSH settings
    // ---------------------------------------------------------------------

    private fun styledEditText(hintText: String, password: Boolean = false): EditText {
        return EditText(this).apply {
            hint = hintText
            textSize = 17f
            setTextColor(cText)
            setHintTextColor(cSecondary)
            background = roundedBg(cBg, 10f)
            setPadding(dp(12), 0, dp(12), 0)
            includeFontPadding = false
            setSingleLine(true)
            inputType = if (password) {
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            } else {
                InputType.TYPE_CLASS_TEXT
            }
        }
    }

    private fun showInputDialog(
        title: String,
        message: String? = null,
        hint: String,
        password: Boolean = false,
        positiveLabel: String = "OK",
        onConfirm: (String, AlertDialog) -> Unit
    ) {
        val edit = styledEditText(hint, password)
        val wrap = FrameLayout(this).apply { setPadding(dp(22), dp(8), dp(22), 0) }
        wrap.addView(edit, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(46)))
        val builder = AlertDialog.Builder(this)
            .setTitle(title)
            .setView(wrap)
            .setPositiveButton(positiveLabel, null)
            .setNegativeButton("Cancel", null)
        if (!message.isNullOrBlank()) builder.setMessage(message)
        val dlg = builder.create()
        dlg.setOnShowListener {
            edit.requestFocus()
            dlg.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
            dlg.getButton(DialogInterface.BUTTON_POSITIVE).setOnClickListener {
                onConfirm(edit.text.toString(), dlg)
            }
        }
        dlg.show()
    }

    private fun showActionSheet(title: String?, actions: List<Pair<String, () -> Unit>>, destructiveIndex: Int = -1) {
        val sheet = BottomSheetDialog(this)
        var pendingAction: (() -> Unit)? = null

        val outer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(8), dp(8), dp(8), dp(24))
            setBackgroundColor(Color.TRANSPARENT)
        }
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedBg(cWhite, 14f)
            clipToOutline = true
        }
        if (!title.isNullOrBlank()) {
            card.addView(makeText(title, 13f, cSecondary, medium = true).apply {
                gravity = Gravity.CENTER
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                setPadding(dp(16), dp(13), dp(16), dp(11))
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            card.addView(hairline())
        }
        actions.forEachIndexed { idx, (label, action) ->
            val color = if (idx == destructiveIndex) cRed else cGold
            val tv = makeText(label, 19f, color).apply {
                gravity = Gravity.CENTER
                setPadding(dp(16), dp(15), dp(16), dp(15))
                isClickable = true
                foreground = rippleForeground()
                setOnClickListener {
                    pendingAction = action
                    sheet.dismiss()
                }
            }
            card.addView(tv, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            if (idx < actions.size - 1) card.addView(hairline())
        }
        outer.addView(card, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

        outer.addView(View(this), LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(8)))

        val cancel = makeText("Cancel", 19f, cGold, bold = true).apply {
            gravity = Gravity.CENTER
            setPadding(dp(16), dp(15), dp(16), dp(15))
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener {
                pendingAction = null
                sheet.dismiss()
            }
        }
        val cancelWrap = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedBg(cWhite, 14f)
            clipToOutline = true
        }
        cancelWrap.addView(cancel, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        outer.addView(cancelWrap, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

        val scroll = ScrollView(this).apply {
            isFillViewport = false
            addView(outer, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        }
        sheet.setContentView(scroll)
        sheet.setOnShowListener {
            val bottom = sheet.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet)
            bottom?.setBackgroundColor(Color.TRANSPARENT)
        }
        sheet.setOnDismissListener {
            val action = pendingAction
            pendingAction = null
            action?.invoke()
        }
        sheet.show()
    }

    private fun statusSummary(): String {
        val o = try {
            JSONObject(NativeCore.getSyncStatusJson())
        } catch (_: Throwable) {
            return "Sync status unavailable"
        }
        val auto = o.optBoolean("auto_sync", true)
        val connected = o.optInt("connected", 0)
        val discovered = o.optInt("discovered", 0)
        val ssh = o.optBoolean("ssh_connected", false)
        val msg = o.optString("message", "")
        val sb = StringBuilder()
        sb.append(if (auto) "Auto-Sync ON" else "Auto-Sync PAUSED")
        sb.append("  ·  LAN: ").append(connected).append(" connected / ").append(discovered).append(" nearby")
        sb.append("  ·  SSH: ").append(if (ssh) "Connected" else "Off")
        if (msg.isNotBlank()) sb.append("\n").append(msg)
        return sb.toString()
    }

    private fun pillButton(text: String, bg: Int, fg: Int, onClick: () -> Unit): TextView {
        return makeText(text, 16f, fg, bold = true).apply {
            gravity = Gravity.CENTER
            background = roundedBg(bg, 12f)
            isClickable = true
            foreground = rippleForeground()
            setOnClickListener { onClick() }
        }
    }

    private fun showSyncDialog() {
        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(cBg)
            setPadding(dp(14), dp(10), dp(14), dp(14))
        }
        fun card(): LinearLayout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedBg(cWhite, 16f, cSeparator, 1f)
            setPadding(dp(14), dp(14), dp(14), dp(14))
        }
        fun divider(): View = View(this).apply {
            setBackgroundColor(cSeparator)
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 1).apply {
                topMargin = dp(10)
                bottomMargin = dp(10)
            }
        }
        fun addCard(c: LinearLayout) {
            panel.addView(c, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(10)
            })
        }

        // Local discovery card
        val localCard = card()
        val titleRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val titleCol = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        titleCol.addView(makeText("LAN Discovery & Sync", 18f, cText, bold = true))
        titleCol.addView(makeText("Automatically discover devices on the same Wi-Fi", 12.5f, cSecondary).apply { setPadding(0, dp(3), 0, 0) })
        titleRow.addView(titleCol, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val autoSwitch = SwitchCompat(this).apply {
            isChecked = NativeCore.isAutoSyncEnabled()
            thumbTintList = ColorStateList.valueOf(cGold)
        }
        titleRow.addView(autoSwitch)
        localCard.addView(titleRow)
        localCard.addView(divider())
        val deviceRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val deviceNameText = makeText("This Device: …", 16f, cText, medium = true)
        val renameBtn = makeText("Rename", 13f, cGold, medium = true).apply {
            setPadding(dp(10), dp(6), dp(2), dp(6))
            isClickable = true
            foreground = rippleForeground()
        }
        deviceRow.addView(deviceNameText, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        deviceRow.addView(renameBtn)
        localCard.addView(deviceRow)
        val localInfoText = makeText("Local Address: —", 13f, cSecondary).apply { setPadding(0, dp(5), 0, 0) }
        localCard.addView(localInfoText)
        val scanRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL; setPadding(0, dp(10), 0, 0) }
        val scanDot = makeText("●", 12f, cGreen).apply { setPadding(0, 0, dp(6), 0) }
        val scanText = makeText("Scanning…", 13f, cSecondary)
        scanRow.addView(scanDot)
        scanRow.addView(scanText, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        localCard.addView(scanRow)
        addCard(localCard)

        // Current connection & sync card
        val connCard = card()
        val connHeader = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        connHeader.addView(makeText("Current Connection & Sync", 18f, cText, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val statusRefresh = makeText("↻", 18f, cGold, medium = true).apply {
            setPadding(dp(10), dp(2), dp(2), dp(2))
            isClickable = true
            foreground = rippleForeground()
        }
        connHeader.addView(statusRefresh)
        connCard.addView(connHeader)
        val connText = makeText("Not connected to any device.", 14f, cSecondary).apply {
            setPadding(0, dp(10), 0, 0)
            setLineSpacing(0f, 1.2f)
        }
        connCard.addView(connText)
        connCard.addView(divider())
        val lastSyncTimeText = makeText("Last sync: Never", 13f, cSecondary)
        connCard.addView(lastSyncTimeText)
        val lastSyncMsgText = makeText("", 13f, cSecondary).apply {
            setPadding(0, dp(4), 0, 0)
            setLineSpacing(0f, 1.2f)
        }
        connCard.addView(lastSyncMsgText)
        addCard(connCard)

        // Discovered devices card
        val peersCard = card()
        val peersHeader = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val devicesTitle = makeText("Discovered LAN Devices (0)", 18f, cText, bold = true)
        val refreshBtn = makeText("↻ Refresh", 14f, cGold, medium = true).apply {
            setPadding(dp(10), dp(4), dp(2), dp(4))
            isClickable = true
            foreground = rippleForeground()
        }
        peersHeader.addView(devicesTitle, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        peersHeader.addView(refreshBtn)
        peersCard.addView(peersHeader)
        val peersBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(0, dp(8), 0, 0) }
        peersCard.addView(peersBox)
        addCard(peersCard)

        // Manual connection fallback card
        val manualCard = card()
        manualCard.addView(makeText("Manual Connection (fallback)", 16f, cText, bold = true))
        manualCard.addView(makeText("If your router blocks discovery, enter the other device's IP or IP:port shown above.", 12.5f, cSecondary).apply {
            setPadding(0, dp(4), 0, dp(8))
            setLineSpacing(0f, 1.15f)
        })
        val manualRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val manualEt = styledEditText("IP or IP:port").apply {
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            imeOptions = EditorInfo.IME_ACTION_DONE
            background = roundedBg(cBg, 10f, cSeparator, 1f)
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }
        val manualBtn = makeText("Connect", 14f, cWhite, bold = true).apply {
            gravity = Gravity.CENTER
            background = roundedBg(cGold, 10f)
            setPadding(dp(16), dp(12), dp(16), dp(12))
            isClickable = true
            foreground = rippleForeground()
        }
        manualRow.addView(manualEt, LinearLayout.LayoutParams(0, dp(44), 1f).apply { rightMargin = dp(8) })
        manualRow.addView(manualBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(44)))
        manualCard.addView(manualRow)
        addCard(manualCard)

        // Bottom action buttons
        val dlgRef = arrayOfNulls<AlertDialog>(1)
        var lastPeersJson: String? = null
        var refreshAll: () -> Unit = {}
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(2), 0, dp(4))
        }
        val syncBtn = pillButton("Sync Now", cGold, cWhite) {
            NativeCore.syncNow()
            lastPeersJson = null
            refreshAll()
            toast("Sync started")
        }
        val sshBtn = pillButton("SSH Settings", cWhite, cText) {
            dlgRef[0]?.dismiss()
            showSshDialog()
        }
        buttons.addView(syncBtn, LinearLayout.LayoutParams(0, dp(44), 1f).apply { rightMargin = dp(8) })
        buttons.addView(sshBtn, LinearLayout.LayoutParams(0, dp(44), 1f))
        panel.addView(buttons)

        val timeFmt = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.getDefault())

        fun connectTo(ip: String, port: Int, label: String) {
            if (!autoSwitch.isChecked) autoSwitch.isChecked = true
            scanText.text = "Connecting to " + label + "…"
            Thread {
                val ok = try { NativeCore.connectPeer(ip, port) } catch (_: Throwable) { false }
                runOnUiThread {
                    toast(if (ok) "Connecting to " + label else "Could not connect to " + label)
                    lastPeersJson = null
                    refreshAll()
                }
            }.start()
        }

        fun renderPeers(peers: JSONArray) {
            peersBox.removeAllViews()
            devicesTitle.text = "Discovered LAN Devices (" + peers.length() + ")"
            if (peers.length() == 0) {
                val empty = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    gravity = Gravity.CENTER_HORIZONTAL
                    setPadding(0, dp(18), 0, dp(18))
                }
                empty.addView(makeText("No other devices found yet", 14f, cSecondary, medium = true))
                empty.addView(makeText("Make sure the other device has ConiNote open on the same Wi-Fi", 12.5f, cTertiary).apply {
                    setPadding(0, dp(5), 0, 0)
                    gravity = Gravity.CENTER
                })
                peersBox.addView(empty, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
                return
            }
            for (i in 0 until peers.length()) {
                val p = peers.optJSONObject(i) ?: continue
                val ip = p.optString("ip")
                val port = p.optInt("port", 48321)
                val connected = p.optBoolean("connected", false)
                var state = p.optString("connection_state", "")
                if (state.isBlank()) state = if (connected) "connected" else "disconnected"
                val binded = state == "binded"
                val oneWay = state == "connected"
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    background = roundedBg(cBg, 10f, if (binded) cGreen else if (oneWay) cGold else cSeparator, 1f)
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    isClickable = true
                    foreground = rippleForeground()
                    setOnClickListener {
                        if (binded) {
                            toast("Binded (two-way) with " + ip + ":" + port)
                            return@setOnClickListener
                        }
                        connectTo(ip, port, ip + ":" + port)
                    }
                }
                row.addView(makeText(p.optString("device_name", "Device") + "  ·  " + p.optString("platform", ""), 15f, cText, medium = true))
                val stateCaption = when {
                    binded -> "Binded  •  two-way sync active"
                    oneWay -> "Connected  •  one-way, tap to bind two-way"
                    else -> "Disconnected  •  tap to connect"
                }
                row.addView(makeText(ip + ":" + port + "   " + stateCaption, 13f, if (binded) cGreen else cGold).apply {
                    setPadding(0, dp(4), 0, 0)
                })
                peersBox.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(7)
                })
            }
        }

        refreshAll = {
            val o = try { JSONObject(NativeCore.getSyncStatusJson()) } catch (_: Throwable) { JSONObject() }
            val auto = o.optBoolean("auto_sync", true)
            if (autoSwitch.isChecked != auto) {
                autoSwitch.setOnCheckedChangeListener(null)
                autoSwitch.isChecked = auto
                autoSwitch.setOnCheckedChangeListener { _, checked ->
                    NativeCore.setAutoSync(checked)
                    refreshAll()
                }
            }
            val name = o.optString("device_name", "Device")
            deviceNameText.text = "This Device: " + name
            val ip = o.optString("local_ip", "")
            val port = o.optInt("lan_port", 0)
            val count = o.optInt("local_note_count", 0)
            localInfoText.text = "Local Address: " + (if (ip.isNotBlank()) ip else "0.0.0.0") + ":" + port + "  ·  " + count + " local notes"
            val peers = try { JSONArray(NativeCore.listPeersJson()) } catch (_: Throwable) { JSONArray() }
            var bindedCount = 0
            var oneWayCount = 0
            val bindedNames = ArrayList<String>()
            val oneWayNames = ArrayList<String>()
            for (i in 0 until peers.length()) {
                val p = peers.optJSONObject(i) ?: continue
                val connected = p.optBoolean("connected", false)
                var state = p.optString("connection_state", "")
                if (state.isBlank()) state = if (connected) "connected" else "disconnected"
                when (state) {
                    "binded" -> {
                        bindedCount++
                        bindedNames.add(p.optString("device_name", "Device"))
                    }
                    "connected" -> {
                        oneWayCount++
                        oneWayNames.add(p.optString("device_name", "Device"))
                    }
                }
            }
            if (bindedCount > 0) {
                connText.text = "Binded with " + bindedNames.joinToString(", ") + ". Two-way sync active — notes sync automatically in real time."
                scanDot.setTextColor(cGreen)
                scanText.text = "Binded — two-way sync active"
            } else if (oneWayCount > 0) {
                connText.text = "Connected to " + oneWayNames.joinToString(", ") + " (one-way). Tap the device below to bind two-way sync."
                scanDot.setTextColor(cGold)
                scanText.text = "Connected — one-way, waiting to bind"
            } else {
                connText.text = "Disconnected. Select a device below or enter an IP to connect."
                if (!auto) {
                    scanDot.setTextColor(cGold)
                    scanText.text = "Auto-sync paused — turn on the switch above"
                } else if (peers.length() > 0) {
                    scanDot.setTextColor(cGreen)
                    scanText.text = "Found " + peers.length() + " nearby device(s) — tap one to connect"
                } else {
                    scanDot.setTextColor(cSecondary)
                    scanText.text = "Scanning your Wi-Fi network for ConiNote devices…"
                }
            }
            val ms = o.optLong("last_sync_ms", 0L)
            lastSyncTimeText.text = "Last sync: " + if (ms > 0) timeFmt.format(Date(ms)) else "Never"
            val msg = o.optString("message", "")
            lastSyncMsgText.text = msg
            val peersJson = peers.toString()
            if (peersJson != lastPeersJson) {
                lastPeersJson = peersJson
                renderPeers(peers)
            }
        }

        autoSwitch.setOnCheckedChangeListener { _, checked ->
            NativeCore.setAutoSync(checked)
            refreshAll()
        }
        renameBtn.setOnClickListener {
            val input = EditText(this).apply {
                setText(deviceNameText.text.toString().removePrefix("This Device: ").trim())
                setSingleLine(true)
                textSize = 16f
                setSelection(text.length)
                setPadding(dp(12), dp(10), dp(12), dp(10))
            }
            val wrap = FrameLayout(this).apply {
                setPadding(dp(20), dp(6), dp(20), 0)
                addView(input, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(46)))
            }
            AlertDialog.Builder(this)
                .setTitle("Device Name")
                .setView(wrap)
                .setPositiveButton("Save") { _, _ ->
                    val v = input.text.toString().trim()
                    if (v.isNotEmpty()) {
                        NativeCore.setDeviceName(v)
                        refreshAll()
                    }
                }
                .setNegativeButton("Cancel", null)
                .show()
        }
        refreshBtn.setOnClickListener {
            NativeCore.syncNow()
            lastPeersJson = null
            refreshAll()
            toast("Refreshing nearby devices")
        }
        statusRefresh.setOnClickListener {
            NativeCore.syncNow()
            lastPeersJson = null
            refreshAll()
        }
        manualBtn.setOnClickListener {
            val raw = manualEt.text.toString().trim()
            if (raw.isEmpty()) {
                toast("Enter an IP or IP:port")
                return@setOnClickListener
            }
            var host = raw
            var port = 48321
            val colon = raw.lastIndexOf(':')
            if (colon > 0) {
                host = raw.substring(0, colon)
                port = raw.substring(colon + 1).toIntOrNull() ?: 48321
            }
            if (host.isBlank()) {
                toast("Enter a valid IP address")
                return@setOnClickListener
            }
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.hideSoftInputFromWindow(manualEt.windowToken, 0)
            connectTo(host.trim(), port, host.trim() + ":" + port)
        }
        manualEt.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_DONE) {
                manualBtn.performClick()
                true
            } else false
        }

        val scroll = ScrollView(this).apply { isVerticalScrollBarEnabled = false }
        scroll.addView(panel, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        val dlg = AlertDialog.Builder(this)
            .setTitle("Sync & SSH")
            .setView(scroll)
            .setNegativeButton("Done", null)
            .create()
        dlgRef[0] = dlg
        val refresh = object : Runnable {
            override fun run() {
                if (dlgRef[0]?.isShowing != true) return
                refreshAll()
                mainHandler.postDelayed(this, 600)
            }
        }
        dlg.setOnDismissListener {
            mainHandler.removeCallbacks(refresh)
            dlgRef[0] = null
        }
        refreshAll()
        dlg.show()
        mainHandler.post(refresh)
    }

    private fun showSshDialog() {
        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(4), dp(20), dp(4))
        }
        val enabledRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        enabledRow.addView(makeText("Enable SSH Directory Sync", 16f, cText, medium = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val enabledCb = SwitchCompat(this).apply {
            thumbTintList = ColorStateList.valueOf(cGold)
        }
        enabledRow.addView(enabledCb)
        panel.addView(enabledRow, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(48)))

        val hostEt = styledEditText("Linux Host / IP")
        val portEt = styledEditText("Port (22)").apply { setText("22") }
        val userEt = styledEditText("Username")
        val dirEt = styledEditText("Remote directory").apply { setText("~/coninote") }

        fun addField(label: String, et: EditText) {
            panel.addView(makeText(label, 13f, cSecondary, medium = true).apply {
                setPadding(dp(2), dp(8), 0, dp(4))
            })
            panel.addView(et, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44)))
        }
        addField("Host", hostEt)
        addField("Port", portEt)
        addField("Username", userEt)
        addField("Remote Directory", dirEt)

        val scroll = ScrollView(this).apply { isVerticalScrollBarEnabled = false }
        scroll.addView(panel, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        AlertDialog.Builder(this)
            .setTitle("SSH Remote Linux Sync")
            .setView(scroll)
            .setPositiveButton("Save") { _, _ ->
                NativeCore.configureSsh(
                    enabledCb.isChecked,
                    hostEt.text.toString().trim(),
                    portEt.text.toString().toIntOrNull() ?: 22,
                    userEt.text.toString().trim(),
                    dirEt.text.toString().trim().ifEmpty { "~/coninote" },
                    3
                )
                toast("SSH settings saved")
            }
            .setNegativeButton("Cancel", null)
            .show()
    }
}
