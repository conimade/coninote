use std::collections::BTreeMap;
use std::ops::{Index, IndexMut};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Default for Json {
    fn default() -> Self {
        Json::Null
    }
}

impl Json {
    pub fn object() -> Json {
        Json::Object(BTreeMap::new())
    }

    pub fn array() -> Json {
        Json::Array(Vec::new())
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
    pub fn is_bool(&self) -> bool {
        matches!(self, Json::Bool(_))
    }
    pub fn is_number(&self) -> bool {
        matches!(self, Json::Number(_))
    }
    pub fn is_string(&self) -> bool {
        matches!(self, Json::String(_))
    }
    pub fn is_array(&self) -> bool {
        matches!(self, Json::Array(_))
    }
    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    pub fn as_bool_or(&self, def: bool) -> bool {
        match self {
            Json::Bool(b) => *b,
            _ => def,
        }
    }

    pub fn as_f64_or(&self, def: f64) -> f64 {
        match self {
            Json::Number(n) => *n,
            _ => def,
        }
    }

    pub fn as_i64_or(&self, def: i64) -> i64 {
        match self {
            Json::Number(n) => *n as i64,
            _ => def,
        }
    }

    pub fn as_i32_or(&self, def: i32) -> i32 {
        match self {
            Json::Number(n) => *n as i32,
            _ => def,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Json::String(s) => s.as_str(),
            _ => "",
        }
    }

    pub fn as_array(&self) -> &[Json] {
        match self {
            Json::Array(a) => a.as_slice(),
            _ => &[],
        }
    }

    pub fn as_array_mut(&mut self) -> &mut Vec<Json> {
        if !self.is_array() {
            *self = Json::Array(Vec::new());
        }
        match self {
            Json::Array(a) => a,
            _ => unreachable!(),
        }
    }

    pub fn as_object(&self) -> &BTreeMap<String, Json> {
        static EMPTY: Option<BTreeMap<String, Json>> = None;
        match self {
            Json::Object(o) => o,
            _ => {
                let _ = &EMPTY;
                empty_object()
            }
        }
    }

    pub fn as_object_mut(&mut self) -> &mut BTreeMap<String, Json> {
        if !self.is_object() {
            *self = Json::Object(BTreeMap::new());
        }
        match self {
            Json::Object(o) => o,
            _ => unreachable!(),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        match self {
            Json::Object(o) => o.contains_key(key),
            _ => false,
        }
    }

    pub fn at(&self, key: &str) -> &Json {
        match self {
            Json::Object(o) => o.get(key).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    pub fn push_back(&mut self, v: Json) {
        self.as_array_mut().push(v);
    }

    pub fn dump(&self) -> String {
        let mut out = String::with_capacity(128);
        self.dump_into(&mut out);
        out
    }

    pub fn escape_string(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    out.push_str(&format!("\\u{:04x}", c as u32));
                }
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    pub fn parse(input: &str) -> (Json, bool) {
        let mut p = Parser {
            s: input.as_bytes(),
            pos: 0,
            failed: false,
        };
        let result = p.parse_value();
        p.skip_ws();
        let ok = !p.failed && p.pos == p.s.len();
        (result, ok)
    }

    pub fn parse_ok(input: &str) -> Json {
        let (j, _) = Json::parse(input);
        j
    }

    fn dump_into(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(n) => {
                let iv = *n as i64;
                if (iv as f64) == *n {
                    out.push_str(&iv.to_string());
                } else {
                    out.push_str(&format!("{}", n));
                }
            }
            Json::String(s) => out.push_str(&Json::escape_string(s)),
            Json::Array(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.dump_into(out);
                }
                out.push(']');
            }
            Json::Object(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Json::escape_string(k));
                    out.push(':');
                    v.dump_into(out);
                }
                out.push('}');
            }
        }
    }
}

fn empty_object() -> &'static BTreeMap<String, Json> {
    static EMPTY: std::sync::OnceLock<BTreeMap<String, Json>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(BTreeMap::new)
}

static NULL: Json = Json::Null;

impl Index<&str> for Json {
    type Output = Json;
    fn index(&self, key: &str) -> &Json {
        self.at(key)
    }
}

impl IndexMut<&str> for Json {
    fn index_mut(&mut self, key: &str) -> &mut Json {
        self.as_object_mut().entry(key.to_string()).or_insert(Json::Null)
    }
}

