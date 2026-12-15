//! Scoped WBPG cache. Page bytes, manifest and pending upload revisions commit together.
use super::{cloud_notebook_cache_key, get_wb_asset_bytes, storage_get, storage_remove, storage_set, WHITEBOARD_STORAGE_KEY};
use js_sys::{Array, Promise, Uint8Array};
use pdf_studio_core::whiteboard::{DeletedPageRecord, ElementKind, NotebookWorkspace, WhiteboardPage};
use pdf_studio_core::whiteboard_codec::{
    asset_reference, compress_page, compute_content_hash, decompress_page, extract_inline_assets,
    hydrate_asset_url, is_asset_hash, page_asset_refs, ChunkedNotebookManifest, PageChunkMeta,
};
use std::collections::{BTreeMap, HashSet};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen(inline_js = r#"
const stores = ['manifest','pages','assets','sync_queue'];
export async function wbStore(scope, op, args) {
    const db = await new Promise((resolve, reject) => {
        const req = indexedDB.open('pdf_studio_whiteboard_v2', 1);
        let blocked = false;
        req.onupgradeneeded = () => {
            for (const name of stores) if (!req.result.objectStoreNames.contains(name)) req.result.createObjectStore(name);
        };
        req.onblocked = () => { blocked = true; reject(new Error('Notebook database blocked')); };
        req.onerror = () => reject(req.error);
        req.onsuccess = () => blocked ? req.result.close() : resolve(req.result);
    });
    try {
        return await new Promise((resolve, reject) => {
            const write = ['commit','asset','enqueue','ack'].includes(op);
            const tx = db.transaction(stores, write ? 'readwrite' : 'readonly');
            let result;
            tx.oncomplete = () => resolve(result);
            tx.onabort = () => reject(tx.error || new Error('Notebook transaction aborted'));
            const store = name => tx.objectStore(name);
            const key = id => [scope,id];
            const queue = store('sync_queue');
            const enqueue = (id, revision) => queue.put({id, revision},key(id));
            const read = (req, fn) => { req.onsuccess = () => fn(req.result); };
            const asset = ([hash,mime,data,dirty]) => {
                read(store('assets').getKey(key(hash)), found => {
                    if (found === undefined) {
                        store('assets').add({mime,bytes:data},key(hash));
                        if (dirty) enqueue('asset:' + hash,hash);
                    }
                });
            };
            const [id,revision] = args;
            switch (op) {
                case 'manifest': read(store('manifest').get(key('current')), v => result = v); break;
                case 'page': read(store('pages').get(key(id)), v => result = v?.bytes); break;
                case 'loadAsset': read(store('assets').get(key(id)), v => result = v && [v.mime,v.bytes]); break;
                case 'asset': asset(args); break;
                case 'enqueue': enqueue(id,revision); break;
                case 'pending':
                    read(queue.getAll(IDBKeyRange.bound([scope],[scope,[]])), rows => {
                        result = rows.map(row => [row.id,row.revision]);
                    });
                    break;
                case 'ack':
                    read(queue.get(key(id)), row => {
                        if (row?.revision === revision) queue.delete(key(id));
                    });
                    break;
                case 'commit': {
                    const [previous,manifest,hash,pages,assets,removed,dirty] = args;
                    read(store('manifest').get(key('current')), current => {
                        if ((current ?? '') !== previous) { result = false; return; }
                        for (const entry of assets) asset(entry);
                        for (const [pageId,pageHash,bytes] of pages) {
                            store('pages').put({hash:pageHash,bytes},key(pageId));
                            if (dirty) enqueue('page:' + pageId,pageHash);
                        }
                        for (const pageId of removed) {
                            store('pages').delete(key(pageId));
                            queue.delete(key('page:' + pageId));
                        }
                        if (manifest !== previous) {
                            store('manifest').put(manifest,key('current'));
                            if (dirty) enqueue('manifest',hash);
                        }
                        result = true;
                    });
                    break;
                }
                default: tx.abort();
            }
        });
    } finally { db.close(); }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = wbStore)]
    fn transaction(scope: &str, operation: &str, args: &Array) -> Promise;
}

fn args(values: &[JsValue]) -> Array {
    let array = Array::new();
    for value in values { array.push(value); }
    array
}

async fn run(scope: &str, op: &str, values: &[JsValue]) -> Result<JsValue, String> {
    if scope.is_empty() { return Err("Missing notebook scope".into()); }
    JsFuture::from(transaction(scope, op, &args(values))).await
        .map_err(|e| format!("IndexedDB {op}: {e:?}"))
}

