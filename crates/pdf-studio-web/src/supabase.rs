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

fn resolve_r2_worker_url() -> Option<String> {
    let mut url = option_env!("VITE_R2_WORKER_URL")
        .unwrap_or("")
        .trim()
        .to_string();

    if let Some(win) = web_sys::window() {
        if let Ok(env_obj) = js_sys::Reflect::get(
            &win,
            &wasm_bindgen::JsValue::from_str("__PDF_STUDIO_ENV__"),
        ) {
            if env_obj.is_object() {
                if let Ok(u) = js_sys::Reflect::get(
                    &env_obj,
                    &wasm_bindgen::JsValue::from_str("VITE_R2_WORKER_URL"),
                ) {
                    if let Some(s) = u.as_string() {
                        if !s.trim().is_empty() {
                            url = s;
                        }
                    }
                }
            }
        }
    }

    let clean = url.trim().trim_end_matches('/').to_string();
    if clean.starts_with("https://") || clean.starts_with("http://") {
        Some(clean)
    } else {
        None
    }
}

fn resolve_wb_storage_target(base_url: &str, uid: &str, path: &str) -> (String, bool) {
    if path.starts_with("wb_v2/") {
        if let Some(worker_url) = resolve_r2_worker_url() {
            return (format!("{worker_url}/workspaces/{uid}/{path}"), true);
        }
    }
    (
        format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{path}"),
        false,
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
                        reconnect_whiteboard_realtime();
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

fn gzip_compress_fast(content: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    if encoder.write_all(content.as_bytes()).is_ok() {
        if let Ok(bytes) = encoder.finish() {
            return bytes;
        }
    }
    content.as_bytes().to_vec()
}

/// Runs `window.fetch(req)` with an `AbortController` timeout so a stalled upload or
/// download can never lock a single-flight sync queue on "Syncing…" forever.
async fn fetch_with_timeout(
    win: &web_sys::Window,
    url: &str,
    opts: &web_sys::RequestInit,
    timeout_ms: i32,
) -> Result<web_sys::Response, String> {
    let mut timeout_handle: Option<i32> = None;
    let mut abort_closure: Option<wasm_bindgen::closure::Closure<dyn FnMut()>> = None;

    if let Ok(ctor_val) = js_sys::Reflect::get(win.as_ref(), &wasm_bindgen::JsValue::from_str("AbortController")) {
        if let Ok(ctor) = ctor_val.dyn_into::<js_sys::Function>() {
            if let Ok(controller) = js_sys::Reflect::construct(&ctor, &js_sys::Array::new()) {
                if let Ok(signal) = js_sys::Reflect::get(&controller, &wasm_bindgen::JsValue::from_str("signal")) {
                    let _ = js_sys::Reflect::set(
                        opts.as_ref(),
                        &wasm_bindgen::JsValue::from_str("signal"),
                        &signal,
                    );
                    let ctrl_for_abort = controller.clone();
                    let cb = wasm_bindgen::closure::Closure::once(move || {
                        if let Ok(abort_fn_val) = js_sys::Reflect::get(
                            &ctrl_for_abort,
                            &wasm_bindgen::JsValue::from_str("abort"),
                        ) {
                            if let Ok(abort_fn) = abort_fn_val.dyn_into::<js_sys::Function>() {
                                let _ = abort_fn.call0(&ctrl_for_abort);
                            }
                        }
                    });
                    if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                        cb.as_ref().unchecked_ref(),
                        timeout_ms,
                    ) {
                        timeout_handle = Some(id);
                        abort_closure = Some(cb);
                    }
                }
            }
        }
    }

    let req = web_sys::Request::new_with_str_and_init(url, opts)
        .map_err(|_| "Request init failed".to_string());
    let result = match req {
        Ok(req) => match JsFuture::from(win.fetch_with_request(&req)).await {
            Ok(resp_val) => resp_val
                .dyn_into::<web_sys::Response>()
                .map_err(|_| "Invalid response".to_string()),
            Err(_) => Err("Network timeout or connection error".to_string()),
        },
        Err(e) => Err(e),
    };

    if let Some(id) = timeout_handle {
        win.clear_timeout_with_handle(id);
    }
    drop(abort_closure);
    result
}

async fn upload_storage_file_with_etag(
    uid: &str,
    file_id: &str,
    content: &str,
    fast_compress: bool,
    keepalive: bool,
) -> Result<Option<String>, String> {
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return Err("Cloud sync is not configured.".into());
    }
    if !is_online() {
        return Err("Offline — waiting for connection.".into());
    }
    if get_access_token().is_none() && get_refresh_token().is_some() {
        let _ = refresh_supabase_session().await;
    }
    let Some(win) = web_sys::window() else {
        return Err("Window unavailable".into());
    };
    let compressed = if fast_compress {
        gzip_compress_fast(content)
    } else {
        gzip_compress_str(content)
    };
    let url = format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{file_id}");

    for attempt in 0..2 {
        let u8_arr = js_sys::Uint8Array::from(compressed.as_slice());
        let opts = web_sys::RequestInit::new();
        opts.set_method("POST");
        opts.set_mode(web_sys::RequestMode::Cors);
        if keepalive && compressed.len() <= 60_000 {
            let _ = js_sys::Reflect::set(
                opts.as_ref(),
                &wasm_bindgen::JsValue::from_str("keepalive"),
                &wasm_bindgen::JsValue::TRUE,
            );
        }
        let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
        let _ = headers.set("apikey", &anon_key);
        let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
        let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
        let _ = headers.set("Content-Type", "application/gzip");
        let _ = headers.set("x-upsert", "true");
        let _ = headers.set("cache-control", "0");
        opts.set_headers(&headers);
        opts.set_body(&u8_arr.into());

        let resp = fetch_with_timeout(&win, &url, &opts, 45_000)
            .await
            .map_err(|_| "Storage upload timed out or failed".to_string())?;
        let status = resp.status();
        if resp.ok() {
            let etag = resp.headers().get("etag").ok().flatten();
            return Ok(etag);
        }
        if attempt == 0
            && (status == 401 || status == 403 || status == 400)
            && get_refresh_token().is_some()
        {
            let refreshed = matches!(refresh_supabase_session().await, Ok(Some(_)));
            let token_changed = get_access_token().as_deref() != Some(bearer.as_str());
            if refreshed || token_changed {
                continue;
            }
        }
        return Err(format!("Could not save workspace file (HTTP {status})."));
    }
    Err("Could not save workspace file.".into())
}

