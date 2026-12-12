//! Browser storage, settings persistence, Gemini API key validation, activity log,
//! workspace localStorage v1/v2 loader, and platform capability helpers.

use pdf_studio_core::types::{ActivityEntry, ExtractionSettings};
use pdf_studio_core::workspace::{
    find_file_location, first_file_id, fresh_workspace_with_seed, sanitize_file_name, unique_name,
    LatexFileNode, LatexProjectNode, LatexRootNode, LatexWorkspaceState, NEW_FILE_CONTENT,
};
use serde::Deserialize;
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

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

pub fn load_local_notebook() -> pdf_studio_core::whiteboard::NotebookWorkspace {
    let now = now_ms();
    let Some(raw) = storage_get(WHITEBOARD_STORAGE_KEY) else {
        return pdf_studio_core::whiteboard::NotebookWorkspace::fresh(now);
    };
    match serde_json::from_str::<pdf_studio_core::whiteboard::NotebookWorkspace>(&raw) {
        Ok(mut ws) if !ws.pages.is_empty() => {
            ws.normalize_hierarchy(&Default::default());
            ws
        }
        _ => pdf_studio_core::whiteboard::NotebookWorkspace::fresh(now),
    }
}

pub fn save_local_notebook(state: &pdf_studio_core::whiteboard::NotebookWorkspace) {
    if let Ok(json) = serde_json::to_string(state) {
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
