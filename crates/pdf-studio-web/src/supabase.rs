//! Pure-Rust WASM client for Supabase Auth, PostgREST (`workspace_manifests`, `activity_events`),
//! Storage (`workspace-files` gzipped objects), and multi-tab `BroadcastChannel` sync.

use crate::storage::{
    is_online, local_storage, next_uid, now_ms, record_local_activity, storage_get, storage_remove,
    storage_set,
};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use leptos::prelude::*;
use pdf_studio_core::email_validation::validate_official_email;
use pdf_studio_core::types::ActivityEntry;
use pdf_studio_core::workspace::{
    collect_all_files, count_tree_stats, describe_auth_error, find_file_location, first_file_id,
    normalize_supabase_url, prune_tombstones, rebuild_tree_from_manifest, strip_file_contents,
    CloudManifestDoc, LatexWorkspaceState, ManifestRootNode,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

const SESSION_KEY: &str = "pdf_studio_user_session";
const TOKEN_KEY: &str = "pdf_studio_supabase_tokens";
const BUCKET: &str = "workspace-files";
const BROADCAST_NAME: &str = "pdf_studio_workspace_channel";
const USER_QUOTA_CHARS: usize = 10 * 1024 * 1024;
const MAX_FILE_CHARS: usize = 800_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppUser {
    pub uid: String,
    pub email: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredTokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SupabaseUserPayload {
    id: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    email_confirmed_at: Option<String>,
    #[serde(default)]
    confirmed_at: Option<String>,
    #[serde(default)]
    identities: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    user_metadata: Option<serde_json::Value>,
    #[serde(default)]
    app_metadata: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct SupabaseSessionResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    user: Option<SupabaseUserPayload>,
}

#[derive(Debug, Deserialize)]
struct SupabaseErrorBody {
    #[serde(default)]
    msg: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

fn resolve_supabase_config() -> (String, String) {
    let mut url = option_env!("VITE_SUPABASE_URL")
        .unwrap_or("")
        .trim()
        .to_string();
    let mut anon = option_env!("VITE_SUPABASE_ANON_KEY")
        .unwrap_or("")
        .trim()
        .to_string();

    if let Some(win) = web_sys::window() {
        if let Ok(env_obj) = js_sys::Reflect::get(&win, &wasm_bindgen::JsValue::from_str("__PDF_STUDIO_ENV__")) {
            if env_obj.is_object() {
                if let Ok(u) = js_sys::Reflect::get(&env_obj, &wasm_bindgen::JsValue::from_str("VITE_SUPABASE_URL")) {
                    if let Some(s) = u.as_string() {
                        if !s.trim().is_empty() {
                            url = s;
                        }
                    }
                }
                if let Ok(k) = js_sys::Reflect::get(&env_obj, &wasm_bindgen::JsValue::from_str("VITE_SUPABASE_ANON_KEY")) {
                    if let Some(s) = k.as_string() {
                        if !s.trim().is_empty() {
                            anon = s;
                        }
                    }
                }
            }
        }
    }

    let clean_url = normalize_supabase_url(&url);
    (
        if clean_url.is_empty() {
            "https://placeholder.supabase.co".to_string()
        } else {
            clean_url
        },
        if anon.is_empty() {
            "public-anon-key-placeholder".to_string()
        } else {
            anon
        },
    )
}

fn current_origin() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_else(|| "http://localhost:8080".to_string())
}

fn get_access_token() -> Option<String> {
    storage_get(TOKEN_KEY)
        .and_then(|raw| serde_json::from_str::<StoredTokens>(&raw).ok())
        .map(|t| t.access_token)
        .filter(|s| !s.is_empty())
}

fn get_refresh_token() -> Option<String> {
    storage_get(TOKEN_KEY)
        .and_then(|raw| serde_json::from_str::<StoredTokens>(&raw).ok())
        .and_then(|t| t.refresh_token)
        .filter(|s| !s.is_empty())
}

fn save_tokens(access: &str, refresh: Option<&str>) {
    let tok = StoredTokens {
        access_token: access.to_string(),
        refresh_token: refresh.map(|s| s.to_string()),
    };
    if let Ok(json) = serde_json::to_string(&tok) {
        let _ = storage_set(TOKEN_KEY, &json);
    }
}

fn app_user_from_payload(u: &SupabaseUserPayload) -> Option<AppUser> {
    let email = u.email.clone()?;
    let display_name = u.user_metadata.as_ref().and_then(|m| {
        m.get("full_name")
            .and_then(|v| v.as_str())
            .or_else(|| m.get("name").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
    });
    let provider_id = u
        .app_metadata
        .as_ref()
        .and_then(|m| m.get("provider"))
        .and_then(|v| v.as_str())
        .map(|p| match p {
            "google" => "google.com".to_string(),
            "github" => "github.com".to_string(),
            other => other.to_string(),
        });
    Some(AppUser {
        uid: u.id.clone(),
        email: Some(email),
        display_name,
        email_verified: u.email_confirmed_at.is_some() || u.confirmed_at.is_some(),
        provider_id,
    })
}

fn is_supabase_configured(base_url: &str, anon_key: &str) -> bool {
    !base_url.is_empty()
        && base_url != "https://placeholder.supabase.co"
        && !anon_key.is_empty()
        && anon_key != "public-anon-key-placeholder"
}

async fn raw_supabase_json_request(
    method: &str,
    path_and_query: &str,
    body_json: Option<String>,
    extra_headers: &[(&str, &str)],
    use_user_bearer: bool,
) -> Result<(u16, String), String> {
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return Err("Cloud sync is not configured.".to_string());
    }
    if !is_online() {
        return Err("Offline — skipping cloud request.".to_string());
    }
    let Some(win) = web_sys::window() else {
        return Err("Browser window unavailable.".to_string());
    };
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    opts.set_mode(web_sys::RequestMode::Cors);

    let abort_ctrl = web_sys::AbortController::new().ok();
    let abort_timer = abort_ctrl.as_ref().and_then(|ctrl| {
        opts.set_signal(Some(&ctrl.signal()));
        let ctrl_clone = ctrl.clone();
        let cb = Closure::once_into_js(move || {
            ctrl_clone.abort();
        });
        win.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 8_000)
            .ok()
    });

    let headers = web_sys::Headers::new().map_err(|_| "Failed to allocate HTTP headers.")?;
    let _ = headers.set("apikey", &anon_key);
    let bearer = if use_user_bearer {
        get_access_token().unwrap_or_else(|| anon_key.clone())
    } else {
        anon_key.clone()
    };
    let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
    if body_json.is_some() {
        let _ = headers.set("Content-Type", "application/json");
    }
    for (k, v) in extra_headers {
        let _ = headers.set(k, v);
    }
    opts.set_headers(&headers);

    if let Some(ref b) = body_json {
        opts.set_body(&wasm_bindgen::JsValue::from_str(b));
    }

    let full_url = format!("{base_url}{path_and_query}");
    let req = web_sys::Request::new_with_str_and_init(&full_url, &opts)
        .map_err(|_| "Failed to construct request.")?;
    let fetch_res = JsFuture::from(win.fetch_with_request(&req)).await;
    if let Some(tid) = abort_timer {
        win.clear_timeout_with_handle(tid);
    }
    let resp_val = fetch_res.map_err(|_| describe_auth_error("network fetch failed"))?;
    let resp: web_sys::Response = resp_val
        .dyn_into()
        .map_err(|_| "Invalid HTTP response.".to_string())?;
    let status = resp.status();
    let text_promise = resp.text().map_err(|_| "Failed reading response body.")?;
    let text_val = JsFuture::from(text_promise)
        .await
        .map_err(|_| "Failed decoding response body.")?;
    let text = text_val.as_string().unwrap_or_default();
    Ok((status, text))
}

async fn refresh_supabase_session() -> Result<Option<AppUser>, String> {
    let Some(rt) = get_refresh_token() else {
        return Ok(None);
    };
    let body = serde_json::json!({ "refresh_token": rt }).to_string();
    let (status, text) = raw_supabase_json_request(
        "POST",
        "/auth/v1/token?grant_type=refresh_token",
        Some(body),
        &[],
        false,
    )
    .await?;
    if status == 400 || status == 401 || status == 403 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        return Err(extract_supabase_err(&text));
    }
    let session: SupabaseSessionResponse =
        serde_json::from_str(&text).map_err(|_| "Invalid refreshed session payload.".to_string())?;
    let Some(acc) = session.access_token.as_deref().filter(|s| !s.is_empty()) else {
        return Err("Missing access token in refresh response.".to_string());
    };
    let next_refresh = session.refresh_token.as_deref().unwrap_or(&rt);
    save_tokens(acc, Some(next_refresh));
    if let Some(u) = session.user.as_ref().and_then(app_user_from_payload) {
        persist_user_session(Some(&u));
        return Ok(Some(u));
    }
    Ok(storage_get(SESSION_KEY).and_then(|raw| serde_json::from_str::<AppUser>(&raw).ok()))
}