async fn upload_storage_file(uid: &str, file_id: &str, content: &str) -> Result<(), String> {
    upload_storage_file_with_etag(uid, file_id, content, false, false)
        .await
        .map(|_| ())
}

async fn download_storage_file(uid: &str, file_id: &str) -> Option<String> {
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) || !is_online() {
        return None;
    }
    if get_access_token().is_none() && get_refresh_token().is_some() {
        let _ = refresh_supabase_session().await;
    }
    let win = web_sys::window()?;
    let url = format!(
        "{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{file_id}?t={}",
        now_ms()
    );

    for attempt in 0..2 {
        let opts = web_sys::RequestInit::new();
        opts.set_method("GET");
        opts.set_mode(web_sys::RequestMode::Cors);
        let _ = js_sys::Reflect::set(
            opts.as_ref(),
            &wasm_bindgen::JsValue::from_str("cache"),
            &wasm_bindgen::JsValue::from_str("no-store"),
        );
        let headers = web_sys::Headers::new().ok()?;
        let _ = headers.set("apikey", &anon_key);
        let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
        let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
        opts.set_headers(&headers);

        let req = web_sys::Request::new_with_str_and_init(&url, &opts).ok()?;
        let resp_val = JsFuture::from(win.fetch_with_request(&req)).await.ok()?;
        let resp: web_sys::Response = resp_val.dyn_into().ok()?;
        let status = resp.status();
        if resp.ok() {
            let buf_promise = resp.array_buffer().ok()?;
            let buf_val = JsFuture::from(buf_promise).await.ok()?;
            let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
            return Some(decode_maybe_gzipped(&bytes));
        }
        if attempt == 0
            && (status == 401 || status == 403 || status == 400)
            && get_refresh_token().is_some()
        {
            let refreshed = matches!(refresh_supabase_session().await, Ok(Some(_)));
            let token_changed = get_access_token().as_deref() != Some(bearer.as_str());
            if refreshed || token_changed {
                continue;
            }
        }
        break;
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

pub enum CloudNotebookFetch {
    Updated {
        notebook: pdf_studio_core::whiteboard::NotebookWorkspace,
        tombstones: HashMap<String, u64>,
        etag: Option<String>,
    },
    NotModified,
    NotFound,
    Error(String),
}

#[derive(Clone)]
pub struct CloudNotebookSaveOutcome {
    pub merged_remote: Option<(
        pdf_studio_core::whiteboard::NotebookWorkspace,
        HashMap<String, u64>,
    )>,
    pub etag: Option<String>,
}

thread_local! {
    static LAST_NOTEBOOK_ETAG: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    static SYNC_PUSH_ACTIVE: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static CLIENT_SESSION_ID: RefCell<Option<String>> = const { RefCell::new(None) };
    static WHITEBOARD_RT_STATE: RefCell<Option<(String, wasm_bindgen::JsValue, Option<i32>)>> =
        RefCell::new(None);
    static RT_LAST_INCOMING_MS: RefCell<u64> = RefCell::new(0);
    static UPLOADED_WB_ASSETS: RefCell<HashMap<String, HashSet<String>>> =
        RefCell::new(HashMap::new());
    static NOTEBOOK_SYNC_SIG: RefCell<Option<RwSignal<NotebookSyncSnapshot>>> = RefCell::new(None);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotebookSyncState {
    Idle,
    Syncing,
    Synced,
    Error,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotebookSyncSnapshot {
    pub state: NotebookSyncState,
    pub last_synced_ms: u64,
    pub detail: Option<String>,
}

impl Default for NotebookSyncSnapshot {
    fn default() -> Self {
        Self {
            state: NotebookSyncState::Idle,
            last_synced_ms: 0,
            detail: None,
        }
    }
}

/// Shared reactive signal tracking real-time Whiteboard/Notebook cloud sync state
/// so `UserProfile` reflects live syncing / synced / error / offline status from any screen.
pub fn use_notebook_sync_status() -> RwSignal<NotebookSyncSnapshot> {
    if let Some(sig) = NOTEBOOK_SYNC_SIG.with(|slot| *slot.borrow()) {
        return sig;
    }
    let sig = RwSignal::new(NotebookSyncSnapshot::default());
    NOTEBOOK_SYNC_SIG.with(|slot| *slot.borrow_mut() = Some(sig));
    sig
}

pub fn set_notebook_sync_status(state: NotebookSyncState, detail: Option<String>) {
    let sig = use_notebook_sync_status();
    let prev_synced = sig.try_get_untracked().map(|s| s.last_synced_ms).unwrap_or(0);
    let last_synced_ms = if state == NotebookSyncState::Synced {
        let now = now_ms();
        if now > 0 { now } else { prev_synced }
    } else {
        prev_synced
    };
    let _ = sig.try_set(NotebookSyncSnapshot {
        state,
        last_synced_ms,
        detail,
    });
}

pub fn format_sync_ago(ts_ms: u64, now_ms: u64) -> String {
    if ts_ms == 0 || now_ms < ts_ms {
        return "just now".to_string();
    }
    let secs = (now_ms - ts_ms) / 1000;
    if secs < 5 {
        "just now".to_string()
    } else if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h ago", secs / 3600)
    }
}

fn get_client_session_id() -> String {
    CLIENT_SESSION_ID.with(|slot| {
        if let Some(id) = slot.borrow().as_ref() {
            return id.clone();
        }
        let r1 = (js_sys::Math::random() * (u32::MAX as f64)) as u32;
        let r2 = (js_sys::Math::random() * (u32::MAX as f64)) as u32;
        let id = format!("{:x}{:08x}{:08x}", now_ms(), r1, r2);
        *slot.borrow_mut() = Some(id.clone());
        id
    })
}

pub fn get_last_notebook_etag(uid: &str) -> Option<String> {
    // Session-scoped persistence: survives a tab reload without forcing a full
    // re-download, but never leaks across browser sessions.
    if let Some(win) = web_sys::window() {
        if let Some(stored) = win
            .session_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item(&format!("pdf-studio-wb-etag:{uid}")).ok().flatten())
        {
            if !stored.is_empty() {
                return Some(stored);
            }
        }
    }
    LAST_NOTEBOOK_ETAG.with(|m| m.borrow().get(uid).cloned())
}

pub fn set_last_notebook_etag(uid: &str, etag: String) {
    LAST_NOTEBOOK_ETAG.with(|m| {
        m.borrow_mut().insert(uid.to_owned(), etag.clone());
    });
    if let Some(win) = web_sys::window() {
        if let Ok(Some(s)) = win.session_storage() {
            let _ = s.set_item(&format!("pdf-studio-wb-etag:{uid}"), &etag);
        }
    }
}

pub fn is_cloud_push_active(uid: &str) -> bool {
    SYNC_PUSH_ACTIVE.with(|s| s.borrow().contains(uid))
}

fn detect_wb_mime(asset_id: &str, header_ct: Option<&str>, bytes: &[u8]) -> String {
    if bytes.starts_with(b"%PDF-") || asset_id.starts_with("pdf_") {
        return "application/pdf".to_string();
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return "image/png".to_string();
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg".to_string();
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp".to_string();
    }
    if bytes.starts_with(b"GIF8") {
        return "image/gif".to_string();
    }
    if let Some(ct) = header_ct
        .map(|s| s.split(';').next().unwrap_or("").trim())
        .filter(|s| !s.is_empty() && *s != "application/octet-stream")
    {
        return ct.to_string();
    }
    "image/png".to_string()
}

fn ensure_uploaded_wb_assets_loaded(uid: &str) {
    if uid.is_empty() {
        return;
    }
    let needs_load = UPLOADED_WB_ASSETS.with(|m| !m.borrow().contains_key(uid));
    if needs_load {
        let persisted = crate::storage::load_known_cloud_wb_assets(uid);
        UPLOADED_WB_ASSETS.with(|m| {
            m.borrow_mut().entry(uid.to_string()).or_insert(persisted);
        });
    }
}

fn record_uploaded_wb_asset(uid: &str, asset_id: &str) {
    if uid.is_empty() || asset_id.is_empty() {
        return;
    }
    ensure_uploaded_wb_assets_loaded(uid);
    UPLOADED_WB_ASSETS.with(|m| {
        let mut map = m.borrow_mut();
        let set = map.entry(uid.to_string()).or_default();
        if set.insert(asset_id.to_string()) {
            crate::storage::save_known_cloud_wb_assets(uid, set);
        }
    });
}

async fn wb_asset_exists_in_cloud(
    win: &web_sys::Window,
    base_url: &str,
    anon_key: &str,
    uid: &str,
    asset_id: &str,
) -> bool {
    let Ok(path) = chunks::asset_path(asset_id) else {return false};
    let (url, is_r2) = resolve_wb_storage_target(base_url, uid, &path);
    let opts = web_sys::RequestInit::new();
    opts.set_method("HEAD");
    opts.set_mode(web_sys::RequestMode::Cors);
    let Ok(headers) = web_sys::Headers::new() else {
        return false;
    };
    if !is_r2 {
        let _ = headers.set("apikey", anon_key);
    }
    let bearer = get_access_token().unwrap_or_else(|| anon_key.to_string());
    let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
    opts.set_headers(&headers);
    matches!(fetch_with_timeout(win, &url, &opts, 5_000).await, Ok(resp) if resp.ok())
}

pub async fn upload_wb_asset_bytes(
    uid: &str,
    asset_id: &str,
    mime: &str,
    bytes: &[u8],
) -> Result<(), String> {
    if uid.is_empty() || asset_id.is_empty() || bytes.is_empty() {
        return Ok(());
    }
    ensure_uploaded_wb_assets_loaded(uid);
    let already_uploaded = UPLOADED_WB_ASSETS.with(|m| {
        m.borrow()
            .get(uid)
            .map_or(false, |set| set.contains(asset_id))
    });
    if already_uploaded {
        return Ok(());
    }
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return Err("Cloud sync is not configured.".into());
    }
    if !is_online() {
        return Err("Offline — waiting for connection.".into());
    }
    if get_access_token().is_none() && get_refresh_token().is_some() {
        let _ = refresh_supabase_session().await;
    }
    if get_access_token().is_none() {
        return Err("Not signed in.".into());
    }
    let Some(win) = web_sys::window() else {
        return Err("Window unavailable".into());
    };
    // Content-addressed deduplication check: if this exact lossless binary blob already exists
    // in cloud storage (e.g. from another device or duplicate import), skip uploading entirely.
    if wb_asset_exists_in_cloud(&win, &base_url, &anon_key, uid, asset_id).await {
        record_uploaded_wb_asset(uid, asset_id);
        return Ok(());
    }
    let clean_mime = mime.split(';').next().unwrap_or("").trim();
    let initial_ct = if clean_mime.is_empty() {
        "application/octet-stream"
    } else if clean_mime.eq_ignore_ascii_case("image/jpg") {
        "image/jpeg"
    } else {
        clean_mime
    };
    let path = chunks::asset_path(asset_id)?;
    let (url, is_r2) = resolve_wb_storage_target(&base_url, uid, &path);
    let mut content_type = initial_ct;

    for attempt in 0..3 {
        let u8_arr = js_sys::Uint8Array::from(bytes);
        let opts = web_sys::RequestInit::new();
        opts.set_method(if is_r2 { "PUT" } else { "POST" });
        opts.set_mode(web_sys::RequestMode::Cors);
        let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
        if !is_r2 {
            let _ = headers.set("apikey", &anon_key);
            let _ = headers.set("x-upsert", "true");
            let _ = headers.set("cache-control", "31536000");
        }
        let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
        let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
        let _ = headers.set("Content-Type", content_type);
        opts.set_headers(&headers);
        opts.set_body(&u8_arr.into());

        let resp = fetch_with_timeout(&win, &url, &opts, 60_000)
            .await
            .map_err(|e| format!("Media upload timed out or failed: {e}"))?;
        let status = resp.status();
        if resp.ok() {
            record_uploaded_wb_asset(uid, asset_id);
            return Ok(());
        }
        if attempt < 2
            && (status == 400 || status == 415)
            && content_type != "application/octet-stream"
        {
            content_type = "application/octet-stream";
            continue;
        }
        if attempt == 0
            && (status == 401 || status == 403 || status == 400)
            && get_refresh_token().is_some()
        {
            let refreshed = matches!(refresh_supabase_session().await, Ok(Some(_)));
            let token_changed = get_access_token().as_deref() != Some(bearer.as_str());
            if refreshed || token_changed {
                continue;
            }
        }
        return Err(format!("Media upload failed (HTTP {status})."));
    }
    Err("Media upload failed.".into())
}

