//! Pure-Rust HTML5 Canvas 2D renderer for the Infinite Whiteboard.
//! Supports DPR scaling, light/dark board theme sync, rough/hand-drawn vs clean
//! geometry, solid/hachure/cross-hatch fills, dashed/dotted strokes, straight/curved/elbow
//! arrows with arrowheads, smooth freehand paths, text, cached images, and selection UI.

use super::geometry::{
    handle_positions, is_straight_two_point_linear, linear_handle_positions, rotated_aabb,
    LinearHandle,
};
use pdf_studio_core::whiteboard::{
    ArrowRouting, Arrowhead, ElementKind, FillStyle, FontFamily, StrokeStyle, TextAlign,
    WhiteboardElement, WhiteboardPage,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetLoadStatus {
    Loading,
    Failed(String),
}

enum CachedFreehandOutline {
    Polygon {
        pts: Vec<(f64, f64)>,
        path2d: Option<JsValue>,
    },
    Centerline {
        pts: Vec<(f64, f64)>,
        path2d: Option<JsValue>,
    },
}

fn make_path2d_from_svg_d(d: &str) -> Option<JsValue> {
    if d.is_empty() {
        return None;
    }
    let ctor = CACHED_PATH2D_CTOR.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            let global = js_sys::global();
            *opt = js_sys::Reflect::get(&global, &JsValue::from_str("Path2D"))
                .ok()
                .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
        }
        opt.clone()
    })?;
    let args = js_sys::Array::of1(&JsValue::from_str(d));
    js_sys::Reflect::construct(&ctor, &args).ok()
}

fn build_polygon_path2d(pts: &[(f64, f64)]) -> Option<JsValue> {
    let d = pf_polygon_to_svg_d(0.0, 0.0, pts);
    make_path2d_from_svg_d(&d)
}

fn build_centerline_path2d(pts: &[(f64, f64)]) -> Option<JsValue> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    use std::fmt::Write;
    let mut d = String::with_capacity(n * 22);
    let _ = write!(d, "M {:.2} {:.2}", pts[0].0, pts[0].1);
    if n == 2 {
        let _ = write!(d, " L {:.2} {:.2}", pts[1].0, pts[1].1);
    } else {
        let _ = write!(
            d,
            " L {:.2} {:.2}",
            (pts[0].0 + pts[1].0) * 0.5,
            (pts[0].1 + pts[1].1) * 0.5
        );
        for i in 1..n - 1 {
            let cx = pts[i].0;
            let cy = pts[i].1;
            let nx = (pts[i].0 + pts[i + 1].0) * 0.5;
            let ny = (pts[i].1 + pts[i + 1].1) * 0.5;
            let _ = write!(d, " Q {:.2} {:.2} {:.2} {:.2}", cx, cy, nx, ny);
        }
        let last = pts[n - 1];
        let _ = write!(d, " L {:.2} {:.2}", last.0, last.1);
    }
    make_path2d_from_svg_d(&d)
}

fn ctx_fill_path2d(ctx: &CanvasRenderingContext2d, path: &JsValue) -> bool {
    CACHED_CTX_FILL_FN.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = js_sys::Reflect::get(ctx.as_ref(), &JsValue::from_str("fill"))
                .ok()
                .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
        }
        opt.as_ref()
            .is_some_and(|func| func.call1(ctx.as_ref(), path).is_ok())
    })
}

fn ctx_stroke_path2d(ctx: &CanvasRenderingContext2d, path: &JsValue) -> bool {
    CACHED_CTX_STROKE_FN.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = js_sys::Reflect::get(ctx.as_ref(), &JsValue::from_str("stroke"))
                .ok()
                .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
        }
        opt.as_ref()
            .is_some_and(|func| func.call1(ctx.as_ref(), path).is_ok())
    })
}

struct FreehandCacheEntry {
    id: String,
    point_len: usize,
    base_w_x100: u32,
    simulate_pressure: bool,
    geometry_sig: u64,
    outline: CachedFreehandOutline,
    origin_offset: (f64, f64),
}

fn freehand_geometry_sig(points: &[[f64; 2]], pressures: &[f64]) -> u64 {
    let n = points.len();
    let mut h: u64 = 0x517cc1b727220a95 ^ (n as u64);
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x100000001b3);
    };
    if let Some(p) = points.first() {
        mix(&mut h, p[0].to_bits().rotate_left(7) ^ p[1].to_bits().rotate_right(11));
    }
    if n > 2 {
        let mid = n / 2;
        let p = points[mid];
        mix(&mut h, p[0].to_bits().rotate_left(17) ^ p[1].to_bits().rotate_right(3));
        if let Some(&pr) = pressures.get(mid) {
            mix(&mut h, pr.to_bits().rotate_left(9));
        }
    }
    if let Some(p) = points.last() {
        mix(&mut h, p[0].to_bits().rotate_left(13) ^ p[1].to_bits().rotate_right(5));
    }
    if let Some(&pr) = pressures.first() {
        mix(&mut h, pr.to_bits().rotate_left(3));
    }
    if let Some(&pr) = pressures.last() {
        mix(&mut h, pr.to_bits());
    }
    h
}

/// Pre-seeds `FREEHAND_OUTLINE_CACHE` with the finalized (`is_complete = true`) outline
/// and `Path2D` for a committed freehand element so immediate stamping onto the main canvas
/// and `pan_cache_canvas` (plus subsequent redraws) hit the cache with zero recomputation.
pub fn preseed_freehand_outline_cache(el: &WhiteboardElement) {
    let ElementKind::Freehand { points, pressures } = &el.kind else {
        return;
    };
    let n = points.len();
    if n <= 1 {
        return;
    }
    let base_w = el.style.stroke_width.max(1.0);
    let is_solid = matches!(el.style.stroke_style, StrokeStyle::Solid);
    let enable_thinning = el.style.simulate_pressure;
    let base_w_x100 = (base_w * 100.0).round() as u32;
    let cache_flag = is_solid && enable_thinning;
    let geometry_sig = freehand_geometry_sig(points, pressures);
    let key = freehand_cache_hash(
        &el.id,
        geometry_sig,
        n,
        base_w_x100,
        cache_flag,
    );
    let already_cached = FREEHAND_OUTLINE_CACHE.with(|cache| {
        cache.borrow().get(&key).is_some_and(|entry| {
            entry.id == el.id
                && entry.point_len == n
                && entry.base_w_x100 == base_w_x100
                && entry.simulate_pressure == cache_flag
                && entry.geometry_sig == geometry_sig
        })
    });
    if already_cached {
        return;
    }

    let (dx, dy) = points.iter().fold((f64::INFINITY, f64::INFINITY), |(x, y), p| {
        (x.min(p[0]), y.min(p[1]))
    });
    let normalized;
    let norm_points = if dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0) {
        normalized = points.iter().map(|p| [p[0] - dx, p[1] - dy]).collect::<Vec<_>>();
        normalized.as_slice()
    } else {
        points.as_slice()
    };
    let offset = (
        if dx.is_finite() { dx } else { 0.0 },
        if dy.is_finite() { dy } else { 0.0 },
    );

    let outline = if !is_solid {
        let smooth = smooth_freehand_points(norm_points, pressures);
        let pts: Vec<(f64, f64)> = smooth.iter().map(|&(x, y, _)| (x, y)).collect();
        let path2d = build_centerline_path2d(&pts);
        CachedFreehandOutline::Centerline { pts, path2d }
    } else {
        let pts = get_perfect_freehand_outline(norm_points, pressures, base_w, enable_thinning, true);
        let path2d = build_polygon_path2d(&pts);
        CachedFreehandOutline::Polygon { pts, path2d }
    };

    insert_freehand_cache_entry(
        key,
        FreehandCacheEntry {
            id: el.id.clone(),
            point_len: n,
            base_w_x100,
            simulate_pressure: cache_flag,
            geometry_sig,
            origin_offset: offset,
            outline,
        },
    );
}

const MAX_FREEHAND_CACHE: usize = 8192;
const MAX_CACHED_IMAGES: usize = 64;

fn insert_freehand_cache_entry(key: u64, entry: FreehandCacheEntry) {
    FREEHAND_OUTLINE_CACHE.with(|cache| {
        FREEHAND_OUTLINE_ORDER.with(|order| {
            let mut map = cache.borrow_mut();
            let mut q = order.borrow_mut();
            let is_new = !map.contains_key(&key);
            if is_new {
                while map.len() >= MAX_FREEHAND_CACHE {
                    if let Some(oldest) = q.pop_front() {
                        map.remove(&oldest);
                    } else {
                        break;
                    }
                }
                q.push_back(key);
            }
            map.insert(key, entry);
        });
    });
}

fn freehand_cache_hash(
    id: &str,
    geometry_sig: u64,
    point_len: usize,
    base_w_x100: u32,
    simulate_pressure: bool,
) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ geometry_sig ^ ((point_len as u64) << 16);
    for &b in id.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= (base_w_x100 as u64) ^ if simulate_pressure { 0x9e37_79b9 } else { 0 };
    h
}

thread_local! {
    static IMAGE_CACHE: RefCell<HashMap<(u64, usize), HtmlImageElement>> = RefCell::new(HashMap::new());
    static IMAGE_CACHE_ORDER: RefCell<std::collections::VecDeque<(u64, usize)>> =
        RefCell::new(std::collections::VecDeque::new());
    static IMAGE_LOAD_PENDING: RefCell<HashSet<(u64, usize)>> = RefCell::new(HashSet::new());
    static LIVE_PDF_HANDLES: RefCell<HashMap<String, u32>> = RefCell::new(HashMap::new());
    static PDF_PAGE_CACHE: RefCell<HashMap<(String, usize), String>> = RefCell::new(HashMap::new());
    static PDF_PAGE_CACHE_ORDER: RefCell<std::collections::VecDeque<(String, usize)>> =
        RefCell::new(std::collections::VecDeque::new());
    static PDF_PAGE_LOAD_STATE: RefCell<HashMap<(String, usize), AssetLoadStatus>> =
        RefCell::new(HashMap::new());
    static WB_ASSET_LOAD_STATE: RefCell<HashMap<String, AssetLoadStatus>> =
        RefCell::new(HashMap::new());
    static TEXT_MEASURE_CTX: RefCell<Option<CanvasRenderingContext2d>> = const { RefCell::new(None) };
    static FREEHAND_OUTLINE_CACHE: RefCell<HashMap<u64, FreehandCacheEntry>> = RefCell::new(HashMap::new());
    static FREEHAND_OUTLINE_ORDER: RefCell<std::collections::VecDeque<u64>> =
        RefCell::new(std::collections::VecDeque::new());
    static CACHED_PATH2D_CTOR: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
    static CACHED_CTX_FILL_FN: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
    static CACHED_CTX_STROKE_FN: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
    static CURRENT_RENDER_ZOOM: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

fn with_text_measure_ctx<R>(f: impl FnOnce(&CanvasRenderingContext2d) -> R) -> Option<R> {
    TEXT_MEASURE_CTX.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            let doc = web_sys::window()?.document()?;
            let canvas = doc.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
            canvas.set_width(1);
            canvas.set_height(1);
            let ctx = canvas
                .get_context("2d")
                .ok()??
                .dyn_into::<CanvasRenderingContext2d>()
                .ok()?;
            *opt = Some(ctx);
        }
        opt.as_ref().map(f)
    })
}

/// Word-wraps `text` using exact Canvas 2D `measure_text` widths so rendered lines and
/// measured bounding boxes match 1:1 with zero dead space or clipping.
pub fn wrap_text_lines_with_ctx(
    ctx: &CanvasRenderingContext2d,
    text: &str,
    max_width: f64,
) -> Vec<String> {
    let max_w = max_width.max(16.0);
    let measure = |s: &str| -> f64 {
        ctx.measure_text(s).map(|m| m.width()).unwrap_or(0.0)
    };
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in raw_line.split_inclusive(' ') {
            if !current.is_empty() {
                let candidate = format!("{current}{word}");
                if measure(candidate.trim_end()) > max_w {
                    out.push(current.trim_end().to_string());
                    current.clear();
                }
            }
            if current.is_empty() && measure(word.trim_end()) > max_w {
                let mut chunk = String::new();
                for ch in word.chars() {
                    let mut next = chunk.clone();
                    next.push(ch);
                    if !chunk.is_empty() && measure(&next) > max_w {
                        out.push(chunk);
                        chunk = String::new();
                    }
                    chunk.push(ch);
                }
                if !chunk.is_empty() {
                    current = chunk;
                }
            } else {
                current.push_str(word);
            }
        }
        if !current.is_empty() {
            out.push(current.trim_end().to_string());
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Measures the exact tight `(width, height)` in world pixels for a `Text` element
/// using Canvas 2D `measure_text` and multi-line height (`line_count * font_size * 1.32`).
pub fn measure_text_bounds(
    text: &str,
    font_size: f64,
    font_family: FontFamily,
    wrap_width: Option<f64>,
) -> (f64, f64) {
    let fs = font_size.max(8.0);
    let line_h = fs * 1.32;
    let measured = with_text_measure_ctx(|ctx| {
        ctx.set_font(&format!("{fs}px {}", font_family.css_stack()));
        let lines: Vec<String> = if let Some(w) = wrap_width {
            wrap_text_lines_with_ctx(ctx, text, w.max(40.0))
        } else {
            text.split('\n').map(|s| s.to_string()).collect()
        };
        let mut max_line_w = 0.0f64;
        for line in &lines {
            let lw = ctx.measure_text(line).map(|m| m.width()).unwrap_or(0.0);
            if lw > max_line_w {
                max_line_w = lw;
            }
        }
        let width = if let Some(w) = wrap_width {
            w.max(40.0).max(max_line_w.ceil())
        } else {
            max_line_w.ceil().max((fs * 0.6).max(12.0))
        };
        let height = ((lines.len().max(1) as f64) * line_h).max(line_h);
        (width, height)
    });
    measured.unwrap_or_else(|| {
        let lines: Vec<String> = if let Some(w) = wrap_width {
            super::geometry::wrap_text_lines(text, w.max(40.0), fs)
        } else {
            text.split('\n').map(|s| s.to_string()).collect()
        };
        let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
        let width = if let Some(w) = wrap_width {
            w.max(40.0)
        } else {
            ((max_chars as f64) * fs * 0.58).max(12.0)
        };
        let height = ((lines.len().max(1) as f64) * line_h).max(line_h);
        (width, height)
    })
}

/// Updates a `Text` element's `width` and `height` in place to tightly fit its measured text.
pub fn sync_text_element_bounds(el: &mut WhiteboardElement) {
    if let ElementKind::Text {
        text,
        font_size,
        font_family,
        wrap_width,
        ..
    } = &el.kind
    {
        let (w, h) = measure_text_bounds(text, *font_size, *font_family, *wrap_width);
        el.width = w;
        el.height = h;
    }
}

const MAX_CACHED_PDF_PAGES: usize = 48;

pub fn register_live_pdf_handle(element_id: &str, handle: u32) {
    LIVE_PDF_HANDLES.with(|m| {
        m.borrow_mut().insert(element_id.to_string(), handle);
    });
}

pub fn get_live_pdf_handle(element_id: &str) -> Option<u32> {
    LIVE_PDF_HANDLES.with(|m| m.borrow().get(element_id).copied())
}

pub fn cache_pdf_page_url(element_id: &str, page_idx: usize, data_url: String) {
    let key = (element_id.to_string(), page_idx);
    PDF_PAGE_LOAD_STATE.with(|s| {
        s.borrow_mut().remove(&key);
    });
    PDF_PAGE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        let existed = map.contains_key(&key);
        map.insert(key.clone(), data_url);
        if !existed {
            PDF_PAGE_CACHE_ORDER.with(|order| {
                let mut q = order.borrow_mut();
                q.push_back(key);
                while q.len() > MAX_CACHED_PDF_PAGES {
                    if let Some(evict) = q.pop_front() {
                        map.remove(&evict);
                    }
                }
            });
        }
    });
}

pub fn get_cached_pdf_page_url(element_id: &str, page_idx: usize) -> Option<String> {
    PDF_PAGE_CACHE.with(|cache| cache.borrow().get(&(element_id.to_string(), page_idx)).cloned())
}

pub fn set_pdf_page_load_state(element_id: &str, page_idx: usize, state: Option<AssetLoadStatus>) {
    let key = (element_id.to_string(), page_idx);
    PDF_PAGE_LOAD_STATE.with(|s| {
        let mut map = s.borrow_mut();
        if let Some(st) = state {
            map.insert(key, st);
        } else {
            map.remove(&key);
        }
    });
}

pub fn get_pdf_page_load_state(element_id: &str, page_idx: usize) -> Option<AssetLoadStatus> {
    PDF_PAGE_LOAD_STATE.with(|s| s.borrow().get(&(element_id.to_string(), page_idx)).cloned())
}

pub fn clear_pdf_page_failures(element_id: &str) {
    PDF_PAGE_LOAD_STATE.with(|s| {
        s.borrow_mut()
            .retain(|(id, _), st| id != element_id || !matches!(st, AssetLoadStatus::Failed(_)));
    });
}

pub fn clear_all_asset_failures() {
    PDF_PAGE_LOAD_STATE.with(|s| {
        s.borrow_mut()
            .retain(|_, st| !matches!(st, AssetLoadStatus::Failed(_)));
    });
    WB_ASSET_LOAD_STATE.with(|s| {
        s.borrow_mut()
            .retain(|_, st| !matches!(st, AssetLoadStatus::Failed(_)));
    });
}

pub fn set_wb_asset_load_state(asset_id: &str, state: Option<AssetLoadStatus>) {
    WB_ASSET_LOAD_STATE.with(|s| {
        let mut map = s.borrow_mut();
        if let Some(st) = state {
            map.insert(asset_id.to_string(), st);
        } else {
            map.remove(asset_id);
        }
    });
}

pub fn get_wb_asset_load_state(asset_id: &str) -> Option<AssetLoadStatus> {
    WB_ASSET_LOAD_STATE.with(|s| s.borrow().get(asset_id).cloned())
}

/// Fast O(1) cache key for large data URLs (avoids hashing megabytes of base64 every frame).
fn image_cache_key(data_url: &str) -> (u64, usize) {
    let bytes = data_url.as_bytes();
    let len = bytes.len();
    let mut h: u64 = 0xcbf29ce484222325 ^ (len as u64);
    let sample = |h: &mut u64, slice: &[u8]| {
        for &b in slice {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    if len <= 192 {
        sample(&mut h, bytes);
    } else {
        sample(&mut h, &bytes[..64]);
        let mid = len / 2;
        sample(&mut h, &bytes[mid.saturating_sub(32)..(mid + 32).min(len)]);
        sample(&mut h, &bytes[len - 64..]);
    }
    (h, len)
}

fn attach_image_load_listener(
    img: &HtmlImageElement,
    key: (u64, usize),
    on_loaded: &Rc<dyn Fn()>,
) {
    let should_attach = IMAGE_LOAD_PENDING.with(|p| p.borrow_mut().insert(key));
    if !should_attach {
        return;
    }
    let cb_ref = Rc::clone(on_loaded);
    let onload = Closure::once(move || {
        IMAGE_LOAD_PENDING.with(|p| {
            p.borrow_mut().remove(&key);
        });
        cb_ref();
    });
    let _ = img.add_event_listener_with_callback("load", onload.as_ref().unchecked_ref());
    onload.forget();

    let onerror = Closure::once(move || {
        IMAGE_LOAD_PENDING.with(|p| {
            p.borrow_mut().remove(&key);
        });
    });
    let _ = img.add_event_listener_with_callback("error", onerror.as_ref().unchecked_ref());
    onerror.forget();
}

fn get_or_load_cached_image_with_cb(
    data_url: &str,
    on_loaded: Option<&Rc<dyn Fn()>>,
) -> Option<HtmlImageElement> {
    if data_url.is_empty() {
        return None;
    }
    let key = image_cache_key(data_url);
    let existing = IMAGE_CACHE.with(|cache| cache.borrow().get(&key).cloned());
    if let Some(img) = existing {
        if !(img.complete() && img.natural_width() > 0) {
            if let Some(cb) = on_loaded {
                attach_image_load_listener(&img, key, cb);
            }
        }
        return Some(img);
    }
    let img = HtmlImageElement::new().ok()?;
    if let Some(cb) = on_loaded {
        attach_image_load_listener(&img, key, cb);
    }
    img.set_src(data_url);
    cache_insert_image(key, img.clone());
    Some(img)
}

fn cache_insert_image(key: (u64, usize), img: HtmlImageElement) {
    IMAGE_CACHE.with(|cache| {
        cache.borrow_mut().insert(key, img);
    });
    IMAGE_CACHE_ORDER.with(|order| {
        let mut q = order.borrow_mut();
        if let Some(pos) = q.iter().position(|k| *k == key) {
            q.remove(pos);
        }
        q.push_back(key);
        while q.len() > MAX_CACHED_IMAGES {
            if let Some(oldest) = q.pop_front() {
                IMAGE_CACHE.with(|cache| {
                    cache.borrow_mut().remove(&oldest);
                });
            }
        }
    });
}

fn get_or_load_cached_image(data_url: &str) -> Option<HtmlImageElement> {
    get_or_load_cached_image_with_cb(data_url, None)
}

struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x.max(1);
        (self.0 as f64) / (u32::MAX as f64)
    }

    fn jitter(&mut self, amp: f64) -> f64 {
        (self.next_f64() * 2.0 - 1.0) * amp
    }
}

#[inline]
fn resolve_theme_stroke_str<'a>(color: &'a str, is_dark: bool) -> &'a str {
    if is_dark {
        if color.eq_ignore_ascii_case("#1e1e1e")
            || color.eq_ignore_ascii_case("#000000")
            || color.eq_ignore_ascii_case("#111827")
        {
            "#e5e7eb"
        } else {
            color
        }
    } else if color.eq_ignore_ascii_case("#e5e7eb")
        || color.eq_ignore_ascii_case("#ffffff")
        || color.eq_ignore_ascii_case("#f8fafc")
    {
        "#1e1e1e"
    } else {
        color
    }
}

pub fn resolve_theme_stroke(color: &str, is_dark: bool) -> String {
    resolve_theme_stroke_str(color, is_dark).to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaserStyle {
    Beam,
    Dot,
    Trail,
}

#[derive(Debug, Clone, Copy)]
pub struct BrushCursorOverlay<'a> {
    pub screen_x: f64,
    pub screen_y: f64,
    pub radius_px: f64,
    pub color: &'a str,
    pub is_eraser: bool,
    pub is_laser: bool,
    pub is_stylus: bool,
}

pub struct RenderOverlay<'a> {
    pub selected_ids: &'a HashSet<String>,
    pub marquee: Option<(f64, f64, f64, f64)>,
    pub lasso_points: Option<&'a [[f64; 2]]>,
    pub lasso_candidates: Option<&'a HashSet<String>>,
    pub laser_trail: &'a [TrailPoint],
    pub laser_color: &'a str,
    pub laser_style: LaserStyle,
    pub eraser_trail: &'a [TrailPoint],
    pub brush_cursor: Option<BrushCursorOverlay<'a>>,
    pub now_ms: f64,
    pub editing_text_id: Option<&'a str>,
    pub cropping_image_id: Option<&'a str>,
    pub binding_highlight_id: Option<&'a str>,
    /// Elements temporarily moved on the live drag layer so the cached static
    /// background bitmap can be GPU-blitted in O(1) without redrawing other strokes.
    pub excluded_ids: Option<&'a HashSet<String>>,
    pub is_dark: bool,
    pub on_image_loaded: Option<Rc<dyn Fn()>>,
    pub on_need_image_asset: Option<Rc<dyn Fn(String)>>,
    pub on_need_pdf_page: Option<Rc<dyn Fn(String, usize, Option<String>, Option<String>)>>,
}

pub const MINIMAP_WIDTH: f64 = 176.0;
pub const MINIMAP_HEIGHT: f64 = 112.0;

#[derive(Default)]
struct FrameStats {
    count: u32,
    total_ms: f64,
    peak_ms: f64,
    previous_start: Option<f64>,
    peak_gap_ms: f64,
    peak_input_ms: f64,
}

thread_local! {
    static PROFILE_ENABLED: bool = web_sys::window()
        .and_then(|win| win.location().search().ok())
        .is_some_and(|query| query.trim_start_matches('?').split('&').any(|p| p == "wb-perf=1"));
    static INK_STATS: RefCell<FrameStats> = RefCell::new(FrameStats::default());
    static SCENE_STATS: RefCell<FrameStats> = RefCell::new(FrameStats::default());
    static FIRST_PENDING_INK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

pub fn note_ink_input(timestamp: f64) {
    if PROFILE_ENABLED.with(|enabled| *enabled) && timestamp.is_finite() {
        FIRST_PENDING_INK.with(|pending| pending.set(Some(pending.get().unwrap_or(timestamp))));
    }
}

struct FrameTiming<'a> {
    canvas: &'a HtmlCanvasElement,
    clock: web_sys::Performance,
    start: f64,
    ink: bool,
}

impl<'a> FrameTiming<'a> {
    fn start(canvas: &'a HtmlCanvasElement, ink: bool) -> Option<Self> {
        if !PROFILE_ENABLED.with(|enabled| *enabled) {
            return None;
        }
        let clock = web_sys::window()?.performance()?;
        Some(Self { canvas, start: clock.now(), clock, ink })
    }
}

impl Drop for FrameTiming<'_> {
    fn drop(&mut self) {
        let stats = if self.ink { &INK_STATS } else { &SCENE_STATS };
        stats.with(|stats| {
            let mut stats = stats.borrow_mut();
            let finish = self.clock.now();
            let elapsed = finish - self.start;
            if self.ink {
                if let Some(input) = FIRST_PENDING_INK.with(|pending| pending.take()) {
                    let latency = finish - input;
                    if (0.0..=250.0).contains(&latency) {
                        stats.peak_input_ms = stats.peak_input_ms.max(latency);
                    }
                }
            }
            if let Some(previous) = stats.previous_start {
                let gap = self.start - previous;
                if gap <= 250.0 {
                    stats.peak_gap_ms = stats.peak_gap_ms.max(gap);
                }
            }
            stats.previous_start = Some(self.start);
            stats.count += 1;
            stats.total_ms += elapsed;
            stats.peak_ms = stats.peak_ms.max(elapsed);
            if stats.count == 60 {
                let pixels = u64::from(self.canvas.width()) * u64::from(self.canvas.height());
                let value = format!(
                    "frames=60 avg_ms={:.2} max_ms={:.2} max_gap_ms={:.2} max_input_ms={:.2} backing_pixels={pixels}",
                    stats.total_ms / 60.0, stats.peak_ms, stats.peak_gap_ms, stats.peak_input_ms,
                );
                let _ = self.canvas.set_attribute("data-wb-frame-stats", &value);
                *stats = FrameStats { previous_start: Some(self.start), ..FrameStats::default() };
            }
        });
    }
}

