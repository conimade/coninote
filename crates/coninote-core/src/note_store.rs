use crate::block_doc::BlockDocument;
use crate::crdt::three_way_merge;
use crate::json::Json;
use crate::note::{
    derive_title_from_body, extract_attachments, extract_tags, generate_uuid,
    get_default_device_name, now_epoch_ms, parse_note_markdown, serialize_note_markdown, sha256_hex,
    FolderInfo, Note, SshConfig,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Inner {
    device_id: String,
    device_name: String,
    notes: Vec<Note>,
    custom_folders: Vec<String>,
    ssh_config: SshConfig,
    auto_sync: bool,
    known_devices: Vec<String>,
}

pub struct NoteStore {
    data_dir: String,
    inner: Mutex<Inner>,
}

/// Only allow plain attachment file names (no path separators / traversal).
pub fn sanitize_attachment_name(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() || n == "." || n == ".." || n.len() > 240 {
        return None;
    }
    if n.chars().any(|c| c == '/' || c == '\\' || c == ':' || c == '\0') {
        return None;
    }
    Some(n.to_string())
}

fn read_file_all(p: &Path) -> String {
    match fs::read(p) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => String::new(),
    }
}

fn write_file_all(p: &Path, content: &str) -> bool {
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(p, content.as_bytes()).is_ok()
}

/// Write a file atomically: temp file -> fsync -> rename over target.
fn write_file_atomic(p: &Path, content: &str) -> bool {
    use std::io::Write;
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = p.with_extension("json.tmp");
    let ok = (|| -> bool {
        let mut f = match fs::File::create(&tmp) {
            Ok(f) => f,
            Err(_) => return false,
        };
        if f.write_all(content.as_bytes()).is_err() {
            return false;
        }
        if f.sync_all().is_err() {
            return false;
        }
        drop(f);
        fs::rename(&tmp, p).is_ok()
    })();
    if !ok {
        let _ = fs::remove_file(&tmp);
    }
    ok
}

impl NoteStore {
    pub fn new(data_dir: &str) -> NoteStore {
        NoteStore {
            data_dir: data_dir.to_string(),
            inner: Mutex::new(Inner {
                device_id: String::new(),
                device_name: String::new(),
                notes: Vec::new(),
                custom_folders: Vec::new(),
                ssh_config: SshConfig::default(),
                auto_sync: true,
                known_devices: Vec::new(),
            }),
        }
    }

    pub fn data_dir(&self) -> &str {
        &self.data_dir
    }

    pub fn notes_dir(&self) -> String {
        Path::new(&self.data_dir)
            .join("notes")
            .to_string_lossy()
            .into_owned()
    }

    pub fn attachments_dir(&self) -> String {
        Path::new(&self.data_dir)
            .join("attachments")
            .to_string_lossy()
            .into_owned()
    }

    fn note_path(&self, id: &str) -> PathBuf {
        Path::new(&self.data_dir)
            .join("notes")
            .join(format!("{}.md", id))
    }

    fn settings_path(&self) -> PathBuf {
        Path::new(&self.data_dir).join("settings.json")
    }

    fn known_devices_path(&self) -> PathBuf {
        Path::new(&self.data_dir).join("known_devices.json")
    }

    pub fn device_id(&self) -> String {
        self.inner.lock().unwrap().device_id.clone()
    }

    pub fn device_name(&self) -> String {
        self.inner.lock().unwrap().device_name.clone()
    }

    pub fn set_device_name(&self, name: &str) {
        let mut inner = self.inner.lock().unwrap();
        if !name.is_empty() {
            inner.device_name = name.to_string();
            self.save_settings_unlocked(&inner);
        }
    }

    fn load_known_devices_unlocked(&self, inner: &mut Inner) {
        inner.known_devices.clear();
        let raw = read_file_all(&self.known_devices_path());
        if raw.is_empty() {
            return;
        }
        let (j, ok) = Json::parse(&raw);
        if !ok || !j.is_array() {
            return;
        }
        for item in j.as_array() {
            if !item.is_string() {
                continue;
            }
            let name = item.as_str().trim();
            if !name.is_empty() && !inner.known_devices.iter().any(|d| d == name) {
                inner.known_devices.push(name.to_string());
            }
        }
    }

    pub fn known_devices(&self) -> Vec<String> {
        self.inner.lock().unwrap().known_devices.clone()
    }

    pub fn is_known_device(&self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let inner = self.inner.lock().unwrap();
        inner.known_devices.iter().any(|d| d == name)
    }

