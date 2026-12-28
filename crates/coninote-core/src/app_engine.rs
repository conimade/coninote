use crate::crdt::{apply_edit_op, compute_edit_op, three_way_merge, EditOp};
use crate::lan_sync::{LanCallbacks, LanSyncManager, DEFAULT_SYNC_PORT};
use crate::markdown::{render_markdown_to_html, RenderOptions};
use crate::note::{
    derive_title_from_body, get_platform_name, now_epoch_ms, toggle_checklist_item, Note, PeerInfo,
    RemoteCursor, SshConfig, SyncStatus,
};
use crate::note_store::NoteStore;
use crate::ssh_sync::{SshSyncManager, SyncEventCallback, NoteUpdatedCallback};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread;

pub type UiNotifyCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;

struct EngineState {
    last_bodies: BTreeMap<String, String>,
    remote_cursors: BTreeMap<String, RemoteCursor>,
    last_sync_ms: i64,
    last_status_msg: String,
}

struct EngineInner {
    store: Arc<NoteStore>,
    lan: Arc<LanSyncManager>,
    ssh: Arc<SshSyncManager>,
    state: Mutex<EngineState>,
    ui_cb: Mutex<Option<UiNotifyCallback>>,
    preferred_device_name: Option<String>,
}

impl EngineInner {
    fn emit_ui(&self, event_type: &str, payload: &str) {
        let cb = self.ui_cb.lock().unwrap().clone();
        if let Some(cb) = cb {
            cb(event_type, payload);
        }
    }

    fn handle_remote_op(&self, op: &EditOp) {
        let existing = match self.store.get_note(&op.note_id) {
            Some(n) => n,
            None => {
                self.lan.trigger_sync_all();
                return;
            }
        };

        let prev_body = existing.body.clone();
        let merged = if op.base_clock == existing.lamport_clock {
            apply_edit_op(&existing.body, op)
        } else {
            let remote_candidate = apply_edit_op(&prev_body, op);
            three_way_merge(
                &prev_body,
                &existing.body,
                &remote_candidate,
                existing.lamport_clock,
                &existing.last_editor_id,
                op.lamport_clock,
                &op.author_id,
            )
        };

        let mut updated = existing.clone();
        updated.body = merged.clone();
        updated.title = if op.title.is_empty() {
            derive_title_from_body(&merged, &existing.title)
        } else {
            op.title.clone()
        };
        updated.lamport_clock = std::cmp::max(existing.lamport_clock, op.lamport_clock);
        updated.updated_at = std::cmp::max(existing.updated_at, op.timestamp_ms);
        updated.last_editor_id = op.author_id.clone();
        updated.last_editor_name = op.author_name.clone();
        self.store.save_note(&updated, false);

        {
            let mut st = self.state.lock().unwrap();
            st.last_bodies.insert(op.note_id.clone(), merged);
            st.last_sync_ms = now_epoch_ms();
            st.last_status_msg = format!("Live edit from {}", op.author_name);
        }
        self.emit_ui("note_updated", &op.note_id);
    }
}

pub struct AppEngine {
    inner: Arc<EngineInner>,
}

impl AppEngine {
    pub fn new(data_dir: &str, lan_port: u16) -> AppEngine {
        Self::new_with_device_name(data_dir, lan_port, None)
    }

    pub fn new_with_device_name(
        data_dir: &str,
        lan_port: u16,
        preferred_device_name: Option<&str>,
    ) -> AppEngine {
        let store = Arc::new(NoteStore::new(data_dir));
        let lan = Arc::new(LanSyncManager::new(store.clone(), lan_port));
        let ssh = Arc::new(SshSyncManager::new(store.clone()));
        AppEngine {
            inner: Arc::new(EngineInner {
                store,
                lan,
                ssh,
                state: Mutex::new(EngineState {
                    last_bodies: BTreeMap::new(),
                    remote_cursors: BTreeMap::new(),
                    last_sync_ms: 0,
                    last_status_msg: "Ready".to_string(),
                }),
                ui_cb: Mutex::new(None),
                preferred_device_name: preferred_device_name
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            }),
        }
    }

    pub fn store(&self) -> &Arc<NoteStore> {
        &self.inner.store
    }

    pub fn lan(&self) -> &Arc<LanSyncManager> {
        &self.inner.lan
    }

    pub fn ssh(&self) -> &Arc<SshSyncManager> {
        &self.inner.ssh
    }

    pub fn set_ui_callback(&self, cb: Option<UiNotifyCallback>) {
        *self.inner.ui_cb.lock().unwrap() = cb;
    }