async fn supabase_json_request(
    method: &str,
    path_and_query: &str,
    body_json: Option<String>,
    extra_headers: &[(&str, &str)],
) -> Result<(u16, String), String> {
    let (status, text) = raw_supabase_json_request(
        method,
        path_and_query,
        body_json.clone(),
        extra_headers,
        true,
    )
    .await?;
    if status == 401
        && !path_and_query.starts_with("/auth/v1/")
        && get_refresh_token().is_some()
        && matches!(refresh_supabase_session().await, Ok(Some(_)))
    {
        return raw_supabase_json_request(method, path_and_query, body_json, extra_headers, true)
            .await;
    }
    Ok((status, text))
}

fn extract_supabase_err(text: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<SupabaseErrorBody>(text) {
        if let Some(m) = parsed
            .error_description
            .or(parsed.message)
            .or(parsed.msg)
        {
            return describe_auth_error(&m);
        }
    }
    describe_auth_error(text)
}

/* --------------------------------------------------------------------------
   Reactive Auth Context (Leptos 0.7)
   -------------------------------------------------------------------------- */

#[derive(Clone, Copy)]
pub struct AuthContext {
    pub user: RwSignal<Option<AppUser>>,
    pub loading: RwSignal<bool>,
}

pub fn provide_auth_context() -> AuthContext {
    adopt_url_hash_tokens_if_present();
    let has_token = get_access_token().is_some() || get_refresh_token().is_some();
    let initial_user = if has_token {
        storage_get(SESSION_KEY).and_then(|raw| serde_json::from_str::<AppUser>(&raw).ok())
    } else {
        persist_user_session(None);
        None
    };
    let user = RwSignal::new(initial_user.clone());
    // Never block UI when signed out or when a cached session is already available;
    // live token verification runs asynchronously in the background.
    let loading = RwSignal::new(has_token && initial_user.is_none());
    let ctx = AuthContext { user, loading };
    provide_context(ctx);

    if has_token {
        let (base_url, anon_key) = resolve_supabase_config();
        if is_supabase_configured(&base_url, &anon_key) && is_online() {
            wasm_bindgen_futures::spawn_local(async move {
                match fetch_current_supabase_user().await {
                    Ok(Some(app_user)) => {
                        persist_user_session(Some(&app_user));
                        user.set(Some(app_user));
                    }
                    Ok(None) => {
                        persist_user_session(None);
                        storage_remove(TOKEN_KEY);
                        user.set(None);
                    }
                    Err(_) => {
                        // Offline or transient timeout: keep optimistic cached user if present
                    }
                }
                loading.set(false);
            });
        } else {
            loading.set(false);
        }
    }

    // Periodically refresh the Supabase session in the background (every 45 min)
    // so long-lived tabs stay signed in until explicit sign-out or cleared browser storage.
    if let Some(win) = web_sys::window() {
        let cb = Closure::<dyn FnMut()>::new(move || {
            if get_refresh_token().is_some() && is_online() {
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(Some(app_user)) = refresh_supabase_session().await {
                        persist_user_session(Some(&app_user));
                        user.set(Some(app_user));
                    }
                });
            }
        });
        let _ = win.set_interval_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            45 * 60 * 1000,
        );
        cb.forget();
    }

    ctx
}