/// Interactive backing-buffer DPR bounded so huge HiDPI screens don't allocate
/// excessive GPU memory or burn battery across stacked canvases.
pub fn interactive_canvas_dpr(css_w: f64, css_h: f64) -> f64 {
    let raw = web_sys::window()
        .map(|w| w.device_pixel_ratio().clamp(1.0, 2.0))
        .unwrap_or(1.0);
    let area = (css_w.max(1.0)) * (css_h.max(1.0));
    // Scene, ink, cursor and the optional scene snapshot share the same DPR.
    const MAX_LAYERED_PIXELS: f64 = 16_000_000.0;
    let max_dpr = (MAX_LAYERED_PIXELS / (4.0 * area)).sqrt();
    // Never render below native CSS resolution: a sub-1.0 DPR made strokes look
    // soft/blurry on large PC monitors. Rendering stays dirty-driven (zero idle
    // cost), so this floor only adds fill work on screens that under-rendered.
    raw.min(max_dpr).max(1.0)
}

#[derive(Clone, PartialEq, Eq)]
struct StaticSceneKey {
    page_id: String,
    target_w: u32,
    target_h: u32,
    snap_x_bits: u64,
    snap_y_bits: u64,
    zoom_bits: u64,
    is_dark: bool,
    notebook_mode: bool,
    sheet_count: u32,
    grid_enabled: bool,
    grid_size_bits: u64,
    bg_hash: u64,
    editing_text_hash: u64,
    excluded_hash: u64,
    asset_gen: u64,
    elements_sig: u64,
}

struct StaticSceneCache {
    canvas: HtmlCanvasElement,
    key: StaticSceneKey,
    visible_sheet_ys: Vec<f64>,
}

thread_local! {
    static STATIC_SCENE_CACHE: RefCell<Option<StaticSceneCache>> = const { RefCell::new(None) };
    static SCENE_ASSET_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn bump_scene_asset_gen() {
    SCENE_ASSET_GEN.with(|g| g.set(g.get().wrapping_add(1)));
}

fn fnv1a_str(h: &mut u64, s: &str) {
    for &b in s.as_bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

fn hash_optional_str(opt: Option<&str>) -> u64 {
    match opt {
        Some(s) if !s.is_empty() => {
            let mut h = 0xcbf29ce484222325u64;
            fnv1a_str(&mut h, s);
            h
        }
        _ => 0,
    }
}

fn hash_id_set(set: Option<&HashSet<String>>) -> u64 {
    let Some(ids) = set else {
        return 0;
    };
    if ids.is_empty() {
        return 0;
    }
    let mut xor_sum = 0u64;
    let mut add_sum = 0u64;
    for id in ids {
        let mut h = 0xcbf29ce484222325u64;
        fnv1a_str(&mut h, id);
        xor_sum ^= h;
        add_sum = add_sum.wrapping_add(h.rotate_left(17));
    }
    xor_sum ^ add_sum ^ ((ids.len() as u64) << 40)
}

fn hash_static_element(h: &mut u64, el: &WhiteboardElement) {
    fnv1a_str(h, &el.id);
    for bits in [
        el.x.to_bits(),
        el.y.to_bits(),
        el.width.to_bits(),
        el.height.to_bits(),
        el.angle.to_bits(),
        el.z_index as u64,
        el.updated_at,
        el.seed as u64,
        el.style.stroke_width.to_bits(),
        el.style.opacity.to_bits(),
        el.style.roundness.to_bits(),
        el.style.roughness as u64,
        u64::from(el.style.simulate_pressure),
        u64::from(el.style.is_highlighter),
    ] {
        *h ^= bits;
        *h = h.wrapping_mul(0x100000001b3);
    }
    fnv1a_str(h, &el.style.stroke_color);
    fnv1a_str(h, &el.style.fill_color);
    let style_tag = match el.style.stroke_style {
        StrokeStyle::Solid => 1u64,
        StrokeStyle::Dashed => 2,
        StrokeStyle::Dotted => 3,
    } | (match el.style.fill_style {
        FillStyle::Solid => 1u64,
        FillStyle::Hachure => 2,
        FillStyle::CrossHatch => 3,
    } << 4);
    *h ^= style_tag;
    *h = h.wrapping_mul(0x100000001b3);
    let kind_sig = match &el.kind {
        ElementKind::Rectangle => 1u64,
        ElementKind::Diamond => 2,
        ElementKind::Ellipse => 3,
        ElementKind::Line { points } => {
            for pt in points {
                *h ^= pt[0].to_bits();
                *h = h.wrapping_mul(0x100000001b3);
                *h ^= pt[1].to_bits();
                *h = h.wrapping_mul(0x100000001b3);
            }
            (4u64 << 32) ^ points.len() as u64
        }
        ElementKind::Arrow {
            points,
            routing,
            start_head,
            end_head,
            ..
        } => {
            for pt in points {
                *h ^= pt[0].to_bits();
                *h = h.wrapping_mul(0x100000001b3);
                *h ^= pt[1].to_bits();
                *h = h.wrapping_mul(0x100000001b3);
            }
            let rt = match routing {
                ArrowRouting::Straight => 1u64,
                ArrowRouting::Curved => 2,
                ArrowRouting::Elbow => 3,
            };
            (5u64 << 32)
                ^ points.len() as u64
                ^ (rt << 20)
                ^ ((*start_head as u64) << 24)
                ^ ((*end_head as u64) << 28)
        }
        ElementKind::Freehand { points, .. } => (6u64 << 32) ^ points.len() as u64,
        ElementKind::Text {
            text,
            font_size,
            font_family,
            align,
            wrap_width,
        } => {
            fnv1a_str(h, text);
            let ff = match font_family {
                FontFamily::Hand => 1u64,
                FontFamily::Sans => 2,
                FontFamily::Mono => 3,
            };
            let al = match align {
                TextAlign::Left => 1u64,
                TextAlign::Center => 2,
                TextAlign::Right => 3,
            };
            (7u64 << 32)
                ^ font_size.to_bits()
                ^ wrap_width.map_or(0, f64::to_bits).rotate_left(13)
                ^ (ff << 16)
                ^ (al << 20)
        }
        ElementKind::StickyNote {
            text,
            font_size,
            font_family,
            align,
        } => {
            fnv1a_str(h, text);
            let ff = match font_family {
                FontFamily::Hand => 1u64,
                FontFamily::Sans => 2,
                FontFamily::Mono => 3,
            };
            let al = match align {
                TextAlign::Left => 1u64,
                TextAlign::Center => 2,
                TextAlign::Right => 3,
            };
            (8u64 << 32) ^ font_size.to_bits() ^ (ff << 16) ^ (al << 20)
        }
        ElementKind::Image {
            data_url,
            crop,
            asset_id,
            ..
        } => {
            let crop_sig = crop.as_ref().map_or(0u64, |c| {
                c.x.to_bits()
                    ^ c.y.to_bits().rotate_left(7)
                    ^ c.width.to_bits().rotate_left(13)
                    ^ c.height.to_bits().rotate_left(21)
            });
            (9u64 << 32)
                ^ data_url.len() as u64
                ^ hash_optional_str(asset_id.as_deref())
                ^ crop_sig
        }
        ElementKind::PdfDocument {
            filename,
            current_page,
            total_pages,
            ..
        } => {
            fnv1a_str(h, filename);
            (10u64 << 32) ^ ((*current_page as u64) << 12) ^ (*total_pages as u64)
        }
        ElementKind::Frame {
            label,
            clip_content,
        } => {
            fnv1a_str(h, label);
            (11u64 << 32) ^ u64::from(*clip_content)
        }
        ElementKind::FileCard { filename, .. } => {
            fnv1a_str(h, filename);
            12u64 << 32
        }
        ElementKind::Custom(_) => 13u64 << 32,
    };
    *h ^= kind_sig;
    *h = h.wrapping_mul(0x100000001b3);
}

fn compute_static_elements_sig(
    elements: &[WhiteboardElement],
    excluded: Option<&HashSet<String>>,
) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut count = 0u64;
    for el in elements {
        if excluded.is_some_and(|ex| ex.contains(&el.id)) {
            continue;
        }
        count += 1;
        hash_static_element(&mut h, el);
    }
    h ^ (count << 48)
}

fn compute_static_elements_sig_with_extra(
    elements: &[WhiteboardElement],
    extra: &WhiteboardElement,
) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut count = 0u64;
    for el in elements {
        count += 1;
        hash_static_element(&mut h, el);
    }
    count += 1;
    hash_static_element(&mut h, extra);
    h ^ (count << 48)
}

fn ensure_static_scene_canvas(
    existing: &mut Option<StaticSceneCache>,
    target_w: u32,
    target_h: u32,
) -> Option<HtmlCanvasElement> {
    let off = if let Some(cache) = existing.as_ref() {
        cache.canvas.clone()
    } else {
        let doc = web_sys::window()?.document()?;
        doc.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?
    };
    if off.width() != target_w {
        off.set_width(target_w);
    }
    if off.height() != target_h {
        off.set_height(target_h);
    }
    Some(off)
}

fn draw_notebook_sheet_clip_and_elements(
    ctx: &CanvasRenderingContext2d,
    visible_sheet_ys: &[f64],
    els: &[&WhiteboardElement],
    is_dark: bool,
    on_image_loaded: Option<&Rc<dyn Fn()>>,
    on_need_image_asset: Option<&Rc<dyn Fn(String)>>,
    on_need_pdf_page: Option<&Rc<dyn Fn(String, usize, Option<String>, Option<String>)>>,
    editing_text_id: Option<&str>,
) {
    if visible_sheet_ys.is_empty() || els.is_empty() {
        return;
    }
    let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
    let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
    let needs_clip = els.iter().any(|el| {
        let (ex1, ey1, ex2, ey2) = if el.angle.abs() <= 1e-4 {
            el.bounds()
        } else {
            rotated_aabb(el)
        };
        ex1 < 0.0
            || ex2 > sheet_w
            || !visible_sheet_ys
                .iter()
                .any(|&sy| ey1 >= sy && ey2 <= sy + sheet_h)
    });
    if needs_clip {
        ctx.save();
        ctx.begin_path();
        for &sy in visible_sheet_ys {
            ctx.rect(0.0, sy, sheet_w, sheet_h);
        }
        ctx.clip();
    }
    for el in els {
        let is_editing = editing_text_id == Some(el.id.as_str());
        draw_element(
            ctx,
            el,
            is_dark,
            on_image_loaded,
            on_need_image_asset,
            on_need_pdf_page,
            is_editing,
        );
    }
    if needs_clip {
        ctx.restore();
    }
}

pub fn stamp_element_on_static_cache(
    page: &WhiteboardPage,
    el: &WhiteboardElement,
    target_w: u32,
    target_h: u32,
    dpr: f64,
    is_dark: bool,
) {
    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let zoom_bits = page.camera.zoom.to_bits();
    let asset_gen = SCENE_ASSET_GEN.with(|g| g.get());
    STATIC_SCENE_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(cache) = guard.as_mut() else {
            return;
        };
        if cache.key.page_id != page.id
            || cache.key.target_w != target_w
            || cache.key.target_h != target_h
            || cache.key.snap_x_bits != snap_x.to_bits()
            || cache.key.snap_y_bits != snap_y.to_bits()
            || cache.key.zoom_bits != zoom_bits
            || cache.key.is_dark != is_dark
            || cache.key.notebook_mode != page.is_notebook_mode()
            || cache.key.sheet_count != page.sheet_count.max(1)
            || cache.key.excluded_hash != 0
            || cache.key.asset_gen != asset_gen
        {
            return;
        }
        render_single_element_overlay(&cache.canvas, page, el, dpr, None, is_dark);
        cache.key.elements_sig = compute_static_elements_sig_with_extra(&page.elements, el);
    });
}

pub fn render_camera_gesture_from_static_cache(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    overlay: &RenderOverlay<'_>,
) -> bool {
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    let asset_gen = SCENE_ASSET_GEN.with(|g| g.get());
    let editing_hash = hash_optional_str(overlay.editing_text_id);
    let bg_hash = hash_optional_str(page.background_color.as_deref());
    let elements_sig = compute_static_elements_sig(&page.elements, None);

    let blitted = STATIC_SCENE_CACHE.with(|cell| {
        let guard = cell.borrow();
        let cache = guard.as_ref()?;
        if cache.key.page_id != page.id
            || cache.key.target_w != target_w
            || cache.key.target_h != target_h
            || cache.key.is_dark != overlay.is_dark
            || cache.key.notebook_mode != page.is_notebook_mode()
            || cache.key.sheet_count != page.sheet_count.max(1)
            || cache.key.grid_enabled != page.grid_enabled
            || cache.key.grid_size_bits != page.grid_size.to_bits()
            || cache.key.bg_hash != bg_hash
            || cache.key.editing_text_hash != editing_hash
            || cache.key.excluded_hash != 0
            || cache.key.asset_gen != asset_gen
            || cache.key.elements_sig != elements_sig
        {
            return None;
        }
        let orig_x = f64::from_bits(cache.key.snap_x_bits);
        let orig_y = f64::from_bits(cache.key.snap_y_bits);
        let orig_zoom = f64::from_bits(cache.key.zoom_bits);
        let ratio = page.camera.zoom / orig_zoom.max(1e-4);
        let dx = (page.camera.x - ratio * orig_x).abs();
        let dy = (page.camera.y - ratio * orig_y).abs();
        if !(0.55..=1.85).contains(&ratio) || dx > css_w * 0.48 || dy > css_h * 0.48 {
            return None;
        }
        let ok = render_camera_gesture_preview_from_cache(
            canvas,
            &cache.canvas,
            page,
            orig_x,
            orig_y,
            orig_zoom,
            css_w,
            css_h,
            dpr,
            overlay.is_dark,
        );
        if ok {
            Some(())
        } else {
            None
        }
    });
    if blitted.is_none() {
        return false;
    }
    if !overlay.selected_ids.is_empty() {
        let hide_for_text_edit = overlay.editing_text_id.is_some_and(|edit_id| {
            overlay.selected_ids.len() == 1 && overlay.selected_ids.contains(edit_id)
        });
        if !hide_for_text_edit {
            if let Ok(Some(raw_ctx)) = canvas.get_context("2d") {
                if let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() {
                    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
                    ctx.save();
                    let snap_x = (page.camera.x * dpr).round() / dpr;
                    let snap_y = (page.camera.y * dpr).round() / dpr;
                    let _ = ctx.translate(snap_x, snap_y);
                    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
                    let selected_els: Vec<&WhiteboardElement> = page
                        .elements
                        .iter()
                        .filter(|e| overlay.selected_ids.contains(&e.id))
                        .collect();
                    draw_selection_chrome(&ctx, &selected_els, overlay.selected_ids, page.camera.zoom);
                    ctx.restore();
                }
            }
        }
    }
    true
}

pub fn render_page_to_canvas(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    overlay: &RenderOverlay<'_>,
) {
    let _timing = FrameTiming::start(canvas, false);
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if canvas.width() != target_w {
        canvas.set_width(target_w);
    }
    if canvas.height() != target_h {
        canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = canvas.get_context("2d") else {
        return;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return;
    };

    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let z = page.camera.zoom.max(0.05);
    let margin = 120.0 / z;
    let vis_x1 = -page.camera.x / z - margin;
    let vis_y1 = -page.camera.y / z - margin;
    let vis_x2 = (css_w - page.camera.x) / z + margin;
    let vis_y2 = (css_h - page.camera.y) / z + margin;

    let excluded_non_empty = overlay.excluded_ids.filter(|s| !s.is_empty());
    let static_key = StaticSceneKey {
        page_id: page.id.clone(),
        target_w,
        target_h,
        snap_x_bits: snap_x.to_bits(),
        snap_y_bits: snap_y.to_bits(),
        zoom_bits: page.camera.zoom.to_bits(),
        is_dark: overlay.is_dark,
        notebook_mode: page.is_notebook_mode(),
        sheet_count: page.sheet_count.max(1),
        grid_enabled: page.grid_enabled,
        grid_size_bits: page.grid_size.to_bits(),
        bg_hash: hash_optional_str(page.background_color.as_deref()),
        editing_text_hash: hash_optional_str(overlay.editing_text_id),
        excluded_hash: hash_id_set(excluded_non_empty),
        asset_gen: SCENE_ASSET_GEN.with(|g| g.get()),
        elements_sig: compute_static_elements_sig(&page.elements, excluded_non_empty),
    };

    let visible_sheet_ys: Vec<f64> = STATIC_SCENE_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some(cache) = guard.as_ref() {
            if cache.key == static_key {
                let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                let _ = ctx.draw_image_with_html_canvas_element(&cache.canvas, 0.0, 0.0);
                return cache.visible_sheet_ys.clone();
            }
        }

        let fallback_bg = if page.is_notebook_mode() {
            if overlay.is_dark { "#0d1016" } else { "#e8edf3" }
        } else if overlay.is_dark {
            "#12141a"
        } else {
            "#ffffff"
        };
        let Some(base_canvas) = ensure_static_scene_canvas(&mut guard, target_w, target_h) else {
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            ctx.set_fill_style_str(fallback_bg);
            ctx.fill_rect(0.0, 0.0, css_w, css_h);
            return Vec::new();
        };
        let Ok(Some(raw_bctx)) = base_canvas.get_context("2d") else {
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            ctx.set_fill_style_str(fallback_bg);
            ctx.fill_rect(0.0, 0.0, css_w, css_h);
            return Vec::new();
        };
        let Ok(bctx) = raw_bctx.dyn_into::<CanvasRenderingContext2d>() else {
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            ctx.set_fill_style_str(fallback_bg);
            ctx.fill_rect(0.0, 0.0, css_w, css_h);
            return Vec::new();
        };

        let _ = bctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        bctx.set_image_smoothing_enabled(true);
        let _ = js_sys::Reflect::set(
            bctx.as_ref(),
            &wasm_bindgen::JsValue::from_str("imageSmoothingQuality"),
            &wasm_bindgen::JsValue::from_str("medium"),
        );

        let bg = match (page.background_color.as_deref(), overlay.is_dark) {
            (Some(c), false) if !c.is_empty() => c,
            (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#12141a",
            (Some("#f5faff"), true) => "#0a1018",
            (Some("#fffce8"), true) => "#14120a",
            (Some("#fdf8f6"), true) => "#140d0d",
            (Some(c), true) if !c.is_empty() => c,
            (_, true) => "#12141a",
            (_, false) => "#ffffff",
        };
        if page.is_notebook_mode() {
            let desk_bg = if overlay.is_dark { "#0d1016" } else { "#e8edf3" };
            bctx.set_fill_style_str(desk_bg);
            bctx.fill_rect(0.0, 0.0, css_w, css_h);
        } else {
            bctx.set_fill_style_str(bg);
            bctx.fill_rect(0.0, 0.0, css_w, css_h);
            if page.grid_enabled {
                draw_grid(&bctx, page, css_w, css_h, overlay.is_dark);
            }
        }

        bctx.save();
        let _ = bctx.translate(snap_x, snap_y);
        let _ = bctx.scale(page.camera.zoom, page.camera.zoom);

        let mut sheet_ys: Vec<f64> = Vec::new();
        if page.is_notebook_mode() {
            let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
            let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
            let sheet_gap = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
            let count = page.sheet_count.max(1);
            let border_col = if overlay.is_dark { "#2a3140" } else { "#cbd5e1" };
            let shadow_outer = if overlay.is_dark {
                "rgba(0,0,0,0.28)"
            } else {
                "rgba(15,23,42,0.06)"
            };
            let shadow_inner = if overlay.is_dark {
                "rgba(0,0,0,0.36)"
            } else {
                "rgba(15,23,42,0.09)"
            };
            let grid_col = if overlay.is_dark {
                "rgba(255,255,255,0.08)"
            } else {
                "rgba(15,23,42,0.08)"
            };
            let num_col = if overlay.is_dark {
                "rgba(148,163,184,0.65)"
            } else {
                "rgba(100,116,139,0.75)"
            };
            let step = page.grid_size.max(8.0);
            let stride = sheet_h + sheet_gap;
            let start_idx = if vis_y1 <= sheet_h {
                0
            } else {
                ((vis_y1 - sheet_h) / stride).floor().max(0.0) as u32
            };
            let end_idx = if vis_y2 < 0.0 {
                0
            } else {
                ((vis_y2 / stride).floor().max(0.0) as u32)
                    .saturating_add(1)
                    .min(count)
            };
            for idx in start_idx.min(count)..end_idx {
                let sy = idx as f64 * stride;
                if sy + sheet_h < vis_y1 || sy > vis_y2 {
                    continue;
                }
                sheet_ys.push(sy);

                if z >= 0.35 {
                    bctx.set_fill_style_str(shadow_outer);
                    bctx.fill_rect(3.0, sy + 5.0, sheet_w, sheet_h);
                    bctx.set_fill_style_str(shadow_inner);
                    bctx.fill_rect(1.0, sy + 2.0, sheet_w, sheet_h);
                }

                bctx.set_fill_style_str(bg);
                bctx.fill_rect(0.0, sy, sheet_w, sheet_h);

                bctx.set_stroke_style_str(border_col);
                bctx.set_line_width(1.0 / page.camera.zoom.max(0.25));
                bctx.stroke_rect(0.0, sy, sheet_w, sheet_h);

                if page.grid_enabled && step * z >= 6.0 {
                    bctx.save();
                    bctx.set_stroke_style_str(grid_col);
                    bctx.set_line_width(0.8 / page.camera.zoom.max(0.25));
                    bctx.begin_path();
                    let mut gx = step;
                    while gx < sheet_w {
                        bctx.move_to(gx, sy);
                        bctx.line_to(gx, sy + sheet_h);
                        gx += step;
                    }
                    let mut gy = step;
                    while gy < sheet_h {
                        bctx.move_to(0.0, sy + gy);
                        bctx.line_to(sheet_w, sy + gy);
                        gy += step;
                    }
                    bctx.stroke();
                    bctx.restore();
                }

                if 11.0 * z >= 4.5 {
                    bctx.save();
                    bctx.set_fill_style_str(num_col);
                    bctx.set_font("500 11px Inter, system-ui, sans-serif");
                    bctx.set_text_align("right");
                    bctx.set_text_baseline("bottom");
                    let _ = bctx.fill_text(&format!("Page {}", idx + 1), sheet_w - 18.0, sy + sheet_h - 12.0);
                    bctx.restore();
                }
            }
        }

        let mut visible: Vec<&WhiteboardElement> = Vec::with_capacity(page.elements.len().min(256));
        for el in &page.elements {
            if excluded_non_empty.is_some_and(|ex| ex.contains(&el.id)) {
                continue;
            }
            let is_editing = overlay.editing_text_id == Some(el.id.as_str());
            if is_editing && matches!(el.kind, ElementKind::Text { .. }) {
                continue;
            }
            let (ex1, ey1, ex2, ey2) = if el.angle.abs() <= 1e-4 {
                el.bounds()
            } else {
                rotated_aabb(el)
            };
            if ex2 < vis_x1 || ex1 > vis_x2 || ey2 < vis_y1 || ey1 > vis_y2 {
                continue;
            }
            let stroke_px = (el.style.stroke_width * z).max(0.0);
            let min_vis_px = if z < 0.65 { 1.15 } else { 0.6 };
            if ((ex2 - ex1) * z + stroke_px) < min_vis_px
                && ((ey2 - ey1) * z + stroke_px) < min_vis_px
            {
                continue;
            }
            visible.push(el);
        }
        visible.sort_by_key(|e| e.z_index);

        CURRENT_RENDER_ZOOM.with(|c| c.set(page.camera.zoom));
        if page.is_notebook_mode() {
            draw_notebook_sheet_clip_and_elements(
                &bctx,
                &sheet_ys,
                &visible,
                overlay.is_dark,
                overlay.on_image_loaded.as_ref(),
                overlay.on_need_image_asset.as_ref(),
                overlay.on_need_pdf_page.as_ref(),
                overlay.editing_text_id,
            );
        } else {
            for el in &visible {
                let is_editing = overlay.editing_text_id == Some(el.id.as_str());
                draw_element(
                    &bctx,
                    el,
                    overlay.is_dark,
                    overlay.on_image_loaded.as_ref(),
                    overlay.on_need_image_asset.as_ref(),
                    overlay.on_need_pdf_page.as_ref(),
                    is_editing,
                );
            }
        }
        CURRENT_RENDER_ZOOM.with(|c| c.set(1.0));
        bctx.restore();

        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        let _ = ctx.draw_image_with_html_canvas_element(&base_canvas, 0.0, 0.0);

        *guard = Some(StaticSceneCache {
            canvas: base_canvas,
            key: static_key,
            visible_sheet_ys: sheet_ys.clone(),
        });
        sheet_ys
    });

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    ctx.save();
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);

    if let Some(ex) = excluded_non_empty {
        let mut moving: Vec<&WhiteboardElement> = page
            .elements
            .iter()
            .filter(|el| ex.contains(&el.id))
            .collect();
        moving.sort_by_key(|e| e.z_index);
        CURRENT_RENDER_ZOOM.with(|c| c.set(page.camera.zoom));
        if page.is_notebook_mode() {
            draw_notebook_sheet_clip_and_elements(
                &ctx,
                &visible_sheet_ys,
                &moving,
                overlay.is_dark,
                overlay.on_image_loaded.as_ref(),
                overlay.on_need_image_asset.as_ref(),
                overlay.on_need_pdf_page.as_ref(),
                overlay.editing_text_id,
            );
        } else {
            for el in &moving {
                let is_editing = overlay.editing_text_id == Some(el.id.as_str());
                draw_element(
                    &ctx,
                    el,
                    overlay.is_dark,
                    overlay.on_image_loaded.as_ref(),
                    overlay.on_need_image_asset.as_ref(),
                    overlay.on_need_pdf_page.as_ref(),
                    is_editing,
                );
            }
        }
        CURRENT_RENDER_ZOOM.with(|c| c.set(1.0));
    }

    // Selection chrome (hidden while inline text editor or Excalidraw-style image crop mode is active)
    if !overlay.selected_ids.is_empty() {
        let hide_for_text_edit = overlay.editing_text_id.is_some_and(|edit_id| {
            overlay.selected_ids.len() == 1 && overlay.selected_ids.contains(edit_id)
        });
        let hide_for_image_crop = overlay.cropping_image_id.is_some_and(|crop_id| {
            overlay.selected_ids.len() == 1 && overlay.selected_ids.contains(crop_id)
        });
        if !hide_for_text_edit && !hide_for_image_crop {
            let selected_els: Vec<&WhiteboardElement> = page
                .elements
                .iter()
                .filter(|e| overlay.selected_ids.contains(&e.id))
                .collect();
            draw_selection_chrome(&ctx, &selected_els, overlay.selected_ids, page.camera.zoom);
        }
    }

    // Excalidraw-style Image Crop Mode overlay (ghosted full source frame + bold corner brackets)
    if let Some(crop_id) = overlay.cropping_image_id.filter(|id| overlay.selected_ids.contains(*id)) {
        if let Some(el) = page.elements.iter().find(|e| e.id == crop_id) {
            if let ElementKind::Image { data_url, asset_id, crop, .. } = &el.kind {
                let (x1, y1, x2, y2) = el.bounds();
                let w = (x2 - x1).max(1.0);
                let h = (y2 - y1).max(1.0);
                let c = crop.unwrap_or_default();
                let full_w = w / c.width.clamp(0.01, 1.0);
                let full_h = h / c.height.clamp(0.01, 1.0);
                let full_x = x1 - c.x.clamp(0.0, 1.0) * full_w;
                let full_y = y1 - c.y.clamp(0.0, 1.0) * full_h;
                let inv = 1.0 / page.camera.zoom.max(0.2);

                ctx.save();
                if el.angle.abs() > 1e-4 {
                    let cx = (x1 + x2) * 0.5;
                    let cy = (y1 + y2) * 0.5;
                    let _ = ctx.translate(cx, cy);
                    let _ = ctx.rotate(el.angle);
                    let _ = ctx.translate(-cx, -cy);
                }
                let resolved_crop_url = if !data_url.is_empty() {
                    Some(data_url.clone())
                } else {
                    asset_id
                        .as_deref()
                        .and_then(crate::storage::get_wb_asset_data_url_sync)
                };
                // Ghosted uncropped image preview outside the active crop rect
                if let Some(img) = resolved_crop_url.as_deref().and_then(get_or_load_cached_image) {
                    if img.complete() && img.natural_width() > 0 {
                        ctx.save();
                        ctx.set_global_alpha(0.28);
                        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                            &img, full_x, full_y, full_w, full_h,
                        );
                        ctx.restore();
                        // Re-draw crisp cropped area on top of the ghosted full frame
                        let nw = img.natural_width() as f64;
                        let nh = img.natural_height() as f64;
                        let sx = c.x.clamp(0.0, 1.0) * nw;
                        let sy = c.y.clamp(0.0, 1.0) * nh;
                        let sw = (c.width.clamp(0.01, 1.0) * nw).min(nw - sx).max(1.0);
                        let sh = (c.height.clamp(0.01, 1.0) * nh).min(nh - sy).max(1.0);
                        let _ = ctx.draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                            &img, sx, sy, sw, sh, x1, y1, w, h,
                        );
                    }
                }
                // Subtle full-image boundary dashed guide
                ctx.set_stroke_style_str("rgba(148, 163, 184, 0.7)");
                ctx.set_line_width(1.0 * inv);
                set_stroke_dash(&ctx, StrokeStyle::Dashed, 1.0 * inv);
                ctx.stroke_rect(full_x, full_y, full_w, full_h);

                // Active crop frame + L-shaped corner brackets
                set_stroke_dash(&ctx, StrokeStyle::Solid, 1.0);
                ctx.set_stroke_style_str("#0ea5e9");
                ctx.set_line_width(2.0 * inv);
                ctx.stroke_rect(x1, y1, w, h);

                let arm = (14.0 * inv).min(w * 0.3).min(h * 0.3);
                ctx.set_line_width(3.5 * inv);
                ctx.begin_path();
                // NW
                ctx.move_to(x1, y1 + arm);
                ctx.line_to(x1, y1);
                ctx.line_to(x1 + arm, y1);
                // NE
                ctx.move_to(x2 - arm, y1);
                ctx.line_to(x2, y1);
                ctx.line_to(x2, y1 + arm);
                // SE
                ctx.move_to(x2, y2 - arm);
                ctx.line_to(x2, y2);
                ctx.line_to(x2 - arm, y2);
                // SW
                ctx.move_to(x1 + arm, y2);
                ctx.line_to(x1, y2);
                ctx.line_to(x1, y2 - arm);
                ctx.stroke();
                ctx.restore();
            }
        }
    }

    // Excalidraw-style element snap-binding highlight (when snapping arrow <-> element/text)
    if let Some(bind_id) = overlay.binding_highlight_id {
        if let Some(target) = page.elements.iter().find(|e| e.id == bind_id) {
            let inv = 1.0 / page.camera.zoom.max(0.2);
            let pad = 6.0 * inv;
            let (x1, y1, x2, y2) = target.bounds();
            let cx = (x1 + x2) * 0.5;
            let cy = (y1 + y2) * 0.5;
            ctx.save();
            if target.angle.abs() > 1e-4 {
                let _ = ctx.translate(cx, cy);
                let _ = ctx.rotate(target.angle);
                let _ = ctx.translate(-cx, -cy);
            }
            ctx.set_stroke_style_str("rgba(56, 189, 248, 0.85)");
            ctx.set_fill_style_str("rgba(56, 189, 248, 0.07)");
            ctx.set_line_width(2.0 * inv);
            set_stroke_dash(&ctx, StrokeStyle::Solid, 1.0);
            let rx = x1 - pad;
            let ry = y1 - pad;
            let rw = (x2 - x1) + pad * 2.0;
            let rh = (y2 - y1) + pad * 2.0;
            let rad = (8.0 * inv).min(rw * 0.25).min(rh * 0.25);
            ctx.begin_path();
            ctx.move_to(rx + rad, ry);
            ctx.line_to(rx + rw - rad, ry);
            ctx.quadratic_curve_to(rx + rw, ry, rx + rw, ry + rad);
            ctx.line_to(rx + rw, ry + rh - rad);
            ctx.quadratic_curve_to(rx + rw, ry + rh, rx + rw - rad, ry + rh);
            ctx.line_to(rx + rad, ry + rh);
            ctx.quadratic_curve_to(rx, ry + rh, rx, ry + rh - rad);
            ctx.line_to(rx, ry + rad);
            ctx.quadratic_curve_to(rx, ry, rx + rad, ry);
            ctx.close_path();
            ctx.fill();
            ctx.stroke();
            ctx.restore();
        }
    }

    // Marquee drag box
    if let Some((x1, y1, x2, y2)) = overlay.marquee {
        let rx = x1.min(x2);
        let ry = y1.min(y2);
        let rw = (x2 - x1).abs();
        let rh = (y2 - y1).abs();
        ctx.save();
        ctx.set_fill_style_str("rgba(99, 102, 241, 0.10)");
        ctx.set_stroke_style_str("#6366f1");
        ctx.set_line_width(1.2 / page.camera.zoom.max(0.2));
        ctx.fill_rect(rx, ry, rw, rh);
        ctx.stroke_rect(rx, ry, rw, rh);
    ctx.restore();
}

    // Lasso live candidate preview highlights
    if let Some(cands) = overlay.lasso_candidates {
        if !cands.is_empty() {
            let inv = 1.0 / page.camera.zoom.max(0.2);
            let pad = 4.0 * inv;
            ctx.save();
            ctx.set_stroke_style_str("rgba(99, 102, 241, 0.85)");
            ctx.set_fill_style_str("rgba(99, 102, 241, 0.12)");
            ctx.set_line_width(1.6 * inv);
            set_stroke_dash(&ctx, StrokeStyle::Dashed, 1.4 * inv);
            for el in &page.elements {
                if !cands.contains(&el.id) {
                    continue;
                }
                let (x1, y1, x2, y2) = el.bounds();
                let (ax1, ay1, ax2, ay2) = if el.angle.abs() <= 1e-4 {
                    (x1, y1, x2, y2)
                } else {
                    rotated_aabb(el)
                };
                if ax2 < vis_x1 || ax1 > vis_x2 || ay2 < vis_y1 || ay1 > vis_y2 {
                    continue;
                }
                let cx = (x1 + x2) * 0.5;
                let cy = (y1 + y2) * 0.5;
                ctx.save();
                if el.angle.abs() > 1e-4 {
                    let _ = ctx.translate(cx, cy);
                    let _ = ctx.rotate(el.angle);
                    let _ = ctx.translate(-cx, -cy);
                }
                ctx.fill_rect(x1 - pad, y1 - pad, (x2 - x1) + pad * 2.0, (y2 - y1) + pad * 2.0);
                ctx.stroke_rect(x1 - pad, y1 - pad, (x2 - x1) + pad * 2.0, (y2 - y1) + pad * 2.0);
                ctx.restore();
            }
            ctx.restore();
        }
    }

    // Lasso polygon overlay
    if let Some(poly) = overlay.lasso_points {
        draw_lasso_overlay(&ctx, poly, page.camera.zoom);
    }

    // Laser pointer fading trail
    if !overlay.laser_trail.is_empty() {
        draw_laser_trail(
            &ctx,
            overlay.laser_trail,
            overlay.now_ms,
            page.camera.zoom,
            overlay.laser_color,
            overlay.laser_style,
        );
    }

    // Eraser drag trail
    if !overlay.eraser_trail.is_empty() {
        draw_eraser_trail(
            &ctx,
            overlay.eraser_trail,
            overlay.now_ms,
            page.camera.zoom,
            overlay.is_dark,
        );
    }

    ctx.restore();

    // Screen-space brush / stylus / eraser / laser circular cursor
    if let Some(cur) = overlay.brush_cursor {
        draw_brush_cursor(&ctx, cur, overlay.is_dark);
    }
}