    /// Remember a device name that has successfully completed a connection handshake.
    /// Returns true when the device was newly added and persisted.
    pub fn remember_device(&self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.known_devices.iter().any(|d| d == name) {
            return false;
        }
        inner.known_devices.push(name.to_string());
        let mut arr = Json::array();
        for d in &inner.known_devices {
            arr.push_back(Json::from(d.as_str()));
        }
        write_file_atomic(&self.known_devices_path(), &arr.dump())
    }

    fn save_settings_unlocked(&self, inner: &Inner) {
        let mut j = Json::object();
        j["device_id"] = Json::from(inner.device_id.as_str());
        j["device_name"] = Json::from(inner.device_name.as_str());
        j["auto_sync"] = Json::from(inner.auto_sync);
        let mut folders = Json::array();
        for f in &inner.custom_folders {
            folders.push_back(Json::from(f.as_str()));
        }
        j["folders"] = folders;
        let mut sc = Json::object();
        sc["enabled"] = Json::from(inner.ssh_config.enabled);
        sc["host"] = Json::from(inner.ssh_config.host.as_str());
        sc["port"] = Json::from(inner.ssh_config.port as i64);
        sc["username"] = Json::from(inner.ssh_config.username.as_str());
        sc["remote_dir"] = Json::from(inner.ssh_config.remote_dir.as_str());
        sc["identity_file"] = Json::from(inner.ssh_config.identity_file.as_str());
        sc["poll_interval_sec"] = Json::from(inner.ssh_config.poll_interval_sec);
        sc["realtime_watch"] = Json::from(inner.ssh_config.realtime_watch);
        j["ssh"] = sc;
        write_file_all(&self.settings_path(), &j.dump());
    }

    fn load_settings_unlocked(&self, inner: &mut Inner) {
        let raw = read_file_all(&self.settings_path());
        if raw.is_empty() {
            return;
        }
        let (j, ok) = Json::parse(&raw);
        if !ok || !j.is_object() {
            return;
        }
        inner.device_id = j.at("device_id").as_str().to_string();
        inner.device_name = j.at("device_name").as_str().to_string();
        if inner.device_name.is_empty() {
            inner.device_name = get_default_device_name();
        }
        inner.auto_sync = j.at("auto_sync").as_bool_or(true);
        inner.custom_folders.clear();
        for f in j.at("folders").as_array() {
            if f.is_string() && !f.as_str().is_empty() {
                inner.custom_folders.push(f.as_str().to_string());
            }
        }
        let sc = j.at("ssh");
        if sc.is_object() {
            inner.ssh_config.enabled = sc.at("enabled").as_bool_or(false);
            inner.ssh_config.host = sc.at("host").as_str().to_string();
            inner.ssh_config.port = sc.at("port").as_i64_or(22) as u16;
            inner.ssh_config.username = sc.at("username").as_str().to_string();
            inner.ssh_config.remote_dir = sc.at("remote_dir").as_str().to_string();
            if inner.ssh_config.remote_dir.is_empty() {
                inner.ssh_config.remote_dir = "~/coninote".to_string();
            }
            inner.ssh_config.identity_file = sc.at("identity_file").as_str().to_string();
            inner.ssh_config.poll_interval_sec =
                std::cmp::max(1, sc.at("poll_interval_sec").as_i32_or(3));
            inner.ssh_config.realtime_watch = sc.at("realtime_watch").as_bool_or(true);
        }
    }

    pub fn init(&self) -> bool {
        self.init_with_device_name(None)
    }

