pub(super) mod orientation;
pub(super) mod pdf;

use js_sys::{Function, Object, Promise, Reflect};
use std::{cell::RefCell, future::Future, thread::LocalKey};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::{future_to_promise, JsFuture};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

#[wasm_bindgen(inline_js = r#"
export const importBrowserModule = url => import(url);
export const yieldToMain = () => new Promise(resolve => {
  if (typeof MessageChannel === 'function') {
    const ch = new MessageChannel();
    ch.port1.onmessage = () => {
      ch.port1.onmessage = null;
      resolve();
    };
    ch.port2.postMessage(null);
  } else {
    setTimeout(resolve, 0);
  }
});
export const isCrossOriginIsolated = () => Boolean(globalThis.crossOriginIsolated);
export const hardwareConcurrency = () => Math.max(1, Math.min(4, Number(globalThis.navigator?.hardwareConcurrency) || 1));
let bgJobLockRelease = null;
let bgJobLockPending = false;
let bgWorkLockRelease = null;
const acquireBgWorkLock = () => {
  if (bgWorkLockRelease || !globalThis.navigator?.locks?.request) return;
  try {
    globalThis.navigator.locks.request('pdf-studio-bg-work', () => new Promise(resolve => {
      bgWorkLockRelease = resolve;
    })).catch(() => { bgWorkLockRelease = null; });
  } catch {}
};
const releaseBgWorkLock = () => {
  if (bgWorkLockRelease) {
    const fn = bgWorkLockRelease;
    bgWorkLockRelease = null;
    try { fn(); } catch {}
  }
};
export const renderPdfPageForImportJs = async (page, viewport, quality) => {
  const w = Math.max(1, Math.floor(viewport.width));
  const h = Math.max(1, Math.floor(viewport.height));
  const useOffscreen = typeof OffscreenCanvas === 'function';
  const canvas = useOffscreen ? new OffscreenCanvas(w, h) : document.createElement('canvas');
  if (!useOffscreen) { canvas.width = w; canvas.height = h; }
  const ctx = canvas.getContext('2d', { alpha: false });
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, w, h);
  await page.render({ canvasContext: ctx, viewport, intent: 'print' }).promise;
  const longEdge = Math.max(w, h, 1);
  const thumbScale = Math.min(1, 160 / longEdge);
  const tw = Math.max(1, Math.round(w * thumbScale));
  const th = Math.max(1, Math.round(h * thumbScale));
  const thumbCanvas = useOffscreen ? new OffscreenCanvas(tw, th) : document.createElement('canvas');
  if (!useOffscreen) { thumbCanvas.width = tw; thumbCanvas.height = th; }
  const thumbCtx = thumbCanvas.getContext('2d', { alpha: false });
  thumbCtx.fillStyle = '#ffffff';
  thumbCtx.fillRect(0, 0, tw, th);
  thumbCtx.drawImage(canvas, 0, 0, tw, th);
  const toJpegBlob = (c, q) =>
    typeof c.convertToBlob === 'function'
      ? c.convertToBlob({ type: 'image/jpeg', quality: q })
      : new Promise((res, rej) => c.toBlob(b => (b ? res(b) : rej(new Error('toBlob failed'))), 'image/jpeg', q));
  const [mainBlob, thumbBlob] = await Promise.all([
    toJpegBlob(canvas, quality),
    toJpegBlob(thumbCanvas, 0.74),
  ]);
  canvas.width = 0; canvas.height = 0;
  thumbCanvas.width = 0; thumbCanvas.height = 0;
  const thumbUrl = URL.createObjectURL(thumbBlob);
  const bytes = new Uint8Array(await mainBlob.arrayBuffer());
  return { bytes, width: w, height: h, thumbUrl };
};
export const notifySwJobState = (active) => {
  const isActive = Boolean(active);
  if (isActive) {
    acquireBgWorkLock();
  } else {
    releaseBgWorkLock();
  }
  try {
    const sw = globalThis.navigator?.serviceWorker;
    if (!sw) return;
    if (sw.controller) {
      sw.controller.postMessage({ type: 'PDF_STUDIO_JOB_STATE', active: isActive });
    }
    if (isActive && sw.ready) {
      sw.ready.then(reg => {
        if (reg && reg.sync && typeof reg.sync.register === 'function') {
          reg.sync.register('pdf-studio-resume-jobs').catch(() => {});
        }
      }).catch(() => {});
    }
  } catch {}
};
"#)]
extern "C" {
    #[wasm_bindgen(js_name = importBrowserModule)]
    pub(super) fn import_module(url: &str) -> Promise;
    #[wasm_bindgen(js_name = yieldToMain)]
    fn yield_to_main_promise() -> Promise;
    #[wasm_bindgen(js_name = isCrossOriginIsolated)]
    pub(super) fn is_cross_origin_isolated() -> bool;
    #[wasm_bindgen(js_name = hardwareConcurrency)]
    pub(super) fn hardware_concurrency() -> u32;
    #[wasm_bindgen(js_name = renderPdfPageForImportJs)]
    pub(super) fn render_pdf_page_for_import_js(page: &JsValue, viewport: &JsValue, quality: f64) -> Promise;
    #[wasm_bindgen(js_name = notifySwJobState)]
    pub(crate) fn notify_sw_job_state(active: bool);
}
      } else {
        if (bgJobLockRelease) {
          const release = bgJobLockRelease;
          bgJobLockRelease = null;
          release();
        }
      }
    }
    const sw = globalThis.navigator?.serviceWorker;
    if (!sw) return;
    if (sw.controller) {
      sw.controller.postMessage({ type: 'PDF_STUDIO_JOB_STATE', active: Boolean(active) });
    }
    if (active && sw.ready) {
      sw.ready.then(reg => {
        if (reg && reg.sync && typeof reg.sync.register === 'function') {
          reg.sync.register('pdf-studio-resume-jobs').catch(() => {});
        }
      }).catch(() => {});
    }
  } catch {}
};
export const renderPdfPageForImportJs = async (page, vp, quality) => {
  const w = Math.max(1, Math.floor(Number(vp.width) || 1));
  const h = Math.max(1, Math.floor(Number(vp.height) || 1));
  const useOffscreen = typeof OffscreenCanvas === 'function';
  const makeCanvas = (cw, ch) => {
    if (useOffscreen) {
      try {
        const c = new OffscreenCanvas(cw, ch);
        const ctx = c.getContext('2d', { alpha: false });
        if (ctx) return { canvas: c, ctx, offscreen: true };
      } catch {}
    }
    const c = document.createElement('canvas');
    c.width = cw;
    c.height = ch;
    const ctx = c.getContext('2d', { alpha: false });
    return { canvas: c, ctx, offscreen: false };
  };
  const toJpegBlob = (entry, q) => {
    if (entry.offscreen && typeof entry.canvas.convertToBlob === 'function') {
      return entry.canvas.convertToBlob({ type: 'image/jpeg', quality: q });
    }
    return new Promise((resolve, reject) => {
      try {
        entry.canvas.toBlob(b => (b ? resolve(b) : reject(new Error('toBlob returned null'))), 'image/jpeg', q);
      } catch (err) {
        reject(err);
      }
    });
  };
  const releaseCanvas = (entry) => {
    try { entry.canvas.width = 0; entry.canvas.height = 0; } catch {}
  };
  const main = makeCanvas(w, h);
  main.ctx.fillStyle = '#ffffff';
  main.ctx.fillRect(0, 0, w, h);
  await page.render({ canvasContext: main.ctx, viewport: vp, intent: 'print' }).promise;

  const longEdge = Math.max(w, h, 1);
  const thumbScale = Math.min(1, 160 / longEdge);
  const tw = Math.max(1, Math.round(w * thumbScale));
  const th = Math.max(1, Math.round(h * thumbScale));
  const thumb = makeCanvas(tw, th);
  thumb.ctx.fillStyle = '#ffffff';
  thumb.ctx.fillRect(0, 0, tw, th);
  thumb.ctx.drawImage(main.canvas, 0, 0, tw, th);

  const [mainBlob, thumbBlob] = await Promise.all([
    toJpegBlob(main, quality),
    toJpegBlob(thumb, 0.74),
  ]);
  releaseCanvas(main);
  releaseCanvas(thumb);
  return [mainBlob, thumbBlob, w, h];
};
"#)]
extern "C" {
    #[wasm_bindgen(js_name = importBrowserModule)]
    pub(super) fn import_module(url: &str) -> Promise;
    #[wasm_bindgen(js_name = yieldToMain)]
    fn yield_to_main_promise() -> Promise;
    #[wasm_bindgen(js_name = isCrossOriginIsolated)]
    pub(super) fn is_cross_origin_isolated() -> bool;
    #[wasm_bindgen(js_name = hardwareConcurrency)]
    pub(super) fn hardware_concurrency() -> u32;
    #[wasm_bindgen(js_name = notifySwJobState)]
    pub(crate) fn notify_sw_job_state(active: bool);
    #[wasm_bindgen(js_name = renderPdfPageForImportJs)]
    pub(super) fn render_pdf_page_for_import_js(page: &JsValue, vp: &JsValue, quality: f64) -> Promise;
}