/// Snapshots the current main canvas bitmap into a reusable offscreen `<canvas>`
/// so active panning can blit the scene in O(1) via `drawImage`.
pub fn snapshot_canvas_to_cache(
    src: &HtmlCanvasElement,
    cache: &mut Option<HtmlCanvasElement>,
) {
    let w = src.width();
    let h = src.height();
    if w == 0 || h == 0 {
        return;
    }
    let off = if let Some(existing) = cache.as_ref() {
        existing.clone()
    } else {
        let Some(doc) = web_sys::window().and_then(|win| win.document()) else {
            return;
        };
        let Ok(el) = doc.create_element("canvas") else {
            return;
        };
        let Ok(off_canvas) = el.dyn_into::<HtmlCanvasElement>() else {
            return;
        };
        *cache = Some(off_canvas.clone());
        off_canvas
    };
    if off.width() != w {
        off.set_width(w);
    }
    if off.height() != h {
        off.set_height(h);
    }
    if let Ok(Some(raw_ctx)) = off.get_context("2d") {
        if let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() {
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            ctx.clear_rect(0.0, 0.0, w as f64, h as f64);
            let _ = ctx.draw_image_with_html_canvas_element(src, 0.0, 0.0);
        }
    }
}

/// Returns true when shifting the cached scene bitmap from `(orig_cam_x, orig_cam_y)` by
/// `(dx_css, dy_css)` is pixel-identical to a full render (no infinite grid clipping, and every
/// element or notebook sheet intersecting the new viewport was already fully inside the snapshot).
pub fn pan_snapshot_covers_viewport(
    page: &WhiteboardPage,
    orig_cam_x: f64,
    orig_cam_y: f64,
    dx_css: f64,
    dy_css: f64,
    css_w: f64,
    css_h: f64,
) -> bool {
    if !page.is_notebook_mode() && page.grid_enabled {
        return false;
    }
    if dx_css.abs() >= css_w || dy_css.abs() >= css_h {
        return false;
    }
    let z = page.camera.zoom.max(0.05);
    let pad = 28.0 / z;
    let orig_x1 = -orig_cam_x / z;
    let orig_y1 = -orig_cam_y / z;
    let orig_x2 = (css_w - orig_cam_x) / z;
    let orig_y2 = (css_h - orig_cam_y) / z;

    let new_cam_x = orig_cam_x + dx_css;
    let new_cam_y = orig_cam_y + dy_css;
    let new_x1 = -new_cam_x / z - pad;
    let new_y1 = -new_cam_y / z - pad;
    let new_x2 = (css_w - new_cam_x) / z + pad;
    let new_y2 = (css_h - new_cam_y) / z + pad;

    if page.is_notebook_mode() {
        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
        let total_h = page.notebook_total_height();
        let intersects_new =
            sheet_w + 8.0 >= new_x1 && -4.0 <= new_x2 && total_h + 12.0 >= new_y1 && -4.0 <= new_y2;
        if intersects_new
            && (-4.0 < orig_x1
                || sheet_w + 8.0 > orig_x2
                || -4.0 < orig_y1
                || total_h + 12.0 > orig_y2)
        {
            return false;
        }
    }

    for el in &page.elements {
        let margin = (el.style.stroke_width * 2.0 + 16.0).max(20.0);
        let (ex1, ey1, ex2, ey2) = (
            el.x.min(el.x + el.width) - margin,
            el.y.min(el.y + el.height) - margin,
            el.x.max(el.x + el.width) + margin,
            el.y.max(el.y + el.height) + margin,
        );
        let intersects_new = ex2 >= new_x1 && ex1 <= new_x2 && ey2 >= new_y1 && ey1 <= new_y2;
        if intersects_new && (ex1 < orig_x1 || ex2 > orig_x2 || ey1 < orig_y1 || ey2 > orig_y2) {
            return false;
        }
    }
    true
}

/// Ultra-fast O(1) GPU-blitted pan frame: shifts the cached scene bitmap by `(dx_css, dy_css)`
/// with zero per-frame allocations, sorting, or element tessellation.
pub fn render_pan_preview_from_cache(
    canvas: &HtmlCanvasElement,
    cache: &HtmlCanvasElement,
    page: &WhiteboardPage,
    dx_css: f64,
    dy_css: f64,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    is_dark: bool,
) -> bool {
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if cache.width() != target_w || cache.height() != target_h {
        return false;
    }
    if canvas.width() != target_w {
        canvas.set_width(target_w);
    }
    if canvas.height() != target_h {
        canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return false;
    };
    let bg = if page.is_notebook_mode() {
        if is_dark {
            "#0b0e14"
        } else {
            "#e2e8f0"
        }
    } else {
        match (page.background_color.as_deref(), is_dark) {
            (Some(c), false) if !c.is_empty() => c,
            (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
            (Some("#f5faff"), true) => "#0a1018",
            (Some("#fffce8"), true) => "#14120a",
            (Some("#fdf8f6"), true) => "#140d0d",
            (Some(c), true) if !c.is_empty() => c,
            (_, true) => "#000000",
            (_, false) => "#ffffff",
        }
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.set_fill_style_str(bg);
    ctx.fill_rect(0.0, 0.0, target_w as f64, target_h as f64);
    let ox = (dx_css * dpr).round();
    let oy = (dy_css * dpr).round();
    let _ = ctx.draw_image_with_html_canvas_element(cache, ox, oy);
    true
}

/// Ultra-fast O(1) GPU-blitted affine preview for notebook pan, scroll, pinch, and wheel zoom:
/// transforms the cached scene bitmap from `(orig_x, orig_y, orig_zoom)` to `page.camera`
/// with zero stroke tessellation, sorting, or clipping. A single crisp settle render runs
/// once the gesture finishes or when pan/zoom exceeds the cache window.
pub fn render_camera_gesture_preview_from_cache(
    canvas: &HtmlCanvasElement,
    cache: &HtmlCanvasElement,
    page: &WhiteboardPage,
    orig_x: f64,
    orig_y: f64,
    orig_zoom: f64,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    is_dark: bool,
) -> bool {
    if orig_zoom <= 1e-4 {
        return false;
    }
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if cache.width() != target_w || cache.height() != target_h {
        return false;
    }
    if canvas.width() != target_w {
        canvas.set_width(target_w);
    }
    if canvas.height() != target_h {
        canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return false;
    };
    let bg = if page.is_notebook_mode() {
        if is_dark {
            "#0d1016"
        } else {
            "#e8edf3"
        }
    } else if is_dark {
        "#000000"
    } else {
        "#ffffff"
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.set_fill_style_str(bg);
    ctx.fill_rect(0.0, 0.0, target_w as f64, target_h as f64);
    let ratio = page.camera.zoom / orig_zoom;
    let ox = (page.camera.x - ratio * orig_x) * dpr;
    let oy = (page.camera.y - ratio * orig_y) * dpr;
    if (ratio - 1.0).abs() < 1e-4 {
        let _ = ctx.draw_image_with_html_canvas_element(cache, ox.round(), oy.round());
    } else {
        ctx.set_image_smoothing_enabled(true);
        let _ = js_sys::Reflect::set(
            ctx.as_ref(),
            &wasm_bindgen::JsValue::from_str("imageSmoothingQuality"),
            &wasm_bindgen::JsValue::from_str("low"),
        );
        let dw = (target_w as f64) * ratio;
        let dh = (target_h as f64) * ratio;
        let _ = ctx.draw_image_with_html_canvas_element_and_dw_and_dh(cache, ox, oy, dw, dh);
    }
    true
}

/// Fast-path O(1) frame renderer for active freehand strokes: blits the cached
/// scene bitmap and draws only the in-progress stroke + brush cursor.
#[allow(dead_code)]
pub fn render_active_stroke_over_cache(
    canvas: &HtmlCanvasElement,
    cache: &HtmlCanvasElement,
    page: &WhiteboardPage,
    active_el: &WhiteboardElement,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) -> bool {
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if cache.width() != target_w || cache.height() != target_h {
        return false;
    }
    if canvas.width() != target_w {
        canvas.set_width(target_w);
    }
    if canvas.height() != target_h {
        canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return false;
    };

    // O(1) pixel-aligned blit of cached scene
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let _ = ctx.draw_image_with_html_canvas_element(cache, 0.0, 0.0);

    // Draw only the active freehand stroke in world space
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    ctx.save();
    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
    draw_element(&ctx, active_el, is_dark, None, None, None, false);
    ctx.restore();

    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
    }
    true
}

/// Draws a single WhiteboardElement onto an already-rendered canvas (using the exact
/// same pixel-snapped camera transform as `render_page_to_canvas` so stamped strokes
/// are pixel-identical to full-scene renders).
pub fn render_single_element_overlay(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    active_el: &WhiteboardElement,
    dpr: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    let Ok(Some(raw_ctx)) = canvas.get_context("2d") else {
        return;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return;
    };
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    ctx.save();
    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
    if page.is_notebook_mode() {
        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
        let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
        let sheet_gap = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
        let (_, ey1, _, ey2) = active_el.bounds();
        let count = page.sheet_count.max(1);
        let stride = sheet_h + sheet_gap;
        let start_idx = if ey1 <= sheet_h {
            0
        } else {
            ((ey1 - sheet_h) / stride).floor().max(0.0) as u32
        };
        let end_idx = if ey2 < 0.0 {
            0
        } else {
            ((ey2 / stride).floor().max(0.0) as u32)
                .saturating_add(1)
                .min(count)
        };
        ctx.begin_path();
        let mut clipped = false;
        for idx in start_idx.min(count)..end_idx {
            let sy = idx as f64 * stride;
            if sy + sheet_h >= ey1 && sy <= ey2 {
                ctx.rect(0.0, sy, sheet_w, sheet_h);
                clipped = true;
            }
        }
        if clipped {
            ctx.clip();
        }
    }
    CURRENT_RENDER_ZOOM.with(|c| c.set(page.camera.zoom));
    draw_element(&ctx, active_el, is_dark, None, None, None, false);
    CURRENT_RENDER_ZOOM.with(|c| c.set(1.0));
    ctx.restore();
    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
    }
}

/// Acquires a cached alpha 2D context for the overlay canvas.
/// Uses standard synchronized compositing (`desynchronized: false`) because
/// transparent `desynchronized: true` overlay canvases render as a solid black
/// hardware overlay plane on Android Chromium GPUs, hiding the main canvas.
fn get_overlay_2d_context(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    OVERLAY_CTX_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        if let Some((ref cached_canvas, ref cached_ctx)) = *guard {
            if cached_canvas.is_same_node(Some(canvas.as_ref())) {
                return Some(cached_ctx.clone());
            }
        }
        let opts = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&opts, &JsValue::from_str("alpha"), &JsValue::TRUE);
        let _ = js_sys::Reflect::set(&opts, &JsValue::from_str("desynchronized"), &JsValue::FALSE);
        let raw = canvas
            .get_context_with_context_options("2d", &opts)
            .ok()
            .flatten()
            .or_else(|| canvas.get_context("2d").ok().flatten())?;
        let ctx = raw.dyn_into::<CanvasRenderingContext2d>().ok()?;
        *guard = Some((canvas.clone(), ctx.clone()));
        Some(ctx)
    })
}

const LIVE_PREFIX_MIN_POINTS: usize = 24;
const LIVE_TAIL_KEEP: usize = 6;
const LIVE_BAKE_BATCH: usize = 16;

#[derive(Clone, Copy)]
struct PfOutlineState {
    prev_pressure: f64,
    prev_vx: f64,
    prev_vy: f64,
    pl: (f64, f64),
    pr: (f64, f64),
    is_prev_sharp: bool,
    emitted_count: usize,
    last_radius: f64,
}

struct LiveStrokeCache {
    el_id: String,
    el_x_bits: u64,
    el_y_bits: u64,
    target_w: u32,
    target_h: u32,
    dpr_bits: u64,
    snap_x_bits: u64,
    snap_y_bits: u64,
    zoom_bits: u64,
    base_w_bits: u64,
    enable_thinning: bool,
    has_real_pressure: bool,
    stroke_color: String,
    is_dark: bool,
    nb_sheet_sy_bits: u64,
    prefix_canvas: HtmlCanvasElement,
    prefix_ctx: CanvasRenderingContext2d,
    prefix_dirty: Option<(f64, f64, f64, f64)>,
    tail_dirty: Option<(f64, f64, f64, f64)>,
    raw_committed: usize,
    last_stroke_pt: PfStrokePoint,
    outline_state: PfOutlineState,
    left_overlap: Vec<(f64, f64)>,
    right_overlap: Vec<(f64, f64)>,
}

impl LiveStrokeCache {
    fn matches(
        &self,
        el: &WhiteboardElement,
        target_w: u32,
        target_h: u32,
        dpr: f64,
        snap_x: f64,
        snap_y: f64,
        zoom: f64,
        base_w: f64,
        enable_thinning: bool,
        has_real_pressure: bool,
        stroke_color: &str,
        is_dark: bool,
        nb_sheet_sy_bits: u64,
    ) -> bool {
        self.el_id == el.id
            && self.el_x_bits == el.x.to_bits()
            && self.el_y_bits == el.y.to_bits()
            && self.target_w == target_w
            && self.target_h == target_h
            && self.dpr_bits == dpr.to_bits()
            && self.snap_x_bits == snap_x.to_bits()
            && self.snap_y_bits == snap_y.to_bits()
            && self.zoom_bits == zoom.to_bits()
            && self.base_w_bits == base_w.to_bits()
            && self.enable_thinning == enable_thinning
            && self.has_real_pressure == has_real_pressure
            && self.stroke_color == stroke_color
            && self.is_dark == is_dark
            && self.nb_sheet_sy_bits == nb_sheet_sy_bits
    }

    fn clear_prefix(&mut self) {
        let w = self.prefix_canvas.width();
        let h = self.prefix_canvas.height();
        if w > 0 && h > 0 {
            let _ = self.prefix_ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            if let Some((px, py, pw, ph)) = self.prefix_dirty.take() {
                self.prefix_ctx.clear_rect(px, py, pw, ph);
            }
        } else {
            self.prefix_dirty = None;
        }
        self.tail_dirty = None;
        self.raw_committed = 0;
        self.left_overlap.clear();
        self.right_overlap.clear();
    }
}

fn union_rect(
    a: Option<(f64, f64, f64, f64)>,
    b: Option<(f64, f64, f64, f64)>,
) -> Option<(f64, f64, f64, f64)> {
    match (a, b) {
        (Some((ax, ay, aw, ah)), Some((bx, by, bw, bh))) => {
            let x1 = ax.min(bx);
            let y1 = ay.min(by);
            let x2 = (ax + aw).max(bx + bw);
            let y2 = (ay + ah).max(by + bh);
            Some((x1, y1, x2 - x1, y2 - y1))
        }
        (Some(r), None) | (None, Some(r)) => Some(r),
        (None, None) => None,
    }
}

fn polygon_backing_rect(
    outline: &[(f64, f64)],
    ox: f64,
    oy: f64,
    snap_x: f64,
    snap_y: f64,
    zoom: f64,
    dpr: f64,
    target_w: u32,
    target_h: u32,
    pad_px: f64,
) -> Option<(f64, f64, f64, f64)> {
    if outline.is_empty() {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(px, py) in outline {
        if px.is_finite() && py.is_finite() {
            min_x = min_x.min(ox + px);
            min_y = min_y.min(oy + py);
            max_x = max_x.max(ox + px);
            max_y = max_y.max(oy + py);
        }
    }
    if !min_x.is_finite() {
        return None;
    }
    let tw = target_w as f64;
    let th = target_h as f64;
    let x1 = ((snap_x + min_x * zoom) * dpr - pad_px).floor().clamp(0.0, tw);
    let y1 = ((snap_y + min_y * zoom) * dpr - pad_px).floor().clamp(0.0, th);
    let x2 = ((snap_x + max_x * zoom) * dpr + pad_px).ceil().clamp(0.0, tw);
    let y2 = ((snap_y + max_y * zoom) * dpr + pad_px).ceil().clamp(0.0, th);
    if x2 > x1 && y2 > y1 {
        Some((x1, y1, x2 - x1, y2 - y1))
    } else {
        None
    }
}

fn ensure_prefix_canvas(target_w: u32, target_h: u32) -> Option<(HtmlCanvasElement, CanvasRenderingContext2d)> {
    LIVE_PREFIX_CANVAS.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some((ref canvas, ref ctx)) = *guard {
            if canvas.width() != target_w {
                canvas.set_width(target_w);
            }
            if canvas.height() != target_h {
                canvas.set_height(target_h);
            }
            return Some((canvas.clone(), ctx.clone()));
        }
        let doc = web_sys::window()?.document()?;
        let canvas = doc.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
        canvas.set_width(target_w);
        canvas.set_height(target_h);
        let ctx = canvas.get_context("2d").ok()??.dyn_into::<CanvasRenderingContext2d>().ok()?;
        *guard = Some((canvas.clone(), ctx.clone()));
        Some((canvas, ctx))
    })
}

fn setup_live_world_ctx(
    ctx: &CanvasRenderingContext2d,
    dpr: f64,
    snap_x: f64,
    snap_y: f64,
    zoom: f64,
    nb_sheet_sy: Option<f64>,
) {
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    ctx.set_global_alpha(1.0);
    let _ = ctx.set_line_dash(&js_sys::Array::new());
    ctx.save();
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(zoom, zoom);
    if let Some(sy) = nb_sheet_sy {
        ctx.begin_path();
        ctx.rect(
            0.0,
            sy,
            pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH,
            pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT,
        );
        ctx.clip();
    }
}