pub fn use_auth() -> AuthContext {
    expect_context::<AuthContext>()
}

fn persist_user_session(user: Option<&AppUser>) {
    match user {
        Some(u) => {
            if let Ok(json) = serde_json::to_string(u) {
                let _ = storage_set(SESSION_KEY, &json);
            }
        }
        None => storage_remove(SESSION_KEY),
    }
}

fn adopt_url_hash_tokens_if_present() {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Ok(hash) = win.location().hash() else {
        return;
    };
    let trimmed = hash.trim_start_matches('#');
    if !trimmed.contains("access_token=") {
        return;
    }
    let mut access = None;
    let mut refresh = None;
    for pair in trimmed.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "access_token" => access = Some(v.to_string()),
                "refresh_token" => refresh = Some(v.to_string()),
                _ => {}
            }
        }
    }
    if let Some(acc) = access {
        save_tokens(&acc, refresh.as_deref());
        if let Ok(hist) = win.history() {
            let pathname = win.location().pathname().unwrap_or_else(|_| "/".to_string());
            let _ = hist.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&pathname));
        }
    }
}

async fn fetch_current_supabase_user() -> Result<Option<AppUser>, String> {
    if get_access_token().is_none() {
        return refresh_supabase_session().await;
    }
    let (status, text) = raw_supabase_json_request("GET", "/auth/v1/user", None, &[], true).await?;
    if status == 401 || status == 403 {
        return refresh_supabase_session().await;
    }
    if !(200..300).contains(&status) {
        return Err(extract_supabase_err(&text));
    }
    let payload: SupabaseUserPayload =
        serde_json::from_str(&text).map_err(|_| "Invalid user profile JSON.".to_string())?;
    Ok(app_user_from_payload(&payload))
}

impl AuthContext {
    pub async fn sign_in_with_email(&self, email: &str, password: &str) -> Result<(), String> {
        let validation = validate_official_email(email);
        if !validation.valid {
            return Err(validation
                .reason
                .unwrap_or_else(|| "Invalid email domain.".to_string()));
        }
        if password.is_empty() {
            return Err("Please enter your password.".to_string());
        }
        let clean_email = email.trim().to_ascii_lowercase();
        let body = serde_json::json!({
            "email": clean_email,
            "password": password,
        })
        .to_string();

        let (status, text) = supabase_json_request(
            "POST",
            "/auth/v1/token?grant_type=password",
            Some(body),
            &[],
        )
        .await?;
        if !(200..300).contains(&status) {
            return Err(extract_supabase_err(&text));
        }
        let session: SupabaseSessionResponse =
            serde_json::from_str(&text).map_err(|_| "Invalid session payload.".to_string())?;
        if let Some(ref acc) = session.access_token {
            save_tokens(acc, session.refresh_token.as_deref());
        }
        if let Some(u) = session.user.as_ref().and_then(app_user_from_payload) {
            persist_user_session(Some(&u));
            self.user.set(Some(u));
        }
        Ok(())
    }

    pub async fn start_otp_sign_up(&self, email: &str, password: &str) -> Result<bool, String> {
        let validation = validate_official_email(email);
        if !validation.valid {
            return Err(validation
                .reason
                .unwrap_or_else(|| "Invalid email domain.".to_string()));
        }
        if password.len() < 6 {
            return Err("Password must be at least 6 characters long.".to_string());
        }
        let clean_email = email.trim().to_ascii_lowercase();
        let body = serde_json::json!({
            "email": clean_email,
            "password": password,
            "gotrue_meta_security": {},
        })
        .to_string();
        let redirect = current_origin();
        let path = format!("/auth/v1/signup?redirect_to={redirect}");
        let (status, text) = supabase_json_request("POST", &path, Some(body), &[]).await?;
        if !(200..300).contains(&status) {
            return Err(extract_supabase_err(&text));
        }
        // Check both session wrapper and direct user response
        if let Ok(session) = serde_json::from_str::<SupabaseSessionResponse>(&text) {
            if let Some(ref u) = session.user {
                if u.identities.as_ref().map(|v| v.is_empty()).unwrap_or(false) {
                    return Err(
                        "An account with this email already exists. Please sign in instead."
                            .to_string(),
                    );
                }
            }
            if let Some(ref acc) = session.access_token {
                save_tokens(acc, session.refresh_token.as_deref());
                if let Some(app_u) = session.user.as_ref().and_then(app_user_from_payload) {
                    persist_user_session(Some(&app_u));
                    self.user.set(Some(app_u));
                    return Ok(true);
                }
            }
        }
        if let Ok(direct_u) = serde_json::from_str::<SupabaseUserPayload>(&text) {
            if direct_u
                .identities
                .as_ref()
                .map(|v| v.is_empty())
                .unwrap_or(false)
            {
                return Err(
                    "An account with this email already exists. Please sign in instead."
                        .to_string(),
                );
            }
        }
        Ok(false)
    }