pub async fn download_wb_asset_bytes(
    uid: &str,
    asset_id: &str,
) -> Result<(String, Vec<u8>), String> {
    if asset_id.is_empty() {
        return Err("Missing asset ID.".into());
    }
    if let Some(hit) = crate::storage::get_wb_asset_bytes(asset_id).await {
        return Ok(hit);
    }
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return Err("Cloud sync is not configured.".into());
    }
    if !is_online() {
        return Err("Offline — reconnect to load media.".into());
    }
    if get_access_token().is_none() && get_refresh_token().is_some() {
        let _ = refresh_supabase_session().await;
    }
    if get_access_token().is_none() {
        return Err("Sign in to load synced media.".into());
    }
    let Some(win) = web_sys::window() else {
        return Err("Window unavailable".into());
    };
    let path = chunks::asset_path(asset_id)?;
    let (base_asset_url, is_r2) = resolve_wb_storage_target(&base_url, uid, &path);

    for attempt in 0..4 {
        let url = if attempt == 0 {
            base_asset_url.clone()
        } else {
            format!("{base_asset_url}?r={attempt}&t={}", now_ms())
        };
        let opts = web_sys::RequestInit::new();
        opts.set_method("GET");
        opts.set_mode(web_sys::RequestMode::Cors);
        let cache_mode = if attempt == 0 { "default" } else { "no-store" };
        let _ = js_sys::Reflect::set(
            opts.as_ref(),
            &wasm_bindgen::JsValue::from_str("cache"),
            &wasm_bindgen::JsValue::from_str(cache_mode),
        );
        let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
        if !is_r2 {
            let _ = headers.set("apikey", &anon_key);
        }
        let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
        let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
        opts.set_headers(&headers);

        let resp = fetch_with_timeout(&win, &url, &opts, 45_000)
            .await
            .map_err(|e| format!("Media fetch timed out or failed: {e}"))?;
        let status = resp.status();
        if resp.ok() {
            let header_ct = resp.headers().get("content-type").ok().flatten();
            let buf_promise = resp
                .array_buffer()
                .map_err(|_| "Failed to read media body.".to_string())?;
            let buf_val = JsFuture::from(buf_promise)
                .await
                .map_err(|_| "Failed to decode media body.".to_string())?;
            let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
            if bytes.is_empty() {
                return Err("Downloaded media asset is empty.".into());
            }
            if pdf_studio_core::whiteboard_codec::is_hash(asset_id)
                && pdf_studio_core::whiteboard_codec::compute_content_hash(&bytes) != asset_id {
                return Err("Media checksum mismatch".into());
            }
            let mime = detect_wb_mime(asset_id, header_ct.as_deref(), &bytes);
            crate::storage::cache_wb_asset_bytes(asset_id, &mime, bytes.clone());
            record_uploaded_wb_asset(uid, asset_id);
            return Ok((mime, bytes));
        }
        // Supabase Storage returns HTTP 400 for missing objects (e.g. another device is still
        // finishing the binary upload) and 401/403 for expired JWTs.
        if attempt == 0
            && (status == 401 || status == 403 || status == 400)
            && get_refresh_token().is_some()
        {
            let _ = refresh_supabase_session().await;
        }
        if attempt < 3 && (status == 400 || status == 404 || status == 401 || status == 403) {
            let delay_ms = match attempt {
                0 => 700,
                1 => 1_500,
                _ => 2_500,
            };
            let promise = js_sys::Promise::new(&mut |resolve, _| {
                let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    &resolve,
                    delay_ms,
                );
            });
            let _ = JsFuture::from(promise).await;
            continue;
        }
        if status == 404 || status == 400 {
            return Err("Synced media still uploading on source device — tap to retry.".into());
        }
        return Err(format!("Media fetch failed (HTTP {status})."));
    }
    Err("Media fetch failed.".into())
}