thread_local! {
    static CURSOR_DAMAGE: RefCell<Option<(f64, f64, f64)>> = const { RefCell::new(None) };
    static OVERLAY_DIRTY_RECT: RefCell<Option<(f64, f64, f64, f64)>> = const { RefCell::new(None) };
    static OVERLAY_CTX_CACHE: RefCell<Option<(HtmlCanvasElement, CanvasRenderingContext2d)>> = const { RefCell::new(None) };
    static LIVE_PREFIX_CANVAS: RefCell<Option<(HtmlCanvasElement, CanvasRenderingContext2d)>> = const { RefCell::new(None) };
    static LIVE_STROKE_CACHE: RefCell<Option<LiveStrokeCache>> = const { RefCell::new(None) };
    static LIVE_PTS_SCRATCH: RefCell<Vec<[f64; 2]>> = const { RefCell::new(Vec::new()) };
    static LIVE_PRESSURES_SCRATCH: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static LIVE_SP_SCRATCH: RefCell<Vec<PfStrokePoint>> = const { RefCell::new(Vec::new()) };
    static LIVE_LEFT_SCRATCH: RefCell<Vec<(f64, f64)>> = const { RefCell::new(Vec::new()) };
    static LIVE_RIGHT_SCRATCH: RefCell<Vec<(f64, f64)>> = const { RefCell::new(Vec::new()) };
    static LIVE_OUTLINE_SCRATCH: RefCell<Vec<(f64, f64)>> = const { RefCell::new(Vec::new()) };
}

fn reset_overlay_progress(_canvas: &HtmlCanvasElement) {
    CURSOR_DAMAGE.with(|cache| *cache.borrow_mut() = None);
    OVERLAY_DIRTY_RECT.with(|cache| *cache.borrow_mut() = None);
    LIVE_STROKE_CACHE.with(|cache| {
        if let Some(ref mut live) = *cache.borrow_mut() {
            live.clear_prefix();
        }
    });
}

fn pf_append_stroke_points_slice(
    mut prev: PfStrokePoint,
    points: &[[f64; 2]],
    pressures: &[f64],
    start_idx: usize,
    end_idx: usize,
    t: f64,
    treat_last_as_raw: bool,
    out: &mut Vec<PfStrokePoint>,
) -> PfStrokePoint {
    let mut running_length = prev.running_length;
    for i in start_idx..end_idx {
        let p = points[i];
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        let raw_p = pressures.get(i).copied().unwrap_or(0.5);
        let rp = if raw_p.is_finite() && raw_p > 0.01 {
            raw_p.clamp(0.05, 1.0)
        } else {
            0.5
        };
        let (nx, ny) = if treat_last_as_raw && i + 1 == end_idx {
            (p[0], p[1])
        } else {
            (prev.x + (p[0] - prev.x) * t, prev.y + (p[1] - prev.y) * t)
        };
        let dx = prev.x - nx;
        let dy = prev.y - ny;
        let dist = dx.hypot(dy);
        if dist < 1e-4 {
            continue;
        }
        running_length += dist;
        let sp = PfStrokePoint {
            x: nx,
            y: ny,
            pressure: rp,
            vx: dx / dist,
            vy: dy / dist,
            distance: dist,
            running_length,
        };
        out.push(sp);
        prev = sp;
    }
    prev
}

fn pf_find_next_lookahead(
    prev: PfStrokePoint,
    points: &[[f64; 2]],
    pressures: &[f64],
    start_idx: usize,
    t: f64,
) -> Option<PfStrokePoint> {
    let n = points.len();
    for i in start_idx..n {
        let p = points[i];
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        let raw_p = pressures.get(i).copied().unwrap_or(0.5);
        let rp = if raw_p.is_finite() && raw_p > 0.01 {
            raw_p.clamp(0.05, 1.0)
        } else {
            0.5
        };
        let (nx, ny) = if i + 1 == n {
            (p[0], p[1])
        } else {
            (prev.x + (p[0] - prev.x) * t, prev.y + (p[1] - prev.y) * t)
        };
        let dx = prev.x - nx;
        let dy = prev.y - ny;
        let dist = dx.hypot(dy);
        if dist >= 1e-4 {
            return Some(PfStrokePoint {
                x: nx,
                y: ny,
                pressure: rp,
                vx: dx / dist,
                vy: dy / dist,
                distance: dist,
                running_length: prev.running_length + dist,
            });
        }
    }
    None
}

fn pf_step_outline_chunk(
    state: &mut PfOutlineState,
    pts: &[PfStrokePoint],
    next_lookahead: Option<PfStrokePoint>,
    size: f64,
    thinning: f64,
    min_distance: f64,
    simulate_pressure: bool,
    left_pts: &mut Vec<(f64, f64)>,
    right_pts: &mut Vec<(f64, f64)>,
) -> Option<f64> {
    let n = pts.len();
    let sim_scale = (size * 0.65).max(1.5);
    let mut first_radius = None;
    let mut radius = state.last_radius;
    for i in 0..n {
        let pt = pts[i];
        let global_i = state.emitted_count + i;
        let mut pressure = pt.pressure;
        if thinning != 0.0 {
            if simulate_pressure {
                let sp = (pt.distance / sim_scale).min(1.0);
                let rp = (1.0 - sp).min(1.0);
                pressure = (state.prev_pressure
                    + (rp - state.prev_pressure) * (sp * PF_RATE_OF_PRESSURE_CHANGE))
                    .clamp(0.12, 1.0);
            }
            radius = pf_get_stroke_radius(size, thinning, pressure).max(0.25);
        } else {
            radius = (size * 0.5).max(0.25);
        }
        if first_radius.is_none() {
            first_radius = Some(radius);
        }

        let next_pt = pts.get(i + 1).copied().or(next_lookahead);
        let (next_vx, next_vy, next_dprod) = if let Some(np) = next_pt {
            (np.vx, np.vy, pt.vx * np.vx + pt.vy * np.vy)
        } else {
            (pt.vx, pt.vy, 1.0)
        };
        let prev_dprod = pt.vx * state.prev_vx + pt.vy * state.prev_vy;
        let is_point_sharp_corner = prev_dprod < 0.0 && !state.is_prev_sharp;
        let is_next_point_sharp_corner = next_dprod < 0.0;

        if is_point_sharp_corner || is_next_point_sharp_corner {
            let off_x = state.prev_vy * radius;
            let off_y = -state.prev_vx * radius;
            let step = 1.0 / 13.0;
            for s in 0..=13 {
                let t = s as f64 * step;
                let tl = pf_rot_around(pt.x - off_x, pt.y - off_y, pt.x, pt.y, PF_FIXED_PI * t);
                let tr = pf_rot_around(pt.x + off_x, pt.y + off_y, pt.x, pt.y, PF_FIXED_PI * -t);
                left_pts.push(tl);
                right_pts.push(tr);
                state.pl = tl;
                state.pr = tr;
            }
            if is_next_point_sharp_corner {
                state.is_prev_sharp = true;
            }
            state.prev_vx = pt.vx;
            state.prev_vy = pt.vy;
            state.prev_pressure = pressure;
            continue;
        }

        state.is_prev_sharp = false;

        if next_pt.is_none() {
            let off_x = pt.vy * radius;
            let off_y = -pt.vx * radius;
            left_pts.push((pt.x - off_x, pt.y - off_y));
            right_pts.push((pt.x + off_x, pt.y + off_y));
            state.prev_pressure = pressure;
            continue;
        }

        let blend_t = next_dprod.clamp(0.0, 1.0);
        let bx = next_vx + (pt.vx - next_vx) * blend_t;
        let by = next_vy + (pt.vy - next_vy) * blend_t;
        let blen = bx.hypot(by);
        let (nx, ny) = if blen > 1e-6 {
            (by / blen, -bx / blen)
        } else {
            (pt.vy, -pt.vx)
        };
        let tl = (pt.x - nx * radius, pt.y - ny * radius);
        let tr = (pt.x + nx * radius, pt.y + ny * radius);

        let dl_sq = (tl.0 - state.pl.0).powi(2) + (tl.1 - state.pl.1).powi(2);
        if global_i <= 1 || dl_sq > min_distance {
            left_pts.push(tl);
            state.pl = tl;
        }
        let dr_sq = (tr.0 - state.pr.0).powi(2) + (tr.1 - state.pr.1).powi(2);
        if global_i <= 1 || dr_sq > min_distance {
            right_pts.push(tr);
            state.pr = tr;
        }

        state.prev_vx = pt.vx;
        state.prev_vy = pt.vy;
        state.prev_pressure = pressure;
    }
    state.emitted_count += n;
    state.last_radius = radius;
    first_radius
}

fn push_pf_end_cap(
    out: &mut Vec<(f64, f64)>,
    prev_sp: PfStrokePoint,
    last_sp: PfStrokePoint,
    radius: f64,
) {
    let dir_x = last_sp.x - prev_sp.x;
    let dir_y = last_sp.y - prev_sp.y;
    let dir_len = dir_x.hypot(dir_y);
    let (evx, evy) = if dir_len > 1e-6 {
        (dir_x / dir_len, dir_y / dir_len)
    } else {
        (-last_sp.vx, -last_sp.vy)
    };
    let cap_start_x = last_sp.x + evy * radius;
    let cap_start_y = last_sp.y - evx * radius;
    for s in 0..=13 {
        let t = s as f64 / 13.0;
        out.push(pf_rot_around(
            cap_start_x,
            cap_start_y,
            last_sp.x,
            last_sp.y,
            PF_FIXED_PI * t,
        ));
    }
}

fn push_overlap_tail(dst: &mut Vec<(f64, f64)>, src: &[(f64, f64)]) {
    dst.clear();
    let keep = src.len().min(2);
    dst.extend_from_slice(&src[src.len() - keep..]);
}

/// Attempts O(1) incremental wet-ink rendering for opaque solid freehand strokes
/// (`points.len() >= LIVE_PREFIX_MIN_POINTS`). Returns `true` when rendered cleanly
/// onto `overlay_canvas` using the cached settled prefix bitmap + tiny live tail redraw.
#[allow(clippy::too_many_arguments)]
fn try_render_incremental_live_freehand(
    overlay_ctx: &CanvasRenderingContext2d,
    resized: bool,
    el: &WhiteboardElement,
    points: &[[f64; 2]],
    pressures: &[f64],
    predicted_points: &[[f64; 2]],
    target_w: u32,
    target_h: u32,
    dpr: f64,
    snap_x: f64,
    snap_y: f64,
    zoom: f64,
    nb_sheet_sy: Option<f64>,
    stroke_color: &str,
    is_dark: bool,
) -> bool {
    let n = points.len();
    if n < LIVE_PREFIX_MIN_POINTS
        || !matches!(el.style.stroke_style, StrokeStyle::Solid)
        || el.style.opacity < 0.99
    {
        return false;
    }
    let base_w = el.style.stroke_width.max(1.0);
    let enable_thinning = el.style.simulate_pressure;
    let thinning = if enable_thinning { PF_THINNING } else { 0.0 };
    let has_real_pressure = enable_thinning && has_pressure_variation(pressures);
    let simulate_pressure = enable_thinning && !has_real_pressure;
    let streamline = if has_real_pressure { PF_STREAMLINE } else { 0.55 };
    let smoothing = if has_real_pressure { PF_SMOOTHING } else { 0.62 };
    let t = 0.15 + (1.0 - streamline) * 0.85;
    let min_distance = (base_w * smoothing).powi(2);
    let nb_sheet_sy_bits = nb_sheet_sy.unwrap_or(f64::NAN).to_bits();
    let pad_px = (3.5 * dpr).max(4.0);

    LIVE_STROKE_CACHE.with(|cache_cell| {
        let mut cache_opt = cache_cell.borrow_mut();
        let needs_init = resized
            || cache_opt.as_ref().is_none_or(|c| {
                c.raw_committed == 0
                    || n < c.raw_committed
                    || !c.matches(
                        el,
                        target_w,
                        target_h,
                        dpr,
                        snap_x,
                        snap_y,
                        zoom,
                        base_w,
                        enable_thinning,
                        has_real_pressure,
                        stroke_color,
                        is_dark,
                        nb_sheet_sy_bits,
                    )
            });

        if needs_init {
            let Some((prefix_canvas, prefix_ctx)) = ensure_prefix_canvas(target_w, target_h) else {
                return false;
            };
            let commit_end = n.saturating_sub(LIVE_TAIL_KEEP);
            if commit_end < 12 {
                return false;
            }
            let p0 = points[0];
            if !p0[0].is_finite() || !p0[1].is_finite() {
                return false;
            }
            let raw_p0 = pressures.first().copied().unwrap_or(0.5);
            let p0_pr = if raw_p0.is_finite() && raw_p0 > 0.01 {
                raw_p0.clamp(0.05, 1.0)
            } else {
                0.5
            };
            let first_sp = PfStrokePoint {
                x: p0[0],
                y: p0[1],
                pressure: p0_pr,
                vx: 1.0,
                vy: 1.0,
                distance: 0.0,
                running_length: 0.0,
            };

            let init_ok = LIVE_SP_SCRATCH.with(|sp_cell| {
                LIVE_LEFT_SCRATCH.with(|l_cell| {
                    LIVE_RIGHT_SCRATCH.with(|r_cell| {
                        LIVE_OUTLINE_SCRATCH.with(|o_cell| {
                            let mut sp = sp_cell.borrow_mut();
                            sp.clear();
                            sp.push(first_sp);
                            let last_sp = pf_append_stroke_points_slice(
                                first_sp,
                                points,
                                pressures,
                                1,
                                commit_end,
                                t,
                                false,
                                &mut sp,
                            );
                            if sp.len() < 12 || last_sp.running_length < base_w * 6.0 {
                                return None;
                            }
                            sp[0].vx = sp[1].vx;
                            sp[0].vy = sp[1].vy;

                            let mut prev_pressure = sp[0].pressure;
                            if simulate_pressure {
                                let sim_scale = (base_w * 0.65).max(1.5);
                                let warmup = sp.len().min(10);
                                for pt in &sp[..warmup] {
                                    let s = (pt.distance / sim_scale).min(1.0);
                                    let rp = (1.0 - s).min(1.0);
                                    prev_pressure = (prev_pressure
                                        + (rp - prev_pressure) * (s * PF_RATE_OF_PRESSURE_CHANGE))
                                        .clamp(0.12, 1.0);
                                }
                            }
                            let mut state = PfOutlineState {
                                prev_pressure,
                                prev_vx: sp[0].vx,
                                prev_vy: sp[0].vy,
                                pl: (sp[0].x, sp[0].y),
                                pr: (sp[0].x, sp[0].y),
                                is_prev_sharp: false,
                                emitted_count: 0,
                                last_radius: pf_get_stroke_radius(base_w, thinning, sp[0].pressure),
                            };
                            let lookahead =
                                pf_find_next_lookahead(last_sp, points, pressures, commit_end, t);
                            let mut left = l_cell.borrow_mut();
                            let mut right = r_cell.borrow_mut();
                            left.clear();
                            right.clear();
                            let first_r = pf_step_outline_chunk(
                                &mut state,
                                &sp,
                                lookahead,
                                base_w,
                                thinning,
                                min_distance,
                                simulate_pressure,
                                &mut left,
                                &mut right,
                            );
                            if left.len() < 2 || right.len() < 2 {
                                return None;
                            }
                            let mut outline = o_cell.borrow_mut();
                            outline.clear();
                            outline.extend_from_slice(&left);
                            outline.extend(right.iter().rev().copied());
                            let start_r = first_r.unwrap_or(state.last_radius);
                            let r0 = right[0];
                            let l0 = left[0];
                            let first_pt = (sp[0].x, sp[0].y);
                            let start_mid = ((r0.0 + l0.0) * 0.5, (r0.1 + l0.1) * 0.5);
                            let start_anchor =
                                if (start_mid.0 - first_pt.0).hypot(start_mid.1 - first_pt.1)
                                    > start_r * 0.5
                                {
                                    start_mid
                                } else {
                                    first_pt
                                };
                            for s in 1..13 {
                                let ang = PF_FIXED_PI * (s as f64 / 13.0);
                                outline.push(pf_rot_around(
                                    r0.0,
                                    r0.1,
                                    start_anchor.0,
                                    start_anchor.1,
                                    ang,
                                ));
                            }

                            if let Some(ref mut old) = *cache_opt {
                                old.clear_prefix();
                            }
                            if !resized {
                                let _ = overlay_ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                                if let Some((px, py, pw, ph)) =
                                    OVERLAY_DIRTY_RECT.with(|c| c.borrow_mut().take())
                                {
                                    overlay_ctx.clear_rect(px, py, pw, ph);
                                } else {
                                    overlay_ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);
                                }
                            } else {
                                OVERLAY_DIRTY_RECT.with(|c| *c.borrow_mut() = None);
                            }

                            setup_live_world_ctx(&prefix_ctx, dpr, snap_x, snap_y, zoom, nb_sheet_sy);
                            draw_pf_polygon_path(&prefix_ctx, el.x, el.y, &outline, stroke_color);
                            prefix_ctx.restore();

                            setup_live_world_ctx(overlay_ctx, dpr, snap_x, snap_y, zoom, nb_sheet_sy);
                            draw_pf_polygon_path(overlay_ctx, el.x, el.y, &outline, stroke_color);
                            overlay_ctx.restore();

                            let prefix_dirty = polygon_backing_rect(
                                &outline, el.x, el.y, snap_x, snap_y, zoom, dpr, target_w, target_h,
                                pad_px,
                            );
                            let mut left_overlap = Vec::with_capacity(2);
                            let mut right_overlap = Vec::with_capacity(2);
                            push_overlap_tail(&mut left_overlap, &left);
                            push_overlap_tail(&mut right_overlap, &right);
                            Some((
                                prefix_dirty,
                                last_sp,
                                state,
                                left_overlap,
                                right_overlap,
                            ))
                        })
                    })
                })
            });

            let Some((prefix_dirty, last_sp, state, left_overlap, right_overlap)) = init_ok else {
                return false;
            };
            *cache_opt = Some(LiveStrokeCache {
                el_id: el.id.clone(),
                el_x_bits: el.x.to_bits(),
                el_y_bits: el.y.to_bits(),
                target_w,
                target_h,
                dpr_bits: dpr.to_bits(),
                snap_x_bits: snap_x.to_bits(),
                snap_y_bits: snap_y.to_bits(),
                zoom_bits: zoom.to_bits(),
                base_w_bits: base_w.to_bits(),
                enable_thinning,
                has_real_pressure,
                stroke_color: stroke_color.to_string(),
                is_dark,
                nb_sheet_sy_bits,
                prefix_canvas,
                prefix_ctx,
                prefix_dirty,
                tail_dirty: None,
                raw_committed: commit_end,
                last_stroke_pt: last_sp,
                outline_state: state,
                left_overlap,
                right_overlap,
            });
        } else {
            let live = cache_opt.as_mut().unwrap();
            let _ = overlay_ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            if let Some((tx, ty, tw, th)) = live.tail_dirty.take() {
                if tw > 0.0 && th > 0.0 {
                    overlay_ctx.clear_rect(tx, ty, tw, th);
                    let _ = overlay_ctx
                        .draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                            &live.prefix_canvas,
                            tx,
                            ty,
                            tw,
                            th,
                            tx,
                            ty,
                            tw,
                            th,
                        );
                }
            }
        }

        let live = cache_opt.as_mut().unwrap();

        if n >= live.raw_committed + LIVE_BAKE_BATCH + LIVE_TAIL_KEEP {
            let new_commit = n - LIVE_TAIL_KEEP;
            LIVE_SP_SCRATCH.with(|sp_cell| {
                LIVE_LEFT_SCRATCH.with(|l_cell| {
                    LIVE_RIGHT_SCRATCH.with(|r_cell| {
                        LIVE_OUTLINE_SCRATCH.with(|o_cell| {
                            let mut sp = sp_cell.borrow_mut();
                            sp.clear();
                            let last_sp = pf_append_stroke_points_slice(
                                live.last_stroke_pt,
                                points,
                                pressures,
                                live.raw_committed,
                                new_commit,
                                t,
                                false,
                                &mut sp,
                            );
                            if !sp.is_empty() {
                                let lookahead = pf_find_next_lookahead(
                                    last_sp, points, pressures, new_commit, t,
                                );
                                let mut left = l_cell.borrow_mut();
                                let mut right = r_cell.borrow_mut();
                                left.clear();
                                right.clear();
                                left.extend_from_slice(&live.left_overlap);
                                right.extend_from_slice(&live.right_overlap);
                                let ov_l = left.len();
                                let ov_r = right.len();
                                pf_step_outline_chunk(
                                    &mut live.outline_state,
                                    &sp,
                                    lookahead,
                                    base_w,
                                    thinning,
                                    min_distance,
                                    simulate_pressure,
                                    &mut left,
                                    &mut right,
                                );
                                if (left.len() > ov_l || right.len() > ov_r)
                                    && left.len() >= 2
                                    && right.len() >= 2
                                {
                                    let mut outline = o_cell.borrow_mut();
                                    outline.clear();
                                    outline.extend_from_slice(&left);
                                    outline.extend(right.iter().rev().copied());
                                    setup_live_world_ctx(
                                        &live.prefix_ctx,
                                        dpr,
                                        snap_x,
                                        snap_y,
                                        zoom,
                                        nb_sheet_sy,
                                    );
                                    draw_pf_polygon_path(
                                        &live.prefix_ctx,
                                        el.x,
                                        el.y,
                                        &outline,
                                        stroke_color,
                                    );
                                    live.prefix_ctx.restore();

                                    setup_live_world_ctx(
                                        overlay_ctx,
                                        dpr,
                                        snap_x,
                                        snap_y,
                                        zoom,
                                        nb_sheet_sy,
                                    );
                                    draw_pf_polygon_path(
                                        overlay_ctx,
                                        el.x,
                                        el.y,
                                        &outline,
                                        stroke_color,
                                    );
                                    overlay_ctx.restore();

                                    let chunk_rect = polygon_backing_rect(
                                        &outline, el.x, el.y, snap_x, snap_y, zoom, dpr, target_w,
                                        target_h, pad_px,
                                    );
                                    live.prefix_dirty = union_rect(live.prefix_dirty, chunk_rect);
                                    push_overlap_tail(&mut live.left_overlap, &left);
                                    push_overlap_tail(&mut live.right_overlap, &right);
                                }
                                live.last_stroke_pt = last_sp;
                            }
                        });
                    });
                });
            });
            live.raw_committed = new_commit;
        }

        let tail_dirty = LIVE_SP_SCRATCH.with(|sp_cell| {
            LIVE_LEFT_SCRATCH.with(|l_cell| {
                LIVE_RIGHT_SCRATCH.with(|r_cell| {
                    LIVE_OUTLINE_SCRATCH.with(|o_cell| {
                        let mut sp = sp_cell.borrow_mut();
                        sp.clear();
                        let tail_has_pred = !predicted_points.is_empty();
                        let mut last_sp = pf_append_stroke_points_slice(
                            live.last_stroke_pt,
                            points,
                            pressures,
                            live.raw_committed,
                            n,
                            t,
                            !tail_has_pred,
                            &mut sp,
                        );
                        if tail_has_pred {
                            let tail_p = pressures.last().copied().unwrap_or(0.5);
                            let mut pr_scratch = [tail_p; 4];
                            let pred_len = predicted_points.len();
                            if pred_len <= pr_scratch.len() {
                                pr_scratch.fill(tail_p);
                                last_sp = pf_append_stroke_points_slice(
                                    last_sp,
                                    predicted_points,
                                    &pr_scratch[..pred_len],
                                    0,
                                    pred_len,
                                    t,
                                    true,
                                    &mut sp,
                                );
                            } else {
                                LIVE_PRESSURES_SCRATCH.with(|pr_cell| {
                                    let mut pr = pr_cell.borrow_mut();
                                    pr.clear();
                                    pr.resize(pred_len, tail_p);
                                    last_sp = pf_append_stroke_points_slice(
                                        last_sp,
                                        predicted_points,
                                        &pr,
                                        0,
                                        pred_len,
                                        t,
                                        true,
                                        &mut sp,
                                    );
                                });
                            }
                        }
                        if sp.is_empty() {
                            return None;
                        }
                        let mut tail_state = live.outline_state;
                        let mut left = l_cell.borrow_mut();
                        let mut right = r_cell.borrow_mut();
                        left.clear();
                        right.clear();
                        left.extend_from_slice(&live.left_overlap);
                        right.extend_from_slice(&live.right_overlap);
                        pf_step_outline_chunk(
                            &mut tail_state,
                            &sp,
                            None,
                            base_w,
                            thinning,
                            min_distance,
                            simulate_pressure,
                            &mut left,
                            &mut right,
                        );
                        if left.is_empty() || right.is_empty() {
                            return None;
                        }
                        let prev_sp = if sp.len() >= 2 {
                            sp[sp.len() - 2]
                        } else {
                            live.last_stroke_pt
                        };
                        let mut outline = o_cell.borrow_mut();
                        outline.clear();
                        outline.extend_from_slice(&left);
                        push_pf_end_cap(&mut outline, prev_sp, last_sp, tail_state.last_radius);
                        outline.extend(right.iter().rev().copied());
                        if outline.len() < 3 {
                            return None;
                        }

                        setup_live_world_ctx(overlay_ctx, dpr, snap_x, snap_y, zoom, nb_sheet_sy);
                        draw_pf_polygon_path(overlay_ctx, el.x, el.y, &outline, stroke_color);
                        overlay_ctx.restore();

                        polygon_backing_rect(
                            &outline, el.x, el.y, snap_x, snap_y, zoom, dpr, target_w, target_h,
                            pad_px,
                        )
                    })
                })
            })
        });
        live.tail_dirty = tail_dirty;
        let total_dirty = union_rect(live.prefix_dirty, tail_dirty);
        OVERLAY_DIRTY_RECT.with(|c| *c.borrow_mut() = total_dirty);
        true
    })
}