pub fn scope_for(uid: Option<&str>) -> String {
    match uid {
        Some(id) => format!("account:{id}"),
        None => "local".into(),
    }
}

fn legacy_key(scope: &str) -> Result<String, String> {
    if scope == "local" { return Ok(WHITEBOARD_STORAGE_KEY.into()); }
    scope.strip_prefix("account:").filter(|id| !id.is_empty()).map(cloud_notebook_cache_key)
        .ok_or_else(|| "Invalid notebook scope".into())
}

fn asset_args(hash: &str, mime: &str, data: &[u8], dirty: bool) -> Result<Array, String> {
    if data.is_empty() || compute_content_hash(data) != hash || mime.is_empty() {
        return Err("Invalid notebook asset".into());
    }
    Ok(args(&[hash.into(), mime.into(), Uint8Array::from(data).into(), dirty.into()]))
}

pub async fn idb_save_asset(scope: &str, hash: &str, data: &[u8], mime: &str, dirty: bool) -> Result<(), String> {
    let entry = asset_args(hash, mime, data, dirty)?;
    run(scope, "asset", &entry.to_vec()).await.map(|_| ())
}

pub async fn idb_load_asset(scope: &str, hash: &str) -> Result<Option<(String, Vec<u8>)>, String> {
    if !is_asset_hash(hash) { return Err("Invalid asset ID".into()); }
    let value = run(scope, "loadAsset", &[hash.into()]).await?;
    if value.is_undefined() { return Ok(None); }
    let pair = value.dyn_into::<Array>().map_err(|_| "Invalid asset record")?;
    let mime = pair.get(0).as_string().ok_or("Missing MIME type")?;
    let bytes = pair.get(1).dyn_into::<Uint8Array>().map_err(|_| "Invalid asset bytes")?.to_vec();
    if compute_content_hash(&bytes) != hash { return Err("Damaged asset".into()); }
    Ok(Some((mime, bytes)))
}

pub async fn idb_enqueue_dirty(scope: &str, id: &str, revision: &str) -> Result<(), String> {
    run(scope, "enqueue", &[id.into(), revision.into()]).await.map(|_| ())
}

/// A read is not an acknowledgement. A failed or interrupted upload stays pending.
pub async fn idb_take_dirty(scope: &str) -> Result<Vec<(String, String)>, String> {
    let rows = run(scope, "pending", &[]).await?;
    Array::from(&rows).iter().map(|row| {
        let pair = Array::from(&row);
        Ok((pair.get(0).as_string().ok_or("Missing queue key")?,
            pair.get(1).as_string().ok_or("Missing queue revision")?))
    }).collect()
}

pub async fn idb_ack_dirty(scope: &str, id: &str, revision: &str) -> Result<(), String> {
    run(scope, "ack", &[id.into(), revision.into()]).await.map(|_| ())
}

async fn manifest_snapshot(scope: &str) -> Result<(String, Option<ChunkedNotebookManifest>), String> {
    let raw = run(scope, "manifest", &[]).await?;
    if raw.is_undefined() { return Ok((String::new(), None)); }
    let json = raw.as_string().ok_or("Invalid manifest record")?;
    let manifest: ChunkedNotebookManifest = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if manifest.schema_version != 2 { return Err("Unsupported notebook version".into()); }
    Ok((json, Some(manifest)))
}

pub async fn idb_load_manifest(scope: &str) -> Result<Option<ChunkedNotebookManifest>, String> {
    manifest_snapshot(scope).await.map(|(_, manifest)| manifest)
}

pub async fn idb_load_page_chunk(scope: &str, id: &str, meta: &PageChunkMeta) -> Result<WhiteboardPage, String> {
    let data = run(scope, "page", &[id.into()]).await?;
    let bytes = data.dyn_into::<Uint8Array>().map_err(|_| "Missing page chunk")?.to_vec();
    decompress_page(id, meta, &bytes)
}

/// Preserve legacy IDs on the live canvas; only rewrite the copy going to disk.
async fn normalize_id(id: &mut Option<String>, assets: &mut BTreeMap<String, (String, Vec<u8>)>) -> Result<(), String> {
    let Some(old) = id.as_deref().filter(|v| !v.is_empty() && !is_asset_hash(v)) else { return Ok(()) };
    let (mime, bytes) = get_wb_asset_bytes(old).await.ok_or("Missing legacy media")?;
    let hash = compute_content_hash(&bytes);
    assets.entry(hash.clone()).or_insert((mime, bytes));
    *id = Some(hash);
    Ok(())
}

