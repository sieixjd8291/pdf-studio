use super::*;
use crate::pdf_interop::{ExtractedPageText, OpenedPdfInfo, PdfOutlineEntry};
use js_sys::{Array, Uint8Array};
use pdf_studio_core::question_detector::TextItemBounds;
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
};
use web_sys::Blob;

const CDN_BASE: &str = "https://cdn.jsdelivr.net/npm/pdfjs-dist@4.10.38";
const MAX_CACHED_RENDER_PAGES: usize = 8;
const MAX_CACHED_RENDER_BYTES: usize = 12 * 1024 * 1024;

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct RenderCacheKey {
    handle: u32,
    page_number: u32,
    scale_x100: u32,
    max_edge: u32,
    quality_x100: u32,
}

#[derive(Default)]
struct RenderLruCache {
    entries: HashMap<RenderCacheKey, Vec<u8>>,
    order: VecDeque<RenderCacheKey>,
    total_bytes: usize,
}

impl RenderLruCache {
    fn get(&mut self, key: &RenderCacheKey) -> Option<Vec<u8>> {
        let bytes = self.entries.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(*key);
        Some(bytes)
    }

    fn insert(&mut self, key: RenderCacheKey, bytes: Vec<u8>) {
        if bytes.len() > MAX_CACHED_RENDER_BYTES / 2 {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        }
        while self.entries.len() >= MAX_CACHED_RENDER_PAGES
            || self.total_bytes.saturating_add(bytes.len()) > MAX_CACHED_RENDER_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes.len());
        self.entries.insert(key, bytes);
        self.order.push_back(key);
    }

    fn clear_handle(&mut self, handle: u32) {
        self.order.retain(|k| k.handle != handle);
        let mut removed = 0usize;
        self.entries.retain(|k, v| {
            if k.handle == handle {
                removed = removed.saturating_add(v.len());
                false
            } else {
                true
            }
        });
        self.total_bytes = self.total_bytes.saturating_sub(removed);
    }

    fn clear_all(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }
}

thread_local! {
    static MODULE: RefCell<Option<Promise>> = const { RefCell::new(None) };
    static DOCUMENTS: RefCell<HashMap<u32, JsValue>> = RefCell::new(HashMap::new());
    static DOCUMENT_URLS: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
    static NEXT_HANDLE: Cell<u32> = const { Cell::new(1) };
    static RENDER_CACHE: RefCell<RenderLruCache> = RefCell::new(RenderLruCache::default());
}

fn cleanup_page(page: &JsValue) {
    if let Ok(cleanup) = method(page, "cleanup") {
        let _ = cleanup.call0(page);
    }
}

pub(crate) fn clear_render_cache() {
    RENDER_CACHE.with(|cache| cache.borrow_mut().clear_all());
}

async fn module() -> JsResult<JsValue> {
    load_once(&MODULE, async {
        let module = JsFuture::from(import_module(&format!("{CDN_BASE}/build/pdf.min.mjs"))).await?;
        set(
            &get(&module, "GlobalWorkerOptions")?,
            "workerSrc",
            &JsValue::from_str(&format!("{CDN_BASE}/build/pdf.worker.min.mjs")),
        )?;
        Ok(module)
    })
    .await
}

