use super::*;
use pdf_studio_core::{whiteboard::{NotebookWorkspace, WhiteboardPage, ElementKind}, whiteboard_codec::*};
use std::collections::{BTreeMap, BTreeSet};
use wasm_bindgen::JsValue as Js;

const STORES: [&str;4] = ["manifest","pages","assets","sync_queue"];
thread_local! {
    static DB: RefCell<Option<Js>> = const { RefCell::new(None) };
    static CACHE: RefCell<HashMap<String, Snapshot>> = RefCell::new(HashMap::new());
}

fn method(obj:&Js, key:&str) -> Result<Function, Js> {
    Reflect::get(obj,&key.into())?.dyn_into()
}
async fn wait(obj:&Js, success:&str, failure:&str) -> Result<(),Js> {
    let mut timeout_id: Option<i32> = None;
    let p = Promise::new(&mut |resolve,reject| {
        if Reflect::set(obj,&success.into(),&resolve).is_err() || Reflect::set(obj,&failure.into(),&reject).is_err() {
            let _ = reject.call0(&Js::NULL);
            return;
        }
        if let Some(win) = web_sys::window() {
            let reject_timeout = reject.clone();
            let cb = Closure::once(move || {
                let _ = reject_timeout.call1(&Js::NULL, &Js::from_str("IndexedDB timed out"));
            });
            if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                5_000,
            ) {
                timeout_id = Some(id);
            }
            cb.forget();
        }
    });
    let res = JsFuture::from(p).await.map(|_| ());
    if let (Some(win), Some(id)) = (web_sys::window(), timeout_id) {
        win.clear_timeout_with_handle(id);
    }
    res
}
async fn open() -> Result<Js,Js> {
    if let Some(db)=DB.with(|d|d.borrow().clone()){return Ok(db)}
    let factory=Reflect::get(&js_sys::global(),&"indexedDB".into())?;
    let req=method(&factory,"open")?.call2(&factory,&"pdf_studio_whiteboard_v2".into(),&1.into())?;
    let r=req.clone();
    let upgrade=Closure::once(move || {
        if let Ok(db)=Reflect::get(&r,&"result".into()) {
            let names = Reflect::get(&db, &"objectStoreNames".into()).ok();
            let contains = names.as_ref().and_then(|n| method(n, "contains").ok());
            if let Ok(create)=method(&db,"createObjectStore") {
                for name in STORES {
                    let exists = names
                        .as_ref()
                        .zip(contains.as_ref())
                        .and_then(|(n, f)| f.call1(n, &name.into()).ok())
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !exists {
                        let _=create.call1(&db,&name.into());
                    }
                }
            }
        }
    });
    Reflect::set(&req,&"onupgradeneeded".into(),upgrade.as_ref())?;
    let mut blocked_timeout_id: Option<i32> = None;
    let p = Promise::new(&mut |resolve, reject| {
        if Reflect::set(&req, &"onsuccess".into(), &resolve).is_err()
            || Reflect::set(&req, &"onerror".into(), &reject).is_err()
            || Reflect::set(&req, &"onblocked".into(), &reject).is_err()
        {
            let _ = reject.call0(&Js::NULL);
            return;
        }
        if let Some(win) = web_sys::window() {
            let reject_timeout = reject.clone();
            let cb = Closure::once(move || {
                let _ = reject_timeout.call1(&Js::NULL, &Js::from_str("IndexedDB open timed out"));
            });
            if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                5_000,
            ) {
                blocked_timeout_id = Some(id);
            }
            cb.forget();
        }
    });
    let res = JsFuture::from(p).await;
    if let (Some(win), Some(id)) = (web_sys::window(), blocked_timeout_id) {
        win.clear_timeout_with_handle(id);
    }
    res?;
    let db=Reflect::get(&req,&"result".into())?;
    DB.with(|d|*d.borrow_mut()=Some(db.clone()));
    Ok(db)
}
fn store(tx:&Js,name:&str)->Result<Js,Js>{method(tx,"objectStore")?.call1(tx,&name.into())}
async fn read(name:&str,key:&str)->Result<Js,Js>{
    let db=open().await?;
    let tx=method(&db,"transaction")?.call1(&db,&name.into())?;
    let s=store(&tx,name)?;
    let req=method(&s,"get")?.call1(&s,&key.into())?;
    wait(&req,"onsuccess","onerror").await?;
    Reflect::get(&req,&"result".into())
}
type Batch=Vec<(&'static str,String,Js)>;
async fn commit(rows:Batch)->Result<(),Js>{
    let db=open().await?;
    let names=Array::new();
    for n in STORES {names.push(&n.into());}
    let tx=method(&db,"transaction")?.call2(&db,&names,&"readwrite".into())?;
    for (name,key,value) in rows {
        let result=store(&tx,name).and_then(|s|method(&s,"put")?.call2(&s,&value,&key.into()));
        if let Err(e)=result {let _=method(&tx,"abort")?.call0(&tx);return Err(e)}
    }
    wait(&tx,"oncomplete","onabort").await
}
fn binary(label:&str,bytes:&[u8])->Js {
    let row=Array::new(); row.push(&label.into()); row.push(&Uint8Array::from(bytes)); row.into()
}
pub async fn idb_save_asset(id:&str,mime:&str,bytes:&[u8])->bool {
    commit(vec![("assets",id.into(),binary(mime,bytes))]).await.is_ok()
}
pub async fn idb_load_asset(id:&str)->Option<(String,Vec<u8>)>{
    let row=read("assets",id).await.ok()?.dyn_into::<Array>().ok()?;
    let bytes=row.get(1).dyn_into::<Uint8Array>().ok()?.to_vec();
    if compute_content_hash(&bytes)!=id{return None}
    Some((row.get(0).as_string()?,bytes))
}
fn idb_save_page_chunk(rows:&mut Batch,uid:&str,id:&str,meta:&PageChunkMeta,bytes:&[u8]){
    rows.push(("pages",format!("{uid}:{id}"),binary(&meta.hash,bytes)));
}
pub async fn idb_cache_page_chunks(uid:&str,items:&[(String,PageChunkMeta,Vec<u8>)]){
    if items.is_empty(){return}
    let mut rows=Vec::with_capacity(items.len());
    for (id,meta,bytes) in items {
        idb_save_page_chunk(&mut rows,uid,id,meta,bytes);
    }
    let _=commit(rows).await;
}
pub async fn idb_load_page_chunk(uid:&str,id:&str,meta:&PageChunkMeta)->Option<Vec<u8>>{
    let row=read("pages",&format!("{uid}:{id}")).await.ok()?.dyn_into::<Array>().ok()?;
    if row.get(0).as_string()?!=meta.hash{return None}
    let bytes=row.get(1).dyn_into::<Uint8Array>().ok()?.to_vec();
    (compute_content_hash(&bytes)==meta.hash).then_some(bytes)
}
fn idb_save_manifest(rows:&mut Batch,uid:&str,m:&ChunkedNotebookManifest){
    rows.push(("manifest",format!("{uid}:current"),serde_json::to_string(m).unwrap().into()));
}
async fn idb_load_manifest(uid:&str)->Result<Option<ChunkedNotebookManifest>,String>{
    let v=read("manifest",&format!("{uid}:current")).await.map_err(|_|"IndexedDB unavailable")?;
    if v.is_undefined(){return Ok(None)}
    serde_json::from_str(&v.as_string().ok_or("Invalid manifest")?).map(Some).map_err(|e|e.to_string())
}
fn idb_enqueue_dirty(rows:&mut Batch,uid:&str,keys:&BTreeSet<String>){
    rows.push(("sync_queue",uid.into(),serde_json::to_string(keys).unwrap().into()));
}
async fn idb_take_dirty(uid:&str)->Result<BTreeSet<String>,String>{
    let v=read("sync_queue",uid).await.map_err(|_|"Cannot read sync queue")?;
    serde_json::from_str(&v.as_string().unwrap_or_else(||"[]".into())).map_err(|e|e.to_string())
}

pub fn pages(ws:&NotebookWorkspace)->impl Iterator<Item=&WhiteboardPage>{
    ws.pages.iter().chain(ws.deleted_pages.iter().map(|r|&r.page))
}
pub fn refs(page:&WhiteboardPage)->BTreeSet<String>{
    let mut ids=BTreeSet::new();
    for el in &page.elements {
        match &el.kind {
            ElementKind::PdfDocument{asset_id,cover_asset_id,pages,..}=>{
                ids.extend(asset_id.iter().chain(cover_asset_id).cloned());
                ids.extend(pages.iter().filter_map(|s|s.strip_prefix("wb:").map(str::to_owned)));
            }
            ElementKind::Image{asset_id,..}|ElementKind::FileCard{asset_id,..}=>ids.extend(asset_id.iter().cloned()),
            _=>{}
        }
    }
    ids.retain(|s|!s.is_empty()); ids
}
#[derive(Default)]
struct Snapshot {
    pages:HashMap<String,(WhiteboardPage,PageChunkMeta)>,
    dirty:BTreeSet<String>,
    generation:u64,
}
pub fn pack(page:&WhiteboardPage)->Result<(PageChunkMeta,Vec<u8>),String>{
    let bytes=gzip(&encode_page_chunk(page))?;
    let meta=PageChunkMeta{hash:compute_content_hash(&bytes),updated_at:page.updated_at,byte_len:bytes.len(),assets:refs(page)};
    Ok((meta,bytes))
}
pub fn unpack(id:&str,m:&PageChunkMeta,data:&[u8])->Result<WhiteboardPage,String>{
    if data.len()!=m.byte_len || compute_content_hash(data)!=m.hash{return Err("Page checksum mismatch".into())}
    let p=decode_page_chunk(&inflate(data)?)?;
    if p.id!=id || refs(&p)!=m.assets{return Err("Invalid page references".into())} Ok(p)
}
pub fn manifest(ws:&NotebookWorkspace,tombs:&HashMap<String,u64>)->ChunkedNotebookManifest{
    let mut metadata=NotebookWorkspace::fresh(ws.updated_at);
    metadata.schema_version=ws.schema_version;
    metadata.folders.clone_from(&ws.folders); metadata.notebooks.clone_from(&ws.notebooks);
    metadata.active_page_id.clone_from(&ws.active_page_id); metadata.quick_notes.clone_from(&ws.quick_notes);
    metadata.view_mode=ws.view_mode; metadata.zen_mode=ws.zen_mode; metadata.extensions.clone_from(&ws.extensions);
    for r in &ws.deleted_pages {
        metadata.deleted_pages.push(pdf_studio_core::whiteboard::DeletedPageRecord{
            page:WhiteboardPage::new(r.page.id.clone(),String::new(),0),deleted_at:r.deleted_at,
            original_folder_id:r.original_folder_id.clone(),original_folder_name:r.original_folder_name.clone(),
            original_notebook_id:r.original_notebook_id.clone(),original_notebook_name:r.original_notebook_name.clone(),
        });
    }
    ChunkedNotebookManifest{schema_version:2,updated_at:ws.updated_at,metadata,page_ids:ws.pages.iter().map(|p|p.id.clone()).collect(),page_hashes:BTreeMap::new(),tombstones:tombs.iter().map(|(k,v)|(k.clone(),*v)).collect()}
}
pub fn assemble(m:&ChunkedNotebookManifest,loaded:HashMap<String,WhiteboardPage>)->Result<NotebookWorkspace,String>{
    if m.schema_version!=2{return Err("Unsupported whiteboard version".into())}
    let mut ws=m.metadata.clone(); ws.pages.clear();
    for id in &m.page_ids {ws.pages.push(loaded.get(id).cloned().ok_or("Missing page")?);}
    for r in &mut ws.deleted_pages {r.page=loaded.get(&r.page.id).cloned().ok_or("Missing trash page")?;}
    Ok(ws)
}
pub async fn restore(uid:&str)->Result<Option<(NotebookWorkspace,HashMap<String,u64>,bool)>,String>{
    let m=match idb_load_manifest(uid).await {
        Ok(Some(m))=>m,
        Ok(None)=>return Ok(None),
        Err(e) if e=="IndexedDB unavailable"=>return Ok(None),
        Err(e)=>return Err(e),
    };
    let mut snapshot=Snapshot{dirty:idb_take_dirty(uid).await?,..Default::default()};
    let mut loaded=HashMap::new();
    for (id,meta) in &m.page_hashes {
        let data=idb_load_page_chunk(uid,id,meta).await.ok_or("Missing cached page")?;
        let page=unpack(id,meta,&data)?;
        snapshot.pages.insert(id.clone(),(page.clone(),meta.clone())); loaded.insert(id.clone(),page);
    }
    let ws=assemble(&m,loaded)?;
    let pending=!snapshot.dirty.is_empty();
    CACHE.with(|c|c.borrow_mut().insert(uid.to_owned(),snapshot));
    Ok(Some((ws,m.tombstones.into_iter().collect(),pending)))
}
pub async fn hydrate_workspace_pages_from_idb(ws: &mut NotebookWorkspace) {
    let mut uids: Vec<String> = CACHE.with(|c| c.borrow().keys().cloned().collect());
    if !uids.iter().any(|u| u.is_empty()) {
        uids.push(String::new());
    }
    let allowed_books: BTreeSet<String> = ws.notebooks.iter().map(|b| b.id.clone()).collect();
    let deleted_ids: BTreeSet<String> = ws.deleted_pages.iter().map(|r| r.page.id.clone()).collect();
    let mut existing_idx: HashMap<String, usize> = ws
        .pages
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.clone(), i))
        .collect();

    for uid in uids {
        let Ok(Some(m)) = idb_load_manifest(&uid).await else {
            continue;
        };
        for (pid, meta) in &m.page_hashes {
            if deleted_ids.contains(pid) {
                continue;
            }
            if let Some(&idx) = existing_idx.get(pid) {
                let current = &ws.pages[idx];
                if !current.elements.is_empty() && current.updated_at >= meta.updated_at {
                    continue;
                }
                if let Some(data) = idb_load_page_chunk(&uid, pid, meta).await {
                    if let Ok(page) = unpack(pid, meta, &data) {
                        if current.elements.is_empty() || page.updated_at > current.updated_at {
                            ws.pages[idx] = page;
                        }
                    }
                }
            } else if m.page_ids.iter().any(|id| id == pid) {
                if let Some(data) = idb_load_page_chunk(&uid, pid, meta).await {
                    if let Ok(page) = unpack(pid, meta, &data) {
                        let belongs = allowed_books.is_empty()
                            || page
                                .notebook_id
                                .as_deref()
                                .is_some_and(|bid| allowed_books.contains(bid));
                        if belongs {
                            let new_idx = ws.pages.len();
                            existing_idx.insert(page.id.clone(), new_idx);
                            ws.pages.push(page);
                        }
                    }
                }
            }
        }
    }
}