    fn emit_ui(&self, event_type: &str, payload: &str) {
        self.inner.emit_ui(event_type, payload);
    }

    pub fn start(&self) -> bool {
        if !self
            .inner
            .store
            .init_with_device_name(self.inner.preferred_device_name.as_deref())
        {
            return false;
        }
        self.inner.store.seed_sample_notes_if_empty();

        let auto_sync = self.inner.store.load_auto_sync();
        self.inner.lan.set_auto_sync(auto_sync);
        self.inner.ssh.set_auto_sync(auto_sync);

        {
            let notes = self.inner.store.list_notes("All Notes", "", "", true);
            let mut st = self.inner.state.lock().unwrap();
            for n in &notes {
                st.last_bodies.insert(n.id.clone(), n.body.clone());
            }
        }

        let weak = self.inner.clone();
        let on_peers = Arc::new(move |_peers: Vec<PeerInfo>| {
            weak.emit_ui("peers_changed", "");
        });
        let weak = self.inner.clone();
        let on_note_changed = Arc::new(move |note_id: &str, source: &str| {
            if let Some(n) = weak.store.get_note(note_id) {
                let mut st = weak.state.lock().unwrap();
                st.last_bodies.insert(note_id.to_string(), n.body.clone());
                st.last_sync_ms = now_epoch_ms();
                st.last_status_msg = format!("Synced from {}", source);
            }
            weak.emit_ui("note_updated", note_id);
        });
        let weak = self.inner.clone();
        let on_remote_op = Arc::new(move |op: &EditOp| {
            weak.handle_remote_op(op);
        });
        let weak = self.inner.clone();
        let on_cursor = Arc::new(move |cursor: &RemoteCursor| {
            {
                let mut st = weak.state.lock().unwrap();
                st.remote_cursors.insert(
                    format!("{}|{}", cursor.note_id, cursor.device_id),
                    cursor.clone(),
                );
            }
            weak.emit_ui("cursor_updated", &cursor.note_id);
        });
        let weak = self.inner.clone();
        let on_status = Arc::new(move |msg: &str| {
            {
                let mut st = weak.state.lock().unwrap();
                st.last_status_msg = msg.to_string();
            }
            weak.emit_ui("status_changed", msg);
        });
        self.inner.lan.set_callbacks(LanCallbacks {
            on_peers: Some(on_peers),
            on_note_changed: Some(on_note_changed),
            on_remote_op: Some(on_remote_op),
            on_cursor: Some(on_cursor),
            on_status: Some(on_status),
        });

        let weak = self.inner.clone();
        let on_event: SyncEventCallback = Arc::new(move |_ok: bool, msg: &str| {
            {
                let mut st = weak.state.lock().unwrap();
                st.last_status_msg = msg.to_string();
                st.last_sync_ms = now_epoch_ms();
            }
            weak.emit_ui("status_changed", msg);
        });
        let weak = self.inner.clone();
        let on_note_updated: NoteUpdatedCallback = Arc::new(move |note_id: &str| {
            if let Some(n) = weak.store.get_note(note_id) {
                let mut st = weak.state.lock().unwrap();
                st.last_bodies.insert(note_id.to_string(), n.body.clone());
            }
            weak.emit_ui("note_updated", note_id);
        });
        self.inner
            .ssh
            .set_callbacks(Some(on_event), Some(on_note_updated));

        self.inner.lan.start();
        self.inner.ssh.start();
        true
    }

    pub fn stop(&self) {
        self.inner.ssh.stop();
        self.inner.lan.stop();
    }

    pub fn create_note(&self, folder: &str, title: &str, body: &str) -> Note {
        let n = self.inner.store.create_note(folder, title, body);
        {
            let mut st = self.inner.state.lock().unwrap();
            st.last_bodies.insert(n.id.clone(), n.body.clone());
        }
        self.inner.lan.broadcast_note_snapshot(&n);
        self.inner.ssh.push_note_async(&n.id);
        self.emit_ui("note_updated", &n.id);
        n
    }

