//! Lightweight LaTeX-to-Unicode pretty printer shared by native renderers.

fn latex_symbol(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "alpha" => "α", "beta" => "β", "gamma" => "γ", "delta" => "δ",
        "epsilon" => "ε", "varepsilon" => "ε", "zeta" => "ζ", "eta" => "η",
        "theta" => "θ", "vartheta" => "ϑ", "iota" => "ι", "kappa" => "κ",
        "varkappa" => "ϰ", "lambda" => "λ", "mu" => "μ", "nu" => "ν", "xi" => "ξ",
        "pi" => "π", "varpi" => "ϖ", "rho" => "ρ", "varrho" => "ϱ", "sigma" => "σ",
        "varsigma" => "ς", "tau" => "τ", "upsilon" => "υ", "phi" => "φ",
        "varphi" => "φ", "chi" => "χ", "psi" => "ψ", "omega" => "ω",
        "Gamma" => "Γ", "Delta" => "Δ", "Theta" => "Θ", "Lambda" => "Λ",
        "Xi" => "Ξ", "Pi" => "Π", "Sigma" => "Σ", "Upsilon" => "Υ", "Phi" => "Φ",
        "Psi" => "Ψ", "Omega" => "Ω",
        "infty" => "∞", "partial" => "∂", "nabla" => "∇", "forall" => "∀",
        "exists" => "∃", "nexists" => "∄", "emptyset" => "∅", "varnothing" => "∅",
        "in" => "∈", "notin" => "∉", "ni" => "∋", "subset" => "⊂", "subseteq" => "⊆",
        "supset" => "⊃", "supseteq" => "⊇", "nsubseteq" => "⊈", "cup" => "∪",
        "cap" => "∩", "setminus" => "∖", "cdot" => "·", "cdots" => "⋯", "ldots" => "…",
        "dots" => "…", "vdots" => "⋮", "ddots" => "⋱", "times" => "×", "div" => "÷",
        "pm" => "±", "mp" => "∓", "ast" => "∗", "star" => "⋆", "circ" => "∘",
        "bullet" => "•", "oplus" => "⊕", "otimes" => "⊗", "odot" => "⊙",
        "leq" => "≤", "le" => "≤", "geq" => "≥", "ge" => "≥", "neq" => "≠",
        "ne" => "≠", "approx" => "≈", "equiv" => "≡", "sim" => "∼", "simeq" => "≃",
        "cong" => "≅", "propto" => "∝", "ll" => "≪", "gg" => "≫", "prec" => "≺",
        "succ" => "≻", "perp" => "⊥", "parallel" => "∥", "angle" => "∠",
        "triangle" => "△", "rightarrow" => "→", "to" => "→", "leftarrow" => "←",
        "gets" => "←", "leftrightarrow" => "↔", "Rightarrow" => "⇒",
        "Leftarrow" => "⇐", "Leftrightarrow" => "⇔", "longrightarrow" => "⟶",
        "longleftarrow" => "⟵", "implies" => "⟹", "iff" => "⟺", "mapsto" => "↦",
        "uparrow" => "↑", "downarrow" => "↓", "sum" => "∑", "prod" => "∏",
        "coprod" => "∐", "int" => "∫", "iint" => "∬", "iiint" => "∭", "oint" => "∮",
        "lim" => "lim", "log" => "log", "ln" => "ln", "lg" => "lg", "exp" => "exp",
        "sin" => "sin", "cos" => "cos", "tan" => "tan", "cot" => "cot",
        "sec" => "sec", "csc" => "csc", "arcsin" => "arcsin", "arccos" => "arccos",
        "arctan" => "arctan", "sinh" => "sinh", "cosh" => "cosh", "tanh" => "tanh",
        "max" => "max", "min" => "min", "sup" => "sup", "inf" => "inf",
        "det" => "det", "dim" => "dim", "ker" => "ker", "deg" => "deg",
        "gcd" => "gcd", "arg" => "arg", "Pr" => "Pr", "mod" => " mod ",
        "therefore" => "∴", "because" => "∵", "degree" => "°", "prime" => "′",
        "ell" => "ℓ", "hbar" => "ℏ", "Re" => "ℜ", "Im" => "ℑ", "aleph" => "ℵ",
        "langle" => "⟨", "rangle" => "⟩", "lfloor" => "⌊", "rfloor" => "⌋",
        "lceil" => "⌈", "rceil" => "⌉", "vert" => "|", "Vert" => "‖",
        "quad" => " ", "qquad" => "  ", "colon" => ":", "ldotp" => ".",
        "textbackslash" => "\\",
        _ => return None,
    })
}

