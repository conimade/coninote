use coninote_core::*;
use std::time::Duration;

#[test]
fn test_json() {
    let mut o = Json::object();
    o["hello"] = Json::from("world");
    o["num"] = Json::from(42i64);
    o["flag"] = Json::from(true);
    o["arr"] = Json::array();
    o["arr"].push_back(Json::from("a"));
    o["arr"].push_back(Json::from("b"));
    let raw = o.dump();
    let (p, ok) = Json::parse(&raw);
    assert!(ok);
    assert_eq!(p.at("hello").as_str(), "world");
    assert_eq!(p.at("num").as_i64_or(0), 42);
    assert!(p.at("flag").as_bool_or(false));
    assert_eq!(p.at("arr").as_array().len(), 2);
}

#[test]
fn test_note_markdown_frontmatter_and_helpers() {
    let mut n = Note::new();
    n.id = "note-1".to_string();
    n.title = "Quantum Notes".to_string();
    n.folder = "Study".to_string();
    n.pinned = true;
    n.body = "# Quantum Notes\n- [ ] Read chapter 1\n- [x] Solve $E = mc^2$\nSee [[Linear Algebra]] #physics #latex".to_string();
    n.tags = extract_tags(&n.body);
    assert_eq!(n.tags.len(), 2);

    let links = extract_wiki_links(&n.body);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0], "Linear Algebra");

    let md = serialize_note_markdown(&n);
    let mut parsed = parse_note_markdown(&md, "fallback");
    assert_eq!(parsed.id, "note-1");
    assert!(parsed.pinned);
    assert_eq!(parsed.folder, "Study");
    assert_eq!(parsed.title, "Quantum Notes");

    assert!(toggle_checklist_item(&mut parsed.body, 0));
    assert!(parsed.body.contains("- [x] Read chapter 1"));
}

#[test]
fn test_latex_and_markdown_render() {
    let html = render_markdown_to_html(
        "# Title\nInline $x^2 + \\alpha$ and:\n$$\n\\frac{a+b}{c} = \\sqrt{x}\n$$\n- [x] Done\n- [ ] Todo",
        "Title",
        &RenderOptions::default(),
    );
    assert!(html.contains("math-inline"));
    assert!(html.contains("math-block"));
    assert!(html.contains("m-frac"));
    assert!(html.contains("m-sqrt"));
    assert!(html.contains("α"));
    assert!(html.contains("check-item checked"));
}

#[test]
fn test_crdt_and_three_way_merge() {
    let base = "Line 1\nLine 2\nLine 3";
    let local = "Line 1 (Windows edit)\nLine 2\nLine 3";
    let remote = "Line 1\nLine 2\nLine 3 (Android edit)";
    let merged = three_way_merge(base, local, remote, 2, "win", 2, "android");
    assert_eq!(merged, "Line 1 (Windows edit)\nLine 2\nLine 3 (Android edit)");

    let op = compute_edit_op(
        "n1",
        "Hello world",
        "Hello ConiNote world",
        "win",
        "WinPC",
        "windows",
        1,
        2,
        100,
    );
    assert_eq!(apply_edit_op("Hello world", &op), "Hello ConiNote world");
    let op_json = edit_op_to_json(&op);
    let decoded = json_to_edit_op(&op_json).expect("decode edit op");
    assert_eq!(apply_edit_op("Hello world", &decoded), "Hello ConiNote world");
}