    pub async fn send_password_reset(&self, email: &str) -> Result<(), String> {
        let validation = validate_official_email(email);
        if !validation.valid {
            return Err(validation
                .reason
                .unwrap_or_else(|| "Invalid email domain.".to_string()));
        }
        let clean_email = email.trim().to_ascii_lowercase();
        let body = serde_json::json!({ "email": clean_email }).to_string();
        let redirect = current_origin();
        let path = format!("/auth/v1/recover?redirect_to={redirect}");
        let (status, text) = supabase_json_request("POST", &path, Some(body), &[]).await?;
        if !(200..300).contains(&status) {
            return Err(extract_supabase_err(&text));
        }
        Ok(())
    }

    pub fn sign_in_with_google(&self) -> Result<(), String> {
        let (base_url, _) = resolve_supabase_config();
        let Some(win) = web_sys::window() else {
            return Err("Browser window unavailable.".to_string());
        };
        let redirect = current_origin();
        let url = format!("{base_url}/auth/v1/authorize?provider=google&redirect_to={redirect}");
        win.location()
            .set_href(&url)
            .map_err(|_| "Failed to start Google OAuth redirect.".to_string())
    }

    pub async fn sign_out(&self) {
        set_active_cloud_uid(None);
        let _ = supabase_json_request("POST", "/auth/v1/logout", None, &[]).await;
        persist_user_session(None);
        storage_remove(TOKEN_KEY);
        self.user.set(None);
    }

    pub async fn delete_account(&self) {
        if let Some(u) = self.user.get_untracked() {
            let _ = delete_cloud_workspace(&u.uid).await;
            storage_remove(&local_backup_key(&u.uid));
            if let Some(store) = local_storage() {
                if let Ok(len) = store.length() {
                    let mut keys_to_drop = Vec::new();
                    for idx in 0..len {
                        if let Ok(Some(k)) = store.key(idx) {
                            if k.starts_with("pdf_studio_")
                                || k.starts_with("sb-")
                                || k.contains(&u.uid)
                            {
                                keys_to_drop.push(k);
                            }
                        }
                    }
                    for k in keys_to_drop {
                        let _ = store.remove_item(&k);
                    }
                }
            }
        }
        storage_remove("pdf-studio-activity-v1");
        self.sign_out().await;
    }
}

/* --------------------------------------------------------------------------
   Cloud Workspace Sync (Manifests + Gzipped Storage + BroadcastChannel)
   -------------------------------------------------------------------------- */

#[derive(Serialize, Deserialize)]
struct ManifestRow {
    owner_id: String,
    manifest: CloudManifestDoc,
    updated_ms: u64,
}

fn local_backup_key(uid: &str) -> String {
    format!("pdf_studio_cloud_backup_{uid}")
}

fn cloud_tombstones_key(uid: &str) -> String {
    format!("pdf_studio_cloud_tombstones_{uid}")
}

pub fn read_cloud_cache(uid: &str) -> Option<LatexWorkspaceState> {
    storage_get(&local_backup_key(uid)).and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn write_cloud_cache(uid: &str, state: &LatexWorkspaceState) {
    if let Ok(backup_json) = serde_json::to_string(state) {
        let _ = storage_set(&local_backup_key(uid), &backup_json);
    }
}

pub fn read_cloud_tombstones(uid: &str) -> HashMap<String, u64> {
    storage_get(&cloud_tombstones_key(uid))
        .and_then(|raw| serde_json::from_str::<HashMap<String, u64>>(&raw).ok())
        .unwrap_or_default()
}

fn write_cloud_tombstones(uid: &str, tombstones: &HashMap<String, u64>) {
    if let Ok(json) = serde_json::to_string(tombstones) {
        let _ = storage_set(&cloud_tombstones_key(uid), &json);
    }
}

struct PendingCloudSave {
    uid: String,
    email: Option<String>,
    state: LatexWorkspaceState,
    deleted_ids: HashSet<String>,
    on_status: Option<Box<dyn Fn(&'static str)>>,
}

struct CloudSyncQueue {
    in_flight: bool,
    revision: u64,
    active_uid: Option<String>,
    pending: Option<PendingCloudSave>,
    uploaded_sigs: HashMap<String, HashMap<String, (u64, usize)>>,
}

impl CloudSyncQueue {
    fn new() -> Self {
        Self {
            in_flight: false,
            revision: 0,
            active_uid: None,
            pending: None,
            uploaded_sigs: HashMap::new(),
        }
    }
}

thread_local! {
    static TAB_ID: RefCell<Option<String>> = const { RefCell::new(None) };
    static CLOUD_QUEUE: RefCell<CloudSyncQueue> = RefCell::new(CloudSyncQueue::new());
}

fn current_tab_id() -> String {
    TAB_ID.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(ref id) = *slot {
            return id.clone();
        }
        let id = next_uid("tab");
        *slot = Some(id.clone());
        id
    })
}

pub fn current_workspace_revision() -> u64 {
    CLOUD_QUEUE.with(|q| q.borrow().revision)
}

