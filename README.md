# ConiNote

A cross-platform **Apple Notes-inspired** note-taking app with a shared **native Rust core**, **native Windows Win32/GDI+ desktop app** (Rust), and **native Android Kotlin + Rust JNI** app.

## Features

- **Apple Notes Experience**
  - Folders (`All Notes`, `Pinned`, `Work`, `Study`, `Personal`, `Locked`, `Recently Deleted`)
  - Time-bucketed note list (`Pinned`, `Today`, `Yesterday`, `Previous 7 Days`, `Previous 30 Days`, `Older`)
  - Pinned notes, `#tag` extraction & filtering, `[[Wiki Links]]`, note locking (SHA-256 passcode hash)
  - Interactive checklists (`- [ ]` / `- [x]`) clickable directly in preview mode
  - Attachments/images (`attachments/` directory synced alongside Markdown notes over LAN and SSH)
  - Full-text search across titles, bodies, and tags
- **Native Block Editor (Windows + Android)**
  - Notion-style block editing backed by the shared Rust `BlockDocument` core
  - Title, headings, to-do checklists, bulleted/numbered lists, quotes, code blocks (with language selector), LaTeX math blocks, tables (`+ Row` / `+ Column` / `Delete`), dividers, and images with captions
  - Slash command menu (`/`) and Markdown shortcuts (`# `, `## `, `### `, `- `, `1. `, `- [ ] `, `> `, triple-backtick code fence, `$ `)
  - Inline bold/italic/strikethrough/code/links, undo/redo, select-all/copy of the entire note, keyboard block navigation, and IME composition
  - Free selection & copy: Windows supports multi-paragraph drag selection across blocks (Shift+click extends, Ctrl+C copies); Android supports direct in-editor selection — long-press a word to select it, drag across paragraphs or drag the blue handles to extend, then tap Copy / Select All / Done in the floating bar (or "Select All" in the "…" menu)
  - Windows: click anywhere in the preview (or double-click a note in the list) to switch directly into block editing
- **Markdown & Offline LaTeX Math**
  - Headings, bold, italic, strikethrough, code blocks, blockquotes, lists, checklists, links, images
  - Inline (`$...$`) and display (`$$...$$`) LaTeX math rendered 100% offline to clean HTML/CSS and readable Unicode in both editors (fractions, square roots, superscripts/subscripts, Greek symbols, integrals, sums, limits, operators)
- **Cross-Platform Real-Time Collaborative Editing**
  - Windows and Android apps can edit the same note simultaneously
  - Deterministic prefix/suffix `EditOp` live diff broadcasting with Lamport clock ordering and 3-way line merge
  - Live collaboration presence indicator (`Editing live with ...`) and remote cursor tracking
- **LAN Device Discovery & Sync Control**
  - Automatic UDP multicast/broadcast discovery (`239.255.42.99:48320`) + TCP length-prefixed JSON sync (`48321`)
  - Connect to discovered devices or enter manual `IP:port`
  - Both devices auto-connect when Auto-Sync is on; short TCP keepalive detects closed apps or Wi-Fi loss within seconds and reconnects automatically
  - Toggle **Auto-Sync ON / Pause Auto-Sync** at any time, or trigger **Sync Now**
- **SSH Remote Linux Directory Sync**
  - Syncs human-readable YAML-frontmatter `.md` files with any Linux server directory over OpenSSH
  - Merges concurrent Linux / Windows / Android edits using the same 3-way merge engine
  - Optional remote real-time watcher script: [`scripts/coninote-watch.sh`](scripts/coninote-watch.sh)

## Project Structure

```text
coninote/
├── crates/
│   ├── coninote-core/         # Shared Rust engine (Windows + Android NDK)
│   │   ├── src/
│   │   │   ├── app_engine.rs
│   │   │   ├── block_doc.rs   # Shared block-document model (parse/serialize/undo/tables/inline styles)
│   │   │   ├── crdt.rs
│   │   │   ├── json.rs
│   │   │   ├── lan_sync.rs
│   │   │   ├── latex.rs      # Shared LaTeX → Unicode pretty-printer
│   │   │   ├── markdown.rs
│   │   │   ├── note.rs
│   │   │   ├── note_store.rs
│   │   │   └── ssh_sync.rs
│   │   └── tests/core_tests.rs
│   ├── coninote-win/          # Native Win32 / GDI+ desktop app (Rust)
│   │   └── src/
│   │       ├── main.rs
│   │       ├── gdi.rs
│   │       ├── ui.rs
│   │       ├── ui_common.rs
│   │       ├── ui_preview.rs
│   │       └── ui_block_editor.rs
│   └── coninote-jni/          # Android JNI bridge cdylib (Rust)
│       └── src/lib.rs
├── android/                   # Native Android Kotlin app (Gradle invokes Cargo for JNI)
│   └── app/src/main/java/com/coninote/app/
│       └── BlockEditorController.kt
└── scripts/
    └── coninote-watch.sh      # Optional Linux SSH directory watcher
```

## Build & Run

### Windows (Rust MSVC toolchain)

```powershell
cargo build --release -p coninote-win
cargo test -p coninote-core
.\target\release\coninote.exe
```

Or run `build_win.bat`, which builds the desktop app and runs the core tests.

### Windows Installer (NSIS)

The NSIS script lives in `installer/coninote.nsi` (with `installer/coninote.ico`). Build the release exe, run the core tests and package the installer with:

```powershell
.\build_installer.bat
```

This requires `makensis` on `PATH` (or set `NSIS_MAKENSIS` to its full path, e.g. `D:\soft\NSIS\makensis.exe`). The output is `dist\ConiNote-Setup-0.1.0.exe`.
The installer per-user into `%LOCALAPPDATA%\Programs\ConiNote`, creates Desktop and Start Menu shortcuts, registers an uninstaller under `HKCU`, and supports silent install/uninstall (`/S`, `/D=<dir>`).

### Android (Kotlin + Rust JNI via Gradle + NDK)

Open `android/` in Android Studio (or run Gradle with Android SDK `35` and NDK `27.2.12479018`). The `buildRustJni` Gradle task runs `cargo build --release -p coninote-jni` for `arm64-v8a` and `x86_64` and copies `libconinote_jni.so` into the APK:

```bash
cd android
gradle assembleDebug
```

Requires the Rust targets `aarch64-linux-android` and `x86_64-linux-android`:

```bash
rustup target add aarch64-linux-android x86_64-linux-android
```