#[test]
fn test_block_document_roundtrip_and_editing() {
    let md = "# Demo Note\n\nHello **bold** *italic* ~~strike~~ \x60inline\x60 $x^2$ [[Wiki]] #tag\n\n## Section\n\n- [ ] Todo one\n- [x] Done\n- Bullet\n1. First\n2. Second\n> Quote line 1\n> Quote line 2\n\n\x60\x60\x60cpp\nint main() { return 0; }\n\x60\x60\x60\n\n$$\n\\frac{a}{b} = \\sqrt{x}\n$$\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n---\n\n![pic](attachments/photo.png)\n";
    let doc = BlockDocument::from_markdown(md);
    assert_eq!(doc.title, "Demo Note");
    assert!(!doc.blocks.is_empty());
    let mut has_code = false;
    let mut has_math = false;
    let mut has_table = false;
    let mut has_image = false;
    let mut has_todo = false;
    for b in &doc.blocks {
        if b.block_type == BlockType::Code {
            has_code = true;
            assert_eq!(b.language, "cpp");
        }
        if b.block_type == BlockType::Math {
            has_math = true;
            assert!(b.text.contains("\\frac"));
        }
        if b.block_type == BlockType::Table {
            has_table = true;
            assert_eq!(b.headers.len(), 2);
            assert_eq!(b.rows.len(), 1);
        }
        if b.block_type == BlockType::Image {
            has_image = true;
            assert_eq!(b.src, "attachments/photo.png");
        }
        if b.block_type == BlockType::Todo {
            has_todo = true;
        }
    }
    assert!(has_code && has_math && has_table && has_image && has_todo);

    let out = doc.to_markdown();
    let doc2 = BlockDocument::from_markdown(&out);
    assert_eq!(doc2.title, doc.title);
    assert_eq!(doc2.blocks.len(), doc.blocks.len());
    assert_eq!(doc2.to_markdown(), out);

    let runs = BlockDocument::parse_inline("**b** *i* ~~s~~ \x60c\x60 $m$ [[W]] #t [l](https://x)");
    let mut rb = false;
    let mut ri = false;
    let mut rs = false;
    let mut rc = false;
    let mut rm = false;
    let mut rw = false;
    let mut rt = false;
    let mut rl = false;
    for r in &runs {
        if r.bold && r.text == "b" { rb = true; }
        if r.italic && r.text == "i" { ri = true; }
        if r.strike && r.text == "s" { rs = true; }
        if r.code && r.text == "c" { rc = true; }
        if r.math && r.text == "m" { rm = true; }
        if r.wiki && r.text == "W" { rw = true; }
        if r.tag && r.text == "#t" { rt = true; }
        if r.link && r.href == "https://x" && r.text == "l" { rl = true; }
    }
    assert!(rb && ri && rs && rc && rm && rw && rt && rl);
    assert_eq!(
        BlockDocument::serialize_inline(&runs),
        "**b** *i* ~~s~~ \x60c\x60 $m$ [[W]] #t [l](https://x)"
    );

    let styled_md = "[size=22][bg=#FFFF00][color=#FF0000]**注意**[/color][/bg][/size] tail";
    let styled_runs = BlockDocument::parse_inline(styled_md);
    assert_eq!(styled_runs.len(), 2);
    assert!(styled_runs[0].bold);
    assert_eq!(styled_runs[0].text, "注意");
    assert_eq!(styled_runs[0].color, "#FF0000");
    assert_eq!(styled_runs[0].bg, "#FFFF00");
    assert_eq!(styled_runs[0].font_size, 22);
    assert!(styled_runs[1].color.is_empty() && styled_runs[1].bg.is_empty() && styled_runs[1].font_size == 0);
    assert_eq!(BlockDocument::serialize_inline(&styled_runs), styled_md);
    assert_eq!(BlockDocument::inline_to_plain(styled_md), "注意 tail");
    // Legacy plain markdown keeps default style fields.
    let legacy = BlockDocument::parse_inline("plain **bold**");
    assert!(legacy.iter().all(|r| r.color.is_empty() && r.bg.is_empty() && r.font_size == 0));

    assert_eq!(BlockDocument::detect_shortcut("# ").block_type, BlockType::Heading1);
    assert_eq!(BlockDocument::detect_shortcut("## ").block_type, BlockType::Heading2);
    assert_eq!(BlockDocument::detect_shortcut("- ").block_type, BlockType::Bullet);
    assert_eq!(BlockDocument::detect_shortcut("1. ").block_type, BlockType::Numbered);
    assert_eq!(BlockDocument::detect_shortcut("> ").block_type, BlockType::Quote);
    let todo_sc = BlockDocument::detect_shortcut("- [x] ");
    assert!(todo_sc.matched && todo_sc.block_type == BlockType::Todo && todo_sc.checked);

    let mut ed = BlockDocument::new();
    ed.set_title("T");
    let i = ed.insert_block(0, BlockType::Paragraph, "hello");
    assert_eq!(i, 0);
    assert_eq!(ed.blocks.len(), 1);
    ed.set_text(0, "hello world");
    assert_eq!(ed.blocks[0].text, "hello world");
    assert!(ed.undo());
    assert_eq!(ed.blocks[0].text, "hello");
    assert!(ed.redo());
    assert_eq!(ed.blocks[0].text, "hello world");
    let ni = ed.split_block(0, "hello", "world");
    assert_eq!(ni, 1);
    assert_eq!(ed.blocks.len(), 2);
    assert!(ed.merge_blocks(0, 1, "helloworld"));
    assert_eq!(ed.blocks.len(), 1);
    assert_eq!(ed.blocks[0].text, "helloworld");
    assert!(ed.undo());
    assert_eq!(ed.blocks.len(), 2);
    ed.set_type(0, BlockType::Table);
    ed.set_table_cell(0, 0, 0, "H", true);
    assert!(ed.add_table_column(0));
    assert!(ed.add_table_row(0));
    assert_eq!(ed.blocks[0].headers.len(), 2);
    assert_eq!(ed.blocks[0].rows.len(), 1);
    assert!(ed.set_table_cell(0, 0, 1, "cell", false));
    assert_eq!(ed.blocks[0].rows[0][1], "cell");
}

