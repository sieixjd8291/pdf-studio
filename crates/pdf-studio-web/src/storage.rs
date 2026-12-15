//! Browser storage, settings persistence, Gemini API key validation, activity log,
//! workspace localStorage v1/v2 loader, and platform capability helpers.

use base64::Engine as _;
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use pdf_studio_core::types::{ActivityEntry, ExtractionSettings};
use pdf_studio_core::workspace::{
    find_file_location, first_file_id, fresh_workspace_with_seed, sanitize_file_name, unique_name,
    LatexFileNode, LatexProjectNode, LatexRootNode, LatexWorkspaceState, NEW_FILE_CONTENT,
};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)] // Consumed by the v2 page loader once migration is enabled.
pub mod whiteboard_v2 {
    use js_sys::{Promise, Uint8Array};
    use pdf_studio_core::whiteboard_codec::{asset_reference, compute_content_hash, hydrate_asset_url};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    #[wasm_bindgen(inline_js = r#"
    export async function whiteboardAsset(scope, hash, bytes, mime, dirty) {
        const db = await new Promise((resolve, reject) => {
            const req = indexedDB.open('pdf_studio_whiteboard_v2', 1);
            let blocked = false;
            req.onupgradeneeded = () => {
                for (const name of ['manifest', 'pages', 'assets', 'sync_queue']) {
                    if (!req.result.objectStoreNames.contains(name)) req.result.createObjectStore(name);
                }
            };
            req.onblocked = () => { blocked = true; reject(new Error('Whiteboard database blocked')); };
            req.onerror = () => reject(req.error);
            req.onsuccess = () => blocked ? req.result.close() : resolve(req.result);
        });
        try {
            return await new Promise((resolve, reject) => {
                const write = bytes != null;
                const tx = db.transaction(dirty ? ['assets','sync_queue'] : ['assets'],
                    write ? 'readwrite' : 'readonly');
                const store = tx.objectStore('assets');
                const key = [scope, hash];
                let result;
                tx.oncomplete = () => resolve(result);
                tx.onabort = () => reject(tx.error || new Error('Whiteboard asset transaction aborted'));
                if (!write) {
                    const read = store.get(key);
                    read.onsuccess = () => { result = read.result?.bytes; };
                    return;
                }
                const lookup = store.getKey(key);
                lookup.onsuccess = () => {
                    if (lookup.result === undefined) store.add({bytes, mime}, key);
                    if (dirty) tx.objectStore('sync_queue').put({hash, mime}, [scope, 'asset:' + hash]);
                };
            });
        } finally { db.close(); }
    }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name = whiteboardAsset)]
        fn asset_transaction(scope: &str, hash: &str, bytes: JsValue, mime: &str, dirty: bool) -> Promise;
    }

    pub async fn idb_save_asset(
        scope: &str, hash: &str, bytes: &[u8], mime: &str, dirty: bool,
    ) -> Result<(), JsValue> {
        if scope.is_empty() || compute_content_hash(bytes) != hash
            || asset_reference(&format!("wb-asset:{hash};{mime}")).is_none()
        {
            return Err(JsValue::from_str("Invalid whiteboard asset"));
        }
        let data = Uint8Array::from(bytes);
        JsFuture::from(asset_transaction(scope, hash, data.into(), mime, dirty)).await?;
        Ok(())
    }

    pub async fn idb_load_asset(scope: &str, reference: &str) -> Result<Option<String>, JsValue> {
        let (hash, mime) = asset_reference(reference).filter(|_| !scope.is_empty())
            .ok_or_else(|| JsValue::from_str("Invalid whiteboard asset reference"))?;
        let data = JsFuture::from(asset_transaction(scope, hash, JsValue::UNDEFINED, mime, false)).await?;
        if data.is_undefined() {
            return Ok(None);
        }
        let bytes = data.dyn_into::<Uint8Array>()?.to_vec();
        hydrate_asset_url(reference, &bytes).map(Some).map_err(|e| JsValue::from_str(&e))
    }
}

pub const SETTINGS_STORAGE_KEY: &str = "pdf-studio-settings";
pub const GEMINI_KEY_STORAGE_KEY: &str = "pdf-studio-gemini-key";
pub const GEMINI_KEY_EVENT: &str = "pdf-studio-gemini-key-change";
pub const GEMINI_KEY_HEADER: &str = "X-Gemini-API-Key";
pub const LATEX_AUTOCOMPILE_KEY: &str = "pdf-studio-latex-autocompile";
pub const LATEX_AUTOCOMPILE_EVENT: &str = "pdf-studio-latex-autocompile-change";
pub const LATEX_SYNC_MODE_KEY: &str = "pdf-studio-latex-sync";

pub const WORKSPACE_KEY: &str = "pdf-studio-latex-projects-v2";
pub const WHITEBOARD_STORAGE_KEY: &str = "pdf-studio-whiteboard-notebook-v1";
pub const LEGACY_V1_KEY: &str = "pdf-studio-latex-projects-v1";
pub const LEGACY_DRAFT_KEY: &str = "pdf-studio-latex-draft";
pub const ACTIVITY_KEY: &str = "pdf-studio-activity-v1";
pub const BG_JOBS_STORAGE_KEY: &str = "pdf-studio-bg-jobs-v1";
pub const BG_RESUME_EVENT: &str = "pdf-studio-resume-jobs";
const MAX_ACTIVITY_ENTRIES: usize = 200;
const MAX_BG_JOB_AGE_MS: u64 = 24 * 60 * 60 * 1000;

