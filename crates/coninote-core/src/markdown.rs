use crate::note::extract_snippet;

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub dark_mode: bool,
    pub include_full_html_doc: bool,
    pub attachments_base_uri: String,
    pub remote_presence_banner: String,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            dark_mode: false,
            include_full_html_doc: true,
            attachments_base_uri: String::new(),
            remote_presence_banner: String::new(),
        }
    }
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn trim_copy(s: &str) -> &str {
    let b = s.as_bytes();
    let mut a = 0usize;
    while a < b.len() && (b[a] == b' ' || b[a] == b'\t' || b[a] == b'\r') {
        a += 1;
    }
    let mut z = b.len();
    while z > a && (b[z - 1] == b' ' || b[z - 1] == b'\t' || b[z - 1] == b'\r') {
        z -= 1;
    }
    &s[a..z]
}

fn next_char_len(s: &str, i: usize) -> usize {
    s[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
}

fn parse_brace_arg(s: &str, pos: &mut usize) -> String {
    let b = s.as_bytes();
    while *pos < b.len() && b[*pos] == b' ' {
        *pos += 1;
    }
    if *pos >= b.len() {
        return String::new();
    }
    if b[*pos] == b'{' {
        *pos += 1;
        let mut depth = 1i32;
        let start = *pos;
        while *pos < b.len() && depth > 0 {
            if b[*pos] == b'{' {
                depth += 1;
            } else if b[*pos] == b'}' {
                depth -= 1;
            }
            if depth > 0 {
                *pos += 1;
            }
        }
        let inner = s[start..*pos].to_string();
        if *pos < b.len() && b[*pos] == b'}' {
            *pos += 1;
        }
        return inner;
    }
    if b[*pos] == b'\\' {
        let start = *pos;
        *pos += 1;
        while *pos < b.len() && b[*pos].is_ascii_alphabetic() {
            *pos += 1;
        }
        return s[start..*pos].to_string();
    }
    let start = *pos;
    if b[start] < 0x80 {
        *pos += 1;
    } else {
        *pos += next_char_len(s, start);
    }
    s[start..*pos].to_string()
}

fn latex_symbol(key: &str) -> Option<&'static str> {
    Some(match key {
        "alpha" => "α", "beta" => "β", "gamma" => "γ", "delta" => "δ",
        "epsilon" => "ε", "varepsilon" => "ε", "zeta" => "ζ", "eta" => "η",
        "theta" => "θ", "vartheta" => "ϑ", "iota" => "ι", "kappa" => "κ",
        "lambda" => "λ", "mu" => "μ", "nu" => "ν", "xi" => "ξ", "pi" => "π",
        "rho" => "ρ", "sigma" => "σ", "tau" => "τ", "upsilon" => "υ",
        "phi" => "φ", "varphi" => "φ", "chi" => "χ", "psi" => "ψ",
        "omega" => "ω", "Gamma" => "Γ", "Delta" => "Δ", "Theta" => "Θ",
        "Lambda" => "Λ", "Xi" => "Ξ", "Pi" => "Π", "Sigma" => "Σ",
        "Upsilon" => "Υ", "Phi" => "Φ", "Psi" => "Ψ", "Omega" => "Ω",
        "infty" => "∞", "partial" => "∂", "nabla" => "∇", "forall" => "∀",
        "exists" => "∃", "emptyset" => "∅", "in" => "∈", "notin" => "∉",
        "subset" => "⊂", "subseteq" => "⊆", "supset" => "⊃", "supseteq" => "⊇",
        "cup" => "∪", "cap" => "∩", "cdot" => "·", "times" => "×",
        "div" => "÷", "pm" => "±", "mp" => "∓", "leq" => "≤", "le" => "≤",
        "geq" => "≥", "ge" => "≥", "neq" => "≠", "ne" => "≠", "approx" => "≈",
        "equiv" => "≡", "sim" => "∼", "propto" => "∝", "rightarrow" => "→",
        "to" => "→", "leftarrow" => "←", "Rightarrow" => "⇒", "Leftarrow" => "⇐",
        "leftrightarrow" => "↔", "Leftrightarrow" => "⇔", "sum" => "∑",
        "prod" => "∏", "int" => "∫", "iint" => "∬", "oint" => "∮", "lim" => "lim",
        "log" => "log", "ln" => "ln", "exp" => "exp", "sin" => "sin",
        "cos" => "cos", "tan" => "tan", "max" => "max", "min" => "min",
        "sup" => "sup", "inf" => "inf", "dots" => "…", "cdots" => "⋯",
        "ldots" => "…", "therefore" => "∴", "because" => "∵", "angle" => "∠",
        "perp" => "⊥", "parallel" => "∥", "degree" => "°", "quad" => "&emsp;",
        "qquad" => "&emsp;&emsp;", " " => "&nbsp;", "," => "&thinsp;",
        ";" => "&ensp;", "!" => "",
        _ => return None,
    })
}

