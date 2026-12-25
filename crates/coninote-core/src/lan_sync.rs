use crate::crdt::{apply_edit_op, compute_edit_op, edit_op_to_json, json_to_edit_op, three_way_merge, EditOp};
use crate::json::Json;
use crate::note::{
    get_platform_name, now_epoch_ms, note_to_json_str, json_str_to_note, PeerInfo, RemoteCursor,
};
use crate::note_store::NoteStore;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const DISCOVERY_PORT: u16 = 48320;
pub const DEFAULT_SYNC_PORT: u16 = 48321;
pub const MULTICAST_GROUP: &str = "239.255.42.99";
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const TCP_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub type PeersCallback = Arc<dyn Fn(Vec<PeerInfo>) + Send + Sync>;
pub type NoteChangedCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;
pub type RemoteOpCallback = Arc<dyn Fn(&EditOp) + Send + Sync>;
pub type CursorCallback = Arc<dyn Fn(&RemoteCursor) + Send + Sync>;
pub type StatusCallback = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
pub struct LanCallbacks {
    pub on_peers: Option<PeersCallback>,
    pub on_note_changed: Option<NoteChangedCallback>,
    pub on_remote_op: Option<RemoteOpCallback>,
    pub on_cursor: Option<CursorCallback>,
    pub on_status: Option<StatusCallback>,
}

#[derive(Default)]
struct PeerLinks {
    outbound: Option<Arc<Connection>>,
    inbound: Option<Arc<Connection>>,
}

struct PeerState {
    peers: BTreeMap<String, PeerInfo>,
    links: BTreeMap<String, PeerLinks>,
    last_auto_connect_ms: BTreeMap<String, i64>,
}

struct Connection {
    stream: Mutex<Option<Arc<TcpStream>>>,
    device_id: Mutex<String>,
    device_name: Mutex<String>,
    platform: Mutex<String>,
    ip: String,
    port: AtomicU16,
    outbound: bool,
    alive: AtomicBool,
    closed: AtomicBool,
    send_mutex: Mutex<()>,
}

impl Connection {
    fn new(stream: TcpStream, ip: String, port: u16, outbound: bool) -> Connection {
        // Never let a dead or stalled peer block a writer forever: a blocking send
        // (previously possible on the UI thread during Sync Now / broadcasts) would
        // freeze the whole desktop app.
        let _ = stream.set_write_timeout(Some(TCP_WRITE_TIMEOUT));
        let _ = stream.set_nodelay(true);
        Connection {
            stream: Mutex::new(Some(Arc::new(stream))),
            device_id: Mutex::new(String::new()),
            device_name: Mutex::new(String::new()),
            platform: Mutex::new(String::new()),
            ip,
            port: AtomicU16::new(port),
            outbound,
            alive: AtomicBool::new(true),
            closed: AtomicBool::new(false),
            send_mutex: Mutex::new(()),
        }
    }

    fn dev_id(&self) -> String {
        self.device_id.lock().unwrap().clone()
    }
    fn dev_name(&self) -> String {
        self.device_name.lock().unwrap().clone()
    }
    fn platform(&self) -> String {
        self.platform.lock().unwrap().clone()
    }
    fn identity_key(&self) -> String {
        device_identity_key(&self.dev_name(), &self.dev_id())
    }
}

/// Devices are identified by their (trimmed) device name so the same physical device
/// keeps a single entry even if its device id / IP / port changes. Fall back to the
/// device id only when the name is empty.
fn device_identity_key(device_name: &str, device_id: &str) -> String {
    let name = device_name.trim();
    if !name.is_empty() {
        format!("name:{}", name)
    } else {
        format!("id:{}", device_id)
    }
}