thread_local! {
    static FAILED_WB_ASSETS: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

const WB_ASSET_RETRY_COOLDOWN_MS: f64 = 30_000.0;

pub async fn sync_wb_assets_for_notebook(
    uid: &str,
    notebook: &pdf_studio_core::whiteboard::NotebookWorkspace,
) -> Result<(), String> {
    ensure_uploaded_wb_assets_loaded(uid);
    let now = js_sys::Date::now();
    let asset_ids = crate::storage::collect_notebook_asset_ids(notebook);
    let mut pending_ids: Vec<String> = Vec::new();
    for aid in asset_ids {
        let already = UPLOADED_WB_ASSETS.with(|m| {
            m.borrow()
                .get(uid)
                .map_or(false, |set| set.contains(&aid))
        });
        if already {
            continue;
        }
        let cool_key = format!("{uid}:{aid}");
        let cooling_down = FAILED_WB_ASSETS.with(|m| {
            m.borrow()
                .get(&cool_key)
                .is_some_and(|&ts| (now - ts) < WB_ASSET_RETRY_COOLDOWN_MS)
        });
        if cooling_down {
            continue;
        }
        pending_ids.push(aid);
    }

    // Upload missing assets in bounded concurrent batches of 4 so multi-page PDFs
    // and multiple high-res images sync rapidly without stalling or blocking metadata.
    for chunk in pending_ids.chunks(4) {
        let batch = js_sys::Array::new();
        for aid in chunk {
            let uid_s = uid.to_string();
            let aid_s = aid.clone();
            let fut = async move {
                if let Some((mime, bytes)) = crate::storage::get_wb_asset_bytes(&aid_s).await {
                    if let Err(err) = upload_wb_asset_bytes(&uid_s, &aid_s, &mime, &bytes).await {
                        let cool_key = format!("{uid_s}:{aid_s}");
                        let ts = js_sys::Date::now();
                        FAILED_WB_ASSETS.with(|m| {
                            m.borrow_mut().insert(cool_key, ts);
                        });
                        web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
                            "[wb-sync] asset {aid_s} upload deferred: {err}"
                        )));
                    } else {
                        let cool_key = format!("{uid_s}:{aid_s}");
                        FAILED_WB_ASSETS.with(|m| {
                            m.borrow_mut().remove(&cool_key);
                        });
                    }
                }
                Ok(wasm_bindgen::JsValue::UNDEFINED)
            };
            batch.push(&wasm_bindgen_futures::future_to_promise(fut));
        }
        let _ = JsFuture::from(js_sys::Promise::all(&batch)).await;
    }
    Ok(())
}