/// Draws the in-progress stroke onto the transparent overlay canvas using the exact same
/// Excalidraw `perfect-freehand` outline renderer as the committed scene, clearing only
/// the previous stroke's dirty bounding box in backing-store pixels.
pub fn render_active_stroke_to_overlay(
    overlay_canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    active_el: &WhiteboardElement,
    predicted_points: &[[f64; 2]],
    local_bounds_hint: Option<(f64, f64, f64, f64)>,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    let _timing = FrameTiming::start(overlay_canvas, true);
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    let resized = overlay_canvas.width() != target_w || overlay_canvas.height() != target_h;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Some(ctx) = get_overlay_2d_context(overlay_canvas) else {
        reset_overlay_progress(overlay_canvas);
        return;
    };

    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let nb_sheet_sy = if page.is_notebook_mode() {
        let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
        let sheet_gap = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
        let sidx = page.notebook_nearest_sheet_index(active_el.y);
        Some(sidx as f64 * (sheet_h + sheet_gap))
    } else {
        None
    };

    if brush_cursor.is_none() && !active_el.style.is_highlighter {
        if let ElementKind::Freehand { points, pressures } = &active_el.kind {
            if points.len() >= LIVE_PREFIX_MIN_POINTS {
                let stroke_col = resolve_theme_stroke_str(&active_el.style.stroke_color, is_dark);
                if try_render_incremental_live_freehand(
                    &ctx,
                    resized,
                    active_el,
                    points,
                    pressures,
                    predicted_points,
                    target_w,
                    target_h,
                    dpr,
                    snap_x,
                    snap_y,
                    page.camera.zoom,
                    nb_sheet_sy,
                    stroke_col,
                    is_dark,
                ) {
                    return;
                }
            }
        }
    }

    LIVE_STROKE_CACHE.with(|cache| {
        if let Some(ref mut live) = *cache.borrow_mut() {
            if live.raw_committed > 0 {
                live.clear_prefix();
            }
        }
    });

    if !resized {
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        let prev = OVERLAY_DIRTY_RECT.with(|c| c.borrow_mut().take());
        if let Some((px, py, pw, ph)) = prev {
            ctx.clear_rect(px, py, pw, ph);
        } else {
            ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);
        }
    } else {
        OVERLAY_DIRTY_RECT.with(|c| *c.borrow_mut() = None);
    }

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    ctx.save();
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
    if let Some(sy) = nb_sheet_sy {
        ctx.begin_path();
        ctx.rect(
            0.0,
            sy,
            pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH,
            pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT,
        );
        ctx.clip();
    }
    CURRENT_RENDER_ZOOM.with(|c| c.set(page.camera.zoom));
    if let ElementKind::Freehand { points, pressures } = &active_el.kind {
        ctx.save();
        if active_el.style.is_highlighter && !is_dark {
            let _ = ctx.set_global_composite_operation("multiply");
        }
        ctx.set_global_alpha(active_el.style.opacity.clamp(0.05, 1.0));
        set_stroke_dash(&ctx, active_el.style.stroke_style, active_el.style.stroke_width);
        let stroke_col = resolve_theme_stroke_str(&active_el.style.stroke_color, is_dark);
        draw_live_freehand(&ctx, active_el, points, pressures, predicted_points, stroke_col);
        ctx.restore();
    } else {
        draw_element(&ctx, active_el, is_dark, None, None, None, false);
    }
    CURRENT_RENDER_ZOOM.with(|c| c.set(1.0));
    ctx.restore();

    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
        OVERLAY_DIRTY_RECT.with(|c| *c.borrow_mut() = None);
    } else {
        let (mut wx1, mut wy1, mut wx2, mut wy2) = if let Some((lx1, ly1, lx2, ly2)) = local_bounds_hint {
            (
                active_el.x + lx1,
                active_el.y + ly1,
                active_el.x + lx2,
                active_el.y + ly2,
            )
        } else {
            active_el.bounds()
        };
        for p in predicted_points {
            let px = active_el.x + p[0];
            let py = active_el.y + p[1];
            wx1 = wx1.min(px);
            wy1 = wy1.min(py);
            wx2 = wx2.max(px);
            wy2 = wy2.max(py);
        }
        let pad = (active_el.style.stroke_width.max(1.0) * page.camera.zoom + 10.0) * dpr;
        let x1 = ((snap_x + wx1 * page.camera.zoom) * dpr - pad).floor().max(0.0);
        let y1 = ((snap_y + wy1 * page.camera.zoom) * dpr - pad).floor().max(0.0);
        let x2 = ((snap_x + wx2 * page.camera.zoom) * dpr + pad)
            .ceil()
            .min(target_w as f64);
        let y2 = ((snap_y + wy2 * page.camera.zoom) * dpr + pad)
            .ceil()
            .min(target_h as f64);
        let rect = if x2 > x1 && y2 > y1 {
            Some((x1, y1, x2 - x1, y2 - y1))
        } else {
            None
        };
        OVERLAY_DIRTY_RECT.with(|c| *c.borrow_mut() = rect);
    }
}

/// Renders ONLY the hover brush/eraser/laser cursor onto the dedicated transparent
/// overlay `<canvas>` in O(1) without touching or re-rendering the main scene canvas.
#[allow(dead_code)]
pub fn render_cursor_to_overlay(
    overlay_canvas: &HtmlCanvasElement,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    let resized = overlay_canvas.width() != target_w || overlay_canvas.height() != target_h;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Some(ctx) = get_overlay_2d_context(overlay_canvas) else {
        return;
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    CURSOR_DAMAGE.with(|cache| {
        let mut slot = cache.borrow_mut();
        if !resized {
            if let Some((x, y, radius)) = *slot {
                if radius > 0.0 {
                    ctx.clear_rect(x - radius, y - radius, 2.0 * radius + 1.0, 2.0 * radius + 1.0);
                }
            } else {
                ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);
            }
        }
        *slot = brush_cursor.as_ref().map(|cur| {
            (
                (cur.screen_x * dpr).floor(),
                (cur.screen_y * dpr).floor(),
                ((cur.radius_px.clamp(9.0, 64.0) + 6.0) * dpr).ceil(),
            )
        });
    });
    if let Some(cur) = brush_cursor {
        let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        ctx.set_image_smoothing_enabled(true);
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
        draw_brush_cursor(&ctx, cur, is_dark);
    }
}

/// Renders the fading laser pointer trail and optional cursor strictly onto the
/// lightweight transparent overlay `<canvas>` in O(1) without touching the main scene.
pub fn render_laser_overlay(
    overlay_canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    laser_trail: &[TrailPoint],
    now_ms: f64,
    laser_color: &str,
    laser_style: LaserStyle,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    reset_overlay_progress(overlay_canvas);
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    let resized = overlay_canvas.width() != target_w || overlay_canvas.height() != target_h;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Some(ctx) = get_overlay_2d_context(overlay_canvas) else {
        return;
    };
    if !resized {
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);
    }
    if laser_trail.is_empty() && brush_cursor.is_none() {
        return;
    }

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");

    if !laser_trail.is_empty() {
        ctx.save();
        let snap_x = (page.camera.x * dpr).round() / dpr;
        let snap_y = (page.camera.y * dpr).round() / dpr;
        let _ = ctx.translate(snap_x, snap_y);
        let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
        draw_laser_trail(&ctx, laser_trail, now_ms, page.camera.zoom, laser_color, laser_style);
        ctx.restore();
    }

    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
    }
}

/// Renders the fading eraser trail and precision brush cursor strictly onto the
/// lightweight transparent overlay `<canvas>` in O(1) without touching the main scene.
pub fn render_eraser_overlay(
    overlay_canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    eraser_trail: &[TrailPoint],
    now_ms: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    reset_overlay_progress(overlay_canvas);
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Some(ctx) = get_overlay_2d_context(overlay_canvas) else {
        return;
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);

    if eraser_trail.len() < 2 && brush_cursor.is_none() {
        return;
    }

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");

    if eraser_trail.len() >= 2 {
        ctx.save();
        let snap_x = (page.camera.x * dpr).round() / dpr;
        let snap_y = (page.camera.y * dpr).round() / dpr;
        let _ = ctx.translate(snap_x, snap_y);
        let _ = ctx.scale(page.camera.zoom, page.camera.zoom);
        draw_eraser_trail(&ctx, eraser_trail, now_ms, page.camera.zoom, is_dark);
        ctx.restore();
    }

    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
    }
}

/// Clears the transparent active-stroke overlay `<canvas>`.
pub fn clear_overlay_canvas(overlay_canvas: &HtmlCanvasElement) {
    reset_overlay_progress(overlay_canvas);
    let w = overlay_canvas.width();
    let h = overlay_canvas.height();
    if w == 0 || h == 0 {
        return;
    }
    if let Some(ctx) = get_overlay_2d_context(overlay_canvas) {
        let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        ctx.clear_rect(0.0, 0.0, w as f64, h as f64);
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct TrailPoint {
    pub x: f64,
    pub y: f64,
    pub t: f64,
    pub stroke_id: u32,
}

fn hex_to_rgb_tuple(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return (r, g, b);
        }
    }
    (239, 68, 68)
}

fn draw_brush_cursor(ctx: &CanvasRenderingContext2d, cur: BrushCursorOverlay<'_>, is_dark: bool) {
    let _ = cur.is_stylus;
    ctx.save();
    if cur.is_laser {
        let (r, g, b) = hex_to_rgb_tuple(cur.color);
        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, 9.0, 0.0, std::f64::consts::TAU);
        ctx.set_fill_style_str(&format!("rgba({r}, {g}, {b}, 0.25)"));
        ctx.fill();
        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, 4.0, 0.0, std::f64::consts::TAU);
        ctx.set_fill_style_str(&format!("rgb({r}, {g}, {b})"));
        ctx.fill();
        ctx.restore();
        return;
    }

    if cur.is_eraser {
        let rad = cur.radius_px.clamp(3.0, 64.0);
        // Outer contrast halo so eraser ring is readable over any background
        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, rad + 0.8, 0.0, std::f64::consts::TAU);
        ctx.set_stroke_style_str(if is_dark {
            "rgba(0, 0, 0, 0.65)"
        } else {
            "rgba(255, 255, 255, 0.85)"
        });
        ctx.set_line_width(2.0);
        ctx.stroke();

        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
        ctx.set_fill_style_str(if is_dark {
            "rgba(248, 250, 252, 0.10)"
        } else {
            "rgba(15, 23, 42, 0.06)"
        });
        ctx.fill();
        ctx.set_stroke_style_str(if is_dark { "#e2e8f0" } else { "#334155" });
        ctx.set_line_width(1.3);
        ctx.stroke();
    } else {
        // High-contrast circular dot cursor for mouse & stylus matching stroke color and size
        let rad = cur.radius_px.clamp(2.5, 64.0);
        let fill_col = if cur.color == "transparent" {
            if is_dark {
                "#e2e8f0".to_string()
            } else {
                "#1e1e1e".to_string()
            }
        } else {
            resolve_theme_stroke(cur.color, is_dark)
        };
        let halo_col = if is_dark {
            "rgba(0, 0, 0, 0.65)"
        } else {
            "rgba(255, 255, 255, 0.92)"
        };

        // Outer contrast halo so dot cursor remains legible over PDFs, images, and dark/light boards
        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, rad + 1.0, 0.0, std::f64::consts::TAU);
        ctx.set_stroke_style_str(halo_col);
        ctx.set_line_width(2.0);
        ctx.stroke();

        ctx.begin_path();
        let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
        ctx.set_fill_style_str(&fill_col);
        ctx.fill();
    }
    ctx.restore();
}

#[allow(dead_code)]
pub fn draw_lasso_overlay(ctx: &CanvasRenderingContext2d, poly: &[[f64; 2]], zoom: f64) {
    if poly.len() < 2 {
        return;
    }
    ctx.save();
    ctx.begin_path();
    ctx.move_to(poly[0][0], poly[0][1]);
    for pt in &poly[1..] {
        ctx.line_to(pt[0], pt[1]);
    }
    ctx.close_path();
    ctx.set_fill_style_str("rgba(99, 102, 241, 0.10)");
    ctx.fill();
    ctx.set_stroke_style_str("#6366f1");
    ctx.set_line_width(1.6 / zoom.max(0.2));
    set_stroke_dash(ctx, StrokeStyle::Dashed, 1.4 / zoom.max(0.2));
    ctx.stroke();
    ctx.restore();
}

#[allow(dead_code)]
pub fn draw_laser_trail(
    ctx: &CanvasRenderingContext2d,
    trail: &[TrailPoint],
    now_ms: f64,
    zoom: f64,
    color_hex: &str,
    style: LaserStyle,
) {
    if trail.is_empty() {
        return;
    }
    let (r, g, b) = hex_to_rgb_tuple(color_hex);
    let inv = 1.0 / zoom.max(0.2);
    let max_age = match style {
        LaserStyle::Dot => 180.0,
        LaserStyle::Beam => 850.0,
        LaserStyle::Trail => 1600.0,
    };
    ctx.save();
    ctx.set_line_cap("round");
    ctx.set_line_join("round");

    if style != LaserStyle::Dot && trail.len() >= 2 {
        for i in 1..trail.len() {
            let p0 = trail[i - 1];
            let p1 = trail[i];
            // Never bridge across separate pointer-down strokes (fixes jumping-line glitch)
            if p0.stroke_id != p1.stroke_id {
                continue;
            }
            let age = (now_ms - p1.t).max(0.0);
            let life = (1.0 - age / max_age).clamp(0.0, 1.0);
            if life <= 0.01 {
                continue;
            }
            let smooth_life = life * life;
            let (mid_x, mid_y) = if i + 1 < trail.len() && trail[i + 1].stroke_id == p1.stroke_id {
                ((p1.x + trail[i + 1].x) * 0.5, (p1.y + trail[i + 1].y) * 0.5)
            } else {
                (p1.x, p1.y)
            };
            let (prev_x, prev_y) = if i >= 2 && trail[i - 2].stroke_id == p0.stroke_id {
                ((trail[i - 2].x + p0.x) * 0.5, (trail[i - 2].y + p0.y) * 0.5)
            } else {
                (p0.x, p0.y)
            };

            // Outer glow
            ctx.begin_path();
            ctx.move_to(prev_x, prev_y);
            ctx.quadratic_curve_to(p0.x, p0.y, mid_x, mid_y);
            ctx.set_stroke_style_str(&format!("rgba({r}, {g}, {b}, {:.3})", smooth_life * 0.30));
            ctx.set_line_width((11.0 * smooth_life + 2.5) * inv);
            ctx.stroke();

            // Core beam
            ctx.begin_path();
            ctx.move_to(prev_x, prev_y);
            ctx.quadratic_curve_to(p0.x, p0.y, mid_x, mid_y);
            ctx.set_stroke_style_str(&format!("rgba({r}, {g}, {b}, {:.3})", life * 0.96));
            ctx.set_line_width((4.2 * smooth_life + 1.0) * inv);
            ctx.stroke();
        }
    }

    // Crisp glowing tip dot at the newest point
    if let Some(tip) = trail.last() {
        let age = (now_ms - tip.t).max(0.0);
        let life = (1.0 - age / max_age).clamp(0.0, 1.0);
        if life > 0.05 {
            ctx.begin_path();
            let _ = ctx.arc(tip.x, tip.y, (9.5 * life + 2.0) * inv, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&format!("rgba({r}, {g}, {b}, {:.3})", life * 0.28));
            ctx.fill();

            ctx.begin_path();
            let _ = ctx.arc(tip.x, tip.y, (4.2 * life + 1.0) * inv, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&format!("rgba({r}, {g}, {b}, {:.3})", life * 0.98));
            ctx.fill();
        }
    }
    ctx.restore();
}

#[allow(dead_code)]
pub fn draw_eraser_trail(
    ctx: &CanvasRenderingContext2d,
    trail: &[TrailPoint],
    now_ms: f64,
    zoom: f64,
    is_dark: bool,
) {
    if trail.len() < 2 {
        return;
    }
    let inv = 1.0 / zoom.max(0.2);
    ctx.save();
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    let mut in_path = false;
    let mut path_stroke_id = 0u32;
    let mut max_life = 0.0f64;
    let flush = |ctx: &CanvasRenderingContext2d, in_path: &mut bool, life: &mut f64| {
        if *in_path && *life > 0.01 {
            let color = if is_dark {
                format!("rgba(248, 250, 252, {:.3})", *life * 0.30)
            } else {
                format!("rgba(100, 116, 139, {:.3})", *life * 0.30)
            };
            ctx.set_stroke_style_str(&color);
            ctx.set_line_width((8.0 * *life + 2.5) * inv);
            ctx.stroke();
        }
        *in_path = false;
        *life = 0.0;
    };
    for i in 1..trail.len() {
        let p0 = trail[i - 1];
        let p1 = trail[i];
        if p0.stroke_id != p1.stroke_id {
            flush(ctx, &mut in_path, &mut max_life);
            continue;
        }
        let age = (now_ms - p1.t).max(0.0);
        let life = (1.0 - age / 280.0).clamp(0.0, 1.0);
        if life <= 0.01 {
            flush(ctx, &mut in_path, &mut max_life);
            continue;
        }
        let (prev_x, prev_y) = if i >= 2 && trail[i - 2].stroke_id == p0.stroke_id {
            ((trail[i - 2].x + p0.x) * 0.5, (trail[i - 2].y + p0.y) * 0.5)
        } else {
            (p0.x, p0.y)
        };
        let (mid_x, mid_y) = if i + 1 < trail.len() && trail[i + 1].stroke_id == p1.stroke_id {
            ((p1.x + trail[i + 1].x) * 0.5, (p1.y + trail[i + 1].y) * 0.5)
        } else {
            (p1.x, p1.y)
        };
        if !in_path || path_stroke_id != p1.stroke_id {
            flush(ctx, &mut in_path, &mut max_life);
            ctx.begin_path();
            ctx.move_to(prev_x, prev_y);
            in_path = true;
            path_stroke_id = p1.stroke_id;
        }
        max_life = max_life.max(life);
        ctx.quadratic_curve_to(p0.x, p0.y, mid_x, mid_y);
    }
    flush(ctx, &mut in_path, &mut max_life);
    ctx.restore();
}

thread_local! {
    static MINIMAP_CACHE: RefCell<Option<MinimapContentCache>> = const { RefCell::new(None) };
}

struct MinimapContentCache {
    canvas: HtmlCanvasElement,
    key: (String, bool, bool, u32, usize, u64, u64, u64, u64),
    transform: (f64, f64, f64),
}

