//! Client-side OAuth2 PKCE Cloud Storage Linking for Google Drive and OneDrive.
//! Zero backend server required; tokens are persisted in `localStorage` and
//! backups use the existing `.pdfstudio.zip` bundle format.

use serde::{Deserialize, Serialize};

pub const BACKUP_FILENAME: &str = "pdf-studio-library.pdfstudio.zip";
const TOKEN_KEY_PREFIX: &str = "pdf_studio_cloud_token_v1_";
const PKCE_VERIFIER_KEY: &str = "pdf_studio_cloud_pkce_verifier_v1";
const PKCE_STATE_KEY: &str = "pdf_studio_cloud_pkce_state_v1";
const PKCE_PROVIDER_KEY: &str = "pdf_studio_cloud_pkce_provider_v1";
const GDRIVE_FILE_ID_KEY: &str = "pdf_studio_gdrive_backup_file_id_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudProvider {
    GoogleDrive,
    OneDrive,
}

impl CloudProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "google_drive",
            CloudProvider::OneDrive => "onedrive",
        }
    }

    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw {
            "google_drive" => Some(CloudProvider::GoogleDrive),
            "onedrive" => Some(CloudProvider::OneDrive),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "Google Drive",
            CloudProvider::OneDrive => "OneDrive",
        }
    }

    pub fn env_var_name(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "VITE_GOOGLE_CLIENT_ID",
            CloudProvider::OneDrive => "VITE_ONEDRIVE_CLIENT_ID",
        }
    }

    pub fn auth_endpoint(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "https://accounts.google.com/o/oauth2/v2/auth",
            CloudProvider::OneDrive => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        }
    }

    pub fn token_endpoint(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "https://oauth2.googleapis.com/token",
            CloudProvider::OneDrive => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        }
    }

    pub fn scope(self) -> &'static str {
        match self {
            CloudProvider::GoogleDrive => "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/drive.file",
            CloudProvider::OneDrive => "Files.ReadWrite.AppFolder Files.ReadWrite offline_access",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudConnection {
    pub provider: CloudProvider,
    pub access_token: String,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

impl CloudConnection {
    pub fn is_expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms > 0 && now_ms.saturating_add(30_000) >= self.expires_at_ms
    }
}

/// Compile-time resolver for `VITE_GOOGLE_CLIENT_ID`.
pub fn google_client_id() -> &'static str {
    option_env!("VITE_GOOGLE_CLIENT_ID").unwrap_or("").trim()
}

/// Compile-time resolver for `VITE_ONEDRIVE_CLIENT_ID`.
pub fn onedrive_client_id() -> &'static str {
    option_env!("VITE_ONEDRIVE_CLIENT_ID").unwrap_or("").trim()
}

pub fn provider_client_id(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::GoogleDrive => google_client_id(),
        CloudProvider::OneDrive => onedrive_client_id(),
    }
}