fn sub_map(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀', '1' => '₁', '2' => '₂', '3' => '₃', '4' => '₄',
        '5' => '₅', '6' => '₆', '7' => '₇', '8' => '₈', '9' => '₉',
        '+' => '₊', '-' => '₋', '=' => '₌', '(' => '₍', ')' => '₎',
        'a' => 'ₐ', 'e' => 'ₑ', 'h' => 'ₕ', 'i' => 'ᵢ', 'j' => 'ⱼ',
        'k' => 'ₖ', 'l' => 'ₗ', 'm' => 'ₘ', 'n' => 'ₙ', 'o' => 'ₒ',
        'p' => 'ₚ', 'r' => 'ᵣ', 's' => 'ₛ', 't' => 'ₜ', 'u' => 'ᵤ',
        'v' => 'ᵥ', 'x' => 'ₓ',
        _ => return None,
    })
}

fn sup_map(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰', '1' => '¹', '2' => '²', '3' => '³', '4' => '⁴',
        '5' => '⁵', '6' => '⁶', '7' => '⁷', '8' => '⁸', '9' => '⁹',
        '+' => '⁺', '-' => '⁻', '=' => '⁼', '(' => '⁽', ')' => '⁾',
        'n' => 'ⁿ', 'i' => 'ⁱ',
        _ => return None,
    })
}

fn script_map_all(s: &str, map: fn(char) -> Option<char>) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let mut out = String::new();
    for c in s.chars() {
        if c == ' ' {
            continue;
        }
        out.push(map(c)?);
    }
    Some(out)
}

fn mathbb_char(c: char) -> Option<char> {
    Some(match c {
        'R' => 'ℝ', 'N' => 'ℕ', 'Z' => 'ℤ', 'Q' => 'ℚ', 'C' => 'ℂ',
        'E' => '𝔼', 'P' => 'ℙ', 'H' => 'ℍ',
        _ => return None,
    })
}