fn minimap_elements_fingerprint(elements: &[WhiteboardElement]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for el in elements {
        let (x1, y1, x2, y2) = el.bounds();
        for v in [
            (x1 * 4.0).round() as i64 as u64,
            (y1 * 4.0).round() as i64 as u64,
            (x2 * 4.0).round() as i64 as u64,
            (y2 * 4.0).round() as i64 as u64,
            el.z_index as u64,
        ] {
            h ^= v;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Computes world-to-minimap transform `(origin_x, origin_y, scale)` and renders a lightweight minimap.
/// When `frozen_tf` is `Some`, keeps world-to-minimap bounds stable (used during minimap drag)
/// and reuses a tiny offscreen content layer across camera-only frames.
pub fn render_minimap(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
    is_dark: bool,
    frozen_tf: Option<(f64, f64, f64)>,
    camera_gesture: bool,
) -> (f64, f64, f64) {
    let mw = MINIMAP_WIDTH;
    let mh = MINIMAP_HEIGHT;
    if canvas.width() != mw as u32 {
        canvas.set_width(mw as u32);
    }
    if canvas.height() != mh as u32 {
        canvas.set_height(mh as u32);
    }
    let z = page.camera.zoom.max(0.05);
    let vx1 = -page.camera.x / z;
    let vy1 = -page.camera.y / z;
    let vx2 = (viewport_w - page.camera.x) / z;
    let vy2 = (viewport_h - page.camera.y) / z;

    let view = (vx1, vy1, vx2, vy2);
    if camera_gesture && frozen_tf.is_none() {
        let reused = MINIMAP_CACHE.with(|cell| {
            let guard = cell.borrow();
            let cache = guard.as_ref()?;
            let (page_id, dark, notebook_mode, sheets, count, ..) = &cache.key;
            let tf = cache.transform;
            let (x, y, scale) = tf;
            if page_id != &page.id || *dark != is_dark || *notebook_mode != page.is_notebook_mode()
                || *sheets != page.sheet_count.max(1) || *count != page.elements.len()
                || vx1 < x || vy1 < y || (vx2 - x) * scale > mw || (vy2 - y) * scale > mh
            {
                return None;
            }
            let ctx = canvas.get_context("2d").ok()??.dyn_into::<CanvasRenderingContext2d>().ok()?;
            ctx.draw_image_with_html_canvas_element(&cache.canvas, 0.0, 0.0).ok()?;
            draw_minimap_viewport(&ctx, view, tf);
            Some(tf)
        });
        if let Some(tf) = reused {
            return tf;
        }
    }

    let (origin_x, origin_y, scale) = if let Some(tf) = frozen_tf {
        (tf.0, tf.1, tf.2.max(1e-6))
    } else {
        let mut min_x = vx1;
        let mut min_y = vy1;
        let mut max_x = vx2;
        let mut max_y = vy2;
        if page.is_notebook_mode() {
            let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
            let total_h = page.notebook_total_height();
            min_x = min_x.min(0.0);
            min_y = min_y.min(0.0);
            max_x = max_x.max(sheet_w);
            max_y = max_y.max(total_h);
        }
        for el in &page.elements {
            let (x1, y1, x2, y2) = el.bounds();
            min_x = min_x.min(x1);
            min_y = min_y.min(y1);
            max_x = max_x.max(x2);
            max_y = max_y.max(y2);
        }
        let pad = 160.0;
        min_x -= pad;
        min_y -= pad;
        max_x += pad;
        max_y += pad;

        let world_w = (max_x - min_x).max(400.0);
        let world_h = (max_y - min_y).max(300.0);
        let s = (((mw - 12.0) / world_w).min((mh - 12.0) / world_h)).max(1e-6);
        let ox = (mw - world_w * s) * 0.5;
        let oy = (mh - world_h * s) * 0.5;
        (min_x - ox / s, min_y - oy / s, s)
    };

    let cache_key = (
        page.id.clone(),
        is_dark,
        page.is_notebook_mode(),
        page.sheet_count.max(1),
        page.elements.len(),
        minimap_elements_fingerprint(&page.elements),
        (origin_x * 10.0).round() as i64 as u64,
        (origin_y * 10.0).round() as i64 as u64,
        (scale * 100_000.0).round() as i64 as u64,
    );

    if let Ok(Some(raw_ctx)) = canvas.get_context("2d") {
        if let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() {
            let drew_from_cache = MINIMAP_CACHE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let need_rebuild = guard.as_ref().is_none_or(|c| c.key != cache_key);
                if need_rebuild {
                    let off = if let Some(existing) = guard.as_ref() {
                        existing.canvas.clone()
                    } else if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                        match doc
                            .create_element("canvas")
                            .ok()
                            .and_then(|el| el.dyn_into::<HtmlCanvasElement>().ok())
                        {
                            Some(c) => {
                                c.set_width(mw as u32);
                                c.set_height(mh as u32);
                                c
                            }
                            None => return false,
                        }
                    } else {
                        return false;
                    };
                    if let Ok(Some(raw_off)) = off.get_context("2d") {
                        if let Ok(octx) = raw_off.dyn_into::<CanvasRenderingContext2d>() {
                            draw_minimap_content(&octx, page, origin_x, origin_y, scale, mw, mh, is_dark);
                            *guard = Some(MinimapContentCache {
                                canvas: off,
                                key: cache_key.clone(),
                                transform: (origin_x, origin_y, scale),
                            });
                        } else {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
                if let Some(cached) = guard.as_ref() {
                    let _ = ctx.draw_image_with_html_canvas_element(&cached.canvas, 0.0, 0.0);
                    true
                } else {
                    false
                }
            });

            if !drew_from_cache {
                draw_minimap_content(&ctx, page, origin_x, origin_y, scale, mw, mh, is_dark);
            }

            draw_minimap_viewport(&ctx, view, (origin_x, origin_y, scale));
        }
    }
    (origin_x, origin_y, scale)
}

fn draw_minimap_viewport(
    ctx: &CanvasRenderingContext2d,
    (vx1, vy1, vx2, vy2): (f64, f64, f64, f64),
    (origin_x, origin_y, scale): (f64, f64, f64),
) {
    let bx = (vx1 - origin_x) * scale;
    let by = (vy1 - origin_y) * scale;
    let bw = ((vx2 - vx1) * scale).max(8.0);
    let bh = ((vy2 - vy1) * scale).max(6.0);
    ctx.set_fill_style_str("rgba(99, 102, 241, 0.14)");
    ctx.set_stroke_style_str("#6366f1");
    ctx.set_line_width(1.25);
    ctx.fill_rect(bx, by, bw, bh);
    ctx.stroke_rect(bx, by, bw, bh);
}

fn draw_minimap_content(
    ctx: &CanvasRenderingContext2d,
    page: &WhiteboardPage,
    origin_x: f64,
    origin_y: f64,
    scale: f64,
    mw: f64,
    mh: f64,
    is_dark: bool,
) {
    ctx.set_fill_style_str(if is_dark { "#18181b" } else { "#f8fafc" });
    ctx.fill_rect(0.0, 0.0, mw, mh);

    // Notebook paper sheets
    if page.is_notebook_mode() {
        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
        let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
        let stride = sheet_h + pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
        let count = page.sheet_count.max(1);
        ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#ffffff" });
        ctx.set_stroke_style_str(if is_dark { "#3f3f46" } else { "#cbd5e1" });
        ctx.set_line_width(0.75);
        for idx in 0..count {
            let sy = idx as f64 * stride;
            let rx = (0.0 - origin_x) * scale;
            let ry = (sy - origin_y) * scale;
            let rw = (sheet_w * scale).max(3.0);
            let rh = (sheet_h * scale).max(3.0);
            ctx.fill_rect(rx, ry, rw, rh);
            ctx.stroke_rect(rx, ry, rw, rh);
        }
    }

    // Elements simplified
    ctx.set_fill_style_str(if is_dark {
        "rgba(148, 163, 184, 0.65)"
    } else {
        "rgba(71, 85, 105, 0.52)"
    });
    for el in &page.elements {
        let (x1, y1, x2, y2) = el.bounds();
        let rx = (x1 - origin_x) * scale;
        let ry = (y1 - origin_y) * scale;
        let rw = ((x2 - x1) * scale).max(2.0);
        let rh = ((y2 - y1) * scale).max(2.0);
        ctx.fill_rect(rx, ry, rw, rh);
    }
}

/// Returns the minimap-space `(x, y, width, height)` of the purplish viewport rectangle
/// matching `render_minimap`'s transform `(origin_x, origin_y, scale)`.
pub fn minimap_viewport_rect(
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
    tf: (f64, f64, f64),
) -> (f64, f64, f64, f64) {
    let (origin_x, origin_y, scale) = tf;
    let z = page.camera.zoom.max(0.05);
    let vx1 = -page.camera.x / z;
    let vy1 = -page.camera.y / z;
    let vx2 = (viewport_w - page.camera.x) / z;
    let vy2 = (viewport_h - page.camera.y) / z;
    let bx = (vx1 - origin_x) * scale;
    let by = (vy1 - origin_y) * scale;
    let bw = ((vx2 - vx1) * scale).max(8.0);
    let bh = ((vy2 - vy1) * scale).max(6.0);
    (bx, by, bw, bh)
}

/// Renders all elements of a page (or a selected subset when `selected_ids` is `Some`
/// and non-empty) tightly into a standalone export canvas (for PNG/PDF/clipboard).
pub fn compute_page_export_bounds(page: &WhiteboardPage, padding: f64) -> (f64, f64, f64, f64) {
    if page.elements.is_empty() {
        return (0.0, 0.0, 1200.0, 800.0);
    }
    let mut x1 = f64::INFINITY;
    let mut y1 = f64::INFINITY;
    let mut x2 = f64::NEG_INFINITY;
    let mut y2 = f64::NEG_INFINITY;
    for el in &page.elements {
        let (a, b, c, d) = if el.angle.abs() <= 1e-4 {
            el.bounds()
        } else {
            rotated_aabb(el)
        };
        let sw_pad = (el.style.stroke_width * 0.5).max(2.0);
        x1 = x1.min(a - sw_pad);
        y1 = y1.min(b - sw_pad);
        x2 = x2.max(c + sw_pad);
        y2 = y2.max(d + sw_pad);
    }
    (x1 - padding, y1 - padding, x2 + padding, y2 + padding)
}

pub fn render_world_region_for_export(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    region: (f64, f64, f64, f64),
    is_dark: bool,
    scale: f64,
) -> (u32, u32, f64) {
    let (min_x, min_y, max_x, max_y) = region;
    let content_w = (max_x - min_x).max(64.0);
    let content_h = (max_y - min_y).max(64.0);
    let max_dim = 4096.0_f64;
    let max_area = 16_000_000.0_f64;
    let area_scale = (max_area / (content_w * content_h)).sqrt();
    let eff_scale = scale
        .min(max_dim / content_w)
        .min(max_dim / content_h)
        .min(area_scale)
        .max(0.25);
    let w = (content_w * eff_scale).round().clamp(1.0, max_dim) as u32;
    let h = (content_h * eff_scale).round().clamp(1.0, max_dim) as u32;
    canvas.set_width(w);
    canvas.set_height(h);

    if let Ok(Some(raw)) = canvas.get_context("2d") {
        if let Ok(ctx) = raw.dyn_into::<CanvasRenderingContext2d>() {
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            let export_bg = match (page.background_color.as_deref(), is_dark) {
                (Some(c), false) if !c.is_empty() => c,
                (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
                (Some(c), true) if !c.is_empty() => c,
                (_, true) => "#000000",
                (_, false) => "#ffffff",
            };
            ctx.set_fill_style_str(export_bg);
            ctx.fill_rect(0.0, 0.0, w as f64, h as f64);

            ctx.save();
            let _ = ctx.scale(eff_scale, eff_scale);
            let _ = ctx.translate(-min_x, -min_y);

            let mut ordered: Vec<&WhiteboardElement> = page
                .elements
                .iter()
                .filter(|el| {
                    let (a, b, c, d) = if el.angle.abs() <= 1e-4 {
                        el.bounds()
                    } else {
                        rotated_aabb(el)
                    };
                    let sw_pad = (el.style.stroke_width * 0.5).max(4.0);
                    !(c + sw_pad < min_x || a - sw_pad > max_x || d + sw_pad < min_y || b - sw_pad > max_y)
                })
                .collect();
            ordered.sort_by_key(|e| e.z_index);
            for el in ordered {
                draw_element(&ctx, el, is_dark, None, None, None, false);
            }
            ctx.restore();
        }
    }

    (w, h, eff_scale)
}

pub fn render_page_for_export(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    is_dark: bool,
    scale: f64,
    padding: f64,
) -> (u32, u32) {
    render_elements_for_export(canvas, page, None, is_dark, scale, padding)
}

pub fn render_elements_for_export(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    selected_ids: Option<&HashSet<String>>,
    is_dark: bool,
    scale: f64,
    padding: f64,
) -> (u32, u32) {
    let subset: Vec<&WhiteboardElement> = match selected_ids {
        Some(sel) if !sel.is_empty() => page
            .elements
            .iter()
            .filter(|el| sel.contains(&el.id))
            .collect(),
        _ => page.elements.iter().collect(),
    };
    let is_selection = selected_ids.is_some_and(|s| !s.is_empty()) && !subset.is_empty();

    let (min_x, min_y, max_x, max_y) = if subset.is_empty() {
        (0.0, 0.0, 1200.0, 800.0)
    } else {
        let mut x1 = f64::INFINITY;
        let mut y1 = f64::INFINITY;
        let mut x2 = f64::NEG_INFINITY;
        let mut y2 = f64::NEG_INFINITY;
        for el in &subset {
            let (a, b, c, d) = if el.angle.abs() <= 1e-4 {
                el.bounds()
            } else {
                rotated_aabb(el)
            };
            let sw_pad = (el.style.stroke_width * 0.5).max(2.0);
            x1 = x1.min(a - sw_pad);
            y1 = y1.min(b - sw_pad);
            x2 = x2.max(c + sw_pad);
            y2 = y2.max(d + sw_pad);
        }
        (x1 - padding, y1 - padding, x2 + padding, y2 + padding)
    };

    let min_dim = if is_selection { 16.0 } else { 200.0 };
    let content_w = (max_x - min_x).max(min_dim);
    let content_h = (max_y - min_y).max(min_dim);
    let max_dim = 4096.0_f64;
    let max_area = 16_000_000.0_f64;
    let area_scale = (max_area / (content_w * content_h)).sqrt();
    let eff_scale = scale
        .min(max_dim / content_w)
        .min(max_dim / content_h)
        .min(area_scale)
        .max(0.25);
    let w = (content_w * eff_scale).round().clamp(1.0, max_dim) as u32;
    let h = (content_h * eff_scale).round().clamp(1.0, max_dim) as u32;
    canvas.set_width(w);
    canvas.set_height(h);

    if let Ok(Some(raw)) = canvas.get_context("2d") {
        if let Ok(ctx) = raw.dyn_into::<CanvasRenderingContext2d>() {
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            let export_bg = match (page.background_color.as_deref(), is_dark) {
                (Some(c), false) if !c.is_empty() => c,
                (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
                (Some(c), true) if !c.is_empty() => c,
                (_, true) => "#000000",
                (_, false) => "#ffffff",
            };
            ctx.set_fill_style_str(export_bg);
            ctx.fill_rect(0.0, 0.0, w as f64, h as f64);

            ctx.save();
            let _ = ctx.scale(eff_scale, eff_scale);
            let _ = ctx.translate(-min_x, -min_y);

            let mut ordered = subset;
            ordered.sort_by_key(|e| e.z_index);
            for el in ordered {
                draw_element(&ctx, el, is_dark, None, None, None, false);
            }
            ctx.restore();
        }
    }

    (w, h)
}

fn draw_grid(
    ctx: &CanvasRenderingContext2d,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    is_dark: bool,
) {
    let step = (page.grid_size.max(8.0)) * page.camera.zoom;
    if step < 12.0 {
        return;
    }
    let ox = page.camera.x.rem_euclid(step);
    let oy = page.camera.y.rem_euclid(step);
    ctx.save();
    ctx.set_fill_style_str(if is_dark {
        "rgba(255,255,255,0.14)"
    } else {
        "rgba(15,23,42,0.14)"
    });
    let dot = (1.3 * page.camera.zoom.clamp(0.6, 1.6)).max(1.0);
    ctx.begin_path();
    let mut x = ox;
    while x < css_w {
        let mut y = oy;
        while y < css_h {
            ctx.rect(x, y, dot, dot);
            y += step;
        }
        x += step;
    }
    ctx.fill();
    ctx.restore();
}

fn set_stroke_dash(ctx: &CanvasRenderingContext2d, style: StrokeStyle, width: f64) {
    let arr = js_sys::Array::new();
    match style {
        StrokeStyle::Solid => {}
        StrokeStyle::Dashed => {
            arr.push(&JsValue::from_f64((width * 4.0).max(8.0)));
            arr.push(&JsValue::from_f64((width * 3.0).max(6.0)));
        }
        StrokeStyle::Dotted => {
            arr.push(&JsValue::from_f64((width * 0.15).max(0.5)));
            arr.push(&JsValue::from_f64((width * 2.2).max(6.0)));
        }
    }
    let _ = ctx.set_line_dash(&arr);
}

fn draw_element(
    ctx: &CanvasRenderingContext2d,
    el: &WhiteboardElement,
    is_dark: bool,
    on_image_loaded: Option<&Rc<dyn Fn()>>,
    on_need_image_asset: Option<&Rc<dyn Fn(String)>>,
    on_need_pdf_page: Option<&Rc<dyn Fn(String, usize, Option<String>, Option<String>)>>,
    hide_text: bool,
) {
    ctx.save();
    if el.style.is_highlighter && !is_dark {
        let _ = ctx.set_global_composite_operation("multiply");
    }
    ctx.set_global_alpha(el.style.opacity.clamp(0.05, 1.0));
    let (cx, cy) = el.center();
    if el.angle.abs() > 1e-5 {
        let _ = ctx.translate(cx, cy);
        let _ = ctx.rotate(el.angle);
        let _ = ctx.translate(-cx, -cy);
    }

    let stroke = resolve_theme_stroke(&el.style.stroke_color, is_dark);
    ctx.set_stroke_style_str(&stroke);
    ctx.set_line_width(el.style.stroke_width.max(1.0));
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    set_stroke_dash(ctx, el.style.stroke_style, el.style.stroke_width.max(1.0));

    let mut rng = Rng::new(el.seed);
    let rough_amp = match el.style.roughness {
        0 => 0.0,
        1 => 1.6,
        _ => 3.4,
    };

    match &el.kind {
        ElementKind::Rectangle => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(1.0);
            let h = (y2 - y1).max(1.0);
            let r = el.style.roundness.min(w * 0.5).min(h * 0.5).max(0.0);

            if el.style.fill_color != "transparent" {
                draw_shape_fill(ctx, &el.style.fill_color, el.style.fill_style, (x1, y1, w, h), || {
                    trace_rounded_rect(ctx, x1, y1, w, h, r);
                });
            }

            let passes = if el.style.roughness == 0 { 1 } else { 2 };
            for _ in 0..passes {
                if el.style.roughness == 0 {
                    trace_rounded_rect(ctx, x1, y1, w, h, r);
                    ctx.stroke();
                } else {
                    trace_rough_rect(ctx, x1, y1, w, h, r, rough_amp, &mut rng);
                    ctx.stroke();
                }
            }
        }
        ElementKind::Diamond => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(1.0);
            let h = (y2 - y1).max(1.0);
            let mx = (x1 + x2) * 0.5;
            let my = (y1 + y2) * 0.5;
            let pts = [(mx, y1), (x2, my), (mx, y2), (x1, my)];

            if el.style.fill_color != "transparent" {
                draw_shape_fill(ctx, &el.style.fill_color, el.style.fill_style, (x1, y1, w, h), || {
                    ctx.begin_path();
                    ctx.move_to(pts[0].0, pts[0].1);
                    for p in &pts[1..] {
                        ctx.line_to(p.0, p.1);
                    }
                    ctx.close_path();
                });
            }

            let passes = if el.style.roughness == 0 { 1 } else { 2 };
            for _ in 0..passes {
                ctx.begin_path();
                for i in 0..4 {
                    let a = pts[i];
                    let b = pts[(i + 1) % 4];
                    trace_rough_segment(ctx, a.0, a.1, b.0, b.1, rough_amp, &mut rng, i == 0);
                }
                ctx.close_path();
                ctx.stroke();
            }
        }
        ElementKind::Ellipse => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(1.0);
            let h = (y2 - y1).max(1.0);
            let rx = w * 0.5;
            let ry = h * 0.5;

            if el.style.fill_color != "transparent" {
                draw_shape_fill(ctx, &el.style.fill_color, el.style.fill_style, (x1, y1, w, h), || {
                    ctx.begin_path();
                    let _ = ctx.ellipse(cx, cy, rx, ry, 0.0, 0.0, std::f64::consts::TAU);
                });
            }

            let passes = if el.style.roughness == 0 { 1 } else { 2 };
            for _ in 0..passes {
                ctx.begin_path();
                if el.style.roughness == 0 {
                    let _ = ctx.ellipse(cx, cy, rx, ry, 0.0, 0.0, std::f64::consts::TAU);
                } else {
                    let steps = 28;
                    for i in 0..=steps {
                        let t = (i as f64 / steps as f64) * std::f64::consts::TAU;
                        let px = cx + (rx + rng.jitter(rough_amp)) * t.cos();
                        let py = cy + (ry + rng.jitter(rough_amp)) * t.sin();
                        if i == 0 {
                            ctx.move_to(px, py);
                        } else {
                            ctx.line_to(px, py);
                        }
                    }
                }
                ctx.stroke();
            }
        }
        ElementKind::Line { points } => {
            if points.len() == 3 {
                let p0 = (el.x + points[0][0], el.y + points[0][1]);
                let pm = (el.x + points[1][0], el.y + points[1][1]);
                let p2 = (el.x + points[2][0], el.y + points[2][1]);
                let ctrl_x = 2.0 * pm.0 - 0.5 * (p0.0 + p2.0);
                let ctrl_y = 2.0 * pm.1 - 0.5 * (p0.1 + p2.1);
                ctx.begin_path();
                ctx.move_to(p0.0, p0.1);
                ctx.quadratic_curve_to(ctrl_x, ctrl_y, p2.0, p2.1);
                ctx.stroke();
            } else if points.len() >= 2 {
                let passes = if el.style.roughness == 0 { 1 } else { 2 };
                for _ in 0..passes {
                    ctx.begin_path();
                    for (i, win) in points.windows(2).enumerate() {
                        trace_rough_segment(
                            ctx,
                            el.x + win[0][0],
                            el.y + win[0][1],
                            el.x + win[1][0],
                            el.y + win[1][1],
                            rough_amp,
                            &mut rng,
                            i == 0,
                        );
                    }
                    ctx.stroke();
                }
            }
        }
        ElementKind::Arrow {
            points,
            routing,
            start_head,
            end_head,
            ..
        } => {
            if points.len() >= 2 {
                let abs_pts: Vec<(f64, f64)> =
                    points.iter().map(|p| (el.x + p[0], el.y + p[1])).collect();
                let (p0, p_last) = (abs_pts[0], abs_pts[abs_pts.len() - 1]);

                let (start_angle, end_angle) = match routing {
                    ArrowRouting::Straight => {
                        let passes = if el.style.roughness == 0 { 1 } else { 2 };
                        for _ in 0..passes {
                            ctx.begin_path();
                            for (i, win) in abs_pts.windows(2).enumerate() {
                                trace_rough_segment(
                                    ctx,
                                    win[0].0,
                                    win[0].1,
                                    win[1].0,
                                    win[1].1,
                                    rough_amp,
                                    &mut rng,
                                    i == 0,
                                );
                            }
                            ctx.stroke();
                        }
                        let a_start = (abs_pts[1].1 - p0.1).atan2(abs_pts[1].0 - p0.0);
                        let prev = abs_pts[abs_pts.len() - 2];
                        let a_end = (p_last.1 - prev.1).atan2(p_last.0 - prev.0);
                        (a_start, a_end)
                    }
                    ArrowRouting::Curved => {
                        let (ctrl_x, ctrl_y) = if abs_pts.len() >= 3 {
                            let pm = abs_pts[1];
                            (
                                2.0 * pm.0 - 0.5 * (p0.0 + p_last.0),
                                2.0 * pm.1 - 0.5 * (p0.1 + p_last.1),
                            )
                        } else {
                            let mx = (p0.0 + p_last.0) * 0.5;
                            let my = (p0.1 + p_last.1) * 0.5;
                            let dx = p_last.0 - p0.0;
                            let dy = p_last.1 - p0.1;
                            (mx - dy * 0.22, my + dx * 0.22)
                        };
                        ctx.begin_path();
                        ctx.move_to(p0.0, p0.1);
                        ctx.quadratic_curve_to(ctrl_x, ctrl_y, p_last.0, p_last.1);
                        ctx.stroke();
                        (
                            (ctrl_y - p0.1).atan2(ctrl_x - p0.0),
                            (p_last.1 - ctrl_y).atan2(p_last.0 - ctrl_x),
                        )
                    }
                    ArrowRouting::Elbow => {
                        let mid_x = (p0.0 + p_last.0) * 0.5;
                        let elbow = [p0, (mid_x, p0.1), (mid_x, p_last.1), p_last];
                        ctx.begin_path();
                        ctx.move_to(elbow[0].0, elbow[0].1);
                        for pt in &elbow[1..] {
                            ctx.line_to(pt.0, pt.1);
                        }
                        ctx.stroke();
                        (
                            (elbow[1].1 - elbow[0].1).atan2(elbow[1].0 - elbow[0].0),
                            (elbow[3].1 - elbow[2].1).atan2(elbow[3].0 - elbow[2].0),
                        )
                    }
                };

                set_stroke_dash(ctx, StrokeStyle::Solid, el.style.stroke_width);
                let head_size = (12.0 + el.style.stroke_width * 2.0).max(12.0);
                draw_arrowhead(ctx, *start_head, p0.0, p0.1, start_angle + std::f64::consts::PI, head_size, &stroke);
                draw_arrowhead(ctx, *end_head, p_last.0, p_last.1, end_angle, head_size, &stroke);
            }
        }
        ElementKind::Freehand { points, pressures } => {
            draw_smooth_freehand(ctx, el, points, pressures, &stroke);
        }
        ElementKind::Text {
            text,
            font_size,
            font_family,
            align,
            wrap_width,
        } => {
            let fs = font_size.max(10.0);
            ctx.set_font(&format!("{fs}px {}", font_family.css_stack()));
            ctx.set_fill_style_str(&stroke);
            ctx.set_text_baseline("top");
            let align_str = match align {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
            };
            ctx.set_text_align(align_str);
            let tx = match align {
                TextAlign::Left => el.x,
                TextAlign::Center => el.x + el.width * 0.5,
                TextAlign::Right => el.x + el.width,
            };
            let line_h = fs * 1.32;
            let lines: Vec<String> = if let Some(w) = wrap_width {
                wrap_text_lines_with_ctx(ctx, text, w.max(el.width).max(40.0))
            } else {
                text.split('\n').map(|s| s.to_string()).collect()
            };
            for (idx, line) in lines.iter().enumerate() {
                let _ = ctx.fill_text(line, tx, el.y + (idx as f64) * line_h);
            }
        }
        ElementKind::StickyNote {
            text,
            font_size,
            font_family,
            align,
        } => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(120.0);
            let h = (y2 - y1).max(100.0);
            let fold = 20.0_f64.min(w * 0.18).min(h * 0.18);
            let fill = if el.style.fill_color == "transparent" {
                "#fff3bf"
            } else {
                el.style.fill_color.as_str()
            };

            // Fast offset drop shadow (avoids expensive Canvas2D shadowBlur GPU/CPU stalls)
            ctx.save();
            ctx.set_fill_style_str(if is_dark {
                "rgba(0, 0, 0, 0.36)"
            } else {
                "rgba(15, 23, 42, 0.11)"
            });
            ctx.begin_path();
            ctx.move_to(x1 + 2.0, y1 + 4.0);
            ctx.line_to(x2 + 2.0, y1 + 4.0);
            ctx.line_to(x2 + 2.0, y2 - fold + 4.0);
            ctx.line_to(x2 - fold + 2.0, y2 + 4.0);
            ctx.line_to(x1 + 2.0, y2 + 4.0);
            ctx.close_path();
            ctx.fill();

            ctx.begin_path();
            ctx.move_to(x1, y1);
            ctx.line_to(x2, y1);
            ctx.line_to(x2, y2 - fold);
            ctx.line_to(x2 - fold, y2);
            ctx.line_to(x1, y2);
            ctx.close_path();
            ctx.set_fill_style_str(fill);
            ctx.fill();
            ctx.restore();

            // Hairline border around sticky note
            ctx.save();
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
            ctx.set_stroke_style_str("rgba(15, 23, 42, 0.14)");
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(x1, y1);
            ctx.line_to(x2, y1);
            ctx.line_to(x2, y2 - fold);
            ctx.line_to(x2 - fold, y2);
            ctx.line_to(x1, y2);
            ctx.close_path();
            ctx.stroke();

            // Folded corner flap
            ctx.begin_path();
            ctx.move_to(x2 - fold, y2);
            ctx.line_to(x2 - fold, y2 - fold);
            ctx.line_to(x2, y2 - fold);
            ctx.close_path();
            ctx.set_fill_style_str("rgba(15, 23, 42, 0.10)");
            ctx.fill();
            ctx.stroke();
            ctx.restore();

            // Wrapped note body text (always dark ink on pastel sticky note; hidden only while inline textarea is open)
            if !hide_text {
                let pad = 16.0;
                let fs = font_size.max(11.0);
                let ink = if el.style.stroke_color == "#1e1e1e" {
                    "#1e1e1e"
                } else {
                    stroke.as_str()
                };
                ctx.save();
                ctx.begin_path();
                ctx.rect(x1 + 4.0, y1 + 4.0, (w - 8.0).max(1.0), (h - 8.0).max(1.0));
                ctx.clip();
                ctx.set_font(&format!("{fs}px {}", font_family.css_stack()));
                ctx.set_fill_style_str(ink);
                ctx.set_text_baseline("top");
                let align_str = match align {
                    TextAlign::Left => "left",
                    TextAlign::Center => "center",
                    TextAlign::Right => "right",
                };
                ctx.set_text_align(align_str);
                let tx = match align {
                    TextAlign::Left => x1 + pad,
                    TextAlign::Center => x1 + w * 0.5,
                    TextAlign::Right => x2 - pad,
                };
                let display_text = if text.is_empty() { "Double-click to write..." } else { text.as_str() };
                if text.is_empty() {
                    ctx.set_global_alpha(0.45);
                }
                let lines = super::geometry::wrap_text_lines(display_text, (w - pad * 2.0).max(40.0), fs);
                let line_h = fs * 1.35;
                for (idx, line) in lines.iter().enumerate() {
                    let _ = ctx.fill_text(line, tx, y1 + pad + (idx as f64) * line_h);
                }
                ctx.restore();
            }
        }
        ElementKind::Image {
            data_url,
            crop,
            asset_id,
            ..
        } => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(1.0);
            let h = (y2 - y1).max(1.0);
            let resolved_url = if !data_url.is_empty() {
                Some(data_url.clone())
            } else {
                asset_id
                    .as_deref()
                    .and_then(crate::storage::get_wb_asset_data_url_sync)
            };
            if let Some(url) = resolved_url {
                if let Some(img) = get_or_load_cached_image_with_cb(&url, on_image_loaded) {
                    if img.complete() && img.natural_width() > 0 {
                        if let Some(c) = crop {
                            let nw = img.natural_width() as f64;
                            let nh = img.natural_height() as f64;
                            let sx = c.x.clamp(0.0, 1.0) * nw;
                            let sy = c.y.clamp(0.0, 1.0) * nh;
                            let sw = (c.width.clamp(0.01, 1.0) * nw).min(nw - sx).max(1.0);
                            let sh = (c.height.clamp(0.01, 1.0) * nh).min(nh - sy).max(1.0);
                            let _ = ctx.draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                                &img, sx, sy, sw, sh, x1, y1, w, h,
                            );
                        } else {
                            let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, x1, y1, w, h);
                        }
                    } else {
                        ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#e2e8f0" });
                        ctx.fill_rect(x1, y1, w, h);
                        ctx.stroke_rect(x1, y1, w, h);
                    }
                }
            } else {
                ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#e2e8f0" });
                ctx.fill_rect(x1, y1, w, h);
                ctx.stroke_rect(x1, y1, w, h);
                ctx.set_fill_style_str(if is_dark { "#a1a1aa" } else { "#64748b" });
                ctx.set_font("500 12px Inter, system-ui, sans-serif");
                ctx.set_text_align("center");
                ctx.set_text_baseline("middle");
                let status = asset_id.as_deref().and_then(get_wb_asset_load_state);
                let label = match status {
                    Some(AssetLoadStatus::Failed(ref msg)) => msg.as_str(),
                    _ => {
                        if let (Some(aid), Some(cb)) = (asset_id.as_ref(), on_need_image_asset) {
                            cb(aid.clone());
                        }
                        if asset_id.is_some() {
                            "Loading synced image…"
                        } else {
                            "Image unavailable"
                        }
                    }
                };
                let _ = ctx.fill_text_with_max_width(
                    label,
                    x1 + w * 0.5,
                    y1 + h * 0.5,
                    (w - 20.0).max(40.0),
                );
            }
        }
        ElementKind::PdfDocument {
            filename,
            pages,
            current_page,
            total_pages,
            asset_id,
            cover_asset_id,
            ..
        } => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(180.0);
            let h = (y2 - y1).max(220.0);
            let header_h = 30.0_f64.min(h * 0.2);

            // Fast offset card shadow (avoids expensive Canvas2D shadowBlur on large PDFs)
            ctx.save();
            trace_rounded_rect(ctx, x1 + 2.0, y1 + 4.0, w, h, 8.0);
            ctx.set_fill_style_str(if is_dark {
                "rgba(0,0,0,0.38)"
            } else {
                "rgba(15,23,42,0.10)"
            });
            ctx.fill();
            trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
            ctx.set_fill_style_str(if is_dark { "#18181b" } else { "#ffffff" });
            ctx.fill();
            ctx.restore();

            // Header bar
            ctx.save();
            trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
            ctx.clip();
            ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#f1f5f9" });
            ctx.fill_rect(x1, y1, w, header_h);

            // Filename + page indicator + inline prev/next chevrons
            let total = (*total_pages).max(pages.len()).max(1);
            let cur = (*current_page).min(total.saturating_sub(1));
            ctx.set_fill_style_str(if is_dark { "#f1f5f9" } else { "#0f172a" });
            ctx.set_font("600 11px Inter, system-ui, sans-serif");
            ctx.set_text_baseline("middle");
            ctx.set_text_align("left");
            let _ = ctx.fill_text_with_max_width(
                filename,
                x1 + 10.0,
                y1 + header_h * 0.5,
                (w - 118.0).max(40.0),
            );

            // Page nav pill on right of header: < 1/N >
            let nav_text = format!("‹  {}/{total}  ›", cur + 1);
            ctx.set_fill_style_str(if is_dark { "#cbd5e1" } else { "#334155" });
            ctx.set_font("600 11px Inter, system-ui, sans-serif");
            ctx.set_text_align("right");
            let _ = ctx.fill_text(&nav_text, x2 - 10.0, y1 + header_h * 0.5);

            // Rendered active PDF page body
            let body_y = y1 + header_h;
            let body_h = (h - header_h).max(1.0);
            let active_url = get_cached_pdf_page_url(&el.id, cur)
                .or_else(|| pages.get(cur).and_then(crate::storage::pdf_snapshot_url))
                .or_else(|| {
                    if cur == 0 {
                        cover_asset_id
                            .as_deref()
                            .and_then(crate::storage::get_wb_asset_data_url_sync)
                            .or_else(|| pages.first().and_then(crate::storage::pdf_snapshot_url))
                    } else {
                        None
                    }
                });
            if let Some(url) = active_url {
                if let Some(img) = get_or_load_cached_image_with_cb(&url, on_image_loaded) {
                    if img.complete() && img.natural_width() > 0 {
                        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                            &img, x1, body_y, w, body_h,
                        );
                    } else {
                        ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#f8fafc" });
                        ctx.fill_rect(x1, body_y, w, body_h);
                    }
                }
            } else {
                ctx.set_fill_style_str(if is_dark { "#27272a" } else { "#f8fafc" });
                ctx.fill_rect(x1, body_y, w, body_h);
                let snapshot = pages.get(cur).and_then(|url| url.strip_prefix("wb:"));
                let page_state = snapshot.and_then(get_wb_asset_load_state).or_else(|| get_pdf_page_load_state(&el.id, cur)).or_else(|| {
                    if cur == 0 && asset_id.is_none() {
                        cover_asset_id.as_deref().and_then(get_wb_asset_load_state)
                    } else {
                        asset_id.as_deref().and_then(get_wb_asset_load_state)
                    }
                });
                ctx.set_text_align("center");
                ctx.set_text_baseline("middle");
                match page_state {
                    Some(AssetLoadStatus::Failed(msg)) => {
                        ctx.set_fill_style_str(if is_dark { "#fca5a5" } else { "#dc2626" });
                        ctx.set_font("600 12px Inter, system-ui, sans-serif");
                        let _ = ctx.fill_text_with_max_width(
                            &msg,
                            x1 + w * 0.5,
                            body_y + body_h * 0.5 - 10.0,
                            (w - 28.0).max(60.0),
                        );
                        ctx.set_fill_style_str(if is_dark { "#a1a1aa" } else { "#64748b" });
                        ctx.set_font("500 11px Inter, system-ui, sans-serif");
                        let _ = ctx.fill_text_with_max_width(
                            "Click page or use ‹ › to retry",
                            x1 + w * 0.5,
                            body_y + body_h * 0.5 + 12.0,
                            (w - 28.0).max(60.0),
                        );
                    }
                    _ => {
                        if let (Some(id), Some(cb)) = (snapshot, on_need_image_asset) {
                            cb(id.to_owned());
                        } else if let Some(cb) = on_need_pdf_page {
                            cb(el.id.clone(), cur, asset_id.clone(), cover_asset_id.clone());
                        }
                        ctx.set_fill_style_str(if is_dark { "#a1a1aa" } else { "#64748b" });
                        ctx.set_font("500 12px Inter, system-ui, sans-serif");
                        let _ = ctx.fill_text(
                            &format!("Loading page {} / {total}…", cur + 1),
                            x1 + w * 0.5,
                            body_y + body_h * 0.5,
                        );
                    }
                }
            }
            ctx.restore();

            // Outer border
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
            ctx.set_stroke_style_str(if is_dark { "#3f3f46" } else { "#cbd5e1" });
            ctx.set_line_width(1.25);
            trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
            ctx.stroke();
        }
        ElementKind::Frame { label, .. } => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(20.0);
            let h = (y2 - y1).max(20.0);
            if el.style.fill_color != "transparent" {
                trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
                ctx.set_fill_style_str(&el.style.fill_color);
                ctx.fill();
            }
            ctx.set_stroke_style_str(if is_dark {
                "rgba(148, 163, 184, 0.55)"
            } else {
                "rgba(100, 116, 139, 0.55)"
            });
            ctx.set_line_width(1.5);
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.5);
            trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
            ctx.stroke();

            let lbl = if label.is_empty() { "Frame" } else { label.as_str() };
            ctx.set_font("600 12px Inter, system-ui, sans-serif");
            ctx.set_fill_style_str(if is_dark { "#cbd5e1" } else { "#475569" });
            ctx.set_text_baseline("bottom");
            ctx.set_text_align("left");
            let _ = ctx.fill_text(lbl, x1 + 4.0, y1 - 6.0);
        }
        ElementKind::FileCard {
            filename,
            mime,
            size_bytes,
            preview_text,
            ..
        } => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(160.0);
            let h = (y2 - y1).max(76.0);
            trace_rounded_rect(ctx, x1, y1, w, h, 10.0);
            ctx.set_fill_style_str(if is_dark { "#1e2028" } else { "#ffffff" });
            ctx.fill();
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
            ctx.set_stroke_style_str(if is_dark { "#334155" } else { "#cbd5e1" });
            ctx.set_line_width(1.5);
            ctx.stroke();

            // Header badge
            ctx.set_fill_style_str(if is_dark { "#e2e8f0" } else { "#0f172a" });
            ctx.set_font("600 13px Inter, system-ui, sans-serif");
            ctx.set_text_baseline("top");
            ctx.set_text_align("left");
            let _ = ctx.fill_text_with_max_width(filename, x1 + 14.0, y1 + 14.0, w - 28.0);

            let size_label = if *size_bytes >= 1_048_576 {
                format!("{:.1} MB", *size_bytes as f64 / 1_048_576.0)
            } else if *size_bytes >= 1024 {
                format!("{:.1} KB", *size_bytes as f64 / 1024.0)
            } else {
                format!("{size_bytes} B")
            };
            let meta = if mime.is_empty() {
                size_label
            } else {
                format!("{mime} • {size_label}")
            };
            ctx.set_fill_style_str(if is_dark { "#94a3b8" } else { "#64748b" });
            ctx.set_font("500 11px Inter, system-ui, sans-serif");
            let _ = ctx.fill_text_with_max_width(&meta, x1 + 14.0, y1 + 34.0, w - 28.0);

            if !preview_text.is_empty() && h > 72.0 {
                ctx.set_fill_style_str(if is_dark { "#cbd5e1" } else { "#334155" });
                ctx.set_font("11px ui-monospace, SFMono-Regular, monospace");
                for (i, line) in preview_text.lines().take(3).enumerate() {
                    let _ = ctx.fill_text_with_max_width(
                        line,
                        x1 + 14.0,
                        y1 + 54.0 + (i as f64) * 15.0,
                        w - 28.0,
                    );
                }
            }
        }
        ElementKind::Custom(payload) => {
            let (x1, y1, x2, y2) = el.bounds();
            let w = (x2 - x1).max(20.0);
            let h = (y2 - y1).max(20.0);
            trace_rounded_rect(ctx, x1, y1, w, h, 8.0);
            ctx.set_fill_style_str(if is_dark {
                "rgba(99,102,241,0.12)"
            } else {
                "rgba(99,102,241,0.08)"
            });
            ctx.fill();
            set_stroke_dash(ctx, StrokeStyle::Dashed, 1.5);
            ctx.set_stroke_style_str("#6366f1");
            ctx.stroke();
            ctx.set_fill_style_str(&stroke);
            ctx.set_font("600 13px Inter, system-ui, sans-serif");
            ctx.set_text_baseline("top");
            ctx.set_text_align("left");
            let title = payload
                .data
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or(&payload.kind);
            let _ = ctx.fill_text(&format!("[{}] {}", payload.plugin_id, title), x1 + 10.0, y1 + 10.0);
        }
    }

    ctx.restore();
}