static UID_COUNTER: AtomicU32 = AtomicU32::new(1);

pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1_700_000_000_000)
    }
}

pub fn next_uid(prefix: &str) -> String {
    let seq = UID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let ts = now_ms();
    #[cfg(target_arch = "wasm32")]
    let rand_bits = (js_sys::Math::random() * 1_000_000.0) as u32;
    #[cfg(not(target_arch = "wasm32"))]
    let rand_bits = seq.wrapping_mul(2654435761);
    format!("{prefix}_{ts:x}{seq:x}{rand_bits:x}")
}

pub fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn storage_get(key: &str) -> Option<String> {
    local_storage()?.get_item(key).ok().flatten()
}

pub fn storage_set(key: &str, value: &str) -> bool {
    local_storage()
        .and_then(|s| s.set_item(key, value).ok())
        .is_some()
}

pub fn storage_remove(key: &str) {
    if let Some(s) = local_storage() {
        let _ = s.remove_item(key);
    }
}

pub fn dispatch_window_event(name: &str) {
    if let Some(win) = web_sys::window() {
        if let Ok(ev) = web_sys::CustomEvent::new(name) {
            let _ = win.dispatch_event(&ev);
        }
    }
}

pub fn is_online() -> bool {
    web_sys::window()
        .map(|w| w.navigator().on_line())
        .unwrap_or(true)
}

pub fn detect_in_app_browser() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let ua = win.navigator().user_agent().unwrap_or_default();
    let markers = [
        "FBAN/",
        "FBAV/",
        "FBBV/",
        "Instagram",
        "Snapchat",
        "Line/",
        "MicroMessenger",
        "LinkedInApp",
        "Pinterest/",
        "WhatsApp",
        "Telegram/",
        "GSA/",
        "DuckDuckGo/",
        "Twitter/",
    ];
    if markers.iter().any(|m| ua.contains(m)) {
        return true;
    }
    let lower = ua.to_ascii_lowercase();
    lower.contains("; wv)") || lower.contains(";wv)")
}

/* --------------------------------------------------------------------------
   Settings & Gemini API Key
   -------------------------------------------------------------------------- */

pub fn load_settings() -> ExtractionSettings {
    let Some(raw) = storage_get(SETTINGS_STORAGE_KEY) else {
        return ExtractionSettings::default();
    };
    serde_json::from_str::<ExtractionSettings>(&raw).unwrap_or_default()
}

pub fn save_settings(settings: &ExtractionSettings) {
    if let Ok(json) = serde_json::to_string(settings) {
        let _ = storage_set(SETTINGS_STORAGE_KEY, &json);
    }
}