pub fn bump_workspace_revision() -> u64 {
    CLOUD_QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        q.revision = q.revision.wrapping_add(1);
        q.revision
    })
}

pub fn set_active_cloud_uid(uid: Option<String>) {
    CLOUD_QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        if q.active_uid != uid {
            q.active_uid = uid;
            q.pending = None;
            q.revision = q.revision.wrapping_add(1);
        }
    });
}

fn record_uploaded_sigs(uid: &str, state: &LatexWorkspaceState) {
    let files = collect_all_files(&state.tree);
    CLOUD_QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let map = q.uploaded_sigs.entry(uid.to_string()).or_default();
        map.clear();
        for f in files {
            map.insert(f.id, (f.updated_at, f.content.len()));
        }
    });
}

#[derive(Debug, Clone)]
pub enum CloudLoadResult {
    Found {
        workspace: LatexWorkspaceState,
        tombstones: HashMap<String, u64>,
        updated_ms: u64,
    },
    NotFound,
    Error(String),
}

fn gzip_compress_str(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(text.as_bytes()).is_ok() {
        if let Ok(bytes) = encoder.finish() {
            return bytes;
        }
    }
    text.as_bytes().to_vec()
}

fn decode_maybe_gzipped(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut decoder = GzDecoder::new(bytes);
        let mut out = String::new();
        if decoder.read_to_string(&mut out).is_ok() {
            return out;
        }
    }
    String::from_utf8_lossy(bytes).to_string()
}

async fn upload_storage_file(uid: &str, file_id: &str, content: &str) -> Result<(), String> {
    let (base_url, anon_key) = resolve_supabase_config();
    let Some(win) = web_sys::window() else {
        return Err("Window unavailable".into());
    };
    let compressed = gzip_compress_str(content);
    let u8_arr = js_sys::Uint8Array::from(compressed.as_slice());

    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    opts.set_mode(web_sys::RequestMode::Cors);
    let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
    let _ = headers.set("apikey", &anon_key);
    let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
    let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
    let _ = headers.set("Content-Type", "application/gzip");
    let _ = headers.set("x-upsert", "true");
    opts.set_headers(&headers);
    opts.set_body(&u8_arr.into());

    let url = format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{file_id}");
    let req =
        web_sys::Request::new_with_str_and_init(&url, &opts).map_err(|_| "Request init failed")?;
    let resp_val = JsFuture::from(win.fetch_with_request(&req))
        .await
        .map_err(|_| "Storage upload network error")?;
    let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid response")?;
    if !resp.ok() {
        return Err(format!("Could not save workspace file (HTTP {}).", resp.status()));
    }
    Ok(())
}

async fn download_storage_file(uid: &str, file_id: &str) -> Option<String> {
    let (base_url, anon_key) = resolve_supabase_config();
    let win = web_sys::window()?;
    let opts = web_sys::RequestInit::new();
    opts.set_method("GET");
    opts.set_mode(web_sys::RequestMode::Cors);
    let headers = web_sys::Headers::new().ok()?;
    let _ = headers.set("apikey", &anon_key);
    let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
    let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
    opts.set_headers(&headers);

    let url = format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{file_id}");
    let req = web_sys::Request::new_with_str_and_init(&url, &opts).ok()?;
    let resp_val = JsFuture::from(win.fetch_with_request(&req)).await.ok()?;
    let resp: web_sys::Response = resp_val.dyn_into().ok()?;
    if resp.ok() {
        let buf_promise = resp.array_buffer().ok()?;
        let buf_val = JsFuture::from(buf_promise).await.ok()?;
        let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
        return Some(decode_maybe_gzipped(&bytes));
    }

    // Legacy fallback: `workspace_files` table
    let query = format!(
        "/rest/v1/workspace_files?owner_id=eq.{uid}&file_id=eq.{file_id}&select=content&limit=1"
    );
    if let Ok((200..=299, text)) = supabase_json_request("GET", &query, None, &[]).await {
        #[derive(Deserialize)]
        struct LegacyRow {
            content: String,
        }
        if let Ok(rows) = serde_json::from_str::<Vec<LegacyRow>>(&text) {
            if let Some(first) = rows.into_iter().next() {
                let _ = upload_storage_file(uid, file_id, &first.content).await;
                return Some(first.content);
            }
        }
    }
    None
}

async fn fetch_manifest_row(uid: &str) -> Result<Option<ManifestRow>, String> {
    let query = format!(
        "/rest/v1/workspace_manifests?owner_id=eq.{uid}&select=owner_id,manifest,updated_ms&limit=1"
    );
    let (status, text) = supabase_json_request("GET", &query, None, &[]).await?;
    if !(200..300).contains(&status) {
        return Err(extract_supabase_err(&text));
    }
    let rows: Vec<ManifestRow> =
        serde_json::from_str(&text).map_err(|_| "Invalid workspace manifest response.".to_string())?;
    Ok(rows.into_iter().next())
}

pub async fn fetch_cloud_manifest_meta(uid: &str) -> Option<(u64, usize, usize)> {
    let row = fetch_manifest_row(uid).await.ok().flatten()?;
    let updated = if row.updated_ms > 0 {
        row.updated_ms
    } else {
        row.manifest.updated_at
    };
    Some((updated, row.manifest.file_count, row.manifest.project_count))
}

