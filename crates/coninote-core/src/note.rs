use crate::json::Json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub attachments: Vec<String>,
    pub pinned: bool,
    pub locked: bool,
    pub lock_hash: String,
    pub deleted: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub lamport_clock: u64,
    pub last_editor_id: String,
    pub last_editor_name: String,
}

impl Note {
    pub fn new() -> Note {
        Note {
            folder: "Notes".to_string(),
            lamport_clock: 1,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FolderInfo {
    pub name: String,
    pub note_count: i32,
}

#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub ip: String,
    pub port: u16,
    pub connected: bool,
    pub connection_state: String,
    pub last_seen_ms: i64,
}

impl Default for PeerInfo {
    fn default() -> Self {
        PeerInfo {
            device_id: String::new(),
            device_name: String::new(),
            platform: String::new(),
            ip: String::new(),
            port: 48321,
            connected: false,
            connection_state: "disconnected".to_string(),
            last_seen_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RemoteCursor {
    pub note_id: String,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub cursor_pos: i32,
    pub line: i32,
    pub updated_ms: i64,
}

#[derive(Debug, Clone)]
pub struct SshConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub remote_dir: String,
    pub identity_file: String,
    pub poll_interval_sec: i32,
    pub realtime_watch: bool,
}

impl Default for SshConfig {
    fn default() -> Self {
        SshConfig {
            enabled: false,
            host: String::new(),
            port: 22,
            username: String::new(),
            remote_dir: "~/coninote".to_string(),
            identity_file: String::new(),
            poll_interval_sec: 3,
            realtime_watch: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SyncStatus {
    pub auto_sync_enabled: bool,
    pub lan_running: bool,
    pub lan_port: u16,
    pub local_ip: String,
    pub device_name: String,
    pub local_note_count: i32,
    pub discovered_peers: i32,
    pub connected_peers: i32,
    pub ssh_connected: bool,
    pub last_sync_ms: i64,
    pub last_message: String,
}

impl Default for SyncStatus {
    fn default() -> Self {
        SyncStatus {
            auto_sync_enabled: true,
            lan_running: false,
            lan_port: 0,
            local_ip: String::new(),
            device_name: String::new(),
            local_note_count: 0,
            discovered_peers: 0,
            connected_peers: 0,
            ssh_connected: false,
            last_sync_ms: 0,
            last_message: "Ready".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimeBucket {
    Pinned = 0,
    Today = 1,
    Yesterday = 2,
    Previous7Days = 3,
    Previous30Days = 4,
    Older = 5,
}

pub fn now_epoch_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(_) => 0,
    }
}

static UUID_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn generate_uuid() -> String {
    let t = now_epoch_ms() as u64;
    let c = UUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id() as u64;
    let mut state = t ^ (pid.wrapping_mul(0x9E3779B97F4A7C15)) ^ c.wrapping_mul(0xBF58476D1CE4E5B9);
    if state == 0 {
        state = 0x123456789ABCDEF;
    }
    let mut next = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545F4914F6CDD1D)
    };
    let mut a = next();
    let mut b = next();
    a = (a & 0xFFFFFFFFFFFF0FFF) | 0x0000000000004000;
    b = (b & 0x3FFFFFFFFFFFFFFF) | 0x8000000000000000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (a >> 32) & 0xFFFFFFFF,
        (a >> 16) & 0xFFFF,
        a & 0xFFFF,
        (b >> 48) & 0xFFFF,
        b & 0xFFFFFFFFFFFF
    )
}

const SHA_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3855, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn rotr(x: u32, n: u32) -> u32 {
    (x >> n) | (x << (32 - n))
}

pub fn sha256_hex(input: &str) -> String {
    let mut data: Vec<u8> = input.as_bytes().to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    for i in (0..8).rev() {
        data.push(((bit_len >> (i * 8)) & 0xFF) as u8);
    }
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut offset = 0;
    while offset < data.len() {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = ((data[offset + i * 4] as u32) << 24)
                | ((data[offset + i * 4 + 1] as u32) << 16)
                | ((data[offset + i * 4 + 2] as u32) << 8)
                | (data[offset + i * 4 + 3] as u32);
        }
        for i in 16..64 {
            let s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
            let s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA_K[i]).wrapping_add(w[i]);
            let s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
        offset += 64;
    }
    let mut out = String::with_capacity(64);
    for v in h.iter() {
        out.push_str(&format!("{:08x}", v));
    }
    out
}

#[cfg(target_os = "windows")]
pub fn get_default_device_name() -> String {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetComputerNameW(lpbuffer: *mut u16, nsize: *mut u32) -> i32;
    }
    let mut buf = [0u16; 257];
    let mut sz: u32 = 257;
    unsafe {
        if GetComputerNameW(buf.as_mut_ptr(), &mut sz) != 0 {
            return String::from_utf16_lossy(&buf[..sz as usize]);
        }
    }
    "Windows-PC".to_string()
}

#[cfg(target_os = "android")]
pub fn get_default_device_name() -> String {
    "Android-Device".to_string()
}

#[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
pub fn get_default_device_name() -> String {
    extern "C" {
        fn gethostname(name: *mut i8, len: usize) -> i32;
    }
    let mut buf = [0i8; 128];
    unsafe {
        if gethostname(buf.as_mut_ptr(), buf.len() - 1) == 0 && buf[0] != 0 {
            let cstr = std::ffi::CStr::from_ptr(buf.as_ptr());
            if let Ok(s) = cstr.to_str() {
                return s.to_string();
            }
        }
    }
    "Linux-Host".to_string()
}

pub fn get_platform_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "android")]
    {
        "android"
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
    {
        "linux"
    }
}

pub fn trim_yaml(s: &str) -> &str {
    s.trim_matches(|c| c == ' ' || c == '\t' || c == '\r' || c == '\n')
}

fn unquote_yaml(s: &str) -> String {
    let s = trim_yaml(s);
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    s.to_string()
}

fn quote_yaml(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '\\' {
            out.push_str("\\\\");
        } else if c == '"' {
            out.push_str("\\\"");
        } else if c == '\n' {
            out.push_str("\\n");
        } else if c == '\r' {
        } else {
            out.push(c);
        }
    }
    out.push('"');
    out
}