/// Preloads a data URL image into the thread-local cache and invokes `on_ready` when decoded.
pub fn preload_whiteboard_image(data_url: &str, on_ready: impl Fn() + 'static) {
    if data_url.is_empty() {
        return;
    }
    let key = image_cache_key(data_url);
    let existing = IMAGE_CACHE.with(|cache| cache.borrow().get(&key).cloned());
    if let Some(img) = existing {
        if img.complete() && img.natural_width() > 0 {
            on_ready();
            return;
        }
        let cb = Closure::once(move || {
            on_ready();
        });
        let _ = img.add_event_listener_with_callback("load", cb.as_ref().unchecked_ref());
        cb.forget();
        return;
    }
    if let Ok(img) = HtmlImageElement::new() {
        let cb = Closure::once(move || {
            on_ready();
        });
        let _ = img.add_event_listener_with_callback("load", cb.as_ref().unchecked_ref());
        cb.forget();
        img.set_src(data_url);
        cache_insert_image(key, img);
    }
}

/// Deduplicates Android micro-jitter points and applies uniform geometry-preserving
/// interior smoothing `[0.22, 0.56, 0.22]` identically across live overlay, committed canvas, and SVG.
pub fn smooth_freehand_points(points: &[[f64; 2]], pressures: &[f64]) -> Vec<(f64, f64, f64)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let pressure_at = |i: usize| -> f64 {
        let raw = pressures.get(i).copied().unwrap_or(0.5);
        if raw > 0.01 {
            raw.clamp(0.12, 1.0)
        } else {
            0.5
        }
    };
    if n == 1 {
        return vec![(points[0][0], points[0][1], pressure_at(0))];
    }

    let mut clean: Vec<(f64, f64, f64)> = Vec::with_capacity(n);
    clean.push((points[0][0], points[0][1], pressure_at(0)));
    for i in 1..n {
        let x = points[i][0];
        let y = points[i][1];
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        let p = pressure_at(i);
        let last = *clean.last().unwrap();
        let d = (x - last.0).hypot(y - last.1);
        if i + 1 == n {
            if d < 0.65 && clean.len() >= 2 {
                if let Some(tail) = clean.last_mut() {
                    tail.0 = x;
                    tail.1 = y;
                    tail.2 = p;
                }
            } else if d >= 0.65 || clean.len() == 1 {
                clean.push((x, y, p));
            }
        } else if d >= 0.85 {
            clean.push((x, y, p));
        }
    }

    let m = clean.len();
    if m < 3 {
        return clean;
    }

    // 2-pass geometry-preserving interior Laplacian smoothing eliminates touch/stylus
    // micro-jitter while keeping tight handwriting crisp and minimizing live-stroke latency.
    let mut cur_pts = clean;
    for _pass in 0..2 {
        let mut next_pts = Vec::with_capacity(m);
        next_pts.push(cur_pts[0]);
        for i in 1..m - 1 {
            let prev = cur_pts[i - 1];
            let cur = cur_pts[i];
            let next = cur_pts[i + 1];
            let sx = prev.0 * 0.22 + cur.0 * 0.56 + next.0 * 0.22;
            let sy = prev.1 * 0.22 + cur.1 * 0.56 + next.1 * 0.22;
            let sp = prev.2 * 0.25 + cur.2 * 0.50 + next.2 * 0.25;
            next_pts.push((sx, sy, sp));
        }
        next_pts.push(cur_pts[m - 1]);
        cur_pts = next_pts;
    }
    cur_pts
}

fn has_pressure_variation(pressures: &[f64]) -> bool {
    if pressures.len() < 3 {
        return false;
    }
    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    for &p in pressures {
        if p > 0.01 {
            min_p = min_p.min(p);
            max_p = max_p.max(p);
        }
    }
    min_p.is_finite() && (max_p - min_p) > 0.03
}

// Expressive handwriting parameters modeled after Excalidraw's `perfect-freehand` engine:
// snappy, fluid strokes with unmistakable width modulation in Pressure mode vs uniform Normal mode.
const PF_THINNING: f64 = 0.6;
const PF_SMOOTHING: f64 = 0.62;
const PF_STREAMLINE: f64 = 0.55;
const PF_RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const PF_FIXED_PI: f64 = std::f64::consts::PI + 0.0001;

#[derive(Clone, Copy)]
struct PfStrokePoint {
    x: f64,
    y: f64,
    pressure: f64,
    vx: f64,
    vy: f64,
    distance: f64,
    running_length: f64,
}

#[inline]
fn pf_rot_around(px: f64, py: f64, cx: f64, cy: f64, angle: f64) -> (f64, f64) {
    let s = angle.sin();
    let c = angle.cos();
    let dx = px - cx;
    let dy = py - cy;
    (dx * c - dy * s + cx, dx * s + dy * c + cy)
}

#[inline]
fn pf_get_stroke_radius(size: f64, thinning: f64, pressure: f64) -> f64 {
    let p = pressure.clamp(0.05, 1.0);
    (size * (0.5 - thinning * (0.5 - p))).max(0.25)
}

/// Pure-Rust implementation of `perfect-freehand`'s `getStrokePoints`.
/// Applies continuous exponential streamlining (`t = 0.15 + (1 - streamline) * 0.85`)
/// without over-blurring sharp handwriting corners.
fn pf_get_stroke_points(
    points: &[[f64; 2]],
    pressures: &[f64],
    streamline: f64,
    _is_complete: bool,
) -> Vec<PfStrokePoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1.0 - streamline) * 0.85;
    let pressure_at = |i: usize| -> f64 {
        let raw = pressures.get(i).copied().unwrap_or(0.5);
        if raw.is_finite() && raw > 0.01 {
            raw.clamp(0.05, 1.0)
        } else {
            0.5
        }
    };

    let mut raw: Vec<(f64, f64, f64)> = Vec::with_capacity(points.len() + 2);
    for (i, p) in points.iter().enumerate() {
        if p[0].is_finite() && p[1].is_finite() {
            raw.push((p[0], p[1], pressure_at(i)));
        }
    }
    if raw.is_empty() {
        return Vec::new();
    }
    if raw.len() == 1 {
        let p0 = raw[0];
        raw.push((p0.0 + 0.0001, p0.1 + 0.0001, p0.2));
    } else if raw.len() == 2 {
        let a = raw[0];
        let b = raw[1];
        let mut expanded = Vec::with_capacity(6);
        expanded.push(a);
        for k in 1..5 {
            let f = k as f64 / 5.0;
            expanded.push((
                a.0 + (b.0 - a.0) * f,
                a.1 + (b.1 - a.1) * f,
                a.2 + (b.2 - a.2) * f,
            ));
        }
        expanded.push(b);
        raw = expanded;
    }

    let mut stroke_pts: Vec<PfStrokePoint> = Vec::with_capacity(raw.len());
    stroke_pts.push(PfStrokePoint {
        x: raw[0].0,
        y: raw[0].1,
        pressure: raw[0].2,
        vx: 1.0,
        vy: 1.0,
        distance: 0.0,
        running_length: 0.0,
    });

    let mut running_length = 0.0_f64;
    let max_idx = raw.len() - 1;
    for i in 1..=max_idx {
        let prev = *stroke_pts.last().unwrap();
        let (rx, ry, rp) = raw[i];
        let (nx, ny) = if i == max_idx {
            (rx, ry)
        } else {
            (prev.x + (rx - prev.x) * t, prev.y + (ry - prev.y) * t)
        };
        let dx = prev.x - nx;
        let dy = prev.y - ny;
        let dist = dx.hypot(dy);
        if dist < 1e-4 {
            continue;
        }
        running_length += dist;
        stroke_pts.push(PfStrokePoint {
            x: nx,
            y: ny,
            pressure: rp,
            vx: dx / dist,
            vy: dy / dist,
            distance: dist,
            running_length,
        });
    }

    if stroke_pts.len() > 1 {
        stroke_pts[0].vx = stroke_pts[1].vx;
        stroke_pts[0].vy = stroke_pts[1].vy;
    }
    stroke_pts
}

/// Pure-Rust implementation of `perfect-freehand`'s `getStrokeOutlinePoints`.
/// Converts streamlined points into a smooth, spike-free closed polygon outline
/// with rounded start/end caps, sharp-corner arc guards, and real or velocity-simulated pressure.
fn pf_get_stroke_outline_points(
    pts: &[PfStrokePoint],
    size: f64,
    thinning: f64,
    smoothing: f64,
    simulate_pressure: bool,
    is_complete: bool,
) -> Vec<(f64, f64)> {
    let n = pts.len();
    if n == 0 || size <= 0.0 {
        return Vec::new();
    }

    let total_length = pts[n - 1].running_length;
    let min_distance = if total_length < size * 6.0 {
        (size * smoothing * 0.35).powi(2)
    } else {
        (size * smoothing).powi(2)
    };

    let mut prev_pressure = pts[0].pressure;
    let sim_scale = (size * 0.65).max(1.5);
    if simulate_pressure {
        let warmup = n.min(10);
        for pt in &pts[..warmup] {
            let sp = (pt.distance / sim_scale).min(1.0);
            let rp = (1.0 - sp).min(1.0);
            prev_pressure =
                (prev_pressure + (rp - prev_pressure) * (sp * PF_RATE_OF_PRESSURE_CHANGE)).clamp(0.12, 1.0);
        }
    }

    let mut radius = pf_get_stroke_radius(size, thinning, pts[n - 1].pressure);

    // Very short stroke / single tap dot: render a crisp 13-vertex circular polygon
    if n < 2 || total_length <= radius * 0.65 {
        let first = pts[0];
        let r = pf_get_stroke_radius(size, thinning, if simulate_pressure { 0.5 } else { first.pressure });
        let mut circle = Vec::with_capacity(13);
        let start_x = first.x + r;
        let start_y = first.y;
        for step in 0..13 {
            let t = step as f64 / 13.0;
            circle.push(pf_rot_around(start_x, start_y, first.x, first.y, PF_FIXED_PI * 2.0 * t));
        }
        return circle;
    }

    let mut left_pts: Vec<(f64, f64)> = Vec::with_capacity(n + 16);
    let mut right_pts: Vec<(f64, f64)> = Vec::with_capacity(n + 16);
    let mut prev_vx = pts[0].vx;
    let mut prev_vy = pts[0].vy;
    let mut pl = (pts[0].x, pts[0].y);
    let mut pr = (pts[0].x, pts[0].y);
    let mut is_prev_point_sharp_corner = false;
    let mut first_radius = None;

    let taper_start = if thinning != 0.0 && total_length > size * 2.5 {
        (size * 1.8).min(total_length * 0.12)
    } else {
        0.0
    };
    let taper_end = if thinning != 0.0 && total_length > size * 2.5 {
        (size * 2.4).min(total_length * 0.16)
    } else {
        0.0
    };

    for i in 0..n {
        let pt = pts[i];
        let mut pressure = pt.pressure;
        if thinning != 0.0 {
            if simulate_pressure {
                let sp = (pt.distance / sim_scale).min(1.0);
                let rp = (1.0 - sp).min(1.0);
                pressure = (prev_pressure
                    + (rp - prev_pressure) * (sp * PF_RATE_OF_PRESSURE_CHANGE))
                    .clamp(0.12, 1.0);
            }
            let mut r = pf_get_stroke_radius(size, thinning, pressure);
            if taper_start > 0.0 && pt.running_length < taper_start {
                let t = (pt.running_length / taper_start).clamp(0.0, 1.0);
                r *= 0.45 + 0.55 * t;
            }
            if taper_end > 0.0 {
                let rem = (total_length - pt.running_length).max(0.0);
                if rem < taper_end {
                    let t = (rem / taper_end).clamp(0.0, 1.0);
                    r *= 0.35 + 0.65 * t;
                }
            }
            radius = r.max(0.25);
        } else {
            radius = (size * 0.5).max(0.25);
        }

        if first_radius.is_none() {
            first_radius = Some(radius);
        }

        let next_vx = if i + 1 < n { pts[i + 1].vx } else { pt.vx };
        let next_vy = if i + 1 < n { pts[i + 1].vy } else { pt.vy };
        let next_dprod = if i + 1 < n {
            pt.vx * next_vx + pt.vy * next_vy
        } else {
            1.0
        };
        let prev_dprod = pt.vx * prev_vx + pt.vy * prev_vy;

        let is_point_sharp_corner = prev_dprod < 0.0 && !is_prev_point_sharp_corner;
        let is_next_point_sharp_corner = next_dprod < 0.0;

        if is_point_sharp_corner || is_next_point_sharp_corner {
            // Rounded corner cap prevents foldover spikes on tight handwriting letters (M, W, Z, e)
            let off_x = prev_vy * radius;
            let off_y = -prev_vx * radius;
            let step = 1.0 / 13.0;
            for s in 0..=13 {
                let t = s as f64 * step;
                let tl = pf_rot_around(pt.x - off_x, pt.y - off_y, pt.x, pt.y, PF_FIXED_PI * t);
                let tr = pf_rot_around(pt.x + off_x, pt.y + off_y, pt.x, pt.y, PF_FIXED_PI * -t);
                left_pts.push(tl);
                right_pts.push(tr);
                pl = tl;
                pr = tr;
            }
            if is_next_point_sharp_corner {
                is_prev_point_sharp_corner = true;
            }
            prev_vx = pt.vx;
            prev_vy = pt.vy;
            prev_pressure = pressure;
            continue;
        }

        is_prev_point_sharp_corner = false;

        if i == n - 1 {
            let off_x = pt.vy * radius;
            let off_y = -pt.vx * radius;
            left_pts.push((pt.x - off_x, pt.y - off_y));
            right_pts.push((pt.x + off_x, pt.y + off_y));
            prev_pressure = pressure;
            continue;
        }

        // Perpendicular offset blended smoothly with next vector
        let blend_t = next_dprod.clamp(0.0, 1.0);
        let bx = next_vx + (pt.vx - next_vx) * blend_t;
        let by = next_vy + (pt.vy - next_vy) * blend_t;
        let blen = bx.hypot(by);
        let (nx, ny) = if blen > 1e-6 {
            (by / blen, -bx / blen)
        } else {
            (pt.vy, -pt.vx)
        };
        let tl = (pt.x - nx * radius, pt.y - ny * radius);
        let tr = (pt.x + nx * radius, pt.y + ny * radius);

        let dl_sq = (tl.0 - pl.0).powi(2) + (tl.1 - pl.1).powi(2);
        if i <= 1 || dl_sq > min_distance {
            left_pts.push(tl);
            pl = tl;
        }
        let dr_sq = (tr.0 - pr.0).powi(2) + (tr.1 - pr.1).powi(2);
        if i <= 1 || dr_sq > min_distance {
            right_pts.push(tr);
            pr = tr;
        }

        prev_vx = pt.vx;
        prev_vy = pt.vy;
        prev_pressure = pressure;
    }

    if left_pts.is_empty() || right_pts.is_empty() {
        return Vec::new();
    }

    let first_pt = (pts[0].x, pts[0].y);
    let last_pt = if n > 1 {
        (pts[n - 1].x, pts[n - 1].y)
    } else {
        (pts[0].x + 1.0, pts[0].y + 1.0)
    };

    // Rounded start cap (13-step semicircle from right[0] to left[0])
    let mut start_cap: Vec<(f64, f64)> = Vec::with_capacity(13);
    let start_r = first_radius.unwrap_or(radius);
    let r0 = right_pts[0];
    let l0 = left_pts[0];
    let start_mid = ((r0.0 + l0.0) * 0.5, (r0.1 + l0.1) * 0.5);
    let start_anchor = if (start_mid.0 - first_pt.0).hypot(start_mid.1 - first_pt.1) > start_r * 0.5 {
        start_mid
    } else {
        first_pt
    };
    for s in 1..13 {
        let t = s as f64 / 13.0;
        start_cap.push(pf_rot_around(
            r0.0,
            r0.1,
            start_anchor.0,
            start_anchor.1,
            PF_FIXED_PI * t,
        ));
    }

    // Rounded end cap (13-step semicircle from left[last] to right[last])
    let mut end_cap: Vec<(f64, f64)> = Vec::with_capacity(14);
    let l_last = *left_pts.last().unwrap();
    let r_last = *right_pts.last().unwrap();
    let dir_x = last_pt.0 - pts[n - 2].x;
    let dir_y = last_pt.1 - pts[n - 2].y;
    let dir_len = dir_x.hypot(dir_y);
    let (evx, evy) = if dir_len > 1e-6 {
        (dir_x / dir_len, dir_y / dir_len)
    } else {
        (-pts[n - 1].vx, -pts[n - 1].vy)
    };
    let cap_start_x = last_pt.0 + evy * radius;
    let cap_start_y = last_pt.1 - evx * radius;
    let _ = (l_last, r_last, is_complete);
    for s in 0..=13 {
        let t = s as f64 / 13.0;
        end_cap.push(pf_rot_around(
            cap_start_x,
            cap_start_y,
            last_pt.0,
            last_pt.1,
            PF_FIXED_PI * t,
        ));
    }

    let mut outline = Vec::with_capacity(left_pts.len() + end_cap.len() + right_pts.len() + start_cap.len());
    outline.extend_from_slice(&left_pts);
    outline.extend_from_slice(&end_cap);
    outline.extend(right_pts.into_iter().rev());
    outline.extend_from_slice(&start_cap);
    outline
}

/// Top-level `perfect-freehand` `getStroke` equivalent for solid whiteboard strokes.
/// Uses balanced handwriting parameters (`thinning: 0.55`, `smoothing: 0.5`, `streamline: 0.45`)
/// with real hardware stylus pressure (`simulate_pressure = false`) when present and
/// velocity-simulated pressure (`simulate_pressure = true`) for mouse/touch.
fn get_perfect_freehand_outline(
    points: &[[f64; 2]],
    pressures: &[f64],
    base_w: f64,
    enable_thinning: bool,
    is_complete: bool,
) -> Vec<(f64, f64)> {
    let thinning = if enable_thinning { PF_THINNING } else { 0.0 };
    let has_real_pen_pressure = enable_thinning && has_pressure_variation(pressures);
    let simulate_pressure = enable_thinning && !has_real_pen_pressure;
    let streamline = if has_real_pen_pressure { PF_STREAMLINE } else { 0.55 };
    let smoothing = if has_real_pen_pressure { PF_SMOOTHING } else { 0.62 };
    let stroke_pts = pf_get_stroke_points(points, pressures, streamline, is_complete);
    pf_get_stroke_outline_points(
        &stroke_pts,
        base_w,
        thinning,
        smoothing,
        simulate_pressure,
        is_complete,
    )
}

/// Renders a closed `perfect-freehand` outline polygon using quadratic midpoint curves
/// (Excalidraw's `getSvgPathFromStroke` rendered directly onto Canvas2D).
fn draw_pf_polygon_path(
    ctx: &CanvasRenderingContext2d,
    ox: f64,
    oy: f64,
    outline: &[(f64, f64)],
    stroke_color: &str,
) {
    let len = outline.len();
    if len < 3 {
        return;
    }
    let zoom = CURRENT_RENDER_ZOOM.with(|c| c.get());
    let lod_min_dist_sq = if zoom < 0.65 && len > 48 {
        let step = 1.15 / zoom.max(0.08);
        step * step
    } else {
        0.0
    };

    ctx.begin_path();
    let p0 = outline[0];
    let p1 = outline[1];
    let first_mid_x = ox + (p0.0 + p1.0) * 0.5;
    let first_mid_y = oy + (p0.1 + p1.1) * 0.5;
    ctx.move_to(first_mid_x, first_mid_y);

    if lod_min_dist_sq > 0.0 {
        let mut prev = p1;
        for i in 2..=len {
            let cur = outline[i % len];
            let dx = cur.0 - prev.0;
            let dy = cur.1 - prev.1;
            if i < len && dx * dx + dy * dy < lod_min_dist_sq {
                continue;
            }
            let mx = ox + (prev.0 + cur.0) * 0.5;
            let my = oy + (prev.1 + cur.1) * 0.5;
            ctx.quadratic_curve_to(ox + prev.0, oy + prev.1, mx, my);
            prev = cur;
        }
        ctx.quadratic_curve_to(ox + p0.0, oy + p0.1, first_mid_x, first_mid_y);
    } else {
        for i in 1..len {
            let cur = outline[i];
            let next = outline[(i + 1) % len];
            let mx = ox + (cur.0 + next.0) * 0.5;
            let my = oy + (cur.1 + next.1) * 0.5;
            ctx.quadratic_curve_to(ox + cur.0, oy + cur.1, mx, my);
        }
        ctx.quadratic_curve_to(ox + p0.0, oy + p0.1, first_mid_x, first_mid_y);
    }
    ctx.close_path();
    ctx.set_fill_style_str(stroke_color);
    ctx.fill();
}