fn message(error: JsValue) -> String {
    get(&error, "message")
        .ok()
        .and_then(|value| value.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

fn document(handle: u32) -> JsResult<JsValue> {
    DOCUMENTS
        .with(|docs| docs.borrow().get(&handle).cloned())
        .ok_or_else(|| JsValue::from_str("PDF handle closed"))
}

async fn page(doc: &JsValue, number: u32) -> JsResult<JsValue> {
    resolve(method(doc, "getPage")?.call1(doc, &JsValue::from(number))?).await
}

fn viewport(page: &JsValue, scale: f64) -> JsResult<JsValue> {
    let settings = options(&[("scale", &JsValue::from_f64(scale))])?;
    method(page, "getViewport")?.call1(page, &settings)
}

async fn outline_page(doc: &JsValue, item: &JsValue) -> JsResult<u32> {
    let dest = get(item, "dest")?;
    let dest = if dest.is_string() {
        resolve(method(doc, "getDestination")?.call1(doc, &dest)?).await?
    } else {
        dest
    };
    let reference = dest.dyn_into::<Array>()?.get(0);
    if !reference.is_truthy() {
        return Ok(0);
    }
    let index = resolve(method(doc, "getPageIndex")?.call1(doc, &reference)?).await?;
    Ok(index.as_f64().map_or(0, |n| n as u32 + 1))
}

async fn outlines(doc: &JsValue, items: &Array, depth: u32, out: &mut Vec<PdfOutlineEntry>) {
    for item in items.iter() {
        let page_number = outline_page(doc, &item).await.unwrap_or(0);
        if let Some(title) = get(&item, "title").ok().and_then(|v| v.as_string()) {
            if !title.is_empty() && page_number > 0 {
                out.push(PdfOutlineEntry {
                    title: title.trim().into(),
                    page_number,
                    depth,
                });
            }
        }
        if depth == 0 {
            if let Some(children) = get(&item, "items").ok().and_then(|v| v.dyn_into::<Array>().ok()) {
                Box::pin(outlines(doc, &children, depth + 1, out)).await;
            }
        }
    }
}

async fn load_document(data: Uint8Array) -> JsResult<JsValue> {
    let lib = module().await?;
    let settings = options(&[
        ("data", &data),
        ("cMapUrl", &JsValue::from_str(&format!("{CDN_BASE}/cmaps/"))),
        ("cMapPacked", &JsValue::TRUE),
        ("standardFontDataUrl", &JsValue::from_str(&format!("{CDN_BASE}/standard_fonts/"))),
        ("wasmUrl", &JsValue::from_str(&format!("{CDN_BASE}/wasm/"))),
    ])?;
    let task = method(&lib, "getDocument")?.call1(&lib, &settings)?;
    resolve(get(&task, "promise")?).await
}

fn register_document(doc: JsValue) -> JsResult<(u32, u32)> {
    let num_pages = number(&doc, "numPages")? as u32;
    let handle = NEXT_HANDLE.with(|next| {
        let handle = next.get();
        next.set(handle.wrapping_add(1));
        handle
    });
    DOCUMENTS.with(|docs| docs.borrow_mut().insert(handle, doc));
    Ok((handle, num_pages))
}

async fn load_document_from_url(url: &str) -> JsResult<JsValue> {
    let lib = module().await?;
    let settings = options(&[
        ("url", &JsValue::from_str(url)),
        ("cMapUrl", &JsValue::from_str(&format!("{CDN_BASE}/cmaps/"))),
        ("cMapPacked", &JsValue::TRUE),
        ("standardFontDataUrl", &JsValue::from_str(&format!("{CDN_BASE}/standard_fonts/"))),
        ("wasmUrl", &JsValue::from_str(&format!("{CDN_BASE}/wasm/"))),
    ])?;
    let task = method(&lib, "getDocument")?.call1(&lib, &settings)?;
    resolve(get(&task, "promise")?).await
}

pub(in crate::pdf_interop) async fn open_raster_document(
    data: Uint8Array,
) -> Result<(u32, u32), String> {
    let doc = load_document(data).await.map_err(message)?;
    register_document(doc).map_err(message)
}

pub(in crate::pdf_interop) async fn open_raster_file_document(
    file: &web_sys::File,
) -> Result<(u32, u32), String> {
    // Load PDF bytes directly into memory for files <= 64 MB so PDF.js retains full
    // multi-page random access (pages 2..=N) without blob-URL range/fetch failures.
    if file.size() <= 64.0 * 1024.0 * 1024.0 {
        if let Ok(buf) = JsFuture::from(file.array_buffer()).await {
            let bytes = Uint8Array::new(&buf);
            if let Ok(doc) = load_document(bytes).await {
                return register_document(doc).map_err(message);
            }
        }
    }
    let url = web_sys::Url::create_object_url_with_blob(file).map_err(message)?;
    match load_document_from_url(&url).await {
        Ok(doc) => match register_document(doc) {
            Ok((handle, num_pages)) => {
                DOCUMENT_URLS.with(|urls| urls.borrow_mut().insert(handle, url));
                Ok((handle, num_pages))
            }
            Err(err) => {
                let _ = web_sys::Url::revoke_object_url(&url);
                Err(message(err))
            }
        },
        Err(err) => {
            let _ = web_sys::Url::revoke_object_url(&url);
            Err(message(err))
        }
    }
}

pub(in crate::pdf_interop) async fn open_document(bytes: &[u8]) -> Result<OpenedPdfInfo, String> {
    async fn open(bytes: &[u8]) -> JsResult<OpenedPdfInfo> {
        let doc = load_document(Uint8Array::from(bytes)).await?;
        let mut entries = Vec::new();
        if let Ok(result) = async { resolve(method(&doc, "getOutline")?.call0(&doc)?).await }.await {
            if let Ok(raw) = result.dyn_into::<Array>() {
                outlines(&doc, &raw, 0, &mut entries).await;
            }
        }
        let (base_width, base_height) = async {
            let p1 = page(&doc, 1).await?;
            let vp = viewport(&p1, 1.0)?;
            let dims = (number(&vp, "width")?, number(&vp, "height")?);
            cleanup_page(&p1);
            Ok::<_, JsValue>(dims)
        }
        .await
        .unwrap_or((612.0, 792.0));
        let (handle, num_pages) = register_document(doc)?;
        Ok(OpenedPdfInfo { handle, num_pages, base_width, base_height, outlines: entries })
    }
    open(bytes).await.map_err(message)
}

pub(in crate::pdf_interop) async fn cleanup_document(handle: u32) {
    let Ok(doc) = document(handle) else {
        return;
    };
    let _ = async {
        resolve(method(&doc, "cleanup")?.call0(&doc)?).await
    }
    .await;
}

pub(in crate::pdf_interop) fn close_document(handle: u32) {
    RENDER_CACHE.with(|cache| cache.borrow_mut().clear_handle(handle));
    let url = DOCUMENT_URLS.with(|urls| urls.borrow_mut().remove(&handle));
    if let Some(doc) = DOCUMENTS.with(|docs| docs.borrow_mut().remove(&handle)) {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = async { resolve(method(&doc, "destroy")?.call0(&doc)?).await }.await;
            if let Some(url) = url {
                let _ = web_sys::Url::revoke_object_url(&url);
            }
        });
    } else if let Some(url) = url {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
}

pub(in crate::pdf_interop) async fn extract_text(handle: u32, page_number: u32, scale: f64) -> Result<ExtractedPageText, String> {
    async {
        let page = page(&document(handle)?, page_number).await?;
        let res = async {
            let vp = viewport(&page, scale)?;
            let result = resolve(method(&page, "getTextContent")?.call0(&page)?).await?;
            let items = get(&result, "items")?.dyn_into::<Array>()?;
            let point = method(&vp, "convertToViewportPoint")?;
            let mut bounds = Vec::new();
            for item in items.iter() {
                let Some(text) = get(&item, "str")?.as_string().filter(|s| !s.trim().is_empty()) else { continue };
                let tx = get(&item, "transform")?;
                let val = |i| Reflect::get(&tx, &JsValue::from(i)).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
                let xy = point.call2(&vp, &JsValue::from_f64(val(4u32)), &JsValue::from_f64(val(5)))?.dyn_into::<Array>()?;
                let Some((x, y)) = xy.get(0).as_f64().zip(xy.get(1).as_f64()) else { continue };
                let height = val(2).hypot(val(3));
                let fallback_height = number(&item, "height").ok().filter(|n| *n != 0.0).unwrap_or(12.0);
                let font_height = ((if height > 0.0 { height } else { fallback_height }) * scale).max(8.0);
                let width = number(&item, "width").ok().filter(|n| *n != 0.0).unwrap_or_else(|| (text.encode_utf16().count() * 5) as f64);
                bounds.push(TextItemBounds {
                    text,
                    pixel_xmin: x,
                    pixel_ymin: (y - font_height).max(0.0),
                    pixel_xmax: x + (width * scale).max(4.0),
                    pixel_ymax: y + font_height * 0.25,
                });
            }
            Ok(ExtractedPageText {
                width: number(&vp, "width")?.round() as u32,
                height: number(&vp, "height")?.round() as u32,
                items: bounds,
            })
        }
        .await;
        cleanup_page(&page);
        res
    }
    .await
    .map_err(message)
}

fn is_mobile_or_touch_device() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let touch_points = get(win.navigator().as_ref(), "maxTouchPoints")
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let narrow = win
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .is_some_and(|w| w <= 1024.0);
    touch_points > 0.0 && narrow
}