fn push_html_char(out: &mut String, s: &str, i: &mut usize) {
    let b = s.as_bytes();
    if b[*i] < 0x80 {
        let c = b[*i] as char;
        *i += 1;
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    } else {
        let len = next_char_len(s, *i);
        out.push_str(&s[*i..*i + len]);
        *i += len;
    }
}

fn latex_inner(expr: &str) -> String {
    let b = expr.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            i += 1;
            if i >= b.len() {
                break;
            }
            if !b[i].is_ascii_alphabetic() {
                let start = i;
                if b[i] < 0x80 {
                    i += 1;
                } else {
                    i += next_char_len(expr, i);
                }
                let cmd = &expr[start..i];
                if let Some(rep) = latex_symbol(cmd) {
                    out.push_str(rep);
                } else {
                    out.push_str(&html_escape(cmd));
                }
                continue;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            let cmd = &expr[start..i];
            if cmd == "frac" || cmd == "dfrac" || cmd == "tfrac" {
                let num = parse_brace_arg(expr, &mut i);
                let den = parse_brace_arg(expr, &mut i);
                out.push_str("<span class=\"m-frac\"><span class=\"m-num\">");
                out.push_str(&latex_inner(&num));
                out.push_str("</span><span class=\"m-den\">");
                out.push_str(&latex_inner(&den));
                out.push_str("</span></span>");
            } else if cmd == "sqrt" {
                let mut idx = String::new();
                if i < b.len() && b[i] == b'[' {
                    if let Some(rel) = expr[i + 1..].find(']') {
                        let endb = i + 1 + rel;
                        idx = expr[i + 1..endb].to_string();
                        i = endb + 1;
                    }
                }
                let arg = parse_brace_arg(expr, &mut i);
                out.push_str("<span class=\"m-sqrt\">");
                if !idx.is_empty() {
                    out.push_str("<sup class=\"m-root-idx\">");
                    out.push_str(&latex_inner(&idx));
                    out.push_str("</sup>");
                }
                out.push_str("<span class=\"m-rad\">√</span><span class=\"m-radicand\">");
                out.push_str(&latex_inner(&arg));
                out.push_str("</span></span>");
            } else if cmd == "text" || cmd == "mathrm" || cmd == "operatorname" {
                let arg = parse_brace_arg(expr, &mut i);
                out.push_str("<span class=\"m-text\">");
                out.push_str(&html_escape(&arg));
                out.push_str("</span>");
            } else if cmd == "mathbf" || cmd == "boldsymbol" {
                let arg = parse_brace_arg(expr, &mut i);
                out.push_str("<strong>");
                out.push_str(&latex_inner(&arg));
                out.push_str("</strong>");
            } else if cmd == "mathbb" {
                let arg = parse_brace_arg(expr, &mut i);
                let rep: Option<&str> = match arg.as_str() {
                    "R" => Some("ℝ"), "N" => Some("ℕ"), "Z" => Some("ℤ"),
                    "Q" => Some("ℚ"), "C" => Some("ℂ"), "E" => Some("𝔼"),
                    "P" => Some("ℙ"), _ => None,
                };
                if let Some(r) = rep {
                    out.push_str(r);
                } else {
                    out.push_str("<b>");
                    out.push_str(&html_escape(&arg));
                    out.push_str("</b>");
                }
            } else if cmd == "left" || cmd == "right" {
                // Skip sizing commands
            } else if cmd == "sum" || cmd == "prod" || cmd == "int" || cmd == "lim" {
                out.push_str("<span class=\"m-op\">");
                if let Some(rep) = latex_symbol(cmd) {
                    out.push_str(rep);
                } else {
                    out.push_str(cmd);
                }
                out.push_str("</span>");
            } else if let Some(rep) = latex_symbol(cmd) {
                out.push_str(rep);
            } else {
                out.push_str("<span class=\"m-cmd\">");
                out.push_str(&html_escape(cmd));
                out.push_str("</span>");
            }
        } else if c == b'^' {
            i += 1;
            let arg = parse_brace_arg(expr, &mut i);
            out.push_str("<sup>");
            out.push_str(&latex_inner(&arg));
            out.push_str("</sup>");
        } else if c == b'_' {
            i += 1;
            let arg = parse_brace_arg(expr, &mut i);
            out.push_str("<sub>");
            out.push_str(&latex_inner(&arg));
            out.push_str("</sub>");
        } else if c == b'{' {
            let arg = parse_brace_arg(expr, &mut i);
            out.push_str(&latex_inner(&arg));
        } else if c == b'\n' {
            i += 1;
            out.push(' ');
        } else if c.is_ascii_alphabetic() {
            out.push_str("<var>");
            out.push(c as char);
            out.push_str("</var>");
            i += 1;
        } else if c == b'-' {
            out.push_str("−");
            i += 1;
        } else {
            push_html_char(&mut out, expr, &mut i);
        }
    }
    out
}