fn pf_polygon_to_svg_d(ox: f64, oy: f64, outline: &[(f64, f64)]) -> String {
    let len = outline.len();
    if len < 3 {
        return String::new();
    }
    use std::fmt::Write;
    let p0 = outline[0];
    let p1 = outline[1];
    let first_mid_x = ox + (p0.0 + p1.0) * 0.5;
    let first_mid_y = oy + (p0.1 + p1.1) * 0.5;
    let mut d = String::with_capacity(len * 28 + 48);
    let _ = write!(d, "M{first_mid_x:.2} {first_mid_y:.2}");
    for i in 1..len {
        let cur = outline[i];
        let next = outline[(i + 1) % len];
        let mx = ox + (cur.0 + next.0) * 0.5;
        let my = oy + (cur.1 + next.1) * 0.5;
        let _ = write!(d, " Q{:.2} {:.2} {mx:.2} {my:.2}", ox + cur.0, oy + cur.1);
    }
    let _ = write!(
        d,
        " Q{:.2} {:.2} {first_mid_x:.2} {first_mid_y:.2} Z",
        ox + p0.0,
        oy + p0.1
    );
    d
}

/// Converts a Freehand element to a faithful SVG `<circle>` or `<path>` matching canvas rendering.
pub fn freehand_to_svg_element(
    el: &WhiteboardElement,
    points: &[[f64; 2]],
    pressures: &[f64],
    stroke: &str,
    opacity: f64,
    dash: &str,
    rot: &str,
) -> String {
    let n = points.len();
    if n == 0 {
        return String::new();
    }
    let base_w = el.style.stroke_width.max(1.0);
    if n == 1 {
        let cx = el.x + points[0][0];
        let cy = el.y + points[0][1];
        let r = base_w * 0.5;
        return format!(
            "<circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\" fill=\"{stroke}\" opacity=\"{opacity:.2}\"{rot}/>\n"
        );
    }

    if !matches!(el.style.stroke_style, StrokeStyle::Solid) {
        let smooth = smooth_freehand_points(points, pressures);
        let sn = smooth.len();
        if sn == 0 {
            return String::new();
        }
        let mut d = format!("M{:.2} {:.2}", el.x + smooth[0].0, el.y + smooth[0].1);
        if sn == 2 {
            d.push_str(&format!(" L{:.2} {:.2}", el.x + smooth[1].0, el.y + smooth[1].1));
        } else if sn >= 3 {
            d.push_str(&format!(
                " L{:.2} {:.2}",
                el.x + (smooth[0].0 + smooth[1].0) * 0.5,
                el.y + (smooth[0].1 + smooth[1].1) * 0.5
            ));
            for i in 1..sn - 1 {
                let cx_p = el.x + smooth[i].0;
                let cy_p = el.y + smooth[i].1;
                let nx = el.x + (smooth[i].0 + smooth[i + 1].0) * 0.5;
                let ny = el.y + (smooth[i].1 + smooth[i + 1].1) * 0.5;
                d.push_str(&format!(" Q{cx_p:.2} {cy_p:.2} {nx:.2} {ny:.2}"));
            }
            let last = smooth[sn - 1];
            d.push_str(&format!(" L{:.2} {:.2}", el.x + last.0, el.y + last.1));
        }
        return format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{base_w:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
        );
    }

    let outline = get_perfect_freehand_outline(points, pressures, base_w, el.style.simulate_pressure, true);
    let d = pf_polygon_to_svg_d(el.x, el.y, &outline);
    if d.is_empty() {
        return String::new();
    }
    format!("<path d=\"{d}\" fill=\"{stroke}\" opacity=\"{opacity:.2}\"{rot}/>\n")
}

fn draw_centerline_xy(
    ctx: &CanvasRenderingContext2d,
    ox: f64,
    oy: f64,
    points: &[(f64, f64)],
    base_w: f64,
    stroke_color: &str,
) {
    let n = points.len();
    if n == 0 {
        return;
    }
    if n == 1 {
        ctx.begin_path();
        let _ = ctx.arc(
            ox + points[0].0,
            oy + points[0].1,
            base_w * 0.5,
            0.0,
            std::f64::consts::TAU,
        );
        ctx.set_fill_style_str(stroke_color);
        ctx.fill();
        return;
    }
    let zoom = CURRENT_RENDER_ZOOM.with(|c| c.get());
    let lod_min_dist_sq = if zoom < 0.75 && n > 24 {
        let step = 1.25 / zoom.max(0.08);
        step * step
    } else {
        0.0
    };
    ctx.begin_path();
    ctx.move_to(ox + points[0].0, oy + points[0].1);
    if n == 2 {
        ctx.line_to(ox + points[1].0, oy + points[1].1);
    } else if lod_min_dist_sq > 0.0 {
        let mut prev = points[0];
        for i in 1..n - 1 {
            let p = points[i];
            let dx = p.0 - prev.0;
            let dy = p.1 - prev.1;
            if dx * dx + dy * dy < lod_min_dist_sq {
                continue;
            }
            let mx = ox + (prev.0 + p.0) * 0.5;
            let my = oy + (prev.1 + p.1) * 0.5;
            ctx.quadratic_curve_to(ox + prev.0, oy + prev.1, mx, my);
            prev = p;
        }
        let last = points[n - 1];
        ctx.line_to(ox + last.0, oy + last.1);
    } else {
        ctx.line_to(
            ox + (points[0].0 + points[1].0) * 0.5,
            oy + (points[0].1 + points[1].1) * 0.5,
        );
        for i in 1..n - 1 {
            let cx_p = ox + points[i].0;
            let cy_p = oy + points[i].1;
            let nx = ox + (points[i].0 + points[i + 1].0) * 0.5;
            let ny = oy + (points[i].1 + points[i + 1].1) * 0.5;
            ctx.quadratic_curve_to(cx_p, cy_p, nx, ny);
        }
        let last = points[n - 1];
        ctx.line_to(ox + last.0, oy + last.1);
    }
    ctx.set_stroke_style_str(stroke_color);
    ctx.set_line_width(base_w);
    ctx.stroke();
}

/// Fast direct Canvas 2D path for in-progress freehand strokes on the overlay canvas.
/// Avoids per-frame SVG `d` string formatting, `new Path2D(d)` JS parsing, and cache thrashing.
fn draw_live_freehand(
    ctx: &CanvasRenderingContext2d,
    el: &WhiteboardElement,
    points: &[[f64; 2]],
    pressures: &[f64],
    predicted_points: &[[f64; 2]],
    stroke_color: &str,
) {
    let n = points.len();
    if n == 0 {
        return;
    }
    let base_w = el.style.stroke_width.max(1.0);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");

    if n == 1 && predicted_points.is_empty() {
        ctx.begin_path();
        let _ = ctx.arc(
            el.x + points[0][0],
            el.y + points[0][1],
            base_w * 0.5,
            0.0,
            std::f64::consts::TAU,
        );
        ctx.set_fill_style_str(stroke_color);
        ctx.fill();
        return;
    }

    if !predicted_points.is_empty() {
        let tail_p = pressures.last().copied().unwrap_or(0.5);
        let rendered_with_pred = LIVE_PTS_SCRATCH.with(|pts_cell| {
            LIVE_PRESSURES_SCRATCH.with(|pr_cell| {
                let mut draw_pts = pts_cell.borrow_mut();
                let mut draw_pressures = pr_cell.borrow_mut();
                draw_pts.clear();
                draw_pts.extend_from_slice(points);
                draw_pts.extend_from_slice(predicted_points);
                draw_pressures.clear();
                draw_pressures.extend_from_slice(pressures);
                for _ in 0..predicted_points.len() {
                    draw_pressures.push(tail_p);
                }
                if matches!(el.style.stroke_style, StrokeStyle::Solid) {
                    let enable_thinning = el.style.simulate_pressure;
                    let outline = get_perfect_freehand_outline(
                        &draw_pts,
                        &draw_pressures,
                        base_w,
                        enable_thinning,
                        false,
                    );
                    if outline.len() >= 3 {
                        draw_pf_polygon_path(ctx, el.x, el.y, &outline, stroke_color);
                        return true;
                    }
                }
                let smooth = smooth_freehand_points(&draw_pts, &draw_pressures);
                let pts: Vec<(f64, f64)> = smooth.iter().map(|&(x, y, _)| (x, y)).collect();
                draw_centerline_xy(ctx, el.x, el.y, &pts, base_w, stroke_color);
                true
            })
        });
        if rendered_with_pred {
            return;
        }
    }

    if matches!(el.style.stroke_style, StrokeStyle::Solid) {
        let enable_thinning = el.style.simulate_pressure;
        let outline = get_perfect_freehand_outline(points, pressures, base_w, enable_thinning, false);
        if outline.len() >= 3 {
            draw_pf_polygon_path(ctx, el.x, el.y, &outline, stroke_color);
            return;
        }
    }

    let smooth = smooth_freehand_points(points, pressures);
    let pts: Vec<(f64, f64)> = smooth.iter().map(|&(x, y, _)| (x, y)).collect();
    draw_centerline_xy(ctx, el.x, el.y, &pts, base_w, stroke_color);
}

fn draw_smooth_freehand(
    ctx: &CanvasRenderingContext2d,
    el: &WhiteboardElement,
    points: &[[f64; 2]],
    pressures: &[f64],
    stroke_color: &str,
) {
    let n = points.len();
    if n == 0 {
        return;
    }
    let base_w = el.style.stroke_width.max(1.0);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");

    if n == 1 {
        ctx.begin_path();
        let _ = ctx.arc(
            el.x + points[0][0],
            el.y + points[0][1],
            base_w * 0.5,
            0.0,
            std::f64::consts::TAU,
        );
        ctx.set_fill_style_str(stroke_color);
        ctx.fill();
        return;
    }

    // Zoom-out LOD fast-path: when zoomed far out (< 0.52), stroke a decimated polyline
    // instead of filling full-resolution Path2D bezier outlines across hundreds of writings.
    let zoom = CURRENT_RENDER_ZOOM.with(|c| c.get());
    if zoom < 0.52 && n > 10 {
        let min_step = 2.0 / zoom.max(0.06);
        let min_step_sq = min_step * min_step;
        ctx.begin_path();
        let mut prev = points[0];
        ctx.move_to(el.x + prev[0], el.y + prev[1]);
        for i in 1..n - 1 {
            let cur = points[i];
            let dx = cur[0] - prev[0];
            let dy = cur[1] - prev[1];
            if dx * dx + dy * dy >= min_step_sq {
                ctx.line_to(el.x + cur[0], el.y + cur[1]);
                prev = cur;
            }
        }
        let last = points[n - 1];
        ctx.line_to(el.x + last[0], el.y + last[1]);
        ctx.set_stroke_style_str(stroke_color);
        ctx.set_line_width(base_w);
        ctx.stroke();
        return;
    }

    let is_solid = matches!(el.style.stroke_style, StrokeStyle::Solid);
    let enable_thinning = el.style.simulate_pressure;
    let base_w_x100 = (base_w * 100.0).round() as u32;
    let cache_flag = is_solid && enable_thinning;
    let geometry_sig = freehand_geometry_sig(points, pressures);
    let key = freehand_cache_hash(
        &el.id,
        geometry_sig,
        n,
        base_w_x100,
        cache_flag,
    );
    let rendered_from_cache = FREEHAND_OUTLINE_CACHE.with(|cache| {
        let map = cache.borrow();
        if let Some(entry) = map.get(&key) {
            if entry.id == el.id
                && entry.point_len == n
                && entry.base_w_x100 == base_w_x100
                && entry.simulate_pressure == cache_flag
                && entry.geometry_sig == geometry_sig
            {
                let (ox, oy) = (el.x + entry.origin_offset.0, el.y + entry.origin_offset.1);
                match &entry.outline {
                    CachedFreehandOutline::Centerline { pts, path2d } if !is_solid => {
                        if let Some(p2d) = path2d {
                            let _ = ctx.translate(ox, oy);
                            ctx.set_stroke_style_str(stroke_color);
                            ctx.set_line_width(base_w);
                            let ok = ctx_stroke_path2d(ctx, p2d);
                            let _ = ctx.translate(-ox, -oy);
                            if ok {
                                return true;
                            }
                        }
                        draw_centerline_xy(ctx, ox, oy, pts, base_w, stroke_color);
                        return true;
                    }
                    CachedFreehandOutline::Polygon { pts, path2d } if is_solid => {
                        if let Some(p2d) = path2d {
                            let _ = ctx.translate(ox, oy);
                            ctx.set_fill_style_str(stroke_color);
                            let ok = ctx_fill_path2d(ctx, p2d);
                            let _ = ctx.translate(-ox, -oy);
                            if ok {
                                return true;
                            }
                        }
                        draw_pf_polygon_path(ctx, ox, oy, pts, stroke_color);
                        return true;
                    }
                    _ => {}
                }
            }
        }
        false
    });
    if rendered_from_cache {
        return;
    }

    // Build in the same local coordinates that will be saved at pointer-up.
    let (dx, dy) = points.iter().fold((f64::INFINITY, f64::INFINITY), |(x, y), p| {
        (x.min(p[0]), y.min(p[1]))
    });
    let normalized;
    let points = if dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0) {
        normalized = points.iter().map(|p| [p[0] - dx, p[1] - dy]).collect::<Vec<_>>();
        normalized.as_slice()
    } else {
        points
    };
    let offset = (if dx.is_finite() { dx } else { 0.0 }, if dy.is_finite() { dy } else { 0.0 });
    let (ox, oy) = (el.x + offset.0, el.y + offset.1);

    if !is_solid {
        let smooth = smooth_freehand_points(points, pressures);
        let pts: Vec<(f64, f64)> = smooth.iter().map(|&(x, y, _)| (x, y)).collect();
        let path2d = build_centerline_path2d(&pts);
        let drawn_p2d = if let Some(ref p2d) = path2d {
            let _ = ctx.translate(ox, oy);
            ctx.set_stroke_style_str(stroke_color);
            ctx.set_line_width(base_w);
            let ok = ctx_stroke_path2d(ctx, p2d);
            let _ = ctx.translate(-ox, -oy);
            ok
        } else {
            false
        };
        if !drawn_p2d {
            draw_centerline_xy(ctx, ox, oy, &pts, base_w, stroke_color);
        }
        insert_freehand_cache_entry(
            key,
            FreehandCacheEntry {
                id: el.id.clone(),
                point_len: n,
                base_w_x100,
                simulate_pressure: cache_flag,
                geometry_sig,
                origin_offset: offset,
                outline: CachedFreehandOutline::Centerline { pts, path2d },
            },
        );
        return;
    }

    let outline = get_perfect_freehand_outline(points, pressures, base_w, enable_thinning, true);
    let path2d = build_polygon_path2d(&outline);
    let drawn_p2d = if let Some(ref p2d) = path2d {
        let _ = ctx.translate(ox, oy);
        ctx.set_fill_style_str(stroke_color);
        let ok = ctx_fill_path2d(ctx, p2d);
        let _ = ctx.translate(-ox, -oy);
        ok
    } else {
        false
    };
    if !drawn_p2d {
        draw_pf_polygon_path(ctx, ox, oy, &outline, stroke_color);
    }
    insert_freehand_cache_entry(
        key,
        FreehandCacheEntry {
            id: el.id.clone(),
            point_len: n,
            base_w_x100,
            simulate_pressure: cache_flag,
            geometry_sig,
            origin_offset: offset,
            outline: CachedFreehandOutline::Polygon { pts: outline, path2d },
        },
    );
}

fn draw_shape_fill<F: Fn()>(
    ctx: &CanvasRenderingContext2d,
    fill_color: &str,
    fill_style: FillStyle,
    rect: (f64, f64, f64, f64),
    trace_path: F,
) {
    ctx.save();
    trace_path();
    match fill_style {
        FillStyle::Solid => {
            ctx.set_fill_style_str(fill_color);
            ctx.fill();
        }
        FillStyle::Hachure | FillStyle::CrossHatch => {
            ctx.clip();
            let (x, y, w, h) = rect;
            ctx.set_stroke_style_str(fill_color);
            ctx.set_line_width(1.6);
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.6);
            let step = 10.0;
            let diag = w + h;
            ctx.begin_path();
            let mut d = -h;
            while d < diag {
                ctx.move_to(x + d, y);
                ctx.line_to(x + d - h, y + h);
                d += step;
            }
            if matches!(fill_style, FillStyle::CrossHatch) {
                let mut d2 = -h;
                while d2 < diag {
                    ctx.move_to(x + d2 - h, y);
                    ctx.line_to(x + d2, y + h);
                    d2 += step;
                }
            }
            ctx.stroke();
        }
    }
    ctx.restore();
}

fn trace_rounded_rect(ctx: &CanvasRenderingContext2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    ctx.begin_path();
    if r <= 0.5 {
        ctx.rect(x, y, w, h);
        return;
    }
    ctx.move_to(x + r, y);
    ctx.line_to(x + w - r, y);
    ctx.quadratic_curve_to(x + w, y, x + w, y + r);
    ctx.line_to(x + w, y + h - r);
    ctx.quadratic_curve_to(x + w, y + h, x + w - r, y + h);
    ctx.line_to(x + r, y + h);
    ctx.quadratic_curve_to(x, y + h, x, y + h - r);
    ctx.line_to(x, y + r);
    ctx.quadratic_curve_to(x, y, x + r, y);
    ctx.close_path();
}

fn trace_rough_rect(
    ctx: &CanvasRenderingContext2d,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    amp: f64,
    rng: &mut Rng,
) {
    if r > 2.0 {
        trace_rounded_rect(
            ctx,
            x + rng.jitter(amp * 0.6),
            y + rng.jitter(amp * 0.6),
            w + rng.jitter(amp * 0.6),
            h + rng.jitter(amp * 0.6),
            r,
        );
        return;
    }
    ctx.begin_path();
    trace_rough_segment(ctx, x, y, x + w, y, amp, rng, true);
    trace_rough_segment(ctx, x + w, y, x + w, y + h, amp, rng, false);
    trace_rough_segment(ctx, x + w, y + h, x, y + h, amp, rng, false);
    trace_rough_segment(ctx, x, y + h, x, y, amp, rng, false);
}

fn trace_rough_segment(
    ctx: &CanvasRenderingContext2d,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    amp: f64,
    rng: &mut Rng,
    move_start: bool,
) {
    if amp <= 0.01 {
        if move_start {
            ctx.move_to(x1, y1);
        }
        ctx.line_to(x2, y2);
        return;
    }
    let sx = x1 + rng.jitter(amp * 0.5);
    let sy = y1 + rng.jitter(amp * 0.5);
    let ex = x2 + rng.jitter(amp * 0.5);
    let ey = y2 + rng.jitter(amp * 0.5);
    let mx = (sx + ex) * 0.5 + rng.jitter(amp);
    let my = (sy + ey) * 0.5 + rng.jitter(amp);
    if move_start {
        ctx.move_to(sx, sy);
    }
    ctx.quadratic_curve_to(mx, my, ex, ey);
}

fn draw_arrowhead(
    ctx: &CanvasRenderingContext2d,
    head: Arrowhead,
    x: f64,
    y: f64,
    angle: f64,
    size: f64,
    color: &str,
) {
    match head {
        Arrowhead::None => {}
        Arrowhead::Arrow => {
            let spread = 0.48;
            ctx.begin_path();
            ctx.move_to(x - size * (angle - spread).cos(), y - size * (angle - spread).sin());
            ctx.line_to(x, y);
            ctx.line_to(x - size * (angle + spread).cos(), y - size * (angle + spread).sin());
            ctx.stroke();
        }
        Arrowhead::Triangle => {
            let spread = 0.44;
            ctx.begin_path();
            ctx.move_to(x, y);
            ctx.line_to(x - size * (angle - spread).cos(), y - size * (angle - spread).sin());
            ctx.line_to(x - size * (angle + spread).cos(), y - size * (angle + spread).sin());
            ctx.close_path();
            ctx.set_fill_style_str(color);
            ctx.fill();
            ctx.stroke();
        }
        Arrowhead::Dot => {
            ctx.begin_path();
            let _ = ctx.arc(x, y, size * 0.28, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(color);
            ctx.fill();
        }
        Arrowhead::Bar => {
            let perp = angle + std::f64::consts::FRAC_PI_2;
            let half = size * 0.45;
            ctx.begin_path();
            ctx.move_to(x - half * perp.cos(), y - half * perp.sin());
            ctx.line_to(x + half * perp.cos(), y + half * perp.sin());
            ctx.stroke();
        }
    }
}

fn draw_selection_chrome(
    ctx: &CanvasRenderingContext2d,
    elements: &[&WhiteboardElement],
    selected_ids: &HashSet<String>,
    zoom: f64,
) {
    let selected: Vec<&WhiteboardElement> = elements
        .iter()
        .copied()
        .filter(|e| selected_ids.contains(&e.id))
        .collect();
    if selected.is_empty() {
        return;
    }

    let inv = 1.0 / zoom.max(0.2);
    let pad = 6.0 * inv;
    let is_single = selected.len() == 1;
    let single_angle = if is_single { selected[0].angle } else { 0.0 };

    // Excalidraw-style straight 2-point Line/Arrow: NO bounding box, only endpoint + midpoint handles
    if is_single && is_straight_two_point_linear(selected[0]) {
        let el = selected[0];
        if !el.locked {
            ctx.save();
            set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
            for (handle, hx, hy) in linear_handle_positions(el) {
                match handle {
                    LinearHandle::Point(_) => {
                        ctx.begin_path();
                        let _ = ctx.arc(hx, hy, 5.2 * inv, 0.0, std::f64::consts::TAU);
                        ctx.set_fill_style_str("#ffffff");
                        ctx.set_stroke_style_str("#6366f1");
                        ctx.set_line_width(1.6 * inv);
                        ctx.fill();
                        ctx.stroke();
                    }
                    LinearHandle::Midpoint => {
                        ctx.begin_path();
                        let _ = ctx.arc(hx, hy, 3.6 * inv, 0.0, std::f64::consts::TAU);
                        ctx.set_fill_style_str("#a5b4fc");
                        ctx.set_stroke_style_str("#6366f1");
                        ctx.set_line_width(1.2 * inv);
                        ctx.fill();
                        ctx.stroke();
                    }
                }
            }
            ctx.restore();
        }
        return;
    }

    // Per-element subtle selection outline when multiple elements are selected
    if !is_single {
        for el in &selected {
            let (ex1, ey1, ex2, ey2) = el.bounds();
            let ecx = (ex1 + ex2) * 0.5;
            let ecy = (ey1 + ey2) * 0.5;
            ctx.save();
            if el.angle.abs() > 1e-5 {
                let _ = ctx.translate(ecx, ecy);
                let _ = ctx.rotate(el.angle);
                let _ = ctx.translate(-ecx, -ecy);
            }
            ctx.set_stroke_style_str("rgba(99, 102, 241, 0.55)");
            ctx.set_line_width(1.1 * inv);
            set_stroke_dash(ctx, StrokeStyle::Dashed, 1.0 * inv);
            ctx.stroke_rect(ex1 - 2.0 * inv, ey1 - 2.0 * inv, (ex2 - ex1) + 4.0 * inv, (ey2 - ey1) + 4.0 * inv);
            ctx.restore();
        }
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for el in &selected {
        let (x1, y1, x2, y2) = if is_single {
            el.bounds()
        } else {
            rotated_aabb(el)
        };
        min_x = min_x.min(x1);
        min_y = min_y.min(y1);
        max_x = max_x.max(x2);
        max_y = max_y.max(y2);
    }

    let bx1 = min_x - pad;
    let by1 = min_y - pad;
    let bx2 = max_x + pad;
    let by2 = max_y + pad;
    let cx = (bx1 + bx2) * 0.5;
    let cy = (by1 + by2) * 0.5;

    ctx.save();
    if single_angle.abs() > 1e-5 {
        let _ = ctx.translate(cx, cy);
        let _ = ctx.rotate(single_angle);
        let _ = ctx.translate(-cx, -cy);
    }

    ctx.set_stroke_style_str("#6366f1");
    ctx.set_line_width(1.4 * inv);
    set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
    ctx.stroke_rect(bx1, by1, bx2 - bx1, by2 - by1);

    let all_locked = selected.iter().all(|e| e.locked);
    if !all_locked {
        let hs = 8.0 * inv;
        let handles = handle_positions((bx1, by1, bx2, by2), zoom);

        // Stem for rotation handle
        let rot = handles[8];
        ctx.begin_path();
        ctx.move_to((bx1 + bx2) * 0.5, by1);
        ctx.line_to(rot.1, rot.2);
        ctx.stroke();

        for (idx, (_, hx, hy)) in handles.iter().enumerate() {
            ctx.set_fill_style_str("#ffffff");
            ctx.set_stroke_style_str("#6366f1");
            ctx.set_line_width(1.5 * inv);
            if idx == 8 {
                ctx.begin_path();
                let _ = ctx.arc(*hx, *hy, hs * 0.65, 0.0, std::f64::consts::TAU);
                ctx.fill();
                ctx.stroke();
            } else {
                ctx.fill_rect(*hx - hs * 0.5, *hy - hs * 0.5, hs, hs);
                ctx.stroke_rect(*hx - hs * 0.5, *hy - hs * 0.5, hs, hs);
            }
        }
    }

    ctx.restore();

    // For bent/curved single Line or Arrow, also overlay circular endpoint & bend-point handles
    if is_single
        && !all_locked
        && matches!(
            selected[0].kind,
            ElementKind::Arrow { .. } | ElementKind::Line { .. }
        )
    {
        ctx.save();
        set_stroke_dash(ctx, StrokeStyle::Solid, 1.0);
        for (handle, hx, hy) in linear_handle_positions(selected[0]) {
            if let LinearHandle::Point(_) = handle {
                ctx.begin_path();
                let _ = ctx.arc(hx, hy, 5.0 * inv, 0.0, std::f64::consts::TAU);
                ctx.set_fill_style_str("#ffffff");
                ctx.set_stroke_style_str("#6366f1");
                ctx.set_line_width(1.6 * inv);
                ctx.fill();
                ctx.stroke();
            }
        }
        ctx.restore();
    }
}