struct Batch {
    pages: Array,
    assets: Array,
    known: BTreeMap<String, String>,
    dirty: bool,
}

impl Batch {
    async fn idb_save_page_chunk(&mut self, source: &WhiteboardPage, old: Option<&PageChunkMeta>) -> Result<PageChunkMeta, String> {
        let mut page = source.clone();
        let mut binaries = BTreeMap::new();
        for (hash, bytes, mime) in extract_inline_assets(&mut page) {
            binaries.insert(hash, (mime, bytes));
        }
        for el in &mut page.elements {
            match &mut el.kind {
                ElementKind::Image { asset_id, data_url, .. } => {
                    if let Some((hash, _)) = asset_reference(data_url) {
                        *asset_id = Some(hash.to_owned());
                        data_url.clear();
                    }
                    normalize_id(asset_id, &mut binaries).await?;
                }
                ElementKind::PdfDocument { asset_id, cover_asset_id, pages, .. } => {
                    if let Some((hash, _)) = pages.first().and_then(|s| asset_reference(s)) {
                        *cover_asset_id = Some(hash.to_owned());
                    }
                    normalize_id(asset_id, &mut binaries).await?;
                    normalize_id(cover_asset_id, &mut binaries).await?;
                }
                ElementKind::FileCard { asset_id, .. } => normalize_id(asset_id, &mut binaries).await?,
                _ => {}
            }
        }
        let (mut meta, bytes) = compress_page(&page)?;
        for (hash, mime) in &mut meta.assets {
            if let Some(existing) = self.known.get(hash) {
                *mime = existing.clone();
                continue;
            }
            let (kind, data) = match binaries.remove(hash) {
                Some(asset) => asset,
                None => get_wb_asset_bytes(hash).await.ok_or("Missing imported asset")?,
            };
            self.assets.push(&asset_args(hash, &kind, &data, self.dirty)?);
            self.known.insert(hash.clone(), kind.clone());
            *mime = kind;
        }
        if old.is_none_or(|prev| prev.hash != meta.hash) {
            self.pages.push(&args(&[page.id.as_str().into(), meta.hash.as_str().into(),
                Uint8Array::from(bytes.as_slice()).into()]));
        } else if let Some(prev) = old {
            meta.byte_len = prev.byte_len;
        }
        Ok(meta)
    }

    async fn idb_save_manifest(self, scope: &str, previous: &str, manifest: &ChunkedNotebookManifest, removed: Array) -> Result<(), String> {
        let json = serde_json::to_string(manifest).map_err(|e| e.to_string())?;
        let hash = compute_content_hash(json.as_bytes());
        let ok = run(scope, "commit", &[previous.into(), json.into(), hash.into(), self.pages.into(),
            self.assets.into(), removed.into(), self.dirty.into()]).await?;
        if ok.as_bool() != Some(true) { return Err("Notebook changed concurrently; reload before retrying".into()); }
        Ok(())
    }
}

/// Pass an empty set for metadata-only edits. Missing and newly revised pages are always saved.
pub async fn save_workspace(scope: &str, ws: &NotebookWorkspace, changed: &HashSet<String>, dirty: bool) -> Result<(), String> {
    let key = legacy_key(scope)?;
    let marker = format!("{key}:fallback");
    match save_chunks(scope, ws, changed, dirty).await {
        Ok(()) => {
            storage_remove(&marker);
            storage_remove(&format!("{key}:recovery"));
            Ok(())
        }
        Err(err) if err.starts_with("IndexedDB") => {
            let json = serde_json::to_string(ws).map_err(|e| e.to_string())?;
            if storage_set(&format!("{key}:recovery"), &json) && storage_set(&marker, "2") { return Ok(()); }
            Err(err)
        }
        Err(err) => Err(err),
    }
}

async fn save_chunks(scope: &str, ws: &NotebookWorkspace, changed: &HashSet<String>, dirty: bool) -> Result<(), String> {
    let (previous, old) = manifest_snapshot(scope).await?;
    let retry_fallback = storage_get(&format!("{}:fallback", legacy_key(scope)?)).is_some();
    let mut hashes = old.map(|m| m.page_hashes).unwrap_or_default();
    let mut batch = Batch {
        pages: Array::new(), assets: Array::new(), dirty,
        known: hashes.values().flat_map(|m| m.assets.clone()).collect(),
    };
    let mut next = BTreeMap::new();
    for page in ws.pages.iter().chain(ws.deleted_pages.iter().map(|d| &d.page)) {
        let prior = hashes.remove(&page.id);
        let meta = match prior {
            Some(meta) if !retry_fallback && !changed.contains(&page.id) && meta.updated_at == page.updated_at => meta,
            other => batch.idb_save_page_chunk(page, other.as_ref()).await?,
        };
        next.insert(page.id.clone(), meta);
    }
    let manifest = ChunkedNotebookManifest::from_workspace(ws, next)?;
    let removed = Array::new();
    for id in hashes.keys() { removed.push(&JsValue::from_str(id)); }
    batch.idb_save_manifest(scope, &previous, &manifest, removed).await
}