async fn delete_storage_objects(uid: &str, deleted_ids: &HashSet<String>) {
    if deleted_ids.is_empty() {
        return;
    }
    let prefixes: Vec<String> = deleted_ids
        .iter()
        .filter(|id| !id.starts_with("proj_") && !id.starts_with("dir_"))
        .map(|id| format!("workspaces/{uid}/{id}"))
        .collect();
    if prefixes.is_empty() {
        return;
    }
    let body = serde_json::json!({ "prefixes": prefixes }).to_string();
    let path = format!("/storage/v1/object/{BUCKET}");
    let _ = supabase_json_request("DELETE", &path, Some(body), &[]).await;
}

pub async fn load_cloud_workspace_strict(uid: &str) -> CloudLoadResult {
    match fetch_manifest_row(uid).await {
        Ok(Some(row)) if row.manifest.schema_version == 2 => {
            let mut file_ids = Vec::new();
            for node in &row.manifest.tree {
                match node {
                    ManifestRootNode::Project(p) => {
                        file_ids.extend(p.files.iter().map(|f| f.id.clone()));
                    }
                    ManifestRootNode::Folder(f) => {
                        for p in &f.projects {
                            file_ids.extend(p.files.iter().map(|f| f.id.clone()));
                        }
                    }
                }
            }
            let cached_files: HashMap<String, String> = read_cloud_cache(uid)
                .map(|ws| {
                    collect_all_files(&ws.tree)
                        .into_iter()
                        .map(|f| (f.id, f.content))
                        .collect()
                })
                .unwrap_or_default();

            let mut contents = HashMap::new();
            for fid in file_ids {
                if let Some(c) = download_storage_file(uid, &fid).await {
                    contents.insert(fid, c);
                } else if let Some(cached) = cached_files.get(&fid) {
                    contents.insert(fid, cached.clone());
                }
            }
            let tree = rebuild_tree_from_manifest(&row.manifest.tree, &contents);
            let active_file_id = row
                .manifest
                .active_file_id
                .filter(|id| find_file_location(&tree, id).is_some())
                .or_else(|| first_file_id(&tree));
            let ws = LatexWorkspaceState {
                tree,
                active_file_id,
            };
            record_uploaded_sigs(uid, &ws);
            write_cloud_cache(uid, &ws);
            write_cloud_tombstones(uid, &row.manifest.tombstones);
            let updated_ms = row.updated_ms.max(row.manifest.updated_at);
            CloudLoadResult::Found {
                workspace: ws,
                tombstones: row.manifest.tombstones,
                updated_ms,
            }
        }
        Ok(_) => CloudLoadResult::NotFound,
        Err(err) => CloudLoadResult::Error(err),
    }
}

pub async fn load_cloud_workspace(
    uid: &str,
) -> Option<(LatexWorkspaceState, HashMap<String, u64>)> {
    match load_cloud_workspace_strict(uid).await {
        CloudLoadResult::Found {
            workspace,
            tombstones,
            ..
        } => Some((workspace, tombstones)),
        CloudLoadResult::NotFound => None,
        CloudLoadResult::Error(_) => {
            read_cloud_cache(uid).map(|ws| (ws, read_cloud_tombstones(uid)))
        }
    }
}

pub async fn provision_cloud_workspace(
    uid: &str,
    email: Option<&str>,
    seed_state: Option<&LatexWorkspaceState>,
) -> Result<(), String> {
    if let Some(existing) = fetch_manifest_row(uid).await? {
        if existing.manifest.schema_version == 2 {
            return Ok(());
        }
    }
    let empty_ws = LatexWorkspaceState {
        tree: Vec::new(),
        active_file_id: None,
    };
    let seed = seed_state.unwrap_or(&empty_ws);
    save_cloud_workspace(uid, seed, email, &HashSet::new()).await
}

/* --------------------------------------------------------------------------
   Isolated Cloud Notebook / Whiteboard Sync (gzipped JSON in workspace-files)
   -------------------------------------------------------------------------- */

const CLOUD_NOTEBOOK_FILE_ID: &str = "whiteboard_notebook_v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudNotebookPayload {
    notebook: pdf_studio_core::whiteboard::NotebookWorkspace,
    #[serde(default)]
    tombstones: HashMap<String, u64>,
}

pub async fn load_cloud_notebook(
    uid: &str,
) -> Option<(pdf_studio_core::whiteboard::NotebookWorkspace, HashMap<String, u64>)> {
    if !is_online() || get_access_token().is_none() {
        return None;
    }
    let raw = download_storage_file(uid, CLOUD_NOTEBOOK_FILE_ID).await?;
    let payload = serde_json::from_str::<CloudNotebookPayload>(&raw).ok()?;
    Some((payload.notebook, payload.tombstones))
}

pub fn enqueue_cloud_notebook_save(
    uid: String,
    notebook: pdf_studio_core::whiteboard::NotebookWorkspace,
    tombstones: HashMap<String, u64>,
) {
    if !is_online() || get_access_token().is_none() {
        return;
    }
    // One writer per account. While an upload runs, keep only the latest full snapshot.
    thread_local! {
        static PENDING: std::cell::RefCell<HashMap<String, Option<CloudNotebookPayload>>> =
            std::cell::RefCell::new(HashMap::new());
    }
    let running = PENDING.with(|queue| {
        queue.borrow_mut().insert(uid.clone(), Some(CloudNotebookPayload {
            notebook,
            tombstones,
        })).is_some()
    });
    if running {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        while let Some(payload) = PENDING.with(|queue| {
            let mut pending = queue.borrow_mut();
            let next = pending.get_mut(&uid).and_then(Option::take);
            if next.is_none() {
                pending.remove(&uid);
            }
            next
        }) {
            if !is_online() || get_access_token().is_none() {
                PENDING.with(|queue| { queue.borrow_mut().remove(&uid); });
                break;
            }
            let to_upload = if let Some((remote_nb, remote_tombs)) = load_cloud_notebook(&uid).await {
                let mut merged_tombs = payload.tombstones;
                for (k, v) in remote_tombs {
                    merged_tombs
                        .entry(k)
                        .and_modify(|e| {
                            if v > *e {
                                *e = v;
                            }
                        })
                        .or_insert(v);
                }
                let merged_nb = pdf_studio_core::whiteboard::merge_notebooks(
                    &payload.notebook,
                    &remote_nb,
                    &merged_tombs,
                );
                CloudNotebookPayload {
                    notebook: merged_nb,
                    tombstones: merged_tombs,
                }
            } else {
                payload
            };
            if let Ok(json) = serde_json::to_string(&to_upload) {
                let _ = upload_storage_file(&uid, CLOUD_NOTEBOOK_FILE_ID, &json).await;
            }
        }
    });
}