/// Characters allowed in a note tag / hashtag.
///
/// Letters and digits from any script (including CJK), `_`, `-`, `/` and
/// emoji / combining marks are allowed. Punctuation and whitespace (including
/// Chinese punctuation such as `，。！？、；：` and full-width brackets) are not,
/// so `#中文，后面` yields the tag `中文` rather than swallowing the comma.
pub fn is_tag_char(c: char) -> bool {
    if c.is_alphanumeric() || c == '_' || c == '-' || c == '/' {
        return true;
    }
    let u = c as u32;
    (0x1F000..=0x1FAFF).contains(&u)
        || (0x2600..=0x27BF).contains(&u)
        || (0xFE00..=0xFE0F).contains(&u)
        || u == 0x200D
        || (0x0300..=0x036F).contains(&u)
}

/// Whether a `#` may start a tag after the given preceding character.
///
/// A tag can start at the beginning of text, after whitespace, or after
/// punctuation (so `中文，#标签` and `【#标签】` work), but not inside a word,
/// URL fragment or escape sequence (`C#`, `a#b`, `\#`).
pub fn is_tag_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(c) => !(is_tag_char(c) || c == '#' || c == '\\' || c == '&'),
    }
}

pub fn extract_tags(markdown: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut add_unique = |t: &str| {
        if t.is_empty() {
            return;
        }
        let low = t.to_ascii_lowercase();
        if !tags.iter().any(|x| x == &low) {
            tags.push(low);
        }
    };
    let b = markdown.as_bytes();
    let mut in_code = false;
    let mut i = 0;
    while i < b.len() {
        if i + 3 <= b.len() && b[i] == b'`' && b[i + 1] == b'`' && b[i + 2] == b'`' {
            in_code = !in_code;
            i += 3;
            continue;
        }
        if in_code {
            i += char_len_at(markdown, i);
            continue;
        }
        if b[i] == b'#' {
            let at_boundary = is_tag_boundary(markdown[..i].chars().next_back());
            if at_boundary && i + 1 < b.len() {
                let mut j = i + 1;
                let mut chars = markdown[j..].chars();
                while let Some(ch) = chars.next() {
                    if is_tag_char(ch) {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if j > i + 1 {
                    add_unique(&markdown[i + 1..j]);
                    i = j;
                    continue;
                }
            }
        }
        i += char_len_at(markdown, i);
    }
    tags
}

fn char_len_at(s: &str, i: usize) -> usize {
    s[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
}

pub fn extract_wiki_links(markdown: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();
    let mut pos = 0;
    while let Some(p) = markdown[pos..].find("[[") {
        let start = pos + p;
        let end = match markdown[start + 2..].find("]]") {
            Some(e) => start + 2 + e,
            None => break,
        };
        let target = trim_yaml(&markdown[start + 2..end]).to_string();
        if !target.is_empty() && !links.iter().any(|x| x == &target) {
            links.push(target);
        }
        pos = end + 2;
    }
    links
}

pub fn extract_attachments(markdown: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let b = markdown.as_bytes();
    let mut pos = 0;
    while let Some(p) = markdown[pos..].find("attachments/") {
        let start = pos + p + 12;
        let mut end = start;
        while end < b.len() {
            let ch = b[end];
            if ch == b')' || ch == b'"' || ch == b'\'' || ch == b'\n' || ch == b' ' {
                break;
            }
            end += 1;
        }
        if end > start {
            let f = markdown[start..end].to_string();
            if !files.iter().any(|x| x == &f) {
                files.push(f);
            }
        }
        pos = if end > pos { end } else { pos + p + 12 };
        if pos >= b.len() {
            break;
        }
    }
    files
}

pub fn derive_title_from_body(body: &str, fallback: &str) -> String {
    for raw_line in body.split('\n') {
        let mut line = trim_yaml(raw_line).to_string();
        if line.is_empty() {
            continue;
        }
        while line.starts_with('#') || line.starts_with(' ') {
            line.remove(0);
        }
        if line.starts_with("- [ ] ") || line.starts_with("- [x] ") || line.starts_with("- [X] ") {
            if line.len() >= 6 {
                line = line[6..].to_string();
            }
        }
        let line = trim_yaml(&line).to_string();
        if !line.is_empty() {
            let plain = crate::block_doc::BlockDocument::inline_to_plain(&line);
            if plain != line {
                // Rich inline title: truncate by visible text length so the
                // formatting tags stay intact.
                if plain.len() > 80 {
                    return crate::block_doc::BlockDocument::truncate_inline_markdown(&line, 80);
                }
                return line;
            }
            if line.len() > 80 {
                let mut end = 80;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                return line[..end].to_string();
            }
            return line;
        }
    }
    fallback.to_string()
}

pub fn extract_snippet(body: &str, max_chars: usize) -> String {
    let mut skipped_title = false;
    let mut out = String::new();
    for raw_line in body.split('\n') {
        let mut t = trim_yaml(raw_line).to_string();
        if t.is_empty() {
            continue;
        }
        if !skipped_title {
            skipped_title = true;
            continue;
        }
        if t.starts_with("```") || t == "$$" || t == "---" {
            continue;
        }
        if t.starts_with("- [ ] ") {
            t = format!("○ {}", &t[6.min(t.len())..]);
        } else if t.starts_with("- [x] ") || t.starts_with("- [X] ") {
            t = format!("✓ {}", &t[6.min(t.len())..]);
        } else if t.starts_with('#') {
            let mut p = 0;
            let bytes = t.as_bytes();
            while p < bytes.len() && (bytes[p] == b'#' || bytes[p] == b' ') {
                p += 1;
            }
            t = t[p..].to_string();
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&t);
        if out.len() >= max_chars {
            break;
        }
    }
    if out.len() > max_chars {
        let mut cut = max_chars;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        let mut trimmed = out[..cut].to_string();
        trimmed.push('…');
        return trimmed;
    }
    out
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TmWin {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
}

#[cfg(target_os = "windows")]
fn to_local_tm(epoch_ms: i64) -> TmWin {
    #[link(name = "ucrt")]
    extern "C" {
        fn _localtime64_s(tm: *mut TmWin, time: *const i64) -> i32;
    }
    let tt = (epoch_ms / 1000) as i64;
    let mut out = TmWin::default();
    unsafe {
        _localtime64_s(&mut out, &tt);
    }
    out
}

#[cfg(not(target_os = "windows"))]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TmUnix {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
    tm_gmtoff: i64,
    tm_zone: *const i8,
}

#[cfg(not(target_os = "windows"))]
fn to_local_tm(epoch_ms: i64) -> TmWin {
    use std::mem::zeroed;
    extern "C" {
        fn localtime_r(time: *const i64, tm: *mut TmUnix) -> *mut TmUnix;
    }
    let tt = (epoch_ms / 1000) as i64;
    unsafe {
        let mut t: TmUnix = zeroed();
        localtime_r(&tt, &mut t);
        TmWin {
            tm_sec: t.tm_sec,
            tm_min: t.tm_min,
            tm_hour: t.tm_hour,
            tm_mday: t.tm_mday,
            tm_mon: t.tm_mon,
            tm_year: t.tm_year,
            tm_wday: t.tm_wday,
            tm_yday: t.tm_yday,
            tm_isdst: t.tm_isdst,
        }
    }
}

pub fn format_relative_date(epoch_ms: i64) -> String {
    if epoch_ms <= 0 {
        return String::new();
    }
    let now = now_epoch_ms();
    let tm_now = to_local_tm(now);
    let tm_val = to_local_tm(epoch_ms);
    if tm_now.tm_year == tm_val.tm_year && tm_now.tm_yday == tm_val.tm_yday {
        return format!("{:02}:{:02}", tm_val.tm_hour, tm_val.tm_min);
    }
    if tm_now.tm_year == tm_val.tm_year && tm_now.tm_yday == tm_val.tm_yday + 1 {
        return "Yesterday".to_string();
    }
    let diff_days = (now - epoch_ms) / (1000i64 * 60 * 60 * 24);
    if diff_days >= 0 && diff_days < 7 {
        let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        let idx = ((tm_val.tm_wday % 7) + 7) % 7;
        return days[idx as usize].to_string();
    }
    format!("{}/{}/{}", tm_val.tm_mon + 1, tm_val.tm_mday, (tm_val.tm_year + 1900) % 100)
}

pub fn classify_time_bucket(note: &Note, now_ms: i64) -> TimeBucket {
    if note.pinned {
        return TimeBucket::Pinned;
    }
    let ts = if note.updated_at > 0 { note.updated_at } else { note.created_at };
    let tm_now = to_local_tm(now_ms);
    let tm_val = to_local_tm(ts);
    if tm_now.tm_year == tm_val.tm_year && tm_now.tm_yday == tm_val.tm_yday {
        return TimeBucket::Today;
    }
    if tm_now.tm_year == tm_val.tm_year && tm_now.tm_yday == tm_val.tm_yday + 1 {
        return TimeBucket::Yesterday;
    }
    let diff_days = (now_ms - ts) / (1000i64 * 60 * 60 * 24);
    if diff_days < 7 {
        return TimeBucket::Previous7Days;
    }
    if diff_days < 30 {
        return TimeBucket::Previous30Days;
    }
    TimeBucket::Older
}

pub fn time_bucket_label(bucket: TimeBucket) -> &'static str {
    match bucket {
        TimeBucket::Pinned => "Pinned",
        TimeBucket::Today => "Today",
        TimeBucket::Yesterday => "Yesterday",
        TimeBucket::Previous7Days => "Previous 7 Days",
        TimeBucket::Previous30Days => "Previous 30 Days",
        TimeBucket::Older => "Older",
    }
}

pub fn toggle_checklist_item(markdown: &mut String, checkbox_index: i32) -> bool {
    if checkbox_index < 0 {
        return false;
    }
    let mut current = 0;
    let bytes = markdown.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let line_start = pos;
        let line_end = match markdown[pos..].find('\n') {
            Some(idx) => pos + idx,
            None => bytes.len(),
        };
        let mut p = line_start;
        while p < line_end && (bytes[p] == b' ' || bytes[p] == b'\t') {
            p += 1;
        }
        if p + 5 <= line_end
            && (bytes[p] == b'-' || bytes[p] == b'*' || bytes[p] == b'+')
            && bytes[p + 1] == b' '
            && bytes[p + 2] == b'['
            && bytes[p + 4] == b']'
        {
            let mark = bytes[p + 3];
            if mark == b' ' || mark == b'x' || mark == b'X' {
                if current == checkbox_index {
                    let new_ch = if mark == b' ' { b'x' } else { b' ' };
                    unsafe {
                        markdown.as_bytes_mut()[p + 3] = new_ch;
                    }
                    return true;
                }
                current += 1;
            }
        }
        pos = if line_end < bytes.len() { line_end + 1 } else { bytes.len() };
    }
    false
}

pub fn serialize_note_markdown(note: &Note) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("id: {}\n", quote_yaml(&note.id)));
    out.push_str(&format!("title: {}\n", quote_yaml(&note.title)));
    out.push_str(&format!("folder: {}\n", quote_yaml(&note.folder)));
    out.push_str(&format!("pinned: {}\n", if note.pinned { "true" } else { "false" }));
    out.push_str(&format!("locked: {}\n", if note.locked { "true" } else { "false" }));
    if !note.lock_hash.is_empty() {
        out.push_str(&format!("lock_hash: {}\n", quote_yaml(&note.lock_hash)));
    }
    out.push_str(&format!("deleted: {}\n", if note.deleted { "true" } else { "false" }));
    out.push_str(&format!("created_at: {}\n", note.created_at));
    out.push_str(&format!("updated_at: {}\n", note.updated_at));
    out.push_str(&format!("lamport_clock: {}\n", note.lamport_clock));
    out.push_str(&format!("last_editor_id: {}\n", quote_yaml(&note.last_editor_id)));
    out.push_str(&format!("last_editor_name: {}\n", quote_yaml(&note.last_editor_name)));
    if !note.tags.is_empty() {
        out.push_str("tags: [");
        for (i, t) in note.tags.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&quote_yaml(t));
        }
        out.push_str("]\n");
    }
    out.push_str("---\n");
    out.push_str(&note.body);
    out
}

