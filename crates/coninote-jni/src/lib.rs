#![allow(non_camel_case_types)]
use coninote_core::lan_sync::DEFAULT_SYNC_PORT;
use coninote_core::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::Mutex;

type jboolean = u8;
type jint = i32;
type jsize = i32;
type jobject = *mut c_void;
type jclass = *mut c_void;
type jstring = *mut c_void;
type jarray = *mut c_void;
type jbyteArray = *mut c_void;
type jmethodID = *mut c_void;

const JNI_FALSE: jboolean = 0;
const JNI_TRUE: jboolean = 1;
const JNI_OK: jint = 0;
const JNI_VERSION_1_6: jint = 0x00010006;

const IDX_NEW_GLOBAL_REF: usize = 21;
const IDX_DELETE_GLOBAL_REF: usize = 22;
const IDX_DELETE_LOCAL_REF: usize = 23;
const IDX_GET_OBJECT_CLASS: usize = 31;
const IDX_GET_METHOD_ID: usize = 33;
const IDX_CALL_VOID_METHOD_A: usize = 63;
const IDX_NEW_STRING_UTF: usize = 167;
const IDX_GET_STRING_UTF_CHARS: usize = 169;
const IDX_RELEASE_STRING_UTF_CHARS: usize = 170;
const IDX_GET_ARRAY_LENGTH: usize = 171;
const IDX_GET_BYTE_ARRAY_REGION: usize = 200;

const IDX_VM_ATTACH_CURRENT_THREAD: usize = 4;
const IDX_VM_DETACH_CURRENT_THREAD: usize = 5;
const IDX_VM_GET_ENV: usize = 6;

#[repr(C)]
struct JniNativeInterface {
    slots: [*const c_void; 233],
}

#[repr(C)]
struct JniInvokeInterface {
    slots: [*const c_void; 8],
}

#[repr(C)]
pub struct JniEnv {
    functions: *const JniNativeInterface,
}

#[repr(C)]
pub struct JavaVm {
    functions: *const JniInvokeInterface,
}

#[repr(C)]
#[derive(Clone, Copy)]
union JValue {
    l: jobject,
}

type FnNewGlobalRef = unsafe extern "C" fn(*mut JniEnv, jobject) -> jobject;
type FnDeleteGlobalRef = unsafe extern "C" fn(*mut JniEnv, jobject);
type FnDeleteLocalRef = unsafe extern "C" fn(*mut JniEnv, jobject);
type FnGetObjectClass = unsafe extern "C" fn(*mut JniEnv, jobject) -> jclass;
type FnGetMethodID =
    unsafe extern "C" fn(*mut JniEnv, jclass, *const c_char, *const c_char) -> jmethodID;
type FnCallVoidMethodA = unsafe extern "C" fn(*mut JniEnv, jobject, jmethodID, *const JValue);
type FnNewStringUTF = unsafe extern "C" fn(*mut JniEnv, *const c_char) -> jstring;
type FnGetStringUTFChars =
    unsafe extern "C" fn(*mut JniEnv, jstring, *mut jboolean) -> *const c_char;
type FnReleaseStringUTFChars = unsafe extern "C" fn(*mut JniEnv, jstring, *const c_char);
type FnGetArrayLength = unsafe extern "C" fn(*mut JniEnv, jarray) -> jsize;
type FnGetByteArrayRegion =
    unsafe extern "C" fn(*mut JniEnv, jbyteArray, jsize, jsize, *mut i8);

type FnAttachCurrentThread =
    unsafe extern "C" fn(*mut JavaVm, *mut *mut JniEnv, *mut c_void) -> jint;
type FnDetachCurrentThread = unsafe extern "C" fn(*mut JavaVm) -> jint;
type FnGetEnv = unsafe extern "C" fn(*mut JavaVm, *mut *mut c_void, jint) -> jint;

unsafe fn env_fn<F: Copy>(env: *mut JniEnv, idx: usize) -> F {
    let table = (*(*env).functions).slots[idx];
    std::mem::transmute_copy(&table)
}

unsafe fn vm_fn<F: Copy>(vm: *mut JavaVm, idx: usize) -> F {
    let table = (*(*vm).functions).slots[idx];
    std::mem::transmute_copy(&table)
}