    pub fn update_note_body_realtime(
        &self,
        note_id: &str,
        new_body: &str,
        cursor_pos: i32,
        cursor_line: i32,
    ) -> bool {
        let existing = match self.inner.store.get_note(note_id) {
            Some(n) => n,
            None => return false,
        };
        let prev_body;
        {
            let mut st = self.inner.state.lock().unwrap();
            prev_body = st
                .last_bodies
                .get(note_id)
                .cloned()
                .unwrap_or_else(|| existing.body.clone());
            st.last_bodies
                .insert(note_id.to_string(), new_body.to_string());
        }
        if prev_body == new_body {
            return true;
        }

        let base_clock = existing.lamport_clock;
        let mut updated = existing.clone();
        updated.body = new_body.to_string();
        updated.title = derive_title_from_body(new_body, &existing.title);
        if !self.inner.store.save_note(&updated, true) {
            return false;
        }

        let new_clock = match self.inner.store.get_note(note_id) {
            Some(saved) => saved.lamport_clock,
            None => base_clock + 1,
        };

        let op = compute_edit_op(
            note_id,
            &prev_body,
            new_body,
            &self.inner.store.device_id(),
            &self.inner.store.device_name(),
            get_platform_name(),
            base_clock,
            new_clock,
            now_epoch_ms(),
        );
        self.inner.lan.broadcast_note_op(&op);

        if cursor_pos >= 0 {
            let c = RemoteCursor {
                note_id: note_id.to_string(),
                device_id: self.inner.store.device_id(),
                device_name: self.inner.store.device_name(),
                platform: get_platform_name().to_string(),
                cursor_pos,
                line: cursor_line,
                updated_ms: now_epoch_ms(),
            };
            self.inner.lan.broadcast_cursor(&c);
        }

        self.inner.ssh.push_note_async(note_id);
        true
    }

    fn handle_remote_op(&self, op: &EditOp) {
        self.inner.handle_remote_op(op);
    }

    pub fn toggle_checklist_and_sync(&self, note_id: &str, checkbox_index: i32) -> bool {
        let n = match self.inner.store.get_note(note_id) {
            Some(n) => n,
            None => return false,
        };
        let mut body = n.body.clone();
        if !toggle_checklist_item(&mut body, checkbox_index) {
            return false;
        }
        let ok = self.update_note_body_realtime(note_id, &body, -1, -1);
        if ok {
            self.emit_ui("note_updated", note_id);
        }
        ok
    }

