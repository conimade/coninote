# 问题记录：笔记标题不支持局部文字颜色/背景色

## 现象
- **环境**：Android / Windows 桌面端 ConiNote，共享核心 `coninote-core`。
- **复现步骤**：
  1. 新建或打开一条已有笔记，进入编辑页。
  2. 对正文选中部分文字，可以设置文字颜色和背景颜色。
  3. 尝试对笔记标题（或笔记列表页的标题）选中部分文字，设置文字颜色/背景颜色。
- **预期结果**：标题与正文一样，支持对选中的局部文字设置文字颜色与背景颜色，并在编辑页和列表页按富文本渲染；保存、同步、重启后样式不丢失。
- **实际结果**：标题只支持纯文本编辑与显示，颜色/背景色无法应用到标题；列表页标题同样只显示纯文本。

## 原因
- **根本原因**：
  1. 标题在 `Note.title`、`BlockDocument.title`、正文首行 `# <title>` 之间传递时被当作纯文本处理，未接入既有的内联 Markdown 富文本解析/序列化链路。
  2. Android 标题编辑器 `HeaderHolder` 仅把 `title` 原样写入 `EditText`，文本变化时直接把可见文本回写 `title`；自定义跨块选区 `docSelectionRanges` 排除了标题块 `-1`。
  3. Windows 标题布局/编辑缓冲/命中测试均使用纯文本 `doc.title`，跨块选区样式与删除也跳过了标题块 `-1`；列表页通过 `draw_text` 绘制纯文本标题，排序与 `split_note` 也未剥离 `[color]`/`[bg]` 等标记。
- **代码定位**：
  - `crates/coninote-core/src/block_doc.rs`：`BlockDocument::from_markdown` 标题解析、`truncate_inline_markdown`
  - `crates/coninote-core/src/note.rs`：`derive_title_from_body`
  - `crates/coninote-core/src/note_store.rs`：`list_notes` / `find_note_by_title`
  - `crates/coninote-core/src/app_engine.rs`：`render_note_html`
  - `android/app/src/main/java/com/coninote/app/BlockEditorController.kt`：`HeaderHolder`、`docSelectionRanges`、`forEachDocSelectionRange`、`selectableText`、`deleteCurrentSelection`、`insertPastedTextAtPoint`
  - `android/app/src/main/java/com/coninote/app/MainActivity.kt`：`buildNoteRow`、`splitNoteBody`、排序/弹窗/复制分享
  - `crates/coninote-win/src/ui_block_editor.rs`：`ensure_title_layout`、`load_buf_from_doc`、`sync_buf_to_doc`、`apply_doc_selection_style`、`apply_selection_style`、`delete_doc_selection`、`block_plain_u16`
  - `crates/coninote-win/src/main.rs` / `ui_common.rs`：列表标题绘制、排序、`split_note`
- **复现验证**：核心新增回归测试 `test_rich_title_inline_roundtrip_and_legacy_compat` 验证了标题内联 Markdown 往返、旧纯文本标题兼容、按可见文本截断以及去标签搜索；Android `gradle assembleDebug` 与 Windows `cargo check --workspace` / `cargo build --release -p coninote-win` 均通过。

## 修复
- **修复方案**：复用正文已有的内联 Markdown 富文本机制，不新增 frontmatter 字段：
  - 标题以 `[color=#RRGGBB]...[/color]`、`[bg=#RRGGBB]...[/bg]` 等既有内联标记保存在 `Note.title` / `BlockDocument.title` / 正文 `# <title>` 中。
  - 所有展示、搜索、排序、复制、导出、弹窗和 HTML 渲染路径统一转为可见纯文本。
  - 编辑页将标题接入与正文一致的 `parse_inline` ↔ 可编辑样式缓冲区双向转换；颜色/背景色/字号/加粗等样式工具栏与跨块选区均支持标题块。
  - 列表页按富文本 Span / StyledText 渲染标题文字色与背景色。
- **改动点**：
  - 核心：`from_markdown` 保留标题内联标记；新增 `truncate_inline_markdown` 按可见纯文本截断并保持标签闭合；`derive_title_from_body`、搜索匹配、渲染标题纯文本化。
  - Android：`BlockEditorController` 标题编辑器改为 `BlockMarkdown.buildEditable/serialize`，补齐标题自定义选区、原生选区格式化、粘贴/删除/全选/复制纯文本；`MainActivity` 列表标题使用 `SPANNABLE` 富文本渲染，排序/搜索/分享/删除/操作表均使用 `plainNoteTitle` / `plainInline`。
  - Windows：`ui_block_editor` 标题缓冲区、布局、保存、命中测试、选区样式、删除均切换到 `StyledText` 与 Markdown 互转；`inline_target_ok` 支持 `TARGET_TITLE`；列表标题新增富文本绘制 `draw_note_list_title`；排序与 `split_note` 使用核心 `inline_to_plain`。
- **边界处理**：
  - 旧版纯文本标题保持可读，缺省仍回退 `"New Note"`。
  - 旧版本客户端会看到标题中的原始内联标签，这是跨版本兼容性边界；新版加载旧纯文本标题行为不变。
  - 标题中的 Markdown 特殊字符经序列化会转义，展示/搜索/复制统一去转义，避免可见文本变化。
  - 数据契约未新增字段，不涉及破坏性迁移；保存仍走原有原子写入与同步通道。

## 回归验证
- **自动化测试**：`cargo test -p coninote-core` 全部通过（含新增 `test_rich_title_inline_roundtrip_and_legacy_compat`）；`cargo check --workspace` 通过。
- **构建与编译**：`cargo build --release -p coninote-win` 通过；`cd android && gradle assembleDebug` 通过。
- **手动验证步骤**：
  1. Android / Windows 编辑页长按选中标题局部文字，设置文字颜色与背景色，确认仅选中部分变色。
  2. 返回笔记列表，确认某条笔记标题对应局部文字颜色/背景色正确渲染，单行省略不溢出。
  3. 重启应用并触发 LAN 同步，确认标题样式保留且 Windows / Android 两端显示一致。
  4. 对含富文本标题的笔记执行按标题排序、搜索、复制、分享与删除确认，确认操作文本为纯文本且无标签泄露。