fn close_connection(conn: &Arc<Connection>) {
    conn.alive.store(false, Ordering::SeqCst);
    if !conn.closed.swap(true, Ordering::SeqCst) {
        let stream = conn.stream.lock().unwrap().take();
        if let Some(s) = stream {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

fn send_json_frame(conn: &Arc<Connection>, json_str: &str) {
    if !conn.alive.load(Ordering::SeqCst) {
        return;
    }
    let stream = match conn.stream.lock().unwrap().clone() {
        Some(s) => s,
        None => {
            conn.alive.store(false, Ordering::SeqCst);
            return;
        }
    };
    let _send_guard = conn.send_mutex.lock().unwrap();
    let len = (json_str.len() as u32).to_be_bytes();
    let mut w: &TcpStream = &stream;
    let ok = w.write_all(&len).is_ok() && w.write_all(json_str.as_bytes()).is_ok();
    if !ok {
        // A timed-out/failed write may have left a partial frame on the wire, so
        // drop the connection instead of trying to keep using it.
        close_connection(conn);
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0usize;
    while i + 1 < b.len() {
        let hi = val(b[i])?;
        let lo = val(b[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

fn recv_exact(stream: &TcpStream, buf: &mut [u8]) -> bool {
    let mut r: &TcpStream = stream;
    r.read_exact(buf).is_ok()
}

struct LanInner {
    store: Arc<NoteStore>,
    listen_port: AtomicU16,
    running: AtomicBool,
    auto_sync: AtomicBool,
    discovery_enabled: AtomicBool,
    listener: Mutex<Option<Arc<TcpListener>>>,
    udp_sock: Mutex<Option<Arc<UdpSocket>>>,
    beacon_thread: Mutex<Option<JoinHandle<()>>>,
    udp_listen_thread: Mutex<Option<JoinHandle<()>>>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
    state: Mutex<PeerState>,
    active: Mutex<Vec<Arc<Connection>>>,
    active_cv: Condvar,
    callbacks: Mutex<LanCallbacks>,
}

impl LanInner {
    fn link_state_unlocked(state: &PeerState, device_id: &str) -> String {
        match state.links.get(device_id) {
            None => "disconnected".to_string(),
            Some(links) => {
                let out = links
                    .outbound
                    .as_ref()
                    .map(|c| c.alive.load(Ordering::SeqCst))
                    .unwrap_or(false);
                let inp = links
                    .inbound
                    .as_ref()
                    .map(|c| c.alive.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if out && inp {
                    "binded".to_string()
                } else if out || inp {
                    "connected".to_string()
                } else {
                    "disconnected".to_string()
                }
            }
        }
    }

    fn primary_connection_unlocked(
        state: &PeerState,
        device_id: &str,
    ) -> Option<Arc<Connection>> {
        let links = state.links.get(device_id)?;
        if let Some(out) = &links.outbound {
            if out.alive.load(Ordering::SeqCst) {
                return Some(out.clone());
            }
        }
        if let Some(inp) = &links.inbound {
            if inp.alive.load(Ordering::SeqCst) {
                return Some(inp.clone());
            }
        }
        None
    }

    fn discovered_peers(&self) -> Vec<PeerInfo> {
        let state = self.state.lock().unwrap();
        let mut out = Vec::with_capacity(state.peers.len());
        for (id, p) in &state.peers {
            let mut copy = p.clone();
            copy.connection_state = LanInner::link_state_unlocked(&state, id);
            copy.connected = copy.connection_state != "disconnected";
            out.push(copy);
        }
        out
    }

    fn connected_peer_count(&self) -> i32 {
        let state = self.state.lock().unwrap();
        let mut count = 0i32;
        for links in state.links.values() {
            let out = links
                .outbound
                .as_ref()
                .map(|c| c.alive.load(Ordering::SeqCst))
                .unwrap_or(false);
            let inp = links
                .inbound
                .as_ref()
                .map(|c| c.alive.load(Ordering::SeqCst))
                .unwrap_or(false);
            if out || inp {
                count += 1;
            }
        }
        count
    }

    fn emit_peers(&self) {
        let cb = self.callbacks.lock().unwrap().on_peers.clone();
        if let Some(cb) = cb {
            cb(self.discovered_peers());
        }
    }

    fn emit_status(&self, msg: &str) {
        let cb = self.callbacks.lock().unwrap().on_status.clone();
        if let Some(cb) = cb {
            cb(msg);
        }
    }

    fn send_hello(&self, conn: &Arc<Connection>) {
        let mut msg = Json::object();
        msg["type"] = Json::from("hello");
        msg["device_id"] = Json::from(self.store.device_id());
        msg["device_name"] = Json::from(self.store.device_name());
        msg["platform"] = Json::from(get_platform_name());
        msg["port"] = Json::from(self.listen_port.load(Ordering::SeqCst) as i64);
        send_json_frame(conn, &msg.dump());
    }

    fn send_note_list(&self, conn: &Arc<Connection>) {
        let mut msg = Json::object();
        msg["type"] = Json::from("note_list");
        let mut arr = Json::array();
        for n in self.store.list_notes("All Notes", "", "", true) {
            let mut item = Json::object();
            item["id"] = Json::from(n.id.as_str());
            item["lamport_clock"] = Json::from(n.lamport_clock as i64);
            item["updated_at"] = Json::from(n.updated_at);
            arr.push_back(item);
        }
        msg["notes"] = arr;
        send_json_frame(conn, &msg.dump());
    }

    fn send_attachment_data(&self, conn: &Arc<Connection>, note_id: &str, name: &str) {
        // Attachment frames can be several megabytes. Send them from a worker
        // thread so the connection reader thread never blocks on a large write;
        // otherwise two peers sending attachments at the same time could both
        // fill their socket buffers while neither is reading, stalling sync until
        // the write timeout closes the connection.
        let conn = conn.clone();
        let note_id = note_id.to_string();
        let name = name.to_string();
        let store = self.store.clone();
        thread::spawn(move || {
            if !conn.alive.load(Ordering::SeqCst) {
                return;
            }
            if let Some(bytes) = store.read_attachment_bytes(&name) {
                if bytes.is_empty() {
                    return;
                }
                let mut msg = Json::object();
                msg["type"] = Json::from("attachment_data");
                msg["note_id"] = Json::from(note_id.as_str());
                msg["name"] = Json::from(name.as_str());
                msg["data"] = Json::from(hex_encode(&bytes).as_str());
                send_json_frame(&conn, &msg.dump());
            }
        });
    }

    fn request_missing_attachments(&self, conn: &Arc<Connection>, note_id: &str) {
        if let Some(n) = self.store.get_note(note_id) {
            for name in crate::note::extract_attachments(&n.body) {
                if !self.store.attachment_exists(&name) {
                    let mut req = Json::object();
                    req["type"] = Json::from("request_attachment");
                    req["note_id"] = Json::from(n.id.as_str());
                    req["name"] = Json::from(name.as_str());
                    send_json_frame(conn, &req.dump());
                }
            }
        }
    }

    fn send_snapshot_to(&self, conn: &Arc<Connection>, note: &crate::note::Note) {
        let mut snap = Json::object();
        snap["type"] = Json::from("note_snapshot");
        let (parsed, _) = Json::parse(&note_to_json_str(note));
        snap["note"] = parsed;
        send_json_frame(conn, &snap.dump());
        // The receiver requests any attachments it is missing after handling the
        // snapshot; do not proactively push every attachment on every snapshot.
    }

    fn broadcast_json(&self, json_str: &str, exclude_device_id: &str) {
        let targets: Vec<Arc<Connection>> = {
            let state = self.state.lock().unwrap();
            let mut targets = Vec::new();
            for (id, _links) in &state.links {
                if id == exclude_device_id {
                    continue;
                }
                if let Some(c) = LanInner::primary_connection_unlocked(&state, id) {
                    if c.alive.load(Ordering::SeqCst) {
                        targets.push(c);
                    }
                }
            }
            targets
        };
        for c in &targets {
            send_json_frame(c, json_str);
        }
    }

    fn trigger_sync_all(self: &Arc<Self>) {
        let targets: Vec<Arc<Connection>> = {
            let state = self.state.lock().unwrap();
            let mut targets = Vec::new();
            for (id, _links) in &state.links {
                if let Some(c) = LanInner::primary_connection_unlocked(&state, id) {
                    if c.alive.load(Ordering::SeqCst) {
                        targets.push(c);
                    }
                }
            }
            targets
        };
        if targets.is_empty() {
            return;
        }
        // Do network I/O off the caller's thread (the Windows UI calls this from
        // the Sync Now / Automatic Sync menu commands).
        let inner = self.clone();
        thread::spawn(move || {
            for c in &targets {
                if !inner.running.load(Ordering::SeqCst) {
                    break;
                }
                inner.send_note_list(c);
            }
        });
    }

    fn connect_peer_inner(self: &Arc<Self>, ip: &str, port: u16) -> bool {
        let addr = match SocketAddr::from_str(&format!("{}:{}", ip, port)) {
            Ok(a) => a,
            Err(_) => {
                if let Ok(ip_addr) = IpAddr::from_str(ip) {
                    SocketAddr::new(ip_addr, port)
                } else {
                    return false;
                }
            }
        };
        let stream = match TcpStream::connect_timeout(&addr, TCP_CONNECT_TIMEOUT) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let conn = Arc::new(Connection::new(stream, ip.to_string(), port, true));
        {
            let mut active = self.active.lock().unwrap();
            active.push(conn.clone());
        }
        let inner = self.clone();
        thread::spawn(move || {
            handle_connection(inner, conn);
        });
        true
    }

    fn handle_beacon(
        self: &Arc<Self>,
        dev_id: String,
        device_name: String,
        platform: String,
        ip_str: String,
        port: u16,
        now: i64,
    ) {
        let device_name = device_name.trim().to_string();
        // Same-name devices (even with a different device id) share one identity/list entry.
        let key = device_identity_key(&device_name, &dev_id);
        let is_known = !device_name.is_empty() && self.store.is_known_device(&device_name);

        let mut to_close: Vec<Arc<Connection>> = Vec::new();
        let mut connect_target: Option<(String, u16)> = None;
        {
            let mut state = self.state.lock().unwrap();

            // If the connected address for this device changed, drop the stale outbound
            // link and switch to the newly advertised address below.
            let mut addr_changed = false;
            let mut remove_links = false;
            if let Some(links) = state.links.get_mut(&key) {
                if let Some(out) = links.outbound.as_ref() {
                    if out.alive.load(Ordering::SeqCst) {
                        let out_port = out.port.load(Ordering::SeqCst);
                        if out.ip != ip_str || out_port != port {
                            addr_changed = true;
                            to_close.push(out.clone());
                            links.outbound = None;
                        }
                    } else {
                        links.outbound = None;
                    }
                }
                if let Some(inp) = links.inbound.as_ref() {
                    if !inp.alive.load(Ordering::SeqCst) {
                        links.inbound = None;
                    }
                }
                if links.outbound.is_none() && links.inbound.is_none() {
                    remove_links = true;
                }
            }
            if remove_links {
                state.links.remove(&key);
            }

            let st = LanInner::link_state_unlocked(&state, &key);
            let p = state.peers.entry(key.clone()).or_default();
            p.device_id = dev_id;
            p.device_name = device_name;
            p.platform = platform;
            p.ip = ip_str.clone();
            p.port = port;
            p.last_seen_ms = now;
            p.connected = st != "disconnected";
            p.connection_state = st;

            let has_outbound = state
                .links
                .get(&key)
                .and_then(|l| l.outbound.as_ref())
                .map(|c| c.alive.load(Ordering::SeqCst))
                .unwrap_or(false);
            // Remembered devices always auto-reconnect when rediscovered, even if
            // their IP/port changed. Other devices auto-connect while auto-sync is on.
            let allow_auto = self.auto_sync.load(Ordering::SeqCst) || is_known;
            if allow_auto && !has_outbound {
                let can = addr_changed
                    || match state.last_auto_connect_ms.get(&key) {
                        Some(ts) => now - *ts > 2500,
                        None => true,
                    };
                if can {
                    state.last_auto_connect_ms.insert(key.clone(), now);
                    connect_target = Some((ip_str, port));
                }
            }
        }
        for c in &to_close {
            close_connection(c);
        }
        if let Some((ip, port)) = connect_target {
            let inner2 = self.clone();
            thread::spawn(move || {
                if inner2.running.load(Ordering::SeqCst) {
                    inner2.connect_peer_inner(&ip, port);
                }
            });
        }
        self.emit_peers();
    }

    fn handle_message(self: &Arc<Self>, conn: &Arc<Connection>, json_str: &str) {
        let (j, ok) = Json::parse(json_str);
        if !ok || !j.is_object() {
            return;
        }
        let typ = j.at("type").as_str().to_string();
        if typ == "hello" {
            let dev_id = j.at("device_id").as_str().to_string();
            if dev_id.is_empty() || dev_id == self.store.device_id() {
                conn.alive.store(false, Ordering::SeqCst);
                return;
            }
            let dev_name = j.at("device_name").as_str().trim().to_string();
            let platform = j.at("platform").as_str().to_string();
            let hello_port = j.at("port").as_i64_or(DEFAULT_SYNC_PORT as i64) as u16;
            *conn.device_id.lock().unwrap() = dev_id.clone();
            *conn.device_name.lock().unwrap() = dev_name.clone();
            *conn.platform.lock().unwrap() = platform.clone();
            conn.port.store(hello_port, Ordering::SeqCst);
            let key = device_identity_key(&dev_name, &dev_id);
            let mut replaced: Option<Arc<Connection>> = None;
            let state_name: String;
            {
                let mut state = self.state.lock().unwrap();
                let entry = state.links.entry(key.clone()).or_default();
                let slot = if conn.outbound {
                    &mut entry.outbound
                } else {
                    &mut entry.inbound
                };
                if let Some(existing) = slot.as_ref() {
                    if !Arc::ptr_eq(existing, conn) {
                        replaced = Some(existing.clone());
                    }
                }
                *slot = Some(conn.clone());
                state_name = LanInner::link_state_unlocked(&state, &key);
                let now = now_epoch_ms();
                let p = state.peers.entry(key.clone()).or_default();
                p.device_id = dev_id;
                p.device_name = dev_name.clone();
                p.platform = platform;
                p.ip = conn.ip.clone();
                p.port = hello_port;
                p.connected = true;
                p.last_seen_ms = now;
                p.connection_state = state_name.clone();
            }
            if let Some(r) = replaced {
                close_connection(&r);
            }
            if !dev_name.is_empty() {
                self.store.remember_device(&dev_name);
            }
            self.emit_peers();
            let name = conn.dev_name();
            let plat = conn.platform();
            if state_name == "binded" {
                self.emit_status(&format!(
                    "Binded with {} ({}) — two-way sync active",
                    name, plat
                ));
            } else {
                self.emit_status(&format!(
                    "Connected to {} ({}) — waiting for two-way bind",
                    name, plat
                ));
            }
        } else if typ == "note_list" {
            if !self.auto_sync.load(Ordering::SeqCst) {
                return;
            }
            for item in j.at("notes").as_array() {
                let id = item.at("id").as_str().to_string();
                let remote_clk = item.at("lamport_clock").as_i64_or(0).max(0) as u64;
                let local = self.store.get_note(&id);
                match local {
                    None => {
                        let mut req = Json::object();
                        req["type"] = Json::from("request_note");
                        req["note_id"] = Json::from(id.as_str());
                        send_json_frame(conn, &req.dump());
                    }
                    Some(local) => {
                        if remote_clk > local.lamport_clock {
                            let mut req = Json::object();
                            req["type"] = Json::from("request_note");
                            req["note_id"] = Json::from(id.as_str());
                            send_json_frame(conn, &req.dump());
                        } else if local.lamport_clock > remote_clk {
                            self.send_snapshot_to(conn, &local);
                        } else {
                            // Same note version: each side requests the attachments it is
                            // missing (also picks up images for notes synced before
                            // attachment sync existed). Do not push all attachments
                            // proactively on every handshake/reconnect.
                            self.request_missing_attachments(conn, &local.id);
                        }
                    }
                }
            }
        } else if typ == "request_note" {
            let id = j.at("note_id").as_str().to_string();
            if let Some(n) = self.store.get_note(&id) {
                self.send_snapshot_to(conn, &n);
            }
        } else if typ == "note_snapshot" {
            if !self.auto_sync.load(Ordering::SeqCst) {
                return;
            }
            if let Some(n) = json_str_to_note(&j.at("note").dump()) {
                let changed = self.store.upsert_remote_note(&n, "");
                self.request_missing_attachments(conn, &n.id);
                if changed {
                    let cb = self.callbacks.lock().unwrap().on_note_changed.clone();
                    if let Some(cb) = cb {
                        cb(&n.id, &conn.dev_name());
                    }
                }
            }
        } else if typ == "request_attachment" {
            let note_id = j.at("note_id").as_str().to_string();
            let name = j.at("name").as_str().to_string();
            self.send_attachment_data(conn, &note_id, &name);
        } else if typ == "attachment_data" {
            if !self.auto_sync.load(Ordering::SeqCst) {
                return;
            }
            let name = j.at("name").as_str().to_string();
            let data = j.at("data").as_str();
            if let Some(bytes) = hex_decode(data) {
                let note_id = j.at("note_id").as_str().to_string();
                // Avoid rewriting when the exact same file already exists.
                let same = self
                    .store
                    .read_attachment_bytes(&name)
                    .map(|old| old == bytes)
                    .unwrap_or(false);
                if !same && self.store.write_attachment_bytes(&name, &bytes) {
                    let cb = self.callbacks.lock().unwrap().on_note_changed.clone();
                    if let Some(cb) = cb {
                        cb(&note_id, &conn.dev_name());
                    }
                }
            }
        } else if typ == "note_op" {
            if !self.auto_sync.load(Ordering::SeqCst) {
                return;
            }
            if let Some(op) = json_to_edit_op(json_str) {
                let cb = self.callbacks.lock().unwrap().on_remote_op.clone();
                if let Some(cb) = cb {
                    cb(&op);
                }
            }
        } else if typ == "note_delete" {
            if !self.auto_sync.load(Ordering::SeqCst) {
                return;
            }
            let id = j.at("note_id").as_str().to_string();
            let perm = j.at("permanent").as_bool_or(false);
            self.store.delete_note(&id, perm);
            let cb = self.callbacks.lock().unwrap().on_note_changed.clone();
            if let Some(cb) = cb {
                cb(&id, &conn.dev_name());
            }
        } else if typ == "cursor_update" {
            let c = RemoteCursor {
                note_id: j.at("note_id").as_str().to_string(),
                device_id: j.at("device_id").as_str().to_string(),
                device_name: j.at("device_name").as_str().to_string(),
                platform: j.at("platform").as_str().to_string(),
                cursor_pos: j.at("cursor_pos").as_i32_or(0),
                line: j.at("line").as_i32_or(0),
                updated_ms: now_epoch_ms(),
            };
            let cb = self.callbacks.lock().unwrap().on_cursor.clone();
            if let Some(cb) = cb {
                cb(&c);
            }
        } else if typ == "sync_request" {
            self.send_note_list(conn);
        }
    }
}

fn handle_connection(inner: Arc<LanInner>, conn: Arc<Connection>) {
    struct ActiveGuard {
        inner: Arc<LanInner>,
        conn: Arc<Connection>,
    }
    impl Drop for ActiveGuard {
        fn drop(&mut self) {
            let mut active = self.inner.active.lock().unwrap();
            active.retain(|c| !Arc::ptr_eq(c, &self.conn));
            if active.is_empty() {
                self.inner.active_cv.notify_all();
            }
        }
    }
    let _guard = ActiveGuard {
        inner: inner.clone(),
        conn: conn.clone(),
    };
    let reader = match conn.stream.lock().unwrap().clone() {
        Some(s) => s,
        None => return,
    };
    inner.send_hello(&conn);
    if inner.auto_sync.load(Ordering::SeqCst) {
        inner.send_note_list(&conn);
    }
    while inner.running.load(Ordering::SeqCst) && conn.alive.load(Ordering::SeqCst) {
        let mut len_buf = [0u8; 4];
        if !recv_exact(&reader, &mut len_buf) {
            break;
        }
        let len = u32::from_be_bytes(len_buf);
        if len == 0 || len > 64 * 1024 * 1024 {
            break;
        }
        let mut buf = vec![0u8; len as usize];
        if !recv_exact(&reader, &mut buf) {
            break;
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        inner.handle_message(&conn, &text);
    }
    close_connection(&conn);
    if !conn.dev_id().is_empty() {
        let key = conn.identity_key();
        let state_name: String;
        {
            let mut state = inner.state.lock().unwrap();
            if let Some(links) = state.links.get_mut(&key) {
                if let Some(out) = &links.outbound {
                    if Arc::ptr_eq(out, &conn) {
                        links.outbound = None;
                    }
                }
                if let Some(inp) = &links.inbound {
                    if Arc::ptr_eq(inp, &conn) {
                        links.inbound = None;
                    }
                }
                if links.outbound.is_none() && links.inbound.is_none() {
                    state.links.remove(&key);
                }
            }
            state_name = LanInner::link_state_unlocked(&state, &key);
            if let Some(p) = state.peers.get_mut(&key) {
                p.connected = state_name != "disconnected";
                p.connection_state = state_name.clone();
            }
        }
        inner.emit_peers();
        let name = conn.dev_name();
        if state_name == "disconnected" {
            inner.emit_status(&format!("Peer disconnected: {}", name));
        } else if state_name == "connected" {
            inner.emit_status(&format!(
                "Connected (one-way) with {} — waiting for two-way bind",
                name
            ));
        }
    }
}

fn accept_loop(inner: Arc<LanInner>) {
    while inner.running.load(Ordering::SeqCst) {
        let listener = inner.listener.lock().unwrap().clone();
        let listener = match listener {
            Some(l) => l,
            None => break,
        };
        match listener.accept() {
            Ok((stream, addr)) => {
                let ip = match addr.ip() {
                    IpAddr::V4(v4) => v4.to_string(),
                    IpAddr::V6(v6) => v6.to_string(),
                };
                let _ = stream.set_nonblocking(false);
                let conn = Arc::new(Connection::new(stream, ip, DEFAULT_SYNC_PORT, false));
                {
                    let mut active = inner.active.lock().unwrap();
                    active.push(conn.clone());
                }
                let inner2 = inner.clone();
                thread::spawn(move || {
                    handle_connection(inner2, conn);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                if !inner.running.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

fn beacon_loop(inner: Arc<LanInner>) {
    let send_sock = match UdpSocket::bind("0.0.0.0:0") {
        Ok(s) => s,
        Err(_) => return,
    };
    let _ = send_sock.set_broadcast(true);
    let mcast: SocketAddr = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(239, 255, 42, 99)),
        DISCOVERY_PORT,
    );
    let bcast: SocketAddr = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(255, 255, 255, 255)),
        DISCOVERY_PORT,
    );
    while inner.running.load(Ordering::SeqCst) {
        let mut msg = Json::object();
        msg["type"] = Json::from("coninote_beacon");
        msg["device_id"] = Json::from(inner.store.device_id());
        msg["device_name"] = Json::from(inner.store.device_name());
        msg["platform"] = Json::from(get_platform_name());
        msg["port"] = Json::from(inner.listen_port.load(Ordering::SeqCst) as i64);
        let payload = msg.dump();
        let _ = send_sock.send_to(payload.as_bytes(), mcast);
        let _ = send_sock.send_to(payload.as_bytes(), bcast);
        for _ in 0..20 {
            if !inner.running.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn udp_listen_loop(inner: Arc<LanInner>) {
    let mut buf = [0u8; 2048];
    while inner.running.load(Ordering::SeqCst) {
        let sock = inner.udp_sock.lock().unwrap().clone();
        let sock = match sock {
            Some(s) => s,
            None => {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let (n, sender) = match sock.recv_from(&mut buf) {
            Ok((n, addr)) => (n, addr),
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => continue,
        };
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        let (j, ok) = Json::parse(&text);
        if !ok || !j.is_object() {
            continue;
        }
        if j.at("type").as_str() != "coninote_beacon" {
            continue;
        }
        let dev_id = j.at("device_id").as_str().to_string();
        if dev_id.is_empty() || dev_id == inner.store.device_id() {
            continue;
        }
        let ip_str = sender.ip().to_string();
        let device_name = j.at("device_name").as_str().to_string();
        let platform = j.at("platform").as_str().to_string();
        let port = j.at("port").as_i64_or(DEFAULT_SYNC_PORT as i64) as u16;
        inner.handle_beacon(dev_id, device_name, platform, ip_str, port, now_epoch_ms());
    }
}

pub struct LanSyncManager {
    inner: Arc<LanInner>,
}

impl LanSyncManager {
    pub fn new(store: Arc<NoteStore>, listen_port: u16) -> LanSyncManager {
        LanSyncManager {
            inner: Arc::new(LanInner {
                store,
                listen_port: AtomicU16::new(listen_port),
                running: AtomicBool::new(false),
                auto_sync: AtomicBool::new(true),
                discovery_enabled: AtomicBool::new(true),
                listener: Mutex::new(None),
                udp_sock: Mutex::new(None),
                beacon_thread: Mutex::new(None),
                udp_listen_thread: Mutex::new(None),
                accept_thread: Mutex::new(None),
                state: Mutex::new(PeerState {
                    peers: BTreeMap::new(),
                    links: BTreeMap::new(),
                    last_auto_connect_ms: BTreeMap::new(),
                }),
                active: Mutex::new(Vec::new()),
                active_cv: Condvar::new(),
                callbacks: Mutex::new(LanCallbacks::default()),
            }),
        }
    }

    pub fn set_callbacks(&self, cb: LanCallbacks) {
        *self.inner.callbacks.lock().unwrap() = cb;
    }

    /// Enable or disable UDP LAN discovery broadcasts. Tests disable this so
    /// their temporary engines never announce themselves to real devices on the
    /// LAN or connect to them.
    pub fn set_discovery_enabled(&self, enabled: bool) {
        self.inner.discovery_enabled.store(enabled, Ordering::SeqCst);
    }

    pub fn start(&self) -> bool {
        if self.inner.running.swap(true, Ordering::SeqCst) {
            return true;
        }
        let discovery = self.inner.discovery_enabled.load(Ordering::SeqCst);
        let requested = self.inner.listen_port.load(Ordering::SeqCst);
        let listener = match TcpListener::bind(("0.0.0.0", requested)) {
            Ok(l) => l,
            Err(_) => match TcpListener::bind(("0.0.0.0", 0)) {
                Ok(l) => l,
                Err(_) => {
                    self.inner.running.store(false, Ordering::SeqCst);
                    return false;
                }
            },
        };
        if let Ok(addr) = listener.local_addr() {
            self.inner.listen_port.store(addr.port(), Ordering::SeqCst);
        }
        let _ = listener.set_nonblocking(true);
        *self.inner.listener.lock().unwrap() = Some(Arc::new(listener));

        if discovery {
            if let Ok(udp) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
                let _ = udp.set_broadcast(true);
                let _ = udp.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = udp.join_multicast_v4(
                    &Ipv4Addr::new(239, 255, 42, 99),
                    &Ipv4Addr::new(0, 0, 0, 0),
                );
                *self.inner.udp_sock.lock().unwrap() = Some(Arc::new(udp));
            }
        }

        let inner = self.inner.clone();
        let h = thread::spawn(move || accept_loop(inner));
        *self.inner.accept_thread.lock().unwrap() = Some(h);
        if discovery {
            let inner = self.inner.clone();
            let h = thread::spawn(move || udp_listen_loop(inner));
            *self.inner.udp_listen_thread.lock().unwrap() = Some(h);
            let inner = self.inner.clone();
            let h = thread::spawn(move || beacon_loop(inner));
            *self.inner.beacon_thread.lock().unwrap() = Some(h);
        }

        self.inner.emit_status(&format!(
            "LAN discovery active on port {}",
            self.inner.listen_port.load(Ordering::SeqCst)
        ));
        true
    }

    pub fn stop(&self) {
        if !self.inner.running.swap(false, Ordering::SeqCst) {
            return;
        }
        *self.inner.listener.lock().unwrap() = None;
        *self.inner.udp_sock.lock().unwrap() = None;
        if let Some(h) = self.inner.beacon_thread.lock().unwrap().take() {
            let _ = h.join();
        }
        if let Some(h) = self.inner.udp_listen_thread.lock().unwrap().take() {
            let _ = h.join();
        }
        if let Some(h) = self.inner.accept_thread.lock().unwrap().take() {
            let _ = h.join();
        }

        let mut to_close: Vec<Arc<Connection>> = Vec::new();
        {
            let mut state = self.inner.state.lock().unwrap();
            for (_id, links) in state.links.iter() {
                if let Some(o) = &links.outbound {
                    to_close.push(o.clone());
                }
                if let Some(i) = &links.inbound {
                    to_close.push(i.clone());
                }
            }
            state.links.clear();
        }
        {
            let active = self.inner.active.lock().unwrap();
            for c in active.iter() {
                to_close.push(c.clone());
            }
        }
        for c in &to_close {
            close_connection(c);
        }
        let mut active = self.inner.active.lock().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !active.is_empty() && std::time::Instant::now() < deadline {
            let (guard, _res) = self
                .inner
                .active_cv
                .wait_timeout(active, Duration::from_millis(200))
                .unwrap();
            active = guard;
        }
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    pub fn listen_port(&self) -> u16 {
        self.inner.listen_port.load(Ordering::SeqCst)
    }

    pub fn set_auto_sync(&self, enabled: bool) {
        self.inner.auto_sync.store(enabled, Ordering::SeqCst);
        self.inner.emit_status(if enabled {
            "Auto-sync resumed"
        } else {
            "Auto-sync paused"
        });
        if enabled {
            self.inner.trigger_sync_all();
        }
    }

    pub fn auto_sync_enabled(&self) -> bool {
        self.inner.auto_sync.load(Ordering::SeqCst)
    }

    pub fn discovered_peers(&self) -> Vec<PeerInfo> {
        self.inner.discovered_peers()
    }

    pub fn connected_peer_count(&self) -> i32 {
        self.inner.connected_peer_count()
    }

    pub fn local_ip(&self) -> String {
        let sock = match UdpSocket::bind("0.0.0.0:0") {
            Ok(s) => s,
            Err(_) => return String::new(),
        };
        if sock.connect("8.8.8.8:53").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
        String::new()
    }

    pub fn connect_peer(&self, ip: &str, port: u16) -> bool {
        self.inner.connect_peer_inner(ip, port)
    }

    pub fn disconnect_peer(&self, device_id: &str) {
        let mut closed: Vec<Arc<Connection>> = Vec::new();
        {
            let mut state = self.inner.state.lock().unwrap();
            let key = if state.links.contains_key(device_id) || state.peers.contains_key(device_id)
            {
                Some(device_id.to_string())
            } else {
                state
                    .peers
                    .iter()
                    .find(|(_, p)| p.device_id == device_id || p.device_name == device_id)
                    .map(|(k, _)| k.clone())
            };
            if let Some(key) = key {
                if let Some(links) = state.links.remove(&key) {
                    if let Some(o) = links.outbound {
                        closed.push(o);
                    }
                    if let Some(i) = links.inbound {
                        closed.push(i);
                    }
                }
                if let Some(p) = state.peers.get_mut(&key) {
                    p.connected = false;
                    p.connection_state = "disconnected".to_string();
                }
            }
        }
        for c in &closed {
            close_connection(c);
        }
        self.inner.emit_peers();
    }

    pub fn trigger_sync_all(&self) {
        self.inner.trigger_sync_all();
    }

    pub fn broadcast_note_snapshot(&self, note: &crate::note::Note) {
        if !self.inner.auto_sync.load(Ordering::SeqCst) {
            return;
        }
        let mut snap = Json::object();
        snap["type"] = Json::from("note_snapshot");
        let (parsed, _) = Json::parse(&note_to_json_str(note));
        snap["note"] = parsed;
        self.inner.broadcast_json(&snap.dump(), "");
        for name in crate::note::extract_attachments(&note.body) {
            if let Some(bytes) = self.inner.store.read_attachment_bytes(&name) {
                if bytes.is_empty() {
                    continue;
                }
                let mut am = Json::object();
                am["type"] = Json::from("attachment_data");
                am["note_id"] = Json::from(note.id.as_str());
                am["name"] = Json::from(name.as_str());
                am["data"] = Json::from(hex_encode(&bytes).as_str());
                self.inner.broadcast_json(&am.dump(), "");
            }
        }
    }

    pub fn broadcast_note_op(&self, op: &EditOp) {
        if !self.inner.auto_sync.load(Ordering::SeqCst) {
            return;
        }
        self.inner
            .broadcast_json(&edit_op_to_json(op), &op.author_id);
    }

    pub fn broadcast_note_delete(&self, note_id: &str) {
        if !self.inner.auto_sync.load(Ordering::SeqCst) {
            return;
        }
        let mut msg = Json::object();
        msg["type"] = Json::from("note_delete");
        msg["note_id"] = Json::from(note_id);
        self.inner.broadcast_json(&msg.dump(), "");
    }

    pub fn broadcast_cursor(&self, cursor: &RemoteCursor) {
        if !self.inner.auto_sync.load(Ordering::SeqCst) {
            return;
        }
        let mut msg = Json::object();
        msg["type"] = Json::from("cursor_update");
        msg["note_id"] = Json::from(cursor.note_id.as_str());
        msg["device_id"] = Json::from(cursor.device_id.as_str());
        msg["device_name"] = Json::from(cursor.device_name.as_str());
        msg["platform"] = Json::from(cursor.platform.as_str());
        msg["cursor_pos"] = Json::from(cursor.cursor_pos as i64);
        msg["line"] = Json::from(cursor.line as i64);
        self.inner.broadcast_json(&msg.dump(), "");
    }
}

impl Drop for LanSyncManager {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn make_remote_op_candidate(current: &str, op: &EditOp) -> String {
    apply_edit_op(current, op)
}

pub fn compute_local_op(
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
    compute_edit_op(
        note_id,
        old_text,
        new_text,
        author_id,
        author_name,
        platform,
        base_clock,
        new_clock,
        ts_ms,
    )
}

pub fn merge_remote_text(
    local_body: &str,
    remote_candidate: &str,
    local_clock: u64,
    local_id: &str,
    remote_clock: u64,
    remote_id: &str,
) -> String {
    three_way_merge(
        local_body,
        local_body,
        remote_candidate,
        local_clock,
        local_id,
        remote_clock,
        remote_id,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "coninote_lan_test_{}_{}_{}",
            tag,
            std::process::id(),
            now_epoch_ms()
        ));
        p
    }

    fn make_manager(dir: &PathBuf, device_name: &str) -> LanSyncManager {
        let store = Arc::new(NoteStore::new(&dir.to_string_lossy()));
        assert!(store.init());
        store.set_device_name(device_name);
        let mgr = LanSyncManager::new(store, 0);
        mgr.set_discovery_enabled(false);
        assert!(mgr.start());
        mgr
    }

    fn wait_until(timeout_ms: u64, cond: impl Fn() -> bool) -> bool {
        let start = std::time::Instant::now();
        loop {
            if cond() {
                return true;
            }
            if start.elapsed().as_millis() as u64 >= timeout_ms {
                return false;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    fn test_beacon_merges_same_name_and_updates_latest_address() {
        let dir = temp_dir("merge");
        let mgr = make_manager(&dir, "MergeLocal");
        mgr.inner.handle_beacon(
            "id-1".to_string(),
            "PeerX".to_string(),
            "Windows".to_string(),
            "127.0.0.1".to_string(),
            1,
            now_epoch_ms(),
        );
        let peers = mgr.discovered_peers();
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].device_name, "PeerX");
        assert_eq!(peers[0].port, 1);

        mgr.inner.handle_beacon(
            "id-2".to_string(),
            "PeerX".to_string(),
            "Android".to_string(),
            "127.0.0.1".to_string(),
            2,
            now_epoch_ms(),
        );
        let peers = mgr.discovered_peers();
        assert_eq!(peers.len(), 1, "same-name entries must be merged");
        assert_eq!(peers[0].device_id, "id-2");
        assert_eq!(peers[0].platform, "Android");
        assert_eq!(peers[0].port, 2);
        assert_eq!(peers[0].ip, "127.0.0.1");

        mgr.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_remembered_device_reconnects_and_switches_address() {
        let dir_a = temp_dir("a");
        let dir_b = temp_dir("b");
        let dir_c = temp_dir("c");
        let mgr_a = make_manager(&dir_a, "LocalAlpha");
        let mgr_b = make_manager(&dir_b, "PeerRemembered");
        let port_b = mgr_b.listen_port();
        let id_b = mgr_b.inner.store.device_id();

        mgr_a.inner.handle_beacon(
            id_b.clone(),
            "PeerRemembered".to_string(),
            "Windows".to_string(),
            "127.0.0.1".to_string(),
            port_b,
            now_epoch_ms(),
        );
        assert!(wait_until(4000, || {
            mgr_a
                .discovered_peers()
                .iter()
                .any(|p| p.device_name == "PeerRemembered" && p.connected)
        }));
        assert!(mgr_a
            .inner
            .store
            .known_devices()
            .iter()
            .any(|n| n == "PeerRemembered"));

        // Even with auto-sync paused, a remembered device reconnects automatically.
        mgr_a.set_auto_sync(false);

        // Simulate the same device (same name, new device id + new port).
        mgr_b.stop();
        let mgr_c = make_manager(&dir_c, "PeerRemembered");
        let port_c = mgr_c.listen_port();
        let id_c = mgr_c.inner.store.device_id();
        assert_ne!(id_b, id_c);
        assert_ne!(port_b, port_c);

        // Advance the timestamp past the auto-reconnect throttle so the test is
        // deterministic even when the old socket has already been marked dead.
        mgr_a.inner.handle_beacon(
            id_c.clone(),
            "PeerRemembered".to_string(),
            "Android".to_string(),
            "127.0.0.1".to_string(),
            port_c,
            now_epoch_ms() + 3000,
        );
        // Real devices on the LAN may also be discovered while this test runs, so
        // only inspect the peer this test is about instead of requiring it to be
        // the sole entry.
        assert!(
            wait_until(5000, || {
                let peers = mgr_a.discovered_peers();
                let matches: Vec<_> = peers
                    .iter()
                    .filter(|p| p.device_name == "PeerRemembered")
                    .collect();
                matches.len() == 1 && matches[0].port == port_c && matches[0].connected
            }),
            "expected switch to new address/port, peers={:?}",
            mgr_a.discovered_peers()
        );
        let peers = mgr_a.discovered_peers();
        assert_eq!(
            peers
                .iter()
                .filter(|p| p.device_name == "PeerRemembered")
                .count(),
            1
        );
        assert!(wait_until(3000, || {
            mgr_c
                .discovered_peers()
                .iter()
                .any(|p| p.device_name == "LocalAlpha" && p.connected)
        }));

        mgr_a.stop();
        mgr_c.stop();
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        let _ = std::fs::remove_dir_all(&dir_c);
    }

    #[test]
    fn test_trigger_sync_all_does_not_block_on_stalled_peer() {
        let dir = temp_dir("stalled");
        let mgr = make_manager(&dir, "StalledLocal");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let hold = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            ready_tx.send(()).unwrap();
            // Deliberately never read: the peer's receive window fills up.
            thread::sleep(Duration::from_secs(2));
            drop(stream);
        });
        assert!(mgr.connect_peer("127.0.0.1", port));
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // Fill the TCP send buffer from a background thread so the connection's
        // send mutex is held by a blocked write.
        let inner = mgr.inner.clone();
        let writer = thread::spawn(move || {
            inner.broadcast_json(&"y".repeat(4 * 1024 * 1024), "");
        });
        thread::sleep(Duration::from_millis(200));

        let start = std::time::Instant::now();
        mgr.trigger_sync_all();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "trigger_sync_all must not block the UI thread, took {:?}",
            elapsed
        );

        mgr.stop();
        let _ = writer.join();
        let _ = hold.join();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_known_devices_persist_across_store_restart() {
        let dir = temp_dir("known");
        {
            let store = NoteStore::new(&dir.to_string_lossy());
            assert!(store.init());
            assert!(store.known_devices().is_empty());
            assert!(store.remember_device("SavedPeer"));
            assert!(!store.remember_device("SavedPeer"));
            assert!(store.is_known_device("SavedPeer"));
        }
        {
            let store = NoteStore::new(&dir.to_string_lossy());
            assert!(store.init());
            assert_eq!(store.known_devices(), vec!["SavedPeer".to_string()]);
            assert!(store.is_known_device("SavedPeer"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