    pub fn toggle_pin_and_sync(&self, note_id: &str) -> bool {
        if !self.inner.store.toggle_pin(note_id) {
            return false;
        }
        if let Some(n) = self.inner.store.get_note(note_id) {
            self.inner.lan.broadcast_note_snapshot(&n);
            self.inner.ssh.push_note_async(note_id);
        }
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn delete_note_and_sync(&self, note_id: &str, permanent: bool) -> bool {
        if !self.inner.store.delete_note(note_id, permanent) {
            return false;
        }
        self.inner.lan.broadcast_note_delete(note_id);
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn restore_note_and_sync(&self, note_id: &str) -> bool {
        if !self.inner.store.restore_note(note_id) {
            return false;
        }
        if let Some(n) = self.inner.store.get_note(note_id) {
            self.inner.lan.broadcast_note_snapshot(&n);
            self.inner.ssh.push_note_async(note_id);
        }
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn set_note_lock_and_sync(&self, note_id: &str, passcode: &str) -> bool {
        if !self.inner.store.set_lock(note_id, passcode) {
            return false;
        }
        if let Some(n) = self.inner.store.get_note(note_id) {
            self.inner.lan.broadcast_note_snapshot(&n);
            self.inner.ssh.push_note_async(note_id);
        }
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn remove_note_lock_and_sync(&self, note_id: &str, passcode: &str) -> bool {
        if !self.inner.store.remove_lock(note_id, passcode) {
            return false;
        }
        if let Some(n) = self.inner.store.get_note(note_id) {
            self.inner.lan.broadcast_note_snapshot(&n);
            self.inner.ssh.push_note_async(note_id);
        }
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn move_note_and_sync(&self, note_id: &str, folder: &str) -> bool {
        let existing = match self.inner.store.get_note(note_id) {
            Some(n) => n,
            None => return false,
        };
        if existing.folder == folder {
            return true;
        }
        let mut updated = existing.clone();
        updated.folder = if folder.is_empty() {
            "Notes".to_string()
        } else {
            folder.to_string()
        };
        if !self.inner.store.save_note(&updated, true) {
            return false;
        }
        if let Some(saved) = self.inner.store.get_note(note_id) {
            self.inner.lan.broadcast_note_snapshot(&saved);
            self.inner.ssh.push_note_async(note_id);
        }
        self.emit_ui("note_updated", note_id);
        true
    }

    pub fn set_auto_sync(&self, enabled: bool) {
        self.inner.store.save_auto_sync(enabled);
        self.inner.lan.set_auto_sync(enabled);
        self.inner.ssh.set_auto_sync(enabled);
        self.emit_ui(
            "status_changed",
            if enabled {
                "Auto-sync enabled"
            } else {
                "Auto-sync paused"
            },
        );
    }

    pub fn auto_sync_enabled(&self) -> bool {
        self.inner.lan.auto_sync_enabled()
    }

    pub fn sync_now(&self) {
        self.inner.lan.trigger_sync_all();
        let ssh = self.inner.ssh.clone();
        thread::spawn(move || {
            ssh.sync_now(None);
        });
    }

    pub fn peers(&self) -> Vec<PeerInfo> {
        self.inner.lan.discovered_peers()
    }

    pub fn connect_peer(&self, ip: &str, port: u16) -> bool {
        self.inner.lan.connect_peer(ip, port)
    }

    pub fn disconnect_peer(&self, device_id: &str) {
        self.inner.lan.disconnect_peer(device_id);
    }

    pub fn configure_ssh(&self, cfg: &SshConfig, test_first: bool, out_msg: Option<&mut String>) -> bool {
        if test_first {
            let mut msg = String::new();
            if !self.inner.ssh.test_connection(cfg, Some(&mut msg)) {
                if let Some(out) = out_msg {
                    *out = msg;
                }
                return false;
            }
            if let Some(out) = out_msg {
                *out = msg;
            }
        }
        self.inner.ssh.configure(cfg);
        if cfg.enabled && self.auto_sync_enabled() {
            let ssh = self.inner.ssh.clone();
            thread::spawn(move || {
                ssh.sync_now(None);
            });
        }
        true
    }

    pub fn sync_status(&self) -> SyncStatus {
        let mut s = SyncStatus::default();
        s.auto_sync_enabled = self.inner.lan.auto_sync_enabled();
        s.lan_running = self.inner.lan.is_running();
        s.lan_port = self.inner.lan.listen_port();
        s.local_ip = self.inner.lan.local_ip();
        s.device_name = self.inner.store.device_name();
        s.local_note_count = self
            .inner
            .store
            .list_notes("All Notes", "", "", false)
            .len() as i32;
        let ps = self.inner.lan.discovered_peers();
        s.discovered_peers = ps.len() as i32;
        s.connected_peers = self.inner.lan.connected_peer_count();
        s.ssh_connected = self.inner.ssh.is_connected();
        {
            let st = self.inner.state.lock().unwrap();
            s.last_sync_ms = st.last_sync_ms;
            s.last_message = st.last_status_msg.clone();
        }
        s
    }

    pub fn remote_cursors_for_note(&self, note_id: &str) -> Vec<RemoteCursor> {
        let st = self.inner.state.lock().unwrap();
        let cutoff = now_epoch_ms() - 15000;
        let mut out = Vec::new();
        for (_k, c) in st.remote_cursors.iter() {
            if c.note_id == note_id && c.updated_ms >= cutoff {
                out.push(c.clone());
            }
        }
        out
    }

    pub fn render_note_html(&self, note_id: &str, dark_mode: bool, allow_locked: bool) -> String {
        let n = match self.inner.store.get_note(note_id) {
            Some(n) => n,
            None => return "<html><body><p>Note not found.</p></body></html>".to_string(),
        };
        let plain_title = crate::block_doc::BlockDocument::inline_to_plain(&n.title);
        if n.locked && !allow_locked {
            let opts = RenderOptions {
                dark_mode,
                include_full_html_doc: true,
                attachments_base_uri: String::new(),
                remote_presence_banner: String::new(),
            };
            return render_markdown_to_html(
                "# 🔒 Locked Note\n\nEnter your passcode to view and edit this note.",
                &plain_title,
                &opts,
            );
        }
        let mut opts = RenderOptions::default();
        opts.dark_mode = dark_mode;
        opts.include_full_html_doc = true;
        opts.attachments_base_uri = format!(
            "file:///{}/",
            self.inner.store.attachments_dir().replace('\\', "/")
        );
        let cursors = self.remote_cursors_for_note(note_id);
        if !cursors.is_empty() {
            let mut names = String::new();
            for (i, c) in cursors.iter().enumerate() {
                if i > 0 {
                    names.push_str(", ");
                }
                names.push_str(&format!("{} ({})", c.device_name, c.platform));
            }
            opts.remote_presence_banner = format!("Editing live with {}", names);
        }
        render_markdown_to_html(&n.body, &plain_title, &opts)
    }
}

impl Drop for AppEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn default_lan_port() -> u16 {
    DEFAULT_SYNC_PORT
}