pub fn parse_note_markdown(content: &str, fallback_id: &str) -> Note {
    let mut n = Note::new();
    n.id = if fallback_id.is_empty() { generate_uuid() } else { fallback_id.to_string() };
    let has_fm = content.starts_with("---\n") || content.starts_with("---\r\n");
    let mut body_set = false;
    if has_fm {
        if let Some(first_nl) = content.find('\n') {
            let start = first_nl + 1;
            if let Some(end_rel) = content[start..].find("\n---") {
                let end = start + end_rel;
                let fm = &content[start..end];
                for line in fm.split('\n') {
                    let line = line.trim_end_matches('\r');
                    let colon = match line.find(':') {
                        Some(c) => c,
                        None => continue,
                    };
                    let k = trim_yaml(&line[..colon]);
                    let v = trim_yaml(&line[colon + 1..]);
                    match k {
                        "id" => n.id = unquote_yaml(v),
                        "title" => n.title = unquote_yaml(v),
                        "folder" => n.folder = unquote_yaml(v),
                        "pinned" => n.pinned = v == "true",
                        "locked" => n.locked = v == "true",
                        "lock_hash" => n.lock_hash = unquote_yaml(v),
                        "deleted" => n.deleted = v == "true",
                        "created_at" => n.created_at = v.parse().unwrap_or(0),
                        "updated_at" => n.updated_at = v.parse().unwrap_or(0),
                        "lamport_clock" => n.lamport_clock = v.parse().unwrap_or(1),
                        "last_editor_id" => n.last_editor_id = unquote_yaml(v),
                        "last_editor_name" => n.last_editor_name = unquote_yaml(v),
                        _ => {}
                    }
                }
                if let Some(bs_rel) = content[end + 4..].find('\n') {
                    let bs = end + 4 + bs_rel;
                    n.body = content[bs + 1..].to_string();
                } else {
                    n.body.clear();
                }
                body_set = true;
            }
        }
    }
    if !body_set {
        n.body = content.to_string();
    }
    if n.folder.is_empty() {
        n.folder = "Notes".to_string();
    }
    if n.title.is_empty() {
        n.title = derive_title_from_body(&n.body, "New Note");
    }
    if n.created_at == 0 {
        n.created_at = now_epoch_ms();
    }
    if n.updated_at == 0 {
        n.updated_at = n.created_at;
    }
    n.tags = extract_tags(&n.body);
    n.attachments = extract_attachments(&n.body);
    n
}