pub fn enqueue_cloud_save<F>(
    uid: String,
    email: Option<String>,
    state: LatexWorkspaceState,
    newly_deleted_ids: HashSet<String>,
    on_status: F,
) where
    F: Fn(&'static str) + 'static,
{
    let now = now_ms();
    write_cloud_cache(&uid, &state);
    if !newly_deleted_ids.is_empty() {
        let mut cached_ts = read_cloud_tombstones(&uid);
        for del_id in &newly_deleted_ids {
            cached_ts.insert(del_id.clone(), now);
        }
        let pruned = prune_tombstones(&cached_ts, now);
        write_cloud_tombstones(&uid, &pruned);
    }

    on_status("syncing");

    let should_spawn = CLOUD_QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        q.active_uid = Some(uid.clone());
        q.revision = q.revision.wrapping_add(1);
        match q.pending.as_mut() {
            Some(existing) if existing.uid == uid => {
                existing.email = email;
                existing.state = state;
                existing.deleted_ids.extend(newly_deleted_ids);
                existing.on_status = Some(Box::new(on_status));
            }
            _ => {
                q.pending = Some(PendingCloudSave {
                    uid,
                    email,
                    state,
                    deleted_ids: newly_deleted_ids,
                    on_status: Some(Box::new(on_status)),
                });
            }
        }
        if q.in_flight {
            false
        } else {
            q.in_flight = true;
            true
        }
    });

    if !should_spawn {
        return;
    }

    wasm_bindgen_futures::spawn_local(async move {
        loop {
            let next_job = CLOUD_QUEUE.with(|q| {
                let mut q = q.borrow_mut();
                match q.pending.take() {
                    Some(job) => {
                        if q.active_uid.as_deref() == Some(job.uid.as_str()) {
                            Some(job)
                        } else {
                            q.in_flight = false;
                            None
                        }
                    }
                    None => {
                        q.in_flight = false;
                        None
                    }
                }
            });

            let Some(job) = next_job else {
                break;
            };

            let result = save_cloud_workspace(
                &job.uid,
                &job.state,
                job.email.as_deref(),
                &job.deleted_ids,
            )
            .await;

            let (still_active, has_more) = CLOUD_QUEUE.with(|q| {
                let q = q.borrow();
                (
                    q.active_uid.as_deref() == Some(job.uid.as_str()),
                    q.pending.is_some(),
                )
            });

            if !still_active {
                CLOUD_QUEUE.with(|q| {
                    let mut q = q.borrow_mut();
                    q.in_flight = false;
                });
                break;
            }

            if !has_more {
                if let Some(cb) = job.on_status {
                    cb(if result.is_ok() { "synced" } else { "error" });
                }
            }
        }
    });
}

pub async fn save_cloud_workspace(
    uid: &str,
    state: &LatexWorkspaceState,
    email: Option<&str>,
    newly_deleted_ids: &HashSet<String>,
) -> Result<(), String> {
    let now = now_ms();
    write_cloud_cache(uid, state);

    let files = collect_all_files(&state.tree);
    let total_chars: usize = files.iter().map(|f| f.content.len()).sum();
    if total_chars > USER_QUOTA_CHARS {
        let mb = (total_chars as f64) / (1024.0 * 1024.0);
        return Err(format!(
            "Cloud workspace is over the per-user limit (~10 MB of LaTeX text; this workspace is {mb:.1} MB). Delete or shorten some files — everything is still saved locally."
        ));
    }

    let mut tombstones = fetch_manifest_row(uid)
        .await
        .ok()
        .flatten()
        .map(|r| r.manifest.tombstones)
        .unwrap_or_default();
    for (id, ts) in read_cloud_tombstones(uid) {
        tombstones
            .entry(id)
            .and_modify(|existing| {
                if ts > *existing {
                    *existing = ts;
                }
            })
            .or_insert(ts);
    }
    for del_id in newly_deleted_ids {
        tombstones.insert(del_id.clone(), now);
    }
    let pruned_tombstones = prune_tombstones(&tombstones, now);
    write_cloud_tombstones(uid, &pruned_tombstones);

    let prev_sigs: HashMap<String, (u64, usize)> = CLOUD_QUEUE.with(|q| {
        q.borrow()
            .uploaded_sigs
            .get(uid)
            .cloned()
            .unwrap_or_default()
    });

    let mut oversized = Vec::new();
    let mut next_sigs: HashMap<String, (u64, usize)> = HashMap::new();
    for f in &files {
        if f.content.len() > MAX_FILE_CHARS {
            oversized.push(f.name.clone());
            continue;
        }
        let sig = (f.updated_at, f.content.len());
        if prev_sigs.get(&f.id) != Some(&sig) {
            upload_storage_file(uid, &f.id, &f.content).await?;
        }
        next_sigs.insert(f.id.clone(), sig);
    }

    CLOUD_QUEUE.with(|q| {
        q.borrow_mut()
            .uploaded_sigs
            .insert(uid.to_string(), next_sigs);
    });

    delete_storage_objects(uid, newly_deleted_ids).await;

    let (project_count, file_count) = count_tree_stats(&state.tree);
    let manifest = CloudManifestDoc {
        owner_id: uid.to_string(),
        email: email.map(|s| s.to_string()),
        schema_version: 2,
        tree: strip_file_contents(&state.tree),
        active_file_id: state.active_file_id.clone(),
        tombstones: pruned_tombstones.clone(),
        project_count,
        file_count,
        updated_at: now,
    };
    let row = ManifestRow {
        owner_id: uid.to_string(),
        manifest,
        updated_ms: now,
    };
    let body = serde_json::to_string(&row).map_err(|_| "Manifest serialization failed.")?;
    let (status, text) = supabase_json_request(
        "POST",
        "/rest/v1/workspace_manifests?on_conflict=owner_id",
        Some(body),
        &[("Prefer", "resolution=merge-duplicates,return=minimal")],
    )
    .await?;
    if !(200..300).contains(&status) {
        return Err(extract_supabase_err(&text));
    }

    broadcast_workspace_change(uid, state, &pruned_tombstones, now);

    if !oversized.is_empty() {
        return Err(format!(
            "Not saved to cloud (too large, over ~800k characters): {}. Split or shorten these files — they are safe locally.",
            oversized.join(", ")
        ));
    }
    Ok(())
}