/// Garbage-collects unreferenced orphan media blobs (deleted PDFs/images/files no longer
/// referenced by any live page or trash entry) from Supabase Storage so cloud footprint stays lean.
pub async fn gc_orphan_wb_assets(
    uid: &str,
    notebook: &pdf_studio_core::whiteboard::NotebookWorkspace,
) {
    if uid.is_empty() || !is_online() {
        return;
    }
    ensure_uploaded_wb_assets_loaded(uid);
    let referenced: HashSet<String> = crate::storage::collect_notebook_asset_ids(notebook)
        .into_iter()
        .collect();
    let orphans: Vec<String> = UPLOADED_WB_ASSETS.with(|m| {
        m.borrow()
            .get(uid)
            .map(|set| {
                set.iter()
                    .filter(|aid| !referenced.contains(*aid))
                    .take(8)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    });
    if orphans.is_empty() {
        return;
    }
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return;
    }
    let Some(bearer) = get_access_token() else {
        return;
    };
    let Some(win) = web_sys::window() else {
        return;
    };
    let mut removed = Vec::new();
    for aid in orphans {
        let url = format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/wb_assets/{aid}");
        let opts = web_sys::RequestInit::new();
        opts.set_method("DELETE");
        opts.set_mode(web_sys::RequestMode::Cors);
        if let Ok(headers) = web_sys::Headers::new() {
            let _ = headers.set("apikey", &anon_key);
            let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
            opts.set_headers(&headers);
            if let Ok(resp) = fetch_with_timeout(&win, &url, &opts, 10_000).await {
                if resp.ok() || resp.status() == 404 {
                    removed.push(aid);
                }
            }
        }
    }
    if !removed.is_empty() {
        UPLOADED_WB_ASSETS.with(|m| {
            let mut map = m.borrow_mut();
            if let Some(set) = map.get_mut(uid) {
                for aid in &removed {
                    set.remove(aid);
                }
                crate::storage::save_known_cloud_wb_assets(uid, set);
            }
        });
    }
}

mod chunks;

pub async fn load_cloud_notebook_conditional(uid: &str, known_etag: Option<&str>) -> CloudNotebookFetch {
    chunks::pull_whiteboard_chunks_from_cloud(uid, known_etag).await.unwrap_or_else(CloudNotebookFetch::Error)
}

#[allow(dead_code)]
async fn legacy_cloud_notebook_conditional(
    uid: &str,
    known_etag: Option<&str>,
) -> CloudNotebookFetch {
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) {
        return CloudNotebookFetch::Error("Cloud sync is not configured.".into());
    }
    if !is_online() {
        return CloudNotebookFetch::Error("Offline".into());
    }
    if get_access_token().is_none() && get_refresh_token().is_some() {
        let _ = refresh_supabase_session().await;
    }
    if get_access_token().is_none() {
        return CloudNotebookFetch::Error("Not signed in.".into());
    }
    let Some(win) = web_sys::window() else {
        return CloudNotebookFetch::Error("Window unavailable".into());
    };
    let url = format!(
        "{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{CLOUD_NOTEBOOK_FILE_ID}?t={}",
        now_ms()
    );

    for attempt in 0..2 {
        let opts = web_sys::RequestInit::new();
        opts.set_method("GET");
        opts.set_mode(web_sys::RequestMode::Cors);
        let _ = js_sys::Reflect::set(
            opts.as_ref(),
            &wasm_bindgen::JsValue::from_str("cache"),
            &wasm_bindgen::JsValue::from_str("no-store"),
        );
        let Ok(headers) = web_sys::Headers::new() else {
            return CloudNotebookFetch::Error("Headers error".into());
        };
        let _ = headers.set("apikey", &anon_key);
        let bearer = get_access_token().unwrap_or_else(|| anon_key.clone());
        let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
        if let Some(etag) = known_etag.filter(|s| !s.is_empty()) {
            let _ = headers.set("If-None-Match", etag);
        }
        opts.set_headers(&headers);

        let resp = match fetch_with_timeout(&win, &url, &opts, 20_000).await {
            Ok(r) => r,
            Err(e) => return CloudNotebookFetch::Error(e),
        };
        let status = resp.status();
        if status == 304 {
            return CloudNotebookFetch::NotModified;
        }
        if status == 404 {
            return CloudNotebookFetch::NotFound;
        }
        if resp.ok() {
            let etag = resp.headers().get("etag").ok().flatten();
            if let (Some(known), Some(remote)) = (known_etag.filter(|s| !s.is_empty()), etag.as_deref()) {
                if known == remote {
                    return CloudNotebookFetch::NotModified;
                }
            }
            let Ok(buf_promise) = resp.array_buffer() else {
                return CloudNotebookFetch::Error("Failed to read body".into());
            };
            let Ok(buf_val) = JsFuture::from(buf_promise).await else {
                return CloudNotebookFetch::Error("Failed to decode body".into());
            };
            let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
            let raw = decode_maybe_gzipped(&bytes);
            if let Ok(mut payload) = serde_json::from_str::<CloudNotebookPayload>(&raw) {
                crate::storage::offload_notebook_media_in_place(&mut payload.notebook);
                if let Some(ref e) = etag {
                    LAST_NOTEBOOK_ETAG.with(|m| {
                        m.borrow_mut().insert(uid.to_string(), e.clone());
                    });
                }
                return CloudNotebookFetch::Updated {
                    notebook: payload.notebook,
                    tombstones: payload.tombstones,
                    etag,
                };
            }
            return CloudNotebookFetch::Error("Invalid cloud notebook JSON".into());
        }
        if attempt == 0
            && (status == 401 || status == 403 || status == 400)
            && get_refresh_token().is_some()
        {
            let refreshed = matches!(refresh_supabase_session().await, Ok(Some(_)));
            let token_changed = get_access_token().as_deref() != Some(bearer.as_str());
            if refreshed || token_changed {
                continue;
            }
        }
        return CloudNotebookFetch::Error(format!("Cloud fetch failed (HTTP {status})."));
    }
    CloudNotebookFetch::Error("Cloud fetch failed.".into())
}

pub async fn load_cloud_notebook(
    uid: &str,
) -> Option<(pdf_studio_core::whiteboard::NotebookWorkspace, HashMap<String, u64>)> {
    match load_cloud_notebook_conditional(uid, None).await {
        CloudNotebookFetch::Updated {
            notebook,
            tombstones,
            ..
        } => Some((notebook, tombstones)),
        _ => None,
    }
}