pub fn note_to_json_str(note: &Note) -> String {
    let mut o = Json::object();
    o["id"] = Json::from(note.id.as_str());
    o["title"] = Json::from(note.title.as_str());
    o["body"] = Json::from(note.body.as_str());
    o["folder"] = Json::from(note.folder.as_str());
    o["pinned"] = Json::from(note.pinned);
    o["locked"] = Json::from(note.locked);
    o["lock_hash"] = Json::from(note.lock_hash.as_str());
    o["deleted"] = Json::from(note.deleted);
    o["created_at"] = Json::from(note.created_at);
    o["updated_at"] = Json::from(note.updated_at);
    o["lamport_clock"] = Json::from(note.lamport_clock as i64);
    o["last_editor_id"] = Json::from(note.last_editor_id.as_str());
    o["last_editor_name"] = Json::from(note.last_editor_name.as_str());
    let mut tags = Json::array();
    for t in &note.tags {
        tags.push_back(Json::from(t.as_str()));
    }
    o["tags"] = tags;
    let mut atts = Json::array();
    for a in &note.attachments {
        atts.push_back(Json::from(a.as_str()));
    }
    o["attachments"] = atts;
    o.dump()
}

pub fn json_str_to_note(json_str: &str) -> Option<Note> {
    let (o, ok) = Json::parse(json_str);
    if !ok || !o.is_object() {
        return None;
    }
    let mut n = Note::new();
    n.id = o.at("id").as_str().to_string();
    if n.id.is_empty() {
        return None;
    }
    n.title = o.at("title").as_str().to_string();
    n.body = o.at("body").as_str().to_string();
    n.folder = o.at("folder").as_str().to_string();
    if n.folder.is_empty() {
        n.folder = "Notes".to_string();
    }
    n.pinned = o.at("pinned").as_bool_or(false);
    n.locked = o.at("locked").as_bool_or(false);
    n.lock_hash = o.at("lock_hash").as_str().to_string();
    n.deleted = o.at("deleted").as_bool_or(false);
    n.created_at = o.at("created_at").as_i64_or(now_epoch_ms());
    n.updated_at = o.at("updated_at").as_i64_or(n.created_at);
    n.lamport_clock = std::cmp::max(1, o.at("lamport_clock").as_i64_or(1)) as u64;
    n.last_editor_id = o.at("last_editor_id").as_str().to_string();
    n.last_editor_name = o.at("last_editor_name").as_str().to_string();
    n.tags = extract_tags(&n.body);
    n.attachments = extract_attachments(&n.body);
    Some(n)
}
