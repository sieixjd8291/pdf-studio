use super::*;
use crate::storage::{self, chunks as db};
use pdf_studio_core::{
    whiteboard::{merge_notebooks, ElementKind, NotebookWorkspace},
    whiteboard_codec::{
        compute_content_hash, gzip, inflate, is_hash, ChunkedNotebookManifest as Manifest,
    },
};
use wasm_bindgen::JsValue;

const INDEX: &str = "wb_v2/manifest.json.gz";
const CHUNK_CONCURRENCY: usize = 4;

thread_local! {
    static MANIFEST_HTTP_ETAG: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

enum ObjectFetch {
    Found { data: Vec<u8>, etag: Option<String> },
    NotModified,
    NotFound,
}

enum IndexFetch {
    Found(Manifest),
    NotModified,
    NotFound,
}

fn is_immutable_path(path: &str) -> bool {
    path.starts_with("wb_v2/pages/") || path.starts_with("wb_v2/assets/")
}

fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn page_path(id: &str, hash: &str) -> Result<String, String> {
    if !valid(id) || !is_hash(hash) {
        return Err("Invalid notebook page key".into());
    }
    // A failed or concurrent write must not invalidate the previous manifest.
    Ok(format!("wb_v2/pages/{id}-{hash}.bin.gz"))
}
pub(super) fn asset_path(id: &str) -> Result<String, String> {
    if !valid(id) {
        return Err("Invalid asset key".into());
    }
    Ok(if is_hash(id) {
        format!("wb_v2/assets/{id}.bin")
    } else {
        format!("wb_assets/{id}")
    })
}
async fn object_get(
    uid: &str,
    path: &str,
    if_none_match: Option<&str>,
) -> Result<ObjectFetch, String> {
    let (base, key) = resolve_supabase_config();
    if !valid(uid) || !is_supabase_configured(&base, &key) || !is_online() {
        return Err("Cloud unavailable".into());
    }
    let win = web_sys::window().ok_or("No window")?;
    let immutable = is_immutable_path(path);
    let (url, is_r2) = resolve_wb_storage_target(&base, uid, path);
    for attempt in 0..2 {
        if get_access_token().is_none() && get_refresh_token().is_some() {
            let _ = refresh_supabase_session().await;
        }
        let token = get_access_token().ok_or("Sign in to sync")?;
        let opts = web_sys::RequestInit::new();
        opts.set_method("GET");
        let cache_mode = if immutable { "force-cache" } else { "no-cache" };
        let _ = js_sys::Reflect::set(
            opts.as_ref(),
            &JsValue::from_str("cache"),
            &JsValue::from_str(cache_mode),
        );
        let headers = web_sys::Headers::new().map_err(|_| "Headers unavailable")?;
        if !is_r2 {
            headers
                .set("apikey", key.as_str())
                .map_err(|_| "Invalid headers")?;
        }
        headers
            .set("Authorization", &format!("Bearer {token}"))
            .map_err(|_| "Invalid headers")?;
        if let Some(etag) = if_none_match.filter(|s| !s.is_empty()) {
            headers
                .set("If-None-Match", etag)
                .map_err(|_| "Invalid etag header")?;
        }
        opts.set_headers(&headers);
        let resp = fetch_with_timeout(&win, &url, &opts, 30000).await?;
        let status = resp.status();
        if status == 304 {
            return Ok(ObjectFetch::NotModified);
        }
        if status == 404 {
            return Ok(ObjectFetch::NotFound);
        }
        if resp.ok() || status == 400 {
            let etag = resp.headers().get("etag").ok().flatten();
            let buf = JsFuture::from(resp.array_buffer().map_err(|_| "Missing response")?)
                .await
                .map_err(|_| "Incomplete response")?;
            let data = js_sys::Uint8Array::new(&buf).to_vec();
            if resp.ok() {
                return Ok(ObjectFetch::Found { data, etag });
            }
            if serde_json::from_slice::<serde_json::Value>(&data).is_ok_and(|e| {
                e["statusCode"] == "404" || e["statusCode"] == 404 || e["code"] == "NoSuchKey"
            }) {
                return Ok(ObjectFetch::NotFound);
            }
        }
        if attempt == 0 && matches!(status, 400 | 401 | 403) && get_refresh_token().is_some() {
            let _ = refresh_supabase_session().await;
            continue;
        }
        return Err(format!("Notebook storage HTTP {status}"));
    }
    Err("Session expired".into())
}
async fn object_put(uid: &str, path: &str, data: &[u8]) -> Result<(), String> {
    let (base, key) = resolve_supabase_config();
    if !valid(uid) || !is_supabase_configured(&base, &key) || !is_online() {
        return Err("Cloud unavailable".into());
    }
    let win = web_sys::window().ok_or("No window")?;
    let immutable = is_immutable_path(path);
    let (url, is_r2) = resolve_wb_storage_target(&base, uid, path);
    for attempt in 0..2 {
        if get_access_token().is_none() && get_refresh_token().is_some() {
            let _ = refresh_supabase_session().await;
        }
        let token = get_access_token().ok_or("Sign in to sync")?;
        let opts = web_sys::RequestInit::new();
        opts.set_method(if is_r2 { "PUT" } else { "POST" });
        opts.set_body(&js_sys::Uint8Array::from(data).into());
        let headers = web_sys::Headers::new().map_err(|_| "Headers unavailable")?;
        if !is_r2 {
            for (k, v) in [
                ("apikey", key.as_str()),
                ("cache-control", if immutable { "31536000" } else { "0" }),
                ("x-upsert", "true"),
            ] {
                headers.set(k, v).map_err(|_| "Invalid headers")?;
            }
        }
        let auth = format!("Bearer {token}");
        for (k, v) in [
            ("Authorization", auth.as_str()),
            ("Content-Type", "application/gzip"),
        ] {
            headers.set(k, v).map_err(|_| "Invalid headers")?;
        }
        opts.set_headers(&headers);
        let resp = fetch_with_timeout(&win, &url, &opts, 30000).await?;
        let status = resp.status();
        if resp.ok() {
            return Ok(());
        }
        if attempt == 0 && matches!(status, 400 | 401 | 403) && get_refresh_token().is_some() {
            let _ = refresh_supabase_session().await;
            continue;
        }
        return Err(format!("Notebook storage HTTP {status}"));
    }
    Err("Session expired".into())
}
async fn index_conditional(uid: &str, use_http_etag: bool) -> Result<IndexFetch, String> {
    let known_http_etag = if use_http_etag {
        MANIFEST_HTTP_ETAG.with(|m| m.borrow().get(uid).cloned())
    } else {
        None
    };
    let (data, etag) = match object_get(uid, INDEX, known_http_etag.as_deref()).await? {
        ObjectFetch::NotModified => return Ok(IndexFetch::NotModified),
        ObjectFetch::NotFound => {
            MANIFEST_HTTP_ETAG.with(|m| {
                m.borrow_mut().remove(uid);
            });
            return Ok(IndexFetch::NotFound);
        }
        ObjectFetch::Found { data, etag } => (data, etag),
    };
    let m: Manifest = serde_json::from_slice(&inflate(&data)?).map_err(|e| e.to_string())?;
    if m.schema_version != 2
        || !m.page_ids.iter().all(|id| m.page_hashes.contains_key(id))
        || !m
            .metadata
            .deleted_pages
            .iter()
            .all(|r| m.page_hashes.contains_key(&r.page.id))
    {
        return Err("Invalid notebook index".into());
    }
    if let Some(etag) = etag {
        MANIFEST_HTTP_ETAG.with(|map| {
            map.borrow_mut().insert(uid.to_string(), etag);
        });
    }
    Ok(IndexFetch::Found(m))
}
async fn load(uid: &str, m: &Manifest) -> Result<CloudNotebookPayload, String> {
    let mut loaded = HashMap::new();
    let mut missing = Vec::new();
    let entries: Vec<(String, String, pdf_studio_core::whiteboard_codec::PageChunkMeta)> = m
        .page_hashes
        .iter()
        .map(|(id, meta)| Ok((id.clone(), page_path(id, &meta.hash)?, meta.clone())))
        .collect::<Result<Vec<_>, String>>()?;

    for batch in entries.chunks(CHUNK_CONCURRENCY * 2) {
        let promises = js_sys::Array::new();
        for (id, _, meta) in batch {
            let uid_owned = uid.to_string();
            let id_owned = id.clone();
            let meta_owned = meta.clone();
            let p = wasm_bindgen_futures::future_to_promise(async move {
                match db::idb_load_page_chunk(&uid_owned, &id_owned, &meta_owned).await {
                    Some(bytes) => Ok(js_sys::Uint8Array::from(bytes.as_slice()).into()),
                    None => Ok(JsValue::NULL),
                }
            });
            promises.push(&p);
        }
        let all = JsFuture::from(js_sys::Promise::all(&promises))
            .await
            .map_err(|_| "Failed to read cached notebook pages".to_string())?;
        let arr = js_sys::Array::from(&all);
        for (idx, (id, path, meta)) in batch.iter().enumerate() {
            let val = arr.get(idx as u32);
            if val.is_null() || val.is_undefined() {
                missing.push((id.clone(), path.clone(), meta.clone()));
            } else {
                let bytes = js_sys::Uint8Array::new(&val).to_vec();
                loaded.insert(id.clone(), db::unpack(id, meta, &bytes)?);
            }
        }
    }
    let mut to_cache = Vec::with_capacity(missing.len());
    for batch in missing.chunks(CHUNK_CONCURRENCY) {
        let promises = js_sys::Array::new();
        for (_, path, _) in batch {
            let uid_owned = uid.to_string();
            let path_owned = path.clone();
            let p = wasm_bindgen_futures::future_to_promise(async move {
                match object_get(&uid_owned, &path_owned, None).await {
                    Ok(ObjectFetch::Found { data, .. }) => {
                        Ok(js_sys::Uint8Array::from(data.as_slice()).into())
                    }
                    Ok(ObjectFetch::NotFound | ObjectFetch::NotModified) => {
                        Err(JsValue::from_str("Missing remote page"))
                    }
                    Err(e) => Err(JsValue::from_str(&e)),
                }
            });
            promises.push(&p);
        }
        let all = JsFuture::from(js_sys::Promise::all(&promises))
            .await
            .map_err(|e| {
                e.as_string()
                    .unwrap_or_else(|| "Failed to fetch remote notebook pages".into())
            })?;
        let arr = js_sys::Array::from(&all);
        for (idx, (id, _, meta)) in batch.iter().enumerate() {
            let data = js_sys::Uint8Array::new(&arr.get(idx as u32)).to_vec();
            loaded.insert(id.clone(), db::unpack(id, meta, &data)?);
            to_cache.push((id.clone(), meta.clone(), data));
        }
    }
    if !to_cache.is_empty() {
        db::idb_cache_page_chunks(uid, &to_cache).await;
    }
    Ok(CloudNotebookPayload {
        notebook: db::assemble(m, loaded)?,
        tombstones: m.tombstones.clone().into_iter().collect(),
    })
}
async fn legacy(uid: &str) -> Result<Option<(CloudNotebookPayload, String)>, String> {
    let bytes = match object_get(uid, CLOUD_NOTEBOOK_FILE_ID, None).await? {
        ObjectFetch::Found { data, .. } => data,
        ObjectFetch::NotFound | ObjectFetch::NotModified => return Ok(None),
    };
    let etag = format!("legacy:{}", compute_content_hash(&bytes));
    let mut payload: CloudNotebookPayload =
        serde_json::from_str(&decode_maybe_gzipped(&bytes)).map_err(|e| e.to_string())?;
    storage::offload_notebook_media_in_place(&mut payload.notebook);
    Ok(Some((payload, etag)))
}
async fn migrate_local_ids(ws: &mut NotebookWorkspace) {
    let mut remap = HashMap::new();
    for id in db::pages(ws)
        .flat_map(db::refs)
        .filter(|id| !is_hash(id))
        .collect::<HashSet<_>>()
    {
        // Only migrate legacy assets already cached locally so sync never stalls
        // downloading every historical media blob from Supabase.
        let Some((mime, data)) = storage::get_wb_asset_bytes(&id).await else {
            continue;
        };
        let hash = compute_content_hash(&data);
        storage::cache_wb_asset_bytes(&hash, &mime, data);
        remap.insert(id, hash);
    }
    if remap.is_empty() {
        return;
    }
    let replace = |field: &mut Option<String>| {
        if let Some(hash) = field.as_ref().and_then(|id| remap.get(id)) {
            *field = Some(hash.clone())
        }
    };
    for page in ws
        .pages
        .iter_mut()
        .chain(ws.deleted_pages.iter_mut().map(|r| &mut r.page))
    {
        for el in &mut page.elements {
            match &mut el.kind {
                ElementKind::Image { asset_id, .. } | ElementKind::FileCard { asset_id, .. } => {
                    replace(asset_id)
                }
                ElementKind::PdfDocument {
                    asset_id,
                    cover_asset_id,
                    pages,
                    ..
                } => {
                    replace(asset_id);
                    replace(cover_asset_id);
                    for url in pages {
                        if let Some(hash) = url.strip_prefix("wb:").and_then(|id| remap.get(id)) {
                            *url = format!("wb:{hash}");
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
fn tag(m: &Manifest) -> Result<String, String> {
    Ok(compute_content_hash(
        &serde_json::to_vec(m).map_err(|e| e.to_string())?,
    ))
}
pub(super) async fn pull_whiteboard_chunks_from_cloud(
    uid: &str,
    known: Option<&str>,
) -> Result<CloudNotebookFetch, String> {
    let m = match index_conditional(uid, known.is_some()).await? {
        IndexFetch::NotModified => return Ok(CloudNotebookFetch::NotModified),
        IndexFetch::Found(m) => m,
        IndexFetch::NotFound => {
            let Some((old, etag)) = legacy(uid).await? else {
                return Ok(CloudNotebookFetch::NotFound);
            };
            if known == Some(etag.as_str()) {
                return Ok(CloudNotebookFetch::NotModified);
            }
            return Ok(CloudNotebookFetch::Updated {
                notebook: old.notebook,
                tombstones: old.tombstones,
                etag: Some(etag),
            });
        }
    };
    let etag = tag(&m)?;
    if known == Some(etag.as_str()) {
        return Ok(CloudNotebookFetch::NotModified);
    }
    let payload = load(uid, &m).await?;
    Ok(CloudNotebookFetch::Updated {
        notebook: payload.notebook,
        tombstones: payload.tombstones,
        etag: Some(etag),
    })
}
pub(super) async fn sync_whiteboard_chunks_to_cloud(
    uid: &str,
    mut local: CloudNotebookPayload,
    known: Option<&str>,
) -> Result<CloudNotebookSaveOutcome, String> {
    let mut did_merge_remote = false;
    for attempt in 0..3 {
        let (base, skip_remote_load) = match index_conditional(uid, attempt == 0 && known.is_some()).await? {
            IndexFetch::NotModified => (None, true),
            IndexFetch::NotFound => (None, false),
            IndexFetch::Found(m) => {
                let matches_known = attempt == 0 && known == Some(tag(&m)?.as_str());
                (Some(m), matches_known)
            }
        };
        let remote = match &base {
            Some(_) if skip_remote_load => None,
            Some(m) => Some(load(uid, m).await?),
            None if skip_remote_load => None,
            None => legacy(uid).await?.map(|(payload, _)| payload),
        };
        if let Some(remote) = remote {
            let mut tombs_changed = false;
            for (id, ts) in remote.tombstones {
                let v = local.tombstones.entry(id).or_default();
                if ts > *v {
                    *v = ts;
                    tombs_changed = true;
                }
            }
            let pages_already_match = !tombs_changed
                && remote.notebook.updated_at <= local.notebook.updated_at
                && remote.notebook.pages.len() == local.notebook.pages.len()
                && remote.notebook.deleted_pages.len() == local.notebook.deleted_pages.len()
                && remote.notebook.folders == local.notebook.folders
                && remote.notebook.notebooks == local.notebook.notebooks
                && remote.notebook.quick_notes == local.notebook.quick_notes
                && remote.notebook.pages.iter().all(|rp| {
                    local
                        .notebook
                        .pages
                        .iter()
                        .find(|lp| lp.id == rp.id)
                        .is_some_and(|lp| {
                            lp.updated_at >= rp.updated_at && lp.elements.len() == rp.elements.len()
                        })
                });
            if !pages_already_match {
                let merged = merge_notebooks(&local.notebook, &remote.notebook, &local.tombstones);
                if tombs_changed || merged != local.notebook {
                    did_merge_remote = true;
                }
                local.notebook = merged;
            }
        }
        yield_to_frame().await;
        if !is_online() {
            return Err("Offline — saved locally.".into());
        }
        let ws = &mut local.notebook;
        storage::offload_notebook_media_in_place(ws);
        migrate_local_ids(ws).await;
        let mut m = db::manifest(ws, &local.tombstones);
        // Monotonic manifest timestamp: never publish a manifest older than the
        // remote one (e.g. device clock skew) — remote devices compare manifest
        // content hashes, so an older timestamp would look like no change.
        if let Some(b) = &base {
            m.updated_at = m.updated_at.max(b.updated_at);
        }
        let mut changes = Vec::new();
        for page in db::pages(ws) {
            let previous = base.as_ref().and_then(|b| b.page_hashes.get(&page.id));
            let cached = db::cached_meta(uid, page);
            let meta = match cached {
                Some(meta) if Some(&meta) == previous => meta,
                _ => {
                    yield_to_frame().await;
                    if !is_online() {
                        return Err("Offline — saved locally.".into());
                    }
                    let (meta, data) = db::pack(page)?;
                    if Some(&meta) != previous {
                        changes.push((page_path(&page.id, &meta.hash)?, data));
                    }
                    meta
                }
            };
            m.page_hashes.insert(page.id.clone(), meta);
        }
        let known_assets: HashSet<_> = base
            .iter()
            .flat_map(|b| b.page_hashes.values())
            .flat_map(|p| p.assets.iter())
            .collect();
        for id in m
            .page_hashes
            .values()
            .flat_map(|p| p.assets.iter())
            .collect::<HashSet<_>>()
        {
            if known_assets.contains(id) {
                continue;
            }
            if let Some((mime, bytes)) = storage::get_wb_asset_bytes(id).await {
                if is_hash(id) && compute_content_hash(&bytes) != *id {
                    return Err("Media checksum mismatch".into());
                }
                upload_wb_asset_bytes(uid, id, &mime, &bytes).await?;
            }
        }
        for batch in changes.chunks(CHUNK_CONCURRENCY) {
            let promises = js_sys::Array::new();
            for (path, data) in batch {
                let uid_owned = uid.to_string();
                let path_owned = path.clone();
                let data_owned = data.clone();
                let p = wasm_bindgen_futures::future_to_promise(async move {
                    match object_put(&uid_owned, &path_owned, &data_owned).await {
                        Ok(_) => Ok(JsValue::UNDEFINED),
                        Err(e) => Err(JsValue::from_str(&e)),
                    }
                });
                promises.push(&p);
            }
            JsFuture::from(js_sys::Promise::all(&promises))
                .await
                .map_err(|e| {
                    e.as_string()
                        .unwrap_or_else(|| "Failed to upload notebook page chunks".into())
                })?;
        }
        let new_etag = tag(&m)?;
        if base.as_ref() != Some(&m) {
            let unchanged = match index_conditional(uid, base.is_some()).await? {
                IndexFetch::NotModified => base.is_some(),
                IndexFetch::NotFound => base.is_none(),
                IndexFetch::Found(latest) => base.as_ref() == Some(&latest),
            };
            if !unchanged {
                continue;
            }
            yield_to_frame().await;
            if !is_online() {
                return Err("Offline — saved locally.".into());
            }
            let data = gzip(&serde_json::to_vec(&m).map_err(|e| e.to_string())?)?;
            object_put(uid, INDEX, &data).await?;
            MANIFEST_HTTP_ETAG.with(|map| {
                map.borrow_mut().remove(uid);
            });
            notify_whiteboard_realtime(uid, m.updated_at, Some(&new_etag));
        }
        set_last_notebook_etag(uid, new_etag.clone());
        return Ok(CloudNotebookSaveOutcome {
            merged_remote: if did_merge_remote {
                Some((local.notebook, local.tombstones))
            } else {
                None
            },
            etag: Some(new_etag),
        });
    }
    Err("Notebook changed during sync; retrying later".into())
}