/// Fire-and-forget flush using `keepalive: true` (when <= 60 KB compressed) for
/// `visibilitychange` (`hidden`) and `pagehide` so edits survive immediate page refresh.
#[allow(dead_code)]
fn flush_cloud_notebook_keepalive(
    uid: &str,
    notebook: &pdf_studio_core::whiteboard::NotebookWorkspace,
    tombstones: &HashMap<String, u64>,
) {
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) || !is_online() {
        return;
    }
    let Some(bearer) = get_access_token() else {
        return;
    };
    let Some(win) = web_sys::window() else {
        return;
    };
    let compact_notebook = crate::storage::compact_notebook_for_storage(notebook);
    let payload = CloudNotebookPayload {
        notebook: compact_notebook,
        tombstones: tombstones.clone(),
    };
    let Ok(json) = serde_json::to_string(&payload) else {
        return;
    };
    let compressed = gzip_compress_fast(&json);
    let u8_arr = js_sys::Uint8Array::from(compressed.as_slice());
    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    opts.set_mode(web_sys::RequestMode::Cors);
    if compressed.len() <= 60_000 {
        let _ = js_sys::Reflect::set(
            opts.as_ref(),
            &wasm_bindgen::JsValue::from_str("keepalive"),
            &wasm_bindgen::JsValue::TRUE,
        );
    }
    let Ok(headers) = web_sys::Headers::new() else {
        return;
    };
    let _ = headers.set("apikey", &anon_key);
    let _ = headers.set("Authorization", &format!("Bearer {bearer}"));
    let _ = headers.set("Content-Type", "application/gzip");
    let _ = headers.set("x-upsert", "true");
    let _ = headers.set("cache-control", "0");
    opts.set_headers(&headers);
    opts.set_body(&u8_arr.into());

    let url =
        format!("{base_url}/storage/v1/object/{BUCKET}/workspaces/{uid}/{CLOUD_NOTEBOOK_FILE_ID}");
    if let Ok(req) = web_sys::Request::new_with_str_and_init(&url, &opts) {
        let _ = win.fetch_with_request(&req);
    }
    notify_whiteboard_realtime(uid, notebook.updated_at, None);
}

pub(crate) async fn yield_to_frame() {
    let Some(win) = web_sys::window() else {
        return;
    };
    let hidden = win.document().map(|d| d.hidden()).unwrap_or(false);
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let resolve_raf = resolve.clone();
        if !hidden {
            let cb = Closure::once(move || {
                let _ = resolve_raf.call0(&wasm_bindgen::JsValue::NULL);
            });
            if win
                .request_animation_frame(cb.as_ref().unchecked_ref())
                .is_ok()
            {
                cb.forget();
                return;
            }
        }
        let cb = Closure::once(move || {
            let _ = resolve.call0(&wasm_bindgen::JsValue::NULL);
        });
        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            0,
        );
        cb.forget();
    });
    let _ = JsFuture::from(promise).await;
}

pub fn enqueue_cloud_notebook_save_with_callback<F>(
    uid: String,
    notebook: pdf_studio_core::whiteboard::NotebookWorkspace,
    tombstones: HashMap<String, u64>,
    known: Option<String>,
    on_complete: F,
) where
    F: Fn(Result<CloudNotebookSaveOutcome, String>) + 'static,
{
    if !is_online() {
        on_complete(Err("Offline — saved locally.".into()));
        return;
    }
    if get_access_token().is_none() && get_refresh_token().is_none() {
        on_complete(Err("Not signed in.".into()));
        return;
    }
    let compact_notebook = notebook;
    type SaveCallback = Box<dyn Fn(Result<CloudNotebookSaveOutcome, String>)>;
    // One writer per account. While an upload runs, coalesce into the latest snapshot + callback,
    // merging tombstones monotonically so rapid consecutive erases never drop earlier tombstones.
    thread_local! {
        static PENDING: RefCell<HashMap<String, Option<(CloudNotebookPayload, Option<String>, SaveCallback)>>> =
            RefCell::new(HashMap::new());
    }
    let running = PENDING.with(|queue| {
        let mut pending = queue.borrow_mut();
        let mut merged_tombs = tombstones;
        // Take (not peek) the pending slot so its callback is chained onto the new
        // save instead of dropped: a dropped callback never reports completion and
        // leaves `upload_in_flight` stuck until the stall-recovery timeout, which
        // makes cloud sync look dead while writing quickly.
        let prev_slot = pending.get_mut(&uid).and_then(Option::take);
        if let Some((prev_payload, _, _)) = &prev_slot {
            for (k, &v) in &prev_payload.tombstones {
                let entry = merged_tombs.entry(k.clone()).or_insert(0);
                if v > *entry {
                    *entry = v;
                }
            }
        }
        let chained_cb: SaveCallback = match prev_slot.map(|(_, _, prev_cb)| prev_cb) {
            None => Box::new(on_complete),
            Some(prev_cb) => Box::new(move |res| {
                prev_cb(res.clone());
                on_complete(res);
            }),
        };
        pending
            .insert(
                uid.clone(),
                Some((
                    CloudNotebookPayload {
                        notebook: compact_notebook,
                        tombstones: merged_tombs,
                    },
                    known,
                    chained_cb,
                )),
            )
            .is_some()
    });
    if running {
        return;
    }
    SYNC_PUSH_ACTIVE.with(|s| {
        s.borrow_mut().insert(uid.clone());
    });
    wasm_bindgen_futures::spawn_local(async move {
        while let Some((payload, fallback_known, cb)) = PENDING.with(|queue| {
            let mut pending = queue.borrow_mut();
            let next = pending.get_mut(&uid).and_then(Option::take);
            if next.is_none() {
                pending.remove(&uid);
            }
            next
        }) {
            if !is_online() {
                PENDING.with(|queue| {
                    queue.borrow_mut().remove(&uid);
                });
                cb(Err("Offline — saved locally.".into()));
                break;
            }
            let effective_known = get_last_notebook_etag(&uid).or(fallback_known);
            let res =
                chunks::sync_whiteboard_chunks_to_cloud(&uid, payload, effective_known.as_deref())
                    .await;
            if let Ok(ref outcome) = res {
                if let Some(ref new_etag) = outcome.etag {
                    set_last_notebook_etag(&uid, new_etag.clone());
                }
            }
            cb(res);
        }
        SYNC_PUSH_ACTIVE.with(|s| {
            s.borrow_mut().remove(&uid);
        });
    });
}

