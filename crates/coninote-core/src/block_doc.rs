use crate::json::Json;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockType {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    Numbered,
    Todo,
    Quote,
    Code,
    Divider,
    Image,
    Table,
    Math,
}

pub fn block_type_name(t: BlockType) -> &'static str {
    match t {
        BlockType::Paragraph => "paragraph",
        BlockType::Heading1 => "heading1",
        BlockType::Heading2 => "heading2",
        BlockType::Heading3 => "heading3",
        BlockType::Bullet => "bullet",
        BlockType::Numbered => "numbered",
        BlockType::Todo => "todo",
        BlockType::Quote => "quote",
        BlockType::Code => "code",
        BlockType::Divider => "divider",
        BlockType::Image => "image",
        BlockType::Table => "table",
        BlockType::Math => "math",
    }
}

pub fn block_type_from_name(name: &str) -> BlockType {
    match name {
        "heading1" | "h1" => BlockType::Heading1,
        "heading2" | "h2" => BlockType::Heading2,
        "heading3" | "h3" => BlockType::Heading3,
        "bullet" | "bulleted" => BlockType::Bullet,
        "numbered" | "ordered" => BlockType::Numbered,
        "todo" | "checklist" => BlockType::Todo,
        "quote" | "blockquote" => BlockType::Quote,
        "code" | "codeblock" => BlockType::Code,
        "divider" | "hr" => BlockType::Divider,
        "image" | "photo" => BlockType::Image,
        "table" => BlockType::Table,
        "math" | "mathblock" => BlockType::Math,
        _ => BlockType::Paragraph,
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Block {
    pub block_type: BlockType,
    pub text: String,
    pub checked: bool,
    pub indent: i32,
    pub language: String,
    pub src: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Default for BlockType {
    fn default() -> Self {
        BlockType::Paragraph
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct InlineRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub color: String,
    pub bg: String,
    pub font_size: i32,
    pub code: bool,
    pub link: bool,
    pub href: String,
    pub wiki: bool,
    pub tag: bool,
    pub math: bool,
    pub image: bool,
    pub src: String,
}

#[derive(Debug, Clone)]
pub struct MarkdownShortcut {
    pub matched: bool,
    pub block_type: BlockType,
    pub checked: bool,
    pub consumed: usize,
}

impl Default for MarkdownShortcut {
    fn default() -> Self {
        MarkdownShortcut {
            matched: false,
            block_type: BlockType::Paragraph,
            checked: false,
            consumed: 0,
        }
    }
}

fn trim_copy(s: &str) -> &str {
    let b = s.as_bytes();
    let mut a = 0usize;
    let mut z = b.len();
    while a < z && b[a].is_ascii_whitespace() {
        a += 1;
    }
    while z > a && b[z - 1].is_ascii_whitespace() {
        z -= 1;
    }
    &s[a..z]
}

fn lower_copy(s: &str) -> String {
    s.to_ascii_lowercase()
}

fn is_md_punct(c: u8) -> bool {
    b"\\\x60*_{}[]()#+-.!~|$>".contains(&c)
}

pub(crate) fn valid_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn parse_style_tag(s: &str, i: usize) -> Option<(&'static str, String, usize)> {
    let rest = s.get(i..)?;
    let (tag, prefix) = if rest.starts_with("[color=") {
        ("color", "[color=".len())
    } else if rest.starts_with("[bg=") {
        ("bg", "[bg=".len())
    } else if rest.starts_with("[size=") {
        ("size", "[size=".len())
    } else {
        return None;
    };
    let close = rest[prefix..].find(']')? + prefix;
    let raw = &rest[prefix..close];
    let value = if tag == "size" {
        let n: i32 = raw.parse().ok()?;
        if !(8..=96).contains(&n) {
            return None;
        }
        n.to_string()
    } else {
        if !valid_hex_color(raw) {
            return None;
        }
        raw.to_ascii_uppercase()
    };
    Some((tag, value, i + close + 1))
}

fn is_space_char(c: u8) -> bool {
    c.is_ascii_whitespace()
}

fn escape_md_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if c == '\\' || c == '\x60' || c == '*' || c == '_' || c == '~'
            || c == '[' || c == ']' || c == '$' || c == '#' || c == '|' || c == '>'
        {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn runs_compatible(a: &InlineRun, b: &InlineRun) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.strike == b.strike
        && a.color == b.color
        && a.bg == b.bg
        && a.font_size == b.font_size
        && a.code == b.code
        && a.link == b.link
        && a.href == b.href
        && a.wiki == b.wiki
        && a.tag == b.tag
        && a.math == b.math
        && a.image == b.image
        && a.src == b.src
}

fn is_leaf_run(r: &InlineRun) -> bool {
    r.code || r.wiki || r.tag || r.math || r.image
}

fn push_text_run(out: &mut Vec<InlineRun>, style: &InlineRun, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut run = style.clone();
    run.text = text.to_string();
    if let Some(last) = out.last_mut() {
        if runs_compatible(last, &run) && !is_leaf_run(last) && !is_leaf_run(&run) {
            last.text.push_str(text);
            return;
        }
    }
    out.push(run);
}

fn push_leaf_run(out: &mut Vec<InlineRun>, run: InlineRun) {
    if run.text.is_empty() && !run.image {
        return;
    }
    if let Some(last) = out.last() {
        if runs_compatible(last, &run) && last.text == run.text {
            return;
        }
    }
    out.push(run);
}

fn valid_emphasis_inner(inner: &str) -> bool {
    if inner.is_empty() {
        return false;
    }
    let b = inner.as_bytes();
    if is_space_char(b[0]) || is_space_char(b[b.len() - 1]) {
        return false;
    }
    !inner.contains('\n')
}

fn parse_inline_rec(s: &str, style: &InlineRun, out: &mut Vec<InlineRun>, depth: i32) {
    if depth > 12 {
        push_text_run(out, style, s);
        return;
    }
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        let c = b[i];
        if c == b'\\' && i + 1 < n && is_md_punct(b[i + 1]) {
            i += 1;
            let ch = b[i] as char;
            push_text_run(out, style, &ch.to_string());
            i += 1;
            continue;
        }
        if c == b'\x60' {
            if let Some(rel) = s[i + 1..].find('\x60') {
                let e = i + 1 + rel;
                if e > i + 1 {
                    let mut run = style.clone();
                    run.code = true;
                    run.text = s[i + 1..e].to_string();
                    push_leaf_run(out, run);
                    i = e + 1;
                    continue;
                }
            }
        }
        if c == b'$' && i + 1 < n && b[i + 1] != b'$' {
            if let Some(rel) = s[i + 1..].find('$') {
                let e = i + 1 + rel;
                if e > i + 1 {
                    let expr = &s[i + 1..e];
                    if !trim_copy(expr).is_empty() {
                        let mut run = style.clone();
                        run.math = true;
                        run.text = expr.to_string();
                        push_leaf_run(out, run);
                        i = e + 1;
                        continue;
                    }
                }
            }
        }
        if c == b'!' && i + 1 < n && b[i + 1] == b'[' {
            if let Some(r1) = s[i + 2..].find(']') {
                let close_alt = i + 2 + r1;
                if close_alt + 1 < n && b[close_alt + 1] == b'(' {
                    if let Some(r2) = s[close_alt + 2..].find(')') {
                        let close_src = close_alt + 2 + r2;
                        if close_src > close_alt + 2 {
                            let mut run = style.clone();
                            run.image = true;
                            run.text = s[i + 2..close_alt].to_string();
                            run.src = s[close_alt + 2..close_src].to_string();
                            push_leaf_run(out, run);
                            i = close_src + 1;
                            continue;
                        }
                    }
                }
            }
        }
        if c == b'[' {
            if let Some((tag, value, after)) = parse_style_tag(s, i) {
                let close_tag = format!("[/{}]", tag);
                if let Some(rel) = s[after..].find(&close_tag) {
                    let inner_end = after + rel;
                    let inner = &s[after..inner_end];
                    let mut st = style.clone();
                    match tag {
                        "color" => st.color = value,
                        "bg" => st.bg = value,
                        "size" => st.font_size = value.parse().unwrap_or(0),
                        _ => {}
                    }
                    parse_inline_rec(inner, &st, out, depth + 1);
                    i = inner_end + close_tag.len();
                    continue;
                }
            }
        }
        if c == b'[' && i + 1 < n && b[i + 1] == b'[' {
            if let Some(rel) = s[i + 2..].find("]]") {
                let e = i + 2 + rel;
                let target = trim_copy(&s[i + 2..e]).to_string();
                if !target.is_empty() {
                    let mut run = style.clone();
                    run.wiki = true;
                    run.text = target;
                    push_leaf_run(out, run);
                    i = e + 2;
                    continue;
                }
            }
        }
        if c == b'[' {
            if let Some(r1) = s[i + 1..].find(']') {
                let close_label = i + 1 + r1;
                if close_label + 1 < n && b[close_label + 1] == b'(' {
                    if let Some(r2) = s[close_label + 2..].find(')') {
                        let close_url = close_label + 2 + r2;
                        if close_url > close_label + 2 {
                            let label = &s[i + 1..close_label];
                            let url = trim_copy(&s[close_label + 2..close_url]).to_string();
                            if !label.is_empty() && !lower_copy(&url).starts_with("javascript:") {
                                let mut inner_style = style.clone();
                                inner_style.link = true;
                                inner_style.href = url;
                                parse_inline_rec(label, &inner_style, out, depth + 1);
                                i = close_url + 1;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        if c == b'*' && i + 2 < n && b[i + 1] == b'*' && b[i + 2] == b'*' {
            if let Some(rel) = s[i + 3..].find("***") {
                let e = i + 3 + rel;
                let inner = &s[i + 3..e];
                if valid_emphasis_inner(inner) {
                    let mut st = style.clone();
                    st.bold = true;
                    st.italic = true;
                    parse_inline_rec(inner, &st, out, depth + 1);
                    i = e + 3;
                    continue;
                }
            }
        }
        if (c == b'*' && i + 1 < n && b[i + 1] == b'*')
            || (c == b'_' && i + 1 < n && b[i + 1] == b'_')
        {
            let delim = if c == b'*' { "**" } else { "__" };
            if let Some(rel) = s[i + 2..].find(delim) {
                let e = i + 2 + rel;
                let inner = &s[i + 2..e];
                if valid_emphasis_inner(inner) {
                    let mut st = style.clone();
                    st.bold = true;
                    parse_inline_rec(inner, &st, out, depth + 1);
                    i = e + 2;
                    continue;
                }
            }
        }
        if c == b'~' && i + 1 < n && b[i + 1] == b'~' {
            if let Some(rel) = s[i + 2..].find("~~") {
                let e = i + 2 + rel;
                let inner = &s[i + 2..e];
                if valid_emphasis_inner(inner) {
                    let mut st = style.clone();
                    st.strike = true;
                    parse_inline_rec(inner, &st, out, depth + 1);
                    i = e + 2;
                    continue;
                }
            }
        }
        if (c == b'*' || c == b'_')
            && i + 1 < n
            && b[i + 1] != c
            && !is_space_char(b[i + 1])
        {
            let mut allowed = true;
            if c == b'_' && i > 0 && b[i - 1].is_ascii_alphanumeric() {
                allowed = false;
            }
            if allowed {
                let mut find = i + 1;
                let mut e: Option<usize> = None;
                while find < n {
                    if b[find] == c {
                        let prev_ch = b[find - 1];
                        let next_ch = if find + 1 < n { b[find + 1] } else { 0 };
                        if is_space_char(prev_ch) || next_ch == c {
                            find += 1;
                            continue;
                        }
                        if c == b'_' && next_ch != 0 && next_ch.is_ascii_alphanumeric() {
                            find += 1;
                            continue;
                        }
                        e = Some(find);
                        break;
                    }
                    find += 1;
                }
                if let Some(e) = e {
                    if e > i + 1 {
                        let inner = &s[i + 1..e];
                        if valid_emphasis_inner(inner) {
                            let mut st = style.clone();
                            st.italic = true;
                            parse_inline_rec(inner, &st, out, depth + 1);
                            i = e + 1;
                            continue;
                        }
                    }
                }
            }
        }
        if c == b'#'
            && crate::note::is_tag_boundary(if i == 0 { None } else { s[..i].chars().next_back() })
            && i + 1 < n
        {
            let mut j = i + 1;
            let mut tag_chars = s[j..].chars();
            while let Some(ch) = tag_chars.next() {
                if crate::note::is_tag_char(ch) {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > i + 1 {
                let mut run = style.clone();
                run.tag = true;
                run.text = s[i..j].to_string();
                push_leaf_run(out, run);
                i = j;
                continue;
            }
        }
        if c == b'\n' {
            push_text_run(out, style, "\n");
            i += 1;
            continue;
        }
        if c < 0x80 {
            push_text_run(out, style, &(c as char).to_string());
            i += 1;
        } else {
            let len = s[i..].chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
            push_text_run(out, style, &s[i..i + len]);
            i += len;
        }
    }
}

fn split_lines(s: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c == '\r' {
            continue;
        }
        if c == '\n' {
            lines.push(cur.clone());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    lines.push(cur);
    lines
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut s = trim_copy(line);
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    let sb = s.as_bytes();
    if !s.is_empty() && s.ends_with('|') && (sb.len() < 2 || sb[sb.len() - 2] != b'\\') {
        s = &s[..s.len() - 1];
    }
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            if c == '|' {
                cur.push('|');
            } else {
                cur.push('\\');
                cur.push(c);
            }
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '|' {
            cells.push(trim_copy(&cur).to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if esc {
        cur.push('\\');
    }
    cells.push(trim_copy(&cur).to_string());
    cells
}

fn is_table_separator_row(line: &str) -> bool {
    if !line.contains('|') {
        return false;
    }
    let cells = split_table_row(line);
    if cells.is_empty() {
        return false;
    }
    for c in &cells {
        let b = c.as_bytes();
        let mut a = 0usize;
        let mut z = b.len();
        if a < z && b[a] == b':' {
            a += 1;
        }
        if z > a && b[z - 1] == b':' {
            z -= 1;
        }
        if z - a < 2 {
            return false;
        }
        for i in a..z {
            if b[i] != b'-' {
                return false;
            }
        }
    }
    true
}

fn leading_indent(line: &str) -> i32 {
    let mut spaces = 0i32;
    for c in line.chars() {
        if c == ' ' {
            spaces += 1;
        } else if c == '\t' {
            spaces += 2;
        } else {
            break;
        }
    }
    (spaces / 2).clamp(0, 6)
}

fn parse_image_line(line: &str) -> Option<(String, String)> {
    let s = trim_copy(line);
    let b = s.as_bytes();
    if b.len() < 5 || b[0] != b'!' || b[1] != b'[' {
        return None;
    }
    let close_alt = s[2..].find(']').map(|r| 2 + r)?;
    if close_alt + 2 >= b.len() || b[close_alt + 1] != b'(' {
        return None;
    }
    if !s.ends_with(')') {
        return None;
    }
    let alt = s[2..close_alt].to_string();
    let src = s[close_alt + 2..b.len() - 1].to_string();
    if src.is_empty() {
        return None;
    }
    Some((alt, src))
}

fn indent_spaces(indent: i32) -> String {
    " ".repeat((indent.max(0) as usize) * 2)
}

fn normalize_title_lines(t: &str) -> String {
    let s: String = t
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    trim_copy(&s).to_string()
}

fn serialize_table_cell(cell: &str) -> String {
    let s: String = cell
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let mut out = String::new();
    for c in s.chars() {
        if c == '|' {
            out.push_str("\\|");
        } else {
            out.push(c);
        }
    }
    out
}

fn serialize_block_md(b: &Block, num_counters: &mut BTreeMap<i32, i32>) -> String {
    match b.block_type {
        BlockType::Paragraph => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                b.text.clone()
            }
        }
        BlockType::Heading1 => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!("# {}", b.text)
            }
        }
        BlockType::Heading2 => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!("## {}", b.text)
            }
        }
        BlockType::Heading3 => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!("### {}", b.text)
            }
        }
        BlockType::Bullet => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!("{}- {}", indent_spaces(b.indent), b.text)
            }
        }
        BlockType::Numbered => {
            if trim_copy(&b.text).is_empty() {
                return String::new();
            }
            let indent = b.indent;
            num_counters.retain(|&k, _| k <= indent);
            let n = num_counters.entry(indent).or_insert(0);
            *n += 1;
            format!("{}{}. {}", indent_spaces(b.indent), *n, b.text)
        }
        BlockType::Todo => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!(
                    "{}{}{}",
                    indent_spaces(b.indent),
                    if b.checked { "- [x] " } else { "- [ ] " },
                    b.text
                )
            }
        }
        BlockType::Quote => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                let lines = split_lines(&b.text);
                let mut out = String::new();
                for (i, l) in lines.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    out.push_str("> ");
                    out.push_str(l);
                }
                out
            }
        }
        BlockType::Code => {
            let mut out = format!("\x60\x60\x60{}\n{}", b.language, b.text);
            if b.text.is_empty() || !b.text.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("\x60\x60\x60");
            out
        }
        BlockType::Divider => "---".to_string(),
        BlockType::Image => {
            if b.src.is_empty() {
                return String::new();
            }
            let alt = normalize_title_lines(&b.text);
            format!("![{}]({})", alt, b.src)
        }
        BlockType::Math => {
            if trim_copy(&b.text).is_empty() {
                String::new()
            } else {
                format!("$$\n{}\n$$", b.text)
            }
        }
        BlockType::Table => {
            if b.headers.is_empty() {
                return String::new();
            }
            let width = b.headers.len();
            let mut out = String::from("|");
            for c in 0..width {
                out.push(' ');
                out.push_str(&serialize_table_cell(&b.headers[c]));
                out.push_str(" |");
            }
            out.push_str("\n|");
            for _ in 0..width {
                out.push_str(" --- |");
            }
            for row in &b.rows {
                out.push_str("\n|");
                for c in 0..width {
                    out.push(' ');
                    out.push_str(&serialize_table_cell(if c < row.len() { &row[c] } else { "" }));
                    out.push_str(" |");
                }
            }
            out
        }
    }
}