pub(crate) async fn yield_to_main() {
    let _ = JsFuture::from(yield_to_main_promise()).await;
}

thread_local! {
    static LIFECYCLE_INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Installs page visibility/lifecycle hooks once per tab:
/// - Trims in-memory PDF page render LRU cache when backgrounded/hidden (`visibilitychange` / `pagehide`)
///   so mobile browsers don't OOM-kill suspended tabs.
/// - Dispatches `pdf-studio-resume-jobs` when returning to foreground or woken by the Service Worker.
pub(crate) fn install_lifecycle_hooks() {
    let already = LIFECYCLE_INSTALLED.with(|flag| {
        if flag.get() {
            true
        } else {
            flag.set(true);
            false
        }
    });
    if already {
        return;
    }
    let Some(win) = web_sys::window() else {
        return;
    };
    if let Some(doc) = win.document() {
        let doc_vis = doc.clone();
        let on_vis = Closure::<dyn FnMut()>::new(move || {
            if doc_vis.hidden() {
                pdf::clear_render_cache();
            } else {
                crate::storage::dispatch_window_event(crate::storage::BG_RESUME_EVENT);
            }
        });
        let _ = doc.add_event_listener_with_callback(
            "visibilitychange",
            on_vis.as_ref().unchecked_ref(),
        );
        on_vis.forget();
    }
    let on_pagehide = Closure::<dyn FnMut()>::new(move || {
        pdf::clear_render_cache();
    });
    let _ = win.add_event_listener_with_callback(
        "pagehide",
        on_pagehide.as_ref().unchecked_ref(),
    );
    on_pagehide.forget();

    let nav = win.navigator();
    if Reflect::has(&nav, &JsValue::from_str("serviceWorker")).unwrap_or(false) {
        let sw = nav.service_worker();
        let on_sw_msg =
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
            let is_resume = Reflect::get(&ev.data(), &JsValue::from_str("type"))
                .ok()
                .and_then(|v| v.as_string())
                .is_some_and(|t| t == "PDF_STUDIO_RESUME_JOBS");
            if is_resume {
                crate::storage::dispatch_window_event(crate::storage::BG_RESUME_EVENT);
            }
        });
        let _ = sw.add_event_listener_with_callback(
            "message",
            on_sw_msg.as_ref().unchecked_ref(),
        );
        on_sw_msg.forget();
    }
}