pub fn get_gemini_api_key() -> String {
    storage_get(GEMINI_KEY_STORAGE_KEY)
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn set_gemini_api_key(key: &str) -> bool {
    let trimmed = key.trim();
    let ok = if trimmed.is_empty() {
        storage_remove(GEMINI_KEY_STORAGE_KEY);
        true
    } else {
        storage_set(GEMINI_KEY_STORAGE_KEY, trimmed)
    };
    if ok {
        dispatch_window_event(GEMINI_KEY_EVENT);
    }
    ok
}

pub fn clear_gemini_api_key() {
    let _ = set_gemini_api_key("");
}

pub fn get_latex_autocompile() -> bool {
    storage_get(LATEX_AUTOCOMPILE_KEY).as_deref() == Some("1")
}

pub fn set_latex_autocompile(enabled: bool) {
    let _ = storage_set(LATEX_AUTOCOMPILE_KEY, if enabled { "1" } else { "0" });
    dispatch_window_event(LATEX_AUTOCOMPILE_EVENT);
}

pub fn get_latex_sync_mode() -> bool {
    storage_get(LATEX_SYNC_MODE_KEY).as_deref() != Some("0")
}

pub fn set_latex_sync_mode(enabled: bool) {
    let _ = storage_set(LATEX_SYNC_MODE_KEY, if enabled { "1" } else { "0" });
}

#[derive(Deserialize)]
struct ModelsCheckResponse {
    #[serde(default)]
    models: Option<Vec<serde_json::Value>>,
}

pub async fn validate_gemini_api_key(key: &str) -> bool {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(win) = web_sys::window() else {
        return false;
    };
    let opts = web_sys::RequestInit::new();
    opts.set_method("GET");
    opts.set_mode(web_sys::RequestMode::Cors);

    let Ok(headers) = web_sys::Headers::new() else {
        return false;
    };
    let _ = headers.set("x-goog-api-key", trimmed);
    opts.set_headers(&headers);

    let url = "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1";
    let Ok(req) = web_sys::Request::new_with_str_and_init(url, &opts) else {
        return false;
    };
    let Ok(resp_val) = JsFuture::from(win.fetch_with_request(&req)).await else {
        return false;
    };
    let Ok(resp) = resp_val.dyn_into::<web_sys::Response>() else {
        return false;
    };
    if !resp.ok() {
        return false;
    }
    let Ok(text_promise) = resp.text() else {
        return false;
    };
    let Ok(text_val) = JsFuture::from(text_promise).await else {
        return false;
    };
    let Some(body) = text_val.as_string() else {
        return false;
    };
    serde_json::from_str::<ModelsCheckResponse>(&body)
        .map(|d| d.models.is_some())
        .unwrap_or(false)
}

/* --------------------------------------------------------------------------
   Local Workspace Persistence (v2 + v1 auto-migration + legacy draft)
   -------------------------------------------------------------------------- */

#[derive(Deserialize)]
struct LegacyV1Node {
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    children: Option<Vec<LegacyV1Node>>,
}

#[derive(Deserialize)]
struct LegacyV1Project {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    created_at: Option<u64>,
    root: Vec<LegacyV1Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyV1State {
    projects: Vec<LegacyV1Project>,
    #[serde(default)]
    active_file_id: Option<String>,
}

fn walk_v1_nodes(nodes: &[LegacyV1Node], files: &mut Vec<LatexFileNode>, now: u64) {
    for n in nodes {
        if n.kind == "file" {
            if let Some(ref content) = n.content {
                let existing: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
                let sanitized = sanitize_file_name(&n.name);
                let desired = if sanitized.is_empty() {
                    "untitled.tex".to_string()
                } else {
                    sanitized
                };
                let fname = unique_name(&existing, &desired);
                files.push(LatexFileNode {
                    id: next_uid("file"),
                    name: fname,
                    content: content.clone(),
                    updated_at: now,
                });
            }
        } else if n.kind == "folder" {
            if let Some(ref children) = n.children {
                walk_v1_nodes(children, files, now);
            }
        }
    }
}

fn migrate_v1_workspace(raw: &str) -> Option<LatexWorkspaceState> {
    let parsed: LegacyV1State = serde_json::from_str(raw).ok()?;
    if parsed.projects.is_empty() {
        return None;
    }
    let now = now_ms();
    let mut tree = Vec::new();
    for old in parsed.projects {
        let mut files = Vec::new();
        walk_v1_nodes(&old.root, &mut files, now);
        if files.is_empty() {
            files.push(LatexFileNode {
                id: next_uid("file"),
                name: "main.tex".to_string(),
                content: NEW_FILE_CONTENT.to_string(),
                updated_at: now,
            });
        }
        tree.push(LatexRootNode::Project(LatexProjectNode {
            id: old.id.unwrap_or_else(|| next_uid("proj")),
            name: old.name,
            files,
            main_file_id: None,
            created_at: old.created_at.unwrap_or(now),
            updated_at: now,
        }));
    }
    let active_file_id = parsed
        .active_file_id
        .filter(|fid| find_file_location(&tree, fid).is_some())
        .or_else(|| first_file_id(&tree));
    Some(LatexWorkspaceState {
        tree,
        active_file_id,
    })
}

pub fn load_local_workspace() -> LatexWorkspaceState {
    if let Some(raw) = storage_get(WORKSPACE_KEY) {
        if let Ok(mut parsed) = serde_json::from_str::<LatexWorkspaceState>(&raw) {
            let valid_active = parsed
                .active_file_id
                .as_deref()
                .and_then(|id| find_file_location(&parsed.tree, id).map(|_| id.to_string()))
                .or_else(|| first_file_id(&parsed.tree));
            parsed.active_file_id = valid_active;
            return parsed;
        }
    }
    if let Some(v1) = storage_get(LEGACY_V1_KEY) {
        if let Some(migrated) = migrate_v1_workspace(&v1) {
            save_local_workspace(&migrated);
            return migrated;
        }
    }
    if let Some(draft) = storage_get(LEGACY_DRAFT_KEY)
        .filter(|draft| !draft.trim().is_empty())
    {
        return fresh_workspace_with_seed(
            Some(&draft),
            next_uid("proj"),
            next_uid("file"),
            now_ms(),
        );
    }
    LatexWorkspaceState {
        tree: Vec::new(),
        active_file_id: None,
    }
}

pub fn save_local_workspace(state: &LatexWorkspaceState) {
    if let Ok(json) = serde_json::to_string(state) {
        let _ = storage_set(WORKSPACE_KEY, &json);
    }
}

/* --------------------------------------------------------------------------
   Content-Addressed Whiteboard Media Store (Memory + IndexedDB, Quota-Safe)
   -------------------------------------------------------------------------- */

const WB_ASSET_DB_NAME: &str = "pdf-studio-wb-assets-v1";
const WB_ASSET_STORE_NAME: &str = "assets";
const MAX_MEM_ASSET_ITEMS: usize = 72;
const MAX_MEM_ASSET_BYTES: usize = 48 * 1024 * 1024;
const MAX_MEM_DATA_URLS: usize = 64;

#[derive(Default)]
struct MemAssetBytesCache {
    entries: HashMap<String, (String, Vec<u8>)>,
    order: VecDeque<String>,
    total_bytes: usize,
}

impl MemAssetBytesCache {
    fn get(&mut self, id: &str) -> Option<(String, Vec<u8>)> {
        let val = self.entries.get(id)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == id) {
            self.order.remove(pos);
        }
        self.order.push_back(id.to_string());
        Some(val)
    }

    fn insert(&mut self, id: String, mime: String, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some((_, old)) = self.entries.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            if let Some(pos) = self.order.iter().position(|k| k == &id) {
                self.order.remove(pos);
            }
        }
        if bytes.len() > MAX_MEM_ASSET_BYTES {
            return;
        }
        while self.entries.len() >= MAX_MEM_ASSET_ITEMS
            || self.total_bytes.saturating_add(bytes.len()) > MAX_MEM_ASSET_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some((_, evicted)) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes.len());
        self.entries.insert(id.clone(), (mime, bytes));
        self.order.push_back(id);
    }
}

#[derive(Default)]
struct MemDataUrlCache {
    entries: HashMap<String, String>,
    order: VecDeque<String>,
}

impl MemDataUrlCache {
    fn get(&self, id: &str) -> Option<String> {
        self.entries.get(id).cloned()
    }