fn is_list_block(t: BlockType) -> bool {
    t == BlockType::Bullet || t == BlockType::Numbered || t == BlockType::Todo
}

#[derive(Debug, Clone)]
struct Snapshot {
    title: String,
    blocks: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct BlockDocument {
    pub title: String,
    pub blocks: Vec<Block>,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    text_edit_open: bool,
    text_edit_index: usize,
}

impl Default for BlockDocument {
    fn default() -> Self {
        BlockDocument::new()
    }
}

impl BlockDocument {
    pub fn new() -> BlockDocument {
        BlockDocument {
            title: "New Note".to_string(),
            blocks: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            text_edit_open: false,
            text_edit_index: usize::MAX,
        }
    }

    pub fn from_markdown(markdown_body: &str) -> BlockDocument {
        let mut doc = BlockDocument::new();
        let lines = split_lines(markdown_body);
        let mut idx = 0usize;
        while idx < lines.len() && trim_copy(&lines[idx]).is_empty() {
            idx += 1;
        }
        if idx < lines.len() {
            let raw = trim_copy(&lines[idx]).to_string();
            let rb = raw.as_bytes();
            let mut p = 0usize;
            while p < rb.len() && rb[p] == b'#' {
                p += 1;
            }
            let t: String;
            if p > 0 && (p == rb.len() || rb[p] == b' ') {
                t = trim_copy(&raw[p..]).to_string();
            } else if raw.starts_with("- [ ] ")
                || raw.starts_with("- [x] ")
                || raw.starts_with("- [X] ")
            {
                t = trim_copy(&raw[6..]).to_string();
            } else if raw.starts_with("- ") || raw.starts_with("* ") || raw.starts_with("+ ") {
                t = trim_copy(&raw[2..]).to_string();
            } else {
                let mut d = 0usize;
                while d < rb.len() && rb[d].is_ascii_digit() && d < 9 {
                    d += 1;
                }
                if d > 0
                    && d + 1 < rb.len()
                    && (rb[d] == b'.' || rb[d] == b')')
                    && rb[d + 1] == b' '
                {
                    t = trim_copy(&raw[d + 2..]).to_string();
                } else {
                    t = raw.clone();
                }
            }
            let plain = BlockDocument::inline_to_plain(&t);
            doc.title = if plain.is_empty() {
                "New Note".to_string()
            } else {
                // Keep inline styling markup (e.g. [color=#..]...[/color]) in
                // the title so rich title formatting survives round-trips.
                t
            };
            idx += 1;
        }
        while idx < lines.len() && trim_copy(&lines[idx]).is_empty() {
            idx += 1;
        }

        let mut li = idx;
        while li < lines.len() {
            let line = &lines[li];
            let trimmed = trim_copy(line).to_string();
            let tb = trimmed.as_bytes();

            if trimmed.starts_with("\x60\x60\x60") {
                let mut b = Block::default();
                b.block_type = BlockType::Code;
                b.language = trim_copy(&trimmed[3..]).to_string();
                let mut code = String::new();
                let mut j = li + 1;
                while j < lines.len() {
                    let jt = trim_copy(&lines[j]);
                    if jt.starts_with("\x60\x60\x60") {
                        break;
                    }
                    if !code.is_empty() {
                        code.push('\n');
                    }
                    code.push_str(&lines[j]);
                    j += 1;
                }
                b.text = code;
                doc.blocks.push(b);
                if j < lines.len() {
                    li = j + 1;
                } else {
                    li = j;
                }
                continue;
            }

            if trimmed == "$$" {
                let mut math = String::new();
                let mut j = li + 1;
                while j < lines.len() {
                    if trim_copy(&lines[j]) == "$$" {
                        break;
                    }
                    if !math.is_empty() {
                        math.push('\n');
                    }
                    math.push_str(&lines[j]);
                    j += 1;
                }
                let mut b = Block::default();
                b.block_type = BlockType::Math;
                b.text = math;
                doc.blocks.push(b);
                if j < lines.len() {
                    li = j + 1;
                } else {
                    break;
                }
                continue;
            }
            if trimmed.len() > 4 && trimmed.starts_with("$$") && trimmed.ends_with("$$") {
                let mut b = Block::default();
                b.block_type = BlockType::Math;
                b.text = trim_copy(&trimmed[2..trimmed.len() - 2]).to_string();
                doc.blocks.push(b);
                li += 1;
                continue;
            }

            if trimmed.is_empty() {
                li += 1;
                continue;
            }

            if trimmed == "---" || trimmed == "***" || trimmed == "___" {
                let mut b = Block::default();
                b.block_type = BlockType::Divider;
                doc.blocks.push(b);
                li += 1;
                continue;
            }

            if trimmed.contains('|')
                && li + 1 < lines.len()
                && is_table_separator_row(&lines[li + 1])
            {
                let mut headers = split_table_row(&trimmed);
                if headers.is_empty() {
                    headers.push(String::new());
                }
                let width = headers.len();
                let mut b = Block::default();
                b.block_type = BlockType::Table;
                b.headers = headers;
                let mut row_idx = li + 2;
                while row_idx < lines.len() {
                    let row_line = trim_copy(&lines[row_idx]).to_string();
                    if row_line.is_empty() || !row_line.contains('|') {
                        break;
                    }
                    let mut cells = split_table_row(&row_line);
                    cells.resize(width, String::new());
                    b.rows.push(cells);
                    row_idx += 1;
                }
                doc.blocks.push(b);
                li = row_idx;
                continue;
            }

            if !trimmed.is_empty() && tb[0] == b'#' {
                let mut lvl = 0usize;
                while lvl < tb.len() && lvl < 6 && tb[lvl] == b'#' {
                    lvl += 1;
                }
                if lvl < tb.len() && tb[lvl] == b' ' {
                    let mut b = Block::default();
                    b.block_type = if lvl <= 1 {
                        BlockType::Heading1
                    } else if lvl == 2 {
                        BlockType::Heading2
                    } else {
                        BlockType::Heading3
                    };
                    b.text = trim_copy(&trimmed[lvl + 1..]).to_string();
                    doc.blocks.push(b);
                    li += 1;
                    continue;
                }
            }

            if trimmed.starts_with("- [ ] ")
                || trimmed.starts_with("- [x] ")
                || trimmed.starts_with("- [X] ")
            {
                let mut b = Block::default();
                b.block_type = BlockType::Todo;
                b.checked = tb[3] == b'x' || tb[3] == b'X';
                b.indent = leading_indent(line);
                b.text = trimmed[6..].to_string();
                doc.blocks.push(b);
                li += 1;
                continue;
            }

            if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                let mut b = Block::default();
                b.block_type = BlockType::Bullet;
                b.indent = leading_indent(line);
                b.text = trimmed[2..].to_string();
                doc.blocks.push(b);
                li += 1;
                continue;
            }

            {
                let mut od = 0usize;
                while od < tb.len() && tb[od].is_ascii_digit() && od < 9 {
                    od += 1;
                }
                if od > 0
                    && od + 1 < tb.len()
                    && (tb[od] == b'.' || tb[od] == b')')
                    && tb[od + 1] == b' '
                {
                    let mut b = Block::default();
                    b.block_type = BlockType::Numbered;
                    b.indent = leading_indent(line);
                    b.text = trimmed[od + 2..].to_string();
                    doc.blocks.push(b);
                    li += 1;
                    continue;
                }
            }

            if trimmed.starts_with("> ") || trimmed == ">" {
                let mut b = Block::default();
                b.block_type = BlockType::Quote;
                let mut quote = String::new();
                let mut j = li;
                while j < lines.len() {
                    let qt = trim_copy(&lines[j]);
                    let part: &str;
                    if qt == ">" {
                        part = "";
                    } else if qt.starts_with("> ") {
                        part = &qt[2..];
                    } else {
                        break;
                    }
                    if j > li {
                        quote.push('\n');
                    }
                    quote.push_str(part);
                    j += 1;
                }
                b.text = quote;
                doc.blocks.push(b);
                li = j;
                continue;
            }

            if let Some((alt, src)) = parse_image_line(&trimmed) {
                let mut b = Block::default();
                b.block_type = BlockType::Image;
                b.text = alt;
                b.src = src;
                doc.blocks.push(b);
                li += 1;
                continue;
            }

            let mut b = Block::default();
            b.block_type = BlockType::Paragraph;
            b.text = trimmed;
            doc.blocks.push(b);
            li += 1;
        }

