use crate::note::{parse_note_markdown, serialize_note_markdown, SshConfig};
use crate::note_store::NoteStore;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub type SyncEventCallback = Arc<dyn Fn(bool, &str) + Send + Sync>;
pub type NoteUpdatedCallback = Arc<dyn Fn(&str) + Send + Sync>;

fn shell_quote_single(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

struct SshInner {
    store: Arc<NoteStore>,
    cfg: Mutex<SshConfig>,
    running: AtomicBool,
    auto_sync: AtomicBool,
    connected: AtomicBool,
    sync_mutex: Mutex<()>,
    last_synced_body: Mutex<BTreeMap<String, String>>,
    remote_mtimes: Mutex<BTreeMap<String, String>>,
    on_event: Mutex<Option<SyncEventCallback>>,
    on_note_updated: Mutex<Option<NoteUpdatedCallback>>,
    worker_thread: Mutex<Option<JoinHandle<()>>>,
}

impl SshInner {
    fn build_ssh_args(&self, cfg: &SshConfig, remote_cmd: &str) -> Vec<String> {
        let mut args: Vec<String> = vec![
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "ConnectTimeout=5".into(),
            "-o".into(),
            "StrictHostKeyChecking=accept-new".into(),
        ];
        if cfg.port != 0 && cfg.port != 22 {
            args.push("-p".into());
            args.push(cfg.port.to_string());
        }
        if !cfg.identity_file.is_empty() {
            args.push("-i".into());
            args.push(cfg.identity_file.clone());
        }
        if !cfg.username.is_empty() {
            args.push(format!("{}@{}", cfg.username, cfg.host));
        } else {
            args.push(cfg.host.clone());
        }
        args.push(remote_cmd.to_string());
        args
    }

    fn run_ssh_command(
        &self,
        cfg: &SshConfig,
        remote_cmd: &str,
        stdin_data: Option<&str>,
    ) -> (bool, String) {
        if cfg.host.is_empty() {
            return (false, String::new());
        }
        let args = self.build_ssh_args(cfg, remote_cmd);
        let mut cmd = Command::new("ssh");
        cmd.args(&args)
            .stdin(if stdin_data.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return (false, format!("failed to launch ssh: {}", e)),
        };
        if let Some(data) = stdin_data {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(data.as_bytes());
            }
        }
        match child.wait_with_output() {
            Ok(out) => {
                let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
                let err = String::from_utf8_lossy(&out.stderr).into_owned();
                if !err.is_empty() {
                    combined.push_str(&err);
                }
                (out.status.success(), combined)
            }
            Err(_) => (false, String::new()),
        }
    }

    fn config(&self) -> SshConfig {
        self.cfg.lock().unwrap().clone()
    }

    fn emit_event(&self, ok: bool, msg: &str) {
        let cb = self.on_event.lock().unwrap().clone();
        if let Some(cb) = cb {
            cb(ok, msg);
        }
    }

    fn test_connection(&self, cfg: &SshConfig, out_message: Option<&mut String>) -> bool {
        if cfg.host.is_empty() {
            if let Some(m) = out_message {
                *m = "SSH host is empty".to_string();
            }
            return false;
        }
        let rdir = if cfg.remote_dir.is_empty() {
            "~/coninote".to_string()
        } else {
            cfg.remote_dir.clone()
        };
        let cmd = format!(
            "mkdir -p {}/notes {}/attachments && echo CONINOTE_SSH_OK",
            rdir, rdir
        );
        let (ok, out) = self.run_ssh_command(cfg, &cmd, None);
        if ok && out.contains("CONINOTE_SSH_OK") {
            self.connected.store(true, Ordering::SeqCst);
            let msg = format!("Connected to {}:{} ({})", cfg.host, cfg.port, rdir);
            if let Some(m) = out_message {
                *m = msg.clone();
            }
            self.emit_event(true, &msg);
            return true;
        }
        self.connected.store(false, Ordering::SeqCst);
        let msg = if out.is_empty() {
            "SSH connection failed".to_string()
        } else {
            out
        };
        if let Some(m) = out_message {
            *m = msg.clone();
        }
        self.emit_event(false, &msg);
        false
    }

    fn sync_now(self: &Arc<Self>, out_message: Option<&mut String>) -> bool {
        let _lk = self.sync_mutex.lock().unwrap();
        let cfg = self.config();
        if !cfg.enabled || cfg.host.is_empty() {
            if let Some(m) = out_message {
                *m = "SSH sync disabled".to_string();
            }
            return false;
        }
        let rdir = if cfg.remote_dir.is_empty() {
            "~/coninote".to_string()
        } else {
            cfg.remote_dir.clone()
        };

        let list_cmd = format!(
            "mkdir -p {rdir}/notes {rdir}/attachments && for f in {rdir}/notes/*.md; do [ -f \"$f\" ] && echo \"$(basename \"$f\")|$(stat -c %Y \"$f\" 2>/dev/null || echo 0)\"; done",
            rdir = rdir
        );
        let (list_ok, list_out) = self.run_ssh_command(&cfg, &list_cmd, None);
        if !list_ok {
            self.connected.store(false, Ordering::SeqCst);
            let msg = format!(
                "SSH sync failed: {}",
                if list_out.is_empty() {
                    "unreachable host"
                } else {
                    &list_out
                }
            );
            if let Some(m) = out_message {
                *m = msg.clone();
            }
            self.emit_event(false, &msg);
            return false;
        }
        self.connected.store(true, Ordering::SeqCst);

        let mut seen_remote: BTreeMap<String, String> = BTreeMap::new();
        let mut pulled = 0i32;
        let mut pushed = 0i32;

        for raw_line in list_out.lines() {
            let line = raw_line.trim_end_matches('\r');
            let sep = match line.find('|') {
                Some(s) => s,
                None => continue,
            };
            let fname = line[..sep].to_string();
            let mtime = line[sep + 1..].to_string();
            if fname.len() < 4 || !fname.ends_with(".md") {
                continue;
            }
            seen_remote.insert(fname.clone(), mtime.clone());

            let changed = {
                let mt = self.remote_mtimes.lock().unwrap();
                match mt.get(&fname) {
                    Some(prev) => prev != &mtime,
                    None => true,
                }
            };
            if changed {
                let cat_cmd = format!(
                    "cat {}/notes/{}",
                    rdir,
                    shell_quote_single(&fname)
                );
                let (cat_ok, content) = self.run_ssh_command(&cfg, &cat_cmd, None);
                if cat_ok {
                    let note_id = fname[..fname.len() - 3].to_string();
                    let remote_note = parse_note_markdown(&content, &note_id);
                    let base = self
                        .last_synced_body
                        .lock()
                        .unwrap()
                        .get(&remote_note.id)
                        .cloned()
                        .unwrap_or_default();
                    if self.store.upsert_remote_note(&remote_note, &base) {
                        self.last_synced_body
                            .lock()
                            .unwrap()
                            .insert(remote_note.id.clone(), remote_note.body.clone());
                        pulled += 1;
                        let cb = self.on_note_updated.lock().unwrap().clone();
                        if let Some(cb) = cb {
                            cb(&remote_note.id);
                        }
                    }
                }
                self.remote_mtimes
                    .lock()
                    .unwrap()
                    .insert(fname.clone(), mtime);
            }
        }

        let local_notes = self.store.list_notes("All Notes", "", "", true);
        for n in &local_notes {
            let fname = format!("{}.md", n.id);
            let seen = seen_remote.contains_key(&fname);
            let needs_push = {
                let lsb = self.last_synced_body.lock().unwrap();
                match lsb.get(&n.id) {
                    None => true,
                    Some(prev) => prev != &n.body,
                }
            };
            if seen && !needs_push {
                continue;
            }
            let md = serialize_note_markdown(n);
            let remote_path = format!("{}/notes/{}", rdir, fname);
            let push_cmd = format!("cat > {}", shell_quote_single(&remote_path));
            let (ok, _) = self.run_ssh_command(&cfg, &push_cmd, Some(&md));
            if ok {
                self.last_synced_body
                    .lock()
                    .unwrap()
                    .insert(n.id.clone(), n.body.clone());
                pushed += 1;
            }
        }

        let msg = format!("SSH synced ({} pulled, {} pushed)", pulled, pushed);
        if let Some(m) = out_message {
            *m = msg.clone();
        }
        self.emit_event(true, &msg);
        true
    }

    fn push_note_async(self: &Arc<Self>, note_id: &str) {
        if !self.auto_sync.load(Ordering::SeqCst) {
            return;
        }
        let cfg = self.config();
        if !cfg.enabled || cfg.host.is_empty() {
            return;
        }
        let inner = self.clone();
        let note_id = note_id.to_string();
        thread::spawn(move || {
            let n = match inner.store.get_note(&note_id) {
                Some(n) => n,
                None => return,
            };
            let rdir = if cfg.remote_dir.is_empty() {
                "~/coninote".to_string()
            } else {
                cfg.remote_dir.clone()
            };
            let md = serialize_note_markdown(&n);
            let remote_path = format!("{}/notes/{}.md", rdir, n.id);
            let push_cmd = format!(
                "mkdir -p {}/notes && cat > {}",
                rdir,
                shell_quote_single(&remote_path)
            );
            let (ok, _) = inner.run_ssh_command(&cfg, &push_cmd, Some(&md));
            if ok {
                inner
                    .last_synced_body
                    .lock()
                    .unwrap()
                    .insert(n.id.clone(), n.body.clone());
                inner.connected.store(true, Ordering::SeqCst);
            }
        });
    }

    fn worker_loop(self: &Arc<Self>) {
        while self.running.load(Ordering::SeqCst) {
            let cfg = self.config();
            if cfg.enabled && !cfg.host.is_empty() && self.auto_sync.load(Ordering::SeqCst) {
                self.sync_now(None);
            }
            let sleep_sec = std::cmp::max(1, cfg.poll_interval_sec);
            for _ in 0..sleep_sec * 10 {
                if !self.running.load(Ordering::SeqCst) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

pub struct SshSyncManager {
    inner: Arc<SshInner>,
}

impl SshSyncManager {
    pub fn new(store: Arc<NoteStore>) -> SshSyncManager {
        let cfg = store.load_ssh_config();
        SshSyncManager {
            inner: Arc::new(SshInner {
                store,
                cfg: Mutex::new(cfg),
                running: AtomicBool::new(false),
                auto_sync: AtomicBool::new(true),
                connected: AtomicBool::new(false),
                sync_mutex: Mutex::new(()),
                last_synced_body: Mutex::new(BTreeMap::new()),
                remote_mtimes: Mutex::new(BTreeMap::new()),
                on_event: Mutex::new(None),
                on_note_updated: Mutex::new(None),
                worker_thread: Mutex::new(None),
            }),
        }
    }

    pub fn configure(&self, cfg: &SshConfig) {
        {
            let mut c = self.inner.cfg.lock().unwrap();
            *c = cfg.clone();
        }
        self.inner.store.save_ssh_config(cfg);
    }

    pub fn config(&self) -> SshConfig {
        self.inner.config()
    }

    pub fn set_auto_sync(&self, enabled: bool) {
        self.inner.auto_sync.store(enabled, Ordering::SeqCst);
    }

    pub fn auto_sync_enabled(&self) -> bool {
        self.inner.auto_sync.load(Ordering::SeqCst)
    }

    pub fn is_connected(&self) -> bool {
        self.inner.connected.load(Ordering::SeqCst)
    }

    pub fn start(&self) {
        if self.inner.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = self.inner.clone();
        let h = thread::spawn(move || {
            inner.worker_loop();
        });
        *self.inner.worker_thread.lock().unwrap() = Some(h);
    }

    pub fn stop(&self) {
        if !self.inner.running.swap(false, Ordering::SeqCst) {
            return;
        }
        if let Some(h) = self.inner.worker_thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    pub fn set_callbacks(
        &self,
        on_event: Option<SyncEventCallback>,
        on_note_updated: Option<NoteUpdatedCallback>,
    ) {
        *self.inner.on_event.lock().unwrap() = on_event;
        *self.inner.on_note_updated.lock().unwrap() = on_note_updated;
    }

    pub fn sync_now(&self, out_message: Option<&mut String>) -> bool {
        self.inner.sync_now(out_message)
    }

    pub fn test_connection(&self, cfg: &SshConfig, out_message: Option<&mut String>) -> bool {
        self.inner.test_connection(cfg, out_message)
    }

    pub fn push_note_async(&self, note_id: &str) {
        self.inner.push_note_async(note_id);
    }
}

impl Drop for SshSyncManager {
    fn drop(&mut self) {
        self.stop();
    }
}