pub fn cached_meta(uid:&str,page:&WhiteboardPage)->Option<PageChunkMeta>{
    CACHE.with(|c|c.borrow().get(uid)?.pages.get(&page.id).filter(|(p,_)|p==page).map(|(_,m)|m.clone()))
}
pub fn save(uid:&str,ws:&NotebookWorkspace,tombs:&HashMap<String,u64>,dirty:bool){
    let mut m=manifest(ws,tombs);
    let mut rows=Vec::new();
    let generation=CACHE.with(|cache|{
        let mut map=cache.borrow_mut(); let s=map.entry(uid.to_owned()).or_default();
        s.generation+=1;
        if !dirty {s.dirty.clear()} else {s.dirty.insert("manifest".into());}
        for page in pages(ws){
            if let Some((prev,meta))=s.pages.get(&page.id) {
                if prev==page {m.page_hashes.insert(page.id.clone(),meta.clone());continue}
            }
            let mut clean=page.clone();
            for (id,data,mime) in extract_inline_assets(&mut clean){
                rows.push(("assets",id.clone(),binary(&mime,&data)));
            }
            let (meta,bytes)=pack(&clean).expect("in-memory gzip");
            if dirty {s.dirty.insert(page.id.clone());s.dirty.extend(meta.assets.iter().map(|id|format!("asset:{id}")));}
            idb_save_page_chunk(&mut rows,uid,&page.id,&meta,&bytes);
            m.page_hashes.insert(page.id.clone(),meta.clone());
            s.pages.insert(page.id.clone(),(page.clone(),meta));
        }
        s.pages.retain(|id,_|m.page_hashes.contains_key(id));
        idb_save_manifest(&mut rows,uid,&m); idb_enqueue_dirty(&mut rows,uid,&s.dirty);
        s.generation
    });
    let uid=uid.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if commit(rows).await.is_err(){
            CACHE.with(|cache|{
                let mut map=cache.borrow_mut();
                if let Some(s)=map.get_mut(&uid) {
                    if s.generation!=generation{return}
                    let loaded=s.pages.iter().map(|(id,(p,_))|(id.clone(),p.clone())).collect();
                    if let Ok(ws)=assemble(&m,loaded){
                        if uid.is_empty(){save_local_notebook(&ws)}else{save_cloud_cached_notebook(&uid,&ws)}
                    }
                    s.pages.clear();
                }
            });
        }
    });
}