#[allow(dead_code)]
async fn legacy_save(uid: String, payload: CloudNotebookPayload, cb: impl Fn(Result<CloudNotebookSaveOutcome,String>)) {
            // Upload binary media/PDF/file assets BEFORE publishing the notebook JSON so other
            // devices never receive an asset ID before its blob exists in cloud storage (HTTP 400).
            let _ = sync_wb_assets_for_notebook(&uid, &payload.notebook).await;
            let known_etag = LAST_NOTEBOOK_ETAG.with(|m| m.borrow().get(&uid).cloned());
            let (mut to_upload, merged_remote) = match legacy_cloud_notebook_conditional(
                &uid,
                known_etag.as_deref(),
            )
            .await
            {
                CloudNotebookFetch::Updated {
                    notebook: remote_nb,
                    tombstones: remote_tombs,
                    ..
                } => {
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
                    let mut merged_nb = pdf_studio_core::whiteboard::merge_notebooks(
                        &payload.notebook,
                        &remote_nb,
                        &merged_tombs,
                    );
                    crate::storage::offload_notebook_media_in_place(&mut merged_nb);
                    let merged_compact = crate::storage::compact_notebook_for_storage(&merged_nb);
                    let remote_snapshot = Some((merged_compact.clone(), merged_tombs.clone()));
                    (
                        CloudNotebookPayload {
                            notebook: merged_compact,
                            tombstones: merged_tombs,
                        },
                        remote_snapshot,
                    )
                }
                CloudNotebookFetch::NotModified | CloudNotebookFetch::NotFound => (payload, None),
                CloudNotebookFetch::Error(err) => {
                    cb(Err(err));
                    return;
                }
            };
            to_upload.notebook = crate::storage::compact_notebook_for_storage(&to_upload.notebook);
            let uploaded_ts = to_upload.notebook.updated_at;
            match serde_json::to_string(&to_upload) {
                Ok(json) => {
                    match upload_storage_file_with_etag(
                        &uid,
                        CLOUD_NOTEBOOK_FILE_ID,
                        &json,
                        true,
                        false,
                    )
                    .await
                    {
                        Ok(etag) => {
                            if let Some(ref e) = etag {
                                LAST_NOTEBOOK_ETAG.with(|m| {
                                    m.borrow_mut().insert(uid.clone(), e.clone());
                                });
                            }
                            notify_whiteboard_realtime(&uid, uploaded_ts, etag.as_deref());
                            {
                                let uid_gc = uid.clone();
                                let nb_gc = to_upload.notebook.clone();
                                wasm_bindgen_futures::spawn_local(async move {
                                    gc_orphan_wb_assets(&uid_gc, &nb_gc).await;
                                });
                            }
                            cb(Ok(CloudNotebookSaveOutcome {
                                merged_remote,
                                etag,
                            }));
                        }
                        Err(err) => {
                            cb(Err(err));
                        }
                    }
                }
                Err(_) => {
                    cb(Err("Failed to serialize notebook.".into()));
                }
            }
}

#[allow(dead_code)]
pub fn enqueue_cloud_notebook_save(
    uid: String,
    notebook: pdf_studio_core::whiteboard::NotebookWorkspace,
    tombstones: HashMap<String, u64>,
) {
    enqueue_cloud_notebook_save_with_callback(uid, notebook, tombstones, None, |_| {});
}

fn ws_send_json(ws: &wasm_bindgen::JsValue, msg: &str) {
    let ready = js_sys::Reflect::get(ws, &wasm_bindgen::JsValue::from_str("readyState"))
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if (ready - 1.0).abs() < 0.1 {
        if let Ok(send_fn) = js_sys::Reflect::get(ws, &wasm_bindgen::JsValue::from_str("send")) {
            if let Ok(f) = send_fn.dyn_into::<js_sys::Function>() {
                let _ = f.call1(ws, &wasm_bindgen::JsValue::from_str(msg));
            }
        }
    }
}

pub fn disconnect_whiteboard_realtime() {
    WHITEBOARD_RT_STATE.with(|slot| {
        if let Some((_, ws, hb_id)) = slot.borrow_mut().take() {
            if let Some(id) = hb_id {
                if let Some(win) = web_sys::window() {
                    win.clear_interval_with_handle(id);
                }
            }
            if let Ok(close_fn) =
                js_sys::Reflect::get(&ws, &wasm_bindgen::JsValue::from_str("close"))
            {
                if let Ok(f) = close_fn.dyn_into::<js_sys::Function>() {
                    let _ = f.call0(&ws);
                }
            }
        }
    });
}

pub fn notify_whiteboard_realtime(uid: &str, updated_at: u64, etag: Option<&str>) {
    let sender = get_client_session_id();
    WHITEBOARD_RT_STATE.with(|slot| {
        if let Some((active_uid, ws, _)) = slot.borrow().as_ref() {
            if active_uid == uid {
                let msg = serde_json::json!({
                    "topic": format!("realtime:whiteboard:{uid}"),
                    "event": "broadcast",
                    "payload": {
                        "type": "broadcast",
                        "event": "notebook_updated",
                        "payload": {
                            "updated_at": updated_at,
                            "sender": sender,
                            "etag": etag.unwrap_or("")
                        }
                    },
                    "ref": format!("b-{updated_at}")
                })
                .to_string();
                ws_send_json(ws, &msg);
            }
        }
    });
}

thread_local! {
    static RT_CALLBACK: RefCell<Option<std::rc::Rc<dyn Fn()>>> = RefCell::new(None);
}

/// Re-joins the whiteboard realtime socket with a fresh access token. Called
/// after the 45-min background session refresh so remote broadcasts are never
/// silently lost to an expired JWT (the socket's join token is otherwise
/// never renewed until the dead-socket watchdog kicks in).
pub fn reconnect_whiteboard_realtime() {
    let active = WHITEBOARD_RT_STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|(uid, _, _)| uid.clone())
    });
    if let Some(uid) = active {
        if let Some(cb) = RT_CALLBACK.with(|slot| slot.borrow().clone()) {
            connect_whiteboard_realtime_inner(uid, cb);
        }
    }
}