pub fn is_provider_configured(provider: CloudProvider) -> bool {
    !provider_client_id(provider).is_empty()
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> u64 {
    js_sys::Date::now().max(0.0) as u64
}

#[cfg(target_arch = "wasm32")]
fn token_key(provider: CloudProvider) -> String {
    format!("{TOKEN_KEY_PREFIX}{}", provider.as_str())
}

#[cfg(target_arch = "wasm32")]
pub fn load_connection(provider: CloudProvider) -> Option<CloudConnection> {
    let raw = storage()?.get_item(&token_key(provider)).ok().flatten()?;
    let conn = serde_json::from_str::<CloudConnection>(&raw).ok()?;
    if conn.access_token.is_empty() {
        return None;
    }
    Some(conn)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_connection(_provider: CloudProvider) -> Option<CloudConnection> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn save_connection(conn: &CloudConnection) {
    if let (Some(st), Ok(json)) = (storage(), serde_json::to_string(conn)) {
        let _ = st.set_item(&token_key(conn.provider), &json);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_connection(_conn: &CloudConnection) {}

#[cfg(target_arch = "wasm32")]
pub fn disconnect_provider(provider: CloudProvider) {
    if let Some(st) = storage() {
        let _ = st.remove_item(&token_key(provider));
        if provider == CloudProvider::GoogleDrive {
            let _ = st.remove_item(GDRIVE_FILE_ID_KEY);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn disconnect_provider(_provider: CloudProvider) {}

pub fn is_provider_connected(provider: CloudProvider) -> bool {
    load_connection(provider).is_some()
}

pub fn active_provider() -> Option<CloudProvider> {
    if is_provider_connected(CloudProvider::GoogleDrive) {
        Some(CloudProvider::GoogleDrive)
    } else if is_provider_connected(CloudProvider::OneDrive) {
        Some(CloudProvider::OneDrive)
    } else {
        None
    }
}

#[cfg(target_arch = "wasm32")]
fn redirect_uri() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .map(|origin| format!("{origin}/"))
        .unwrap_or_else(|| "http://localhost:3000/".to_string())
}

#[cfg(target_arch = "wasm32")]
fn random_url_safe(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        let idx = ((js_sys::Math::random() * ALPHABET.len() as f64) as usize) % ALPHABET.len();
        out.push(ALPHABET[idx] as char);
    }
    out
}

#[cfg(target_arch = "wasm32")]
fn base64_url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out.replace('+', "-").replace('/', "_")
}

#[cfg(target_arch = "wasm32")]
fn url_encode_component(s: &str) -> String {
    js_sys::encode_uri_component(s)
        .as_string()
        .unwrap_or_else(|| s.to_string())
}

#[cfg(target_arch = "wasm32")]
async fn sha256_challenge(verifier: &str) -> Result<String, String> {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    let win = web_sys::window().ok_or("No browser window")?;
    let crypto = js_sys::Reflect::get(&win, &JsValue::from_str("crypto"))
        .map_err(|_| "Web Crypto unavailable")?;
    let subtle = js_sys::Reflect::get(&crypto, &JsValue::from_str("subtle"))
        .map_err(|_| "Web Crypto subtle unavailable")?;
    let digest_fn = js_sys::Reflect::get(&subtle, &JsValue::from_str("digest"))
        .map_err(|_| "Web Crypto digest unavailable")?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "Web Crypto digest is not a function")?;
    let data = js_sys::Uint8Array::from(verifier.as_bytes());
    let promise = digest_fn
        .call2(&subtle, &JsValue::from_str("SHA-256"), &data)
        .map_err(|_| "Failed to compute SHA-256 PKCE challenge")?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "SHA-256 digest did not return a Promise")?;
    let buf = JsFuture::from(promise)
        .await
        .map_err(|_| "SHA-256 digest failed")?;
    let arr = js_sys::Uint8Array::new(&buf);
    let mut bytes = vec![0u8; arr.length() as usize];
    arr.copy_to(&mut bytes);
    Ok(base64_url_encode(&bytes))
}

#[cfg(target_arch = "wasm32")]
pub async fn start_pkce_connect(provider: CloudProvider) -> Result<String, String> {
    let client_id = provider_client_id(provider);
    if client_id.is_empty() {
        return Err(format!(
            "{} is not configured. Set {} to enable linking.",
            provider.display_name(),
            provider.env_var_name()
        ));
    }

    let verifier = random_url_safe(64);
    let state = random_url_safe(24);
    let challenge = sha256_challenge(&verifier).await?;

    if let Some(st) = storage() {
        let _ = st.set_item(PKCE_VERIFIER_KEY, &verifier);
        let _ = st.set_item(PKCE_STATE_KEY, &state);
        let _ = st.set_item(PKCE_PROVIDER_KEY, provider.as_str());
    }

    let redirect = redirect_uri();
    let auth_url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        provider.auth_endpoint(),
        url_encode_component(client_id),
        url_encode_component(&redirect),
        url_encode_component(provider.scope()),
        url_encode_component(&state),
        url_encode_component(&challenge),
    );

    let win = web_sys::window().ok_or("No browser window")?;
    let popup = win.open_with_url_and_target_and_features(
        &auth_url,
        "pdf_studio_cloud_oauth",
        "width=520,height=660,menubar=no,toolbar=no,status=no",
    );

    match popup {
        Ok(Some(_)) => Ok(format!("Opened {} sign-in window…", provider.display_name())),
        _ => {
            // Popup blocked — fall back to same-tab redirect.
            let _ = win.location().set_href(&auth_url);
            Ok(format!("Redirecting to {}…", provider.display_name()))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn start_pkce_connect(provider: CloudProvider) -> Result<String, String> {
    Err(format!(
        "{} linking is only available in the browser.",
        provider.display_name()
    ))
}

#[cfg(target_arch = "wasm32")]
async fn exchange_code_for_token(
    provider: CloudProvider,
    code: &str,
    verifier: &str,
) -> Result<CloudConnection, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let client_id = provider_client_id(provider);
    if client_id.is_empty() {
        return Err(format!("Missing {}.", provider.env_var_name()));
    }
    let redirect = redirect_uri();
    let body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        url_encode_component(code),
        url_encode_component(&redirect),
        url_encode_component(client_id),
        url_encode_component(verifier),
    );

    let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
    let _ = headers.set("Content-Type", "application/x-www-form-urlencoded");
    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    opts.set_headers(&headers);
    opts.set_body(&wasm_bindgen::JsValue::from_str(&body));

    let win = web_sys::window().ok_or("No browser window")?;
    let resp_val = JsFuture::from(win.fetch_with_str_and_init(provider.token_endpoint(), &opts))
        .await
        .map_err(|_| format!("Network error contacting {}", provider.display_name()))?;
    let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid response")?;
    let text = JsFuture::from(resp.text().map_err(|_| "Failed reading response")?)
        .await
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();

    if !resp.ok() {
        return Err(format!(
            "{} token exchange failed ({}).",
            provider.display_name(),
            resp.status()
        ));
    }

    let val: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "Invalid token JSON response")?;
    let access_token = val
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("Missing access_token in response")?
        .to_string();
    let expires_in_sec = val
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(3600);
    let refresh_token = val
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(String::from);

    let conn = CloudConnection {
        provider,
        access_token,
        expires_at_ms: now_ms().saturating_add(expires_in_sec * 1000),
        refresh_token,
    };
    save_connection(&conn);
    Ok(conn)
}

/// Checks current URL for an OAuth2 `?code=&state=` callback and completes PKCE exchange.
#[cfg(target_arch = "wasm32")]
pub async fn try_complete_oauth_redirect() -> Option<Result<CloudProvider, String>> {
    let win = web_sys::window()?;
    let search = win.location().search().ok()?;
    if !search.contains("code=") {
        return None;
    }
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    let code = params.get("code")?;
    let state = params.get("state").unwrap_or_default();

    let st = storage()?;
    let saved_state = st.get_item(PKCE_STATE_KEY).ok().flatten().unwrap_or_default();
    let verifier = st.get_item(PKCE_VERIFIER_KEY).ok().flatten().unwrap_or_default();
    let prov_raw = st.get_item(PKCE_PROVIDER_KEY).ok().flatten().unwrap_or_default();

    let _ = st.remove_item(PKCE_STATE_KEY);
    let _ = st.remove_item(PKCE_VERIFIER_KEY);
    let _ = st.remove_item(PKCE_PROVIDER_KEY);

    if let Ok(history) = win.history() {
        let clean = redirect_uri();
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&clean));
    }

    let provider = match CloudProvider::from_str_id(&prov_raw) {
        Some(p) => p,
        None => return Some(Err("Unknown OAuth provider in callback.".to_string())),
    };
    if saved_state.is_empty() || state != saved_state {
        return Some(Err("OAuth state mismatch — please try connecting again.".to_string()));
    }
    if verifier.is_empty() {
        return Some(Err("Missing PKCE verifier — please try connecting again.".to_string()));
    }

    Some(
        exchange_code_for_token(provider, &code, &verifier)
            .await
            .map(|_| provider),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn try_complete_oauth_redirect() -> Option<Result<CloudProvider, String>> {
    None
}

#[cfg(target_arch = "wasm32")]
fn require_token(provider: CloudProvider) -> Result<String, String> {
    let Some(conn) = load_connection(provider) else {
        return Err(format!("{} is not connected.", provider.display_name()));
    };
    if conn.is_expired(now_ms()) {
        disconnect_provider(provider);
        return Err(format!(
            "{} session expired. Please reconnect.",
            provider.display_name()
        ));
    }
    Ok(conn.access_token)
}

#[cfg(target_arch = "wasm32")]
pub async fn upload_backup(provider: CloudProvider, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let token = require_token(provider)?;
    let win = web_sys::window().ok_or("No browser window")?;

    match provider {
        CloudProvider::OneDrive => {
            let url = format!(
                "https://graph.microsoft.com/v1.0/me/drive/special/approot:/{BACKUP_FILENAME}:/content"
            );
            let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
            let _ = headers.set("Authorization", &format!("Bearer {token}"));
            let _ = headers.set("Content-Type", "application/zip");
            let opts = web_sys::RequestInit::new();
            opts.set_method("PUT");
            opts.set_headers(&headers);
            let body = js_sys::Uint8Array::from(bytes);
            opts.set_body(&body);
            let resp_val = JsFuture::from(win.fetch_with_str_and_init(&url, &opts))
                .await
                .map_err(|_| "Network error uploading to OneDrive.")?;
            let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid response")?;
            if resp.status() == 401 {
                disconnect_provider(provider);
                return Err("OneDrive session expired (401). Please reconnect.".to_string());
            }
            if !resp.ok() {
                return Err(format!("OneDrive upload failed ({}).", resp.status()));
            }
            Ok(())
        }
        CloudProvider::GoogleDrive => {
            let existing_id = storage()
                .and_then(|st| st.get_item(GDRIVE_FILE_ID_KEY).ok().flatten())
                .filter(|s| !s.is_empty());
            let (url, method) = if let Some(ref fid) = existing_id {
                (
                    format!("https://www.googleapis.com/upload/drive/v3/files/{fid}?uploadType=media"),
                    "PATCH",
                )
            } else {
                (
                    "https://www.googleapis.com/upload/drive/v3/files?uploadType=media".to_string(),
                    "POST",
                )
            };
            let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
            let _ = headers.set("Authorization", &format!("Bearer {token}"));
            let _ = headers.set("Content-Type", "application/zip");
            let opts = web_sys::RequestInit::new();
            opts.set_method(method);
            opts.set_headers(&headers);
            let body = js_sys::Uint8Array::from(bytes);
            opts.set_body(&body);
            let resp_val = JsFuture::from(win.fetch_with_str_and_init(&url, &opts))
                .await
                .map_err(|_| "Network error uploading to Google Drive.")?;
            let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid response")?;
            if resp.status() == 401 {
                disconnect_provider(provider);
                return Err("Google Drive session expired (401). Please reconnect.".to_string());
            }
            if !resp.ok() {
                return Err(format!("Google Drive upload failed ({}).", resp.status()));
            }
            if existing_id.is_none() {
                if let Ok(text_js) = JsFuture::from(resp.text().map_err(|_| "Read error")?).await {
                    if let Some(text) = text_js.as_string() {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                            if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                                if let Some(st) = storage() {
                                    let _ = st.set_item(GDRIVE_FILE_ID_KEY, id);
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn upload_backup(provider: CloudProvider, _bytes: &[u8]) -> Result<(), String> {
    Err(format!(
        "{} upload is only available in the browser.",
        provider.display_name()
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn download_backup(provider: CloudProvider) -> Result<Vec<u8>, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let token = require_token(provider)?;
    let win = web_sys::window().ok_or("No browser window")?;

    let url = match provider {
        CloudProvider::OneDrive => format!(
            "https://graph.microsoft.com/v1.0/me/drive/special/approot:/{BACKUP_FILENAME}:/content"
        ),
        CloudProvider::GoogleDrive => {
            let fid = storage()
                .and_then(|st| st.get_item(GDRIVE_FILE_ID_KEY).ok().flatten())
                .filter(|s| !s.is_empty())
                .ok_or("No Google Drive backup found yet. Sync a backup first.")?;
            format!("https://www.googleapis.com/drive/v3/files/{fid}?alt=media")
        }
    };

    let headers = web_sys::Headers::new().map_err(|_| "Headers error")?;
    let _ = headers.set("Authorization", &format!("Bearer {token}"));
    let opts = web_sys::RequestInit::new();
    opts.set_method("GET");
    opts.set_headers(&headers);

    let resp_val = JsFuture::from(win.fetch_with_str_and_init(&url, &opts))
        .await
        .map_err(|_| format!("Network error downloading from {}.", provider.display_name()))?;
    let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid response")?;
    if resp.status() == 401 {
        disconnect_provider(provider);
        return Err(format!(
            "{} session expired (401). Please reconnect.",
            provider.display_name()
        ));
    }
    if resp.status() == 404 {
        return Err(format!(
            "No backup file found in {}. Sync a backup first.",
            provider.display_name()
        ));
    }
    if !resp.ok() {
        return Err(format!(
            "{} download failed ({}).",
            provider.display_name(),
            resp.status()
        ));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(|_| "Failed reading backup")?)
        .await
        .map_err(|_| "Failed reading backup buffer")?;
    let arr = js_sys::Uint8Array::new(&buf);
    let mut bytes = vec![0u8; arr.length() as usize];
    arr.copy_to(&mut bytes);
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn download_backup(provider: CloudProvider) -> Result<Vec<u8>, String> {
    Err(format!(
        "{} download is only available in the browser.",
        provider.display_name()
    ))
}