        if doc.blocks.is_empty() {
            let mut b = Block::default();
            b.block_type = BlockType::Paragraph;
            doc.blocks.push(b);
        }
        doc.clear_history();
        doc
    }

    pub fn to_markdown(&self) -> String {
        let mut title_line = normalize_title_lines(&self.title);
        if title_line.is_empty() {
            title_line = "New Note".to_string();
        }
        let mut out = format!("# {}\n\n", title_line);
        let mut body = String::new();
        let mut prev_type = BlockType::Paragraph;
        let mut has_prev = false;
        let mut num_counters: BTreeMap<i32, i32> = BTreeMap::new();
        for b in &self.blocks {
            if b.block_type != BlockType::Numbered && !is_list_block(b.block_type) {
                num_counters.clear();
            }
            let md = serialize_block_md(b, &mut num_counters);
            if md.is_empty() {
                continue;
            }
            if !body.is_empty() {
                let same_flow = (is_list_block(prev_type) && is_list_block(b.block_type))
                    || (prev_type == BlockType::Quote && b.block_type == BlockType::Quote);
                if same_flow {
                    body.push('\n');
                } else {
                    body.push_str("\n\n");
                }
            }
            body.push_str(&md);
            prev_type = b.block_type;
            has_prev = true;
        }
        if has_prev {
            out.push_str(&body);
            out.push('\n');
        }
        out
    }