#[test]
fn test_realtime_tcp_sync_between_two_engines() {
    fn wait_until(timeout_ms: u64, cond: impl Fn() -> bool) -> bool {
        let start = std::time::Instant::now();
        loop {
            if cond() {
                return true;
            }
            if start.elapsed().as_millis() as u64 >= timeout_ms {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    let dir_a = std::env::temp_dir().join("coninote_test_a");
    let dir_b = std::env::temp_dir().join("coninote_test_b");
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);

    let win_app = AppEngine::new(&dir_a.to_string_lossy(), 0);
    let android_app = AppEngine::new(&dir_b.to_string_lossy(), 0);
    win_app.lan().set_discovery_enabled(false);
    android_app.lan().set_discovery_enabled(false);
    assert!(win_app.start());
    assert!(android_app.start());

    let port_b = android_app.lan().listen_port();
    assert!(win_app.connect_peer("127.0.0.1", port_b));
    std::thread::sleep(Duration::from_millis(300));

    let created = win_app.create_note("Work", "Shared Live Note", "# Shared Live Note\n\nStart");
    assert!(wait_until(3000, || android_app.store().get_note(&created.id).is_some()));

    let on_android = android_app.store().get_note(&created.id);
    assert!(on_android.is_some());
    let on_android = on_android.unwrap();
    assert_eq!(on_android.title, "Shared Live Note");

    assert!(win_app.update_note_body_realtime(
        &created.id,
        "# Shared Live Note\n\nStart + Windows live edit",
        -1,
        -1
    ));
    assert!(wait_until(3000, || android_app
        .store()
        .get_note(&created.id)
        .map(|n| n.body.contains("Windows live edit"))
        .unwrap_or(false)));
    let on_android = android_app.store().get_note(&created.id).unwrap();
    assert!(on_android.body.contains("Windows live edit"));

    android_app.set_auto_sync(false);
    assert!(win_app.update_note_body_realtime(
        &created.id,
        "# Shared Live Note\n\nPaused test edit",
        -1,
        -1
    ));
    std::thread::sleep(Duration::from_millis(250));
    let on_android = android_app.store().get_note(&created.id).unwrap();
    assert!(!on_android.body.contains("Paused test edit"));

    win_app.stop();
    android_app.stop();
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn test_utf8_multibyte_parsing_and_edits_no_panic() {
    // Mixed 1/2/3/4-byte UTF-8 used to make extract_tags slice inside a char.
    let body = "# 笔记 🎉\n封面é中文\n- [ ] 待办事项 ✅\n#标签 #中文标签 #rust #🚀tag\n![图](attachments/图片é.png)\n[链接](https://example.com/路径)\n[[中文 笔记]] <div>中</div>";
    let raw = format!(
        "---\nid: \"u1\"\ntitle: \"中文标题 é🎉 \\\"引号\\\" \\\\\"\nfolder: \"学习\"\n---\n{}",
        body
    );
    let n = parse_note_markdown(&raw, "fallback");
    assert_eq!(n.id, "u1");
    assert_eq!(n.title, "中文标题 é🎉 \"引号\" \\");
    assert_eq!(n.folder, "学习");
    let tags = extract_tags(body);
    assert!(tags.iter().any(|t| t == "标签"), "tags: {:?}", tags);
    assert!(tags.iter().any(|t| t == "中文标签"), "tags: {:?}", tags);
    assert!(tags.iter().any(|t| t == "🚀tag"), "tags: {:?}", tags);
    assert!(extract_attachments(body).iter().any(|a| a == "图片é.png"));
    assert_eq!(extract_wiki_links(body), vec!["中文 笔记".to_string()]);
    assert!(!extract_snippet(body, 10).is_empty());
    assert!(!derive_title_from_body(body, "x").is_empty());
    let html = render_markdown_to_html(body, "标题", &RenderOptions::default());
    assert!(html.contains("中文标签"));
    // Directly exercise byte offsets where i+3 lands mid-character.
    let _ = extract_tags("é中🎉```");
    let _ = extract_tags("aé中");
    let mut md = "é中".to_string();
    assert!(!toggle_checklist_item(&mut md, 0));

    // CRDT edit ops over multi-byte characters sharing leading UTF-8 bytes.
    let op = compute_edit_op("n", "中", "串", "a", "A", "android", 1, 2, 1);
    assert_eq!(apply_edit_op("中", &op), "串");
    let op2 = compute_edit_op("n", "A中", "B串", "a", "A", "android", 1, 2, 1);
    assert_eq!(apply_edit_op("A中", &op2), "B串");
    let op3 = compute_edit_op("n", "…", "¦", "a", "A", "android", 1, 2, 1);
    assert_eq!(apply_edit_op("…", &op3), "¦");
    let op4 = compute_edit_op(
        "n",
        "# 标题\n你好世界",
        "# 标题\n你好 Rust 世界",
        "win",
        "W",
        "windows",
        1,
        2,
        1,
    );
    assert_eq!(apply_edit_op("# 标题\n你好世界", &op4), "# 标题\n你好 Rust 世界");
}
#[test]
fn test_chinese_tags_and_punctuation() {
    let body = "测试中文tag #测试中文tag #中文，后面。 #tag！ #标签 #另一个 【#括号】 (#圆括号)";
    let tags = extract_tags(body);
    assert_eq!(
        tags,
        vec![
            "测试中文tag".to_string(),
            "中文".to_string(),
            "tag".to_string(),
            "标签".to_string(),
            "另一个".to_string(),
            "括号".to_string(),
            "圆括号".to_string()
        ],
        "tags: {:?}",
        tags
    );
    let runs = BlockDocument::parse_inline("#中文，后面 #测试中文tag");
    let tag_runs: Vec<&str> = runs
        .iter()
        .filter(|r| r.tag)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(tag_runs, vec!["#中文", "#测试中文tag"]);
    let html = render_markdown_to_html("#中文，后面 #测试中文tag", "T", &RenderOptions::default());
    assert!(html.contains("<span class=\"tag-pill\">#中文</span>"));
    assert!(html.contains("<span class=\"tag-pill\">#测试中文tag</span>"));
    // Round-trip through markdown keeps the trailing punctuation outside the tag.
    let doc = BlockDocument::from_markdown("段落 #中文，后面 #测试中文tag");
    let md = doc.to_markdown();
    let runs2 = BlockDocument::parse_inline(md.trim());
    assert!(runs2.iter().any(|r| r.tag && r.text == "#中文"));
    assert!(runs2.iter().any(|r| !r.tag && r.text.contains("，")));
}

#[test]
fn test_pretty_latex() {
    assert_eq!(pretty_latex("z_{n+1} = z_n^2 + c"), "zₙ₊₁ = zₙ² + c");
    assert_eq!(
        pretty_latex("D = \\frac{\\log N}{\\log (1/r)}"),
        "D = (log N)/(log (1/r))"
    );
    let p = pretty_latex("\\left( \\frac{\\sqrt{x+1}}{\\log N} \\right)");
    assert!(!p.contains("≤ft"), "left corrupted: {}", p);
    assert!(p.contains("√(x+1)"), "sqrt: {}", p);
    assert!(p.contains("(√(x+1))/(log N)"), "frac: {}", p);
    let f = pretty_latex("f(x) = \\int_{-\\infty}^{\\infty} e^{-x^2} dx = \\sqrt{\\pi}");
    assert!(!f.contains('\\'), "backslash left: {}", f);
    assert!(f.contains("∫"), "int: {}", f);
    assert!(f.contains("√(π)"), "sqrt pi: {}", f);
    assert!(f.contains("e^("), "nested sup: {}", f);
    assert_eq!(pretty_latex("\\frac{\\frac{a}{b}}{c}"), "((a)/(b))/(c)");
    assert_eq!(pretty_latex("\\sqrt[3]{x}"), "³√(x)");
    assert_eq!(pretty_latex("\\vec{v} \\cdot \\hat{x}"), "v⃗ · x̂");
    assert_eq!(pretty_latex("\\text{速度} = \\frac{d}{t}"), "速度 = (d)/(t)");
    assert_eq!(pretty_latex("x^2 + y^{n+1}"), "x² + yⁿ⁺¹");
    assert_eq!(pretty_latex("\\left\\{ a \\right\\}"), "{ a }");
}

#[test]
fn test_lan_sync_transfers_attachments() {
    let dir_a = std::env::temp_dir().join("coninote_att_test_a");
    let dir_b = std::env::temp_dir().join("coninote_att_test_b");
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
    let app_a = AppEngine::new(&dir_a.to_string_lossy(), 0);
    let app_b = AppEngine::new(&dir_b.to_string_lossy(), 0);
    app_a.lan().set_discovery_enabled(false);
    app_b.lan().set_discovery_enabled(false);
    assert!(app_a.start());
    assert!(app_b.start());
    let port_b = app_b.lan().listen_port();
    assert!(app_a.connect_peer("127.0.0.1", port_b));
    std::thread::sleep(Duration::from_millis(300));

    let bytes: Vec<u8> = (0u8..=255u8).cycle().take(4096).collect();
    assert!(app_a.store().write_attachment_bytes("photo_test.png", &bytes));
    let n = app_a.create_note("Notes", "With Image", "# With Image\n\n![pic](attachments/photo_test.png)");
    app_a.lan().broadcast_note_snapshot(&n);
    let mut got = false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if app_b.store().read_attachment_bytes("photo_test.png").as_deref() == Some(bytes.as_slice()) {
            got = true;
            break;
        }
    }
    assert!(got, "attachment did not sync over LAN");
    // Also verify pulling a note (request_note path) carries the attachment.
    assert!(app_b.store().write_attachment_bytes("order.bin", b"abc"));
    let n2 = app_b.create_note("Notes", "From B", "# From B\n\n![p](attachments/order.bin)");
    let _ = n2;
    app_b.lan().broadcast_note_snapshot(&app_b.store().get_note(&n2.id).unwrap());
    let mut got2 = false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if app_a.store().read_attachment_bytes("order.bin").as_deref() == Some(b"abc".as_slice()) {
            got2 = true;
            break;
        }
    }
    assert!(got2, "attachment from second device did not sync");
    app_a.stop();
    app_b.stop();
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn test_lan_sync_same_clock_large_attachment_does_not_stall() {
    fn wait_until(timeout_ms: u64, cond: impl Fn() -> bool) -> bool {
        let start = std::time::Instant::now();
        loop {
            if cond() {
                return true;
            }
            if start.elapsed().as_millis() as u64 >= timeout_ms {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    let suffix = format!("{}_{}", std::process::id(), coninote_core::now_epoch_ms());
    let dir_a = std::env::temp_dir().join(format!("coninote_big_att_a_{}", suffix));
    let dir_b = std::env::temp_dir().join(format!("coninote_big_att_b_{}", suffix));
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
    let app_a = AppEngine::new_with_device_name(&dir_a.to_string_lossy(), 0, Some("BigAttA"));
    let app_b = AppEngine::new_with_device_name(&dir_b.to_string_lossy(), 0, Some("BigAttB"));
    app_a.lan().set_discovery_enabled(false);
    app_b.lan().set_discovery_enabled(false);
    assert!(app_a.start());
    assert!(app_b.start());

    let bytes: Vec<u8> = vec![7u8; 2 * 1024 * 1024];
    assert!(app_a.store().write_attachment_bytes("big.bin", &bytes));
    assert!(app_b.store().write_attachment_bytes("big.bin", &bytes));
    let n = app_a.create_note("Notes", "Big Att", "# Big Att\n\n![b](attachments/big.bin)");
    assert!(app_b.store().save_note(&n, false));

    let port_b = app_b.lan().listen_port();
    assert!(app_a.connect_peer("127.0.0.1", port_b));

    // Give both peers time to exchange note lists (same-clock note with a large
    // attachment). Before the fix both readers blocked writing attachment_data
    // simultaneously and the connection was torn down after the write timeout.
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let created = app_a.create_note("Work", "After Big", "# After Big\n\nhello");
    assert!(
        wait_until(5000, || app_b.store().get_note(&created.id).is_some()),
        "sync stalled after exchanging a large attachment"
    );
    app_a.stop();
    app_b.stop();
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn test_rich_title_inline_roundtrip_and_legacy_compat() {
    // Rich inline styling in the title must survive BlockDocument round-trips.
    let md = "# [color=#FF0000]Red[/color] and [bg=#FFF3B0]marked[/bg] tail\n\nBody text";
    let doc = BlockDocument::from_markdown(md);
    assert_eq!(
        doc.title,
        "[color=#FF0000]Red[/color] and [bg=#FFF3B0]marked[/bg] tail"
    );
    assert_eq!(
        BlockDocument::inline_to_plain(&doc.title),
        "Red and marked tail"
    );
    let out = doc.to_markdown();
    assert!(out.starts_with("# [color=#FF0000]Red[/color] and [bg=#FFF3B0]marked[/bg] tail\n"));
    let doc2 = BlockDocument::from_markdown(&out);
    assert_eq!(doc2.title, doc.title);
    assert_eq!(doc2.to_markdown(), out);

    // Legacy plain titles remain unchanged.
    let legacy = BlockDocument::from_markdown("# C# Notes [WIP]\n\nBody");
    assert_eq!(legacy.title, "C# Notes [WIP]");
    assert_eq!(legacy.to_markdown(), "# C# Notes [WIP]\n\nBody\n");

    // derive_title_from_body preserves title markup for persistence and
    // truncates by visible text without cutting tags.
    let styled = derive_title_from_body(
        "# [color=#FF0000]Hello[/color] World\n\nrest",
        "New Note",
    );
    assert_eq!(styled, "[color=#FF0000]Hello[/color] World");
    let long = format!("# [color=#FF0000]{}[/color]\n", "a".repeat(120));
    let derived = derive_title_from_body(&long, "New Note");
    let plain = BlockDocument::inline_to_plain(&derived);
    assert_eq!(plain.len(), 80);
    assert!(derived.contains("[color=#FF0000]"));
    assert!(derived.ends_with("[/color]"));

    // Search and title lookup ignore inline styling tags.
    let suffix = format!("rich_{}_{}", std::process::id(), now_epoch_ms());
    let dir = std::env::temp_dir().join(format!("coninote_{}", suffix));
    let _ = std::fs::remove_dir_all(&dir);
    let store = NoteStore::new(&dir.to_string_lossy());
    let mut n = store.create_note("Notes", "", "# Title\n\nplain body");
    n.title = "[color=#FF0000]Crimson[/color] Title".to_string();
    assert!(store.save_note(&n, false));
    assert_eq!(store.list_notes("All Notes", "", "crimson", false).len(), 1);
    assert_eq!(store.list_notes("All Notes", "", "ff0000", false).len(), 0);
    assert!(store.find_note_by_title("crimson title").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