type JsResult<T> = Result<T, JsValue>;

async fn load_once(
    cache: &'static LocalKey<RefCell<Option<Promise>>>,
    init: impl Future<Output = JsResult<JsValue>> + 'static,
) -> JsResult<JsValue> {
    let promise = cache.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                future_to_promise(async move {
                    let result = init.await;
                    if result.is_err() {
                        cache.with(|cell| cell.replace(None));
                    }
                    result
                })
            })
            .clone()
    });
    JsFuture::from(promise).await
}

fn get(target: &JsValue, key: &str) -> JsResult<JsValue> {
    Reflect::get(target, &JsValue::from_str(key))
}

fn set(target: &JsValue, key: &str, value: &JsValue) -> JsResult<()> {
    if Reflect::set(target, &JsValue::from_str(key), value)? {
        Ok(())
    } else {
        Err(JsValue::from_str(key))
    }
}

fn options(entries: &[(&str, &JsValue)]) -> JsResult<Object> {
    let obj = Object::new();
    for (key, value) in entries {
        set(&obj, key, value)?;
    }
    Ok(obj)
}

fn method(target: &JsValue, name: &str) -> JsResult<Function> {
    get(target, name)?.dyn_into::<Function>()
}

async fn resolve(value: JsValue) -> JsResult<JsValue> {
    JsFuture::from(Promise::resolve(&value)).await
}

fn number(target: &JsValue, key: &str) -> JsResult<f64> {
    get(target, key)?
        .as_f64()
        .ok_or_else(|| JsValue::from_str(key))
}

fn canvas() -> JsResult<HtmlCanvasElement> {
    web_sys::window()
        .and_then(|win| win.document())
        .ok_or_else(|| JsValue::from_str("Document unavailable"))?
        .create_element("canvas")?
        .dyn_into()
        .map_err(Into::into)
}

fn canvas_context(canvas: &HtmlCanvasElement, key: &str, value: bool) -> JsResult<CanvasRenderingContext2d> {
    let settings = options(&[(key, &JsValue::from_bool(value))])?;
    canvas
        .get_context_with_context_options("2d", &settings)?
        .ok_or_else(|| JsValue::from_str("Canvas 2D unavailable"))?
        .dyn_into()
        .map_err(Into::into)
}

struct ScratchCanvas(HtmlCanvasElement);

impl ScratchCanvas {
    fn new(width: u32, height: u32) -> JsResult<Self> {
        let canvas = canvas()?;
        canvas.set_width(width);
        canvas.set_height(height);
        Ok(Self(canvas))
    }
}

impl Drop for ScratchCanvas {
    fn drop(&mut self) {
        self.0.set_width(0);
        self.0.set_height(0);
    }
}