/// Restore media only when a page is requested, not while loading manifest metadata.
pub async fn hydrate_page(scope: &str, page: &mut WhiteboardPage) -> Result<(), String> {
    for hash in page_asset_refs(page).keys() {
        let (mime, data) = idb_load_asset(scope, hash).await?.ok_or("Missing page asset")?;
        for el in &mut page.elements {
            if let ElementKind::PdfDocument { pages, .. } = &mut el.kind {
                for url in pages {
                    if asset_reference(url).is_some_and(|(id, _)| id == hash.as_str()) {
                        *url = hydrate_asset_url(url, &data)?;
                    }
                }
            }
        }
        super::WB_MEM_BYTES.with(|cache| cache.borrow_mut().insert(hash.clone(), mime, data));
    }
    Ok(())
}

// This marker tracks unconfirmed legacy uploads only. A v1 success must never
// acknowledge the independent page, asset or manifest revisions in sync_queue.
pub fn pending_upload(uid: &str) -> Option<String> {
    storage_get(&format!("{}:pending-upload", cloud_notebook_cache_key(uid)))
}

pub fn mark_upload(uid: &str, revision: &str) {
    let _ = storage_set(&format!("{}:pending-upload", cloud_notebook_cache_key(uid)), revision);
}

pub fn confirm_upload(uid: &str, revision: &str) {
    if pending_upload(uid).as_deref() == Some(revision) {
        storage_remove(&format!("{}:pending-upload", cloud_notebook_cache_key(uid)));
    }
}

pub async fn restore_or_migrate(scope: &str) -> Result<Option<NotebookWorkspace>, String> {
    let Some(mut ws) = load_workspace(scope).await? else { return Ok(None) };
    let key = legacy_key(scope)?;
    if storage_get(&format!("{key}:fallback")).is_some() || matches!(idb_load_manifest(scope).await, Ok(None)) {
        ws.normalize_hierarchy(&Default::default());
        save_workspace(scope, &ws, &HashSet::new(), scope != "local").await?;
    }
    Ok(Some(ws))
}

pub async fn load_workspace(scope: &str) -> Result<Option<NotebookWorkspace>, String> {
    let key = legacy_key(scope)?;
    let recovery = storage_get(&format!("{key}:fallback"));
    let source = if recovery.as_deref() == Some("2") { format!("{key}:recovery") } else { key.clone() };
    let fallback = || storage_get(&source).map(|raw| serde_json::from_str::<NotebookWorkspace>(&raw)
        .map_err(|e| e.to_string())).transpose();
    if storage_get(&format!("{key}:fallback")).is_some() { return fallback(); }
    let manifest = match idb_load_manifest(scope).await {
        Ok(Some(m)) => m,
        Ok(None) => return fallback(),
        Err(err) if err.starts_with("IndexedDB") => return fallback(),
        Err(err) => return Err(err),
    };
    let mut ws = NotebookWorkspace::fresh(manifest.updated_at);
    ws.folders = manifest.folders;
    ws.notebooks = manifest.notebooks.into_iter().map(|b| b.metadata).collect();
    ws.active_page_id = manifest.active_page_id;
    ws.quick_notes = manifest.quick_notes;
    ws.view_mode = manifest.view_mode;
    ws.zen_mode = manifest.zen_mode;
    ws.extensions = manifest.extensions;
    for id in manifest.page_ids {
        let meta = manifest.page_hashes.get(&id).ok_or("Missing page metadata")?;
        ws.pages.push(idb_load_page_chunk(scope, &id, meta).await?);
    }
    for t in manifest.tombstones {
        let meta = manifest.page_hashes.get(&t.page_id).ok_or("Missing deleted page metadata")?;
        ws.deleted_pages.push(DeletedPageRecord {
            page: idb_load_page_chunk(scope, &t.page_id, meta).await?,
            original_notebook_id: t.original_notebook_id,
            original_notebook_name: t.original_notebook_name,
            original_folder_id: t.original_folder_id,
            original_folder_name: t.original_folder_name,
            deleted_at: t.deleted_at,
        });
    }
    Ok(Some(ws))
}