    fn insert(&mut self, id: String, data_url: String) {
        if data_url.is_empty() {
            return;
        }
        if let Some(pos) = self.order.iter().position(|k| k == &id) {
            self.order.remove(pos);
        }
        self.entries.insert(id.clone(), data_url);
        self.order.push_back(id);
        while self.entries.len() > MAX_MEM_DATA_URLS {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

thread_local! {
    static WB_ASSET_DB: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    static WB_MEM_BYTES: RefCell<MemAssetBytesCache> = RefCell::new(MemAssetBytesCache::default());
    static WB_MEM_URLS: RefCell<MemDataUrlCache> = RefCell::new(MemDataUrlCache::default());
}

pub fn compute_wb_asset_id(prefix: &str, bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf29ce484222325 ^ (bytes.len() as u64);
    let mut h2: u64 = 0x9e3779b97f4a7c15 ^ ((bytes.len() as u64).rotate_left(17));
    for (i, &b) in bytes.iter().enumerate() {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 ^= (b as u64).wrapping_add((i as u64).wrapping_mul(0x517cc1b727220a95));
        h2 = h2.rotate_left(7).wrapping_mul(0x94d049bb133111eb);
    }
    format!("{prefix}_{h1:016x}{h2:016x}_{}", bytes.len())
}

pub fn encode_bytes_to_data_url(mime: &str, bytes: &[u8]) -> String {
    let clean_mime = if mime.trim().is_empty() {
        "application/octet-stream"
    } else {
        mime.trim()
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{clean_mime};base64,{b64}")
}

pub fn decode_base64_data_url(data_url: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_url.strip_prefix("data:")?;
    let (meta, body) = rest.split_once(',')?;
    if !meta.split(';').any(|part| part.trim().eq_ignore_ascii_case("base64")) {
        return None;
    }
    let mime = meta
        .split(';')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("image/png")
        .to_string();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some((mime, bytes))
}

async fn open_wb_asset_db() -> Option<JsValue> {
    if let Some(cached) = WB_ASSET_DB.with(|slot| slot.borrow().clone()) {
        return Some(cached);
    }
    let win = web_sys::window()?;
    let idb = Reflect::get(win.as_ref(), &JsValue::from_str("indexedDB")).ok()?;
    if idb.is_null() || idb.is_undefined() {
        return None;
    }
    let open_fn = Reflect::get(&idb, &JsValue::from_str("open"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let req = open_fn
        .call2(
            &idb,
            &JsValue::from_str(WB_ASSET_DB_NAME),
            &JsValue::from_f64(1.0),
        )
        .ok()?;

    let req_for_upgrade = req.clone();
    let onupgrade = Closure::<dyn FnMut(JsValue)>::new(move |_ev: JsValue| {
        let Ok(db) = Reflect::get(&req_for_upgrade, &JsValue::from_str("result")) else {
            return;
        };
        let Ok(names) = Reflect::get(&db, &JsValue::from_str("objectStoreNames")) else {
            return;
        };
        let already_exists = Reflect::get(&names, &JsValue::from_str("contains"))
            .ok()
            .and_then(|f| f.dyn_into::<Function>().ok())
            .and_then(|f| f.call1(&names, &JsValue::from_str(WB_ASSET_STORE_NAME)).ok())
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !already_exists {
            if let Ok(create_fn) = Reflect::get(&db, &JsValue::from_str("createObjectStore"))
                .and_then(|f| f.dyn_into::<Function>().map_err(Into::into))
            {
                let _ = create_fn.call1(&db, &JsValue::from_str(WB_ASSET_STORE_NAME));
            }
        }
    });
    let _ = Reflect::set(
        &req,
        &JsValue::from_str("onupgradeneeded"),
        onupgrade.as_ref().unchecked_ref(),
    );

    let req_promise = req.clone();
    let promise = Promise::new(&mut |resolve, reject| {
        let req_ok = req_promise.clone();
        let onsuccess = Closure::once(move || {
            let res = Reflect::get(&req_ok, &JsValue::from_str("result")).unwrap_or(JsValue::NULL);
            let _ = resolve.call1(&JsValue::UNDEFINED, &res);
        });
        let reject_err = reject.clone();
        let onerror = Closure::once(move || {
            let _ = reject_err.call1(&JsValue::UNDEFINED, &JsValue::from_str("idb open failed"));
        });
        let onblocked = Closure::once(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str("idb blocked"));
        });
        let _ = Reflect::set(
            &req_promise,
            &JsValue::from_str("onsuccess"),
            onsuccess.as_ref().unchecked_ref(),
        );
        let _ = Reflect::set(
            &req_promise,
            &JsValue::from_str("onerror"),
            onerror.as_ref().unchecked_ref(),
        );
        let _ = Reflect::set(
            &req_promise,
            &JsValue::from_str("onblocked"),
            onblocked.as_ref().unchecked_ref(),
        );
        onsuccess.forget();
        onerror.forget();
        onblocked.forget();
    });
    let db_val = JsFuture::from(promise).await.ok();
    drop(onupgrade);
    if let Some(ref db) = db_val {
        WB_ASSET_DB.with(|slot| {
            *slot.borrow_mut() = Some(db.clone());
        });
    }
    db_val
}

async fn idb_put_wb_asset(asset_id: &str, mime: &str, bytes: &[u8]) -> bool {
    let Some(db) = open_wb_asset_db().await else {
        return false;
    };
    let Ok(tx_fn) = Reflect::get(&db, &JsValue::from_str("transaction"))
        .and_then(|f| f.dyn_into::<Function>().map_err(Into::into))
    else {
        WB_ASSET_DB.with(|slot| {
            *slot.borrow_mut() = None;
        });
        return false;
    };
    let stores = Array::new();
    stores.push(&JsValue::from_str(WB_ASSET_STORE_NAME));
    let Ok(tx) = tx_fn.call2(&db, &stores, &JsValue::from_str("readwrite")) else {
        WB_ASSET_DB.with(|slot| {
            *slot.borrow_mut() = None;
        });
        return false;
    };
    let Ok(store_fn) = Reflect::get(&tx, &JsValue::from_str("objectStore"))
        .and_then(|f| f.dyn_into::<Function>().map_err(Into::into))
    else {
        return false;
    };
    let Ok(store) = store_fn.call1(&tx, &JsValue::from_str(WB_ASSET_STORE_NAME)) else {
        return false;
    };
    let Ok(put_fn) = Reflect::get(&store, &JsValue::from_str("put"))
        .and_then(|f| f.dyn_into::<Function>().map_err(Into::into))
    else {
        return false;
    };

    let record = Object::new();
    let _ = Reflect::set(
        &record,
        &JsValue::from_str("mime"),
        &JsValue::from_str(mime),
    );
    let u8_arr = Uint8Array::from(bytes);
    let _ = Reflect::set(&record, &JsValue::from_str("bytes"), &u8_arr);

    let Ok(req) = put_fn.call2(&store, &record, &JsValue::from_str(asset_id)) else {
        return false;
    };
    let promise = Promise::new(&mut |resolve, reject| {
        let oncomplete = Closure::once(move || {
            let _ = resolve.call1(&JsValue::UNDEFINED, &JsValue::TRUE);
        });
        let reject_tx = reject.clone();
        let onabort = Closure::once(move || {
            let _ = reject_tx.call1(&JsValue::UNDEFINED, &JsValue::from_str("idb tx aborted"));
        });
        let onerror = Closure::once(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str("idb put error"));
        });
        let _ = Reflect::set(
            &tx,
            &JsValue::from_str("oncomplete"),
            oncomplete.as_ref().unchecked_ref(),
        );
        let _ = Reflect::set(
            &tx,
            &JsValue::from_str("onabort"),
            onabort.as_ref().unchecked_ref(),
        );
        let _ = Reflect::set(
            &req,
            &JsValue::from_str("onerror"),
            onerror.as_ref().unchecked_ref(),
        );
        oncomplete.forget();
        onabort.forget();
        onerror.forget();
    });
    JsFuture::from(promise).await.is_ok()
}

async fn idb_get_wb_asset(asset_id: &str) -> Option<(String, Vec<u8>)> {
    let db = open_wb_asset_db().await?;
    let tx_fn = Reflect::get(&db, &JsValue::from_str("transaction"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let stores = Array::new();
    stores.push(&JsValue::from_str(WB_ASSET_STORE_NAME));
    let tx = match tx_fn.call2(&db, &stores, &JsValue::from_str("readonly")) {
        Ok(t) => t,
        Err(_) => {
            WB_ASSET_DB.with(|slot| {
                *slot.borrow_mut() = None;
            });
            return None;
        }
    };
    let store = Reflect::get(&tx, &JsValue::from_str("objectStore"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?
        .call1(&tx, &JsValue::from_str(WB_ASSET_STORE_NAME))
        .ok()?;
    let req = Reflect::get(&store, &JsValue::from_str("get"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?
        .call1(&store, &JsValue::from_str(asset_id))
        .ok()?;

    let req_ok = req.clone();
    let promise = Promise::new(&mut |resolve, reject| {
        let req_res = req_ok.clone();
        let onsuccess = Closure::once(move || {
            let res = Reflect::get(&req_res, &JsValue::from_str("result")).unwrap_or(JsValue::NULL);
            let _ = resolve.call1(&JsValue::UNDEFINED, &res);
        });
        let onerror = Closure::once(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str("idb get error"));
        });
        let _ = Reflect::set(
            &req_ok,
            &JsValue::from_str("onsuccess"),
            onsuccess.as_ref().unchecked_ref(),
        );
        let _ = Reflect::set(
            &req_ok,
            &JsValue::from_str("onerror"),
            onerror.as_ref().unchecked_ref(),
        );
        onsuccess.forget();
        onerror.forget();
    });

    let val = JsFuture::from(promise).await.ok()?;
    if val.is_null() || val.is_undefined() {
        return None;
    }
    let mime = Reflect::get(&val, &JsValue::from_str("mime"))
        .ok()
        .and_then(|v| v.as_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let raw_bytes = Reflect::get(&val, &JsValue::from_str("bytes")).ok()?;
    if raw_bytes.is_null() || raw_bytes.is_undefined() {
        return None;
    }
    let u8_arr = Uint8Array::new(&raw_bytes);
    let bytes = u8_arr.to_vec();
    if bytes.is_empty() {
        return None;
    }
    Some((mime, bytes))
}

/// Synchronously caches asset bytes in memory and asynchronously writes through to IndexedDB.
pub fn cache_wb_asset_bytes(asset_id: &str, mime: &str, bytes: Vec<u8>) {
    if asset_id.is_empty() || bytes.is_empty() {
        return;
    }
    let aid = asset_id.to_string();
    let mime_s = if mime.trim().is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime.trim().to_string()
    };
    WB_MEM_BYTES.with(|c| {
        c.borrow_mut().insert(aid.clone(), mime_s.clone(), bytes.clone());
    });
    if web_sys::window().is_some() {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = idb_put_wb_asset(&aid, &mime_s, &bytes).await;
        });
    }
}

pub fn cache_wb_asset_data_url_sync(asset_id: &str, data_url: &str) {
    if asset_id.is_empty() || data_url.is_empty() {
        return;
    }
    WB_MEM_URLS.with(|c| {
        c.borrow_mut().insert(asset_id.to_string(), data_url.to_string());
    });
    if let Some((mime, bytes)) = decode_base64_data_url(data_url) {
        let already = WB_MEM_BYTES.with(|c| c.borrow().entries.contains_key(asset_id));
        if !already {
            cache_wb_asset_bytes(asset_id, &mime, bytes);
        }
    }
}

pub fn get_wb_asset_bytes_sync(asset_id: &str) -> Option<(String, Vec<u8>)> {
    if asset_id.is_empty() {
        return None;
    }
    WB_MEM_BYTES.with(|c| c.borrow_mut().get(asset_id))
}

pub fn get_wb_asset_data_url_sync(asset_id: &str) -> Option<String> {
    if asset_id.is_empty() {
        return None;
    }
    if let Some(hit) = WB_MEM_URLS.with(|c| c.borrow().get(asset_id)) {
        return Some(hit);
    }
    if let Some((mime, bytes)) = WB_MEM_BYTES.with(|c| c.borrow_mut().get(asset_id)) {
        let url = encode_bytes_to_data_url(&mime, &bytes);
        WB_MEM_URLS.with(|c| c.borrow_mut().insert(asset_id.to_string(), url.clone()));
        return Some(url);
    }
    None
}

pub async fn get_wb_asset_bytes(asset_id: &str) -> Option<(String, Vec<u8>)> {
    if asset_id.is_empty() {
        return None;
    }
    if let Some(hit) = get_wb_asset_bytes_sync(asset_id) {
        return Some(hit);
    }
    let (mime, bytes) = idb_get_wb_asset(asset_id).await?;
    WB_MEM_BYTES.with(|c| {
        c.borrow_mut().insert(asset_id.to_string(), mime.clone(), bytes.clone());
    });
    Some((mime, bytes))
}

pub async fn get_wb_asset_data_url(asset_id: &str) -> Option<String> {
    if asset_id.is_empty() {
        return None;
    }
    if let Some(hit) = get_wb_asset_data_url_sync(asset_id) {
        return Some(hit);
    }
    let (mime, bytes) = get_wb_asset_bytes(asset_id).await?;
    let url = encode_bytes_to_data_url(&mime, &bytes);
    WB_MEM_URLS.with(|c| c.borrow_mut().insert(asset_id.to_string(), url.clone()));
    Some(url)
}

/// Stores a base64 `data:` URL into memory + IndexedDB and returns its content-addressed `asset_id`.
pub fn store_wb_asset_from_data_url(prefix: &str, data_url: &str) -> Option<String> {
    let (mime, bytes) = decode_base64_data_url(data_url)?;
    let aid = compute_wb_asset_id(prefix, &bytes);
    WB_MEM_URLS.with(|c| c.borrow_mut().insert(aid.clone(), data_url.to_string()));
    cache_wb_asset_bytes(&aid, &mime, bytes);
    Some(aid)
}

/// Offloads heavy base64 images & PDF page cover snapshots into the content-addressed store
/// in place so `NotebookWorkspace` stays lightweight in memory, `localStorage`, and cloud JSON.
pub fn offload_notebook_media_in_place(ws: &mut pdf_studio_core::whiteboard::NotebookWorkspace) {
    use pdf_studio_core::whiteboard::ElementKind;

    for page in &mut ws.pages {
        for el in &mut page.elements {
            match &mut el.kind {
                ElementKind::Image {
                    data_url,
                    asset_id,
                    ..
                } => {
                    if !data_url.is_empty() {
                        if let Some(aid) = asset_id.clone() {
                            cache_wb_asset_data_url_sync(&aid, data_url);
                            data_url.clear();
                        } else if let Some(aid) = store_wb_asset_from_data_url("img", data_url) {
                            *asset_id = Some(aid);
                            data_url.clear();
                        }
                    }
                }
                ElementKind::PdfDocument {
                    pages,
                    cover_asset_id,
                    ..
                } => {
                    if let Some(first) = pages.first().filter(|s| !s.is_empty()) {
                        if let Some(cov) = cover_asset_id.clone() {
                            cache_wb_asset_data_url_sync(&cov, first);
                        } else if let Some(cov) = store_wb_asset_from_data_url("img", first) {
                            *cover_asset_id = Some(cov);
                        }
                    }
                    if !pages.is_empty() {
                        pages.clear();
                    }
                }
                _ => {}
            }
        }
    }
}

#[inline]
fn round_2dp(v: f64) -> f64 {
    if v.is_finite() {
        (v * 100.0).round() / 100.0
    } else {
        0.0
    }
}

#[inline]
fn round_3dp(v: f64) -> f64 {
    if v.is_finite() {
        (v * 1000.0).round() / 1000.0
    } else {
        0.5
    }
}

/// Losslessly compacts stroke/element coordinates (0.01px precision) and offloads heavy binary
/// media into content-addressed storage so cloud & local JSON payloads stay tiny without any
/// lossy image/PDF compression.
pub fn compact_notebook_for_storage(
    state: &pdf_studio_core::whiteboard::NotebookWorkspace,
) -> pdf_studio_core::whiteboard::NotebookWorkspace {
    use pdf_studio_core::whiteboard::ElementKind;

    let mut compact = state.clone();
    offload_notebook_media_in_place(&mut compact);
    for page in &mut compact.pages {
        for el in &mut page.elements {
            el.x = round_2dp(el.x);
            el.y = round_2dp(el.y);
            el.width = round_2dp(el.width);
            el.height = round_2dp(el.height);
            match &mut el.kind {
                ElementKind::Freehand {
                    points, pressures, ..
                } => {
                    for p in points.iter_mut() {
                        p[0] = round_2dp(p[0]);
                        p[1] = round_2dp(p[1]);
                    }
                    for pr in pressures.iter_mut() {
                        *pr = round_3dp(*pr);
                    }
                }
                ElementKind::Line { points } | ElementKind::Arrow { points, .. } => {
                    for p in points.iter_mut() {
                        p[0] = round_2dp(p[0]);
                        p[1] = round_2dp(p[1]);
                    }
                }
                _ => {}
            }
        }
    }
    compact
}

pub fn collect_notebook_asset_ids(
    ws: &pdf_studio_core::whiteboard::NotebookWorkspace,
) -> Vec<String> {
    use pdf_studio_core::whiteboard::ElementKind;

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut push_aid = |opt: &Option<String>| {
        if let Some(aid) = opt.as_deref().filter(|s| !s.is_empty()) {
            if seen.insert(aid.to_string()) {
                out.push(aid.to_string());
            }
        }
    };
    let all_pages = ws
        .pages
        .iter()
        .chain(ws.deleted_pages.iter().map(|dp| &dp.page));
    for page in all_pages {
        for el in &page.elements {
            match &el.kind {
                ElementKind::Image { asset_id, .. } => push_aid(asset_id),
                ElementKind::PdfDocument {
                    asset_id,
                    cover_asset_id,
                    ..
                } => {
                    push_aid(asset_id);
                    push_aid(cover_asset_id);
                }
                ElementKind::FileCard { asset_id, .. } => push_aid(asset_id),
                _ => {}
            }
        }
    }
    out
}

fn cloud_notebook_cache_key(uid: &str) -> String {
    format!("pdf-studio-whiteboard-cloud-cache-v1:{uid}")
}

fn cloud_wb_assets_index_key(uid: &str) -> String {
    format!("pdf-studio-wb-cloud-assets-v1:{uid}")
}

pub fn load_known_cloud_wb_assets(uid: &str) -> std::collections::HashSet<String> {
    if uid.is_empty() {
        return std::collections::HashSet::new();
    }
    storage_get(&cloud_wb_assets_index_key(uid))
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

pub fn save_known_cloud_wb_assets(uid: &str, ids: &std::collections::HashSet<String>) {
    if uid.is_empty() {
        return;
    }
    let list: Vec<&String> = ids.iter().collect();
    if let Ok(json) = serde_json::to_string(&list) {
        let _ = storage_set(&cloud_wb_assets_index_key(uid), &json);
    }
}

/// Loads the per-account cached cloud notebook (strictly isolated from anonymous local storage).
pub fn load_cloud_cached_notebook(
    uid: &str,
) -> Option<pdf_studio_core::whiteboard::NotebookWorkspace> {
    if uid.is_empty() {
        return None;
    }
    let raw = storage_get(&cloud_notebook_cache_key(uid))?;
    match serde_json::from_str::<pdf_studio_core::whiteboard::NotebookWorkspace>(&raw) {
        Ok(mut ws) if !ws.pages.is_empty() => {
            ws.normalize_hierarchy(&Default::default());
            Some(ws)
        }
        _ => None,
    }
}

/// Saves the per-account cloud notebook cache without ever polluting anonymous local storage.
pub fn save_cloud_cached_notebook(
    uid: &str,
    state: &pdf_studio_core::whiteboard::NotebookWorkspace,
) {
    if uid.is_empty() {
        return;
    }
    let compact = compact_notebook_for_storage(state);
    if let Ok(json) = serde_json::to_string(&compact) {
        let _ = storage_set(&cloud_notebook_cache_key(uid), &json);
    }
}

pub fn load_local_notebook() -> pdf_studio_core::whiteboard::NotebookWorkspace {
    let now = now_ms();
    let Some(raw) = storage_get(WHITEBOARD_STORAGE_KEY) else {
        return pdf_studio_core::whiteboard::NotebookWorkspace::fresh(now);
    };
    match serde_json::from_str::<pdf_studio_core::whiteboard::NotebookWorkspace>(&raw) {
        Ok(mut ws) if !ws.pages.is_empty() => {
            ws.normalize_hierarchy(&Default::default());
            // Migrate any legacy inline base64 media blobs out of localStorage into IndexedDB
            let had_inline = ws.pages.iter().any(|p| {
                p.elements.iter().any(|e| match &e.kind {
                    pdf_studio_core::whiteboard::ElementKind::Image { data_url, .. } => {
                        data_url.starts_with("data:") && data_url.contains(";base64,")
                    }
                    pdf_studio_core::whiteboard::ElementKind::PdfDocument { pages, .. } => {
                        !pages.is_empty()
                    }
                    _ => false,
                })
            });
            if had_inline {
                offload_notebook_media_in_place(&mut ws);
                save_local_notebook(&ws);
            }
            ws
        }
        _ => pdf_studio_core::whiteboard::NotebookWorkspace::fresh(now),
    }
}

pub fn save_local_notebook(state: &pdf_studio_core::whiteboard::NotebookWorkspace) {
    let compact = compact_notebook_for_storage(state);
    if let Ok(json) = serde_json::to_string(&compact) {
        let _ = storage_set(WHITEBOARD_STORAGE_KEY, &json);
    }
}

pub fn has_local_workspace_items() -> bool {
    !load_local_workspace().tree.is_empty()
}

pub fn clear_local_workspace() {
    let empty = LatexWorkspaceState {
        tree: Vec::new(),
        active_file_id: None,
    };
    save_local_workspace(&empty);
    storage_remove(LEGACY_V1_KEY);
    storage_remove(LEGACY_DRAFT_KEY);
}

/* --------------------------------------------------------------------------
   Local Activity History
   -------------------------------------------------------------------------- */

pub fn get_local_activity() -> Vec<ActivityEntry> {
    let Some(raw) = storage_get(ACTIVITY_KEY) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<ActivityEntry>>(&raw).unwrap_or_default()
}

pub fn record_local_activity(entry: ActivityEntry) {
    let mut all = get_local_activity();
    if all.iter().any(|e| e.id == entry.id) {
        return;
    }
    all.insert(0, entry);
    all.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    all.truncate(MAX_ACTIVITY_ENTRIES);
    if let Ok(json) = serde_json::to_string(&all) {
        let _ = storage_set(ACTIVITY_KEY, &json);
    }
}

/* --------------------------------------------------------------------------
   Local-Only Background Import/Export Job Checkpointing (Device Isolated)
   -------------------------------------------------------------------------- */

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundJobKind {
    Import,
    Export,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundJobCheckpoint {
    pub id: String,
    pub session_id: String,
    pub kind: BackgroundJobKind,
    pub tool: String,
    pub label: String,
    pub completed: usize,
    pub total: usize,
    pub updated_at_ms: u64,
}

thread_local! {
    static TAB_SESSION_ID: std::cell::OnceCell<String> = const { std::cell::OnceCell::new() };
}

fn tab_session_id() -> String {
    TAB_SESSION_ID.with(|cell| cell.get_or_init(|| next_uid("tab")).clone())
}

fn load_bg_jobs() -> Vec<BackgroundJobCheckpoint> {
    let Some(raw) = storage_get(BG_JOBS_STORAGE_KEY) else {
        return Vec::new();
    };
    let now = now_ms();
    serde_json::from_str::<Vec<BackgroundJobCheckpoint>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .filter(|j| now.saturating_sub(j.updated_at_ms) <= MAX_BG_JOB_AGE_MS)
        .collect()
}

fn save_bg_jobs(jobs: &[BackgroundJobCheckpoint]) {
    if jobs.is_empty() {
        storage_remove(BG_JOBS_STORAGE_KEY);
        crate::browser::notify_sw_job_state(false);
    } else if let Ok(json) = serde_json::to_string(jobs) {
        let _ = storage_set(BG_JOBS_STORAGE_KEY, &json);
        crate::browser::notify_sw_job_state(true);
    }
}

pub fn upsert_bg_job_checkpoint(
    id: &str,
    kind: BackgroundJobKind,
    tool: &str,
    label: &str,
    completed: usize,
    total: usize,
) {
    let mut jobs = load_bg_jobs();
    let entry = BackgroundJobCheckpoint {
        id: id.to_string(),
        session_id: tab_session_id(),
        kind,
        tool: tool.to_string(),
        label: label.to_string(),
        completed,
        total,
        updated_at_ms: now_ms(),
    };
    if let Some(existing) = jobs.iter_mut().find(|j| j.id == id) {
        *existing = entry;
    } else {
        jobs.push(entry);
    }
    save_bg_jobs(&jobs);
}

pub fn complete_bg_job_checkpoint(id: &str) {
    let mut jobs = load_bg_jobs();
    let before = jobs.len();
    jobs.retain(|j| j.id != id);
    if jobs.len() != before {
        save_bg_jobs(&jobs);
    }
}

/// RAII guard that removes a background job checkpoint on normal task completion/error return,
/// leaving it persisted only if the browser tab is suspended or killed mid-job.
pub struct BgJobGuard {
    id: String,
    kind: BackgroundJobKind,
    tool: String,
    label: String,
    total: usize,
}

impl BgJobGuard {
    pub fn start(
        prefix: &str,
        kind: BackgroundJobKind,
        tool: impl Into<String>,
        label: impl Into<String>,
        total: usize,
    ) -> Self {
        let id = next_uid(prefix);
        let tool = tool.into();
        let label = label.into();
        upsert_bg_job_checkpoint(&id, kind.clone(), &tool, &label, 0, total);
        Self {
            id,
            kind,
            tool,
            label,
            total,
        }
    }

    pub fn update(&self, completed: usize) {
        upsert_bg_job_checkpoint(
            &self.id,
            self.kind.clone(),
            &self.tool,
            &self.label,
            completed,
            self.total,
        );
    }
}

impl Drop for BgJobGuard {
    fn drop(&mut self) {
        complete_bg_job_checkpoint(&self.id);
    }
}

/// Returns and clears any unfinished jobs left behind by a previous suspended/closed tab session.
pub fn take_interrupted_bg_jobs() -> Vec<BackgroundJobCheckpoint> {
    let current = tab_session_id();
    let all = load_bg_jobs();
    let mut interrupted = Vec::new();
    let mut active = Vec::new();
    for job in all {
        if job.session_id == current {
            active.push(job);
        } else {
            interrupted.push(job);
        }
    }
    if !interrupted.is_empty() {
        save_bg_jobs(&active);
    }
    interrupted
}