pub async fn delete_cloud_workspace(uid: &str) -> Result<(), String> {
    storage_remove(&local_backup_key(uid));
    storage_remove(&cloud_tombstones_key(uid));
    CLOUD_QUEUE.with(|q| {
        q.borrow_mut().uploaded_sigs.remove(uid);
    });
    let query = format!("/rest/v1/workspace_manifests?owner_id=eq.{uid}");
    let _ = supabase_json_request("DELETE", &query, None, &[]).await;
    let legacy_q = format!("/rest/v1/workspace_files?owner_id=eq.{uid}");
    let _ = supabase_json_request("DELETE", &legacy_q, None, &[]).await;
    Ok(())
}

/* --------------------------------------------------------------------------
   Multi-tab BroadcastChannel & Activity Cloud Sync
   -------------------------------------------------------------------------- */

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BroadcastPayload {
    #[serde(rename = "type")]
    msg_type: String,
    user_id: String,
    #[serde(default)]
    tab_id: String,
    state: LatexWorkspaceState,
    #[serde(default)]
    tombstones: HashMap<String, u64>,
    updated_ms: u64,
}

pub fn broadcast_workspace_change(
    uid: &str,
    state: &LatexWorkspaceState,
    tombstones: &HashMap<String, u64>,
    updated_ms: u64,
) {
    let Ok(channel) = web_sys::BroadcastChannel::new(BROADCAST_NAME) else {
        return;
    };
    let payload = BroadcastPayload {
        msg_type: "WORKSPACE_UPDATE".to_string(),
        user_id: uid.to_string(),
        tab_id: current_tab_id(),
        state: state.clone(),
        tombstones: tombstones.clone(),
        updated_ms,
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = channel.post_message(&wasm_bindgen::JsValue::from_str(&json));
    }
    channel.close();
}

pub fn install_broadcast_listener<F>(mut on_remote: F)
where
    F: FnMut(String, LatexWorkspaceState, HashMap<String, u64>, u64) + 'static,
{
    let Ok(channel) = web_sys::BroadcastChannel::new(BROADCAST_NAME) else {
        return;
    };
    let my_tab_id = current_tab_id();
    let cb = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
        if let Some(raw) = ev.data().as_string() {
            if let Ok(msg) = serde_json::from_str::<BroadcastPayload>(&raw) {
                if msg.msg_type == "WORKSPACE_UPDATE"
                    && (msg.tab_id.is_empty() || msg.tab_id != my_tab_id)
                {
                    on_remote(msg.user_id, msg.state, msg.tombstones, msg.updated_ms);
                }
            }
        }
    });
    channel.set_onmessage(Some(cb.as_ref().unchecked_ref()));
    cb.forget();
    // Intentionally leak channel handle for app lifetime so cross-tab sync stays active
    std::mem::forget(channel);
}

pub fn record_and_sync_activity(entry: ActivityEntry, current_uid: Option<String>) {
    let schedule = move || {
        record_local_activity(entry.clone());
        let Some(uid) = current_uid else {
            return;
        };
        if !is_online() || get_access_token().is_none() {
            return;
        }
        let (base_url, anon_key) = resolve_supabase_config();
        if !is_supabase_configured(&base_url, &anon_key) {
            return;
        }
        wasm_bindgen_futures::spawn_local(async move {
            let row = serde_json::json!([{
                "id": entry.id,
                "owner_id": uid,
                "created_ms": entry.timestamp,
                "payload": entry,
            }])
            .to_string();
            let _ = supabase_json_request(
                "POST",
                "/rest/v1/activity_events?on_conflict=id",
                Some(row),
                &[("Prefer", "resolution=merge-duplicates,return=minimal")],
            )
            .await;
        });
    };

    if let Some(win) = web_sys::window() {
        let cb = Closure::once_into_js(schedule);
        if win
            .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 0)
            .is_err()
        {
            // Fallback if timer scheduling fails
        }
    } else {
        schedule();
    }
}