/// Bounds PDF.js viewport dimensions safely within mobile/tablet browser canvas memory limits
/// (avoiding iOS Safari / Android Chrome blank-canvas / OOM failures) while preserving crispness.
fn bounded_viewport(page: &JsValue, scale: f64, max_edge: u32) -> JsResult<JsValue> {
    let mut eff_scale = scale.max(0.25);
    let mut vp = viewport(page, eff_scale)?;
    let w = number(&vp, "width")?.max(1.0);
    let h = number(&vp, "height")?.max(1.0);
    let edge = w.max(h);
    if max_edge > 0 && edge > f64::from(max_edge) {
        eff_scale *= f64::from(max_edge) / edge;
        vp = viewport(page, eff_scale)?;
    }
    let w2 = number(&vp, "width")?.max(1.0);
    let h2 = number(&vp, "height")?.max(1.0);
    let max_area: f64 = if is_mobile_or_touch_device() {
        2_400_000.0
    } else {
        6_500_000.0
    };
    let area = w2 * h2;
    if area > max_area {
        eff_scale *= (max_area / area).sqrt();
        vp = viewport(page, eff_scale)?;
    }
    Ok(vp)
}

async fn canvas_to_encoded_bytes(
    canvas: &HtmlCanvasElement,
    mime: &str,
    quality: Option<f64>,
) -> JsResult<Vec<u8>> {
    let blob_res = async {
        let promise = Promise::new(&mut |resolve, reject| {
            let res = if let Some(q) = quality {
                canvas.to_blob_with_type_and_encoder_options(&resolve, mime, &JsValue::from_f64(q))
            } else {
                canvas.to_blob_with_type(&resolve, mime)
            };
            if let Err(error) = res {
                let _ = reject.call1(&JsValue::UNDEFINED, &error);
            }
        });
        let val = JsFuture::from(promise).await?;
        let blob = val.dyn_into::<Blob>()?;
        let data = JsFuture::from(blob.array_buffer()).await?;
        Ok::<Vec<u8>, JsValue>(Uint8Array::new(&data).to_vec())
    }
    .await;
    if let Ok(bytes) = blob_res {
        if !bytes.is_empty() {
            return Ok(bytes);
        }
    }
    // Fallback for mobile Safari / Android WebView when `toBlob` returns null under memory pressure
    let data_url = if let Some(q) = quality {
        canvas.to_data_url_with_type_and_encoder_options(mime, &JsValue::from_f64(q))?
    } else {
        canvas.to_data_url_with_type(mime)?
    };
    crate::pdf_interop::decode_data_url_bytes(&data_url).map_err(|e| JsValue::from_str(&e))
}

