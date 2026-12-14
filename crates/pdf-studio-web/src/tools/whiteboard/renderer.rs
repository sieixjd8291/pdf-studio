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
    Ribbon {
        left: Vec<(f64, f64)>,
        right: Vec<(f64, f64)>,
        start_cap: (f64, f64),
        end_cap: (f64, f64),
    },
    Centerline {
        pts: Vec<(f64, f64)>,
    },
}

struct FreehandCacheEntry {
    id: String,
    updated_at: u64,
    point_len: usize,
    base_w_x100: u32,
    simulate_pressure: bool,
    outline: CachedFreehandOutline,
}

const MAX_FREEHAND_CACHE: usize = 2048;
const MAX_CACHED_IMAGES: usize = 64;

fn freehand_cache_hash(
    id: &str,
    updated_at: u64,
    points: &[[f64; 2]],
    pressures: &[f64],
    base_w_x100: u32,
    simulate_pressure: bool,
) -> u64 {
    let point_len = points.len();
    let mut h: u64 = 0xcbf29ce484222325 ^ updated_at ^ ((point_len as u64) << 16);
    for &b in id.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    if let Some(first) = points.first() {
        h ^= first[0].to_bits().rotate_left(7) ^ first[1].to_bits().rotate_right(11);
        h = h.wrapping_mul(0x100000001b3);
    }
    if let Some(last) = points.last() {
        h ^= last[0].to_bits().rotate_left(13) ^ last[1].to_bits().rotate_right(5);
        h = h.wrapping_mul(0x100000001b3);
    }
    if let Some(&lp) = pressures.last() {
        h ^= lp.to_bits();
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
    pub is_dark: bool,
    pub on_image_loaded: Option<Rc<dyn Fn()>>,
    pub on_need_image_asset: Option<Rc<dyn Fn(String)>>,
    pub on_need_pdf_page: Option<Rc<dyn Fn(String, usize, Option<String>, Option<String>)>>,
}

pub fn render_page_to_canvas(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    overlay: &RenderOverlay<'_>,
) {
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

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.set_image_smoothing_enabled(true);
    let _ = js_sys::Reflect::set(
        ctx.as_ref(),
        &wasm_bindgen::JsValue::from_str("imageSmoothingQuality"),
        &wasm_bindgen::JsValue::from_str("medium"),
    );

    // Background fill synced with PDF Studio theme (pure white / pure black) or explicit custom override
    let bg = match (page.background_color.as_deref(), overlay.is_dark) {
        (Some(c), false) if !c.is_empty() => c,
        (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
        (Some("#f5faff"), true) => "#0a1018",
        (Some("#fffce8"), true) => "#14120a",
        (Some("#fdf8f6"), true) => "#140d0d",
        (Some(c), true) if !c.is_empty() => c,
        (_, true) => "#000000",
        (_, false) => "#ffffff",
    };
    if page.is_notebook_mode() {
        let desk_bg = if overlay.is_dark { "#0d1016" } else { "#e8edf3" };
        ctx.set_fill_style_str(desk_bg);
        ctx.fill_rect(0.0, 0.0, css_w, css_h);
    } else {
        ctx.set_fill_style_str(bg);
        ctx.fill_rect(0.0, 0.0, css_w, css_h);
        // Optional infinite grid
        if page.grid_enabled {
            draw_grid(&ctx, page, css_w, css_h, overlay.is_dark);
        }
    }

    // Apply device-pixel-snapped camera world transform to eliminate pan shimmer/jitter
    ctx.save();
    let snap_x = (page.camera.x * dpr).round() / dpr;
    let snap_y = (page.camera.y * dpr).round() / dpr;
    let _ = ctx.translate(snap_x, snap_y);
    let _ = ctx.scale(page.camera.zoom, page.camera.zoom);

    // Viewport bounds (computed early so both notebook sheets and elements are viewport-culled)
    let z = page.camera.zoom.max(0.05);
    let margin = 120.0 / z;
    let vis_x1 = -page.camera.x / z - margin;
    let vis_y1 = -page.camera.y / z - margin;
    let vis_x2 = (css_w - page.camera.x) / z + margin;
    let vis_y2 = (css_h - page.camera.y) / z + margin;

    let mut visible_sheet_ys: Vec<f64> = Vec::new();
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
        for idx in 0..count {
            let sy = idx as f64 * (sheet_h + sheet_gap);
            if sy + sheet_h < vis_y1 || sy > vis_y2 {
                continue;
            }
            visible_sheet_ys.push(sy);

            // Fast flat layered paper elevation (avoids expensive Canvas2D shadowBlur Gaussian stalls)
            ctx.set_fill_style_str(shadow_outer);
            ctx.fill_rect(3.0, sy + 5.0, sheet_w, sheet_h);
            ctx.set_fill_style_str(shadow_inner);
            ctx.fill_rect(1.0, sy + 2.0, sheet_w, sheet_h);

            ctx.set_fill_style_str(bg);
            ctx.fill_rect(0.0, sy, sheet_w, sheet_h);

            ctx.set_stroke_style_str(border_col);
            ctx.set_line_width(1.0 / page.camera.zoom.max(0.25));
            ctx.stroke_rect(0.0, sy, sheet_w, sheet_h);

            if page.grid_enabled {
                ctx.save();
                ctx.set_stroke_style_str(grid_col);
                ctx.set_line_width(0.8 / page.camera.zoom.max(0.25));
                ctx.begin_path();
                let mut gx = step;
                while gx < sheet_w {
                    ctx.move_to(gx, sy);
                    ctx.line_to(gx, sy + sheet_h);
                    gx += step;
                }
                let mut gy = step;
                while gy < sheet_h {
                    ctx.move_to(0.0, sy + gy);
                    ctx.line_to(sheet_w, sy + gy);
                    gy += step;
                }
                ctx.stroke();
                ctx.restore();
            }

            ctx.save();
            ctx.set_fill_style_str(num_col);
            ctx.set_font("500 11px Inter, system-ui, sans-serif");
            ctx.set_text_align("right");
            ctx.set_text_baseline("bottom");
            let _ = ctx.fill_text(&format!("Page {}", idx + 1), sheet_w - 18.0, sy + sheet_h - 12.0);
            ctx.restore();
        }
    }

    let mut visible: Vec<&WhiteboardElement> = Vec::with_capacity(page.elements.len().min(256));
    for el in &page.elements {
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
        if ((ex2 - ex1) * z + stroke_px) < 0.6
            && ((ey2 - ey1) * z + stroke_px) < 0.6
            && !overlay.selected_ids.contains(&el.id)
        {
            continue;
        }
        visible.push(el);
    }
    visible.sort_by_key(|e| e.z_index);

    CURRENT_RENDER_ZOOM.with(|c| c.set(page.camera.zoom));
    if page.is_notebook_mode() {
        if !visible_sheet_ys.is_empty() {
            let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
            let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
            ctx.save();
            ctx.begin_path();
            for &sy in &visible_sheet_ys {
                ctx.rect(0.0, sy, sheet_w, sheet_h);
            }
            ctx.clip();
            for el in &visible {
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
            ctx.restore();
        }
    } else {
        for el in &visible {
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

    // Selection chrome (hidden while inline text editor is active for the selected text element)
    if !overlay.selected_ids.is_empty() {
        let hide_for_text_edit = overlay.editing_text_id.is_some_and(|edit_id| {
            overlay.selected_ids.len() == 1 && overlay.selected_ids.contains(edit_id)
        });
        if !hide_for_text_edit {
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
            for el in &visible {
                if !cands.contains(&el.id) {
                    continue;
                }
                let (x1, y1, x2, y2) = el.bounds();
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
    let bg = match (page.background_color.as_deref(), is_dark) {
        (Some(c), false) if !c.is_empty() => c,
        (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
        (Some("#f5faff"), true) => "#0a1018",
        (Some("#fffce8"), true) => "#14120a",
        (Some("#fdf8f6"), true) => "#140d0d",
        (Some(c), true) if !c.is_empty() => c,
        (_, true) => "#000000",
        (_, false) => "#ffffff",
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.set_fill_style_str(bg);
    ctx.fill_rect(0.0, 0.0, target_w as f64, target_h as f64);
    let ox = (dx_css * dpr).round();
    let oy = (dy_css * dpr).round();
    let _ = ctx.draw_image_with_html_canvas_element(cache, ox, oy);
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
        ctx.begin_path();
        let mut clipped = false;
        for idx in 0..count {
            let sy = idx as f64 * (sheet_h + sheet_gap);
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

/// Renders ONLY the in-progress freehand stroke + optional brush cursor onto a dedicated
/// transparent overlay `<canvas>` — zero full-scene redraws and zero bitmap blits.
pub fn render_active_stroke_to_overlay(
    overlay_canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    active_el: &WhiteboardElement,
    css_w: f64,
    css_h: f64,
    dpr: f64,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = overlay_canvas.get_context("2d") else {
        return;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return;
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);

    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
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
        let sidx = page.notebook_nearest_sheet_index(active_el.y);
        let sy = sidx as f64 * (sheet_h + sheet_gap);
        ctx.begin_path();
        ctx.rect(0.0, sy, sheet_w, sheet_h);
        ctx.clip();
    }
    if let ElementKind::Freehand { points, pressures } = &active_el.kind {
        ctx.save();
        ctx.set_global_alpha(active_el.style.opacity.clamp(0.05, 1.0));
        set_stroke_dash(&ctx, active_el.style.stroke_style, active_el.style.stroke_width);
        let stroke_col = resolve_theme_stroke_str(&active_el.style.stroke_color, is_dark);
        draw_smooth_freehand_live(&ctx, active_el, points, pressures, stroke_col);
        ctx.restore();
    } else {
        draw_element(&ctx, active_el, is_dark, None, None, None, false);
    }
    ctx.restore();

    if let Some(cur) = brush_cursor {
        draw_brush_cursor(&ctx, cur, is_dark);
    }
}

/// Renders ONLY the hover brush/eraser/laser cursor onto the dedicated transparent
/// overlay `<canvas>` in O(1) without touching or re-rendering the main scene canvas.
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
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = overlay_canvas.get_context("2d") else {
        return;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
        return;
    };
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, target_w as f64, target_h as f64);
    if let Some(cur) = brush_cursor {
        let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        ctx.set_image_smoothing_enabled(true);
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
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
    let target_w = (css_w * dpr).round().max(1.0) as u32;
    let target_h = (css_h * dpr).round().max(1.0) as u32;
    if overlay_canvas.width() != target_w {
        overlay_canvas.set_width(target_w);
    }
    if overlay_canvas.height() != target_h {
        overlay_canvas.set_height(target_h);
    }
    let Ok(Some(raw_ctx)) = overlay_canvas.get_context("2d") else {
        return;
    };
    let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() else {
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
    let w = overlay_canvas.width();
    let h = overlay_canvas.height();
    if w == 0 || h == 0 {
        return;
    }
    if let Ok(Some(raw_ctx)) = overlay_canvas.get_context("2d") {
        if let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() {
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            ctx.clear_rect(0.0, 0.0, w as f64, h as f64);
        }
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

        if rad <= 5.5 && !cur.is_stylus {
            ctx.begin_path();
            let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&fill_col);
            ctx.fill();
        } else if rad <= 4.0 {
            ctx.begin_path();
            let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&fill_col);
            ctx.fill();
        } else {
            // Larger brush or stylus hover: translucent size ring + crisp center pinpoint dot
            ctx.save();
            ctx.set_global_alpha(0.22);
            ctx.begin_path();
            let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&fill_col);
            ctx.fill();
            ctx.restore();

            ctx.begin_path();
            let _ = ctx.arc(cur.screen_x, cur.screen_y, rad, 0.0, std::f64::consts::TAU);
            ctx.set_stroke_style_str(&fill_col);
            ctx.set_line_width(1.35);
            ctx.stroke();

            ctx.begin_path();
            let _ = ctx.arc(cur.screen_x, cur.screen_y, 1.8, 0.0, std::f64::consts::TAU);
            ctx.set_fill_style_str(&fill_col);
            ctx.fill();
        }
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
    for i in 1..trail.len() {
        let p0 = trail[i - 1];
        let p1 = trail[i];
        if p0.stroke_id != p1.stroke_id {
            continue;
        }
        let age = (now_ms - p1.t).max(0.0);
        let life = (1.0 - age / 280.0).clamp(0.0, 1.0);
        if life <= 0.01 {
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
        let color = if is_dark {
            format!("rgba(248, 250, 252, {:.3})", life * 0.34)
        } else {
            format!("rgba(100, 116, 139, {:.3})", life * 0.34)
        };
        ctx.begin_path();
        ctx.move_to(prev_x, prev_y);
        ctx.quadratic_curve_to(p0.x, p0.y, mid_x, mid_y);
        ctx.set_stroke_style_str(&color);
        ctx.set_line_width((10.0 * life + 2.5) * inv);
        ctx.stroke();
    }
    ctx.restore();
}

/// Computes world-to-minimap transform `(min_x, min_y, scale)` and renders a lightweight minimap.
#[allow(dead_code)]
pub fn render_minimap(
    canvas: &HtmlCanvasElement,
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
    is_dark: bool,
) -> (f64, f64, f64) {
    let mw = 176.0_f64;
    let mh = 112.0_f64;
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

    let mut min_x = vx1;
    let mut min_y = vy1;
    let mut max_x = vx2;
    let mut max_y = vy2;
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
    let scale = ((mw - 12.0) / world_w).min((mh - 12.0) / world_h);
    let ox = (mw - world_w * scale) * 0.5;
    let oy = (mh - world_h * scale) * 0.5;

    if let Ok(Some(raw_ctx)) = canvas.get_context("2d") {
        if let Ok(ctx) = raw_ctx.dyn_into::<CanvasRenderingContext2d>() {
            ctx.set_fill_style_str(if is_dark { "#18181b" } else { "#f8fafc" });
            ctx.fill_rect(0.0, 0.0, mw, mh);

            // Elements simplified
            ctx.set_fill_style_str(if is_dark {
                "rgba(148, 163, 184, 0.55)"
            } else {
                "rgba(71, 85, 105, 0.45)"
            });
            for el in &page.elements {
                let (x1, y1, x2, y2) = el.bounds();
                let rx = ox + (x1 - min_x) * scale;
                let ry = oy + (y1 - min_y) * scale;
                let rw = ((x2 - x1) * scale).max(2.0);
                let rh = ((y2 - y1) * scale).max(2.0);
                ctx.fill_rect(rx, ry, rw, rh);
            }

            // Viewport box
            let bx = ox + (vx1 - min_x) * scale;
            let by = oy + (vy1 - min_y) * scale;
            let bw = ((vx2 - vx1) * scale).max(8.0);
            let bh = ((vy2 - vy1) * scale).max(6.0);
            ctx.set_fill_style_str("rgba(99, 102, 241, 0.14)");
            ctx.set_stroke_style_str("#6366f1");
            ctx.set_line_width(1.25);
            ctx.fill_rect(bx, by, bw, bh);
            ctx.stroke_rect(bx, by, bw, bh);
        }
    }
    (min_x - ox / scale.max(1e-6), min_y - oy / scale.max(1e-6), scale)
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
                .or_else(|| pages.get(cur).filter(|s| !s.is_empty()).cloned())
                .or_else(|| {
                    if cur == 0 {
                        cover_asset_id
                            .as_deref()
                            .and_then(crate::storage::get_wb_asset_data_url_sync)
                            .or_else(|| pages.first().filter(|s| !s.is_empty()).cloned())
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
                let page_state = get_pdf_page_load_state(&el.id, cur).or_else(|| {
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
                        if let Some(cb) = on_need_pdf_page {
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

/// Builds a stable, spike-free variable-width stroke outline in element-local
/// coordinates with bisector tangents, guarded normal transitions, inner-corner
/// foldover clamping, and arc-length start/end tapering.
fn build_pressure_ribbon_local(
    pts: &[(f64, f64, f64)],
    base_w: f64,
) -> (Vec<(f64, f64)>, Vec<(f64, f64)>, (f64, f64), (f64, f64)) {
    let n = pts.len();
    let mut cum_len = Vec::with_capacity(n);
    cum_len.push(0.0_f64);
    for i in 1..n {
        let d = (pts[i].0 - pts[i - 1].0).hypot(pts[i].1 - pts[i - 1].1);
        cum_len.push(cum_len[i - 1] + d);
    }
    let total_len = *cum_len.last().unwrap_or(&0.0);
    let taper_dist = (base_w * 2.8).clamp(5.0, 22.0).min(total_len * 0.32);

    let mut left_pts = Vec::with_capacity(n);
    let mut right_pts = Vec::with_capacity(n);
    let mut prev_tx = 1.0_f64;
    let mut prev_ty = 0.0_f64;
    let mut prev_nx = 0.0_f64;
    let mut prev_ny = 1.0_f64;
    let mut prev_r = base_w * 0.42;
    let mut start_tan = (1.0_f64, 0.0_f64);
    let mut end_tan = (1.0_f64, 0.0_f64);

    for i in 0..n {
        let px = pts[i].0;
        let py = pts[i].1;

        let seg_in = if i > 0 {
            let dx = px - pts[i - 1].0;
            let dy = py - pts[i - 1].1;
            let d = dx.hypot(dy);
            if d > 1e-3 { Some((dx / d, dy / d, d)) } else { None }
        } else {
            None
        };
        let seg_out = if i + 1 < n {
            let dx = pts[i + 1].0 - px;
            let dy = pts[i + 1].1 - py;
            let d = dx.hypot(dy);
            if d > 1e-3 { Some((dx / d, dy / d, d)) } else { None }
        } else {
            None
        };

        let (raw_tx, raw_ty, turn_cos, seg_min) = match (seg_in, seg_out) {
            (Some(in_v), Some(out_v)) => {
                let cos_a = in_v.0 * out_v.0 + in_v.1 * out_v.1;
                let bx = in_v.0 + out_v.0;
                let by = in_v.1 + out_v.1;
                let blen = bx.hypot(by);
                if blen > 1e-3 {
                    (bx / blen, by / blen, cos_a, in_v.2.min(out_v.2))
                } else {
                    (prev_tx, prev_ty, cos_a, in_v.2.min(out_v.2))
                }
            }
            (Some(in_v), None) => (in_v.0, in_v.1, 1.0, in_v.2),
            (None, Some(out_v)) => (out_v.0, out_v.1, 1.0, out_v.2),
            (None, None) => (prev_tx, prev_ty, 1.0, 0.0),
        };

        if i == 0 {
            start_tan = (raw_tx, raw_ty);
        }
        if i == n - 1 {
            end_tan = (raw_tx, raw_ty);
        }

        let mut cur_nx = -raw_ty;
        let mut cur_ny = raw_tx;
        if i > 0 {
            let dot = prev_nx * cur_nx + prev_ny * cur_ny;
            if dot < -0.15 {
                // Sharp hairpin reversal: keep coherent normal side instead of twisting or cancelling to zero
                let blend_x = prev_nx * 0.72 + cur_nx * 0.28;
                let blend_y = prev_ny * 0.72 + cur_ny * 0.28;
                let blen = blend_x.hypot(blend_y);
                if blen > 1e-3 {
                    cur_nx = blend_x / blen;
                    cur_ny = blend_y / blen;
                } else {
                    cur_nx = prev_nx;
                    cur_ny = prev_ny;
                }
            } else {
                let bx = prev_nx * 0.40 + cur_nx * 0.60;
                let by = prev_ny * 0.40 + cur_ny * 0.60;
                let blen = bx.hypot(by);
                if blen > 1e-4 {
                    cur_nx = bx / blen;
                    cur_ny = by / blen;
                }
            }
        }
        prev_tx = -cur_ny;
        prev_ty = cur_nx;
        prev_nx = cur_nx;
        prev_ny = cur_ny;

        let p = pts[i].2.clamp(0.15, 1.0);
        let s_taper = if taper_dist > 1e-3 && cum_len[i] < taper_dist {
            let t = (cum_len[i] / taper_dist).clamp(0.0, 1.0);
            0.45 + 0.55 * (t * (2.0 - t))
        } else {
            1.0
        };
        let dist_end = (total_len - cum_len[i]).max(0.0);
        let e_taper = if taper_dist > 1e-3 && dist_end < taper_dist {
            let t = (dist_end / taper_dist).clamp(0.0, 1.0);
            0.45 + 0.55 * (t * (2.0 - t))
        } else {
            1.0
        };
        let taper = s_taper.min(e_taper);

        let pressure_scale = 0.65 + p * 0.70;
        let mut target_r = (base_w * 0.5 * pressure_scale * taper).max(0.45);
        // Guard against tight inner-curve foldover spikes when segment length is smaller than width
        if i > 0 && i + 1 < n && turn_cos < 0.35 && seg_min > 0.0 {
            let k = ((1.0 + turn_cos.max(-0.8)) * 0.65 + 0.35).clamp(0.3, 1.0);
            let tight_cap = (seg_min * (0.65 + k * 0.35)).max(base_w * 0.22).max(0.45);
            target_r = target_r.min(tight_cap);
        }
        let r = if i == 0 {
            target_r
        } else {
            prev_r * 0.65 + target_r * 0.35
        };
        prev_r = r;

        let mut lx = px + cur_nx * r;
        let mut ly = py + cur_ny * r;
        let mut rx = px - cur_nx * r;
        let mut ry = py - cur_ny * r;

        if i > 0 {
            if let Some(&(plx, ply)) = left_pts.last() {
                let d_l = (lx - plx) * raw_tx + (ly - ply) * raw_ty;
                if d_l < -r * 0.10 {
                    let fix = -r * 0.10 - d_l;
                    lx += raw_tx * fix * 0.85;
                    ly += raw_ty * fix * 0.85;
                }
            }
            if let Some(&(prx, pry)) = right_pts.last() {
                let d_r = (rx - prx) * raw_tx + (ry - pry) * raw_ty;
                if d_r < -r * 0.10 {
                    let fix = -r * 0.10 - d_r;
                    rx += raw_tx * fix * 0.85;
                    ry += raw_ty * fix * 0.85;
                }
            }
        }

        left_pts.push((lx, ly));
        right_pts.push((rx, ry));
    }

    let start_r = ((left_pts[0].0 - right_pts[0].0).hypot(left_pts[0].1 - right_pts[0].1) * 0.5).max(0.45);
    let end_r = ((left_pts[n - 1].0 - right_pts[n - 1].0)
        .hypot(left_pts[n - 1].1 - right_pts[n - 1].1)
        * 0.5)
        .max(0.45);
    let start_cap = (
        pts[0].0 - start_tan.0 * start_r * 1.15,
        pts[0].1 - start_tan.1 * start_r * 1.15,
    );
    let end_cap = (
        pts[n - 1].0 + end_tan.0 * end_r * 1.15,
        pts[n - 1].1 + end_tan.1 * end_r * 1.15,
    );
    (left_pts, right_pts, start_cap, end_cap)
}

fn build_pressure_ribbon(
    el: &WhiteboardElement,
    pts: &[(f64, f64, f64)],
    base_w: f64,
) -> (Vec<(f64, f64)>, Vec<(f64, f64)>, (f64, f64), (f64, f64)) {
    let (mut left, mut right, mut start_cap, mut end_cap) = build_pressure_ribbon_local(pts, base_w);
    for p in &mut left {
        p.0 += el.x;
        p.1 += el.y;
    }
    for p in &mut right {
        p.0 += el.x;
        p.1 += el.y;
    }
    start_cap.0 += el.x;
    start_cap.1 += el.y;
    end_cap.0 += el.x;
    end_cap.1 += el.y;
    (left, right, start_cap, end_cap)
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
    let smooth = smooth_freehand_points(points, pressures);
    let n = smooth.len();
    if n == 0 {
        return String::new();
    }
    let base_w = el.style.stroke_width.max(1.0);
    if n == 1 {
        let cx = el.x + smooth[0].0;
        let cy = el.y + smooth[0].1;
        let r = base_w * 0.5;
        return format!(
            "<circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\" fill=\"{stroke}\" opacity=\"{opacity:.2}\"{rot}/>\n"
        );
    }

    if !el.style.simulate_pressure
        || !matches!(el.style.stroke_style, StrokeStyle::Solid)
        || n < 3
        || !has_pressure_variation(pressures)
    {
        let mut d = format!("M{:.2} {:.2}", el.x + smooth[0].0, el.y + smooth[0].1);
        if n == 2 {
            d.push_str(&format!(" L{:.2} {:.2}", el.x + smooth[1].0, el.y + smooth[1].1));
        } else {
            d.push_str(&format!(
                " L{:.2} {:.2}",
                el.x + (smooth[0].0 + smooth[1].0) * 0.5,
                el.y + (smooth[0].1 + smooth[1].1) * 0.5
            ));
            for i in 1..n - 1 {
                let cx_p = el.x + smooth[i].0;
                let cy_p = el.y + smooth[i].1;
                let nx = el.x + (smooth[i].0 + smooth[i + 1].0) * 0.5;
                let ny = el.y + (smooth[i].1 + smooth[i + 1].1) * 0.5;
                d.push_str(&format!(" Q{cx_p:.2} {cy_p:.2} {nx:.2} {ny:.2}"));
            }
            let last = smooth[n - 1];
            d.push_str(&format!(" L{:.2} {:.2}", el.x + last.0, el.y + last.1));
        }
        return format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{base_w:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
        );
    }

    let (left_pts, right_pts, start_cap, end_cap) = build_pressure_ribbon(el, &smooth, base_w);
    let mut d = format!("M{:.2} {:.2}", left_pts[0].0, left_pts[0].1);
    for i in 1..left_pts.len() - 1 {
        let mx = (left_pts[i].0 + left_pts[i + 1].0) * 0.5;
        let my = (left_pts[i].1 + left_pts[i + 1].1) * 0.5;
        d.push_str(&format!(" Q{:.2} {:.2} {mx:.2} {my:.2}", left_pts[i].0, left_pts[i].1));
    }
    let l_last = left_pts[left_pts.len() - 1];
    let r_last = right_pts[right_pts.len() - 1];
    d.push_str(&format!(
        " L{:.2} {:.2} Q{:.2} {:.2} {:.2} {:.2}",
        l_last.0, l_last.1, end_cap.0, end_cap.1, r_last.0, r_last.1
    ));
    for i in (1..right_pts.len() - 1).rev() {
        let mx = (right_pts[i].0 + right_pts[i - 1].0) * 0.5;
        let my = (right_pts[i].1 + right_pts[i - 1].1) * 0.5;
        d.push_str(&format!(" Q{:.2} {:.2} {mx:.2} {my:.2}", right_pts[i].0, right_pts[i].1));
    }
    let r_first = right_pts[0];
    d.push_str(&format!(
        " L{:.2} {:.2} Q{:.2} {:.2} {:.2} {:.2} Z",
        r_first.0, r_first.1, start_cap.0, start_cap.1, left_pts[0].0, left_pts[0].1
    ));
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

fn draw_centerline_quadratic(
    ctx: &CanvasRenderingContext2d,
    ox: f64,
    oy: f64,
    points: &[(f64, f64, f64)],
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
    ctx.begin_path();
    ctx.move_to(ox + points[0].0, oy + points[0].1);
    if n == 2 {
        ctx.line_to(ox + points[1].0, oy + points[1].1);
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

fn draw_ribbon_path(
    ctx: &CanvasRenderingContext2d,
    ox: f64,
    oy: f64,
    left_pts: &[(f64, f64)],
    right_pts: &[(f64, f64)],
    start_cap: (f64, f64),
    end_cap: (f64, f64),
    stroke_color: &str,
) {
    let zoom = CURRENT_RENDER_ZOOM.with(|c| c.get());
    let lod_min_dist_sq = if zoom < 0.75 && left_pts.len() > 24 {
        let step = 1.25 / zoom.max(0.08);
        step * step
    } else {
        0.0
    };
    ctx.begin_path();
    ctx.move_to(ox + left_pts[0].0, oy + left_pts[0].1);
    if lod_min_dist_sq > 0.0 {
        let mut prev = left_pts[0];
        for i in 1..left_pts.len() - 1 {
            let p = left_pts[i];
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
    } else {
        for i in 1..left_pts.len() - 1 {
            let mx = ox + (left_pts[i].0 + left_pts[i + 1].0) * 0.5;
            let my = oy + (left_pts[i].1 + left_pts[i + 1].1) * 0.5;
            ctx.quadratic_curve_to(ox + left_pts[i].0, oy + left_pts[i].1, mx, my);
        }
    }
    let l_last = left_pts[left_pts.len() - 1];
    ctx.line_to(ox + l_last.0, oy + l_last.1);

    let r_last = right_pts[right_pts.len() - 1];
    ctx.quadratic_curve_to(ox + end_cap.0, oy + end_cap.1, ox + r_last.0, oy + r_last.1);

    if lod_min_dist_sq > 0.0 {
        let mut prev = r_last;
        for i in (1..right_pts.len() - 1).rev() {
            let p = right_pts[i];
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
    } else {
        for i in (1..right_pts.len() - 1).rev() {
            let mx = ox + (right_pts[i].0 + right_pts[i - 1].0) * 0.5;
            let my = oy + (right_pts[i].1 + right_pts[i - 1].1) * 0.5;
            ctx.quadratic_curve_to(ox + right_pts[i].0, oy + right_pts[i].1, mx, my);
        }
    }
    let r_first = right_pts[0];
    ctx.line_to(ox + r_first.0, oy + r_first.1);
    ctx.quadratic_curve_to(
        ox + start_cap.0,
        oy + start_cap.1,
        ox + left_pts[0].0,
        oy + left_pts[0].1,
    );
    ctx.close_path();

    ctx.set_fill_style_str(stroke_color);
    ctx.fill();
}

fn draw_smooth_freehand_live(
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
    let smooth = smooth_freehand_points(points, pressures);
    if !el.style.simulate_pressure
        || !matches!(el.style.stroke_style, StrokeStyle::Solid)
        || smooth.len() < 3
        || !has_pressure_variation(pressures)
    {
        draw_centerline_quadratic(ctx, el.x, el.y, &smooth, base_w, stroke_color);
        return;
    }
    let (left_pts, right_pts, start_cap, end_cap) = build_pressure_ribbon_local(&smooth, base_w);
    draw_ribbon_path(
        ctx,
        el.x,
        el.y,
        &left_pts,
        &right_pts,
        start_cap,
        end_cap,
        stroke_color,
    );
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

    let use_ribbon = el.style.simulate_pressure
        && matches!(el.style.stroke_style, StrokeStyle::Solid)
        && n >= 3;
    let base_w_x100 = (base_w * 100.0).round() as u32;
    let key = freehand_cache_hash(
        &el.id,
        el.updated_at,
        points,
        pressures,
        base_w_x100,
        use_ribbon,
    );
    let rendered_from_cache = FREEHAND_OUTLINE_CACHE.with(|cache| {
        let map = cache.borrow();
        if let Some(entry) = map.get(&key) {
            if entry.id == el.id
                && entry.updated_at == el.updated_at
                && entry.point_len == n
                && entry.base_w_x100 == base_w_x100
                && entry.simulate_pressure == use_ribbon
            {
                match &entry.outline {
                    CachedFreehandOutline::Centerline { pts } => {
                        draw_centerline_xy(ctx, el.x, el.y, pts, base_w, stroke_color);
                    }
                    CachedFreehandOutline::Ribbon {
                        left,
                        right,
                        start_cap,
                        end_cap,
                    } => {
                        draw_ribbon_path(
                            ctx,
                            el.x,
                            el.y,
                            left,
                            right,
                            *start_cap,
                            *end_cap,
                            stroke_color,
                        );
                    }
                }
                return true;
            }
        }
        false
    });
    if rendered_from_cache {
        return;
    }

    let smooth = smooth_freehand_points(points, pressures);
    if !use_ribbon || smooth.len() < 3 || !has_pressure_variation(pressures) {
        let pts: Vec<(f64, f64)> = smooth.iter().map(|&(x, y, _)| (x, y)).collect();
        draw_centerline_xy(ctx, el.x, el.y, &pts, base_w, stroke_color);
        FREEHAND_OUTLINE_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.len() >= MAX_FREEHAND_CACHE {
                map.clear();
            }
            map.insert(
                key,
                FreehandCacheEntry {
                    id: el.id.clone(),
                    updated_at: el.updated_at,
                    point_len: n,
                    base_w_x100,
                    simulate_pressure: use_ribbon,
                    outline: CachedFreehandOutline::Centerline { pts },
                },
            );
        });
        return;
    }

    let (left_pts, right_pts, start_cap, end_cap) = build_pressure_ribbon_local(&smooth, base_w);
    draw_ribbon_path(
        ctx,
        el.x,
        el.y,
        &left_pts,
        &right_pts,
        start_cap,
        end_cap,
        stroke_color,
    );
    FREEHAND_OUTLINE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_FREEHAND_CACHE {
            map.clear();
        }
        map.insert(
            key,
            FreehandCacheEntry {
                id: el.id.clone(),
                updated_at: el.updated_at,
                point_len: n,
                base_w_x100,
                simulate_pressure: use_ribbon,
                outline: CachedFreehandOutline::Ribbon {
                    left: left_pts,
                    right: right_pts,
                    start_cap,
                    end_cap,
                },
            },
        );
    });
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