/// Lightweight Supabase Realtime Broadcast listener over native browser `WebSocket`
/// (zero extra `web-sys` features or DB tables) for near-instant multi-device sync.
pub fn connect_whiteboard_realtime<F>(uid: String, on_remote_update: F)
where
    F: Fn() + 'static,
{
    let cb: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(on_remote_update);
    RT_CALLBACK.with(|slot| *slot.borrow_mut() = Some(cb.clone()));
    connect_whiteboard_realtime_inner(uid, cb);
}

fn connect_whiteboard_realtime_inner(uid: String, on_remote_update: std::rc::Rc<dyn Fn()>) {
    disconnect_whiteboard_realtime();
    let (base_url, anon_key) = resolve_supabase_config();
    if !is_supabase_configured(&base_url, &anon_key) || !is_online() {
        return;
    }
    let Some(win) = web_sys::window() else {
        return;
    };
    let ws_base = if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return;
    };
    let ws_url = format!("{ws_base}/realtime/v1/websocket?apikey={anon_key}&vsn=1.0.0");
    let Ok(ws_ctor_val) =
        js_sys::Reflect::get(win.as_ref(), &wasm_bindgen::JsValue::from_str("WebSocket"))
    else {
        return;
    };
    let Ok(ws_ctor) = ws_ctor_val.dyn_into::<js_sys::Function>() else {
        return;
    };
    let args = js_sys::Array::new();
    args.push(&wasm_bindgen::JsValue::from_str(&ws_url));
    let Ok(ws) = js_sys::Reflect::construct(&ws_ctor, &args) else {
        return;
    };

    let topic = format!("realtime:whiteboard:{uid}");
    let ws_open = ws.clone();
    let topic_open = topic.clone();
    let onopen = Closure::<dyn FnMut()>::new(move || {
        RT_LAST_INCOMING_MS.with(|s| *s.borrow_mut() = now_ms());
        let token = get_access_token().unwrap_or_default();
        let join = serde_json::json!({
            "topic": topic_open,
            "event": "phx_join",
            "payload": {
                "config": {
                    "broadcast": { "self": false, "ack": false }
                },
                "access_token": token
            },
            "ref": "1"
        })
        .to_string();
        ws_send_json(&ws_open, &join);
    });
    let _ = js_sys::Reflect::set(
        &ws,
        &wasm_bindgen::JsValue::from_str("onopen"),
        onopen.as_ref().unchecked_ref(),
    );
    onopen.forget();

    let cb_msg = on_remote_update.clone();
    let uid_msg = uid.clone();
    let my_sender = get_client_session_id();
    let onmsg = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
        RT_LAST_INCOMING_MS.with(|s| *s.borrow_mut() = now_ms());
        if let Some(txt) = ev.data().as_string() {
            if txt.contains("\"notebook_updated\"") {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                    let inner = if val["payload"]["payload"].is_object() {
                        &val["payload"]["payload"]
                    } else {
                        &val["payload"]
                    };
                    if inner["sender"].as_str() == Some(my_sender.as_str()) {
                        return;
                    }
                    if let Some(bc_etag) = inner["etag"].as_str().filter(|s| !s.is_empty()) {
                        if get_last_notebook_etag(&uid_msg).as_deref() == Some(bc_etag) {
                            return;
                        }
                    }
                }
                cb_msg();
            }
        }
    });
    let _ = js_sys::Reflect::set(
        &ws,
        &wasm_bindgen::JsValue::from_str("onmessage"),
        onmsg.as_ref().unchecked_ref(),
    );
    onmsg.forget();

    // Auto-reconnect on unexpected socket drop (e.g. tablet sleep, network switch)
    let uid_rc = uid.clone();
    let ws_close = ws.clone();
    let cb_rc = on_remote_update.clone();
    let onclose = Closure::<dyn FnMut()>::new(move || {
        let still_active = WHITEBOARD_RT_STATE.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|(active_uid, active_ws, _)| {
                    active_uid == &uid_rc && js_sys::Object::is(active_ws, &ws_close)
                })
        });
        if still_active {
            let uid_next = uid_rc.clone();
            let cb_next = cb_rc.clone();
            if let Some(w) = web_sys::window() {
                let retry_cb = Closure::once(move || {
                    let still_same = WHITEBOARD_RT_STATE.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .is_some_and(|(active_uid, _, _)| active_uid == &uid_next)
                    });
                    if still_same && is_online() {
                        connect_whiteboard_realtime_inner(uid_next, cb_next);
                    }
                });
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    retry_cb.as_ref().unchecked_ref(),
                    2_000,
                );
                retry_cb.forget();
            }
        }
    });
    let _ = js_sys::Reflect::set(
        &ws,
        &wasm_bindgen::JsValue::from_str("onclose"),
        onclose.as_ref().unchecked_ref(),
    );
    onclose.forget();

    let ws_hb = ws.clone();
    let uid_hb = uid.clone();
    let cb_hb = on_remote_update.clone();
    let hb_cb = Closure::<dyn FnMut()>::new(move || {
        // Dead-socket watchdog: if no inbound traffic (heartbeat replies included)
        // arrived for 45s — device sleep, NAT drop without a close event — force a
        // clean reconnect so remote-device broadcasts keep flowing in real time.
        let stale = RT_LAST_INCOMING_MS.with(|s| now_ms().saturating_sub(*s.borrow()) > 45_000);
        if stale {
            let still_active = WHITEBOARD_RT_STATE.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|(active_uid, active_ws, _)| {
                        active_uid == &uid_hb && js_sys::Object::is(active_ws, &ws_hb)
                    })
            });
            if still_active {
                // Immediately pull any updates missed while the socket was stale
                cb_hb();
            }
            if still_active && is_online() {
                let uid_next = uid_hb.clone();
                let cb_next = cb_hb.clone();
                connect_whiteboard_realtime_inner(uid_next, cb_next);
                return;
            }
        }
        let hb = r#"{"topic":"phoenix","event":"heartbeat","payload":{},"ref":"hb"}"#;
        ws_send_json(&ws_hb, hb);
    });
    let hb_id = win
        .set_interval_with_callback_and_timeout_and_arguments_0(
            hb_cb.as_ref().unchecked_ref(),
            25_000,
        )
        .ok();
    hb_cb.forget();

    WHITEBOARD_RT_STATE.with(|slot| {
        *slot.borrow_mut() = Some((uid, ws, hb_id));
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