async fn render(page: &JsValue, vp: &JsValue) -> JsResult<ScratchCanvas> {
    let canvas = ScratchCanvas::new((number(vp, "width")? as u32).max(1), (number(vp, "height")? as u32).max(1))?;
    let ctx = canvas_context(&canvas.0, "alpha", false)?;
    ctx.set_fill_style_str("#ffffff");
    ctx.fill_rect(0.0, 0.0, f64::from(canvas.0.width()), f64::from(canvas.0.height()));
    // Use `intent: "print"` so PDF.js schedules render chunks via microtasks instead of
    // `requestAnimationFrame` (which browsers completely pause when the tab is in the background).
    let intent = JsValue::from_str("print");
    let settings = options(&[
        ("canvasContext", &ctx),
        ("viewport", vp),
        ("intent", &intent),
    ])?;
    let task = method(page, "render")?.call1(page, &settings)?;
    resolve(get(&task, "promise")?).await?;
    Ok(canvas)
}

pub(in crate::pdf_interop) async fn render_to_canvas(handle: u32, page_number: u32, scale: f64, canvas: &HtmlCanvasElement) -> Result<(), String> {
    async {
        let page = page(&document(handle)?, page_number).await?;
        let res = async {
            let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio()).min(2.0);
            let vp = bounded_viewport(&page, scale * dpr, 0)?;
            let w = (number(&vp, "width")? as u32).max(1);
            let h = (number(&vp, "height")? as u32).max(1);
            canvas.set_width(w);
            canvas.set_height(h);
            canvas.style().set_property("width", &format!("{}px", (number(&vp, "width")? / dpr).floor()))?;
            canvas.style().set_property("height", &format!("{}px", (number(&vp, "height")? / dpr).floor()))?;
            let ctx = canvas_context(canvas, "alpha", false)?;
            ctx.set_fill_style_str("#ffffff");
            ctx.fill_rect(0.0, 0.0, f64::from(w), f64::from(h));
            let hidden = web_sys::window()
                .and_then(|w| w.document())
                .is_some_and(|d| d.hidden());
            let intent = JsValue::from_str(if hidden { "print" } else { "display" });
            let settings = options(&[
                ("canvasContext", &ctx),
                ("viewport", &vp),
                ("intent", &intent),
            ])?;
            let task = method(&page, "render")?.call1(&page, &settings)?;
            resolve(get(&task, "promise")?).await?;
            Ok(())
        }
        .await;
        cleanup_page(&page);
        res
    }
    .await
    .map_err(message)
}