    pub fn to_json(&self) -> String {
        let mut root = Json::object();
        root["title"] = Json::from(self.title.as_str());
        let mut arr = Json::array();
        for b in &self.blocks {
            let mut o = Json::object();
            o["type"] = Json::from(block_type_name(b.block_type));
            o["text"] = Json::from(b.text.as_str());
            o["checked"] = Json::from(b.checked);
            o["indent"] = Json::from(b.indent as i64);
            o["language"] = Json::from(b.language.as_str());
            o["src"] = Json::from(b.src.as_str());
            let mut headers = Json::array();
            for h in &b.headers {
                headers.push_back(Json::from(h.as_str()));
            }
            o["headers"] = headers;
            let mut rows = Json::array();
            for row in &b.rows {
                let mut jr = Json::array();
                for cell in row {
                    jr.push_back(Json::from(cell.as_str()));
                }
                rows.push_back(jr);
            }
            o["rows"] = rows;
            arr.push_back(o);
        }
        root["blocks"] = arr;
        root["can_undo"] = Json::from(self.can_undo());
        root["can_redo"] = Json::from(self.can_redo());
        root.dump()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            title: self.title.clone(),
            blocks: self.blocks.clone(),
        }
    }

    fn snapshots_equal(a: &Snapshot, b: &Snapshot) -> bool {
        a.title == b.title && a.blocks == b.blocks
    }

    fn end_text_edit(&mut self) {
        self.text_edit_open = false;
        self.text_edit_index = usize::MAX;
    }

    fn before_change(&mut self) {
        let cur = self.snapshot();
        self.end_text_edit();
        if self
            .undo_stack
            .last()
            .map(|s| !BlockDocument::snapshots_equal(s, &cur))
            .unwrap_or(true)
        {
            self.undo_stack.push(cur);
        }
        self.redo_stack.clear();
    }

    pub fn checkpoint(&mut self) {
        let cur = self.snapshot();
        self.end_text_edit();
        if self
            .undo_stack
            .last()
            .map(|s| !BlockDocument::snapshots_equal(s, &cur))
            .unwrap_or(true)
        {
            self.undo_stack.push(cur);
        }
        self.redo_stack.clear();
    }

    fn restore_snapshot(&mut self, snap: &Snapshot, push_current_to_redo: bool) -> bool {
        if push_current_to_redo {
            self.redo_stack.push(self.snapshot());
        }
        self.title = snap.title.clone();
        self.blocks = snap.blocks.clone();
        self.end_text_edit();
        true
    }

    pub fn undo(&mut self) -> bool {
        self.end_text_edit();
        while let Some(prev) = self.undo_stack.pop() {
            let cur = self.snapshot();
            if BlockDocument::snapshots_equal(&prev, &cur) {
                continue;
            }
            self.redo_stack.push(cur);
            self.title = prev.title;
            self.blocks = prev.blocks;
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        self.end_text_edit();
        while let Some(next) = self.redo_stack.pop() {
            let cur = self.snapshot();
            if BlockDocument::snapshots_equal(&next, &cur) {
                continue;
            }
            self.undo_stack.push(cur);
            self.title = next.title;
            self.blocks = next.blocks;
            return true;
        }
        false
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.end_text_edit();
    }

    pub fn set_title(&mut self, new_title: &str) {
        if self.title == new_title {
            return;
        }
        self.before_change();
        self.title = new_title.to_string();
    }

    pub fn set_text(&mut self, index: usize, text: &str) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].text == text {
            return false;
        }
        if self.text_edit_open && self.text_edit_index == index {
            self.blocks[index].text = text.to_string();
            return true;
        }
        let cur = self.snapshot();
        self.end_text_edit();
        if self
            .undo_stack
            .last()
            .map(|s| !BlockDocument::snapshots_equal(s, &cur))
            .unwrap_or(true)
        {
            self.undo_stack.push(cur);
        }
        self.redo_stack.clear();
        self.text_edit_open = true;
        self.text_edit_index = index;
        self.blocks[index].text = text.to_string();
        true
    }

    pub fn set_type(&mut self, index: usize, block_type: BlockType) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].block_type == block_type {
            return false;
        }
        self.before_change();
        self.blocks[index].block_type = block_type;
        if block_type == BlockType::Table && self.blocks[index].headers.is_empty() {
            let h = if self.blocks[index].text.is_empty() {
                "Column 1".to_string()
            } else {
                self.blocks[index].text.clone()
            };
            self.blocks[index].headers.push(h);
        }
        true
    }

    pub fn set_checked(&mut self, index: usize, checked: bool) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].checked == checked {
            return false;
        }
        self.before_change();
        self.blocks[index].checked = checked;
        true
    }

    pub fn set_indent(&mut self, index: usize, indent: i32) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        let indent = indent.clamp(0, 6);
        if self.blocks[index].indent == indent {
            return false;
        }
        self.before_change();
        self.blocks[index].indent = indent;
        true
    }

    pub fn insert_block(&mut self, index: usize, block_type: BlockType, text: &str) -> usize {
        let index = index.min(self.blocks.len());
        self.before_change();
        let mut b = Block::default();
        b.block_type = block_type;
        b.text = text.to_string();
        self.blocks.insert(index, b);
        index
    }

    pub fn remove_block(&mut self, index: usize) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        self.before_change();
        self.blocks.remove(index);
        true
    }

    pub fn split_block(&mut self, index: usize, before: &str, after: &str) -> usize {
        if index >= self.blocks.len() {
            return self.blocks.len();
        }
        self.before_change();
        self.blocks[index].text = before.to_string();
        let t = self.blocks[index].block_type;
        let mut next = Block::default();
        if t == BlockType::Bullet || t == BlockType::Numbered || t == BlockType::Todo {
            next.block_type = t;
            next.indent = self.blocks[index].indent;
            next.checked = false;
        } else {
            next.block_type = BlockType::Paragraph;
        }
        next.text = after.to_string();
        self.blocks.insert(index + 1, next);
        index + 1
    }

    pub fn merge_blocks(&mut self, prev_index: usize, cur_index: usize, merged_text: &str) -> bool {
        if prev_index >= self.blocks.len()
            || cur_index >= self.blocks.len()
            || cur_index != prev_index + 1
        {
            return false;
        }
        self.before_change();
        self.blocks[prev_index].text = merged_text.to_string();
        self.blocks.remove(cur_index);
        true
    }

    pub fn set_table_cell(
        &mut self,
        index: usize,
        row: i32,
        col: i32,
        text: &str,
        header: bool,
    ) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].block_type != BlockType::Table || col < 0 {
            return false;
        }
        if header {
            let c = col as usize;
            if c >= self.blocks[index].headers.len() {
                return false;
            }
            if self.blocks[index].headers[c] == text {
                return false;
            }
            self.before_change();
            self.blocks[index].headers[c] = text.to_string();
            return true;
        }
        if row < 0 {
            return false;
        }
        let r = row as usize;
        let c = col as usize;
        if r >= self.blocks[index].rows.len() {
            return false;
        }
        if c >= self.blocks[index].rows[r].len() {
            return false;
        }
        if self.blocks[index].rows[r][c] == text {
            return false;
        }
        self.before_change();
        self.blocks[index].rows[r][c] = text.to_string();
        true
    }

    pub fn add_table_row(&mut self, index: usize) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].block_type != BlockType::Table {
            return false;
        }
        self.before_change();
        let width = if self.blocks[index].headers.is_empty() {
            self.blocks[index].headers.push(String::new());
            1
        } else {
            self.blocks[index].headers.len()
        };
        self.blocks[index].rows.push(vec![String::new(); width]);
        true
    }

    pub fn add_table_column(&mut self, index: usize) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].block_type != BlockType::Table {
            return false;
        }
        self.before_change();
        self.blocks[index].headers.push(String::new());
        for row in self.blocks[index].rows.iter_mut() {
            row.push(String::new());
        }
        true
    }

    pub fn set_code_language(&mut self, index: usize, language: &str) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].language == language {
            return false;
        }
        self.before_change();
        self.blocks[index].language = language.to_string();
        true
    }

    pub fn set_image_src(&mut self, index: usize, src: &str) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        if self.blocks[index].src == src {
            return false;
        }
        self.before_change();
        self.blocks[index].src = src.to_string();
        true
    }

    pub fn insert_table(&mut self, index: usize, cols: i32) -> usize {
        let index = index.min(self.blocks.len());
        self.before_change();
        let width = cols.clamp(1, 12);
        let mut b = Block::default();
        b.block_type = BlockType::Table;
        for i in 0..width {
            b.headers.push(format!("Column {}", i + 1));
        }
        b.rows
            .push(vec![String::new(); width as usize]);
        self.blocks.insert(index, b);
        index
    }

    pub fn parse_inline(markdown: &str) -> Vec<InlineRun> {
        let mut out = Vec::new();
        let style = InlineRun::default();
        parse_inline_rec(markdown, &style, &mut out, 0);
        out
    }

    pub fn serialize_inline(runs: &[InlineRun]) -> String {
        let mut out = String::new();
        for run in runs {
            if run.text.is_empty() && !run.image {
                continue;
            }
            let s: String;
            if run.image {
                s = format!("![{}]({})", run.text, run.src);
            } else if run.math {
                s = ["$", run.text.as_str(), "$"].concat();
            } else if run.wiki {
                s = format!("[[{}]]", run.text);
            } else if run.tag {
                s = run.text.clone();
            } else {
                let mut body = if run.code {
                    run.text.clone()
                } else {
                    escape_md_text(&run.text)
                };
                if run.code {
                    body = format!("\x60{}\x60", body);
                }
                let mut s2 = body;
                if run.link {
                    s2 = format!("[{}]({})", s2, run.href);
                }
                if run.strike {
                    s2 = format!("~~{}~~", s2);
                }
                if run.bold && run.italic {
                    s2 = format!("***{}***", s2);
                } else if run.bold {
                    s2 = format!("**{}**", s2);
                } else if run.italic {
                    s2 = format!("*{}*", s2);
                }
                if valid_hex_color(&run.color) {
                    s2 = format!("[color={}]{}[/color]", run.color.to_ascii_uppercase(), s2);
                }
                if valid_hex_color(&run.bg) {
                    s2 = format!("[bg={}]{}[/bg]", run.bg.to_ascii_uppercase(), s2);
                }
                if run.font_size > 0 {
                    s2 = format!("[size={}]{}[/size]", run.font_size.clamp(8, 96), s2);
                }
                s = s2;
            }
            out.push_str(&s);
        }
        out
    }

    pub fn inline_to_plain(markdown: &str) -> String {
        let runs = BlockDocument::parse_inline(markdown);
        let mut out = String::new();
        for r in &runs {
            out.push_str(&r.text);
        }
        out
    }

    /// Truncate inline Markdown so that its plain-text content is at most
    /// `max_plain_bytes` bytes, keeping formatting markup balanced.
    pub fn truncate_inline_markdown(markdown: &str, max_plain_bytes: usize) -> String {
        let runs = BlockDocument::parse_inline(markdown);
        let mut total = 0usize;
        let mut out: Vec<InlineRun> = Vec::new();
        let mut stopped = false;
        for mut r in runs {
            if stopped {
                break;
            }
            let mut cut = r.text.len();
            for (i, ch) in r.text.char_indices() {
                let next = i + ch.len_utf8();
                if total + next > max_plain_bytes {
                    cut = i;
                    stopped = true;
                    break;
                }
            }
            if cut < r.text.len() {
                r.text.truncate(cut);
                stopped = true;
            }
            total += r.text.len();
            if !r.text.is_empty() || r.image {
                out.push(r);
            }
        }
        BlockDocument::serialize_inline(&out)
    }

    pub fn detect_shortcut(text: &str) -> MarkdownShortcut {
        let mut sc = MarkdownShortcut::default();
        let set = |sc: &mut MarkdownShortcut, t: BlockType, checked: bool| {
            sc.matched = true;
            sc.block_type = t;
            sc.checked = checked;
        };
        if text == "# " {
            set(&mut sc, BlockType::Heading1, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "## " {
            set(&mut sc, BlockType::Heading2, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "### " {
            set(&mut sc, BlockType::Heading3, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "- [ ] "
            || text == "* [ ] "
            || text == "[ ] "
            || text == "[] "
        {
            set(&mut sc, BlockType::Todo, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "- [x] "
            || text == "- [X] "
            || text == "* [x] "
            || text == "* [X] "
            || text == "[x] "
            || text == "[X] "
        {
            set(&mut sc, BlockType::Todo, true);
            sc.consumed = text.len();
            return sc;
        }
        if text == "- " || text == "* " {
            set(&mut sc, BlockType::Bullet, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "> " {
            set(&mut sc, BlockType::Quote, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "\x60\x60\x60 " {
            set(&mut sc, BlockType::Code, false);
            sc.consumed = text.len();
            return sc;
        }
        if text == "$$ " {
            set(&mut sc, BlockType::Math, false);
            sc.consumed = text.len();
            return sc;
        }
        let tb = text.as_bytes();
        if tb.len() >= 3 && tb.len() <= 12 {
            let mut i = 0usize;
            while i < tb.len() && tb[i].is_ascii_digit() && i < 9 {
                i += 1;
            }
            if i > 0
                && i + 1 < tb.len()
                && (tb[i] == b'.' || tb[i] == b')')
                && tb[i + 1] == b' '
                && i + 2 == tb.len()
            {
                sc.matched = true;
                sc.block_type = BlockType::Numbered;
                sc.checked = false;
                sc.consumed = text.len();
                return sc;
            }
        }
        sc
    }
}