static G_ENGINE: Mutex<Option<AppEngine>> = Mutex::new(None);
static G_BLOCK_DOC: Mutex<Option<BlockDocument>> = Mutex::new(None);
static G_VM: AtomicPtr<JavaVm> = AtomicPtr::new(ptr::null_mut());
static G_LISTENER: AtomicUsize = AtomicUsize::new(0);

/// Decode JNI modified UTF-8 (CESU-8 / MUTF-8) into a Rust String.
/// Java/JNI uses modified UTF-8 where supplementary characters are encoded as
/// surrogate pairs (6 bytes) and NUL is encoded as C0 80.
fn decode_modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            units.push(b0 as u16);
            i += 1;
        } else if (b0 & 0xE0) == 0xC0 && i + 1 < bytes.len() {
            let b1 = bytes[i + 1];
            units.push((((b0 & 0x1F) as u16) << 6) | ((b1 & 0x3F) as u16));
            i += 2;
        } else if (b0 & 0xF0) == 0xE0 && i + 2 < bytes.len() {
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            units.push(
                (((b0 & 0x0F) as u16) << 12)
                    | (((b1 & 0x3F) as u16) << 6)
                    | ((b2 & 0x3F) as u16),
            );
            i += 3;
        } else if (b0 & 0xF8) == 0xF0 && i + 3 < bytes.len() {
            let cp = (((b0 & 0x07) as u32) << 18)
                | (((bytes[i + 1] & 0x3F) as u32) << 12)
                | (((bytes[i + 2] & 0x3F) as u32) << 6)
                | ((bytes[i + 3] & 0x3F) as u32);
            if let Some(ch) = char::from_u32(cp) {
                let mut buf = [0u16; 2];
                for u in ch.encode_utf16(&mut buf) {
                    units.push(*u);
                }
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

/// Encode a Rust String into JNI modified UTF-8 (CESU-8).
fn encode_modified_utf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 8);
    for ch in s.chars() {
        let c = ch as u32;
        if c == 0 {
            out.push(0xC0);
            out.push(0x80);
        } else if c < 0x80 {
            out.push(c as u8);
        } else if c < 0x800 {
            out.push(0xC0 | ((c >> 6) as u8));
            out.push(0x80 | ((c & 0x3F) as u8));
        } else if c < 0x10000 {
            out.push(0xE0 | ((c >> 12) as u8));
            out.push(0x80 | (((c >> 6) & 0x3F) as u8));
            out.push(0x80 | ((c & 0x3F) as u8));
        } else {
            let v = c - 0x10000;
            for u in [0xD800 + (v >> 10), 0xDC00 + (v & 0x3FF)] {
                out.push(0xE0 | ((u >> 12) as u8));
                out.push(0x80 | (((u >> 6) & 0x3F) as u8));
                out.push(0x80 | ((u & 0x3F) as u8));
            }
        }
    }
    out
}

unsafe fn jstr_to_utf8(env: *mut JniEnv, s: jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    let get: FnGetStringUTFChars = env_fn(env, IDX_GET_STRING_UTF_CHARS);
    let release: FnReleaseStringUTFChars = env_fn(env, IDX_RELEASE_STRING_UTF_CHARS);
    let chars = get(env, s, ptr::null_mut());
    if chars.is_null() {
        return String::new();
    }
    let out = decode_modified_utf8(CStr::from_ptr(chars).to_bytes());
    release(env, s, chars);
    out
}

unsafe fn utf8_to_jstr(env: *mut JniEnv, s: &str) -> jstring {
    let new_str: FnNewStringUTF = env_fn(env, IDX_NEW_STRING_UTF);
    let encoded = encode_modified_utf8(s);
    let len = encoded.iter().position(|&b| b == 0).unwrap_or(encoded.len());
    let c = CString::new(&encoded[..len]).unwrap_or_else(|_| CString::new("").unwrap());
    new_str(env, c.as_ptr())
}