fn skip_ws(chars: &[char], i: &mut usize) {
    while *i < chars.len() && chars[*i].is_whitespace() {
        *i += 1;
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    i: usize,
    _marker: std::marker::PhantomData<&'a str>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Parser<'a> {
        Parser {
            chars: src.chars().collect(),
            i: 0,
            _marker: std::marker::PhantomData,
        }
    }

    fn read_command_name(&mut self) -> String {
        let mut name = String::new();
        while self.i < self.chars.len() && self.chars[self.i].is_ascii_alphabetic() {
            name.push(self.chars[self.i]);
            self.i += 1;
        }
        name
    }

    fn read_raw_arg(&mut self) -> String {
        skip_ws(&self.chars, &mut self.i);
        if self.i >= self.chars.len() {
            return String::new();
        }
        if self.chars[self.i] == '{' {
            self.i += 1;
            let mut depth = 1i32;
            let mut out = String::new();
            while self.i < self.chars.len() {
                let c = self.chars[self.i];
                self.i += 1;
                if c == '\\' && self.i < self.chars.len() {
                    let n = self.chars[self.i];
                    if n == '{' || n == '}' || n == '%' || n == '$' || n == '_' || n == '&' || n == '#' || n == ' ' {
                        self.i += 1;
                        out.push(n);
                    } else {
                        out.push(c);
                    }
                    continue;
                }
                if c == '{' {
                    depth += 1;
                    out.push(c);
                } else if c == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                } else {
                    out.push(c);
                }
            }
            out
        } else if self.chars[self.i] == '\\' {
            self.i += 1;
            if self.i < self.chars.len() && self.chars[self.i].is_ascii_alphabetic() {
                let cmd = self.read_command_name();
                if let Some(sym) = latex_symbol(&cmd) {
                    sym.to_string()
                } else {
                    cmd
                }
            } else if self.i < self.chars.len() {
                let c = self.chars[self.i];
                self.i += 1;
                c.to_string()
            } else {
                String::new()
            }
        } else {
            let c = self.chars[self.i];
            self.i += 1;
            c.to_string()
        }
    }

    fn parse_arg(&mut self) -> String {
        skip_ws(&self.chars, &mut self.i);
        if self.i >= self.chars.len() {
            return String::new();
        }
        if self.chars[self.i] == '{' {
            self.i += 1;
            let inner = self.parse_seq(Some('}'));
            self.skip_close_brace();
            inner
        } else if self.chars[self.i] == '\\' {
            self.i += 1;
            self.parse_command()
        } else if self.chars[self.i] == '}' {
            String::new()
        } else {
            let c = self.chars[self.i];
            self.i += 1;
            c.to_string()
        }
    }

    fn skip_close_brace(&mut self) {
        if self.i < self.chars.len() && self.chars[self.i] == '}' {
            self.i += 1;
        }
    }

    fn parse_seq(&mut self, stop: Option<char>) -> String {
        let mut out = String::new();
        while self.i < self.chars.len() {
            let c = self.chars[self.i];
            if let Some(st) = stop {
                if c == st {
                    break;
                }
            }
            match c {
                '}' => {
                    self.i += 1;
                }
                '{' => {
                    self.i += 1;
                    let inner = self.parse_seq(Some('}'));
                    self.skip_close_brace();
                    out.push_str(&inner);
                }
                '\\' => {
                    self.i += 1;
                    let piece = self.parse_command();
                    out.push_str(&piece);
                }
                '^' | '_' => {
                    self.i += 1;
                    let arg = self.parse_arg();
                    let map = if c == '_' { sub_map } else { sup_map };
                    if let Some(mapped) = script_map_all(&arg, map) {
                        out.push_str(&mapped);
                    } else {
                        out.push(c);
                        out.push('(');
                        out.push_str(&arg);
                        out.push(')');
                    }
                }
                '&' => {
                    self.i += 1;
                    out.push(' ');
                }
                '~' => {
                    self.i += 1;
                    out.push(' ');
                }
                '\n' | '\r' | '\t' => {
                    self.i += 1;
                    out.push(' ');
                }
                '\'' => {
                    self.i += 1;
                    out.push('′');
                }
                '%' => {
                    self.i += 1;
                    while self.i < self.chars.len() && self.chars[self.i] != '\n' {
                        self.i += 1;
                    }
                }
                _ => {
                    self.i += 1;
                    out.push(c);
                }
            }
        }
        out
    }

    fn parse_delimiter(&mut self) -> String {
        skip_ws(&self.chars, &mut self.i);
        if self.i >= self.chars.len() {
            return String::new();
        }
        let c = self.chars[self.i];
        if c == '.' {
            self.i += 1;
            return String::new();
        }
        if c == '\\' {
            self.i += 1;
            if self.i >= self.chars.len() {
                return String::new();
            }
            if self.chars[self.i].is_ascii_alphabetic() {
                let cmd = self.read_command_name();
                if cmd == "langle" || cmd == "rangle" || cmd == "vert" || cmd == "Vert"
                    || cmd == "lfloor" || cmd == "rfloor" || cmd == "lceil" || cmd == "rceil"
                {
                    return latex_symbol(&cmd).unwrap_or("").to_string();
                }
                return latex_symbol(&cmd).map(|s| s.to_string()).unwrap_or_default();
            }
            let d = self.chars[self.i];
            self.i += 1;
            return d.to_string();
        }
        self.i += 1;
        c.to_string()
    }

    fn accent(&mut self, mark: char) -> String {
        let arg = self.parse_arg();
        let mut out = String::new();
        for ch in arg.chars() {
            out.push(ch);
            if !ch.is_whitespace() {
                out.push(mark);
            }
        }
        out
    }

    fn parse_command(&mut self) -> String {
        if self.i >= self.chars.len() {
            return String::new();
        }
        let c = self.chars[self.i];
        if !c.is_ascii_alphabetic() {
            self.i += 1;
            return match c {
                ',' | ';' | ':' | ' ' => " ".to_string(),
                '!' | '/' => String::new(),
                '{' => "{".to_string(),
                '}' => "}".to_string(),
                '%' => "%".to_string(),
                '$' => "$".to_string(),
                '&' => "&".to_string(),
                '#' => "#".to_string(),
                '_' => "_".to_string(),
                '\\' => " ".to_string(),
                '|' => "‖".to_string(),
                _ => {
                    let s = c.to_string();
                    latex_symbol(&s).map(|v| v.to_string()).unwrap_or(s)
                }
            };
        }
        let cmd = self.read_command_name();
        if cmd == "operatorname" && self.i < self.chars.len() && self.chars[self.i] == '*' {
            self.i += 1;
        }
        let mut had_space = false;
        while self.i < self.chars.len() && self.chars[self.i].is_whitespace() {
            self.i += 1;
            had_space = true;
        }
        let trail = if had_space && self.i < self.chars.len() {
            let n = self.chars[self.i];
            if n != '}' && n != '^' && n != '_' && n != ')' && n != ']' && n != ',' && n != '.' {
                " "
            } else {
                ""
            }
        } else {
            ""
        };
        match cmd.as_str() {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let a = self.parse_arg();
                let b = self.parse_arg();
                format!("({})/({})", a, b)
            }
            "binom" | "dbinom" | "tbinom" => {
                let a = self.parse_arg();
                let b = self.parse_arg();
                format!("C({}, {})", a, b)
            }
            "sqrt" => {
                let mut idx = String::new();
                skip_ws(&self.chars, &mut self.i);
                if self.i < self.chars.len() && self.chars[self.i] == '[' {
                    self.i += 1;
                    let mut raw = String::new();
                    let mut depth = 1i32;
                    while self.i < self.chars.len() {
                        let c = self.chars[self.i];
                        self.i += 1;
                        if c == '{' {
                            depth += 1;
                        } else if c == '}' {
                            depth -= 1;
                        } else if c == ']' && depth == 1 {
                            break;
                        }
                        raw.push(c);
                    }
                    idx = pretty_latex(&raw);
                }
                let arg = self.parse_arg();
                if idx.is_empty() {
                    format!("√({})", arg)
                } else {
                    let mapped = script_map_all(&idx, sup_map)
                        .unwrap_or_else(|| format!("^({})", idx));
                    format!("{}√({})", mapped, arg)
                }
            }
            "text" | "textrm" | "textnormal" | "mbox" | "hbox" => self.read_raw_arg(),
            "mathrm" | "mathbf" | "mathit" | "mathcal" | "mathscr" | "mathfrak"
            | "mathsf" | "mathtt" | "boldsymbol" | "bm" | "operatorname"
            | "mathbb" => {
                let raw = self.read_raw_arg();
                if cmd == "mathbb" {
                    let mapped: String = raw.chars().map(|c| mathbb_char(c).unwrap_or(c)).collect();
                    mapped
                } else {
                    raw
                }
            }
            "textbf" | "textit" | "emph" => self.read_raw_arg(),
            "textcolor" => {
                let _color = self.read_raw_arg();
                self.parse_arg()
            }
            "color" => {
                let _color = self.read_raw_arg();
                String::new()
            }
            "left" | "right" | "middle" => self.parse_delimiter(),
            "begin" | "end" => {
                let _env = self.read_raw_arg();
                String::new()
            }
            "label" | "nonumber" | "notag" | "limits" | "nolimits" | "displaystyle"
            | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "mathstrut"
            | "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr"
            | "biggl" | "biggr" | "Biggl" | "Biggr" | "tiny" | "small" | "large"
            | "Large" | "huge" | "Huge" => String::new(),
            "phantom" | "hphantom" | "vphantom" => {
                let _ = self.read_raw_arg();
                String::new()
            }
            "tag" => {
                let raw = self.read_raw_arg();
                format!(" ({})", raw)
            }
            "hspace" | "vspace" | "kern" | "mkern" => {
                let _ = self.read_raw_arg();
                " ".to_string()
            }
            "pmod" => {
                let arg = self.parse_arg();
                format!(" (mod {})", arg)
            }
            "overline" | "bar" => self.accent('\u{0305}'),
            "underline" => self.accent('\u{0332}'),
            "vec" => self.accent('\u{20D7}'),
            "hat" | "widehat" => self.accent('\u{0302}'),
            "tilde" | "widetilde" => self.accent('\u{0303}'),
            "dot" => self.accent('\u{0307}'),
            "ddot" => self.accent('\u{0308}'),
            "acute" => self.accent('\u{0301}'),
            "grave" => self.accent('\u{0300}'),
            "breve" => self.accent('\u{0306}'),
            "check" => self.accent('\u{030C}'),
            "overset" | "stackrel" => {
                let top = self.parse_arg();
                let base = self.parse_arg();
                format!("{}({})", base, top)
            }
            "underset" => {
                let bot = self.parse_arg();
                let base = self.parse_arg();
                format!("{}({})", base, bot)
            }
            _ => {
                let base = if let Some(sym) = latex_symbol(&cmd) {
                    sym.to_string()
                } else {
                    cmd
                };
                format!("{}{}", base, trail)
            }
        }
    }
}

/// Convert a LaTeX math expression to a readable Unicode / plain-text form.
pub fn pretty_latex(latex: &str) -> String {
    let mut p = Parser::new(latex);
    let out = p.parse_seq(None);
    let mut cleaned = String::with_capacity(out.len());
    let mut last_space = false;
    for c in out.chars() {
        if c == '\n' || c == '\r' || c == '\t' {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            last_space = c == ' ';
            cleaned.push(c);
        }
    }
    cleaned.trim().to_string()
}