impl From<bool> for Json {
    fn from(v: bool) -> Json {
        Json::Bool(v)
    }
}
impl From<i32> for Json {
    fn from(v: i32) -> Json {
        Json::Number(v as f64)
    }
}
impl From<i64> for Json {
    fn from(v: i64) -> Json {
        Json::Number(v as f64)
    }
}
impl From<u64> for Json {
    fn from(v: u64) -> Json {
        Json::Number(v as f64)
    }
}
impl From<usize> for Json {
    fn from(v: usize) -> Json {
        Json::Number(v as f64)
    }
}
impl From<f64> for Json {
    fn from(v: f64) -> Json {
        Json::Number(v)
    }
}
impl From<&str> for Json {
    fn from(v: &str) -> Json {
        Json::String(v.to_string())
    }
}
impl From<String> for Json {
    fn from(v: String) -> Json {
        Json::String(v)
    }
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
    failed: bool,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.s.len() {
            let c = self.s[self.pos];
            if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> u8 {
        if self.pos < self.s.len() {
            self.s[self.pos]
        } else {
            0
        }
    }

    fn get(&mut self) -> u8 {
        if self.pos < self.s.len() {
            let c = self.s[self.pos];
            self.pos += 1;
            c
        } else {
            0
        }
    }

    fn append_utf8(out: &mut String, cp: u32) {
        if let Some(c) = char::from_u32(cp) {
            out.push(c);
        }
    }

    fn hex_val(c: u8) -> i32 {
        match c {
            b'0'..=b'9' => (c - b'0') as i32,
            b'a'..=b'f' => (c - b'a' + 10) as i32,
            b'A'..=b'F' => (c - b'A' + 10) as i32,
            _ => -1,
        }
    }

    fn parse_u4(&mut self) -> u32 {
        let mut v: u32 = 0;
        for _ in 0..4 {
            let h = Parser::hex_val(self.get());
            if h < 0 {
                self.failed = true;
                return 0;
            }
            v = (v << 4) | (h as u32);
        }
        v
    }

    fn parse_string(&mut self) -> String {
        if self.get() != b'"' {
            self.failed = true;
            return String::new();
        }
        let mut out = String::new();
        while self.pos < self.s.len() {
            let c = self.get();
            if c == b'"' {
                return out;
            }
            if c == b'\\' {
                let e = self.get();
                match e {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let mut cp = self.parse_u4();
                        if cp >= 0xD800
                            && cp <= 0xDBFF
                            && self.pos + 1 < self.s.len()
                            && self.s[self.pos] == b'\\'
                            && self.s[self.pos + 1] == b'u'
                        {
                            self.pos += 2;
                            let low = self.parse_u4();
                            cp = 0x10000 + (((cp - 0xD800) << 10) | (low.wrapping_sub(0xDC00)));
                        }
                        Self::append_utf8(&mut out, cp);
                    }
                    _ => {
                        self.failed = true;
                        return out;
                    }
                }
            } else {
                // Preserve UTF-8 bytes from input slice
                let start = self.pos - 1;
                let len = utf8_len(c);
                let end = (start + len).min(self.s.len());
                self.pos = end;
                if let Ok(s) = std::str::from_utf8(&self.s[start..end]) {
                    out.push_str(s);
                } else {
                    out.push(c as char);
                }
            }
        }
        self.failed = true;
        out
    }

    fn parse_number(&mut self) -> Json {
        let start = self.pos;
        if self.peek() == b'-' {
            self.pos += 1;
        }
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos < self.s.len() && self.s[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos < self.s.len() && (self.s[self.pos] == b'e' || self.s[self.pos] == b'E') {
            self.pos += 1;
            if self.pos < self.s.len() && (self.s[self.pos] == b'+' || self.s[self.pos] == b'-') {
                self.pos += 1;
            }
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let num_str = std::str::from_utf8(&self.s[start..self.pos]).unwrap_or("");
        match num_str.parse::<f64>() {
            Ok(v) => Json::Number(v),
            Err(_) => {
                self.failed = true;
                Json::Null
            }
        }
    }

    fn parse_array(&mut self) -> Json {
        if self.get() != b'[' {
            self.failed = true;
            return Json::Null;
        }
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == b']' {
            self.pos += 1;
            return Json::Array(arr);
        }
        while self.pos < self.s.len() {
            arr.push(self.parse_value());
            if self.failed {
                return Json::Null;
            }
            self.skip_ws();
            let c = self.get();
            if c == b']' {
                return Json::Array(arr);
            }
            if c != b',' {
                self.failed = true;
                return Json::Null;
            }
        }
        self.failed = true;
        Json::Null
    }

    fn parse_object(&mut self) -> Json {
        if self.get() != b'{' {
            self.failed = true;
            return Json::Null;
        }
        let mut obj = BTreeMap::new();
        self.skip_ws();
        if self.peek() == b'}' {
            self.pos += 1;
            return Json::Object(obj);
        }
        while self.pos < self.s.len() {
            self.skip_ws();
            if self.peek() != b'"' {
                self.failed = true;
                return Json::Null;
            }
            let k = self.parse_string();
            if self.failed {
                return Json::Null;
            }
            self.skip_ws();
            if self.get() != b':' {
                self.failed = true;
                return Json::Null;
            }
            let v = self.parse_value();
            if self.failed {
                return Json::Null;
            }
            obj.insert(k, v);
            self.skip_ws();
            let c = self.get();
            if c == b'}' {
                return Json::Object(obj);
            }
            if c != b',' {
                self.failed = true;
                return Json::Null;
            }
        }
        self.failed = true;
        Json::Null
    }

    fn parse_value(&mut self) -> Json {
        self.skip_ws();
        let c = self.peek();
        if c == b'{' {
            return self.parse_object();
        }
        if c == b'[' {
            return self.parse_array();
        }
        if c == b'"' {
            return Json::String(self.parse_string());
        }
        if c == b't' && self.s[self.pos..].starts_with(b"true") {
            self.pos += 4;
            return Json::Bool(true);
        }
        if c == b'f' && self.s[self.pos..].starts_with(b"false") {
            self.pos += 5;
            return Json::Bool(false);
        }
        if c == b'n' && self.s[self.pos..].starts_with(b"null") {
            self.pos += 4;
            return Json::Null;
        }
        if c == b'-' || c.is_ascii_digit() {
            return self.parse_number();
        }
        self.failed = true;
        Json::Null
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        1
    }
}