unsafe fn notify_kotlin(event_type: &str, payload: &str) {
    let vm = G_VM.load(Ordering::SeqCst);
    let listener = G_LISTENER.load(Ordering::SeqCst) as jobject;
    if vm.is_null() || listener.is_null() {
        return;
    }
    let get_env: FnGetEnv = vm_fn(vm, IDX_VM_GET_ENV);
    let attach: FnAttachCurrentThread = vm_fn(vm, IDX_VM_ATTACH_CURRENT_THREAD);
    let detach: FnDetachCurrentThread = vm_fn(vm, IDX_VM_DETACH_CURRENT_THREAD);

    let mut raw_env: *mut c_void = ptr::null_mut();
    let mut detached = false;
    let rc = get_env(vm, &mut raw_env, JNI_VERSION_1_6);
    if rc != JNI_OK {
        let mut att: *mut JniEnv = ptr::null_mut();
        if attach(vm, &mut att, ptr::null_mut()) != JNI_OK || att.is_null() {
            return;
        }
        raw_env = att as *mut c_void;
        detached = true;
    }
    if raw_env.is_null() {
        if detached {
            detach(vm);
        }
        return;
    }
    let env = raw_env as *mut JniEnv;
    let get_class: FnGetObjectClass = env_fn(env, IDX_GET_OBJECT_CLASS);
    let get_method: FnGetMethodID = env_fn(env, IDX_GET_METHOD_ID);
    let call_void_a: FnCallVoidMethodA = env_fn(env, IDX_CALL_VOID_METHOD_A);
    let delete_local: FnDeleteLocalRef = env_fn(env, IDX_DELETE_LOCAL_REF);

    let cls = get_class(env, listener);
    if !cls.is_null() {
        let name = b"onNativeEvent\0";
        let sig = b"(Ljava/lang/String;Ljava/lang/String;)V\0";
        let mid = get_method(
            env,
            cls,
            name.as_ptr() as *const c_char,
            sig.as_ptr() as *const c_char,
        );
        if !mid.is_null() {
            let je = utf8_to_jstr(env, event_type);
            let jp = utf8_to_jstr(env, payload);
            let args = [JValue { l: je }, JValue { l: jp }];
            call_void_a(env, listener, mid, args.as_ptr());
            delete_local(env, je);
            delete_local(env, jp);
        }
        delete_local(env, cls);
    }
    if detached {
        detach(vm);
    }
}