fn resolve_img_src(src: &str, base_uri: &str) -> String {
    if src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("file://")
        || src.starts_with("data:")
    {
        return src.to_string();
    }
    if src.starts_with("attachments/") && !base_uri.is_empty() {
        return format!("{}{}", base_uri, &src[12..]);
    }
    src.to_string()
}

fn render_inline(text: &str, opts: &RenderOptions) -> String {
    let b = text.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'\x60' {
            if let Some(rel) = text[i + 1..].find('\x60') {
                let end = i + 1 + rel;
                out.push_str("<code>");
                out.push_str(&html_escape(&text[i + 1..end]));
                out.push_str("</code>");
                i = end + 1;
                continue;
            }
        }
        if b[i] == b'$' && (i + 1 < b.len() && b[i + 1] != b'$') {
            if let Some(rel) = text[i + 1..].find('$') {
                let end = i + 1 + rel;
                if end > i + 1 {
                    out.push_str(&render_latex_to_html(&text[i + 1..end], false));
                    i = end + 1;
                    continue;
                }
            }
        }
        if b[i] == b'!' && i + 1 < b.len() && b[i + 1] == b'[' {
            if let Some(r1) = text[i + 2..].find(']') {
                let close_br = i + 2 + r1;
                if close_br + 1 < b.len() && b[close_br + 1] == b'(' {
                    if let Some(r2) = text[close_br + 2..].find(')') {
                        let close_p = close_br + 2 + r2;
                        let alt = &text[i + 2..close_br];
                        let src = &text[close_br + 2..close_p];
                        out.push_str("<img class=\"note-img\" alt=\"");
                        out.push_str(&html_escape(alt));
                        out.push_str("\" src=\"");
                        out.push_str(&html_escape(&resolve_img_src(src, &opts.attachments_base_uri)));
                        out.push_str("\">");
                        i = close_p + 1;
                        continue;
                    }
                }
            }
        }
        if b[i] == b'[' {
            if let Some((tag, value, after)) = crate::block_doc::parse_style_tag(text, i) {
                let close_tag = format!("[/{}]", tag);
                if let Some(rel) = text[after..].find(&close_tag) {
                    let inner_end = after + rel;
                    let inner = &text[after..inner_end];
                    let mut style = String::new();
                    match tag {
                        "color" => style.push_str(&format!("color:{};", value)),
                        "bg" => style.push_str(&format!("background-color:{};", value)),
                        "size" => style.push_str(&format!("font-size:{}px;", value)),
                        _ => {}
                    }
                    out.push_str("<span style=\"");
                    out.push_str(&style);
                    out.push_str("\">");
                    out.push_str(&render_inline(inner, opts));
                    out.push_str("</span>");
                    i = inner_end + close_tag.len();
                    continue;
                }
            }
        }
        if i + 2 <= b.len() && &b[i..i + 2] == b"[[" {
            if let Some(rel) = text[i + 2..].find("]]") {
                let end = i + 2 + rel;
                let target = trim_copy(&text[i + 2..end]);
                out.push_str("<a class=\"wiki-link\" href=\"coninote://note/");
                out.push_str(&html_escape(target));
                out.push_str("\">📝 ");
                out.push_str(&html_escape(target));
                out.push_str("</a>");
                i = end + 2;
                continue;
            }
        }
        if b[i] == b'[' {
            if let Some(r1) = text[i + 1..].find(']') {
                let close_br = i + 1 + r1;
                if close_br + 1 < b.len() && b[close_br + 1] == b'(' {
                    if let Some(r2) = text[close_br + 2..].find(')') {
                        let close_p = close_br + 2 + r2;
                        let label = &text[i + 1..close_br];
                        let url = &text[close_br + 2..close_p];
                        out.push_str("<a href=\"");
                        out.push_str(&html_escape(url));
                        out.push_str("\">");
                        out.push_str(&html_escape(label));
                        out.push_str("</a>");
                        i = close_p + 1;
                        continue;
                    }
                }
            }
        }
        if i + 2 <= b.len() && &b[i..i + 2] == b"**" {
            if let Some(rel) = text[i + 2..].find("**") {
                let end = i + 2 + rel;
                out.push_str("<strong>");
                out.push_str(&render_inline(&text[i + 2..end], opts));
                out.push_str("</strong>");
                i = end + 2;
                continue;
            }
        }
        if i + 2 <= b.len() && &b[i..i + 2] == b"~~" {
            if let Some(rel) = text[i + 2..].find("~~") {
                let end = i + 2 + rel;
                out.push_str("<del>");
                out.push_str(&render_inline(&text[i + 2..end], opts));
                out.push_str("</del>");
                i = end + 2;
                continue;
            }
        }
        if b[i] == b'*' && (i + 1 < b.len() && b[i + 1] != b' ' && b[i + 1] != b'*') {
            if let Some(rel) = text[i + 1..].find('*') {
                let end = i + 1 + rel;
                out.push_str("<em>");
                out.push_str(&render_inline(&text[i + 1..end], opts));
                out.push_str("</em>");
                i = end + 1;
                continue;
            }
        }
        if b[i] == b'#'
            && crate::note::is_tag_boundary(if i == 0 { None } else { text[..i].chars().next_back() })
            && i + 1 < b.len()
        {
            let mut j = i + 1;
            let mut tag_chars = text[j..].chars();
            while let Some(ch) = tag_chars.next() {
                if crate::note::is_tag_char(ch) {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > i + 1 {
                let tag = &text[i..j];
                out.push_str("<span class=\"tag-pill\">");
                out.push_str(&html_escape(tag));
                out.push_str("</span>");
                i = j;
                continue;
            }
        }
        push_html_char(&mut out, text, &mut i);
    }
    out
}

fn trim_table_cell(s: &str) -> &str {
    let b = s.as_bytes();
    let mut a = 0usize;
    let mut z = b.len();
    while a < z && (b[a] == b' ' || b[a] == b'\t') {
        a += 1;
    }
    while z > a && (b[z - 1] == b' ' || b[z - 1] == b'\t') {
        z -= 1;
    }
    &s[a..z]
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut s = trim_table_cell(line);
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    let sb = s.as_bytes();
    if !s.is_empty() && s.ends_with('|') && (sb.len() < 2 || sb[sb.len() - 2] != b'\\') {
        s = &s[..s.len() - 1];
    }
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
            cells.push(trim_table_cell(&cur).to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if esc {
        cur.push('\\');
    }
    cells.push(trim_table_cell(&cur).to_string());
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

#[derive(Clone, Copy, PartialEq)]
enum TableAlign {
    Left,
    Center,
    Right,
}

fn parse_table_align(cell: &str) -> TableAlign {
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    if left && right {
        return TableAlign::Center;
    }
    if right {
        return TableAlign::Right;
    }
    TableAlign::Left
}

pub fn render_latex_to_html(latex: &str, display_mode: bool) -> String {
    let inner = latex_inner(trim_copy(latex));
    if display_mode {
        format!(
            "<div class=\"math-block\" data-latex=\"{}\">{}</div>",
            html_escape(latex),
            inner
        )
    } else {
        format!(
            "<span class=\"math-inline\" data-latex=\"{}\">{}</span>",
            html_escape(latex),
            inner
        )
    }
}

fn split_md_lines(markdown: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if markdown.is_empty() {
        return lines;
    }
    for l in markdown.split('\n') {
        lines.push(l.trim_end_matches('\r').to_string());
    }
    if markdown.ends_with('\n') {
        lines.pop();
    }
    lines
}

pub fn render_markdown_to_html(markdown: &str, title: &str, options: &RenderOptions) -> String {
    let mut body_html = String::new();
    if !options.remote_presence_banner.is_empty() {
        body_html.push_str("<div class=\"presence-banner\">🟢 ");
        body_html.push_str(&html_escape(&options.remote_presence_banner));
        body_html.push_str("</div>\n");
    }

    let lines = split_md_lines(markdown);
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut in_math = false;
    let mut math_buf = String::new();
    let mut in_ul = false;
    let mut in_ol = false;
    let mut in_checklist = false;
    let mut checkbox_idx = 0i32;

    let mut li = 0usize;
    while li < lines.len() {
        let line = lines[li].as_str();
        let trimmed = trim_copy(line);
        let tb = trimmed.as_bytes();

        if trimmed.starts_with("\x60\x60\x60") {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            if !in_code {
                in_code = true;
                code_lang = trim_copy(&trimmed[3..]).to_string();
                body_html.push_str("<pre><code class=\"lang-");
                body_html.push_str(&html_escape(&code_lang));
                body_html.push_str("\">");
            } else {
                in_code = false;
                body_html.push_str("</code></pre>\n");
            }
            li += 1;
            continue;
        }
        if in_code {
            body_html.push_str(&html_escape(line));
            body_html.push('\n');
            li += 1;
            continue;
        }

        if trimmed == "$$" {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            if !in_math {
                in_math = true;
                math_buf.clear();
            } else {
                in_math = false;
                body_html.push_str(&render_latex_to_html(&math_buf, true));
                body_html.push('\n');
            }
            li += 1;
            continue;
        }
        if in_math {
            if !math_buf.is_empty() {
                math_buf.push('\n');
            }
            math_buf.push_str(line);
            li += 1;
            continue;
        }
        if trimmed.len() > 4 && trimmed.starts_with("$$") && trimmed.ends_with("$$") {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            body_html.push_str(&render_latex_to_html(&trimmed[2..trimmed.len() - 2], true));
            body_html.push('\n');
            li += 1;
            continue;
        }

        if trimmed.is_empty() {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            li += 1;
            continue;
        }

        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            body_html.push_str("<hr>\n");
            li += 1;
            continue;
        }

        if trimmed.contains('|') && li + 1 < lines.len() && is_table_separator_row(&lines[li + 1]) {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            let headers = split_table_row(trimmed);
            let seps = split_table_row(&lines[li + 1]);
            let mut aligns: Vec<TableAlign> = vec![TableAlign::Left; headers.len()];
            for c in 0..headers.len().min(seps.len()) {
                aligns[c] = parse_table_align(&seps[c]);
            }
            let align_attr = |c: usize| -> &'static str {
                if c >= aligns.len() {
                    return "";
                }
                match aligns[c] {
                    TableAlign::Center => " style=\"text-align:center\"",
                    TableAlign::Right => " style=\"text-align:right\"",
                    TableAlign::Left => "",
                }
            };
            body_html.push_str("<div class=\"table-wrap\"><table><thead><tr>");
            for c in 0..headers.len() {
                body_html.push_str("<th");
                body_html.push_str(align_attr(c));
                body_html.push('>');
                body_html.push_str(&render_inline(&headers[c], options));
                body_html.push_str("</th>");
            }
            body_html.push_str("</tr></thead><tbody>");
            let mut row_idx = li + 2;
            while row_idx < lines.len() {
                let row = trim_copy(&lines[row_idx]);
                if row.is_empty() || !row.contains('|') {
                    break;
                }
                let cells = split_table_row(row);
                body_html.push_str("<tr>");
                for c in 0..headers.len() {
                    body_html.push_str("<td");
                    body_html.push_str(align_attr(c));
                    body_html.push('>');
                    if c < cells.len() {
                        body_html.push_str(&render_inline(&cells[c], options));
                    }
                    body_html.push_str("</td>");
                }
                body_html.push_str("</tr>");
                row_idx += 1;
            }
            body_html.push_str("</tbody></table></div>\n");
            li = row_idx - 1;
            li += 1;
            continue;
        }

        if tb[0] == b'#' {
            let mut lvl = 0usize;
            while lvl < tb.len() && lvl < 6 && tb[lvl] == b'#' {
                lvl += 1;
            }
            if lvl < tb.len() && tb[lvl] == b' ' {
                if in_ul {
                    body_html.push_str("</ul>\n");
                    in_ul = false;
                }
                if in_ol {
                    body_html.push_str("</ol>\n");
                    in_ol = false;
                }
                if in_checklist {
                    body_html.push_str("</div>\n");
                    in_checklist = false;
                }
                body_html.push_str(&format!("<h{}>", lvl));
                body_html.push_str(&render_inline(trim_copy(&trimmed[lvl + 1..]), options));
                body_html.push_str(&format!("</h{}>\n", lvl));
                li += 1;
                continue;
            }
        }

        if trimmed.starts_with("- [ ] ")
            || trimmed.starts_with("- [x] ")
            || trimmed.starts_with("- [X] ")
        {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if !in_checklist {
                body_html.push_str("<div class=\"checklist\">\n");
                in_checklist = true;
            }
            let checked = tb[3] == b'x' || tb[3] == b'X';
            body_html.push_str("<div class=\"check-item");
            if checked {
                body_html.push_str(" checked");
            }
            body_html.push_str("\" data-idx=\"");
            body_html.push_str(&checkbox_idx.to_string());
            body_html.push_str("\"><a class=\"check-circle\" href=\"coninote://toggle/");
            body_html.push_str(&checkbox_idx.to_string());
            body_html.push_str("\">");
            if checked {
                body_html.push_str("✓");
            }
            body_html.push_str("</a><span class=\"check-text\">");
            body_html.push_str(&render_inline(&trimmed[6..], options));
            body_html.push_str("</span></div>\n");
            checkbox_idx += 1;
            li += 1;
            continue;
        }

        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if !in_ul {
                body_html.push_str("<ul>\n");
                in_ul = true;
            }
            body_html.push_str("<li>");
            body_html.push_str(&render_inline(&trimmed[2..], options));
            body_html.push_str("</li>\n");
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
                if in_ul {
                    body_html.push_str("</ul>\n");
                    in_ul = false;
                }
                if in_checklist {
                    body_html.push_str("</div>\n");
                    in_checklist = false;
                }
                if !in_ol {
                    body_html.push_str("<ol>\n");
                    in_ol = true;
                }
                body_html.push_str("<li>");
                body_html.push_str(&render_inline(&trimmed[od + 2..], options));
                body_html.push_str("</li>\n");
                li += 1;
                continue;
            }
        }

        if trimmed.starts_with("> ") || trimmed == ">" {
            if in_ul {
                body_html.push_str("</ul>\n");
                in_ul = false;
            }
            if in_ol {
                body_html.push_str("</ol>\n");
                in_ol = false;
            }
            if in_checklist {
                body_html.push_str("</div>\n");
                in_checklist = false;
            }
            let content = if trimmed.len() > 2 { &trimmed[2..] } else { "" };
            body_html.push_str("<blockquote>");
            body_html.push_str(&render_inline(content, options));
            body_html.push_str("</blockquote>\n");
            li += 1;
            continue;
        }

        if in_ul {
            body_html.push_str("</ul>\n");
            in_ul = false;
        }
        if in_ol {
            body_html.push_str("</ol>\n");
            in_ol = false;
        }
        if in_checklist {
            body_html.push_str("</div>\n");
            in_checklist = false;
        }
        body_html.push_str("<p>");
        body_html.push_str(&render_inline(trimmed, options));
        body_html.push_str("</p>\n");
        li += 1;
    }
    if in_code {
        body_html.push_str("</code></pre>\n");
    }
    if in_math {
        body_html.push_str(&render_latex_to_html(&math_buf, true));
        body_html.push('\n');
    }
    if in_ul {
        body_html.push_str("</ul>\n");
    }
    if in_ol {
        body_html.push_str("</ol>\n");
    }
    if in_checklist {
        body_html.push_str("</div>\n");
    }

    if !options.include_full_html_doc {
        return body_html;
    }

    let bg = if options.dark_mode { "#1C1C1E" } else { "#FFFFFF" };
    let fg = if options.dark_mode { "#F5F5F7" } else { "#1D1D1F" };
    let muted = if options.dark_mode { "#98989D" } else { "#6E6E73" };
    let card = if options.dark_mode { "#2C2C2E" } else { "#F6F6F8" };
    let border = if options.dark_mode { "#3A3A3C" } else { "#E5E5EA" };

    let mut doc = String::new();
    doc.push_str("<!DOCTYPE html><html><head><meta charset=\"utf-8\">");
    doc.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    doc.push_str("<title>");
    doc.push_str(&html_escape(title));
    doc.push_str("</title><style>");
    doc.push_str("body{margin:0;padding:18px 20px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI Variable','Segoe UI',Roboto,sans-serif;");
    doc.push_str("font-size:15.5px;line-height:1.62;background:");
    doc.push_str(bg);
    doc.push_str(";color:");
    doc.push_str(fg);
    doc.push_str(";}");
    doc.push_str("h1{font-size:26px;font-weight:750;margin:4px 0 12px;letter-spacing:-0.02em;}");
    doc.push_str("h2{font-size:20px;font-weight:700;margin:18px 0 8px;}");
    doc.push_str("h3{font-size:16.5px;font-weight:650;margin:14px 0 6px;}");
    doc.push_str("p{margin:8px 0;}");
    doc.push_str("a{color:#D49600;text-decoration:none;}");
    doc.push_str("a:hover{text-decoration:underline;}");
    doc.push_str("ul,ol{margin:8px 0;padding-left:24px;}");
    doc.push_str("li{margin:4px 0;}");
    doc.push_str(".wiki-link{background:rgba(229,169,0,0.12);padding:1px 7px;border-radius:6px;font-weight:500;}");
    doc.push_str(".tag-pill{color:#D49600;background:rgba(229,169,0,0.12);padding:1px 7px;border-radius:10px;font-size:13.5px;font-weight:500;}");
    doc.push_str(".checklist{margin:10px 0;}");
    doc.push_str(".check-item{display:flex;align-items:flex-start;gap:10px;margin:7px 0;}");
    doc.push_str(".check-circle{display:inline-flex;align-items:center;justify-content:center;width:20px;height:20px;min-width:20px;");
    doc.push_str("border-radius:50%;border:2px solid #C7C7CC;color:#FFF;font-size:12px;font-weight:700;text-decoration:none;margin-top:2px;}");
    doc.push_str(".check-item.checked .check-circle{background:#E5A900;border-color:#E5A900;}");
    doc.push_str(".check-item.checked .check-text{color:");
    doc.push_str(muted);
    doc.push_str(";text-decoration:line-through;}");
    doc.push_str("pre{background:");
    doc.push_str(card);
    doc.push_str(";border:1px solid ");
    doc.push_str(border);
    doc.push_str(";border-radius:10px;padding:12px 14px;overflow-x:auto;font-family:'Cascadia Code',Consolas,monospace;font-size:13.5px;}");
    doc.push_str("code{background:");
    doc.push_str(card);
    doc.push_str(";padding:1px 5px;border-radius:5px;font-family:'Cascadia Code',Consolas,monospace;font-size:13.5px;}");
    doc.push_str("pre code{background:none;padding:0;}");
    doc.push_str("blockquote{margin:12px 0;padding:8px 14px;border-left:3.5px solid #E5A900;background:");
    doc.push_str(card);
    doc.push_str(";border-radius:0 8px 8px 0;color:");
    doc.push_str(muted);
    doc.push_str(";}");
    doc.push_str(".table-wrap{overflow-x:auto;margin:12px 0;}");
    doc.push_str("table{border-collapse:collapse;width:100%;font-size:14.5px;line-height:1.45;}");
    doc.push_str("th,td{border:1px solid ");
    doc.push_str(border);
    doc.push_str(";padding:7px 10px;vertical-align:top;text-align:left;}");
    doc.push_str("th{background:");
    doc.push_str(card);
    doc.push_str(";font-weight:600;}");
    doc.push_str("thead th{white-space:nowrap;}");
    doc.push_str(".math-block{margin:14px 0;padding:14px 16px;background:");
    doc.push_str(card);
    doc.push_str(";border:1px solid ");
    doc.push_str(border);
    doc.push_str(";border-radius:10px;text-align:center;");
    doc.push_str("font-family:'Cambria Math','Times New Roman',Georgia,serif;font-size:20px;overflow-x:auto;}");
    doc.push_str(".math-inline{font-family:'Cambria Math','Times New Roman',Georgia,serif;font-size:1.06em;padding:0 2px;}");
    doc.push_str(".m-frac{display:inline-flex;flex-direction:column;vertical-align:middle;text-align:center;margin:0 3px;font-size:0.92em;}");
    doc.push_str(".m-num{border-bottom:1.3px solid currentColor;padding:0 4px 1px;}");
    doc.push_str(".m-den{padding:1px 4px 0;}");
    doc.push_str(".m-sqrt{display:inline-flex;align-items:baseline;}");
    doc.push_str(".m-rad{font-size:1.15em;margin-right:1px;}");
    doc.push_str(".m-radicand{border-top:1.3px solid currentColor;padding:0 3px;}");
    doc.push_str(".m-op{font-size:1.25em;vertical-align:middle;margin:0 2px;}");
    doc.push_str("var{font-style:italic;}");
    doc.push_str(".note-img{max-width:100%;border-radius:12px;margin:10px 0;box-shadow:0 2px 10px rgba(0,0,0,0.08);}");
    doc.push_str(".presence-banner{display:inline-flex;align-items:center;gap:6px;padding:4px 10px;border-radius:999px;font-size:12.5px;");
    doc.push_str("background:rgba(52,199,89,0.14);color:#248A3D;margin-bottom:10px;font-weight:500;}");
    doc.push_str("hr{border:none;border-top:1px solid ");
    doc.push_str(border);
    doc.push_str(";margin:16px 0;}");
    doc.push_str("</style></head><body>");
    doc.push_str(&body_html);
    doc.push_str("</body></html>");
    doc
}

pub fn markdown_to_plain_text(markdown: &str) -> String {
    extract_snippet(markdown, 500)
}