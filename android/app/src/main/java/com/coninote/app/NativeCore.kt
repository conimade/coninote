package com.coninote.app

interface NativeEventListener {
    fun onNativeEvent(eventType: String, payload: String)
}

object NativeCore {
    init {
        System.loadLibrary("coninote_jni")
    }

    external fun initEngine(dataDir: String, listener: NativeEventListener, preferredDeviceName: String): Boolean

    // Notes
    external fun listNotesJson(folder: String, query: String): String
    external fun listNotesFilteredJson(folder: String, tag: String, query: String): String
    external fun getNoteBody(noteId: String): String
    external fun getNoteJson(noteId: String): String
    external fun createNote(folder: String, title: String, body: String): String
    external fun updateNoteRealtime(noteId: String, body: String, cursorPos: Int): Boolean
    external fun toggleChecklist(noteId: String, index: Int): Boolean
    external fun togglePin(noteId: String): Boolean
    external fun deleteNote(noteId: String): Boolean
    external fun deleteNotePermanent(noteId: String): Boolean
    external fun restoreNote(noteId: String): Boolean
    external fun moveNote(noteId: String, folder: String): Boolean
    external fun renderNoteHtml(noteId: String, darkMode: Boolean): String
    external fun renderNoteHtmlUnlocked(noteId: String, darkMode: Boolean, allowLocked: Boolean): String

    // Folders, tags & locks
    external fun listFoldersJson(): String
    external fun listTagsJson(): String
    external fun createFolder(name: String): Boolean
    external fun setNoteLock(noteId: String, passcode: String): Boolean
    external fun removeNoteLock(noteId: String, passcode: String): Boolean
    external fun verifyNoteLock(noteId: String, passcode: String): Boolean

    // Attachments
    external fun importAttachment(noteId: String, displayName: String, data: ByteArray): String

    // Shared C++ BlockDocument editor (single active editor session)
    external fun blockDocumentOpen(noteId: String, body: String): String
    external fun blockDocumentJson(): String
    external fun blockDocumentExport(): String
    external fun blockDocumentSetTitle(title: String): Boolean
    external fun blockDocumentSetText(index: Int, text: String): Boolean
    external fun blockDocumentSetType(index: Int, type: String): Boolean
    external fun blockDocumentSetChecked(index: Int, checked: Boolean): Boolean
    external fun blockDocumentSetIndent(index: Int, indent: Int): Boolean
    external fun blockDocumentInsertBlock(index: Int, type: String, text: String): Int
    external fun blockDocumentRemoveBlock(index: Int): Boolean
    external fun blockDocumentSplitBlock(index: Int, before: String, after: String): Int
    external fun blockDocumentMergeBlocks(prevIndex: Int, curIndex: Int, mergedText: String): Boolean
    external fun blockDocumentSetTableCell(index: Int, row: Int, col: Int, text: String, header: Boolean): Boolean
    external fun blockDocumentAddTableRow(index: Int): Boolean
    external fun blockDocumentAddTableColumn(index: Int): Boolean
    external fun blockDocumentSetCodeLanguage(index: Int, language: String): Boolean
    external fun blockDocumentSetImageSrc(index: Int, src: String): Boolean
    external fun blockDocumentInsertTable(index: Int, cols: Int): Int
    external fun blockDocumentUndo(): Boolean
    external fun blockDocumentRedo(): Boolean
    external fun blockParseInlineJson(markdown: String): String
    external fun prettyLatex(latex: String): String
    external fun blockDetectShortcutJson(text: String): String

    // LAN / SSH sync
    external fun setAutoSync(enabled: Boolean)
    external fun isAutoSyncEnabled(): Boolean
    external fun syncNow()
    external fun listPeersJson(): String
    external fun connectPeer(ip: String, port: Int): Boolean
    external fun getSyncStatusJson(): String
    external fun setDeviceName(name: String)
    external fun configureSsh(
        enabled: Boolean,
        host: String,
        port: Int,
        user: String,
        remoteDir: String,
        intervalSec: Int
    ): Boolean
}
