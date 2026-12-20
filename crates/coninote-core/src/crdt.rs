use crate::json::Json;
use crate::note::{derive_title_from_body, now_epoch_ms};

#[derive(Debug, Clone, Default)]
pub struct EditOp {
    pub note_id: String,
    pub author_id: String,
    pub author_name: String,
    pub platform: String,
    pub lamport_clock: u64,
    pub base_clock: u64,
    pub timestamp_ms: i64,
    pub pos: usize,
    pub delete_len: usize,
    pub insert_text: String,
    pub title: String,
}

pub fn compute_edit_op(
    note_id: &str,
    old_text: &str,
    new_text: &str,
    author_id: &str,
    author_name: &str,
    platform: &str,
    base_clock: u64,
    new_clock: u64,
    ts_ms: i64,
) -> EditOp {
    let mut op = EditOp::default();
    op.note_id = note_id.to_string();
    op.author_id = author_id.to_string();
    op.author_name = author_name.to_string();
    op.platform = platform.to_string();
    op.base_clock = base_clock;
    op.lamport_clock = new_clock;
    op.timestamp_ms = ts_ms;

    let ob = old_text.as_bytes();
    let nb = new_text.as_bytes();
    let min_len = ob.len().min(nb.len());
    let mut prefix = 0usize;
    while prefix < min_len && ob[prefix] == nb[prefix] {
        prefix += 1;
    }
    // Keep byte offsets on UTF-8 character boundaries so slicing never panics
    // on multi-byte text (e.g. CJK or emoji).
    while prefix > 0
        && (!old_text.is_char_boundary(prefix) || !new_text.is_char_boundary(prefix))
    {
        prefix -= 1;
    }
    let mut old_suffix = ob.len();
    let mut new_suffix = nb.len();
    while old_suffix > prefix
        && new_suffix > prefix
        && ob[old_suffix - 1] == nb[new_suffix - 1]
    {
        old_suffix -= 1;
        new_suffix -= 1;
    }
    // If the shared suffix starts inside a multi-byte character, include the
    // whole character in the replaced region rather than splitting it.
    while old_suffix < ob.len() && !old_text.is_char_boundary(old_suffix) {
        old_suffix += 1;
    }
    while new_suffix < nb.len() && !new_text.is_char_boundary(new_suffix) {
        new_suffix += 1;
    }
    op.pos = prefix;
    op.delete_len = old_suffix - prefix;
    op.insert_text = new_text[prefix..new_suffix].to_string();
    op.title = derive_title_from_body(new_text, "New Note");
    op
}

pub fn apply_edit_op(current_text: &str, op: &EditOp) -> String {
    let bytes = current_text.as_bytes();
    let pos = op.pos.min(bytes.len());
    let del = op.delete_len.min(bytes.len() - pos);
    let mut out = Vec::with_capacity(bytes.len() - del + op.insert_text.len());
    out.extend_from_slice(&bytes[..pos]);
    out.extend_from_slice(op.insert_text.as_bytes());
    out.extend_from_slice(&bytes[pos + del..]);
    String::from_utf8_lossy(&out).into_owned()
}

fn split_lines(s: &str) -> Vec<String> {
    let mut lines = Vec::new();
    if s.is_empty() {
        return lines;
    }
    let mut start = 0usize;
    while start <= s.len() {
        match s[start..].find('\n') {
            Some(rel) => {
                let nl = start + rel;
                lines.push(s[start..nl].to_string());
                start = nl + 1;
            }
            None => {
                lines.push(s[start..].to_string());
                break;
            }
        }
    }
    lines
}

fn join_lines(lines: &[String]) -> String {
    lines.join("\n")
}