pub(in crate::pdf_interop) async fn render_jpeg(handle: u32, page_number: u32, scale: f64, max_edge: u32, quality: f64) -> Result<Vec<u8>, String> {
    let quality = if quality > 0.0 && quality <= 1.0 { quality } else { 0.95 };
    let cache_key = RenderCacheKey {
        handle,
        page_number,
        scale_x100: (scale * 100.0).round().max(1.0) as u32,
        max_edge,
        quality_x100: (quality * 100.0).round() as u32,
    };
    if let Some(hit) = RENDER_CACHE.with(|cache| cache.borrow_mut().get(&cache_key)) {
        return Ok(hit);
    }
    let bytes = async {
        let page = page(&document(handle)?, page_number).await?;
        let result = async {
            let vp = bounded_viewport(&page, scale, max_edge)?;
            let canvas = render(&page, &vp).await?;
            let bytes = canvas_to_encoded_bytes(&canvas.0, "image/jpeg", Some(quality)).await?;
            drop(canvas);
            Ok(bytes)
        }
        .await;
        cleanup_page(&page);
        result
    }
    .await
    .map_err(message)?;
    RENDER_CACHE.with(|cache| cache.borrow_mut().insert(cache_key, bytes.clone()));
    Ok(bytes)
}

/// Lossless high-DPI PNG renderer for crisp extracted PDF pages on the Whiteboard canvas.
pub(in crate::pdf_interop) async fn render_png(
    handle: u32,
    page_number: u32,
    scale: f64,
    max_edge: u32,
) -> Result<Vec<u8>, String> {
    let cache_key = RenderCacheKey {
        handle,
        page_number,
        scale_x100: (scale * 100.0).round().max(1.0) as u32,
        max_edge,
        quality_x100: 0,
    };
    if let Some(hit) = RENDER_CACHE.with(|cache| cache.borrow_mut().get(&cache_key)) {
        return Ok(hit);
    }
    let bytes = async {
        let page = page(&document(handle)?, page_number).await?;
        let result = async {
            let vp = bounded_viewport(&page, scale, max_edge)?;
            let canvas = render(&page, &vp).await?;
            let bytes = canvas_to_encoded_bytes(&canvas.0, "image/png", None).await?;
            drop(canvas);
            Ok(bytes)
        }
        .await;
        cleanup_page(&page);
        result
    }
    .await
    .map_err(message)?;
    RENDER_CACHE.with(|cache| cache.borrow_mut().insert(cache_key, bytes.clone()));
    Ok(bytes)
}

/// One-shot import renderer: bypasses `RENDER_CACHE` and creates the 160px thumbnail
/// on the browser's hardware-accelerated canvas so large multi-page PDF imports avoid
/// full-page Rust CPU JPEG decode, resize, and re-encode on the main thread.
pub(in crate::pdf_interop) async fn render_jpeg_for_import(
    handle: u32,
    page_number: u32,
    scale: f64,
    max_edge: u32,
    quality: f64,
) -> Result<(Vec<u8>, u32, u32, String), String> {
    let quality = if quality > 0.0 && quality <= 1.0 { quality } else { 0.85 };
    async {
        let page = page(&document(handle)?, page_number).await?;
        let result = async {
            let mut vp = viewport(&page, scale)?;
            let edge = number(&vp, "width")?.max(number(&vp, "height")?);
            if max_edge > 0 && edge > f64::from(max_edge) {
                vp = viewport(&page, scale * f64::from(max_edge) / edge)?;
            }
            let rendered = JsFuture::from(render_pdf_page_for_import_js(&page, &vp, quality)).await?;
            let bytes = Uint8Array::new(&get(&rendered, "bytes")?).to_vec();
            let w = (number(&rendered, "width")? as u32).max(1);
            let h = (number(&rendered, "height")? as u32).max(1);
            let thumb_url = get(&rendered, "thumbUrl")?.as_string().unwrap_or_default();
            Ok((bytes, w, h, thumb_url))
        }
        .await;
        cleanup_page(&page);
        result
    }
    .await
    .map_err(message)
}