fn b2j(v: bool) -> jboolean {
    if v { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub unsafe extern "C" fn JNI_OnLoad(vm: *mut JavaVm, _reserved: *mut c_void) -> jint {
    G_VM.store(vm, Ordering::SeqCst);
    JNI_VERSION_1_6
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_initEngine(
    env: *mut JniEnv,
    _obj: jobject,
    data_dir: jstring,
    listener: jobject,
    preferred_device_name: jstring,
) -> jboolean {
    let mut guard = G_ENGINE.lock().unwrap();
    let old = G_LISTENER.swap(0, Ordering::SeqCst) as jobject;
    if !old.is_null() {
        let delete_global: FnDeleteGlobalRef = env_fn(env, IDX_DELETE_GLOBAL_REF);
        delete_global(env, old);
    }
    if !listener.is_null() {
        let new_global: FnNewGlobalRef = env_fn(env, IDX_NEW_GLOBAL_REF);
        let g = new_global(env, listener);
        G_LISTENER.store(g as usize, Ordering::SeqCst);
    }
    let dir = jstr_to_utf8(env, data_dir);
    let preferred_name = jstr_to_utf8(env, preferred_device_name);
    let engine = AppEngine::new_with_device_name(
        &dir,
        DEFAULT_SYNC_PORT,
        Some(preferred_name.as_str()),
    );
    engine.set_ui_callback(Some(std::sync::Arc::new(|event_type: &str, payload: &str| {
        unsafe { notify_kotlin(event_type, payload) };
    })));
    let ok = engine.start();
    *guard = Some(engine);
    b2j(ok)
}

fn note_summary_json(n: &Note, now_ms: i64) -> Json {
    let mut o = Json::object();
    o["id"] = Json::from(n.id.as_str());
    o["title"] = Json::from(n.title.as_str());
    o["snippet"] = Json::from(if n.locked {
        "Locked Note".to_string()
    } else {
        extract_snippet(&n.body, 100)
    });
    o["date"] = Json::from(format_relative_date(n.updated_at));
    o["bucket"] = Json::from(time_bucket_label(classify_time_bucket(n, now_ms)));
    o["pinned"] = Json::from(n.pinned);
    o["locked"] = Json::from(n.locked);
    o["folder"] = Json::from(n.folder.as_str());
    o["deleted"] = Json::from(n.deleted);
    o["created_at"] = Json::from(n.created_at);
    o["updated_at"] = Json::from(n.updated_at);
    let mut tags = Json::array();
    for t in &n.tags {
        tags.push_back(Json::from(t.as_str()));
    }
    o["tags"] = tags;
    o
}

fn note_detail_json(n: &Note) -> Json {
    let mut o = note_summary_json(n, now_epoch_ms());
    o["body"] = Json::from(n.body.as_str());
    o["lock_hash"] = Json::from(n.lock_hash.as_str());
    o
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_listNotesJson(
    env: *mut JniEnv,
    _obj: jobject,
    folder: jstring,
    query: jstring,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "[]".to_string(),
        Some(engine) => {
            let folder = jstr_to_utf8(env, folder);
            let query = jstr_to_utf8(env, query);
            let notes = engine.store().list_notes(&folder, "", &query, false);
            let now_ms = now_epoch_ms();
            let mut arr = Json::array();
            for n in &notes {
                arr.push_back(note_summary_json(n, now_ms));
            }
            arr.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_listNotesFilteredJson(
    env: *mut JniEnv,
    _obj: jobject,
    folder: jstring,
    tag: jstring,
    query: jstring,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "[]".to_string(),
        Some(engine) => {
            let folder = jstr_to_utf8(env, folder);
            let tag = jstr_to_utf8(env, tag);
            let query = jstr_to_utf8(env, query);
            let notes = engine.store().list_notes(&folder, &tag, &query, false);
            let now_ms = now_epoch_ms();
            let mut arr = Json::array();
            for n in &notes {
                arr.push_back(note_summary_json(n, now_ms));
            }
            arr.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_listFoldersJson(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "[]".to_string(),
        Some(engine) => {
            let mut arr = Json::array();
            for f in engine.store().list_folders() {
                let mut o = Json::object();
                o["name"] = Json::from(f.name.as_str());
                o["count"] = Json::from(f.note_count as i64);
                arr.push_back(o);
            }
            arr.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_listTagsJson(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "[]".to_string(),
        Some(engine) => {
            let mut arr = Json::array();
            for (tag, count) in engine.store().list_tags() {
                let mut o = Json::object();
                o["tag"] = Json::from(tag.as_str());
                o["count"] = Json::from(count as i64);
                arr.push_back(o);
            }
            arr.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_getNoteJson(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "{}".to_string(),
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            match engine.store().get_note(&id) {
                Some(n) => note_detail_json(&n).dump(),
                None => "{}".to_string(),
            }
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_createFolder(
    env: *mut JniEnv,
    _obj: jobject,
    name: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let name = jstr_to_utf8(env, name);
            b2j(engine.store().create_folder(&name))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_moveNote(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    folder: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            let folder = jstr_to_utf8(env, folder);
            b2j(engine.move_note_and_sync(&id, &folder))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_getNoteBody(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => String::new(),
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            engine
                .store()
                .get_note(&id)
                .map(|n| n.body)
                .unwrap_or_default()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_createNote(
    env: *mut JniEnv,
    _obj: jobject,
    folder: jstring,
    title: jstring,
    body: jstring,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => String::new(),
        Some(engine) => {
            let folder = jstr_to_utf8(env, folder);
            let title = jstr_to_utf8(env, title);
            let body = jstr_to_utf8(env, body);
            engine.create_note(&folder, &title, &body).id
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_updateNoteRealtime(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    body: jstring,
    cursor_pos: jint,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            let body = jstr_to_utf8(env, body);
            b2j(engine.update_note_body_realtime(&id, &body, cursor_pos, 0))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_toggleChecklist(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    index: jint,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            b2j(engine.toggle_checklist_and_sync(&id, index))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_togglePin(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            b2j(engine.toggle_pin_and_sync(&id))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_deleteNote(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            b2j(engine.delete_note_and_sync(&id, false))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_deleteNotePermanent(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            b2j(engine.delete_note_and_sync(&id, true))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_restoreNote(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            b2j(engine.restore_note_and_sync(&id))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_setNoteLock(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    passcode: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            let pass = jstr_to_utf8(env, passcode);
            b2j(engine.set_note_lock_and_sync(&id, &pass))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_removeNoteLock(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    passcode: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            let pass = jstr_to_utf8(env, passcode);
            b2j(engine.remove_note_lock_and_sync(&id, &pass))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_verifyNoteLock(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    passcode: jstring,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            let pass = jstr_to_utf8(env, passcode);
            b2j(engine.store().verify_lock(&id, &pass))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_renderNoteHtml(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    dark_mode: jboolean,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => String::new(),
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            engine.render_note_html(&id, dark_mode == JNI_TRUE, false)
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_renderNoteHtmlUnlocked(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    dark_mode: jboolean,
    allow_locked: jboolean,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => String::new(),
        Some(engine) => {
            let id = jstr_to_utf8(env, note_id);
            engine.render_note_html(&id, dark_mode == JNI_TRUE, allow_locked == JNI_TRUE)
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_importAttachment(
    env: *mut JniEnv,
    _obj: jobject,
    note_id: jstring,
    display_name: jstring,
    data: jbyteArray,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => String::new(),
        Some(engine) => {
            if data.is_null() {
                String::new()
            } else {
                let nid = jstr_to_utf8(env, note_id);
                if engine.store().get_note(&nid).is_none() {
                    String::new()
                } else {
                    let orig = jstr_to_utf8(env, display_name);
                    let mut ext = ".png".to_string();
                    if let Some(dot) = orig.rfind('.') {
                        if orig.len() - dot <= 8 {
                            let mut e = String::new();
                            for b in orig.as_bytes()[dot..].iter() {
                                let c = *b as char;
                                if c.is_ascii_alphanumeric() || c == '.' {
                                    e.push(c.to_ascii_lowercase());
                                }
                            }
                            if e.len() >= 2 {
                                ext = e;
                            }
                        }
                    }
                    let uuid = generate_uuid();
                    let filename = format!("{}_image{}", &uuid[..8.min(uuid.len())], ext);
                    let get_len: FnGetArrayLength = env_fn(env, IDX_GET_ARRAY_LENGTH);
                    let get_region: FnGetByteArrayRegion = env_fn(env, IDX_GET_BYTE_ARRAY_REGION);
                    let len = get_len(env, data);
                    let mut bytes = vec![0i8; if len > 0 { len as usize } else { 0 }];
                    if len > 0 {
                        get_region(env, data, 0, len, bytes.as_mut_ptr());
                    }
                    let raw = if len > 0 {
                        std::slice::from_raw_parts(bytes.as_ptr() as *const u8, bytes.len())
                    } else {
                        &[]
                    };
                    if engine.store().write_attachment_bytes(&filename, raw) {
                        filename
                    } else {
                        String::new()
                    }
                }
            }
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_setAutoSync(
    _env: *mut JniEnv,
    _obj: jobject,
    enabled: jboolean,
) {
    let guard = G_ENGINE.lock().unwrap();
    if let Some(engine) = guard.as_ref() {
        engine.set_auto_sync(enabled == JNI_TRUE);
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_isAutoSyncEnabled(
    _env: *mut JniEnv,
    _obj: jobject,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        Some(engine) => b2j(engine.auto_sync_enabled()),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_syncNow(_env: *mut JniEnv, _obj: jobject) {
    let guard = G_ENGINE.lock().unwrap();
    if let Some(engine) = guard.as_ref() {
        engine.sync_now();
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_listPeersJson(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "[]".to_string(),
        Some(engine) => {
            let mut arr = Json::array();
            for p in engine.peers() {
                let mut o = Json::object();
                o["device_id"] = Json::from(p.device_id.as_str());
                o["device_name"] = Json::from(p.device_name.as_str());
                o["platform"] = Json::from(p.platform.as_str());
                o["ip"] = Json::from(p.ip.as_str());
                o["port"] = Json::from(p.port as i64);
                o["connected"] = Json::from(p.connected);
                o["connection_state"] = Json::from(p.connection_state.as_str());
                arr.push_back(o);
            }
            arr.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_connectPeer(
    env: *mut JniEnv,
    _obj: jobject,
    ip: jstring,
    port: jint,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let ip = jstr_to_utf8(env, ip);
            b2j(engine.connect_peer(&ip, port as u16))
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_getSyncStatusJson(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_ENGINE.lock().unwrap();
    let out = match guard.as_ref() {
        None => "{}".to_string(),
        Some(engine) => {
            let s = engine.sync_status();
            let mut o = Json::object();
            o["auto_sync"] = Json::from(s.auto_sync_enabled);
            o["lan_running"] = Json::from(s.lan_running);
            o["lan_port"] = Json::from(s.lan_port as i64);
            o["local_ip"] = Json::from(s.local_ip.as_str());
            o["device_name"] = Json::from(s.device_name.as_str());
            o["local_note_count"] = Json::from(s.local_note_count as i64);
            o["discovered"] = Json::from(s.discovered_peers as i64);
            o["connected"] = Json::from(s.connected_peers as i64);
            o["ssh_connected"] = Json::from(s.ssh_connected);
            o["last_sync_ms"] = Json::from(s.last_sync_ms);
            o["message"] = Json::from(s.last_message.as_str());
            o.dump()
        }
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_setDeviceName(
    env: *mut JniEnv,
    _obj: jobject,
    name: jstring,
) {
    let guard = G_ENGINE.lock().unwrap();
    if let Some(engine) = guard.as_ref() {
        let name = jstr_to_utf8(env, name);
        engine.store().set_device_name(&name);
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_configureSsh(
    env: *mut JniEnv,
    _obj: jobject,
    enabled: jboolean,
    host: jstring,
    port: jint,
    user: jstring,
    remote_dir: jstring,
    interval_sec: jint,
) -> jboolean {
    let guard = G_ENGINE.lock().unwrap();
    match guard.as_ref() {
        None => JNI_FALSE,
        Some(engine) => {
            let cfg = SshConfig {
                enabled: enabled == JNI_TRUE,
                host: jstr_to_utf8(env, host),
                port: port as u16,
                username: jstr_to_utf8(env, user),
                remote_dir: jstr_to_utf8(env, remote_dir),
                identity_file: String::new(),
                poll_interval_sec: interval_sec,
                realtime_watch: true,
            };
            engine.ssh().configure(&cfg);
            JNI_TRUE
        }
    }
}

// ---------------------------------------------------------------------------
// Shared BlockDocument editing session (used by native Android/Windows UI)
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentOpen(
    env: *mut JniEnv,
    _obj: jobject,
    _note_id: jstring,
    body: jstring,
) -> jstring {
    let body = jstr_to_utf8(env, body);
    let doc = BlockDocument::from_markdown(&body);
    let out = doc.to_json();
    {
        let mut guard = G_BLOCK_DOC.lock().unwrap();
        *guard = Some(doc);
    }
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentJson(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_BLOCK_DOC.lock().unwrap();
    let out = match guard.as_ref() {
        Some(doc) => doc.to_json(),
        None => "{}".to_string(),
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentExport(
    env: *mut JniEnv,
    _obj: jobject,
) -> jstring {
    let guard = G_BLOCK_DOC.lock().unwrap();
    let out = match guard.as_ref() {
        Some(doc) => doc.to_markdown(),
        None => String::new(),
    };
    utf8_to_jstr(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetTitle(
    env: *mut JniEnv,
    _obj: jobject,
    title: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let title = jstr_to_utf8(env, title);
            doc.set_title(&title);
            JNI_TRUE
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetText(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    text: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let text = jstr_to_utf8(env, text);
            b2j(doc.set_text(index as usize, &text))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetType(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    typ: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let typ = jstr_to_utf8(env, typ);
            b2j(doc.set_type(index as usize, block_type_from_name(&typ)))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetChecked(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    checked: jboolean,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.set_checked(index as usize, checked == JNI_TRUE)),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetIndent(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    indent: jint,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.set_indent(index as usize, indent)),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentInsertBlock(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    typ: jstring,
    text: jstring,
) -> jint {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let typ = jstr_to_utf8(env, typ);
            let text = jstr_to_utf8(env, text);
            doc.insert_block(index as usize, block_type_from_name(&typ), &text) as jint
        }
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentRemoveBlock(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.remove_block(index as usize)),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSplitBlock(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    before: jstring,
    after: jstring,
) -> jint {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let before = jstr_to_utf8(env, before);
            let after = jstr_to_utf8(env, after);
            doc.split_block(index as usize, &before, &after) as jint
        }
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentMergeBlocks(
    env: *mut JniEnv,
    _obj: jobject,
    prev_index: jint,
    cur_index: jint,
    merged_text: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let merged_text = jstr_to_utf8(env, merged_text);
            b2j(doc.merge_blocks(prev_index as usize, cur_index as usize, &merged_text))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetTableCell(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    row: jint,
    col: jint,
    text: jstring,
    header: jboolean,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let text = jstr_to_utf8(env, text);
            b2j(doc.set_table_cell(index as usize, row, col, &text, header == JNI_TRUE))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentAddTableRow(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.add_table_row(index as usize)),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentAddTableColumn(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.add_table_column(index as usize)),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetCodeLanguage(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    language: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let language = jstr_to_utf8(env, language);
            b2j(doc.set_code_language(index as usize, &language))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentSetImageSrc(
    env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    src: jstring,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => {
            let src = jstr_to_utf8(env, src);
            b2j(doc.set_image_src(index as usize, &src))
        }
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentInsertTable(
    _env: *mut JniEnv,
    _obj: jobject,
    index: jint,
    cols: jint,
) -> jint {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => doc.insert_table(index as usize, cols) as jint,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentUndo(
    _env: *mut JniEnv,
    _obj: jobject,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.undo()),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDocumentRedo(
    _env: *mut JniEnv,
    _obj: jobject,
) -> jboolean {
    let mut guard = G_BLOCK_DOC.lock().unwrap();
    match guard.as_mut() {
        Some(doc) => b2j(doc.redo()),
        None => JNI_FALSE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_prettyLatex(
    env: *mut JniEnv,
    _obj: jobject,
    latex: jstring,
) -> jstring {
    let input = jstr_to_utf8(env, latex);
    utf8_to_jstr(env, &pretty_latex(&input))
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockParseInlineJson(
    env: *mut JniEnv,
    _obj: jobject,
    markdown: jstring,
) -> jstring {
    let md = jstr_to_utf8(env, markdown);
    let runs = BlockDocument::parse_inline(&md);
    let mut arr = Json::array();
    for r in &runs {
        let mut o = Json::object();
        o["text"] = Json::from(r.text.as_str());
        o["bold"] = Json::from(r.bold);
        o["italic"] = Json::from(r.italic);
        o["strike"] = Json::from(r.strike);
        o["color"] = Json::from(r.color.as_str());
        o["bg"] = Json::from(r.bg.as_str());
        o["fontSize"] = Json::from(r.font_size as i64);
        o["code"] = Json::from(r.code);
        o["link"] = Json::from(r.link);
        o["href"] = Json::from(r.href.as_str());
        o["wiki"] = Json::from(r.wiki);
        o["tag"] = Json::from(r.tag);
        o["math"] = Json::from(r.math);
        o["image"] = Json::from(r.image);
        o["src"] = Json::from(r.src.as_str());
        arr.push_back(o);
    }
    utf8_to_jstr(env, &arr.dump())
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_coninote_app_NativeCore_blockDetectShortcutJson(
    env: *mut JniEnv,
    _obj: jobject,
    text: jstring,
) -> jstring {
    let text = jstr_to_utf8(env, text);
    let sc = BlockDocument::detect_shortcut(&text);
    let mut o = Json::object();
    o["matched"] = Json::from(sc.matched);
    o["type"] = Json::from(block_type_name(sc.block_type));
    o["checked"] = Json::from(sc.checked);
    o["consumed"] = Json::from(sc.consumed as i64);
    utf8_to_jstr(env, &o.dump())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8_roundtrip() {
        for s in ["hello", "中文 #测试中文tag", "😀 #emoji", "a\0b"] {
            let enc = encode_modified_utf8(s);
            assert_eq!(decode_modified_utf8(&enc), s);
        }
        // CESU-8 / modified UTF-8 surrogate pair for U+1F600.
        let cesu = [0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80];
        assert_eq!(decode_modified_utf8(&cesu), "😀");
    }
}