    /// Initialize the store, optionally providing a platform-specific preferred
    /// device name (for example the Android model name). The preferred name is
    /// used for new installs and to migrate the legacy generic
    /// "Android-Device" name, while any custom name chosen by the user is kept.
    pub fn init_with_device_name(&self, preferred_device_name: Option<&str>) -> bool {
        let notes_dir = self.notes_dir();
        let att_dir = self.attachments_dir();
        let _ = fs::create_dir_all(&notes_dir);
        let _ = fs::create_dir_all(&att_dir);
        {
            let mut inner = self.inner.lock().unwrap();
            self.load_settings_unlocked(&mut inner);
            self.load_known_devices_unlocked(&mut inner);
            let preferred = preferred_device_name
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            if inner.device_id.is_empty() {
                inner.device_id = generate_uuid();
                inner.device_name = preferred
                    .map(|s| s.to_string())
                    .unwrap_or_else(get_default_device_name);
                self.save_settings_unlocked(&inner);
            } else if let Some(name) = preferred {
                if inner.device_name.is_empty() || inner.device_name == "Android-Device" {
                    inner.device_name = name.to_string();
                    self.save_settings_unlocked(&inner);
                }
            }
            if inner.custom_folders.is_empty() {
                inner.custom_folders = vec![
                    "Notes".to_string(),
                    "Work".to_string(),
                    "Study".to_string(),
                    "Personal".to_string(),
                ];
            }
            inner.notes.clear();
            if let Ok(entries) = fs::read_dir(&notes_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
                        continue;
                    }
                    let content = read_file_all(&path);
                    let fallback = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    inner.notes.push(parse_note_markdown(&content, &fallback));
                }
            }
        }
        true
    }

    pub fn reload(&self) {
        let notes_dir = self.notes_dir();
        let mut inner = self.inner.lock().unwrap();
        inner.notes.clear();
        if let Ok(entries) = fs::read_dir(&notes_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let content = read_file_all(&path);
                let fallback = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                inner.notes.push(parse_note_markdown(&content, &fallback));
            }
        }
    }

    fn write_note_file_unlocked(&self, note: &Note) -> bool {
        write_file_all(&self.note_path(&note.id), &serialize_note_markdown(note))
    }

    pub fn create_note(&self, folder: &str, title: &str, body: &str) -> Note {
        let mut inner = self.inner.lock().unwrap();
        let mut n = Note::new();
        n.id = generate_uuid();
        n.folder = if folder.is_empty() {
            "Notes".to_string()
        } else {
            folder.to_string()
        };
        n.body = body.to_string();
        n.title = if title.is_empty() {
            derive_title_from_body(body, "New Note")
        } else {
            title.to_string()
        };
        n.created_at = now_epoch_ms();
        n.updated_at = n.created_at;
        n.lamport_clock = 1;
        n.last_editor_id = inner.device_id.clone();
        n.last_editor_name = inner.device_name.clone();
        n.tags = extract_tags(&n.body);
        n.attachments = extract_attachments(&n.body);
        self.write_note_file_unlocked(&n);
        inner.notes.push(n.clone());
        if !inner.custom_folders.iter().any(|f| f == &n.folder) {
            inner.custom_folders.push(n.folder.clone());
            self.save_settings_unlocked(&inner);
        }
        n
    }

    pub fn get_note(&self, id: &str) -> Option<Note> {
        let inner = self.inner.lock().unwrap();
        inner.notes.iter().find(|n| n.id == id).cloned()
    }

    pub fn save_note(&self, incoming: &Note, bump_clock: bool) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let device_id = inner.device_id.clone();
        let device_name = inner.device_name.clone();
        let mut updated = incoming.clone();
        updated.tags = extract_tags(&updated.body);
        updated.attachments = extract_attachments(&updated.body);
        if updated.title.is_empty() {
            updated.title = derive_title_from_body(&updated.body, "New Note");
        }
        for n in inner.notes.iter_mut() {
            if n.id == updated.id {
                if bump_clock {
                    updated.lamport_clock = n.lamport_clock.max(updated.lamport_clock) + 1;
                    updated.updated_at = now_epoch_ms();
                    updated.last_editor_id = device_id.clone();
                    updated.last_editor_name = device_name.clone();
                }
                *n = updated;
                return self.write_note_file_unlocked(n);
            }
        }
        if bump_clock {
            updated.lamport_clock = updated.lamport_clock.max(1);
            updated.updated_at = now_epoch_ms();
            updated.last_editor_id = device_id;
            updated.last_editor_name = device_name;
        }
        inner.notes.push(updated.clone());
        self.write_note_file_unlocked(&updated)
    }

    pub fn upsert_remote_note(&self, remote_note: &Note, base_body: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        for local in inner.notes.iter_mut() {
            if local.id == remote_note.id {
                if remote_note.lamport_clock == local.lamport_clock
                    && remote_note.body == local.body
                    && remote_note.title == local.title
                    && remote_note.pinned == local.pinned
                    && remote_note.deleted == local.deleted
                    && remote_note.locked == local.locked
                {
                    return false;
                }
                let remote_newer = (remote_note.lamport_clock > local.lamport_clock)
                    || (remote_note.lamport_clock == local.lamport_clock
                        && remote_note.updated_at > local.updated_at);
                let mut merged_body = remote_note.body.clone();
                if !base_body.is_empty() && local.body != remote_note.body {
                    merged_body = three_way_merge(
                        base_body,
                        &local.body,
                        &remote_note.body,
                        local.lamport_clock,
                        &local.last_editor_id,
                        remote_note.lamport_clock,
                        &remote_note.last_editor_id,
                    );
                } else if !remote_newer && local.body != remote_note.body {
                    merged_body = local.body.clone();
                }
                let changed = (merged_body != local.body)
                    || (remote_newer
                        && (remote_note.title != local.title
                            || remote_note.pinned != local.pinned
                            || remote_note.deleted != local.deleted
                            || remote_note.folder != local.folder));
                if !changed {
                    return false;
                }
                if remote_newer {
                    local.title = if remote_note.title.is_empty() {
                        derive_title_from_body(&merged_body, "New Note")
                    } else {
                        remote_note.title.clone()
                    };
                    local.folder = remote_note.folder.clone();
                    local.pinned = remote_note.pinned;
                    local.locked = remote_note.locked;
                    local.lock_hash = remote_note.lock_hash.clone();
                    local.deleted = remote_note.deleted;
                    local.updated_at = local.updated_at.max(remote_note.updated_at);
                    local.last_editor_id = remote_note.last_editor_id.clone();
                    local.last_editor_name = remote_note.last_editor_name.clone();
                }
                local.body = merged_body;
                local.lamport_clock = local.lamport_clock.max(remote_note.lamport_clock);
                local.tags = extract_tags(&local.body);
                local.attachments = extract_attachments(&local.body);
                self.write_note_file_unlocked(local);
                return true;
            }
        }
        let mut added = remote_note.clone();
        added.tags = extract_tags(&added.body);
        added.attachments = extract_attachments(&added.body);
        if added.title.is_empty() {
            added.title = derive_title_from_body(&added.body, "New Note");
        }
        self.write_note_file_unlocked(&added);
        inner.notes.push(added);
        true
    }

    pub fn delete_note(&self, id: &str, permanent: bool) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(idx) = inner.notes.iter().position(|n| n.id == id) {
            if permanent {
                let _ = fs::remove_file(self.note_path(id));
                inner.notes.remove(idx);
            } else {
                let device_id = inner.device_id.clone();
                let device_name = inner.device_name.clone();
                let n = &mut inner.notes[idx];
                n.deleted = true;
                n.pinned = false;
                n.lamport_clock += 1;
                n.updated_at = now_epoch_ms();
                n.last_editor_id = device_id;
                n.last_editor_name = device_name;
                let note = n.clone();
                self.write_note_file_unlocked(&note);
            }
            return true;
        }
        false
    }

    pub fn restore_note(&self, id: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(n) = inner.notes.iter_mut().find(|n| n.id == id) {
            n.deleted = false;
            n.lamport_clock += 1;
            n.updated_at = now_epoch_ms();
            let note = n.clone();
            return self.write_note_file_unlocked(&note);
        }
        false
    }

    pub fn toggle_pin(&self, id: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(n) = inner.notes.iter_mut().find(|n| n.id == id) {
            n.pinned = !n.pinned;
            n.lamport_clock += 1;
            n.updated_at = now_epoch_ms();
            let note = n.clone();
            return self.write_note_file_unlocked(&note);
        }
        false
    }

    pub fn set_lock(&self, id: &str, passcode: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(n) = inner.notes.iter_mut().find(|n| n.id == id) {
            n.locked = true;
            n.lock_hash = sha256_hex(&format!("coninote:{}", passcode));
            n.lamport_clock += 1;
            n.updated_at = now_epoch_ms();
            let note = n.clone();
            return self.write_note_file_unlocked(&note);
        }
        false
    }

    pub fn remove_lock(&self, id: &str, passcode: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(n) = inner.notes.iter_mut().find(|n| n.id == id) {
            if !n.lock_hash.is_empty()
                && n.lock_hash != sha256_hex(&format!("coninote:{}", passcode))
            {
                return false;
            }
            n.locked = false;
            n.lock_hash.clear();
            n.lamport_clock += 1;
            n.updated_at = now_epoch_ms();
            let note = n.clone();
            return self.write_note_file_unlocked(&note);
        }
        false
    }

    pub fn verify_lock(&self, id: &str, passcode: &str) -> bool {
        let inner = self.inner.lock().unwrap();
        if let Some(n) = inner.notes.iter().find(|n| n.id == id) {
            if !n.locked || n.lock_hash.is_empty() {
                return true;
            }
            return n.lock_hash == sha256_hex(&format!("coninote:{}", passcode));
        }
        false
    }

    pub fn list_notes(
        &self,
        folder: &str,
        tag_filter: &str,
        query: &str,
        include_deleted: bool,
    ) -> Vec<Note> {
        let inner = self.inner.lock().unwrap();
        let qlow = query.to_ascii_lowercase();
        let tlow = tag_filter.to_ascii_lowercase();
        let mut result: Vec<Note> = Vec::new();

        for n in &inner.notes {
            if folder == "Recently Deleted" {
                if !n.deleted {
                    continue;
                }
            } else {
                if !include_deleted && n.deleted {
                    continue;
                }
                if folder == "Pinned" {
                    if !n.pinned {
                        continue;
                    }
                } else if folder == "Locked" {
                    if !n.locked {
                        continue;
                    }
                } else if !folder.is_empty() && folder != "All Notes" && n.folder != folder {
                    continue;
                }
            }
            if !tlow.is_empty() && !n.tags.iter().any(|t| t == &tlow) {
                continue;
            }
            if !qlow.is_empty() {
                let title_plain = BlockDocument::inline_to_plain(&n.title);
                let mut matched = title_plain.to_ascii_lowercase().contains(&qlow)
                    || (!n.locked && n.body.to_ascii_lowercase().contains(&qlow));
                if !matched {
                    for t in &n.tags {
                        if t.contains(&qlow) {
                            matched = true;
                            break;
                        }
                    }
                }
                if !matched {
                    continue;
                }
            }
            result.push(n.clone());
        }

        result.sort_by(|a, b| {
            if a.pinned != b.pinned {
                return b.pinned.cmp(&a.pinned);
            }
            b.updated_at.cmp(&a.updated_at)
        });
        result
    }

    pub fn list_folders(&self) -> Vec<FolderInfo> {
        let inner = self.inner.lock().unwrap();
        let mut all_count = 0;
        let mut pinned_count = 0;
        let mut locked_count = 0;
        let mut trash_count = 0;
        let mut counts: BTreeMap<String, i32> = BTreeMap::new();
        for f in &inner.custom_folders {
            counts.insert(f.clone(), 0);
        }
        for n in &inner.notes {
            if n.deleted {
                trash_count += 1;
                continue;
            }
            all_count += 1;
            if n.pinned {
                pinned_count += 1;
            }
            if n.locked {
                locked_count += 1;
            }
            *counts.entry(n.folder.clone()).or_insert(0) += 1;
        }
        let mut out = Vec::new();
        out.push(FolderInfo {
            name: "All Notes".to_string(),
            note_count: all_count,
        });
        out.push(FolderInfo {
            name: "Pinned".to_string(),
            note_count: pinned_count,
        });
        for (name, cnt) in counts {
            out.push(FolderInfo {
                name,
                note_count: cnt,
            });
        }
        out.push(FolderInfo {
            name: "Locked".to_string(),
            note_count: locked_count,
        });
        out.push(FolderInfo {
            name: "Recently Deleted".to_string(),
            note_count: trash_count,
        });
        out
    }

    pub fn create_folder(&self, name: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if name.is_empty() {
            return false;
        }
        if inner.custom_folders.iter().any(|f| f == name) {
            return false;
        }
        inner.custom_folders.push(name.to_string());
        self.save_settings_unlocked(&inner);
        true
    }

    pub fn list_tags(&self) -> Vec<(String, i32)> {
        let inner = self.inner.lock().unwrap();
        let mut counts: BTreeMap<String, i32> = BTreeMap::new();
        for n in &inner.notes {
            if n.deleted {
                continue;
            }
            for t in &n.tags {
                *counts.entry(t.clone()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<(String, i32)> = counts.into_iter().collect();
        out.sort_by(|a, b| {
            if a.1 != b.1 {
                return b.1.cmp(&a.1);
            }
            a.0.cmp(&b.0)
        });
        out
    }

    pub fn find_note_by_title(&self, title: &str) -> Option<Note> {
        let inner = self.inner.lock().unwrap();
        let target = title.to_ascii_lowercase();
        for n in &inner.notes {
            if !n.deleted
                && BlockDocument::inline_to_plain(&n.title).to_ascii_lowercase() == target
            {
                return Some(n.clone());
            }
        }
        None
    }

    pub fn import_attachment(&self, source_path: &str) -> String {
        let src = Path::new(source_path);
        if !src.exists() {
            return String::new();
        }
        let fname = src
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let uuid = generate_uuid();
        let safe_name = format!("{}_{}", &uuid[..8.min(uuid.len())], fname);
        let dst = Path::new(&self.attachments_dir()).join(&safe_name);
        if fs::copy(src, &dst).is_err() {
            return String::new();
        }
        safe_name
    }

    pub fn get_attachment_path(&self, filename: &str) -> String {
        Path::new(&self.attachments_dir())
            .join(filename)
            .to_string_lossy()
            .into_owned()
    }

    pub fn write_attachment_bytes(&self, filename: &str, bytes: &[u8]) -> bool {
        let name = match sanitize_attachment_name(filename) {
            Some(n) => n,
            None => return false,
        };
        let dir = self.attachments_dir();
        let _ = fs::create_dir_all(&dir);
        let p = Path::new(&dir).join(&name);
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&p, bytes).is_ok()
    }

    pub fn read_attachment_bytes(&self, filename: &str) -> Option<Vec<u8>> {
        let name = sanitize_attachment_name(filename)?;
        let p = Path::new(&self.attachments_dir()).join(&name);
        fs::read(p).ok()
    }

    pub fn attachment_exists(&self, filename: &str) -> bool {
        let name = match sanitize_attachment_name(filename) {
            Some(n) => n,
            None => return false,
        };
        Path::new(&self.attachments_dir()).join(&name).is_file()
    }

    pub fn load_ssh_config(&self) -> SshConfig {
        self.inner.lock().unwrap().ssh_config.clone()
    }

    pub fn save_ssh_config(&self, cfg: &SshConfig) {
        let mut inner = self.inner.lock().unwrap();
        inner.ssh_config = cfg.clone();
        self.save_settings_unlocked(&inner);
    }

    pub fn load_auto_sync(&self) -> bool {
        self.inner.lock().unwrap().auto_sync
    }

    pub fn save_auto_sync(&self, enabled: bool) {
        let mut inner = self.inner.lock().unwrap();
        inner.auto_sync = enabled;
        self.save_settings_unlocked(&inner);
    }

    pub fn seed_sample_notes_if_empty(&self) {
        if !self.list_notes("All Notes", "", "", true).is_empty() {
            return;
        }
        let now = now_epoch_ms();
        let day = 24i64 * 60 * 60 * 1000;
        let seed = |folder: &str, title: &str, body: &str, pinned: bool, offset_ms: i64| {
            let mut n = self.create_note(folder, title, body);
            n.pinned = pinned;
            n.created_at = now - offset_ms;
            n.updated_at = now - offset_ms;
            self.save_note(&n, false);
        };

        seed(
            "Study",
            "Fractal Geometry & LaTeX Math",
            "# Fractal Geometry & LaTeX Math\n\n## To Do\n- [x] Reread class notes from Wednesday\n- [ ] Review Mandelbrot convergence proof\n- [ ] Link to [[Big Sur Camping Trip]]\n\n## Key Formulas\n\nThe Mandelbrot recurrence relation is $z_{n+1} = z_n^2 + c$, starting from $z_0 = 0$.\n\n$$\nf(x) = \\int_{-\\infty}^{\\infty} e^{-x^2} dx = \\sqrt{\\pi}\n$$\n\nHausdorff dimension formula:\n\n$$\nD = \\frac{\\log N}{\\log (1/r)}\n$$\n\n#study #math #latex",
            true,
            2 * 60 * 1000,
        );

        seed(
            "Personal",
            "Big Sur Camping Trip",
            "# Big Sur Camping Trip\n\nGet ready team, for an action packed 3 day camping trip to Big Sur this weekend!\n\n## Places to see\n- [ ] Julia Pfeiffer Burns State Park\n- [ ] Point Lobos State Natural Reserve\n- [ ] McWay Falls overlook\n- [x] Bixby Bridge\n\n> Leave the Bay Area Friday afternoon.\n\n#travel #favorites",
            false,
            day + 3600 * 1000,
        );

        seed(
            "Work",
            "ConiNote Sync Architecture",
            "# ConiNote Sync Architecture\n\nCross-platform native **Rust** core shared by Windows & Android:\n\n- [x] Real-time collaborative editing via CRDT / 3-way merge\n- [x] LAN UDP multicast device discovery (\x60239.255.42.99:48320\x60)\n- [x] Auto-Sync toggle & Pause Auto-Sync\n- [x] SSH remote Linux directory real-time sync\n\nConvergence rate:\n\n$$\nS = \\sum_{i=1}^{n} \\Delta_i\n$$\n\n#coninote #work",
            false,
            3 * day,
        );
    }
}