pub fn three_way_merge(
    base: &str,
    local: &str,
    remote: &str,
    local_clock: u64,
    local_id: &str,
    remote_clock: u64,
    remote_id: &str,
) -> String {
    if local == remote {
        return local.to_string();
    }
    if local == base {
        return remote.to_string();
    }
    if remote == base {
        return local.to_string();
    }

    let b = split_lines(base);
    let l = split_lines(local);
    let r = split_lines(remote);

    let remote_wins_tie = (remote_clock > local_clock)
        || (remote_clock == local_clock && remote_id > local_id);

    if b.is_empty() {
        let mut merged: Vec<String> = Vec::new();
        let (first, second) = if remote_wins_tie { (&l, &r) } else { (&r, &l) };
        merged.extend(first.iter().cloned());
        for line in second.iter() {
            if !merged.iter().any(|x| x == line) {
                merged.push(line.clone());
            }
        }
        return join_lines(&merged);
    }

    let max_len = b.len().max(l.len()).max(r.len());
    let mut out: Vec<String> = Vec::with_capacity(max_len);

    for i in 0..max_len {
        let has_b = i < b.len();
        let has_l = i < l.len();
        let has_r = i < r.len();

        let bv = if has_b { b[i].as_str() } else { "" };
        let lv = if has_l { l[i].as_str() } else { "" };
        let rv = if has_r { r[i].as_str() } else { "" };

        let l_changed = (has_l != has_b) || (lv != bv);
        let r_changed = (has_r != has_b) || (rv != bv);

        if !l_changed && !r_changed {
            if has_b {
                out.push(bv.to_string());
            }
        } else if l_changed && !r_changed {
            if has_l {
                out.push(lv.to_string());
            }
        } else if !l_changed && r_changed {
            if has_r {
                out.push(rv.to_string());
            }
        } else if has_l && has_r && lv == rv {
            out.push(lv.to_string());
        } else if has_l && has_r {
            if !has_b {
                if remote_wins_tie {
                    out.push(lv.to_string());
                    out.push(rv.to_string());
                } else {
                    out.push(rv.to_string());
                    out.push(lv.to_string());
                }
            } else {
                out.push(if remote_wins_tie { rv } else { lv }.to_string());
            }
        } else if has_l && !has_r {
            if !remote_wins_tie {
                out.push(lv.to_string());
            }
        } else if !has_l && has_r {
            if remote_wins_tie {
                out.push(rv.to_string());
            }
        }
    }

    join_lines(&out)
}

pub fn edit_op_to_json(op: &EditOp) -> String {
    let mut o = Json::object();
    o["type"] = Json::from("note_op");
    o["note_id"] = Json::from(op.note_id.as_str());
    o["author_id"] = Json::from(op.author_id.as_str());
    o["author_name"] = Json::from(op.author_name.as_str());
    o["platform"] = Json::from(op.platform.as_str());
    o["lamport_clock"] = Json::from(op.lamport_clock as i64);
    o["base_clock"] = Json::from(op.base_clock as i64);
    o["timestamp_ms"] = Json::from(op.timestamp_ms);
    o["pos"] = Json::from(op.pos as i64);
    o["delete_len"] = Json::from(op.delete_len as i64);
    o["insert_text"] = Json::from(op.insert_text.as_str());
    o["title"] = Json::from(op.title.as_str());
    o.dump()
}

pub fn json_to_edit_op(json_str: &str) -> Option<EditOp> {
    let (o, ok) = Json::parse(json_str);
    if !ok || !o.is_object() {
        return None;
    }
    let mut op = EditOp::default();
    op.note_id = o.at("note_id").as_str().to_string();
    if op.note_id.is_empty() {
        return None;
    }
    op.author_id = o.at("author_id").as_str().to_string();
    op.author_name = o.at("author_name").as_str().to_string();
    op.platform = o.at("platform").as_str().to_string();
    op.lamport_clock = std::cmp::max(0, o.at("lamport_clock").as_i64_or(0)) as u64;
    op.base_clock = std::cmp::max(0, o.at("base_clock").as_i64_or(0)) as u64;
    op.timestamp_ms = o.at("timestamp_ms").as_i64_or(now_epoch_ms());
    op.pos = std::cmp::max(0, o.at("pos").as_i64_or(0)) as usize;
    op.delete_len = std::cmp::max(0, o.at("delete_len").as_i64_or(0)) as usize;
    op.insert_text = o.at("insert_text").as_str().to_string();
    op.title = o.at("title").as_str().to_string();
    Some(op)
}