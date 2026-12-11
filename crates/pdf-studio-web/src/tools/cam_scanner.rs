//! 100% Pure-Rust Leptos 0.7 CSR WASM port of `CamScanner.tsx`, `CompressDialog.tsx`,
//! `CropMagnifier.tsx`, `ScannerProgressBubble.tsx`, `useProcessedThumbs.ts`, and `usePointerSort.ts`.
//!
//! Powered directly by `pdf-studio-cv` (`detect_scanner_crop_rgba`, `warp_quad_rgba`,
//! `enhance_rgba_pixels`, `apply_erase_strokes_rgba`), `pdf-studio-orient`, and
//! `pdf-studio-export` (`build_pdf_from_pages`, `build_docx_with_images_bytes`, `ZipBuilder`).

use crate::components::modal::Modal;
use crate::components::toast::use_toast;
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::{
    cleanup_pdf_document, close_pdf_document, detect_rgba_orientation_smart, download_bytes,
    encode_data_url, open_raster_pdf_document, open_raster_pdf_file_document,
    preload_orient_model, render_pdf_page_for_import, try_neural_orientation,
};
use crate::storage::{next_uid, now_ms};
use crate::supabase::{record_and_sync_activity, use_auth};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, RgbaImage};
use leptos::html;
use leptos::prelude::*;
use pdf_studio_core::archive_import::list_zip_raw_entries;
use pdf_studio_core::types::{
    ActivityEntry, ActivityStatus, AppMode, ExtractionSettings, ScanMargin, ScanPageSize,
    ScanQualityPreset, ToolMode,
};
use pdf_studio_cv::edge_detector::{detect_camera_crop_rgba, detect_scanner_crop_rgba};
use pdf_studio_cv::eraser::{apply_erase_strokes_rgba, EraseMode, ErasePoint, ScanEraseStroke};
use pdf_studio_cv::filters::{enhance_rgba_pixels, ScanAdjustments, ScanFilterId};
use pdf_studio_cv::warp::{is_sane_quad, warp_quad_rgba, Pt2, ScanQuad};
use pdf_studio_export::pdf_writer::{IncrementalPdfWriter, PdfImagePage};
use pdf_studio_export::zip_writer::StoredZipWriter;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::Clamped;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanExportFormat {
    Pdf,
    Jpg,
    Png,
}

impl ScanExportFormat {
    fn ext(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Jpg => "jpg",
            Self::Png => "png",
        }
    }

    fn upper_label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Jpg => "JPG",
            Self::Png => "PNG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScannerScreen {
    Landing,
    Camera,
    Arranging,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuadCorner {
    Tl,
    Tr,
    Br,
    Bl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuadEdge {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveCropHandle {
    Corner(QuadCorner),
    Edge(QuadEdge),
}

#[derive(Debug, Clone)]
enum CropDragState {
    Corner(QuadCorner),
    Edge {
        edge: QuadEdge,
        normal_x: f32,
        normal_y: f32,
        start_x: f32,
        start_y: f32,
        rect_w: f32,
        rect_h: f32,
        a_start: Pt2,
        b_start: Pt2,
    },
}

#[derive(Debug, Clone, Copy)]
struct SnapLock {
    a: Pt2,
    b: Option<Pt2>,
}

#[derive(Debug, Clone, Copy)]
struct PinchGesture {
    base_cx: f32,
    base_cy: f32,
    dist0: f32,
    m0x: f32,
    m0y: f32,
    t0x: f32,
    t0y: f32,
    z0: f32,
}

#[derive(Debug, Clone, Copy)]
struct PanDragGesture {
    start_x: f32,
    start_y: f32,
    t0x: f32,
    t0y: f32,
}

#[derive(Debug, Clone)]
struct SortGhost {
    x: f32,
    y: f32,
    src: String,
    width: f32,
    height: f32,
}

#[derive(Debug, Clone)]
struct PointerSortSession {
    index: usize,
    pointer_id: i32,
    is_mouse: bool,
    start_x: f32,
    start_y: f32,
    pending_x: f32,
    pending_y: f32,
    active: bool,
    over: usize,
    src: String,
    width: f32,
    height: f32,
    hold_timer: Option<i32>,
    raf_id: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressionSettings {
    pub quality: u8,     // 10..100
    pub scale: f32,      // 0.01..1.0
    pub max_edge: u32,   // 0 = uncapped
    pub level: u8,       // 0..100
    pub target_bytes: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
struct ProgressBubbleState {
    kind_import: bool,
    format_label: String,
    message: String,
    percent: u8,
    done: bool,
}

thread_local! {
    /// Non-reactive store for full-resolution page JPEG bytes so reactive Leptos signals
    /// only hold lightweight page metadata and IDs (never cloning or diffing image buffers).
    static PAGE_JPEG_STORE: RefCell<HashMap<String, Arc<[u8]>>> = RefCell::new(HashMap::new());
}

fn store_page_jpeg(id: &str, bytes: Arc<[u8]>) -> usize {
    let len = bytes.len();
    PAGE_JPEG_STORE.with(|store| {
        store.borrow_mut().insert(id.to_string(), bytes);
    });
    len
}

fn get_page_jpeg(id: &str) -> Arc<[u8]> {
    PAGE_JPEG_STORE.with(|store| {
        store
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or_else(|| Arc::from(&[][..]))
    })
}

fn remove_page_jpeg(id: &str) {
    PAGE_JPEG_STORE.with(|store| {
        store.borrow_mut().remove(id);
    });
}

fn create_jpeg_object_url(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&arr.buffer());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("image/jpeg");
    if let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) {
        if let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) {
            return url;
        }
    }
    encode_data_url("image/jpeg", bytes)
}

fn revoke_object_url_if_blob(url: &str) {
    if url.starts_with("blob:") {
        let _ = web_sys::Url::revoke_object_url(url);
    }
}

#[derive(Debug, Clone)]
struct ScanPageItem {
    id: String,
    name: String,
    jpeg_byte_len: usize,
    width: u32,
    height: u32,
    thumb_url: String,
    rotation: u16, // 0 | 90 | 180 | 270
    camera_capture: bool,
    quad: Option<ScanQuad>,
    auto_detected_quad: Option<ScanQuad>,
    crop_revision: u32,
    filter: ScanFilterId,
    adj: ScanAdjustments,
    eraser: Vec<ScanEraseStroke>,
}

impl ScanPageItem {
    fn jpeg_bytes(&self) -> Arc<[u8]> {
        get_page_jpeg(&self.id)
    }
}

const MAX_HISTORY_STEPS: usize = 40;

#[derive(Debug, Clone)]
struct ScannerHistorySnapshot {
    pages: Vec<ScanPageItem>,
    active_id: Option<String>,
}

fn is_editable_keyboard_target(ev: &web_sys::KeyboardEvent) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| {
            el.closest(
                "input, textarea, select, [contenteditable=''], [contenteditable='true'], [contenteditable='plaintext-only']",
            )
            .ok()
            .flatten()
        })
        .is_some()
}

fn gc_unreferenced_snapshot_assets(
    discarded: &[ScannerHistorySnapshot],
    live_pages: &[ScanPageItem],
    undo: &[ScannerHistorySnapshot],
    redo: &[ScannerHistorySnapshot],
) {
    if discarded.is_empty() {
        return;
    }
    let mut live_ids = std::collections::HashSet::<&str>::new();
    let mut live_urls = std::collections::HashSet::<&str>::new();
    for p in live_pages {
        live_ids.insert(p.id.as_str());
        if !p.thumb_url.is_empty() {
            live_urls.insert(p.thumb_url.as_str());
        }
    }
    for snap in undo.iter().chain(redo.iter()) {
        for p in &snap.pages {
            live_ids.insert(p.id.as_str());
            if !p.thumb_url.is_empty() {
                live_urls.insert(p.thumb_url.as_str());
            }
        }
    }
    let mut cleaned_ids = std::collections::HashSet::<String>::new();
    let mut cleaned_urls = std::collections::HashSet::<String>::new();
    for snap in discarded {
        for p in &snap.pages {
            if !live_ids.contains(p.id.as_str()) && cleaned_ids.insert(p.id.clone()) {
                remove_page_jpeg(&p.id);
            }
            if !p.thumb_url.is_empty()
                && !live_urls.contains(p.thumb_url.as_str())
                && cleaned_urls.insert(p.thumb_url.clone())
            {
                revoke_object_url_if_blob(&p.thumb_url);
            }
        }
    }
}

#[derive(PartialEq)]
struct ScanExportKey {
    pages_revision: u64,
    format: ScanExportFormat,
    compression: Option<CompressionSettings>,
    jpeg_quality: u8,
    jpeg_passthrough: bool,
    page_size: ScanPageSize,
    margin_points_bits: u32,
    stem: String,
}

type ScanExportOutput = (Vec<u8>, &'static str, String);
const MAX_CACHED_EXPORT_BYTES: usize = 24 * 1024 * 1024;

#[cfg(test)]
mod export_cache_tests {
    use super::{CompressionSettings, ScanExportFormat, ScanExportKey, ScanPageSize};

    #[test]
    fn repeat_export_cache_requires_matching_pages_format_and_settings() {
        let key = || ScanExportKey {
            pages_revision: 1,
            format: ScanExportFormat::Pdf,
            compression: Some(CompressionSettings {
                quality: 92,
                scale: 1.0,
                max_edge: 0,
                level: 0,
                target_bytes: None,
            }),
            jpeg_quality: 92,
            jpeg_passthrough: false,
            page_size: ScanPageSize::Fit,
            margin_points_bits: 0.0_f32.to_bits(),
            stem: "scan".into(),
        };
        let cached = key();
        assert!(cached == key(), "unchanged exports should hit the cache");

        for (change, next) in [
            ("page edit or reorder", ScanExportKey { pages_revision: 2, ..key() }),
            ("JPG format", ScanExportKey { format: ScanExportFormat::Jpg, ..key() }),
            ("PNG format", ScanExportKey { format: ScanExportFormat::Png, ..key() }),
            ("compression scale", ScanExportKey {
                compression: key().compression.map(|c| CompressionSettings { scale: 0.5, ..c }),
                ..key()
            }),
            ("JPEG quality", ScanExportKey { jpeg_quality: 80, ..key() }),
            ("JPEG passthrough", ScanExportKey { jpeg_passthrough: true, ..key() }),
            ("PDF page size", ScanExportKey { page_size: ScanPageSize::A4, ..key() }),
            ("PDF margin", ScanExportKey { margin_points_bits: 12.0_f32.to_bits(), ..key() }),
            ("filename", ScanExportKey { stem: "renamed".into(), ..key() }),
        ] {
            assert!(cached != next, "changing {change} must miss the cache");
        }
    }
}

#[derive(Debug, Clone)]
struct DecodedSourceEntry {
    key: String,
    rgba: Arc<[u8]>,
    width: u32,
    height: u32,
}

const FULL_IMAGE_QUAD: ScanQuad = ScanQuad {
    tl: Pt2 { x: 0.0, y: 0.0 },
    tr: Pt2 { x: 1.0, y: 0.0 },
    br: Pt2 { x: 1.0, y: 1.0 },
    bl: Pt2 { x: 0.0, y: 1.0 },
};

/// Exact 1:1 `SCAN_FILTERS` presets from `scannerFilters.ts`.
const FILTER_META: [(ScanFilterId, &str, &str); 4] = [
    (ScanFilterId::Original, "Original", "Untouched capture"),
    (
        ScanFilterId::Superscan,
        "SuperScan",
        "True colors & natural clarity",
    ),
    (
        ScanFilterId::Magic,
        "Magic",
        "Shadow-free white paper & vivid text",
    ),
    (
        ScanFilterId::Gray,
        "Grayscale",
        "Clean black-and-white tones",
    ),
];

fn filter_label(f: ScanFilterId) -> &'static str {
    match f {
        ScanFilterId::Original => "Original",
        ScanFilterId::Superscan => "SuperScan",
        ScanFilterId::Magic => "Magic",
        ScanFilterId::Gray => "Grayscale",
    }
}

fn filter_hint(f: ScanFilterId) -> &'static str {
    for (id, _, hint) in FILTER_META {
        if id == f {
            return hint;
        }
    }
    ""
}

/// 1:1 port of `safeFileName` (`CamScanner.tsx` lines 283–295): preserves spaces and punctuation,
/// replacing only OS-forbidden filename characters with visually matching full-width glyphs.
fn safe_file_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_control() {
            continue;
        }
        match c {
            '/' => out.push('／'),
            '\\' => out.push('＼'),
            ':' => out.push('：'),
            '*' => out.push('＊'),
            '?' => out.push('？'),
            '<' => out.push('＜'),
            '>' => out.push('＞'),
            '|' => out.push('｜'),
            '"' => out.push('＂'),
            _ => out.push(c),
        }
    }
    let trimmed = out.trim();
    let stripped = if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".pdf")
    {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    let clean = stripped.trim().trim_matches('.');
    if clean.is_empty() {
        "scan".to_string()
    } else {
        clean.to_string()
    }
}

fn quad_key(q: Option<ScanQuad>) -> String {
    match q {
        Some(q) => format!(
            "{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4}",
            q.tl.x, q.tl.y, q.tr.x, q.tr.y, q.br.x, q.br.y, q.bl.x, q.bl.y
        ),
        None => "none".to_string(),
    }
}

fn eraser_strokes_sig(strokes: &[ScanEraseStroke]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = (h ^ (strokes.len() as u64)).wrapping_mul(0x0100_0000_01b3);
    for s in strokes {
        let m = match s.mode.unwrap_or(EraseMode::Erase) {
            EraseMode::Erase => 1u64,
            EraseMode::Restore => 2u64,
        };
        h = (h ^ m).wrapping_mul(0x0100_0000_01b3);
        h = (h ^ (s.pts.len() as u64)).wrapping_mul(0x0100_0000_01b3);
        if let Some(last) = s.pts.last() {
            h = (h ^ (last.x.to_bits() as u64)).wrapping_mul(0x0100_0000_01b3);
            h = (h ^ (last.y.to_bits() as u64)).wrapping_mul(0x0100_0000_01b3);
            h = (h ^ (last.r.to_bits() as u64)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

fn page_render_sig(p: &ScanPageItem) -> String {
    format!(
        "{}|{}|{}|{}|{:?}|{:.1},{:.1},{:.1},{:.1}|{:016x}",
        p.id,
        p.jpeg_byte_len,
        p.rotation,
        quad_key(p.quad),
        p.filter,
        p.adj.brightness,
        p.adj.contrast,
        p.adj.sharpen,
        p.adj.saturation,
        eraser_strokes_sig(&p.eraser),
    )
}

fn corner_get(q: &ScanQuad, c: QuadCorner) -> Pt2 {
    match c {
        QuadCorner::Tl => q.tl,
        QuadCorner::Tr => q.tr,
        QuadCorner::Br => q.br,
        QuadCorner::Bl => q.bl,
    }
}

fn corner_set(q: &mut ScanQuad, c: QuadCorner, pt: Pt2) {
    match c {
        QuadCorner::Tl => q.tl = pt,
        QuadCorner::Tr => q.tr = pt,
        QuadCorner::Br => q.br = pt,
        QuadCorner::Bl => q.bl = pt,
    }
}

fn edge_corners(edge: QuadEdge) -> (QuadCorner, QuadCorner) {
    match edge {
        QuadEdge::Top => (QuadCorner::Tl, QuadCorner::Tr),
        QuadEdge::Right => (QuadCorner::Tr, QuadCorner::Br),
        QuadEdge::Bottom => (QuadCorner::Br, QuadCorner::Bl),
        QuadEdge::Left => (QuadCorner::Bl, QuadCorner::Tl),
    }
}

fn same_quad(a: &ScanQuad, b: &ScanQuad) -> bool {
    (a.tl.x - b.tl.x).abs() < 1e-4
        && (a.tl.y - b.tl.y).abs() < 1e-4
        && (a.tr.x - b.tr.x).abs() < 1e-4
        && (a.tr.y - b.tr.y).abs() < 1e-4
        && (a.br.x - b.br.x).abs() < 1e-4
        && (a.br.y - b.br.y).abs() < 1e-4
        && (a.bl.x - b.bl.x).abs() < 1e-4
        && (a.bl.y - b.bl.y).abs() < 1e-4
}

fn rotate_quad(quad: &ScanQuad, cw_steps: i32) -> ScanQuad {
    let steps = cw_steps.rem_euclid(4);
    if steps == 0 {
        return *quad;
    }
    if steps == 2 {
        return ScanQuad {
            tl: Pt2 {
                x: 1.0 - quad.br.x,
                y: 1.0 - quad.br.y,
            },
            tr: Pt2 {
                x: 1.0 - quad.bl.x,
                y: 1.0 - quad.bl.y,
            },
            br: Pt2 {
                x: 1.0 - quad.tl.x,
                y: 1.0 - quad.tl.y,
            },
            bl: Pt2 {
                x: 1.0 - quad.tr.x,
                y: 1.0 - quad.tr.y,
            },
        };
    }
    let map = |p: Pt2| -> Pt2 {
        if steps == 1 {
            Pt2 {
                x: 1.0 - p.y,
                y: p.x,
            }
        } else {
            Pt2 {
                x: p.y,
                y: 1.0 - p.x,
            }
        }
    };
    let tl = map(quad.tl);
    let tr = map(quad.tr);
    let br = map(quad.br);
    let bl = map(quad.bl);
    if steps == 1 {
        ScanQuad {
            tl: bl,
            tr: tl,
            br: tr,
            bl: br,
        }
    } else {
        ScanQuad {
            tl: tr,
            tr: br,
            br: bl,
            bl: tl,
        }
    }
}

fn rotate_erase_strokes(strokes: &[ScanEraseStroke], cw_steps: i32) -> Vec<ScanEraseStroke> {
    let steps = cw_steps.rem_euclid(4);
    if steps == 0 {
        return strokes.to_vec();
    }
    strokes
        .iter()
        .map(|s| ScanEraseStroke {
            mode: s.mode,
            feather: s.feather,
            pts: s
                .pts
                .iter()
                .map(|p| {
                    let (nx, ny) = match steps {
                        1 => (1.0 - p.y, p.x),
                        2 => (1.0 - p.x, 1.0 - p.y),
                        _ => (p.y, 1.0 - p.x),
                    };
                    ErasePoint {
                        x: nx,
                        y: ny,
                        r: p.r,
                        feather: p.feather,
                    }
                })
                .collect(),
        })
        .collect()
}

/// 1:1 port of `settingsForLevel` (`CompressDialog.tsx` lines 31–36).
fn settings_for_level(level: u8, base_quality: u8, is_png: bool) -> CompressionSettings {
    let l = level.min(100);
    if is_png {
        return CompressionSettings {
            quality: 100,
            scale: 1.0 - (0.5 * (l as f32)) / 100.0,
            max_edge: 0,
            level: l,
            target_bytes: None,
        };
    }
    let min_q = 76.0f32;
    let bq = (base_quality.clamp(40, 100)) as f32;
    let q = (bq - ((bq - min_q).max(0.0) * (l as f32)) / 100.0)
        .round()
        .clamp(40.0, 100.0) as u8;
    let max_edge = if l <= 30 {
        0
    } else {
        (3600.0 - (((l - 30) as f32) / 70.0) * 2000.0)
            .round()
            .max(900.0) as u32
    };
    CompressionSettings {
        quality: q,
        scale: 1.0,
        max_edge,
        level: l,
        target_bytes: None,
    }
}

/// 1:1 port of `targetCompressionSettings` (`scannerCompression.ts` lines 5–13).
fn target_compression_settings(level: u8, base_quality: u8, is_png: bool) -> CompressionSettings {
    let strength = (level.min(100) as f32) / 100.0;
    let q = if is_png {
        100
    } else {
        (((base_quality as f32) * (1.0 - 0.88 * strength))
            .round()
            .clamp(10.0, 100.0)) as u8
    };
    let scale = 10.0f32.powf(-2.0 * strength).clamp(0.01, 1.0);
    CompressionSettings {
        quality: q,
        scale,
        max_edge: 0,
        level: level.min(100),
        target_bytes: None,
    }
}

fn effective_scale(comp: &CompressionSettings, long_edge: u32) -> f32 {
    let cap_scale = if comp.max_edge > 0 && long_edge > comp.max_edge {
        (comp.max_edge as f32) / (long_edge as f32)
    } else {
        1.0
    };
    comp.scale.min(cap_scale).clamp(0.02, 1.0)
}

/// Progressive halving downscale (`resizeSmooth` in `CompressDialog.tsx` lines 45–71) so
/// large scale reductions stay sharp without single-step aliasing.
fn resize_rgba_smooth(rgba: &[u8], w: u32, h: u32, scale: f32) -> (Vec<u8>, u32, u32) {
    resize_owned_rgba_smooth(rgba.to_vec(), w, h, scale)
}

fn resize_owned_rgba_smooth(rgba: Vec<u8>, w: u32, h: u32, scale: f32) -> (Vec<u8>, u32, u32) {
    let expected_len = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4));
    if scale >= 0.999 || w == 0 || h == 0 || expected_len != Some(rgba.len()) {
        return (rgba, w, h);
    }
    let base_img = RgbaImage::from_raw(w, h, rgba).expect("validated RGBA length");
    let target_w = ((w as f32) * scale).round().max(1.0) as u32;
    let target_h = ((h as f32) * scale).round().max(1.0) as u32;
    let mut cur = DynamicImage::ImageRgba8(base_img);
    while cur.width() / 2 > target_w && cur.height() / 2 > target_h {
        let hw = (cur.width() + 1) / 2;
        let hh = (cur.height() + 1) / 2;
        cur = cur.resize_exact(hw, hh, FilterType::Triangle);
    }
    let out = cur
        .resize_exact(target_w, target_h, FilterType::Lanczos3)
        .into_rgba8();
    let (ow, oh) = out.dimensions();
    (out.into_raw(), ow, oh)
}

fn format_bytes_human(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", (bytes as f64) / (1024.0 * 1024.0))
    } else {
        format!("{} KB", ((bytes as f64) / 1024.0).round().max(1.0) as usize)
    }
}

fn trigger_haptic(ms: u32) {
    if let Some(win) = web_sys::window() {
        let nav = win.navigator();
        if let Ok(func_val) = js_sys::Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("vibrate"))
        {
            if let Ok(func) = func_val.dyn_into::<js_sys::Function>() {
                let _ = func.call1(&nav, &wasm_bindgen::JsValue::from_f64(ms as f64));
            }
        }
    }
}

async fn yield_browser_paint() {
    crate::browser::yield_to_main().await;
}

fn is_tab_hidden() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| d.hidden())
}

/// Yields to the browser via `MessageChannel` (not throttled to 1000ms in background tabs):
/// every ~16ms while visible for smooth 60fps UI interaction, and every ~250ms when hidden
/// so background-tab imports/exports run at full unthrottled speed.
async fn maybe_yield_browser_paint(last_yield_ms: &mut u64) {
    let interval_ms = if is_tab_hidden() { 250 } else { 16 };
    let now = now_ms();
    if now.saturating_sub(*last_yield_ms) >= interval_ms {
        yield_browser_paint().await;
        *last_yield_ms = now_ms();
    }
}

/// Decodes rotated source RGBA buffer capped to `max_edge` (0 = full resolution).
fn decode_rotated_rgba(
    jpeg_bytes: &[u8],
    rotation: u16,
    max_edge: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut img =
        image::load_from_memory(jpeg_bytes).map_err(|e| format!("Image decode error: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let long = w.max(h);
    if max_edge > 0 && long > max_edge {
        let scale = (max_edge as f32) / (long as f32);
        let nw = ((w as f32) * scale).round().max(8.0) as u32;
        let nh = ((h as f32) * scale).round().max(8.0) as u32;
        img = img.resize_exact(nw, nh, FilterType::Triangle);
    }
    img = match rotation % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    let rgba = img.into_rgba8();
    let (rw, rh) = rgba.dimensions();
    Ok((rgba.into_raw(), rw, rh))
}

fn has_color_adjustments(page: &ScanPageItem) -> bool {
    page.filter != ScanFilterId::Original
        || page.adj.brightness.abs() >= 1e-4
        || page.adj.contrast.abs() >= 1e-4
        || page.adj.sharpen.abs() >= 1e-4
        || page.adj.saturation.abs() >= 1e-4
}

fn export_target_max_edge(page: &ScanPageItem, comp: Option<CompressionSettings>) -> u32 {
    let Some(c) = comp else {
        return 0;
    };
    let src_long = page.width.max(page.height);
    let mut target = if c.scale < 0.999 && src_long > 0 {
        ((src_long as f32) * c.scale).round().max(64.0) as u32
    } else {
        0
    };
    if c.max_edge > 0 {
        target = if target == 0 {
            c.max_edge
        } else {
            target.min(c.max_edge)
        };
    }
    target
}

fn render_scan_page_from_decoded_ex(
    page: &ScanPageItem,
    src_rgba: &[u8],
    sw: u32,
    sh: u32,
    show_raw: bool,
    need_pre_erase: bool,
) -> (Vec<u8>, Vec<u8>, u32, u32) {
    if show_raw {
        let raw = src_rgba.to_vec();
        let raw_copy = if need_pre_erase { raw.clone() } else { Vec::new() };
        return (raw, raw_copy, sw, sh);
    }

    let (mut buf, w, h) = if let Some(ref q) = page.quad {
        if !same_quad(q, &FULL_IMAGE_QUAD) && is_sane_quad(q) {
            let (warped, ww, wh) = warp_quad_rgba(src_rgba, sw as usize, sh as usize, q, None);
            (warped, ww as u32, wh as u32)
        } else {
            (src_rgba.to_vec(), sw, sh)
        }
    } else {
        (src_rgba.to_vec(), sw, sh)
    };

    if has_color_adjustments(page) {
        enhance_rgba_pixels(&mut buf, w as usize, h as usize, page.filter, page.adj);
    }
    let pre_erase = if need_pre_erase || !page.eraser.is_empty() {
        buf.clone()
    } else {
        Vec::new()
    };
    if !page.eraser.is_empty() {
        apply_erase_strokes_rgba(
            &mut buf,
            Some(&pre_erase),
            w as usize,
            h as usize,
            &page.eraser,
        );
    }
    (buf, if need_pre_erase { pre_erase } else { Vec::new() }, w, h)
}

fn render_scan_page_from_decoded(
    page: &ScanPageItem,
    src_rgba: &[u8],
    sw: u32,
    sh: u32,
    show_raw: bool,
) -> (Vec<u8>, Vec<u8>, u32, u32) {
    render_scan_page_from_decoded_ex(page, src_rgba, sw, sh, show_raw, true)
}

/// Runs the complete Pure-Rust CamScanner pipeline on `page`:
/// decode -> rotate -> perspective warp -> filter/adjustments -> stain eraser.
/// Low-memory export/thumbnail variant: consumes owned `src_rgba` without extra full-frame clones
/// when uncropped and skips cloning `pre_erase` when no eraser strokes exist.
fn render_scan_page_rgba_export(
    page: &ScanPageItem,
    max_edge: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let jpeg = page.jpeg_bytes();
    let (src_rgba, sw, sh) = decode_rotated_rgba(&jpeg, page.rotation, max_edge)?;
    drop(jpeg);
    let (mut buf, w, h) = if let Some(ref q) = page.quad {
        if !same_quad(q, &FULL_IMAGE_QUAD) && is_sane_quad(q) {
            let (warped, ww, wh) = warp_quad_rgba(&src_rgba, sw as usize, sh as usize, q, None);
            drop(src_rgba);
            (warped, ww as u32, wh as u32)
        } else {
            (src_rgba, sw, sh)
        }
    } else {
        (src_rgba, sw, sh)
    };

    if has_color_adjustments(page) {
        enhance_rgba_pixels(&mut buf, w as usize, h as usize, page.filter, page.adj);
    }
    if !page.eraser.is_empty() {
        let pre_erase = page.eraser.iter()
            .any(|stroke| stroke.mode == Some(EraseMode::Restore) && !stroke.pts.is_empty())
            .then(|| buf.clone());
        apply_erase_strokes_rgba(
            &mut buf,
            pre_erase.as_deref(),
            w as usize,
            h as usize,
            &page.eraser,
        );
    }
    Ok((buf, w, h))
}

fn render_scan_page_rgba_cached(
    page: &ScanPageItem,
    show_raw: bool,
    max_edge: u32,
    cache: RwSignal<Vec<DecodedSourceEntry>>,
) -> Result<(Vec<u8>, Vec<u8>, u32, u32), String> {
    let key = format!("{}|{}|{}", page.id, page.rotation, max_edge);
    let cached = cache.with_untracked(|entries| {
        entries
            .iter()
            .find(|e| e.key == key)
            .map(|e| (e.rgba.clone(), e.width, e.height))
    });
    let (src_rgba, sw, sh) = match cached {
        Some(hit) => hit,
        None => {
            let jpeg = page.jpeg_bytes();
            let (decoded, w, h) = decode_rotated_rgba(&jpeg, page.rotation, max_edge)?;
            drop(jpeg);
            let arc_buf: Arc<[u8]> = Arc::from(decoded);
            if max_edge > 0 {
                let entry = DecodedSourceEntry {
                    key,
                    rgba: arc_buf.clone(),
                    width: w,
                    height: h,
                };
                cache.update_untracked(|entries| {
                    if entries.len() >= 3 {
                        entries.remove(0);
                    }
                    entries.push(entry);
                });
            }
            (arc_buf, w, h)
        }
    };
    Ok(render_scan_page_from_decoded(
        page, &src_rgba, sw, sh, show_raw,
    ))
}

fn encode_rgba_jpeg(rgba: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in rgba.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality.clamp(10, 100));
    enc.encode(&rgb, w, h, ColorType::Rgb8.into())
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(out)
}

fn encode_rgba_jpeg_white_bg(rgba: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, String> {
    let image = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, rgba)
        .ok_or_else(|| "Invalid RGBA buffer dimensions".to_string())?;
    struct OnWhite<'a>(image::ImageBuffer<image::Rgba<u8>, &'a [u8]>);
    impl image::GenericImageView for OnWhite<'_> {
        type Pixel = image::Rgb<u8>;

        fn dimensions(&self) -> (u32, u32) {
            self.0.dimensions()
        }

        fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
            let [r, g, b, a] = self.0.get_pixel(x, y).0;
            if a == 255 {
                return image::Rgb([r, g, b]);
            }
            let a = u16::from(a);
            image::Rgb([r, g, b].map(|channel| {
                let dark = u16::from(255 - channel) * a;
                255 - ((dark + 127) / 255) as u8
            }))
        }
    }

    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality.clamp(10, 100));
    enc.encode_image(&OnWhite(image))
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(out)
}

#[test]
fn scanner_jpeg_matches_legacy_white_compositing() {
    let (w, h) = (19, 17);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let channel = i as u8;
            [channel, 255 - channel, channel ^ 0x55, channel.wrapping_mul(47)]
        })
        .collect();
    let legacy = PdfImagePage::from_rgba(&rgba, w, h, 1.0, 1.0, 92).unwrap();
    let scanner = encode_rgba_jpeg_white_bg(&rgba, w, h, 92).unwrap();
    assert_eq!(scanner, legacy.jpeg_bytes);
}

fn photo_analysis_rgba(image: &DynamicImage, max_edge: u32) -> RgbaImage {
    image.thumbnail(max_edge, max_edge).into_rgba8()
}

#[test]
fn photo_analysis_thumbnail_preserves_exif_mirroring_and_aspect_ratio() {
    let left = image::Rgba([32, 64, 96, 255]);
    let right = image::Rgba([192, 128, 64, 255]);
    let photo = DynamicImage::ImageRgba8(RgbaImage::from_fn(8, 4, |x, _| {
        if x < 4 { left } else { right }
    }));
    let upright = pdf_studio_orient::apply_exif_orientation(photo, 2);
    let analysis = photo_analysis_rgba(&upright, 4);
    assert_eq!(analysis.dimensions(), (4, 2));
    assert_eq!(*analysis.get_pixel(0, 0), right);
    assert_eq!(*analysis.get_pixel(3, 1), left);
}

fn encode_rgba_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = PngEncoder::new(&mut out);
    enc.write_image(rgba, w, h, ColorType::Rgba8.into())
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn detect_crop_for_page(page: &ScanPageItem) -> Option<ScanQuad> {
    if page.camera_capture {
        if let Some(quad) = page.auto_detected_quad {
            return Some(quad);
        }
    }
    let jpeg = page.jpeg_bytes();
    let (rgba, w, h) = decode_rotated_rgba(&jpeg, page.rotation, 840).ok()?;
    drop(jpeg);
    confident_crop_from_rgba(&rgba, w, h, page.camera_capture)
}

fn confident_crop_from_rgba(rgba: &[u8], w: u32, h: u32, camera_capture: bool) -> Option<ScanQuad> {
    let detector = if camera_capture { detect_camera_crop_rgba } else { detect_scanner_crop_rgba };
    let detection = detector(rgba, w as usize, h as usize);
    if !detection.confident
        || !pdf_studio_cv::warp::is_sane_auto_quad_for_dims(
            &detection.full_quad,
            w as usize,
            h as usize,
        )
    {
        return None;
    }
    Some(detection.full_quad)
}

async fn scan_camera_frame(
    frame: RgbaImage,
    name: String,
    auto_orient: bool,
    auto_crop: bool,
) -> Result<ScanPageItem, String> {
    let rotate = |img: RgbaImage, angle| match angle {
        90 => image::imageops::rotate90(&img),
        180 => image::imageops::rotate180(&img),
        270 => image::imageops::rotate270(&img),
        _ => img,
    };
    let frame = DynamicImage::ImageRgba8(frame);
    let max_edge = if auto_orient || auto_crop { 840 } else { 160 };
    let analysis = frame
        .resize(max_edge, max_edge, FilterType::Triangle)
        .into_rgba8();
    let angle = if auto_orient {
        detect_rgba_orientation_smart(analysis.as_raw(), analysis.width(), analysis.height())
            .await
            .0
    } else {
        0
    };
    let upright_analysis = rotate(analysis, angle);
    let quad = if auto_crop {
        confident_crop_from_rgba(
            upright_analysis.as_raw(),
            upright_analysis.width(),
            upright_analysis.height(),
            true,
        )
    } else {
        None
    };
    let thumbnail = DynamicImage::ImageRgba8(upright_analysis)
        .resize(160, 160, FilterType::Triangle)
        .into_rgba8();
    let thumb_bytes = encode_rgba_jpeg(thumbnail.as_raw(), thumbnail.width(), thumbnail.height(), 80)?;
    let upright = rotate(frame.into_rgba8(), angle);
    let (width, height) = upright.dimensions();
    let jpeg_bytes = encode_rgba_jpeg(upright.as_raw(), width, height, 95)?;
    let id = next_uid("scan");
    let jpeg_byte_len = store_page_jpeg(&id, Arc::from(jpeg_bytes));
    Ok(ScanPageItem {
        id,
        name,
        jpeg_byte_len,
        width,
        height,
        thumb_url: create_jpeg_object_url(&thumb_bytes),
        rotation: 0,
        camera_capture: true,
        quad,
        auto_detected_quad: quad,
        crop_revision: 0,
        filter: ScanFilterId::Superscan,
        adj: ScanAdjustments::default(),
        eraser: Vec::new(),
    })
}

/// 1:1 port of `renderFilterThumbnailsFast` (`scannerFilters.ts` lines 140–177).
fn render_filter_thumbnails(page: &ScanPageItem) -> HashMap<ScanFilterId, String> {
    let mut map = HashMap::new();
    let jpeg = page.jpeg_bytes();
    let Ok((src_rgba, sw, sh)) = decode_rotated_rgba(&jpeg, page.rotation, 170) else {
        return map;
    };
    drop(jpeg);
    let (warped, w, h) = if let Some(ref q) = page.quad {
        if !same_quad(q, &FULL_IMAGE_QUAD) && is_sane_quad(q) {
            let (wp, ww, wh) = warp_quad_rgba(&src_rgba, sw as usize, sh as usize, q, None);
            (wp, ww as u32, wh as u32)
        } else {
            (src_rgba, sw, sh)
        }
    } else {
        (src_rgba, sw, sh)
    };

    for (fid, _, _) in FILTER_META {
        let mut buf = warped.clone();
        enhance_rgba_pixels(
            &mut buf,
            w as usize,
            h as usize,
            fid,
            ScanAdjustments::default(),
        );
        if let Ok(jpg) = encode_rgba_jpeg(&buf, w, h, 78) {
            map.insert(fid, create_jpeg_object_url(&jpg));
        }
    }
    map
}

fn schedule_fit_canvas_display(canvas: &web_sys::HtmlCanvasElement) {
    fit_canvas_display(canvas);
    if let Some(win) = web_sys::window() {
        let canvas_clone = canvas.clone();
        let cb = Closure::once_into_js(move || {
            fit_canvas_display(&canvas_clone);
        });
        let _ = win.request_animation_frame(cb.unchecked_ref());
    }
}

fn paint_rgba_to_canvas(canvas: &web_sys::HtmlCanvasElement, rgba: &[u8], w: u32, h: u32) {
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    let dims_changed = canvas.width() != w || canvas.height() != h;
    if dims_changed {
        canvas.set_width(w);
        canvas.set_height(h);
    }
    if let Ok(Some(ctx_obj)) = canvas.get_context("2d") {
        if let Ok(ctx) = ctx_obj.dyn_into::<web_sys::CanvasRenderingContext2d>() {
            if let Ok(img_data) =
                web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(rgba), w, h)
            {
                let _ = ctx.put_image_data(&img_data, 0.0, 0.0);
            }
        }
    }
    let needs_style = canvas
        .dyn_ref::<web_sys::HtmlElement>()
        .map(|el| {
            el.style()
                .get_property_value("width")
                .unwrap_or_default()
                .is_empty()
        })
        .unwrap_or(false);
    if dims_changed || needs_style {
        schedule_fit_canvas_display(canvas);
    }
}

fn paint_rgba_region_to_canvas(
    canvas: &web_sys::HtmlCanvasElement,
    rgba: &[u8],
    w: u32,
    h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) {
    if w == 0 || h == 0 || rw == 0 || rh == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    if canvas.width() != w || canvas.height() != h {
        paint_rgba_to_canvas(canvas, rgba, w, h);
        return;
    }
    let x0 = rx.min(w);
    let y0 = ry.min(h);
    let cw = rw.min(w.saturating_sub(x0));
    let ch = rh.min(h.saturating_sub(y0));
    if cw == 0 || ch == 0 {
        return;
    }
    let stride = (w as usize) * 4;
    let row_bytes = (cw as usize) * 4;
    let mut patch = vec![0u8; row_bytes * (ch as usize)];
    for row in 0..(ch as usize) {
        let src_off = ((y0 as usize) + row) * stride + (x0 as usize) * 4;
        let dst_off = row * row_bytes;
        patch[dst_off..dst_off + row_bytes].copy_from_slice(&rgba[src_off..src_off + row_bytes]);
    }
    if let Ok(Some(ctx_obj)) = canvas.get_context("2d") {
        if let Ok(ctx) = ctx_obj.dyn_into::<web_sys::CanvasRenderingContext2d>() {
            if let Ok(img_data) =
                web_sys::ImageData::new_with_u8_clamped_array_and_sh(Clamped(&patch), cw, ch)
            {
                let _ = ctx.put_image_data(&img_data, x0 as f64, y0 as f64);
            }
        }
    }
}

/// 1:1 port of `fitCanvasDisplay` (`CamScanner.tsx` lines 265–276).
fn uses_scanner_drawer_layout() -> bool {
    web_sys::window()
        .and_then(|win| win.match_media("(max-width: 720px)").ok().flatten())
        .is_some_and(|query| query.matches())
}

fn fit_canvas_display(canvas: &web_sys::HtmlCanvasElement) {
    let cw = canvas.width() as f64;
    let ch = canvas.height() as f64;
    if cw <= 0.0 || ch <= 0.0 {
        return;
    }
    let Some(wrap) = canvas.parent_element().and_then(|frame| frame.parent_element()) else {
        return;
    };
    let style = web_sys::window().and_then(|win| win.get_computed_style(&wrap).ok().flatten());
    let padding = |side: &str| {
        style
            .as_ref()
            .and_then(|style| style.get_property_value(side).ok()?.trim_end_matches("px").parse().ok())
            .unwrap_or(0.0)
    };
    let avail_w = wrap.client_width() as f64 - padding("padding-left") - padding("padding-right");
    let avail_h = wrap.client_height() as f64 - padding("padding-top") - padding("padding-bottom");
    if avail_w < 1.0 || avail_h < 1.0 {
        return;
    }
    let scale = (avail_w / cw).min(avail_h / ch);
    let disp_w = (cw * scale).round().max(1.0);
    let disp_h = (ch * scale).round().max(1.0);
    if let Ok(html_canvas) = canvas.clone().dyn_into::<web_sys::HtmlElement>() {
        let style = html_canvas.style();
        let _ = style.set_property("width", &format!("{disp_w}px"));
        let _ = style.set_property("height", &format!("{disp_h}px"));
    }
}

/// Maps user-selected scan quality preset or custom percentage (`40..=100`) 1:1 to export quality.
fn base_jpeg_quality(settings: &ExtractionSettings) -> u8 {
    match settings
        .scan_quality_preset
        .unwrap_or(ScanQualityPreset::Balanced)
    {
        ScanQualityPreset::Small => 68,
        ScanQualityPreset::Balanced => 88,
        ScanQualityPreset::Best => 98,
        ScanQualityPreset::Custom => settings.scan_quality.unwrap_or(88).clamp(40, 100),
    }
}

fn margin_points(margin: ScanMargin) -> f32 {
    match margin {
        ScanMargin::None => 0.0,
        ScanMargin::Small => 12.0,
        ScanMargin::Normal => 24.0,
    }
}

/* --------------------------------------------------------------------------
   Subcomponent: ScannerProgressBubble
   -------------------------------------------------------------------------- */

#[component]
fn ScannerProgressBubble(progress: RwSignal<Option<ProgressBubbleState>>) -> impl IntoView {
    view! {
        {move || progress.get().map(|p| {
            let title = if p.done {
                if p.kind_import {
                    "Import complete".to_string()
                } else {
                    format!("{} export complete", p.format_label)
                }
            } else if p.kind_import {
                "Importing documents".to_string()
            } else {
                format!("Exporting {}", p.format_label)
            };
            view! {
                <div class="scanner-export-top-bubble animate-fadeIn" role="status" aria-live="polite">
                    <div class="scanner-export-top-bubble-inner">
                        <div class="scanner-export-top-bubble-icon">
                            {if p.done {
                                view! { <Icon kind=IconKind::Check size=18 class="text-accent" /> }.into_any()
                            } else {
                                view! { <Icon kind=IconKind::Loader2 size=18 class="spin text-accent" /> }.into_any()
                            }}
                        </div>
                        <div class="scanner-export-top-bubble-main">
                            <div class="scanner-export-top-bubble-row">
                                <span class="scanner-export-top-bubble-title">
                                    {title.clone()}
                                    {(!p.done).then(|| view! {
                                        <span class="scanner-loading-dots" aria-hidden="true">
                                            <span>"."</span><span>"."</span><span>"."</span>
                                        </span>
                                    })}
                                </span>
                                <span class="scanner-export-top-bubble-pct">{format!("{}%", p.percent)}</span>
                            </div>
                            <div class="scanner-export-top-bubble-msg">{p.message}</div>
                            <div
                                class="scanner-export-top-bubble-track"
                                role="progressbar"
                                aria-label=title
                                aria-valuenow=p.percent.to_string()
                                aria-valuemin="0"
                                aria-valuemax="100"
                            >
                                <div class="scanner-export-top-bubble-bar" style=format!("width: {}%;", p.percent) />
                            </div>
                        </div>
                    </div>
                </div>
            }
        })}
    }
}

/* --------------------------------------------------------------------------
   Subcomponent: CropMagnifier (`CropMagnifier.tsx` 1:1 port)
   -------------------------------------------------------------------------- */

#[component]
fn CropMagnifier(
    source_canvas: NodeRef<html::Canvas>,
    source_ready: Signal<bool>,
    point: Signal<Option<Pt2>>,
) -> impl IntoView {
    let mag_canvas_ref = NodeRef::<html::Canvas>::new();

    Effect::new(move |_| {
        let (Some(pt), true, Some(source), Some(canvas)) =
            (point.get(), source_ready.get(), source_canvas.get(), mag_canvas_ref.get())
        else {
            return;
        };
        let (w, h) = (f64::from(source.width()), f64::from(source.height()));
        if w == 0.0 || h == 0.0 {
            return;
        }
        let patch = (w.min(h) / 24.0).clamp(40.0, 100.0);
        let x = f64::from(pt.x) * w - patch * 0.5;
        let y = f64::from(pt.y) * h - patch * 0.5;
        if let Some(ctx) = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
        {
            ctx.set_image_smoothing_enabled(false);
            ctx.set_fill_style_str("#34343b");
            ctx.fill_rect(0.0, 0.0, 256.0, 256.0);
            let _ = ctx.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                &source, x, y, patch, patch, 0.0, 0.0, 256.0, 256.0,
            );
        }
    });

    view! {
        <div
            class=move || match point.get() {
                Some(pt) if pt.x > 0.5 && pt.y > 0.5 => "scanner-crop-magnifier at-left at-top",
                Some(pt) if pt.x > 0.5 => "scanner-crop-magnifier at-left at-bottom",
                Some(pt) if pt.y > 0.5 => "scanner-crop-magnifier at-right at-top",
                _ => "scanner-crop-magnifier at-right at-bottom",
            }
            hidden=move || point.get().is_none()
            role="img"
            aria-label="Magnified original page boundary; crosshair marks the selected corner"
        >
            <canvas node_ref=mag_canvas_ref width="256" height="256" aria-hidden="true" />
            <span class="scanner-magnifier-crosshair" aria-hidden="true" />
            <span class="scanner-magnifier-label">"Precision view"</span>
        </div>
    }
}

/* --------------------------------------------------------------------------
   Subcomponent: CompressDialog (`CompressDialog.tsx` + `scannerCompression.ts`)
   -------------------------------------------------------------------------- */

#[component]
fn CompressDialog(
    format: ScanExportFormat,
    base_quality: u8,
    current: Option<CompressionSettings>,
    pages: Vec<ScanPageItem>,
    on_apply: Callback<Option<CompressionSettings>>,
    on_close: Callback<()>,
) -> impl IntoView {
    let is_png = format == ScanExportFormat::Png;
    let level = RwSignal::new(current.map(|c| c.level).unwrap_or(40));
    let target_value = RwSignal::new(
        current
            .and_then(|c| c.target_bytes)
            .map(|b| format!("{}", (b / 1024).max(1)))
            .unwrap_or_default(),
    );
    let unit_mb = RwSignal::new(false);
    let note = RwSignal::new(String::new());

    let page_count = pages.len().max(1);
    let sample_indices: Vec<usize> = if pages.len() <= 2 {
        (0..pages.len()).collect()
    } else {
        vec![0, pages.len() / 2, pages.len() - 1]
    };

    let sample_buffers: Vec<(Vec<u8>, u32, u32, f32, u32)> = sample_indices
        .iter()
        .filter_map(|&idx| {
            let p = pages.get(idx)?;
            let (rgba, w, h) = render_scan_page_rgba_export(p, 1200).ok()?;
            let full_long = p.width.max(p.height).max(w.max(h));
            let sample_long = w.max(h).max(1);
            let weight = ((full_long as f32) / (sample_long as f32)).powi(2).max(1.0);
            Some((rgba, w, h, weight, full_long))
        })
        .collect();

    let estimate_for = move |comp: CompressionSettings| -> usize {
        if sample_buffers.is_empty() {
            return 0;
        }
        let mut sum = 0usize;
        for (rgba, w, h, weight, full_long) in &sample_buffers {
            let full_sc = effective_scale(&comp, *full_long);
            let samp_sc = (full_sc * weight.sqrt()).clamp(0.02, 1.0);
            let (enc_rgba, ew, eh) = resize_rgba_smooth(rgba, *w, *h, samp_sc);
            let encoded_len = if is_png {
                encode_rgba_png(&enc_rgba, ew, eh).map(|b| b.len()).unwrap_or(0)
            } else {
                encode_rgba_jpeg(&enc_rgba, ew, eh, comp.quality)
                    .map(|b| b.len())
                    .unwrap_or(0)
            };
            let scale_ratio = if samp_sc > 0.0 {
                (*weight) * (full_sc / samp_sc).powi(2)
            } else {
                1.0
            };
            sum += ((encoded_len as f32) * scale_ratio.max(0.01)).round() as usize;
        }
        (sum * page_count) / sample_buffers.len().max(1)
    };

    let est_base = estimate_for.clone();
    let original_bytes = est_base(CompressionSettings {
        quality: base_quality,
        scale: 1.0,
        max_edge: 0,
        level: 0,
        target_bytes: None,
    });

    let est_slider = estimate_for.clone();
    let estimate_bytes = Signal::derive(move || {
        est_slider(settings_for_level(level.get(), base_quality, is_png))
    });

    let parsed_target_bytes = Signal::derive(move || -> Option<usize> {
        let raw = target_value.get();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let val: f64 = trimmed.parse().ok()?;
        if !val.is_finite() || val <= 0.0 {
            return None;
        }
        let mult = if unit_mb.get() { 1024.0 * 1024.0 } else { 1024.0 };
        Some((val * mult).round() as usize)
    });

    let est_apply = estimate_for;
    let handle_apply = move |_| {
        if let Some(target_b) = parsed_target_bytes.get() {
            // 1:1 port of `findTargetCompression` (`scannerCompression.ts`)
            let sz0 = est_apply(target_compression_settings(0, base_quality, is_png));
            let chosen_level = if sz0 <= target_b {
                0u8
            } else {
                let sz100 = est_apply(target_compression_settings(100, base_quality, is_png));
                if sz100 > target_b {
                    100u8
                } else {
                    let mut low = 1u8;
                    let mut high = 100u8;
                    while low < high {
                        let mid = low + (high - low) / 2;
                        let measured =
                            est_apply(target_compression_settings(mid, base_quality, is_png));
                        if measured <= target_b {
                            high = mid;
                        } else {
                            low = mid + 1;
                        }
                    }
                    high
                }
            };
            let mut best = target_compression_settings(chosen_level, base_quality, is_png);
            best.target_bytes = Some(target_b);
            on_apply.run(Some(best));
        } else {
            on_apply.run(Some(settings_for_level(level.get(), base_quality, is_png)));
        }
    };

    let has_current = current.is_some();

    view! {
        <Modal
            title="Compress"
            eyebrow="On-device"
            close_label="Close compression"
            width="sm"
            class_name="compress-modal"
            on_close=on_close
            footer=Box::new(move || view! {
                {has_current.then(|| view! {
                    <button type="button" class="btn secondary btn-sm" on:click=move |_| on_apply.run(None)>
                        "Remove compression"
                    </button>
                })}
                <button type="button" class="btn secondary btn-sm" on:click=move |_| on_close.run(())>
                    "Cancel"
                </button>
                <button
                    type="button"
                    class="btn primary btn-sm"
                    disabled=move || !target_value.get().trim().is_empty() && parsed_target_bytes.get().is_none()
                    on:click=handle_apply.clone()
                >
                    "Apply"
                </button>
            }.into_any())
        >
            <p class="compress-intro">
                "Compression runs entirely in your browser. No AI and no uploads. Pages keep their resolution and sharpness as long as possible."
            </p>
            <div class="compress-grid">
                <div class="compress-sizes">
                    <span>
                        "Current: "
                        <strong>{format!("≈ {}", format_bytes_human(original_bytes))}</strong>
                    </span>
                    <span>
                        {move || {
                            if let Some(tb) = parsed_target_bytes.get() {
                                view! {
                                    <>
                                        "Target: "
                                        <strong>{format!("≈ {}", format_bytes_human(tb))}</strong>
                                    </>
                                }.into_any()
                            } else {
                                let est = estimate_bytes.get();
                                let saved = if original_bytes > 0 && est < original_bytes {
                                    ((1.0 - (est as f64) / (original_bytes as f64)) * 100.0).round() as usize
                                } else {
                                    0
                                };
                                view! {
                                    <>
                                        "After: "
                                        <strong>{format!("≈ {}", format_bytes_human(est))}</strong>
                                        {(saved > 0).then(|| format!(" (−{saved}%)"))}
                                    </>
                                }.into_any()
                            }
                        }}
                    </span>
                </div>

                <div class="compress-field">
                    <label class="compress-field-head" for="scanner-compression-level">
                        <span>"Compression level"</span>
                        <span>
                            {move || {
                                if parsed_target_bytes.get().is_some() {
                                    "Set by target size".to_string()
                                } else {
                                    let l = level.get();
                                    let tier = if l < 25 {
                                        "Light"
                                    } else if l < 60 {
                                        "Balanced"
                                    } else if l < 85 {
                                        "Strong"
                                    } else {
                                        "Maximum"
                                    };
                                    format!("{tier} · {l}%")
                                }
                            }}
                        </span>
                    </label>
                    <input
                        id="scanner-compression-level"
                        type="range"
                        min="0"
                        max="100"
                        step="1"
                        class="compress-range"
                        prop:value=move || level.get().to_string()
                        on:input=move |ev| {
                            note.set(String::new());
                            target_value.set(String::new());
                            if let Ok(v) = event_target_value(&ev).parse::<u8>() {
                                level.set(v.min(100));
                            }
                        }
                    />
                    <input
                        type="number"
                        min="0"
                        max="100"
                        step="1"
                        aria-label="Compression percentage"
                        class="compress-target-input"
                        prop:value=move || level.get().to_string()
                        on:input=move |ev| {
                            note.set(String::new());
                            target_value.set(String::new());
                            let v = event_target_value(&ev).parse::<i32>().unwrap_or(0).clamp(0, 100) as u8;
                            level.set(v);
                        }
                    />
                </div>

                <div class="compress-field">
                    <span>"Or set a custom target size"</span>
                    <div class="compress-target">
                        <input
                            type="number"
                            step="any"
                            inputmode="decimal"
                            placeholder="e.g. 500"
                            aria-label="Target size"
                            class="compress-target-input"
                            prop:value=move || target_value.get()
                            on:input=move |ev| {
                                note.set(String::new());
                                target_value.set(event_target_value(&ev));
                            }
                        />
                        <select
                            aria-label="Size unit"
                            on:change=move |ev| {
                                note.set(String::new());
                                unit_mb.set(event_target_value(&ev) == "MB");
                            }
                        >
                            <option value="KB" selected=move || !unit_mb.get()>"KB"</option>
                            <option value="MB" selected=move || unit_mb.get()>"MB"</option>
                        </select>
                    </div>
                    {move || parsed_target_bytes.get().map(|_| view! {
                        <span class="compress-hint">
                            "Custom targets can reduce quality and resolution beyond the slider limits. Each change replaces the previous setting. File sizes are approximate; extremely small targets may exceed the format's minimum size."
                        </span>
                    })}
                    {move || {
                        let n = note.get();
                        (!n.is_empty()).then(|| view! {
                            <span role="status" class="compress-hint">{n}</span>
                        })
                    }}
                </div>

                {is_png.then(|| view! {
                    <p class="compress-hint">
                        "PNG is lossless, so only resolution is reduced. Choose PDF or JPG for the best savings."
                    </p>
                })}
            </div>
        </Modal>
    }
}

/* --------------------------------------------------------------------------
   Main Component: CamScanner (`CamScanner.tsx` 100% pure-Rust parity)
   -------------------------------------------------------------------------- */

#[component]
pub fn CamScanner(
    settings: RwSignal<ExtractionSettings>,
    on_change_mode: Callback<AppMode>,
) -> impl IntoView {
    let toast = use_toast();
    let auth = use_auth();

    let pages = RwSignal::new(Vec::<ScanPageItem>::new());
    let active_id = RwSignal::new(Option::<String>::None);
    let doc_name = RwSignal::new("scanned-document".to_string());
    let rename_open = RwSignal::new(false);
    let rename_draft = RwSignal::new(String::new());

    // Modes & overlays
    let camera_active = RwSignal::new(false);
    let camera_error = RwSignal::new(Option::<String>::None);
    let capture_pending = RwSignal::new(false);
    let capture_error = RwSignal::new(Option::<&'static str>::None);
    let camera_stream = RwSignal::new(Option::<SendWrapperStream>::None);
    let arranging = RwSignal::new(false);
    let arrange_selected_id = RwSignal::new(Option::<String>::None);
    let drag_index = RwSignal::new(Option::<usize>::None);
    let over_index = RwSignal::new(Option::<usize>::None);
    let sort_ghost = RwSignal::new(Option::<SortGhost>::None);
    let sort_ghost_ref = NodeRef::<html::Img>::new();
    let pointer_sort_session = StoredValue::new_local(Option::<PointerSortSession>::None);
    let arrange_preview_url = RwSignal::new(Option::<(String, String)>::None);
    let arrange_preview_gen = RwSignal::new(0u64);
    let page_order = Memo::new(move |_| {
        pages.with(|list| list.iter().map(|p| p.id.clone()).collect::<Vec<String>>())
    });
    let suppress_sort_click = RwSignal::new(false);
    let landing_drag_over = RwSignal::new(false);
    let editor_drag_over = RwSignal::new(false);
    let sheet_open = RwSignal::new(false);
    let drawer_layout = RwSignal::new(uses_scanner_drawer_layout());

    // Export & compression
    let export_menu_open = RwSignal::new(false);
    let mobile_export_menu_open = RwSignal::new(false);
    let export_format = RwSignal::new(ScanExportFormat::Pdf);
    let compress_open = RwSignal::new(false);
    let compression = RwSignal::new(Option::<CompressionSettings>::None);
    let busy = RwSignal::new(Option::<String>::None);
    let progress = RwSignal::new(Option::<ProgressBubbleState>::None);
    let progress_generation = RwSignal::new(0u64);
    let io_busy = Memo::new(move |_| busy.with(Option::is_some));
    let pages_revision = Memo::new(move |previous: Option<&u64>| {
        pages.with(|_| previous.copied().unwrap_or(0).wrapping_add(1))
    });
    let last_export = RwSignal::new(None::<(ScanExportKey, Arc<ScanExportOutput>)>);

    // Crop mode state
    let crop_mode = RwSignal::new(false);
    let crop_draft = RwSignal::new(FULL_IMAGE_QUAD);
    let crop_manual = RwSignal::new(false);
    let edge_snapping = RwSignal::new(true);
    let active_handle = RwSignal::new(Option::<ActiveCropHandle>::None);
    let focused_corner = RwSignal::new(Option::<QuadCorner>::None);
    let snapped_corner = RwSignal::new(Option::<QuadCorner>::None);
    let snap_lock = RwSignal::new(Option::<SnapLock>::None);
    let snap_haptic_fired = RwSignal::new(false);
    let crop_drag = RwSignal::new(Option::<CropDragState>::None);

    // Clean-up / Stain Eraser mode state
    let erase_mode = RwSignal::new(false);
    let cleanup_brush = RwSignal::new(EraseMode::Erase);
    let brush_px = RwSignal::new(24u32);
    let brush_hardness = RwSignal::new(0.50f32);
    let feather_popover_open = RwSignal::new(false);
    let zoom_pct = RwSignal::new(1.0f32);
    let pan_xy = RwSignal::new((0.0f32, 0.0f32));
    let active_pointers = RwSignal::new(HashMap::<i32, (f32, f32)>::new());
    let pinch_gesture = RwSignal::new(Option::<PinchGesture>::None);
    let pan_drag_gesture = RwSignal::new(Option::<PanDragGesture>::None);
    let draw_blocked = RwSignal::new(false);
    let pre_stroke_snapshot = RwSignal::new(Option::<Vec<u8>>::None);
    let erase_redo_stacks = RwSignal::new(HashMap::<String, Vec<ScanEraseStroke>>::new());
    let undo_stack = RwSignal::new(Vec::<ScannerHistorySnapshot>::new());
    let redo_stack = RwSignal::new(Vec::<ScannerHistorySnapshot>::new());
    let last_history_tag = RwSignal::new(Option::<(String, u64)>::None);
    let stroke_draft = RwSignal::new(Option::<ScanEraseStroke>::None);
    let stroke_pending_pts = RwSignal::new(Vec::<ErasePoint>::new());
    let stroke_raf_id = RwSignal::new(Option::<i32>::None);

    // Cached preview buffers & processed thumbnails
    let decoded_source_cache = RwSignal::new(Vec::<DecodedSourceEntry>::new());
    let cached_live_rgba = RwSignal::new(Option::<(Vec<u8>, Vec<u8>, u32, u32)>::None);
    let cached_live_max_edge = RwSignal::new(0u32);
    let filter_thumbs = RwSignal::new(HashMap::<ScanFilterId, String>::new());
    let filter_thumbs_key = RwSignal::new(String::new());
    let filter_thumbs_page_id = RwSignal::new(String::new());
    let processed_thumbs = RwSignal::new(HashMap::<String, (String, String)>::new());
    let thumbs_debounce_timer = RwSignal::new(Option::<i32>::None);
    let thumbs_generation = RwSignal::new(0u64);
    let is_importing = RwSignal::new(false);
    let preview_hq_timer = RwSignal::new(Option::<i32>::None);
    let last_rendered_sig = RwSignal::new(String::new());

    // DOM NodeRefs
    let file_input_ref = NodeRef::<html::Input>::new();
    let camera_file_input_ref = NodeRef::<html::Input>::new();
    let video_ref = NodeRef::<html::Video>::new();
    let preview_canvas_ref = NodeRef::<html::Canvas>::new();
    let crop_layer_ref = NodeRef::<html::Div>::new();
    let erase_layer_ref = NodeRef::<html::Div>::new();
    let erase_ring_ref = NodeRef::<html::Div>::new();

    // Decoupled screen selector: ONLY transitions when entering/leaving Landing, Camera, Arranging, or Editor!
    // Never fires when filters, sliders, crops, rotations, or eraser strokes change inside Editor!
    let current_screen = Memo::new(move |_| {
        if camera_active.get() {
            ScannerScreen::Camera
        } else if pages.with(|list| list.is_empty()) {
            ScannerScreen::Landing
        } else if arranging.get() {
            ScannerScreen::Arranging
        } else {
            ScannerScreen::Editor
        }
    });

    let active_page = Signal::derive(move || {
        let target = active_id.get();
        pages.with(|list| {
            target
                .and_then(|id| list.iter().find(|p| p.id == id).cloned())
                .or_else(|| list.first().cloned())
        })
    });

    let active_page_index = Signal::derive(move || {
        let aid = active_page.with(|p| p.as_ref().map(|item| item.id.clone()));
        pages.with(|list| {
            aid.and_then(|id| list.iter().position(|p| p.id == id))
                .unwrap_or(0)
        })
    });

    // Reset clean-up brush mode to Erase whenever switching active page (`CamScanner.tsx` line 1292)
    Effect::new(move |_| {
        let _ = active_id.get();
        cleanup_brush.set(EraseMode::Erase);
    });

    let push_history_snapshot = move |snap: ScannerHistorySnapshot| {
        let mut discarded = Vec::new();
        let _ = redo_stack.try_update(|stack| {
            discarded.append(stack);
        });
        let _ = undo_stack.try_update(|stack| {
            stack.push(snap);
            while stack.len() > MAX_HISTORY_STEPS {
                discarded.push(stack.remove(0));
            }
        });
        if !discarded.is_empty() {
            let live = pages.try_get_untracked().unwrap_or_default();
            let u = undo_stack.try_get_untracked().unwrap_or_default();
            let r = redo_stack.try_get_untracked().unwrap_or_default();
            gc_unreferenced_snapshot_assets(&discarded, &live, &u, &r);
        }
    };

    let push_history = move |coalesce_tag: Option<String>| {
        let now = now_ms();
        if let Some(ref tag) = coalesce_tag {
            let skip = last_history_tag
                .try_get_untracked()
                .flatten()
                .is_some_and(|(prev, ts)| prev == *tag && now.saturating_sub(ts) < 800);
            if skip {
                let _ = last_history_tag.try_set(Some((tag.clone(), now)));
                return;
            }
            let _ = last_history_tag.try_set(Some((tag.clone(), now)));
        } else {
            let _ = last_history_tag.try_set(None);
        }
        let Some(cur_pages) = pages.try_get_untracked() else {
            return;
        };
        let cur_active = active_id.try_get_untracked().flatten();
        push_history_snapshot(ScannerHistorySnapshot {
            pages: cur_pages,
            active_id: cur_active,
        });
    };

    let undo_doc_action = move || {
        let mut prev_opt = None;
        let _ = undo_stack.try_update(|stack| {
            prev_opt = stack.pop();
        });
        let Some(prev) = prev_opt else {
            return;
        };
        let cur_pages = pages.try_get_untracked().unwrap_or_default();
        let cur_active = active_id.try_get_untracked().flatten();
        let mut evicted = Vec::new();
        let _ = redo_stack.try_update(|stack| {
            stack.push(ScannerHistorySnapshot {
                pages: cur_pages,
                active_id: cur_active,
            });
            while stack.len() > MAX_HISTORY_STEPS {
                evicted.push(stack.remove(0));
            }
        });
        let _ = last_history_tag.try_set(None);
        let became_empty = prev.pages.is_empty();
        let restored_active = prev
            .active_id
            .filter(|id| prev.pages.iter().any(|p| &p.id == id))
            .or_else(|| prev.pages.first().map(|p| p.id.clone()));
        let _ = pages.try_set(prev.pages);
        let _ = active_id.try_set(restored_active);
        if became_empty {
            let _ = crop_mode.try_set(false);
            let _ = arranging.try_set(false);
            let _ = erase_mode.try_set(false);
            let _ = stroke_draft.try_set(None);
        }
        if !evicted.is_empty() {
            let live = pages.try_get_untracked().unwrap_or_default();
            let u = undo_stack.try_get_untracked().unwrap_or_default();
            let r = redo_stack.try_get_untracked().unwrap_or_default();
            gc_unreferenced_snapshot_assets(&evicted, &live, &u, &r);
        }
    };

    let redo_doc_action = move || {
        let mut next_opt = None;
        let _ = redo_stack.try_update(|stack| {
            next_opt = stack.pop();
        });
        let Some(next) = next_opt else {
            return;
        };
        let cur_pages = pages.try_get_untracked().unwrap_or_default();
        let cur_active = active_id.try_get_untracked().flatten();
        let mut evicted = Vec::new();
        let _ = undo_stack.try_update(|stack| {
            stack.push(ScannerHistorySnapshot {
                pages: cur_pages,
                active_id: cur_active,
            });
            while stack.len() > MAX_HISTORY_STEPS {
                evicted.push(stack.remove(0));
            }
        });
        let _ = last_history_tag.try_set(None);
        let became_empty = next.pages.is_empty();
        let restored_active = next
            .active_id
            .filter(|id| next.pages.iter().any(|p| &p.id == id))
            .or_else(|| next.pages.first().map(|p| p.id.clone()));
        let _ = pages.try_set(next.pages);
        let _ = active_id.try_set(restored_active);
        if became_empty {
            let _ = crop_mode.try_set(false);
            let _ = arranging.try_set(false);
            let _ = erase_mode.try_set(false);
            let _ = stroke_draft.try_set(None);
        }
        if !evicted.is_empty() {
            let live = pages.try_get_untracked().unwrap_or_default();
            let u = undo_stack.try_get_untracked().unwrap_or_default();
            let r = redo_stack.try_get_untracked().unwrap_or_default();
            gc_unreferenced_snapshot_assets(&evicted, &live, &u, &r);
        }
    };

    // Stop camera tracks cleanly
    let stop_camera = move || {
        if let Some(wrapper) = camera_stream.get_untracked() {
            let tracks = wrapper.0.get_tracks();
            for i in 0..tracks.length() {
                if let Ok(track) = tracks.get(i).dyn_into::<web_sys::MediaStreamTrack>() {
                    track.stop();
                }
            }
        }
        if let Some(video) = video_ref.get_untracked() {
            video.set_src_object(None);
        }
        camera_stream.set(None);
        camera_active.set(false);
    };

    on_cleanup(move || {
        stop_camera();
        if let Some(win) = web_sys::window() {
            if let Some(tid) = thumbs_debounce_timer.try_get_untracked().flatten() {
                win.clear_timeout_with_handle(tid);
            }
            if let Some(tid) = preview_hq_timer.try_get_untracked().flatten() {
                win.clear_timeout_with_handle(tid);
            }
            if let Some(raf) = stroke_raf_id.try_get_untracked().flatten() {
                let _ = win.cancel_animation_frame(raf);
            }
        }
    });

    let start_camera = move || {
        camera_error.set(None);
        capture_error.set(None);
        let Some(win) = web_sys::window() else {
            return;
        };
        let Ok(media_devices) = win.navigator().media_devices() else {
            camera_error.set(Some(
                "This browser does not support camera capture. Upload images or a PDF instead."
                    .to_string(),
            ));
            return;
        };

        let constraints = web_sys::MediaStreamConstraints::new();
        constraints.set_audio(&wasm_bindgen::JsValue::FALSE);
        let video_cfg = js_sys::Object::new();
        let _ = js_sys::Reflect::set(
            &video_cfg,
            &wasm_bindgen::JsValue::from_str("facingMode"),
            &wasm_bindgen::JsValue::from_str("environment"),
        );
        constraints.set_video(&video_cfg);

        let Ok(promise) = media_devices.get_user_media_with_constraints(&constraints) else {
            camera_error.set(Some(
                "Camera could not be started. Upload images instead.".to_string(),
            ));
            return;
        };

        wasm_bindgen_futures::spawn_local(async move {
            match JsFuture::from(promise).await {
                Ok(stream_val) => {
                    if let Ok(stream) = stream_val.dyn_into::<web_sys::MediaStream>() {
                        camera_stream.set(Some(SendWrapperStream(stream.clone())));
                        camera_active.set(true);
                        yield_browser_paint().await;
                        if let Some(video) = video_ref.get_untracked() {
                            video.set_src_object(Some(&stream));
                            let _ = video.play();
                        }
                    }
                }
                Err(_) => {
                    camera_error.set(Some(
                        "Camera access was blocked or unavailable. Allow camera permission, or upload images instead."
                            .to_string(),
                    ));
                }
            }
        });
    };

    /// Fast zero-decode ingest for PDF.js-rendered pages that already have exact pixel dimensions
    /// and a GPU-generated thumbnail URL. Falls back to `ingest_raw_page_bytes` only when
    /// `auto_orient` is explicitly enabled on smaller PDFs.
    async fn ingest_rendered_pdf_page(
        raw_bytes: Vec<u8>,
        width: u32,
        height: u32,
        thumb_url: String,
        label: String,
        auto_orient: bool,
    ) -> Option<ScanPageItem> {
        if auto_orient {
            if thumb_url.starts_with("blob:") {
                let _ = web_sys::Url::revoke_object_url(&thumb_url);
            }
            return ingest_raw_page_bytes(raw_bytes, label, true, false, true).await;
        }
        let id = next_uid("scan");
        let jpeg_byte_len = store_page_jpeg(&id, Arc::from(raw_bytes));
        Some(ScanPageItem {
            id,
            name: label,
            jpeg_byte_len,
            width,
            height,
            thumb_url,
            rotation: 0,
            camera_capture: false,
            quad: None,
            auto_detected_quad: None,
            crop_revision: 0,
            filter: ScanFilterId::Original,
            adj: ScanAdjustments::default(),
            eraser: Vec::new(),
        })
    }

    async fn ingest_raw_page_bytes(
        raw_bytes: Vec<u8>,
        label: String,
        auto_orient: bool,
        auto_crop: bool,
        is_pdf_page: bool,
    ) -> Option<ScanPageItem> {
        const MAX_IMPORT_EDGE: u32 = 2200;

        if is_pdf_page {
            // PDF.js already renders upright RGB JPEG with no EXIF tag; decode ONCE for dims + thumb.
            let img = image::load_from_memory(&raw_bytes).ok()?;
            let (w, h) = (img.width(), img.height());
            let (rotation, thumb_img) = if auto_orient {
                let small = img.resize(768, 768, FilterType::Triangle);
                drop(img);
                let thumb = small.resize(160, 160, FilterType::Nearest).into_rgba8();
                let small = small.into_rgba8();
                let rotation = detect_rgba_orientation_smart(
                    small.as_raw(),
                    small.width(),
                    small.height(),
                )
                .await
                .0;
                let thumb = match rotation % 360 {
                    90 => image::imageops::rotate90(&thumb),
                    180 => image::imageops::rotate180(&thumb),
                    270 => image::imageops::rotate270(&thumb),
                    _ => thumb,
                };
                (rotation, thumb)
            } else {
                (0u16, img.resize(160, 160, FilterType::Nearest).into_rgba8())
            };
            let thumb_url = encode_rgba_jpeg(
                thumb_img.as_raw(),
                thumb_img.width(),
                thumb_img.height(),
                76,
            )
            .map(|b| create_jpeg_object_url(&b))
            .unwrap_or_default();
            let id = next_uid("scan");
            let jpeg_byte_len = store_page_jpeg(&id, Arc::from(raw_bytes));
            return Some(ScanPageItem {
                id,
                name: label,
                jpeg_byte_len,
                width: w,
                height: h,
                thumb_url,
                rotation,
                camera_capture: false,
                quad: None,
                auto_detected_quad: None,
                crop_revision: 0,
                filter: ScanFilterId::Original,
                adj: ScanAdjustments::default(),
                eraser: Vec::new(),
            });
        }

        // Photo/image import: decode ONCE, skip full-resolution resize & JPEG re-encode
        // (keep original bytes intact and store detected rotation on the item) so importing
        // multiple high-res photos stays fast. Determine orientation from pixel content first
        // since EXIF orientation metadata can be stale or wrong.
        let exif_tag = pdf_studio_orient::read_exif_orientation(&raw_bytes);
        let needs_exif_mirror = matches!(exif_tag, 2 | 4 | 5 | 7);
        let exif_cw: u16 = match exif_tag {
            3 => 180,
            5 | 6 => 90,
            7 | 8 => 270,
            _ => 0,
        };
        let mut applied_exif_mirror = false;

        let analysis_edge = if auto_orient {
            1000
        } else if auto_crop {
            768
        } else {
            160
        };

        // Decode full-res photo once, extract compact analysis RGBA, and immediately drop the
        // full-resolution `DynamicImage` unless a rare mirrored EXIF tag requires re-encoding.
        // This cuts peak WASM memory by 30-50MB per photo during 50+ file batch imports.
        let mut img_opt = Some(image::load_from_memory(&raw_bytes).ok()?);
        let (mut w, mut h) = {
            let img = img_opt.as_ref()?;
            (img.width(), img.height())
        };
        let mut analysis = photo_analysis_rgba(img_opt.as_ref()?, analysis_edge);
        if !needs_exif_mirror {
            img_opt.take();
        }

        let angle = if auto_orient {
            let neural = try_neural_orientation(
                analysis.as_raw(),
                analysis.width(),
                analysis.height(),
            )
            .await;
            if let Some((angle, _)) = neural.filter(|(_, confidence)| *confidence >= 0.45) {
                angle
            } else {
                let opts = pdf_studio_orient::OrientationEngineOptions {
                    return_rotated_buffer: false,
                    ..Default::default()
                };
                let res = pdf_studio_orient::analyze_rgba_orientation(
                    analysis.as_raw(),
                    analysis.width(),
                    analysis.height(),
                    &opts,
                );
                match res.text_axis {
                    "horizontal" => res.detected_rotation.as_u16(),
                    "vertical" => {
                        let deg = res.detected_rotation.as_u16();
                        if deg == 90 || deg == 270 {
                            deg
                        } else if exif_cw == 90 || exif_cw == 270 {
                            exif_cw
                        } else {
                            deg
                        }
                    }
                    _ => {
                        if needs_exif_mirror {
                            if let Some(img) = img_opt.take() {
                                let oriented = pdf_studio_orient::apply_exif_orientation(img, exif_tag);
                                (w, h) = (oriented.width(), oriented.height());
                                analysis = photo_analysis_rgba(&oriented, analysis_edge);
                                img_opt = Some(oriented);
                                applied_exif_mirror = true;
                            }
                            0
                        } else {
                            exif_cw
                        }
                    }
                }
            }
        } else if needs_exif_mirror {
            if let Some(img) = img_opt.take() {
                let oriented = pdf_studio_orient::apply_exif_orientation(img, exif_tag);
                (w, h) = (oriented.width(), oriented.height());
                analysis = photo_analysis_rgba(&oriented, analysis_edge);
                img_opt = Some(oriented);
                applied_exif_mirror = true;
            }
            0
        } else {
            exif_cw
        };
        if angle != 0 {
            analysis = match angle {
                90 => image::imageops::rotate90(&analysis),
                180 => image::imageops::rotate180(&analysis),
                270 => image::imageops::rotate270(&analysis),
                _ => analysis,
            };
        }

        let detected = if auto_crop {
            yield_browser_paint().await;
            confident_crop_from_rgba(analysis.as_raw(), analysis.width(), analysis.height(), false)
        } else {
            None
        };

        let thumb_url = {
            let thumb_rgba = DynamicImage::ImageRgba8(analysis)
                .resize(160, 160, FilterType::Nearest)
                .to_rgba8();
            encode_rgba_jpeg(
                thumb_rgba.as_raw(),
                thumb_rgba.width(),
                thumb_rgba.height(),
                75,
            )
            .map(|b| create_jpeg_object_url(&b))
            .unwrap_or_default()
        };

        // Only re-encode on the rare mirrored EXIF tags (2, 4, 5, 7); otherwise preserve
        // original raw bytes untouched and apply `rotation` on decode/render so import is fast.
        let (jpeg_bytes, out_w, out_h, rotation) = if applied_exif_mirror {
            let mut img = img_opt.take()?;
            if w.max(h) > MAX_IMPORT_EDGE {
                let scale = (MAX_IMPORT_EDGE as f32) / (w.max(h) as f32);
                let nw = ((w as f32) * scale).round().max(8.0) as u32;
                let nh = ((h as f32) * scale).round().max(8.0) as u32;
                img = img.resize_exact(nw, nh, FilterType::Triangle);
            }
            let rgba = img.to_rgba8();
            drop(img);
            let (rw, rh) = rgba.dimensions();
            let encoded = encode_rgba_jpeg(rgba.as_raw(), rw, rh, 90).ok()?;
            (encoded, rw, rh, 0u16)
        } else {
            drop(img_opt);
            (raw_bytes, w, h, angle)
        };

        let id = next_uid("scan");
        let jpeg_byte_len = store_page_jpeg(&id, Arc::from(jpeg_bytes));
        Some(ScanPageItem {
            id,
            name: label,
            jpeg_byte_len,
            width: out_w,
            height: out_h,
            thumb_url,
            rotation,
            camera_capture: false,
            quad: if auto_crop { detected } else { None },
            auto_detected_quad: detected,
            crop_revision: 0,
            filter: ScanFilterId::Superscan,
            adj: ScanAdjustments::default(),
            eraser: Vec::new(),
        })
    }

    let capture_camera_frame = move |_| {
        if capture_pending.get_untracked() {
            return;
        }
        capture_error.set(None);
        let snapshot = (|| {
            let not_ready = "The camera is not ready yet. Wait for the preview and try again.";
            let unavailable = "Could not capture the camera frame. Retry or upload an image.";
            let video = video_ref.get_untracked().ok_or(not_ready)?;
            let (vw, vh) = (video.video_width(), video.video_height());
            if video.ready_state() < 2 || vw == 0 || vh == 0 {
                return Err(not_ready);
            }
            let doc = web_sys::window().and_then(|w| w.document()).ok_or(unavailable)?;
            let canvas = doc
                .create_element("canvas")
                .ok()
                .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
                .ok_or(unavailable)?;
            let scale = (3072.0 / f64::from(vw.max(vh))).min(1.0);
            let cw = (f64::from(vw) * scale).round().max(1.0) as u32;
            let ch = (f64::from(vh) * scale).round().max(1.0) as u32;
            canvas.set_width(cw);
            canvas.set_height(ch);
            let ctx = canvas
                .get_context("2d")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
                .ok_or(unavailable)?;
            ctx.draw_image_with_html_video_element_and_dw_and_dh(
                &video, 0.0, 0.0, f64::from(cw), f64::from(ch),
            )
            .map_err(|_| unavailable)?;
            Ok((ctx, cw, ch))
        })();
        let (ctx, cw, ch) = match snapshot {
            Ok(snapshot) => snapshot,
            Err(message) => {
                capture_error.set(Some(message));
                return;
            }
        };
        let st = settings.get_untracked();
        let auto_orient = st.scan_auto_orient_on_import.unwrap_or(true);
        let auto_crop = st.scan_auto_crop_on_import.unwrap_or(true);
        capture_pending.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            yield_browser_paint().await;
            if camera_active.try_get_untracked() != Some(true) {
                return;
            }
            let next_num = pages.with_untracked(|list| list.len()) + 1;
            let raw_frame = ctx
                .get_image_data(0.0, 0.0, f64::from(cw), f64::from(ch))
                .ok()
                .and_then(|pixels| RgbaImage::from_raw(cw, ch, pixels.data().0));
            let item = match raw_frame {
                Some(frame) => {
                    scan_camera_frame(frame, format!("Scan {next_num}"), auto_orient, auto_crop)
                        .await
                        .ok()
                }
                None => None,
            };
            capture_pending.set(false);
            if let Some(item) = item {
                let needs_crop = auto_crop && item.quad.is_none();
                let id = item.id.clone();
                pages.update(|list| list.push(item));
                active_id.set(Some(id));
                if needs_crop {
                    toast.info(format!("Page {next_num} captured. No clear edges found; use Crop to adjust manually."));
                } else {
                    toast.success(format!("Page {next_num} captured."));
                }
            } else {
                capture_error.set(Some("Could not process this capture. Retry or upload an image."));
            }
        });
    };

    let handle_file_list = move |file_list: web_sys::FileList| {
        let len = file_list.length();
        if len == 0 {
            return;
        }
        if is_importing.get_untracked() || busy.get_untracked().is_some() {
            toast.info("Wait for the current transfer to finish, then add more files.");
            return;
        }
        let mut files = Vec::with_capacity(len as usize);
        for i in 0..len {
            if let Some(f) = file_list.get(i) {
                files.push(f);
            }
        }
        let st = settings.get_untracked();
        let auto_orient = st.scan_auto_orient_on_import.unwrap_or(true);
        if auto_orient {
            preload_orient_model();
        }
        let auto_crop = st.scan_auto_crop_on_import.unwrap_or(true);
        let high_q = base_jpeg_quality(&st) >= 92;
        let pdf_import_scale = if high_q { 2.0 } else { 1.6 };
        let pdf_max_edge = if high_q { 2000u32 } else { 1600u32 };
        let pdf_jpeg_q: f64 = if high_q { 0.88 } else { 0.84 };

        if pages.get_untracked().is_empty() {
            if let Some(first) = files.first() {
                let raw_name = first.name();
                let base = raw_name
                    .rsplit_once('.')
                    .map(|(s, _)| s)
                    .unwrap_or(&raw_name);
                let stem = safe_file_name(base);
                if !stem.is_empty() {
                    doc_name.set(stem);
                }
            }
        }

        is_importing.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            let generation = progress_generation
                .try_get_untracked()
                .unwrap_or(0)
                .wrapping_add(1);
            let _ = progress_generation.try_set(generation);
            let total_files = files.len();
            let _ = progress.try_set(Some(ProgressBubbleState {
                kind_import: true,
                format_label: "Document".to_string(),
                message: format!(
                    "Preparing {total_files} file{}…",
                    if total_files == 1 { "" } else { "s" }
                ),
                percent: 6,
                done: false,
            }));
            yield_browser_paint().await;
            let mut last_yield = now_ms();
            let mut last_ui_update = last_yield;
            let import_label = files
                .first()
                .map(|f| f.name())
                .unwrap_or_else(|| format!("{total_files} files"));
            let single_pdf_upload = total_files == 1
                && files.first().is_some_and(|f| {
                    f.name().to_ascii_lowercase().ends_with(".pdf")
                        || f.type_().eq_ignore_ascii_case("application/pdf")
                });
            let bg_job = (!single_pdf_upload).then(|| {
                crate::storage::BgJobGuard::start(
                    "cam_imp",
                    crate::storage::BackgroundJobKind::Import,
                    "Cam Scanner",
                    import_label,
                    total_files,
                )
            });

            let mut added_count = 0usize;
            let mut auto_cropped_count = 0usize;
            let mut image_imported_count = 0usize;
            const IMAGE_BATCH_CHUNK: usize = 4;
            let mut pending_batch: Vec<ScanPageItem> = Vec::with_capacity(10);
            let flush_batch = |batch: &mut Vec<ScanPageItem>| -> bool {
                if batch.is_empty() {
                    return true;
                }
                let mut drained: Vec<ScanPageItem> = batch.drain(..).collect();
                let updated = pages.try_update(|list| {
                    if list.is_empty() {
                        if let Some(first) = drained.first() {
                            let _ = active_id.try_set(Some(first.id.clone()));
                        }
                    }
                    list.append(&mut drained);
                });
                if updated.is_none() {
                    for orphan in &drained {
                        remove_page_jpeg(&orphan.id);
                        revoke_object_url_if_blob(&orphan.thumb_url);
                    }
                    return false;
                }
                true
            };

            let mut aborted_unmounted = false;
            for (fi, file) in files.into_iter().enumerate() {
                if aborted_unmounted {
                    break;
                }
                let fname = file.name();
                let fsize_bytes = file.size();
                let lower = fname.to_ascii_lowercase();
                let ftype = file.type_().to_ascii_lowercase();
                let is_pdf = lower.ends_with(".pdf") || ftype == "application/pdf";
                let is_zip = lower.ends_with(".zip")
                    || ftype == "application/zip"
                    || ftype == "application/x-zip-compressed";

                if is_pdf {
                    // Stream directly from the File via object URL so 50–100MB PDFs do not
                    // allocate and duplicate a full ArrayBuffer on the main thread.
                    if let Ok((handle, num_pages)) = open_raster_pdf_file_document(&file).await {
                        let num = num_pages.max(1);
                        let is_very_large = num >= 50 || fsize_bytes >= 35.0 * 1024.0 * 1024.0;
                        let (eff_edge, eff_q) = if is_very_large {
                            (
                                pdf_max_edge.min(if high_q { 1280 } else { 1120 }),
                                pdf_jpeg_q.min(0.74),
                            )
                        } else if num > 40 {
                            (pdf_max_edge.min(if high_q { 1440 } else { 1280 }), pdf_jpeg_q.min(0.78))
                        } else if num > 20 {
                            (pdf_max_edge.min(if high_q { 1600 } else { 1440 }), pdf_jpeg_q.min(0.82))
                        } else {
                            (pdf_max_edge, pdf_jpeg_q)
                        };
                        let batch_size = if is_very_large { 10 } else { 6 };
                        let page_auto_orient = auto_orient && num <= 40 && !is_very_large;
                        let page_bg_job = crate::storage::BgJobGuard::start(
                            "cam_imp_pdf",
                            crate::storage::BackgroundJobKind::Import,
                            "Cam Scanner",
                            fname.clone(),
                            num as usize,
                        );
                        for p in 1..=num {
                            let hidden = is_tab_hidden();
                            let pct = 10 + (((p as usize) * 84) / (num as usize).max(1)) as u8;
                            let now = now_ms();
                            if p == 1 || p == num || (!hidden && now.saturating_sub(last_ui_update) >= 100) || (hidden && p % 4 == 0) {
                                last_ui_update = now;
                                page_bg_job.update(p as usize);
                                if !hidden || p == 1 || p == num {
                                    let _ = progress.try_set(Some(ProgressBubbleState {
                                        kind_import: true,
                                        format_label: "PDF".to_string(),
                                        message: format!("Importing PDF page {p} of {num}…"),
                                        percent: pct.min(96),
                                        done: false,
                                    }));
                                }
                            }
                            maybe_yield_browser_paint(&mut last_yield).await;
                            if let Ok((jpg, w, h, thumb_url)) = render_pdf_page_for_import(
                                handle,
                                p,
                                pdf_import_scale,
                                eff_edge,
                                eff_q,
                            )
                            .await
                            {
                                if let Some(item) = ingest_rendered_pdf_page(
                                    jpg,
                                    w,
                                    h,
                                    thumb_url,
                                    format!("{fname} p{p}"),
                                    page_auto_orient,
                                )
                                .await
                                {
                                    pending_batch.push(item);
                                    added_count += 1;
                                    let flush_limit = if hidden { batch_size * 3 } else { batch_size };
                                    if added_count == 1 || pending_batch.len() >= flush_limit {
                                        if !flush_batch(&mut pending_batch) {
                                            aborted_unmounted = true;
                                            break;
                                        }
                                        if !hidden {
                                            yield_browser_paint().await;
                                            last_yield = now_ms();
                                        }
                                    }
                                }
                            }
                            if num > 16 && p % 8 == 0 && p < num {
                                cleanup_pdf_document(handle).await;
                            }
                        }
                        close_pdf_document(handle);
                    }
                    if let Some(ref job) = bg_job {
                        job.update(fi + 1);
                    }
                    continue;
                }

                let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                    continue;
                };
                let bytes = js_sys::Uint8Array::new(&ab);
                drop(ab);

                if is_zip {
                    let archive = bytes.to_vec();
                    drop(bytes);
                    if let Ok(mut entries) = list_zip_raw_entries(&archive) {
                        entries.retain(|entry| {
                            let name = entry.name.to_ascii_lowercase();
                            [".pdf", ".jpg", ".jpeg", ".png", ".webp", ".bmp"]
                                .iter()
                                .any(|ext| name.ends_with(*ext))
                        });
                        entries.sort_by(|a, b| a.name.cmp(&b.name));
                        let total_z = entries.len().max(1);
                        for (zi, entry) in entries.into_iter().enumerate() {
                            if aborted_unmounted {
                                break;
                            }
                            maybe_yield_browser_paint(&mut last_yield).await;
                            let Some(entry_bytes) = entry.read() else {
                                continue;
                            };
                            let short = entry.name.rsplit('/').next().unwrap_or(&entry.name).to_string();
                            let pct = 10 + (((zi + 1) * 85) / total_z) as u8;
                            if short.to_ascii_lowercase().ends_with(".pdf") {
                                let entry_len = entry_bytes.len();
                                let data = js_sys::Uint8Array::from(entry_bytes.as_slice());
                                drop(entry_bytes);
                                if let Ok((handle, num_pages)) = open_raster_pdf_document(data).await {
                                    let num = num_pages.max(1);
                                    let is_very_large = num >= 50 || entry_len >= 35 * 1024 * 1024;
                                    let (eff_edge, eff_q) = if is_very_large {
                                        (
                                            pdf_max_edge.min(if high_q { 1280 } else { 1120 }),
                                            pdf_jpeg_q.min(0.74),
                                        )
                                    } else if num > 40 {
                                        (pdf_max_edge.min(if high_q { 1440 } else { 1280 }), pdf_jpeg_q.min(0.78))
                                    } else if num > 20 {
                                        (pdf_max_edge.min(if high_q { 1600 } else { 1440 }), pdf_jpeg_q.min(0.82))
                                    } else {
                                        (pdf_max_edge, pdf_jpeg_q)
                                    };
                                    let batch_size = if is_very_large { 10 } else { 6 };
                                    let page_auto_orient = auto_orient && num <= 40 && !is_very_large;
                                    for p in 1..=num {
                                        let now = now_ms();
                                        if p == 1 || p == num || now.saturating_sub(last_ui_update) >= 100 {
                                            last_ui_update = now;
                                            let _ = progress.try_set(Some(ProgressBubbleState {
                                                kind_import: true,
                                                format_label: "ZIP".to_string(),
                                                message: format!("Importing {short} · page {p}/{num}…"),
                                                percent: pct.min(96),
                                                done: false,
                                            }));
                                        }
                                        maybe_yield_browser_paint(&mut last_yield).await;
                                        if let Ok((jpg, w, h, thumb_url)) =
                                            render_pdf_page_for_import(
                                                handle,
                                                p,
                                                pdf_import_scale,
                                                eff_edge,
                                                eff_q,
                                            )
                                            .await
                                        {
                                            if let Some(item) = ingest_rendered_pdf_page(
                                                jpg,
                                                w,
                                                h,
                                                thumb_url,
                                                format!("{short} · Page {p}"),
                                                page_auto_orient,
                                            )
                                            .await
                                            {
                                                pending_batch.push(item);
                                                added_count += 1;
                                                if added_count == 1 || pending_batch.len() >= batch_size {
                                                    if !flush_batch(&mut pending_batch) {
                                                        aborted_unmounted = true;
                                                        break;
                                                    }
                                                    yield_browser_paint().await;
                                                    last_yield = now_ms();
                                                }
                                            }
                                        }
                                        if num > 16 && p % 8 == 0 && p < num {
                                            cleanup_pdf_document(handle).await;
                                        }
                                    }
                                    close_pdf_document(handle);
                                }
                            } else {
                                let _ = progress.try_set(Some(ProgressBubbleState {
                                    kind_import: true,
                                    format_label: "ZIP".to_string(),
                                    message: format!("Importing {short} ({}/{total_z})…", zi + 1),
                                    percent: pct.min(96),
                                    done: false,
                                }));
                                maybe_yield_browser_paint(&mut last_yield).await;
                                if let Some(item) = ingest_raw_page_bytes(
                                    entry_bytes,
                                    short,
                                    auto_orient,
                                    auto_crop,
                                    false,
                                )
                                .await
                                {
                                    image_imported_count += 1;
                                    if item.quad.is_some() {
                                        auto_cropped_count += 1;
                                    }
                                    pending_batch.push(item);
                                    added_count += 1;
                                    if added_count == 1 || pending_batch.len() >= IMAGE_BATCH_CHUNK {
                                        if !flush_batch(&mut pending_batch) {
                                            aborted_unmounted = true;
                                            break;
                                        }
                                        yield_browser_paint().await;
                                        last_yield = now_ms();
                                    }
                                }
                            }
                        }
                    }
                    if let Some(ref job) = bg_job {
                        job.update(fi + 1);
                    }
                } else {
                    let raw_bytes = bytes.to_vec();
                    drop(bytes);
                    let hidden = is_tab_hidden();
                    let pct = 12 + (((fi + 1) * 82) / total_files.max(1)) as u8;
                    let now = now_ms();
                    if fi == 0
                        || fi + 1 == total_files
                        || (!hidden && now.saturating_sub(last_ui_update) >= 90)
                        || (hidden && (fi + 1) % IMAGE_BATCH_CHUNK == 0)
                    {
                        last_ui_update = now;
                        if !hidden || fi == 0 || fi + 1 == total_files {
                            let _ = progress.try_set(Some(ProgressBubbleState {
                                kind_import: true,
                                format_label: "Image".to_string(),
                                message: format!("Analyzing & cropping {} of {total_files}…", fi + 1),
                                percent: pct.min(96),
                                done: false,
                            }));
                        }
                    }
                    // Yield via MessageChannel on every file in large batches so intermediate
                    // allocations settle and background tabs never starve.
                    if total_files > IMAGE_BATCH_CHUNK {
                        yield_browser_paint().await;
                        last_yield = now_ms();
                    } else {
                        maybe_yield_browser_paint(&mut last_yield).await;
                    }
                    let base_name = fname
                        .rsplit_once('.')
                        .map(|(s, _)| s.to_string())
                        .unwrap_or(fname);
                    if let Some(item) =
                        ingest_raw_page_bytes(raw_bytes, base_name, auto_orient, auto_crop, false).await
                    {
                        image_imported_count += 1;
                        if item.quad.is_some() {
                            auto_cropped_count += 1;
                        }
                        pending_batch.push(item);
                        added_count += 1;
                        if added_count == 1 || pending_batch.len() >= IMAGE_BATCH_CHUNK {
                            if !flush_batch(&mut pending_batch) {
                                aborted_unmounted = true;
                                break;
                            }
                            yield_browser_paint().await;
                            last_yield = now_ms();
                        }
                    }
                    if let Some(ref job) = bg_job {
                        job.update(fi + 1);
                    }
                }
            }

            let _ = flush_batch(&mut pending_batch);
            let _ = is_importing.try_set(false);
            let _ = camera_active.try_set(false);
            let _ = progress.try_set(Some(ProgressBubbleState {
                kind_import: true,
                format_label: "Document".to_string(),
                message: format!(
                    "{added_count} page{} ready to edit",
                    if added_count == 1 { "" } else { "s" }
                ),
                percent: 100,
                done: true,
            }));
            if !aborted_unmounted {
                if added_count > 0 {
                    if auto_crop && image_imported_count > 1 {
                        toast.success(format!(
                            "Added {added_count} pages ({auto_cropped_count} of {image_imported_count} auto-cropped)."
                        ));
                    } else {
                        toast.success(format!(
                            "Added {added_count} page{}.",
                            if added_count == 1 { "" } else { "s" }
                        ));
                    }
                } else {
                    toast.error("Please choose valid image files or a PDF.");
                }
            }
            if let Some(win) = web_sys::window() {
                let cb = Closure::once_into_js(move || {
                    if progress_generation.try_get_untracked() == Some(generation) {
                        let _ = progress.try_set(None);
                    }
                });
                let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.unchecked_ref(),
                    1200,
                );
            }
        });
    };

    Effect::new(move |_| {
        if current_screen.get() != ScannerScreen::Editor
            || crop_mode.get()
            || erase_mode.get()
            || is_importing.get()
            || io_busy.get()
        {
            return;
        }
        if drawer_layout.get() && !sheet_open.get() {
            return;
        }
        let Some(page) = active_page.get() else {
            return;
        };
        let geom_key = format!("{}|{}|{}", page.id, page.rotation, quad_key(page.quad));
        if filter_thumbs_key.get_untracked() == geom_key && !filter_thumbs.get_untracked().is_empty()
        {
            return;
        }
        if filter_thumbs_page_id.get_untracked() != page.id {
            filter_thumbs_page_id.set(page.id.clone());
            filter_thumbs.update(|map| {
                for url in map.values() {
                    revoke_object_url_if_blob(url);
                }
                map.clear();
            });
        }
        filter_thumbs_key.set(geom_key);
        let next_thumbs = render_filter_thumbnails(&page);
        filter_thumbs.update(|map| {
            for url in map.values() {
                revoke_object_url_if_blob(url);
            }
            *map = next_thumbs;
        });
    });

    // 2. Two-tier interactive preview canvas effect (`720px` instant interactive -> `1200px` crisp debounced upgrade)
    Effect::new(move |_| {
        // Track BOTH `preview_canvas_ref` AND `active_page` + `crop_mode` + `current_screen`
        // so mounting the canvas or changing any filter/adjustment/crop/rotation ALWAYS paints immediately!
        let canvas_opt = preview_canvas_ref.get();
        let screen = current_screen.get();
        let show_raw = crop_mode.get();
        let Some(page) = active_page.get() else {
            cached_live_rgba.set(None);
            cached_live_max_edge.set(0);
            last_rendered_sig.set(String::new());
            return;
        };
        if screen != ScannerScreen::Editor {
            return;
        }
        let Some(canvas) = canvas_opt else {
            return;
        };

        let sig = format!("{}|raw={show_raw}", page_render_sig(&page));
        let in_cleanup = erase_mode.get_untracked() && !show_raw;
        let target_edge = if in_cleanup && page.width.max(page.height) > 720 {
            1200
        } else {
            720
        };

        let processing_io = is_importing.get() || io_busy.get();
        let preview_current = last_rendered_sig.get_untracked() == sig
            && canvas.width() > 0
            && (cached_live_max_edge.get_untracked() >= target_edge
                || page.width.max(page.height) <= 720);

        // Cancel any pending HQ upgrade timer
        if let Some(win) = web_sys::window() {
            if let Some(tid) = preview_hq_timer.get_untracked() {
                win.clear_timeout_with_handle(tid);
                preview_hq_timer.set(None);
            }
        }

        if !preview_current {
            if let Ok((rgba, pre_erase, w, h)) =
                render_scan_page_rgba_cached(&page, show_raw, target_edge, decoded_source_cache)
            {
                paint_rgba_to_canvas(&canvas, &rgba, w, h);
                cached_live_rgba.set(Some((rgba, pre_erase, w, h)));
                cached_live_max_edge.set(target_edge);
                last_rendered_sig.set(sig.clone());
            }
        }

        if !processing_io
            && target_edge < 1200
            && cached_live_max_edge.get_untracked() < 1200
            && page.width.max(page.height) > 720
        {
            if let Some(win) = web_sys::window() {
                let page_hq = page.clone();
                let sig_hq = sig;
                let cb = Closure::once_into_js(move || {
                    preview_hq_timer.set(None);
                    if last_rendered_sig.get_untracked() != sig_hq {
                        return;
                    }
                    if stroke_draft.get_untracked().is_some()
                        || is_importing.get_untracked()
                        || io_busy.get_untracked()
                    {
                        return;
                    }
                    if let Some(c) = preview_canvas_ref.get_untracked() {
                        if let Ok((rgba, pre_erase, w, h)) = render_scan_page_rgba_cached(
                            &page_hq,
                            show_raw,
                            1200,
                            decoded_source_cache,
                        ) {
                            paint_rgba_to_canvas(&c, &rgba, w, h);
                            cached_live_rgba.set(Some((rgba, pre_erase, w, h)));
                            cached_live_max_edge.set(1200);
                        }
                    }
                });
                if let Ok(tid) =
                    win.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 240)
                {
                    preview_hq_timer.set(Some(tid));
                }
            }
        }
    });

    // 3. Lazy processed thumbnails effect (`useProcessedThumbs.ts` port — cropped + filtered + adjusted + erased!)
    Effect::new(move |_| {
        let screen = current_screen.get();
        let in_subtool = screen == ScannerScreen::Editor && (erase_mode.get() || crop_mode.get());
        let processing_io = is_importing.get() || io_busy.get();
        let snapshot = pages.get();
        let my_gen = thumbs_generation.get_untracked().wrapping_add(1);
        thumbs_generation.set(my_gen);
        if let Some(win) = web_sys::window() {
            if let Some(tid) = thumbs_debounce_timer.get_untracked() {
                win.clear_timeout_with_handle(tid);
                thumbs_debounce_timer.set(None);
            }
            if snapshot.is_empty() {
                processed_thumbs.update(|map| {
                    for (_, url) in map.values() {
                        revoke_object_url_if_blob(url);
                    }
                    map.clear();
                });
                return;
            }
            if in_subtool || processing_io {
                return;
            }
            let cb = Closure::once_into_js(move || {
                let _ = thumbs_debounce_timer.try_set(None);
                wasm_bindgen_futures::spawn_local(async move {
                    if thumbs_generation.try_get_untracked() != Some(my_gen) {
                        return;
                    }
                    let current_ids: std::collections::HashSet<String> =
                        snapshot.iter().map(|p| p.id.clone()).collect();
                    if processed_thumbs
                        .try_update(|map| {
                            map.retain(|k, (_, url)| {
                                let keep = current_ids.contains(k);
                                if !keep {
                                    revoke_object_url_if_blob(url);
                                }
                                keep
                            });
                        })
                        .is_none()
                    {
                        return;
                    }
                    for p in snapshot {
                        if thumbs_generation.try_get_untracked() != Some(my_gen)
                            || is_importing.try_get_untracked() == Some(true)
                            || io_busy.try_get_untracked() == Some(true)
                        {
                            return;
                        }
                        let sig = page_render_sig(&p);
                        let already_current = processed_thumbs
                            .try_with_untracked(|map| map.get(&p.id).map(|(s, _)| s == &sig).unwrap_or(false))
                            .unwrap_or(true);
                        if already_current {
                            continue;
                        }
                        // Skip re-rendering thumbnails for untouched Original pages: `p.thumb_url` is already exact.
                        let uncropped = match p.quad {
                            Some(ref q) => same_quad(q, &FULL_IMAGE_QUAD) || !is_sane_quad(q),
                            None => true,
                        };
                        if (p.rotation % 360) == 0
                            && uncropped
                            && p.filter == ScanFilterId::Original
                            && p.adj.brightness.abs() < 1e-4
                            && p.adj.contrast.abs() < 1e-4
                            && p.adj.sharpen.abs() < 1e-4
                            && p.adj.saturation.abs() < 1e-4
                            && p.eraser.is_empty()
                        {
                            continue;
                        }
                        let live_sig = format!("{sig}|raw=false");
                        let fast_thumb = if last_rendered_sig.try_get_untracked().as_deref() == Some(live_sig.as_str()) {
                            cached_live_rgba
                                .try_with_untracked(|slot| {
                                    slot.as_ref().map(|(rgba, _, w, h)| {
                                        let sc = (200.0 / ((*w).max(*h).max(1) as f32)).min(1.0);
                                        resize_rgba_smooth(rgba, *w, *h, sc)
                                    })
                                })
                                .flatten()
                        } else {
                            None
                        };
                        let thumb_rgba = fast_thumb.or_else(|| {
                            render_scan_page_rgba_export(&p, 200).ok()
                        });
                        if let Some((rgba, w, h)) = thumb_rgba {
                            if let Ok(jpg) = encode_rgba_jpeg(&rgba, w, h, 76) {
                                let url = create_jpeg_object_url(&jpg);
                                let inserted = processed_thumbs.try_update(|map| {
                                    if let Some((_, old_url)) = map.insert(p.id.clone(), (sig, url.clone())) {
                                        revoke_object_url_if_blob(&old_url);
                                    }
                                });
                                if inserted.is_none() {
                                    revoke_object_url_if_blob(&url);
                                    return;
                                }
                            }
                        }
                        yield_browser_paint().await;
                    }
                });
            });
            if let Ok(tid) =
                win.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 240)
            {
                thumbs_debounce_timer.set(Some(tid));
            }
        }
    });

    // 3b. Async Arranging selected-page preview (renders off the reactive view closure with ObjectURL revocation)
    Effect::new(move |_| {
        if current_screen.get() != ScannerScreen::Arranging {
            return;
        }
        let sel = pages.with(|list| {
            let target = arrange_selected_id.get();
            target
                .as_deref()
                .and_then(|id| list.iter().find(|p| p.id == id).cloned())
                .or_else(|| list.first().cloned())
        });
        let Some(sel_page) = sel else {
            arrange_preview_url.update(|slot| {
                if let Some((_, old)) = slot.take() {
                    revoke_object_url_if_blob(&old);
                }
            });
            return;
        };
        let sig = page_render_sig(&sel_page);
        let already_ready = arrange_preview_url
            .with_untracked(|slot| slot.as_ref().is_some_and(|(s, _)| s == &sig));
        if already_ready {
            return;
        }
        let gen = arrange_preview_gen.get_untracked().wrapping_add(1);
        arrange_preview_gen.set(gen);
        wasm_bindgen_futures::spawn_local(async move {
            yield_browser_paint().await;
            if arrange_preview_gen.get_untracked() != gen {
                return;
            }
            if let Some(url) = render_scan_page_rgba_export(&sel_page, 840)
                .ok()
                .and_then(|(rgba, w, h)| encode_rgba_jpeg(&rgba, w, h, 84).ok())
                .map(|jpg| create_jpeg_object_url(&jpg))
            {
                if arrange_preview_gen.get_untracked() != gen {
                    revoke_object_url_if_blob(&url);
                    return;
                }
                arrange_preview_url.update(|slot| {
                    if let Some((_, old)) = slot.replace((sig, url)) {
                        revoke_object_url_if_blob(&old);
                    }
                });
            }
        });
    });

    // 4. Apply Clean-up zoom + pan transform directly onto `<canvas>` (`CamScanner.tsx` lines 1183–1192)
    let apply_canvas_zoom_transform = move || {
        let z = if erase_mode.get_untracked() {
            zoom_pct.get_untracked()
        } else {
            1.0
        };
        let (px, py) = if erase_mode.get_untracked() {
            pan_xy.get_untracked()
        } else {
            (0.0, 0.0)
        };
        if let Some(canvas) = preview_canvas_ref.get_untracked() {
            if let Ok(el) = canvas.dyn_into::<web_sys::HtmlElement>() {
                let style = el.style();
                let _ = style.set_property("transform-origin", "center center");
                if (z - 1.0).abs() < 0.005 && px.abs() < 0.5 && py.abs() < 0.5 {
                    let _ = style.remove_property("transform");
                } else {
                    let _ = style.set_property(
                        "transform",
                        &format!("translate({px:.1}px, {py:.1}px) scale({z:.4})"),
                    );
                }
            }
        }
    };

    let clamp_pan = move || {
        let Some(canvas) = preview_canvas_ref.get_untracked() else {
            return;
        };
        let Some(frame) = canvas.parent_element() else {
            return;
        };
        let z = zoom_pct.get_untracked();
        let cw = canvas.client_width() as f32;
        let ch = canvas.client_height() as f32;
        let fw = frame.client_width() as f32;
        let fh = frame.client_height() as f32;
        let max_x = ((cw * z - fw) * 0.5).max(0.0);
        let max_y = ((ch * z - fh) * 0.5).max(0.0);
        pan_xy.update(|(x, y)| {
            *x = x.clamp(-max_x, max_x);
            *y = y.clamp(-max_y, max_y);
        });
    };

    let reset_zoom_transform = move || {
        zoom_pct.set(1.0);
        pan_xy.set((0.0, 0.0));
        pinch_gesture.set(None);
        pan_drag_gesture.set(None);
        draw_blocked.set(false);
        active_pointers.update(|m| m.clear());
        apply_canvas_zoom_transform();
    };

    // Anchor zoom around `(client_x, client_y)` (`zoomAtPoint` in `CamScanner.tsx` lines 1200–1216)
    let zoom_at_point = move |client_x: f32, client_y: f32, z_next: f32| {
        let Some(canvas) = preview_canvas_ref.get_untracked() else {
            return;
        };
        let z0 = zoom_pct.get_untracked().max(1.0);
        let z = z_next.clamp(1.0, 8.0);
        let el: &web_sys::Element = &canvas;
        let rect = el.get_bounding_client_rect();
        let (old_px, old_py) = pan_xy.get_untracked();
        let base_cx = (rect.left() as f32) + (rect.width() as f32) * 0.5 - old_px;
        let base_cy = (rect.top() as f32) + (rect.height() as f32) * 0.5 - old_py;
        let qx = (client_x - base_cx - old_px) / z0;
        let qy = (client_y - base_cy - old_py) / z0;
        zoom_pct.set(z);
        if (z - 1.0).abs() < 0.001 {
            pan_xy.set((0.0, 0.0));
        } else {
            pan_xy.set((client_x - base_cx - qx * z, client_y - base_cy - qy * z));
        }
        clamp_pan();
        apply_canvas_zoom_transform();
    };

    let zoom_step = move |factor: f32| {
        let Some(canvas) = preview_canvas_ref.get_untracked() else {
            return;
        };
        let el: &web_sys::Element = &canvas;
        let rect = el.get_bounding_client_rect();
        let cx = (rect.left() + rect.width() * 0.5) as f32;
        let cy = (rect.top() + rect.height() * 0.5) as f32;
        zoom_at_point(cx, cy, zoom_pct.get_untracked() * factor);
    };

    Effect::new(move |_| {
        if !erase_mode.get() {
            reset_zoom_transform();
        }
    });

    let rotate_active = move |cw_steps: i32| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        push_history(None);
        let delta_deg = match cw_steps.rem_euclid(4) {
            1 => 90u16,
            2 => 180u16,
            3 => 270u16,
            _ => 0u16,
        };
        let next_rot = (cur.rotation + delta_deg) % 360;
        let next_quad = cur.quad.map(|q| rotate_quad(&q, cw_steps));
        let next_auto = cur.auto_detected_quad.map(|q| rotate_quad(&q, cw_steps));
        let next_strokes = rotate_erase_strokes(&cur.eraser, cw_steps);
        if crop_mode.get_untracked() {
            crop_draft.update(|q| *q = rotate_quad(q, cw_steps));
            snapped_corner.set(None);
            snap_lock.set(None);
        }
        erase_redo_stacks.update(|map| {
            if let Some(stack) = map.get_mut(&cur.id) {
                *stack = rotate_erase_strokes(stack, cw_steps);
            }
        });
        pages.update(|list| {
            if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                item.rotation = next_rot;
                item.quad = next_quad;
                item.auto_detected_quad = next_auto;
                item.eraser = next_strokes;
            }
        });
    };

    let auto_orient_active = move |_| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        if busy.get_untracked().is_some() {
            return;
        }
        wasm_bindgen_futures::spawn_local(async move {
            busy.set(Some("Detecting orientation…".to_string()));
            yield_browser_paint().await;
            let cur_jpeg = cur.jpeg_bytes();
            if let Ok((rgba, w, h)) = decode_rotated_rgba(&cur_jpeg, cur.rotation, 1000) {
                drop(cur_jpeg);
                let (angle, reason, _) = detect_rgba_orientation_smart(&rgba, w, h).await;
                match angle {
                    90 => {
                        rotate_active(1);
                        toast.success(format!("Rotated 90° upright · {reason}"));
                    }
                    180 => {
                        rotate_active(2);
                        toast.success(format!("Rotated 180° upright · {reason}"));
                    }
                    270 => {
                        rotate_active(-1);
                        toast.success(format!("Rotated 270° upright · {reason}"));
                    }
                    _ => {
                        toast.success("Document is already in upright orientation.");
                    }
                }
            }
            busy.set(None);
        });
    };

    let auto_crop_active = move |_| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        if busy.get_untracked().is_some() {
            return;
        }
        busy.set(Some("Detecting page edges…".to_string()));
        let detected = detect_crop_for_page(&cur);
        busy.set(None);
        if let Some(quad) = detected {
            push_history(None);
            pages.update(|list| {
                if let Some(item) = list.iter_mut().find(|item| item.id == cur.id) {
                    item.quad = Some(quad);
                    item.auto_detected_quad = Some(quad);
                }
            });
            toast.success("Page auto-cropped.");
        } else {
            toast.info("No clear page edges found. Open Crop to set them manually.");
        }
    };

    let auto_orient_all = move |_| {
        let snapshot = pages.get_untracked();
        if snapshot.is_empty() || busy.get_untracked().is_some() {
            return;
        }
        let pre_snapshot = ScannerHistorySnapshot {
            pages: snapshot.clone(),
            active_id: active_id.get_untracked(),
        };
        wasm_bindgen_futures::spawn_local(async move {
            let total = snapshot.len();
            let _ = busy.try_set(Some(format!("Analyzing {total} pages…")));
            yield_browser_paint().await;
            let mut rotated_count = 0usize;
            let mut history_pushed = false;
            for (idx, p) in snapshot.iter().enumerate() {
                let _ = busy.try_set(Some(format!("Orienting page {} of {total}…", idx + 1)));
                yield_browser_paint().await;
                let p_jpeg = p.jpeg_bytes();
                if let Ok((rgba, w, h)) = decode_rotated_rgba(&p_jpeg, p.rotation, 1000) {
                    drop(p_jpeg);
                    let (angle, _, _) = detect_rgba_orientation_smart(&rgba, w, h).await;
                    let steps = match angle {
                        90 => 1,
                        180 => 2,
                        270 => -1,
                        _ => 0,
                    };
                    if steps != 0 {
                        if !history_pushed {
                            push_history_snapshot(pre_snapshot.clone());
                            history_pushed = true;
                        }
                        rotated_count += 1;
                        let next_rot = (p.rotation + angle) % 360;
                        let next_quad = p.quad.map(|q| rotate_quad(&q, steps));
                        let next_auto = p.auto_detected_quad.map(|q| rotate_quad(&q, steps));
                        let next_eraser = rotate_erase_strokes(&p.eraser, steps);
                        let pid = p.id.clone();
                        let _ = erase_redo_stacks.try_update(|map| {
                            if let Some(stack) = map.get_mut(&pid) {
                                *stack = rotate_erase_strokes(stack, steps);
                            }
                        });
                        if pages
                            .try_update(|list| {
                                if let Some(item) = list.iter_mut().find(|x| x.id == pid) {
                                    item.rotation = next_rot;
                                    item.quad = next_quad;
                                    item.auto_detected_quad = next_auto;
                                    item.eraser = next_eraser;
                                }
                            })
                            .is_none()
                        {
                            return;
                        }
                    }
                }
            }
            let _ = busy.try_set(None);
            if rotated_count > 0 {
                toast.success(format!(
                    "Auto-oriented {rotated_count} page{}.",
                    if rotated_count == 1 { "" } else { "s" }
                ));
            } else {
                toast.success("All pages are already in upright orientation.");
            }
        });
    };

    // 1:1 port of `autoCropAllPages` (`CamScanner.tsx` lines 2212–2268): protects `crop_revision > 0` manual crops!
    let auto_crop_all = move || {
        let snapshot = pages.get_untracked();
        if snapshot.is_empty() || busy.get_untracked().is_some() {
            return;
        }
        let pre_snapshot = ScannerHistorySnapshot {
            pages: snapshot.clone(),
            active_id: active_id.get_untracked(),
        };
        wasm_bindgen_futures::spawn_local(async move {
            let total = snapshot.len();
            let generation = progress_generation
                .try_get_untracked()
                .unwrap_or(0)
                .wrapping_add(1);
            let _ = progress_generation.try_set(generation);
            let bg_job = crate::storage::BgJobGuard::start(
                "cam_crop_all",
                crate::storage::BackgroundJobKind::Import,
                "Cam Scanner",
                format!("Auto-crop {total} pages"),
                total,
            );
            let _ = busy.try_set(Some(format!("Detecting page edges 1 of {total}…")));
            let mut cropped = 0usize;
            let mut kept_manual = 0usize;
            let mut history_pushed = false;
            let mut last_ui_update = now_ms();
            for (idx, p) in snapshot.iter().enumerate() {
                if p.crop_revision > 0 {
                    kept_manual += 1;
                    bg_job.update(idx + 1);
                    continue;
                }
                let hidden = is_tab_hidden();
                let pct = 8 + (((idx + 1) * 88) / total.max(1)) as u8;
                let now = now_ms();
                if idx == 0
                    || idx + 1 == total
                    || (!hidden && now.saturating_sub(last_ui_update) >= 90)
                    || (hidden && (idx + 1) % 4 == 0)
                {
                    last_ui_update = now;
                    bg_job.update(idx + 1);
                    if !hidden || idx == 0 || idx + 1 == total {
                        let _ = busy.try_set(Some(format!(
                            "Detecting page edges {} of {total}…",
                            idx + 1
                        )));
                        let _ = progress.try_set(Some(ProgressBubbleState {
                            kind_import: true,
                            format_label: "Auto-crop".to_string(),
                            message: format!("Detecting edges on page {} of {total}…", idx + 1),
                            percent: pct.min(98),
                            done: false,
                        }));
                    }
                }
                yield_browser_paint().await;
                if let Some(quad) = detect_crop_for_page(p) {
                    if !history_pushed {
                        push_history_snapshot(pre_snapshot.clone());
                        history_pushed = true;
                    }
                    let mut applied = false;
                    let updated = pages.try_update(|list| {
                        if let Some(item) = list.iter_mut().find(|item| {
                            item.id == p.id && item.rotation == p.rotation && item.crop_revision == 0
                        }) {
                            item.quad = Some(quad);
                            item.auto_detected_quad = Some(quad);
                            applied = true;
                        }
                    });
                    if updated.is_none() {
                        return;
                    }
                    if applied {
                        cropped += 1;
                        if crop_mode.try_get_untracked() == Some(true)
                            && active_id.try_get_untracked().flatten().as_ref() == Some(&p.id)
                            && crop_manual.try_get_untracked() == Some(false)
                            && crop_drag.try_get_untracked().flatten().is_none()
                        {
                            let _ = crop_draft.try_set(quad);
                        }
                    }
                }
            }
            let _ = busy.try_set(None);
            let _ = progress.try_set(Some(ProgressBubbleState {
                kind_import: true,
                format_label: "Auto-crop".to_string(),
                message: format!("Auto-cropped {cropped} of {total} page(s)."),
                percent: 100,
                done: true,
            }));
            if cropped > 0 {
                let extra = if kept_manual > 0 {
                    format!(
                        " {kept_manual} hand-cropped page{} kept.",
                        if kept_manual == 1 { "" } else { "s" }
                    )
                } else {
                    String::new()
                };
                toast.success(format!(
                    "Auto-cropped {cropped} of {total} page{}.{extra}",
                    if total == 1 { "" } else { "s" }
                ));
            } else if kept_manual == total {
                toast.info("All pages already have a crop you set by hand.");
            } else {
                toast.info("No clear page edges found. Open Crop to set them manually.");
            }
            if let Some(win) = web_sys::window() {
                let cb = Closure::once_into_js(move || {
                    if progress_generation.try_get_untracked() == Some(generation) {
                        let _ = progress.try_set(None);
                    }
                });
                let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.unchecked_ref(),
                    1300,
                );
            }
        });
    };

    // Turning an auto setting ON in Settings applies it immediately to loaded pages (`CamScanner.tsx` lines 2272–2289)
    let prev_auto_flags = RwSignal::new({
        let s = settings.get_untracked();
        (
            s.scan_auto_orient_on_import.unwrap_or(true),
            s.scan_auto_crop_on_import.unwrap_or(true),
        )
    });
    Effect::new(move |_| {
        let s = settings.get();
        let next_orient = s.scan_auto_orient_on_import.unwrap_or(true);
        let next_crop = s.scan_auto_crop_on_import.unwrap_or(true);
        let (prev_o, prev_c) = prev_auto_flags.get_untracked();
        prev_auto_flags.set((next_orient, next_crop));
        if pages.with_untracked(|p| p.is_empty()) {
            return;
        }
        if next_orient && !prev_o {
            auto_orient_all(web_sys::MouseEvent::new("click").unwrap());
        }
        if next_crop && !prev_c {
            auto_crop_all();
        }
    });

    let cancel_erase_raf = move || {
        if let Some(raf) = stroke_raf_id.get_untracked() {
            if let Some(win) = web_sys::window() {
                let _ = win.cancel_animation_frame(raf);
            }
            stroke_raf_id.set(None);
        }
    };

    let hide_erase_ring = move || {
        if let Some(ring) = erase_ring_ref.get_untracked() {
            if let Some(ring_el) = ring.dyn_ref::<web_sys::HtmlElement>() {
                let _ = ring_el.style().set_property("opacity", "0");
            }
        }
    };

    let cancel_in_progress_stroke = move || {
        cancel_erase_raf();
        stroke_pending_pts.update_untracked(|pts| pts.clear());
        stroke_draft.set(None);
        let mut snapshot = None;
        pre_stroke_snapshot.update_untracked(|slot| snapshot = slot.take());
        if let Some(snap_rgba) = snapshot {
            cached_live_rgba.update_untracked(|slot| {
                if let Some((rgba, _, w, h)) = slot {
                    if snap_rgba.len() == rgba.len() {
                        *rgba = snap_rgba;
                        if let Some(canvas) = preview_canvas_ref.get_untracked() {
                            paint_rgba_to_canvas(&canvas, rgba, *w, *h);
                        }
                    }
                }
            });
        }
    };

    let undo_erase_action = move || {
        cancel_in_progress_stroke();
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        let mut popped = None;
        let mut remaining = Vec::new();
        let mut next_sig = None;
        pages.update(|list| {
            if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                popped = item.eraser.pop();
                if popped.is_some() {
                    remaining = item.eraser.clone();
                    next_sig = Some(format!("{}|raw=false", page_render_sig(item)));
                }
            }
        });
        if let Some(st) = popped {
            if let Some(sig) = next_sig {
                let mut painted = false;
                if !crop_mode.get_untracked() {
                    cached_live_rgba.update_untracked(|slot| {
                        if let Some((rgba, pre_erase, w, h)) = slot {
                            if rgba.len() == pre_erase.len() {
                                rgba.copy_from_slice(pre_erase);
                                if !remaining.is_empty() {
                                    apply_erase_strokes_rgba(
                                        rgba,
                                        Some(pre_erase),
                                        *w as usize,
                                        *h as usize,
                                        &remaining,
                                    );
                                }
                                if let Some(canvas) = preview_canvas_ref.get_untracked() {
                                    paint_rgba_to_canvas(&canvas, rgba, *w, *h);
                                    painted = true;
                                }
                            }
                        }
                    });
                }
                if painted {
                    last_rendered_sig.set(sig);
                }
            }
            erase_redo_stacks.update(|map| {
                map.entry(cur.id).or_default().push(st);
            });
        }
    };

    let redo_erase_action = move || {
        cancel_in_progress_stroke();
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        let mut restored = None;
        erase_redo_stacks.update(|map| {
            if let Some(stack) = map.get_mut(&cur.id) {
                restored = stack.pop();
            }
        });
        if let Some(st) = restored {
            let st_apply = st.clone();
            let mut next_sig = None;
            pages.update(|list| {
                if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                    item.eraser.push(st);
                    next_sig = Some(format!("{}|raw=false", page_render_sig(item)));
                }
            });
            if let Some(sig) = next_sig {
                let mut painted = false;
                if !crop_mode.get_untracked() {
                    cached_live_rgba.update_untracked(|slot| {
                        if let Some((rgba, pre_erase, w, h)) = slot {
                            apply_erase_strokes_rgba(
                                rgba,
                                Some(pre_erase),
                                *w as usize,
                                *h as usize,
                                &[st_apply],
                            );
                            if let Some(canvas) = preview_canvas_ref.get_untracked() {
                                paint_rgba_to_canvas(&canvas, rgba, *w, *h);
                                painted = true;
                            }
                        }
                    });
                }
                if painted {
                    last_rendered_sig.set(sig);
                }
            }
        }
    };

    let move_page_to = move |from: usize, to: usize| {
        let can_move = pages.with_untracked(|list| from < list.len() && to < list.len() && from != to);
        if !can_move {
            return;
        }
        push_history(None);
        pages.update(|list| {
            if from < list.len() && to < list.len() && from != to {
                let item = list.remove(from);
                list.insert(to, item);
            }
        });
    };

    // Wire SettingsModal custom events + Escape + Ctrl+Z/Y in erase mode + window resize + pointer sort + beforeunload
    if let Some(win) = web_sys::window() {
        let on_orient_all = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
            auto_orient_all(web_sys::MouseEvent::new("click").unwrap());
        });
        let on_crop_all = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
            auto_crop_all();
        });
        let on_keydown = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |ev: web_sys::KeyboardEvent| {
                // Desktop Undo / Redo (`Ctrl/Cmd+Z`, `Ctrl+Y`, `Ctrl/Cmd+Shift+Z`) — ignore when
                // typing in text inputs, textareas, selects, or contenteditable regions.
                if (ev.ctrl_key() || ev.meta_key()) && !ev.alt_key() && !is_editable_keyboard_target(&ev) {
                    let k = ev.key().to_ascii_lowercase();
                    if k == "z" || k == "y" {
                        if erase_mode.get_untracked() {
                            ev.prevent_default();
                            if k == "y" || ev.shift_key() {
                                redo_erase_action();
                            } else {
                                undo_erase_action();
                            }
                            return;
                        }
                        if !crop_mode.get_untracked()
                            && !camera_active.get_untracked()
                            && !is_importing.get_untracked()
                            && busy.get_untracked().is_none()
                        {
                            let is_redo = k == "y" || ev.shift_key();
                            let has_entry = if is_redo {
                                redo_stack.with_untracked(|s| !s.is_empty())
                            } else {
                                undo_stack.with_untracked(|s| !s.is_empty())
                            };
                            if has_entry {
                                ev.prevent_default();
                                if is_redo {
                                    redo_doc_action();
                                } else {
                                    undo_doc_action();
                                }
                                return;
                            }
                        }
                    }
                }
                if ev.key() == "Escape" {
                    let had_sort = pointer_sort_session.with_value(|slot| slot.is_some());
                    if had_sort {
                        pointer_sort_session.update_value(|slot| {
                            if let Some(sess) = slot.take() {
                                if let Some(w) = web_sys::window() {
                                    if let Some(tid) = sess.hold_timer {
                                        w.clear_timeout_with_handle(tid);
                                    }
                                    if let Some(rid) = sess.raf_id {
                                        let _ = w.cancel_animation_frame(rid);
                                    }
                                }
                            }
                        });
                        drag_index.set(None);
                        over_index.set(None);
                        sort_ghost.set(None);
                    } else if export_menu_open.get_untracked()
                        || mobile_export_menu_open.get_untracked()
                    {
                        export_menu_open.set(false);
                        mobile_export_menu_open.set(false);
                    } else if sheet_open.get_untracked() {
                        sheet_open.set(false);
                    } else if feather_popover_open.get_untracked() {
                        feather_popover_open.set(false);
                    } else if erase_mode.get_untracked() {
                        cancel_in_progress_stroke();
                        feather_popover_open.set(false);
                        hide_erase_ring();
                        reset_zoom_transform();
                        erase_mode.set(false);
                        if let Some(canvas) = preview_canvas_ref.get_untracked() {
                            schedule_fit_canvas_display(&canvas);
                        }
                    } else if crop_mode.get_untracked() {
                        crop_drag.set(None);
                        active_handle.set(None);
                        focused_corner.set(None);
                        snapped_corner.set(None);
                        snap_lock.set(None);
                        crop_mode.set(false);
                        if let Some(canvas) = preview_canvas_ref.get_untracked() {
                            schedule_fit_canvas_display(&canvas);
                        }
                    }
                }
            },
        );
        let on_resize = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
            let compact = uses_scanner_drawer_layout();
            if compact != drawer_layout.get_untracked() {
                drawer_layout.set(compact);
            }
            if let Some(canvas) = preview_canvas_ref.get_untracked() {
                fit_canvas_display(&canvas);
            }
            if erase_mode.get_untracked() {
                reset_zoom_transform();
            }
        });
        let on_sort_move = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |ev: web_sys::PointerEvent| {
                let cx = ev.client_x() as f32;
                let cy = ev.client_y() as f32;
                let ev_pid = ev.pointer_id();
                let mut should_prevent = false;
                let mut schedule_raf = false;
                let mut activated_ghost: Option<(usize, SortGhost)> = None;

                pointer_sort_session.update_value(|slot| {
                    let Some(sess) = slot.as_mut() else {
                        return;
                    };
                    if ev_pid != sess.pointer_id {
                        return;
                    }
                    let dist = (cx - sess.start_x).hypot(cy - sess.start_y);
                    if !sess.active {
                        if sess.is_mouse {
                            if dist < 5.0 {
                                return;
                            }
                            sess.active = true;
                            sess.pending_x = cx;
                            sess.pending_y = cy;
                            activated_ghost = Some((
                                sess.index,
                                SortGhost {
                                    x: cx,
                                    y: cy,
                                    src: sess.src.clone(),
                                    width: sess.width,
                                    height: sess.height,
                                },
                            ));
                        } else {
                            if dist > 9.0 {
                                if let Some(tid) = sess.hold_timer.take() {
                                    if let Some(w) = web_sys::window() {
                                        w.clear_timeout_with_handle(tid);
                                    }
                                }
                                *slot = None;
                            }
                            return;
                        }
                    }
                    should_prevent = true;
                    sess.pending_x = cx;
                    sess.pending_y = cy;
                    if sess.raf_id.is_none() {
                        schedule_raf = true;
                    }
                });

                if let Some((idx, gh)) = activated_ghost {
                    drag_index.set(Some(idx));
                    over_index.set(Some(idx));
                    sort_ghost.set(Some(gh));
                }
                if !should_prevent {
                    return;
                }
                ev.prevent_default();
                if schedule_raf {
                    if let Some(w) = web_sys::window() {
                        let cb = Closure::once_into_js(move || {
                            let mut coords: Option<(f32, f32, usize)> = None;
                            pointer_sort_session.update_value(|slot| {
                                if let Some(sess) = slot.as_mut() {
                                    sess.raf_id = None;
                                    if sess.active {
                                        coords = Some((sess.pending_x, sess.pending_y, sess.over));
                                    }
                                }
                            });
                            let Some((px, py, prev_over)) = coords else {
                                return;
                            };
                            if let Some(ghost_el) = sort_ghost_ref.get_untracked() {
                                let _ = web_sys::HtmlElement::style(&ghost_el).set_property(
                                    "transform",
                                    &format!("translate3d({px:.1}px, {py:.1}px, 0)"),
                                );
                            }
                            if let Some(doc) = web_sys::window().and_then(|win| win.document()) {
                                if let Some(hit) = doc.element_from_point(px, py) {
                                    if let Ok(Some(tile)) = hit.closest("[data-sort-index]") {
                                        if let Some(idx_str) = tile.get_attribute("data-sort-index") {
                                            if let Ok(over) = idx_str.parse::<usize>() {
                                                if over != prev_over {
                                                    pointer_sort_session.update_value(|slot| {
                                                        if let Some(sess) = slot.as_mut() {
                                                            sess.over = over;
                                                        }
                                                    });
                                                    over_index.set(Some(over));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        });
                        if let Ok(rid) = w.request_animation_frame(cb.unchecked_ref()) {
                            pointer_sort_session.update_value(|slot| {
                                if let Some(sess) = slot.as_mut() {
                                    sess.raf_id = Some(rid);
                                }
                            });
                        }
                    }
                }
            },
        );
        let on_sort_up = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |ev: web_sys::PointerEvent| {
                let ev_pid = ev.pointer_id();
                let mut finished: Option<PointerSortSession> = None;
                pointer_sort_session.update_value(|slot| {
                    if slot.as_ref().is_some_and(|s| s.pointer_id == ev_pid) {
                        finished = slot.take();
                    }
                });
                let Some(sess) = finished else {
                    return;
                };
                if let Some(w) = web_sys::window() {
                    if let Some(tid) = sess.hold_timer {
                        w.clear_timeout_with_handle(tid);
                    }
                    if let Some(rid) = sess.raf_id {
                        let _ = w.cancel_animation_frame(rid);
                    }
                }
                if sess.active {
                    suppress_sort_click.set(true);
                    if let Some(w) = web_sys::window() {
                        let cb = Closure::once_into_js(move || {
                            suppress_sort_click.set(false);
                        });
                        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                            cb.unchecked_ref(),
                            0,
                        );
                    }
                    if sess.over != sess.index {
                        move_page_to(sess.index, sess.over);
                    }
                }
                drag_index.set(None);
                over_index.set(None);
                sort_ghost.set(None);
            },
        );
        let on_beforeunload =
            Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
                if !pages.get_untracked().is_empty() {
                    ev.prevent_default();
                    let _ = js_sys::Reflect::set(
                        &ev,
                        &wasm_bindgen::JsValue::from_str("returnValue"),
                        &wasm_bindgen::JsValue::from_str(""),
                    );
                }
            });

        let _ = win.add_event_listener_with_callback(
            "camscanner-auto-orient-all",
            on_orient_all.as_ref().unchecked_ref(),
        );
        let _ = win.add_event_listener_with_callback(
            "camscanner-auto-crop-all",
            on_crop_all.as_ref().unchecked_ref(),
        );
        let _ = win.add_event_listener_with_callback(
            "keydown",
            on_keydown.as_ref().unchecked_ref(),
        );
        let _ =
            win.add_event_listener_with_callback("resize", on_resize.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback(
            "pointermove",
            on_sort_move.as_ref().unchecked_ref(),
        );
        let _ = win
            .add_event_listener_with_callback("pointerup", on_sort_up.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback(
            "pointercancel",
            on_sort_up.as_ref().unchecked_ref(),
        );
        let _ = win.add_event_listener_with_callback(
            "beforeunload",
            on_beforeunload.as_ref().unchecked_ref(),
        );

        let listeners = StoredValue::new_local(Some((
            win.clone(),
            on_orient_all,
            on_crop_all,
            on_keydown,
            on_resize,
            on_sort_move,
            on_sort_up,
            on_beforeunload,
        )));
        on_cleanup(move || {
            let _ = pointer_sort_session.try_update_value(|slot| {
                if let Some(sess) = slot.take() {
                    if let Some(w) = web_sys::window() {
                        if let Some(tid) = sess.hold_timer {
                            w.clear_timeout_with_handle(tid);
                        }
                        if let Some(rid) = sess.raf_id {
                            let _ = w.cancel_animation_frame(rid);
                        }
                    }
                }
            });
            if let Some(list) = pages.try_get_untracked() {
                for p in list {
                    revoke_object_url_if_blob(&p.thumb_url);
                    remove_page_jpeg(&p.id);
                }
            }
            if let Some(snaps) = undo_stack.try_get_untracked() {
                for snap in snaps {
                    for p in snap.pages {
                        revoke_object_url_if_blob(&p.thumb_url);
                        remove_page_jpeg(&p.id);
                    }
                }
            }
            if let Some(snaps) = redo_stack.try_get_untracked() {
                for snap in snaps {
                    for p in snap.pages {
                        revoke_object_url_if_blob(&p.thumb_url);
                        remove_page_jpeg(&p.id);
                    }
                }
            }
            if let Some(map) = processed_thumbs.try_get_untracked() {
                for (_, url) in map.values() {
                    revoke_object_url_if_blob(url);
                }
            }
            if let Some(map) = filter_thumbs.try_get_untracked() {
                for url in map.values() {
                    revoke_object_url_if_blob(url);
                }
            }
            if let Some(Some((_, url))) = arrange_preview_url.try_get_untracked() {
                revoke_object_url_if_blob(&url);
            }
            let _ = listeners.try_update_value(|slot| {
                if let Some((
                    w,
                    cb_orient_all,
                    cb_crop_all,
                    cb_keydown,
                    cb_resize,
                    cb_sort_move,
                    cb_sort_up,
                    cb_beforeunload,
                )) = slot.take()
                {
                    let _ = w.remove_event_listener_with_callback(
                        "camscanner-auto-orient-all",
                        cb_orient_all.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "camscanner-auto-crop-all",
                        cb_crop_all.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "keydown",
                        cb_keydown.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "resize",
                        cb_resize.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointermove",
                        cb_sort_move.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointerup",
                        cb_sort_up.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "pointercancel",
                        cb_sort_up.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "beforeunload",
                        cb_beforeunload.as_ref().unchecked_ref(),
                    );
                }
            });
        });
    }

    let start_pointer_sort = move |ev: web_sys::PointerEvent, idx: usize, src: String| {
        if ev.button() != 0 || pointer_sort_session.with_value(|slot| slot.is_some()) {
            return;
        }
        if let Some(target_el) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            if target_el.closest("button").ok().flatten().is_some() {
                return;
            }
        }
        let Some(curr_el) = ev
            .current_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let rect = curr_el.get_bounding_client_rect();
        let w = (rect.width() as f32).min(180.0).max(48.0);
        let h = (rect.height() as f32).min(220.0).max(60.0);
        let sx = ev.client_x() as f32;
        let sy = ev.client_y() as f32;
        let pid = ev.pointer_id();
        let is_mouse = ev.pointer_type() == "mouse";
        let mut hold_timer = None;

        if !is_mouse {
            if let Some(win) = web_sys::window() {
                let src_clone = src.clone();
                let cb = Closure::once_into_js(move || {
                    let mut activated: Option<(usize, SortGhost)> = None;
                    pointer_sort_session.update_value(|slot| {
                        if let Some(s) = slot {
                            if s.pointer_id == pid && !s.active {
                                s.active = true;
                                activated = Some((
                                    s.index,
                                    SortGhost {
                                        x: sx,
                                        y: sy,
                                        src: src_clone,
                                        width: w,
                                        height: h,
                                    },
                                ));
                            }
                        }
                    });
                    if let Some((active_idx, gh)) = activated {
                        drag_index.set(Some(active_idx));
                        over_index.set(Some(active_idx));
                        sort_ghost.set(Some(gh));
                        trigger_haptic(10);
                    }
                });
                hold_timer = win
                    .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 230)
                    .ok();
            }
        }

        pointer_sort_session.set_value(Some(PointerSortSession {
            index: idx,
            pointer_id: pid,
            is_mouse,
            start_x: sx,
            start_y: sy,
            pending_x: sx,
            pending_y: sy,
            active: false,
            over: idx,
            src,
            width: w,
            height: h,
            hold_timer,
            raf_id: None,
        }));
    };

    let delete_page = move |page_id: String| {
        let exists = pages.with_untracked(|list| list.iter().any(|p| p.id == page_id));
        if !exists {
            return;
        }
        push_history(None);
        let mut next_active = None;
        let mut became_empty = false;
        pages.update(|list| {
            if let Some(pos) = list.iter().position(|p| p.id == page_id) {
                let _removed = list.remove(pos);
                if !list.is_empty() {
                    let idx = pos.min(list.len() - 1);
                    next_active = Some(list[idx].id.clone());
                } else {
                    became_empty = true;
                }
            }
        });
        // Keep `PAGE_JPEG_STORE` and `thumb_url` alive while referenced by `undo_stack`;
        // `gc_unreferenced_snapshot_assets` cleans them up on stack eviction or unmount.
        processed_thumbs.update(|map| {
            if let Some((_, url)) = map.remove(&page_id) {
                revoke_object_url_if_blob(&url);
            }
        });
        if active_id.get_untracked().as_deref() == Some(page_id.as_str()) {
            active_id.set(next_active);
        }
        if became_empty {
            crop_mode.set(false);
            arranging.set(false);
            erase_mode.set(false);
            stroke_draft.set(None);
        }
    };

    /* ------------------------------------------------------------------
       Crop Mode Handlers (`CamScanner.tsx` lines 1700–2043)
       ------------------------------------------------------------------ */

    let enter_crop_mode = move |_| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        sheet_open.set(false);
        erase_mode.set(false);
        let initial = cur.quad.unwrap_or(FULL_IMAGE_QUAD);
        crop_draft.set(initial);
        crop_manual.set(false);
        snapped_corner.set(None);
        snap_lock.set(None);
        focused_corner.set(None);
        active_handle.set(None);
        crop_mode.set(true);
        if let Some(canvas) = preview_canvas_ref.get_untracked() {
            schedule_fit_canvas_display(&canvas);
        }
    };

    let save_crop_draft = move || -> bool {
        let Some(cur) = active_page.get_untracked() else {
            return false;
        };
        let draft = crop_draft.get_untracked();
        if !is_sane_quad(&draft) {
            toast.error("Adjust the crop corners before applying this selection.");
            return false;
        }
        let next_q = if same_quad(&draft, &FULL_IMAGE_QUAD) {
            None
        } else {
            Some(draft)
        };
        let changed = match (cur.quad, next_q) {
            (None, None) => false,
            (Some(a), Some(b)) => !same_quad(&a, &b),
            _ => true,
        };
        if changed {
            push_history(None);
        }
        pages.update(|list| {
            if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                item.quad = next_q;
                item.crop_revision = item.crop_revision.saturating_add(1);
            }
        });
        true
    };

    let cancel_crop = move || {
        crop_drag.set(None);
        active_handle.set(None);
        focused_corner.set(None);
        snapped_corner.set(None);
        snap_lock.set(None);
        crop_mode.set(false);
        if let Some(canvas) = preview_canvas_ref.get_untracked() {
            schedule_fit_canvas_display(&canvas);
        }
    };

    let apply_crop = move |_| {
        if save_crop_draft() {
            cancel_crop();
            toast.success("Crop applied.");
        }
    };

    let shift_crop_page = move |dir: isize| {
        let list = pages.get_untracked();
        if list.len() < 2 || !save_crop_draft() {
            return;
        }
        let idx = active_page_index.get_untracked() as isize;
        let next_idx = (idx + dir).rem_euclid(list.len() as isize) as usize;
        let next = &list[next_idx];
        active_id.set(Some(next.id.clone()));
        crop_draft.set(next.quad.unwrap_or(FULL_IMAGE_QUAD));
        crop_manual.set(false);
        snapped_corner.set(None);
        snap_lock.set(None);
    };

    let detect_crop_now = move |_| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        if let Some(quad) = detect_crop_for_page(&cur) {
            crop_draft.set(quad);
            crop_manual.set(false);
            snapped_corner.set(None);
            snap_lock.set(None);
            pages.update(|list| {
                if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                    item.auto_detected_quad = Some(quad);
                }
            });
            toast.success("Page edges detected — adjust if needed.");
        } else {
            toast.error("Could not detect the page edges. Drag the corners manually.");
        }
    };

    let on_crop_pointer_down = move |ev: web_sys::PointerEvent| {
        if !ev.is_primary() || !crop_mode.get_untracked() || crop_drag.get_untracked().is_some() {
            return;
        }
        let Some(layer) = crop_layer_ref.get_untracked() else {
            return;
        };
        let rect = layer.get_bounding_client_rect();
        let rw = rect.width() as f32;
        let rh = rect.height() as f32;
        if rw <= 1.0 || rh <= 1.0 {
            return;
        }
        let px = (ev.client_x() as f32) - (rect.left() as f32);
        let py = (ev.client_y() as f32) - (rect.top() as f32);
        let draft = crop_draft.get_untracked();

        // Hit-test corners first (36px touch radius)
        let mut best_corner = None;
        let mut best_dist = 36.0f32;
        for c in [QuadCorner::Tl, QuadCorner::Tr, QuadCorner::Br, QuadCorner::Bl] {
            let pt = corner_get(&draft, c);
            let d = (pt.x * rw - px).hypot(pt.y * rh - py);
            if d < best_dist {
                best_dist = d;
                best_corner = Some(c);
            }
        }
        if let Some(corner) = best_corner {
            ev.prevent_default();
            ev.stop_propagation();
            if let Some(el) = ev
                .current_target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            {
                let _ = el.set_pointer_capture(ev.pointer_id());
            }
            crop_manual.set(true);
            snap_lock.set(None);
            snap_haptic_fired.set(false);
            active_handle.set(Some(ActiveCropHandle::Corner(corner)));
            crop_drag.set(Some(CropDragState::Corner(corner)));
            return;
        }

        // Hit-test mid-edge handles (24px touch band)
        let mut best_edge = None;
        let mut best_edge_dist = 24.0f32;
        for edge in [
            QuadEdge::Top,
            QuadEdge::Right,
            QuadEdge::Bottom,
            QuadEdge::Left,
        ] {
            let (ca, cb) = edge_corners(edge);
            let a = corner_get(&draft, ca);
            let b = corner_get(&draft, cb);
            let ax = a.x * rw;
            let ay = a.y * rh;
            let vx = b.x * rw - ax;
            let vy = b.y * rh - ay;
            let len2 = (vx * vx + vy * vy).max(1.0);
            let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.12, 0.88);
            let d = (px - (ax + vx * t)).hypot(py - (ay + vy * t));
            if d < best_edge_dist {
                best_edge_dist = d;
                best_edge = Some(edge);
            }
        }

        if let Some(edge) = best_edge {
            ev.prevent_default();
            ev.stop_propagation();
            if let Some(el) = ev
                .current_target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            {
                let _ = el.set_pointer_capture(ev.pointer_id());
            }
            let (ca, cb) = edge_corners(edge);
            let a = corner_get(&draft, ca);
            let b = corner_get(&draft, cb);
            let vx = (b.x - a.x) * rw;
            let vy = (b.y - a.y) * rh;
            let len = vx.hypot(vy).max(1.0);
            crop_manual.set(true);
            snap_lock.set(None);
            snap_haptic_fired.set(false);
            active_handle.set(Some(ActiveCropHandle::Edge(edge)));
            crop_drag.set(Some(CropDragState::Edge {
                edge,
                normal_x: -vy / len,
                normal_y: vx / len,
                start_x: ev.client_x() as f32,
                start_y: ev.client_y() as f32,
                rect_w: rw,
                rect_h: rh,
                a_start: a,
                b_start: b,
            }));
        }
    };

    let on_crop_pointer_move = move |ev: web_sys::PointerEvent| {
        if !ev.is_primary() {
            return;
        }
        let Some(drag) = crop_drag.get_untracked() else {
            return;
        };
        let Some(layer) = crop_layer_ref.get_untracked() else {
            return;
        };
        let rect = layer.get_bounding_client_rect();
        let rw = (rect.width() as f32).max(1.0);
        let rh = (rect.height() as f32).max(1.0);

        let update_draft = |first: (QuadCorner, Pt2), second: Option<(QuadCorner, Pt2)>| {
            let mut draft = crop_draft.get_untracked();
            let (corner, point) = first;
            let previous = corner_get(&draft, corner);
            let mut changed = previous.x != point.x || previous.y != point.y;
            corner_set(&mut draft, corner, point);
            if let Some((corner, point)) = second {
                let previous = corner_get(&draft, corner);
                changed |= previous.x != point.x || previous.y != point.y;
                corner_set(&mut draft, corner, point);
            }
            if changed {
                crop_draft.set(draft);
            }
        };
        let mark_snapped = |c: QuadCorner| {
            if snapped_corner.get_untracked() != Some(c) {
                snapped_corner.set(Some(c));
            }
            if !snap_haptic_fired.get_untracked() {
                snap_haptic_fired.set(true);
                trigger_haptic(8);
            }
        };

        match drag {
            CropDragState::Corner(corner) => {
                let raw_x =
                    (((ev.client_x() as f32) - (rect.left() as f32)) / rw).clamp(0.0, 1.0);
                let raw_y =
                    (((ev.client_y() as f32) - (rect.top() as f32)) / rh).clamp(0.0, 1.0);

                if edge_snapping.get_untracked() {
                    // 34px hysteresis release radius (`CamScanner.tsx` line 1953)
                    if let Some(lock) = snap_lock.get_untracked() {
                        if ((raw_x - lock.a.x) * rw).hypot((raw_y - lock.a.y) * rh) <= 34.0 {
                            update_draft((corner, lock.a), None);
                            mark_snapped(corner);
                            return;
                        }
                    }
                    snap_lock.set(None);

                    if let Some(auto_q) =
                        active_page.with_untracked(|page| page.as_ref().and_then(|p| p.auto_detected_quad))
                    {
                        let target = corner_get(&auto_q, corner);
                        let d_px = ((raw_x - target.x) * rw).hypot((raw_y - target.y) * rh);
                        if d_px <= 22.0 {
                            snap_lock.set(Some(SnapLock { a: target, b: None }));
                            update_draft((corner, target), None);
                            mark_snapped(corner);
                            return;
                        }
                    }
                }
                snap_lock.set(None);
                if snapped_corner.get_untracked().is_some() {
                    snapped_corner.set(None);
                }
                update_draft((corner, Pt2 { x: raw_x, y: raw_y }), None);
            }
            CropDragState::Edge {
                edge,
                normal_x,
                normal_y,
                start_x,
                start_y,
                rect_w,
                rect_h,
                a_start,
                b_start,
            } => {
                let dx_px = (ev.client_x() as f32) - start_x;
                let dy_px = (ev.client_y() as f32) - start_y;
                let proj = dx_px * normal_x + dy_px * normal_y;
                let dx = (normal_x * proj) / rect_w.max(1.0);
                let dy = (normal_y * proj) / rect_h.max(1.0);
                let (ca, cb) = edge_corners(edge);
                let raw_a = Pt2 {
                    x: (a_start.x + dx).clamp(0.0, 1.0),
                    y: (a_start.y + dy).clamp(0.0, 1.0),
                };
                let raw_b = Pt2 {
                    x: (b_start.x + dx).clamp(0.0, 1.0),
                    y: (b_start.y + dy).clamp(0.0, 1.0),
                };
                if edge_snapping.get_untracked() {
                    if let Some(lock) = snap_lock.get_untracked() {
                        if let Some(lb) = lock.b {
                            let da = ((raw_a.x - lock.a.x) * rw).hypot((raw_a.y - lock.a.y) * rh);
                            let db = ((raw_b.x - lb.x) * rw).hypot((raw_b.y - lb.y) * rh);
                            if da.max(db) <= 34.0 {
                                update_draft((ca, lock.a), Some((cb, lb)));
                                mark_snapped(ca);
                                return;
                            }
                        }
                    }
                    snap_lock.set(None);
                    if let Some(auto_q) =
                        active_page.with_untracked(|page| page.as_ref().and_then(|p| p.auto_detected_quad))
                    {
                        let sa = corner_get(&auto_q, ca);
                        let sb = corner_get(&auto_q, cb);
                        let da = ((raw_a.x - sa.x) * rw).hypot((raw_a.y - sa.y) * rh);
                        let db = ((raw_b.x - sb.x) * rw).hypot((raw_b.y - sb.y) * rh);
                        if da.max(db) <= 22.0 {
                            snap_lock.set(Some(SnapLock { a: sa, b: Some(sb) }));
                            update_draft((ca, sa), Some((cb, sb)));
                            mark_snapped(ca);
                            return;
                        }
                    }
                }
                snap_lock.set(None);
                if snapped_corner.get_untracked().is_some() {
                    snapped_corner.set(None);
                }
                update_draft((ca, raw_a), Some((cb, raw_b)));
            }
        }
    };

    let on_crop_pointer_up = move |ev: web_sys::PointerEvent| {
        if !ev.is_primary() || crop_drag.get_untracked().is_none() {
            return;
        }
        crop_drag.set(None);
        active_handle.set(None);
        snapped_corner.set(None);
        snap_lock.set(None);
    };

    let nudge_crop_corner = move |ev: web_sys::KeyboardEvent, corner: QuadCorner| {
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        let key = ev.key();
        if !matches!(
            key.as_str(),
            "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown"
        ) {
            return;
        }
        ev.prevent_default();
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        let turned = cur.rotation == 90 || cur.rotation == 270;
        let w = (if turned { cur.height } else { cur.width }).max(100) as f32;
        let h = (if turned { cur.width } else { cur.height }).max(100) as f32;
        let step = if ev.shift_key() { 10.0 } else { 1.0 };
        let mut next = crop_draft.get_untracked();
        let pt = corner_get(&next, corner);
        let dx = match key.as_str() {
            "ArrowRight" => step / w,
            "ArrowLeft" => -step / w,
            _ => 0.0,
        };
        let dy = match key.as_str() {
            "ArrowDown" => step / h,
            "ArrowUp" => -step / h,
            _ => 0.0,
        };
        corner_set(
            &mut next,
            corner,
            Pt2 {
                x: (pt.x + dx).clamp(0.0, 1.0),
                y: (pt.y + dy).clamp(0.0, 1.0),
            },
        );
        if is_sane_quad(&next) {
            crop_manual.set(true);
            snap_lock.set(None);
            snapped_corner.set(None);
            crop_draft.set(next);
        }
    };

    /* ------------------------------------------------------------------
       Clean-Up / Stain Eraser Handlers (`CamScanner.tsx` lines 1029–1429)
       ------------------------------------------------------------------ */

    let update_erase_cursor = move |client_x: f32, client_y: f32| -> Option<ErasePoint> {
        let canvas = preview_canvas_ref.get_untracked()?;
        let el: &web_sys::Element = &canvas;
        let canvas_rect = el.get_bounding_client_rect();
        let rw = canvas_rect.width() as f32;
        let rh = canvas_rect.height() as f32;
        let x = client_x - canvas_rect.left() as f32;
        let y = client_y - canvas_rect.top() as f32;
        if rw < 2.0 || rh < 2.0 || x < 0.0 || x > rw || y < 0.0 || y > rh {
            hide_erase_ring();
            return None;
        }
        let ring = erase_ring_ref.get_untracked()?;
        let ring_el = ring.dyn_ref::<web_sys::HtmlElement>()?;
        let (lx, ly) = if zoom_pct.get_untracked() == 1.0 && pan_xy.get_untracked() == (0.0, 0.0) {
            (x, y)
        } else {
            let rect = erase_layer_ref.get_untracked()?.get_bounding_client_rect();
            (client_x - rect.left() as f32, client_y - rect.top() as f32)
        };
        let diam = brush_px.get_untracked() * 2;
        let half = (diam as f32) * 0.5;
        let style = ring_el.style();
        let _ = style.set_property("--scanner-ring-size", &format!("{diam}px"));
        let _ = style.set_property(
            "transform",
            &format!("translate3d({:.1}px, {:.1}px, 0)", lx - half, ly - half),
        );
        let _ = style.set_property("opacity", "1");
        Some(ErasePoint {
            x: x / rw,
            y: y / rh,
            r: (half / rw.min(rh)).max(0.002),
            feather: None,
        })
    };

    let paint_erase_dabs = move |pending: Vec<ErasePoint>, draft: &ScanEraseStroke, snap_opt: Option<&[u8]>| {
        let mode = draft.mode.unwrap_or(EraseMode::Erase);
        let draft_feather = draft.feather;

        cached_live_rgba.update_untracked(|slot| {
            let Some((rgba, pre_erase, w, h)) = slot else {
                return;
            };
            let wu = *w as usize;
            let hu = *h as usize;
            if wu < 3 || hu < 3 || rgba.len() < wu * hu * 4 {
                return;
            }
            let min_dim = (*w).min(*h) as f32;

            let bounds_for = |pts: &[ErasePoint], pad: f32| -> Option<(u32, u32, u32, u32)> {
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for p in pts {
                    let fpx = p.feather.or(draft_feather).unwrap_or(1.5).max(0.25);
                    let rad = (p.r * min_dim).max(0.75) + fpx + pad;
                    let cx = p.x * (*w as f32);
                    let cy = p.y * (*h as f32);
                    min_x = min_x.min(cx - rad);
                    min_y = min_y.min(cy - rad);
                    max_x = max_x.max(cx + rad);
                    max_y = max_y.max(cy + rad);
                }
                if !min_x.is_finite() {
                    return None;
                }
                let x0 = (min_x.floor() as isize).max(0) as u32;
                let y0 = (min_y.floor() as isize).max(0) as u32;
                let x1 = (max_x.ceil() as isize).min((*w as isize) - 1).max(0) as u32;
                let y1 = (max_y.ceil() as isize).min((*h as isize) - 1).max(0) as u32;
                if x1 < x0 || y1 < y0 {
                    return None;
                }
                Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
            };

            match mode {
                EraseMode::Erase => {
                    let dirty = bounds_for(&pending, 6.0);
                    let inc = ScanEraseStroke {
                        pts: pending,
                        mode: Some(EraseMode::Erase),
                        feather: draft_feather,
                    };
                    apply_erase_strokes_rgba(
                        rgba,
                        Some(pre_erase),
                        wu,
                        hu,
                        std::slice::from_ref(&inc),
                    );
                    if let (Some(canvas), Some((rx, ry, rw, rh))) =
                        (preview_canvas_ref.get_untracked(), dirty)
                    {
                        paint_rgba_region_to_canvas(&canvas, rgba, *w, *h, rx, ry, rw, rh);
                    }
                }
                EraseMode::Restore => {
                    if let (Some(snap), Some((sx, sy, sw, sh))) =
                        (snap_opt, bounds_for(&draft.pts, 4.0))
                    {
                        if snap.len() == rgba.len() {
                            let stride = wu * 4;
                            let row_bytes = (sw as usize) * 4;
                            for row in 0..(sh as usize) {
                                let off = ((sy as usize) + row) * stride + (sx as usize) * 4;
                                rgba[off..off + row_bytes]
                                    .copy_from_slice(&snap[off..off + row_bytes]);
                            }
                        }
                    }
                    apply_erase_strokes_rgba(
                        rgba,
                        Some(pre_erase),
                        wu,
                        hu,
                        std::slice::from_ref(draft),
                    );
                    if let (Some(canvas), Some((rx, ry, rw, rh))) = (
                        preview_canvas_ref.get_untracked(),
                        bounds_for(&pending, 5.0),
                    ) {
                        paint_rgba_region_to_canvas(&canvas, rgba, *w, *h, rx, ry, rw, rh);
                    }
                }
            }
        });
    };

    let flush_pending_erase_dabs = move || {
        let mut pending = Vec::new();
        stroke_pending_pts.update_untracked(|pts| std::mem::swap(pts, &mut pending));
        if pending.is_empty() {
            return;
        }
        stroke_draft.with_untracked(|draft| {
            if let Some(draft) = draft {
                pre_stroke_snapshot.with_untracked(|snapshot| {
                    paint_erase_dabs(pending, draft, snapshot.as_deref());
                });
            }
        });
    };

    let schedule_erase_raf = move || {
        if stroke_raf_id.get_untracked().is_some() {
            return;
        }
        if let Some(win) = web_sys::window() {
            let cb = Closure::once_into_js(move || {
                stroke_raf_id.set(None);
                flush_pending_erase_dabs();
            });
            if let Ok(id) = win.request_animation_frame(cb.unchecked_ref()) {
                stroke_raf_id.set(Some(id));
                return;
            }
        }
        flush_pending_erase_dabs();
    };

    let enter_erase_mode = move |_| {
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        if let Some(win) = web_sys::window() {
            if let Some(tid) = preview_hq_timer.get_untracked() {
                win.clear_timeout_with_handle(tid);
                preview_hq_timer.set(None);
            }
        }
        sheet_open.set(false);
        crop_mode.set(false);
        if cur.eraser.is_empty() {
            cleanup_brush.set(EraseMode::Erase);
        }
        reset_zoom_transform();
        let target_edge = if cur.width.max(cur.height) > 720 {
            1200
        } else {
            720
        };
        let expected_sig = format!("{}|raw=false", page_render_sig(&cur));
        if last_rendered_sig.get_untracked() != expected_sig
            || cached_live_max_edge.get_untracked() < target_edge
        {
            if let Some(canvas) = preview_canvas_ref.get_untracked() {
                if let Ok((rgba, pre_erase, w, h)) =
                    render_scan_page_rgba_cached(&cur, false, target_edge, decoded_source_cache)
                {
                    paint_rgba_to_canvas(&canvas, &rgba, w, h);
                    cached_live_rgba.set(Some((rgba, pre_erase, w, h)));
                    cached_live_max_edge.set(target_edge);
                    last_rendered_sig.set(expected_sig);
                }
            }
        }
        erase_mode.set(true);
        if let Some(canvas) = preview_canvas_ref.get_untracked() {
            schedule_fit_canvas_display(&canvas);
        }
    };

    let exit_erase_mode = move |_| {
        cancel_in_progress_stroke();
        feather_popover_open.set(false);
        hide_erase_ring();
        reset_zoom_transform();
        erase_mode.set(false);
        if let Some(canvas) = preview_canvas_ref.get_untracked() {
            schedule_fit_canvas_display(&canvas);
        }
    };

    Effect::new(move |_| {
        feather_popover_open.get();
        if erase_mode.get_untracked() && uses_scanner_drawer_layout() {
            if let Some(canvas) = preview_canvas_ref.get_untracked() {
                schedule_fit_canvas_display(&canvas);
            }
        }
    });

    let brush_feather_px = move || -> f32 {
        // 1:1 port of `0.5 + (1 - brushHardness) * 5.0` (`CamScanner.tsx` line 406)
        let h = brush_hardness.get_untracked().clamp(0.0, 1.0);
        0.5 + (1.0 - h) * 5.0
    };

    let on_erase_pointer_down = move |ev: web_sys::PointerEvent| {
        if !erase_mode.get_untracked() {
            return;
        }
        let cx = ev.client_x() as f32;
        let cy = ev.client_y() as f32;
        active_pointers.update(|m| {
            m.insert(ev.pointer_id(), (cx, cy));
        });
        if let Some(el) = ev
            .current_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = el.set_pointer_capture(ev.pointer_id());
        }

        let ptr_count = active_pointers.with_untracked(|m| m.len());
        // Two-finger pinch gesture (`CamScanner.tsx` lines 1319–1339)
        if ptr_count == 2 {
            cancel_in_progress_stroke();
            let pts: Vec<(f32, f32)> =
                active_pointers.with_untracked(|m| m.values().copied().collect());
            if pts.len() >= 2 {
                if let Some(canvas) = preview_canvas_ref.get_untracked() {
                    let el: &web_sys::Element = &canvas;
                    let rect = el.get_bounding_client_rect();
                    let (px, py) = pan_xy.get_untracked();
                    let base_cx = (rect.left() as f32) + (rect.width() as f32) * 0.5 - px;
                    let base_cy = (rect.top() as f32) + (rect.height() as f32) * 0.5 - py;
                    let (a, b) = (pts[0], pts[1]);
                    pinch_gesture.set(Some(PinchGesture {
                        base_cx,
                        base_cy,
                        dist0: (a.0 - b.0).hypot(a.1 - b.1).max(1.0),
                        m0x: (a.0 + b.0) * 0.5 - base_cx,
                        m0y: (a.1 + b.1) * 0.5 - base_cy,
                        t0x: px,
                        t0y: py,
                        z0: zoom_pct.get_untracked(),
                    }));
                    draw_blocked.set(true);
                    hide_erase_ring();
                }
            }
            return;
        }
        if ptr_count > 2 || draw_blocked.get_untracked() {
            return;
        }

        // Desktop pan: middle-click or Ctrl/Cmd + left-drag (`CamScanner.tsx` line 1343)
        if ev.button() == 1 || ((ev.ctrl_key() || ev.meta_key()) && ev.button() == 0) {
            ev.prevent_default();
            let (px, py) = pan_xy.get_untracked();
            pan_drag_gesture.set(Some(PanDragGesture {
                start_x: cx,
                start_y: cy,
                t0x: px,
                t0y: py,
            }));
            return;
        }
        if ev.button() != 0 {
            return;
        }

        let Some(mut dab_pt) = update_erase_cursor(cx, cy) else {
            return;
        };
        ev.prevent_default();
        let feather = Some(brush_feather_px());
        let mode = Some(cleanup_brush.get_untracked());
        dab_pt.feather = feather;
        let single_dab = ScanEraseStroke {
            pts: vec![dab_pt],
            mode,
            feather,
        };
        cached_live_rgba.with_untracked(|slot| {
            if let Some((rgba, _, _, _)) = slot {
                pre_stroke_snapshot.set(Some(rgba.clone()));
            }
        });
        stroke_draft.set(Some(single_dab));
        stroke_pending_pts.set(vec![dab_pt]);
        flush_pending_erase_dabs();
    };

    let on_erase_pointer_move = move |ev: web_sys::PointerEvent| {
        if !erase_mode.get_untracked() {
            return;
        }
        let cx = ev.client_x() as f32;
        let cy = ev.client_y() as f32;
        active_pointers.update_untracked(|m| {
            if let Some(slot) = m.get_mut(&ev.pointer_id()) {
                *slot = (cx, cy);
            }
        });

        // Live pinch zoom + pan
        if let Some(p) = pinch_gesture.get_untracked() {
            let pts: Vec<(f32, f32)> =
                active_pointers.with_untracked(|m| m.values().copied().collect());
            if pts.len() >= 2 {
                let (a, b) = (pts[0], pts[1]);
                let dist = (a.0 - b.0).hypot(a.1 - b.1);
                let z = (p.z0 * (dist / p.dist0.max(1.0))).clamp(1.0, 8.0);
                zoom_pct.set(z);
                let ratio = z / p.z0.max(0.01);
                pan_xy.set((
                    (a.0 + b.0) * 0.5 - p.base_cx - (p.m0x - p.t0x) * ratio,
                    (a.1 + b.1) * 0.5 - p.base_cy - (p.m0y - p.t0y) * ratio,
                ));
                clamp_pan();
                apply_canvas_zoom_transform();
                return;
            }
        }

        // Desktop pan drag
        if let Some(pd) = pan_drag_gesture.get_untracked() {
            pan_xy.set((pd.t0x + (cx - pd.start_x), pd.t0y + (cy - pd.start_y)));
            clamp_pan();
            apply_canvas_zoom_transform();
            return;
        }

        let Some(mut pt) = update_erase_cursor(cx, cy) else {
            return;
        };
        let mut added_pt = None;
        stroke_draft.update_untracked(|slot| {
            let Some(draft) = slot else {
                return;
            };
            if let Some(last) = draft.pts.last() {
                if (pt.x - last.x).hypot(pt.y - last.y) < pt.r * 0.35 {
                    return;
                }
            }
            pt.feather = draft.feather;
            draft.pts.push(pt);
            added_pt = Some(pt);
        });

        if let Some(pt) = added_pt {
            stroke_pending_pts.update_untracked(|pts| pts.push(pt));
            schedule_erase_raf();
        }
    };

    let on_erase_pointer_up = move |ev: web_sys::PointerEvent| {
        active_pointers.update(|m| {
            m.remove(&ev.pointer_id());
        });
        let remaining = active_pointers.with_untracked(|m| m.len());
        if remaining < 2 {
            pinch_gesture.set(None);
        }
        if remaining == 0 {
            draw_blocked.set(false);
        }
        pan_drag_gesture.set(None);

        cancel_erase_raf();
        flush_pending_erase_dabs();

        let Some(completed) = stroke_draft.get_untracked() else {
            return;
        };
        stroke_draft.set(None);
        pre_stroke_snapshot.set(None);
        if completed.pts.is_empty() {
            return;
        }
        if let Some(cur) = active_page.get_untracked() {
            erase_redo_stacks.update(|map| {
                map.remove(&cur.id);
            });
            let mut committed_sig = None;
            pages.update(|list| {
                if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                    item.eraser.push(completed);
                    committed_sig = Some(format!("{}|raw=false", page_render_sig(item)));
                }
            });
            if let Some(sig) = committed_sig {
                last_rendered_sig.set(sig);
            }
        }
    };

    let on_erase_pointer_cancel = move |ev: web_sys::PointerEvent| {
        active_pointers.update(|m| {
            m.remove(&ev.pointer_id());
        });
        let remaining = active_pointers.with_untracked(|m| m.len());
        if remaining < 2 {
            pinch_gesture.set(None);
        }
        if remaining == 0 {
            draw_blocked.set(false);
        }
        pan_drag_gesture.set(None);
        cancel_in_progress_stroke();
    };

    let clear_erase = move |_| {
        cancel_in_progress_stroke();
        let Some(cur) = active_page.get_untracked() else {
            return;
        };
        if !cur.eraser.is_empty() {
            push_history(None);
        }
        erase_redo_stacks.update(|map| {
            map.remove(&cur.id);
        });
        let mut next_sig = None;
        pages.update(|list| {
            if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                item.eraser.clear();
                next_sig = Some(format!("{}|raw=false", page_render_sig(item)));
            }
        });
        if let Some(sig) = next_sig {
            let mut painted = false;
            if !crop_mode.get_untracked() {
                cached_live_rgba.update_untracked(|slot| {
                    if let Some((rgba, pre_erase, w, h)) = slot {
                        if rgba.len() == pre_erase.len() {
                            rgba.copy_from_slice(pre_erase);
                            if let Some(canvas) = preview_canvas_ref.get_untracked() {
                                paint_rgba_to_canvas(&canvas, rgba, *w, *h);
                                painted = true;
                            }
                        }
                    }
                });
            }
            if painted {
                last_rendered_sig.set(sig);
            }
        }
    };

    /* ------------------------------------------------------------------
       Pure-Rust Export (PDF / JPG / PNG / ZIP)
       ------------------------------------------------------------------ */

    #[derive(Debug, Clone, Copy)]
    struct JpegStreamInfo {
        width: u32,
        height: u32,
        trimmed_len: usize,
        pdf_device_rgb_compatible: bool,
    }

    fn inspect_upright_jpeg_stream(bytes: &[u8]) -> Option<JpegStreamInfo> {
        let mut end = bytes.len();
        while end > 2 && bytes[end - 1] == 0x00 {
            end -= 1;
        }
        let trimmed = &bytes[..end];
        if trimmed.len() < 4
            || trimmed[0] != 0xFF
            || trimmed[1] != 0xD8
            || trimmed[trimmed.len() - 2] != 0xFF
            || trimmed[trimmed.len() - 1] != 0xD9
        {
            return None;
        }

        let mut pos = 2usize;
        let mut sof: Option<(u8, u8, u32, u32, u8)> = None;
        let mut exif_orientation: u16 = 1;
        let mut adobe_transform: Option<u8> = None;
        let mut saw_sos = false;

        while pos < trimmed.len() {
            if trimmed[pos] != 0xFF {
                return None;
            }
            while pos < trimmed.len() && trimmed[pos] == 0xFF {
                pos += 1;
            }
            if pos >= trimmed.len() {
                return None;
            }
            let marker = trimmed[pos];
            pos += 1;

            match marker {
                0x00 => return None,
                0xD8 | 0x01 | 0xD0..=0xD7 => continue,
                0xD9 => break,
                _ => {}
            }

            if pos + 2 > trimmed.len() {
                return None;
            }
            let seg_len = u16::from_be_bytes([trimmed[pos], trimmed[pos + 1]]) as usize;
            if seg_len < 2 || pos + seg_len > trimmed.len() {
                return None;
            }
            let payload = &trimmed[pos + 2..pos + seg_len];

            if marker == 0xE1 && payload.len() >= 14 && &payload[..6] == b"Exif\0\0" {
                let tiff = &payload[6..];
                let endian = match &tiff[..2] {
                    b"II" => Some(true),
                    b"MM" => Some(false),
                    _ => None,
                };
                if let Some(is_le) = endian {
                    let rd_u16 = |buf: &[u8], off: usize| -> u16 {
                        if is_le {
                            u16::from_le_bytes([buf[off], buf[off + 1]])
                        } else {
                            u16::from_be_bytes([buf[off], buf[off + 1]])
                        }
                    };
                    let rd_u32 = |buf: &[u8], off: usize| -> u32 {
                        if is_le {
                            u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
                        } else {
                            u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
                        }
                    };
                    if rd_u16(tiff, 2) == 42 {
                        let ifd_off = rd_u32(tiff, 4) as usize;
                        if ifd_off.saturating_add(2) <= tiff.len() {
                            let count = rd_u16(tiff, ifd_off) as usize;
                            for idx in 0..count.min(128) {
                                let ent = ifd_off + 2 + idx * 12;
                                if ent.saturating_add(12) > tiff.len() {
                                    break;
                                }
                                let tag = rd_u16(tiff, ent);
                                let field_type = rd_u16(tiff, ent + 2);
                                let num_vals = rd_u32(tiff, ent + 4);
                                if tag == 0x0112 && field_type == 3 && num_vals == 1 {
                                    exif_orientation = rd_u16(tiff, ent + 8);
                                    break;
                                }
                            }
                        }
                    }
                }
            } else if marker == 0xEE && payload.len() >= 12 && &payload[..5] == b"Adobe" {
                adobe_transform = Some(payload[11]);
            } else if matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            ) {
                if payload.len() < 6 {
                    return None;
                }
                let precision = payload[0];
                let height = u16::from_be_bytes([payload[1], payload[2]]) as u32;
                let width = u16::from_be_bytes([payload[3], payload[4]]) as u32;
                let components = payload[5];
                if width == 0 || height == 0 {
                    return None;
                }
                sof = Some((marker, precision, width, height, components));
            } else if marker == 0xDA {
                saw_sos = true;
                break;
            }

            pos += seg_len;
        }

        if !saw_sos || matches!(exif_orientation, 2..=8) {
            return None;
        }
        let (sof_marker, precision, width, height, components) = sof?;
        if !matches!(sof_marker, 0xC0..=0xC2) || precision != 8 || !matches!(components, 1 | 3) {
            return None;
        }
        let adobe_ok = adobe_transform.map_or(true, |t| t <= 1);
        let pdf_device_rgb_compatible =
            matches!(sof_marker, 0xC0 | 0xC2) && precision == 8 && components == 3 && adobe_ok;

        Some(JpegStreamInfo {
            width,
            height,
            trimmed_len: trimmed.len(),
            pdf_device_rgb_compatible,
        })
    }

    fn is_untouched_original_page(p: &ScanPageItem) -> bool {
        let uncropped = match p.quad {
            Some(ref q) => same_quad(q, &FULL_IMAGE_QUAD) || !is_sane_quad(q),
            None => true,
        };
        (p.rotation % 360) == 0
            && uncropped
            && p.filter == ScanFilterId::Original
            && p.adj.brightness.abs() < 1e-4
            && p.adj.contrast.abs() < 1e-4
            && p.adj.sharpen.abs() < 1e-4
            && p.adj.saturation.abs() < 1e-4
            && p.eraser.is_empty()
    }

    let run_export = move |fmt: ScanExportFormat| {
        if is_importing.get_untracked() {
            toast.info("Wait for the import to finish before exporting.");
            return;
        }
        let snapshot = pages.get_untracked();
        if snapshot.is_empty() || busy.get_untracked().is_some() {
            return;
        }
        export_format.set(fmt);
        let st = settings.get_untracked();
        let quality_preset = st
            .scan_quality_preset
            .unwrap_or(ScanQualityPreset::Balanced);
        let base_q = match quality_preset {
            ScanQualityPreset::Balanced => 92,
            _ => base_jpeg_quality(&st),
        };
        let comp = compression.get_untracked();
        let jpeg_q = comp.map(|c| c.quality).unwrap_or(base_q);
        let allow_jpeg_passthrough = comp.is_none()
            && matches!(
                quality_preset,
                ScanQualityPreset::Best | ScanQualityPreset::Balanced
            );
        let page_size = st.scan_page_size.unwrap_or(ScanPageSize::Fit);
        let margin_pt = margin_points(st.scan_margin.unwrap_or(ScanMargin::None));
        let stem = safe_file_name(&doc_name.get_untracked());
        let current_uid = auth.user.get_untracked().map(|u| u.uid);
        let cache_key = ScanExportKey {
            pages_revision: pages_revision.get_untracked(),
            format: fmt,
            compression: comp,
            jpeg_quality: jpeg_q,
            jpeg_passthrough: allow_jpeg_passthrough,
            page_size,
            margin_points_bits: margin_pt.to_bits(),
            stem: stem.clone(),
        };
        let cached = last_export.with_untracked(|slot| {
            slot.as_ref()
                .filter(|(key, _)| key == &cache_key)
                .map(|(_, output)| Arc::clone(output))
        });
        busy.set(Some("Rendering pages…".to_string()));
        let generation = progress_generation.get_untracked().wrapping_add(1);
        progress_generation.set(generation);

        wasm_bindgen_futures::spawn_local(async move {
            let started = now_ms();
            let n = snapshot.len();
            let label = fmt.upper_label().to_string();
            let finish_export = |(bytes, mime, filename): &ScanExportOutput| {
                if let Err(error) = download_bytes(bytes, mime, filename) {
                    toast.error(format!("Export failed: {error}"));
                    let _ = progress.try_set(None);
                    return;
                }
                let _ = progress.try_set(Some(ProgressBubbleState {
                    kind_import: false,
                    format_label: label.clone(),
                    message: format!("Downloading {filename}"),
                    percent: 100,
                    done: true,
                }));
                toast.success(format!(
                    "Exported {n} page{} as {label}.",
                    if n == 1 { "" } else { "s" }
                ));
                record_and_sync_activity(
                    ActivityEntry {
                        id: next_uid("act"),
                        mode: ToolMode::CamScanner,
                        file_name: filename.clone(),
                        timestamp: now_ms(),
                        page_count: Some(n as u32),
                        item_count: Some(n as u32),
                        duration_ms: Some(now_ms().saturating_sub(started)),
                        status: ActivityStatus::Success,
                    },
                    current_uid,
                );
                if let Some(win) = web_sys::window() {
                    let cb = Closure::once_into_js(move || {
                        if progress_generation.try_get_untracked() == Some(generation) {
                            let _ = progress.try_set(None);
                        }
                    });
                    let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                        cb.unchecked_ref(),
                        1400,
                    );
                }
            };
            if let Some(output) = cached {
                finish_export(&output);
                let _ = busy.try_set(None);
                return;
            }
            let _ = last_export.try_set(None);
            let _ = progress.try_set(Some(ProgressBubbleState {
                kind_import: false,
                format_label: label.clone(),
                message: format!("Preparing {label} export…"),
                percent: 4,
                done: false,
            }));
            yield_browser_paint().await;
            let bg_job = crate::storage::BgJobGuard::start(
                "cam_exp",
                crate::storage::BackgroundJobKind::Export,
                "Cam Scanner",
                format!("{stem} ({})", label),
                n,
            );
            let mut last_yield = now_ms();
            let mut last_ui_update = last_yield;

            let median_of = |mut vals: Vec<f32>| -> f32 {
                if vals.is_empty() {
                    return 0.0;
                }
                vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let mid = vals.len() / 2;
                if vals.len() % 2 == 1 {
                    vals[mid]
                } else {
                    (vals[mid - 1] + vals[mid]) * 0.5
                }
            };
            let (land_med, port_med) = if fmt == ScanExportFormat::Pdf && page_size == ScanPageSize::Fit {
                let mut land = Vec::new();
                let mut port = Vec::new();
                for pg in &snapshot {
                    let (rw, rh) = if pg.rotation % 180 == 90 {
                        (pg.height, pg.width)
                    } else {
                        (pg.width, pg.height)
                    };
                    let target_edge = export_target_max_edge(pg, comp);
                    let long = rw.max(rh).max(1);
                    let (ew, eh) = if target_edge > 0 && long > target_edge {
                        let sc = (target_edge as f32) / (long as f32);
                        (((rw as f32) * sc).max(1.0), ((rh as f32) * sc).max(1.0))
                    } else {
                        (rw as f32, rh as f32)
                    };
                    if ew > eh {
                        land.push(ew * 0.75);
                    } else {
                        port.push(ew * 0.75);
                    }
                }
                (median_of(land), median_of(port))
            } else {
                (0.0, 0.0)
            };

            let push_pdf_page = |writer: &mut IncrementalPdfWriter, w: u32, h: u32, jpeg_bytes: &[u8]| {
                let img_w_pt = ((w as f32) * 0.75).max(20.0);
                let img_h_pt = ((h as f32) * 0.75).max(20.0);
                let (page_w, page_h) = match page_size {
                    ScanPageSize::Fit => {
                        let target_w = if w > h { land_med } else { port_med };
                        let scale = if target_w > 0.0 {
                            target_w / img_w_pt
                        } else {
                            1.0
                        };
                        (
                            img_w_pt * scale + margin_pt * 2.0,
                            img_h_pt * scale + margin_pt * 2.0,
                        )
                    }
                    ScanPageSize::A4 | ScanPageSize::Letter => {
                        let (bw, bh) = if page_size == ScanPageSize::A4 {
                            (595.28f32, 841.89f32)
                        } else {
                            (612.0f32, 792.0f32)
                        };
                        if img_w_pt > img_h_pt {
                            (bh, bw)
                        } else {
                            (bw, bh)
                        }
                    }
                };
                let mut page = PdfImagePage {
                    width_pt: page_w,
                    height_pt: page_h,
                    pixel_width: w,
                    pixel_height: h,
                    jpeg_bytes,
                    draw_rect: None,
                };
                page.fit_placement(margin_pt);
                writer.push_page(&page);
            };

            let estimated_pdf_bytes: usize = if fmt == ScanExportFormat::Pdf {
                snapshot
                    .iter()
                    .map(|p| p.jpeg_byte_len.max(48_000))
                    .sum::<usize>()
                    .saturating_add(n.saturating_mul(1024))
            } else {
                0
            };
            let mut pdf_writer = (fmt == ScanExportFormat::Pdf)
                .then(|| IncrementalPdfWriter::with_capacity(n, estimated_pdf_bytes));
            let mut single_image = None;
            let mut image_archive = (fmt != ScanExportFormat::Pdf && n > 1)
                .then(|| StoredZipWriter::with_capacity(n.saturating_mul(240_000), n));
            let mut store_image = |i: usize, data: Cow<'_, [u8]>| {
                if let Some(zip) = image_archive.as_mut() {
                    let path = format!("{stem}_page_{:03}.{}", i + 1, fmt.ext());
                    zip.add_file(&path, &data);
                } else {
                    single_image = Some(data.into_owned());
                }
            };

            for (i, p) in snapshot.iter().enumerate() {
                let p_jpeg = p.jpeg_bytes();
                let pct = 5 + (((i + 1) * 86) / n.max(1)) as u8;
                let now = now_ms();
                if i == 0 || i + 1 == n || now.saturating_sub(last_ui_update) >= 90 {
                    last_ui_update = now;
                    bg_job.update(i + 1);
                    let _ = busy.try_set(Some(format!("Processing page {} of {n}…", i + 1)));
                    let _ = progress.try_set(Some(ProgressBubbleState {
                        kind_import: false,
                        format_label: label.clone(),
                        message: format!("Exporting page {} of {n}…", i + 1),
                        percent: pct.min(94),
                        done: false,
                    }));
                }
                maybe_yield_browser_paint(&mut last_yield).await;

                let untouched_jpeg = if allow_jpeg_passthrough && is_untouched_original_page(p) {
                    inspect_upright_jpeg_stream(&p_jpeg)
                } else {
                    None
                };

                match fmt {
                    ScanExportFormat::Pdf => {
                        if let Some(info) =
                            untouched_jpeg.filter(|inf| inf.pdf_device_rgb_compatible)
                        {
                            if let Some(writer) = pdf_writer.as_mut() {
                                push_pdf_page(
                                    writer,
                                    info.width,
                                    info.height,
                                    &p_jpeg[..info.trimmed_len],
                                );
                            }
                            continue;
                        }

                        let target_edge = export_target_max_edge(p, comp);
                        let (out_rgba, ow, oh) = match render_scan_page_rgba_export(p, target_edge) {
                            Ok((rgba, w, h)) => {
                                if target_edge > 0 && w.max(h) > target_edge {
                                    let sc = (target_edge as f32) / (w.max(h) as f32);
                                    resize_owned_rgba_smooth(rgba, w, h, sc)
                                } else {
                                    (rgba, w, h)
                                }
                            }
                            Err(e) => {
                                toast.error(format!("Page {} render failed: {e}", i + 1));
                                let _ = busy.try_set(None);
                                let _ = progress.try_set(None);
                                return;
                            }
                        };
                        drop(p_jpeg);

                        maybe_yield_browser_paint(&mut last_yield).await;
                        match encode_rgba_jpeg_white_bg(&out_rgba, ow, oh, jpeg_q) {
                            Ok(jpeg_bytes) => {
                                drop(out_rgba);
                                if let Some(writer) = pdf_writer.as_mut() {
                                    push_pdf_page(writer, ow, oh, &jpeg_bytes);
                                }
                            }
                            Err(e) => {
                                toast.error(format!("Page {} encode failed: {e}", i + 1));
                                let _ = busy.try_set(None);
                                let _ = progress.try_set(None);
                                return;
                            }
                        }
                    }
                    ScanExportFormat::Jpg | ScanExportFormat::Png => {
                        let is_png = fmt == ScanExportFormat::Png;
                        if !is_png {
                            if let Some(info) = untouched_jpeg {
                                store_image(i, Cow::Borrowed(&p_jpeg[..info.trimmed_len]));
                                continue;
                            }
                        }

                        let target_edge = export_target_max_edge(p, comp);
                        let (out_rgba, ow, oh) = match render_scan_page_rgba_export(p, target_edge) {
                            Ok((rgba, w, h)) => {
                                if target_edge > 0 && w.max(h) > target_edge {
                                    let sc = (target_edge as f32) / (w.max(h) as f32);
                                    resize_owned_rgba_smooth(rgba, w, h, sc)
                                } else {
                                    (rgba, w, h)
                                }
                            }
                            Err(e) => {
                                toast.error(format!("Page {} render failed: {e}", i + 1));
                                let _ = busy.try_set(None);
                                let _ = progress.try_set(None);
                                return;
                            }
                        };
                        drop(p_jpeg);

                        maybe_yield_browser_paint(&mut last_yield).await;
                        let encoded_res = if is_png {
                            encode_rgba_png(&out_rgba, ow, oh)
                        } else {
                            encode_rgba_jpeg_white_bg(&out_rgba, ow, oh, jpeg_q)
                        };
                        drop(out_rgba);
                        match encoded_res {
                            Ok(bytes) => store_image(i, Cow::Owned(bytes)),
                            Err(e) => {
                                toast.error(format!("Page {} encode failed: {e}", i + 1));
                                let _ = busy.try_set(None);
                                let _ = progress.try_set(None);
                                return;
                            }
                        }
                    }
                }
            }

            let _ = progress.try_set(Some(ProgressBubbleState {
                kind_import: false,
                format_label: label.clone(),
                message: format!("Finalizing {label}…"),
                percent: 96,
                done: false,
            }));
            yield_browser_paint().await;

            let export_result: Result<(Vec<u8>, &'static str, String), String> = match fmt {
                ScanExportFormat::Pdf => {
                    let pdf_bytes = pdf_writer
                        .map(|w| w.finish(&[]))
                        .unwrap_or_default();
                    Ok((pdf_bytes, "application/pdf", format!("{stem}.pdf")))
                }
                ScanExportFormat::Jpg | ScanExportFormat::Png => {
                    let ext = fmt.ext();
                    if let Some(zip) = image_archive {
                        Ok((zip.finish(), "application/zip", format!("{stem}_{ext}.zip")))
                    } else if let Some(bytes) = single_image {
                        let mime = if fmt == ScanExportFormat::Png {
                            "image/png"
                        } else {
                            "image/jpeg"
                        };
                        Ok((bytes, mime, format!("{stem}_page_001.{ext}")))
                    } else {
                        Err("Missing encoded page".to_string())
                    }
                }
            };

            match export_result {
                Ok(output) => {
                    let output = Arc::new(output);
                    if output.0.len() <= MAX_CACHED_EXPORT_BYTES {
                        let _ = last_export.try_set(Some((cache_key, Arc::clone(&output))));
                    }
                    finish_export(&output);
                }
                Err(e) => {
                    toast.error(format!("Export failed: {e}"));
                    let _ = progress.try_set(None);
                }
            }
            let _ = busy.try_set(None);
        });
    };

    let _can_web_share = Signal::derive(move || {
        web_sys::window()
            .map(|w| {
                js_sys::Reflect::has(&w.navigator(), &wasm_bindgen::JsValue::from_str("share"))
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    });

    let _share_pdf_document = move || {
        let snapshot = pages.get_untracked();
        if snapshot.is_empty() || busy.get_untracked().is_some() {
            return;
        }
        let st = settings.get_untracked();
        let comp = compression.get_untracked();
        let jpeg_q = comp
            .map(|c| c.quality)
            .unwrap_or_else(|| base_jpeg_quality(&st));
        let page_size = st.scan_page_size.unwrap_or(ScanPageSize::Fit);
        let margin_pt = margin_points(st.scan_margin.unwrap_or(ScanMargin::None));
        let title = doc_name.get_untracked();
        let stem = safe_file_name(&title);
        wasm_bindgen_futures::spawn_local(async move {
            busy.set(Some("Preparing PDF to share…".to_string()));
            yield_browser_paint().await;
            let mut writer = IncrementalPdfWriter::with_capacity(
                snapshot.len(),
                snapshot.len().saturating_mul(180_000),
            );
            for p in &snapshot {
                yield_browser_paint().await;
                if comp.is_none() && is_untouched_original_page(p) {
                    let p_jpeg = p.jpeg_bytes();
                    if let Some(info) = inspect_upright_jpeg_stream(&p_jpeg)
                        .filter(|inf| inf.pdf_device_rgb_compatible)
                    {
                        let img_w_pt = ((info.width as f32) * 0.75).max(20.0);
                        let img_h_pt = ((info.height as f32) * 0.75).max(20.0);
                        let (page_w, page_h) = match page_size {
                            ScanPageSize::Fit => (img_w_pt + margin_pt * 2.0, img_h_pt + margin_pt * 2.0),
                            ScanPageSize::A4 | ScanPageSize::Letter => {
                                let (bw, bh) = if page_size == ScanPageSize::A4 {
                                    (595.28f32, 841.89f32)
                                } else {
                                    (612.0f32, 792.0f32)
                                };
                                if img_w_pt > img_h_pt { (bh, bw) } else { (bw, bh) }
                            }
                        };
                        let page = PdfImagePage {
                            width_pt: page_w,
                            height_pt: page_h,
                            pixel_width: info.width,
                            pixel_height: info.height,
                            jpeg_bytes: &p_jpeg[..info.trimmed_len],
                            draw_rect: None,
                        }
                        .with_fitted_placement(margin_pt);
                        writer.push_page(&page);
                        continue;
                    }
                }
                let target_edge = export_target_max_edge(p, comp);
                if let Ok((raw_rgba, rw, rh)) = render_scan_page_rgba_export(p, target_edge) {
                    let (rgba, w, h) = if target_edge > 0 && rw.max(rh) > target_edge {
                        let sc = (target_edge as f32) / (rw.max(rh) as f32);
                        resize_owned_rgba_smooth(raw_rgba, rw, rh, sc)
                    } else {
                        (raw_rgba, rw, rh)
                    };
                    let img_w_pt = ((w as f32) * 0.75).max(20.0);
                    let img_h_pt = ((h as f32) * 0.75).max(20.0);
                    let (page_w, page_h) = match page_size {
                        ScanPageSize::Fit => (img_w_pt + margin_pt * 2.0, img_h_pt + margin_pt * 2.0),
                        ScanPageSize::A4 | ScanPageSize::Letter => {
                            let (bw, bh) = if page_size == ScanPageSize::A4 {
                                (595.28f32, 841.89f32)
                            } else {
                                (612.0f32, 792.0f32)
                            };
                            if img_w_pt > img_h_pt {
                                (bh, bw)
                            } else {
                                (bw, bh)
                            }
                        }
                    };
                    if let Ok(pp) = PdfImagePage::from_rgba_fitted(
                        &rgba, w, h, page_w, page_h, margin_pt, jpeg_q,
                    ) {
                        writer.push_page(&pp);
                    }
                }
            }
            busy.set(None);
            if writer.page_count() == 0 {
                return;
            }
            let pdf_bytes = writer.finish(&[]);
            let fname = format!("{stem}.pdf");
            if let Some(win) = web_sys::window() {
                let nav = win.navigator();
                let u8arr = js_sys::Uint8Array::from(pdf_bytes.as_slice());
                let parts = js_sys::Array::of1(&u8arr);
                let bag = web_sys::FilePropertyBag::new();
                bag.set_type("application/pdf");
                if let Ok(file) =
                    web_sys::File::new_with_u8_array_sequence_and_options(&parts, &fname, &bag)
                {
                    let files_arr = js_sys::Array::of1(&file);
                    let share_data = js_sys::Object::new();
                    let _ = js_sys::Reflect::set(
                        &share_data,
                        &wasm_bindgen::JsValue::from_str("title"),
                        &wasm_bindgen::JsValue::from_str(&title),
                    );
                    let _ = js_sys::Reflect::set(
                        &share_data,
                        &wasm_bindgen::JsValue::from_str("files"),
                        &files_arr,
                    );
                    if let Ok(share_fn_val) =
                        js_sys::Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("share"))
                    {
                        if let Ok(share_fn) = share_fn_val.dyn_into::<js_sys::Function>() {
                            if let Ok(prom_val) = share_fn.call1(&nav, &share_data) {
                                if let Ok(prom) = prom_val.dyn_into::<js_sys::Promise>() {
                                    let _ = JsFuture::from(prom).await;
                                    return;
                                }
                            }
                        }
                    }
                }
            }
            let _ = download_bytes(&pdf_bytes, "application/pdf", &fname);
        });
    };

    // CropMagnifier shows on BOTH pointer drag AND keyboard-focused corner (`CamScanner.tsx` line 3101)
    let magnifier_point = Signal::derive(move || -> Option<Pt2> {
        if !crop_mode.get() {
            return None;
        }
        let q = crop_draft.get();
        if let Some(drag) = crop_drag.get() {
            return match drag {
                CropDragState::Corner(c) => Some(corner_get(&q, c)),
                CropDragState::Edge { edge, .. } => {
                    let (ca, cb) = edge_corners(edge);
                    let a = corner_get(&q, ca);
                    let b = corner_get(&q, cb);
                    Some(Pt2 {
                        x: (a.x + b.x) * 0.5,
                        y: (a.y + b.y) * 0.5,
                    })
                }
            };
        }
        focused_corner.get().map(|fc| corner_get(&q, fc))
    });

    let magnifier_source_ready = Signal::derive(move || cached_live_rgba.with(Option::is_some));

    let redo_count = Signal::derive(move || {
        let aid = active_page.get().map(|p| p.id);
        aid.and_then(|id| erase_redo_stacks.get().get(&id).map(|v| v.len()))
            .unwrap_or(0)
    });

    view! {
        <>
            {/* Floating pointer-sort ghost preview (`usePointerSort.ts` portal equivalent) */}
            {move || sort_ghost.get().map(|gh| view! {
                <img
                    node_ref=sort_ghost_ref
                    class="scanner-sort-ghost"
                    src=gh.src
                    alt=""
                    aria-hidden="true"
                    draggable="false"
                    style=format!(
                        "left: 0; top: 0; width: {:.1}px; height: {:.1}px; transform: translate3d({:.1}px, {:.1}px, 0); will-change: transform;",
                        gh.width, gh.height, gh.x, gh.y
                    )
                />
            })}

            {/* Hidden multi-file picker shared across landing & workspace */}
            <input
                node_ref=file_input_ref
                type="file"
                accept="image/*,application/pdf,.pdf,.zip,application/zip"
                multiple
                hidden
                on:change=move |ev| {
                    if let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                        if let Some(fl) = input.files() {
                            handle_file_list(fl);
                        }
                        input.set_value("");
                    }
                }
            />

            {move || match current_screen.get() {
                ScannerScreen::Camera => view! {
                    <div class="scanner-page animate-fadeIn">
                        <ScannerProgressBubble progress=progress />
                        {move || busy.get().map(|b| view! {
                            <div class="scanner-busy" role="status">
                                <Icon kind=IconKind::Loader2 size=15 class="spin" />
                                <span>{b}</span>
                            </div>
                        })}
                        <Show when=move || capture_pending.get()>
                            <div class="scanner-busy" role="status">
                                <Icon kind=IconKind::Loader2 size=15 class="spin" />
                                <span>"Processing captured page…"</span>
                            </div>
                        </Show>
                        {move || capture_error.get().map(|message| view! {
                            <div class="scanner-camera-error" role="alert">{message}</div>
                        })}
                        <div class="scanner-camera">
                            <video node_ref=video_ref playsinline muted class="scanner-camera-video" />
                            <div class="scanner-camera-hint">"Position the page inside the frame, then tap the shutter."</div>
                            <div class="scanner-camera-actions">
                                <button type="button" class="btn quiet btn-sm" disabled=move || capture_pending.get() on:click=move |_| stop_camera()>
                                    <Icon kind=IconKind::X size=15 /><span>"Done"</span>
                                </button>
                                <button
                                    type="button"
                                    class="scanner-shutter"
                                    aria-label="Capture page"
                                    title="Capture page"
                                    disabled=move || capture_pending.get()
                                    on:click=capture_camera_frame
                                >
                                    <Icon kind=IconKind::ScanLine size=24 />
                                </button>
                                <button
                                    type="button"
                                    class="btn quiet btn-sm"
                                    title="Upload images or a PDF instead"
                                    disabled=move || capture_pending.get()
                                    on:click=move |_| {
                                        if let Some(inp) = camera_file_input_ref.get() {
                                            inp.click();
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::ImagePlus size=15 /><span>"Upload"</span>
                                </button>
                            </div>
                            {move || {
                                let n = pages.with(|p| p.len());
                                (n > 0).then(|| view! {
                                    <div class="scanner-camera-count chip accent">
                                        {format!("{n} page{} captured", if n == 1 { "" } else { "s" })}
                                    </div>
                                })
                            }}
                            <input
                                node_ref=camera_file_input_ref
                                type="file"
                                accept="image/*,application/pdf,.pdf"
                                multiple
                                hidden
                                on:change=move |ev| {
                                    if let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                                        if let Some(fl) = input.files() {
                                            handle_file_list(fl);
                                        }
                                        input.set_value("");
                                    }
                                }
                            />
                        </div>
                    </div>
                }.into_any(),

                ScannerScreen::Landing => view! {
                    <div class="scanner-page animate-fadeIn">
                        <ScannerProgressBubble progress=progress />
                        {move || busy.get().map(|b| view! {
                            <div class="scanner-busy" role="status">
                                <Icon kind=IconKind::Loader2 size=15 class="spin" />
                                <span>{b}</span>
                            </div>
                        })}
                        <div
                            class=move || if landing_drag_over.get() { "scanner-landing drag" } else { "scanner-landing" }
                            on:dragover=move |ev| {
                                ev.prevent_default();
                                landing_drag_over.set(true);
                            }
                            on:dragleave=move |_| landing_drag_over.set(false)
                            on:drop=move |ev| {
                                ev.prevent_default();
                                landing_drag_over.set(false);
                                if let Some(dt) = ev.data_transfer() {
                                    if let Some(fl) = dt.files() {
                                        handle_file_list(fl);
                                    }
                                }
                            }
                        >
                            <span class="scanner-landing-icon ch-tint-4">
                                <Icon kind=IconKind::Camera size=26 />
                            </span>
                            <h2>"Cam scanner"</h2>
                            <p>
                                "Photograph a page, or upload images or a PDF. Edges are detected, perspective is corrected, and scanner filters make it look like a real office scan — all locally in your browser."
                            </p>
                            <div class="scanner-landing-actions">
                                <button type="button" class="btn primary" on:click=move |_| start_camera()>
                                    <Icon kind=IconKind::Camera size=16 /><span>"Use camera"</span>
                                </button>
                                <button
                                    type="button"
                                    class="btn secondary"
                                    on:click=move |_| {
                                        if let Some(inp) = file_input_ref.get() {
                                            inp.click();
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::ImagePlus size=16 /><span>"Upload images / PDF"</span>
                                </button>
                            </div>
                            {move || camera_error.get().map(|err| view! {
                                <div class="scanner-camera-error" role="alert">
                                    <Icon kind=IconKind::TriangleAlert size=15 />
                                    <span>{err}</span>
                                </div>
                            })}
                            <span class="scanner-landing-hint">
                                "or drop images / a PDF here · JPG, PNG, PDF · multi-page supported"
                            </span>
                        </div>
                    </div>
                }.into_any(),

                ScannerScreen::Arranging => view! {
                    <div class="scanner-page animate-fadeIn">
                        <ScannerProgressBubble progress=progress />
                        <div class="scanner-arrange-head">
                            <div>
                                <h2 class="scanner-arrange-title">"Rearrange pages"</h2>
                                <span class="text-secondary text-[12.5px]">
                                    {move || {
                                        let n = pages.with(|p| p.len());
                                        format!(
                                            "Drag pages into the order you want — or use the arrows on each page. {n} page{}.",
                                            if n == 1 { "" } else { "s" }
                                        )
                                    }}
                                </span>
                            </div>
                            <div class="flex items-center gap-2">
                                <button
                                    type="button"
                                    class="btn quiet btn-sm"
                                    disabled=move || busy.get().is_some()
                                    title="Automatically detect orientation and rotate all pages upright"
                                    on:click=auto_orient_all
                                >
                                    <Icon kind=IconKind::Compass size=14 /><span>"Auto orient all"</span>
                                </button>
                                <button
                                    type="button"
                                    class="btn primary btn-sm"
                                    on:click=move |_| {
                                        if let Some(sel) = arrange_selected_id.get_untracked() {
                                            active_id.set(Some(sel));
                                        }
                                        arranging.set(false);
                                    }
                                >
                                    <Icon kind=IconKind::Check size=14 /><span>"Done"</span>
                                </button>
                            </div>
                        </div>

                        <div class="scanner-arrange-body">
                            <div class="scanner-arrange-grid" role="listbox" aria-label="Pages to rearrange" attr:data-sort-scroll="">
                                <For
                                    each=move || page_order.get()
                                    key=|id| id.clone()
                                    children=move |pid| {
                                        let pid_idx = pid.clone();
                                        let idx_memo = Memo::new(move |_| {
                                            page_order.with(|ord| ord.iter().position(|x| x == &pid_idx).unwrap_or(0))
                                        });
                                        let total_memo = Memo::new(move |_| page_order.with(Vec::len));
                                        let pid_sel = pid.clone();
                                        let is_sel = Memo::new(move |_| {
                                            let target = arrange_selected_id
                                                .get()
                                                .or_else(|| page_order.with(|ord| ord.first().cloned()));
                                            target.as_deref() == Some(pid_sel.as_str())
                                        });
                                        let pid_thumb = pid.clone();
                                        let thumb_info = Memo::new(move |_| {
                                            if let Some(url) = processed_thumbs.with(|m| m.get(&pid_thumb).map(|(_, u)| u.clone())) {
                                                return (url, true);
                                            }
                                            let fallback = pages.with(|list| {
                                                list.iter()
                                                    .find(|p| p.id == pid_thumb)
                                                    .map(|p| p.thumb_url.clone())
                                                    .unwrap_or_default()
                                            });
                                            (fallback, false)
                                        });
                                        let pid_meta = pid.clone();
                                        let meta_memo = Memo::new(move |_| {
                                            pages.with(|list| {
                                                list.iter()
                                                    .find(|p| p.id == pid_meta)
                                                    .map(|p| (p.name.clone(), p.rotation, filter_label(p.filter)))
                                                    .unwrap_or_else(|| (String::new(), 0, "Original"))
                                            })
                                        });
                                        let pid_click = pid.clone();
                                        let pid_del = pid.clone();
                                        view! {
                                            <div
                                                role="option"
                                                aria-selected=move || is_sel.get().to_string()
                                                title=move || meta_memo.get().0
                                                tabindex="0"
                                                attr:data-sort-index=move || idx_memo.get().to_string()
                                                draggable="true"
                                                class=move || {
                                                    let idx = idx_memo.get();
                                                    let mut cls = String::from("scanner-arrange-tile");
                                                    if is_sel.get() { cls.push_str(" selected"); }
                                                    let d = drag_index.get();
                                                    if d == Some(idx) { cls.push_str(" dragging"); }
                                                    if over_index.get() == Some(idx) && d != Some(idx) && d.is_some() {
                                                        cls.push_str(" over");
                                                    }
                                                    cls
                                                }
                                                on:pointerdown=move |ev| {
                                                    let idx = idx_memo.get_untracked();
                                                    let (src, _) = thumb_info.get_untracked();
                                                    start_pointer_sort(ev, idx, src);
                                                }
                                                on:click=move |ev| {
                                                    if suppress_sort_click.get_untracked() {
                                                        ev.prevent_default();
                                                        ev.stop_propagation();
                                                        suppress_sort_click.set(false);
                                                        return;
                                                    }
                                                    arrange_selected_id.set(Some(pid_click.clone()));
                                                }
                                                on:dragstart=move |ev| {
                                                    if pointer_sort_session.with_value(|slot| slot.is_some()) {
                                                        ev.prevent_default();
                                                    } else {
                                                        drag_index.set(Some(idx_memo.get_untracked()));
                                                    }
                                                }
                                                on:dragover=move |ev| {
                                                    ev.prevent_default();
                                                    let idx = idx_memo.get_untracked();
                                                    if over_index.get_untracked() != Some(idx) {
                                                        over_index.set(Some(idx));
                                                    }
                                                }
                                                on:drop=move |ev| {
                                                    ev.prevent_default();
                                                    if let Some(from) = drag_index.get_untracked() {
                                                        move_page_to(from, idx_memo.get_untracked());
                                                    }
                                                    drag_index.set(None);
                                                    over_index.set(None);
                                                }
                                                on:dragend=move |_| {
                                                    drag_index.set(None);
                                                    over_index.set(None);
                                                }
                                            >
                                                <span class="scanner-thumb-num">{move || idx_memo.get() + 1}</span>
                                                <span class="scanner-arrange-img">
                                                    <img
                                                        src=move || thumb_info.get().0
                                                        alt=move || format!("Page {} preview", idx_memo.get() + 1)
                                                        draggable="false"
                                                        loading="lazy"
                                                        decoding="async"
                                                        style=move || {
                                                            let (_, has_processed) = thumb_info.get();
                                                            if has_processed {
                                                                String::new()
                                                            } else {
                                                                format!("transform: rotate({}deg);", meta_memo.get().1)
                                                            }
                                                        }
                                                    />
                                                </span>
                                                <span class="scanner-arrange-label">
                                                    {move || format!("Page {} · {}", idx_memo.get() + 1, meta_memo.get().2)}
                                                </span>
                                                <span class="scanner-arrange-actions">
                                                    <button
                                                        type="button"
                                                        title="Move earlier"
                                                        disabled=move || idx_memo.get() == 0
                                                        on:click=move |ev| {
                                                            ev.stop_propagation();
                                                            let idx = idx_memo.get_untracked();
                                                            if idx > 0 { move_page_to(idx, idx - 1); }
                                                        }
                                                    >
                                                        <Icon kind=IconKind::ArrowLeft size=13 />
                                                    </button>
                                                    <button
                                                        type="button"
                                                        title="Move later"
                                                        disabled=move || !(idx_memo.get() + 1 < total_memo.get())
                                                        on:click=move |ev| {
                                                            ev.stop_propagation();
                                                            let idx = idx_memo.get_untracked();
                                                            if idx + 1 < total_memo.get_untracked() {
                                                                move_page_to(idx, idx + 1);
                                                            }
                                                        }
                                                    >
                                                        <Icon kind=IconKind::ArrowRight size=13 />
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="danger-text"
                                                        title="Delete page"
                                                        on:click=move |ev| {
                                                            ev.stop_propagation();
                                                            delete_page(pid_del.clone());
                                                        }
                                                    >
                                                        <Icon kind=IconKind::Trash2 size=13 />
                                                    </button>
                                                </span>
                                                <Icon kind=IconKind::GripVertical size=15 class="scanner-arrange-grip" />
                                            </div>
                                        }
                                    }
                                />
                            </div>

                            {move || {
                                let sel = pages.with(|list| {
                                    let target = arrange_selected_id.get();
                                    let found = target
                                        .as_deref()
                                        .and_then(|id| list.iter().enumerate().find(|(_, p)| p.id == id))
                                        .or_else(|| list.first().map(|p| (0, p)));
                                    found.map(|(i, p)| {
                                        (
                                            p.id.clone(),
                                            i + 1,
                                            list.len(),
                                            filter_label(p.filter),
                                            page_render_sig(p),
                                            p.thumb_url.clone(),
                                        )
                                    })
                                });
                                sel.map(|(sel_id, sel_idx, total_len, flabel, sig, fallback_thumb)| {
                                    let preview_url = arrange_preview_url
                                        .with(|slot| {
                                            slot.as_ref()
                                                .and_then(|(s, u)| if s == &sig { Some(u.clone()) } else { None })
                                        })
                                        .or_else(|| {
                                            processed_thumbs.with(|m| m.get(&sel_id).map(|(_, u)| u.clone()))
                                        })
                                        .unwrap_or(fallback_thumb);
                                    view! {
                                        <aside class="scanner-arrange-preview" aria-label="Selected page preview">
                                            <div class="scanner-arrange-preview-head">
                                                <strong>{format!("Page {sel_idx} of {total_len}")}</strong>
                                                <span class="text-secondary text-[12px]">{flabel}</span>
                                            </div>
                                            <div class="scanner-arrange-preview-frame">
                                                <img
                                                    src=preview_url
                                                    alt=format!("Full preview of page {sel_idx}")
                                                    draggable="false"
                                                />
                                            </div>
                                            <p class="scanner-side-note">
                                                "Tap a page to preview it here. Drag a page tile or use the arrows to reorder."
                                            </p>
                                        </aside>
                                    }
                                })
                            }}
                        </div>
                    </div>
                }.into_any(),

                ScannerScreen::Editor => view! {
                    /* ---------- Persistent Main Editor Workspace ---------- */
                    <div
                        class=move || {
                            let mut cls = String::from("scanner-page editor-mode animate-fadeIn");
                            if crop_mode.get() {
                                cls.push_str(" crop-active");
                            } else if erase_mode.get() {
                                cls.push_str(" erase-active");
                            }
                            if editor_drag_over.get() {
                                cls.push_str(" editor-drag-over");
                            }
                            cls
                        }
                        on:dragover=move |ev| {
                            if drag_index.get_untracked().is_none() {
                                ev.prevent_default();
                                editor_drag_over.set(true);
                            }
                        }
                        on:dragleave=move |_| editor_drag_over.set(false)
                        on:drop=move |ev| {
                            if drag_index.get_untracked().is_none() {
                                ev.prevent_default();
                                editor_drag_over.set(false);
                                if let Some(dt) = ev.data_transfer() {
                                    if let Some(fl) = dt.files() {
                                        handle_file_list(fl);
                                    }
                                }
                            }
                        }
                    >
                        <ScannerProgressBubble progress=progress />
                        {move || busy.get().map(|b| view! {
                            <div class="scanner-busy" role="status">
                                <Icon kind=IconKind::Loader2 size=15 class="spin" />
                                <span>{b}</span>
                            </div>
                        })}

                        {move || editor_drag_over.get().then(|| view! {
                            <div class="scanner-drop-overlay animate-fadeIn pointer-events-none">
                                <div class="scanner-drop-overlay-card">
                                    <div class="scanner-drop-overlay-icon">
                                        <Icon kind=IconKind::Plus size=32 />
                                    </div>
                                    <h3 class="text-base font-bold text-ink mb-1">"Add to Scanner"</h3>
                                    <p class="text-xs text-secondary">"Drop image or PDF files to add them as new pages"</p>
                                </div>
                            </div>
                        })}

                        {/* Top Toolbar */}
                        <div class=move || {
                            if crop_mode.get() || erase_mode.get() {
                                "scanner-toolbar scanner-toolbar-editing"
                            } else {
                                "scanner-toolbar"
                            }
                        }>
                            <div class="field-group">
                                <input
                                    class="scanner-name-input"
                                    type="text"
                                    aria-label="Document name"
                                    placeholder="Document name"
                                    prop:value=move || doc_name.get()
                                    on:input=move |ev| doc_name.set(event_target_value(&ev))
                                />
                                <div class="scanner-export-wrap">
                                    <button
                                        type="button"
                                        class="btn primary btn-sm"
                                        aria-haspopup="menu"
                                        aria-expanded=move || export_menu_open.get().to_string()
                                        disabled=move || busy.get().is_some()
                                        on:click=move |_| export_menu_open.update(|o| *o = !*o)
                                    >
                                        {move || if busy.get().is_some() {
                                            view! { <Icon kind=IconKind::Loader2 size=15 class="spin" /> }.into_any()
                                        } else {
                                            view! { <Icon kind=IconKind::Download size=15 /> }.into_any()
                                        }}
                                        <span>
                                            {move || {
                                                if let Some(p) = progress.get() {
                                                    if !p.kind_import {
                                                        return if p.done {
                                                            "Exported".to_string()
                                                        } else {
                                                            format!("Exporting ({}%)", p.percent)
                                                        };
                                                    }
                                                }
                                                busy.get().unwrap_or_else(|| "Export".to_string())
                                            }}
                                        </span>
                                        <Icon kind=IconKind::ChevronDown size=14 class="scanner-export-caret" />
                                    </button>

                                    {move || export_menu_open.get().then(|| view! {
                                        <>
                                            <div class="scanner-menu-backdrop" on:click=move |_| export_menu_open.set(false) />
                                            <div class="scanner-export-menu" role="menu" aria-label="Export format">
                                                <button
                                                    type="button"
                                                    role="menuitem"
                                                    on:click=move |_| {
                                                        export_menu_open.set(false);
                                                        run_export(ScanExportFormat::Pdf);
                                                    }
                                                >
                                                    <Icon kind=IconKind::FileText size=15 />
                                                    <span>"Download as PDF"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    role="menuitem"
                                                    on:click=move |_| {
                                                        export_menu_open.set(false);
                                                        run_export(ScanExportFormat::Jpg);
                                                    }
                                                >
                                                    <Icon kind=IconKind::Image size=15 />
                                                    <span>"Download as JPG"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    role="menuitem"
                                                    on:click=move |_| {
                                                        export_menu_open.set(false);
                                                        run_export(ScanExportFormat::Png);
                                                    }
                                                >
                                                    <Icon kind=IconKind::Image size=15 />
                                                    <span>"Download as PNG"</span>
                                                </button>
                                            </div>
                                        </>
                                    })}
                                </div>

                                <button
                                    type="button"
                                    class="icon-button bordered scanner-rename-btn scanner-rename-btn-compact"
                                    aria-label="Rename document"
                                    title="Rename document"
                                    on:click=move |_| {
                                        rename_draft.set(doc_name.get_untracked());
                                        rename_open.set(true);
                                    }
                                >
                                    <Icon kind=IconKind::Pencil size=15 />
                                </button>
                            </div>

                            {move || {
                                if !erase_mode.get() && !crop_mode.get() {
                                    view! {
                                        <div class="field-group">
                                            <button
                                                type="button"
                                                class="icon-button bordered"
                                                aria-label="Undo"
                                                title="Undo (Ctrl+Z)"
                                                disabled=move || undo_stack.with(|s| s.is_empty()) || busy.get().is_some() || is_importing.get()
                                                on:click=move |_| undo_doc_action()
                                            >
                                                <Icon kind=IconKind::Undo2 size=15 />
                                            </button>
                                            <button
                                                type="button"
                                                class="icon-button bordered"
                                                aria-label="Redo"
                                                title="Redo (Ctrl+Y)"
                                                disabled=move || redo_stack.with(|s| s.is_empty()) || busy.get().is_some() || is_importing.get()
                                                on:click=move |_| redo_doc_action()
                                            >
                                                <Icon kind=IconKind::Redo2 size=15 />
                                            </button>
                                            <button type="button" class="btn secondary btn-sm" aria-label="Camera" on:click=move |_| start_camera()>
                                                <Icon kind=IconKind::Camera size=15 /><span class="hide-sm">"Camera"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class="btn secondary btn-sm"
                                                aria-label="Add images or PDF"
                                                on:click=move |_| {
                                                    if let Some(inp) = file_input_ref.get() {
                                                        inp.click();
                                                    }
                                                }
                                            >
                                                <Icon kind=IconKind::Plus size=15 /><span class="hide-sm">"Add images / PDF"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class="btn secondary btn-sm"
                                                disabled=move || pages.with(|p| p.len()) < 2
                                                aria-label="Rearrange pages"
                                                title=move || if pages.with(|p| p.len()) < 2 { "Add at least two pages to rearrange" } else { "Reorder pages" }
                                                on:click=move |_| {
                                                    crop_mode.set(false);
                                                    arrange_selected_id.set(active_page.get_untracked().map(|p| p.id));
                                                    arranging.set(true);
                                                }
                                            >
                                                <Icon kind=IconKind::ListOrdered size=15 /><span class="hide-sm">"Rearrange"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class=move || if compression.get().is_some() { "btn btn-sm" } else { "btn secondary btn-sm" }
                                                aria-label="Compress"
                                                disabled=move || busy.get().is_some()
                                                title=move || match compression.get() {
                                                    Some(c) => format!("Compression on ({}%)", c.level),
                                                    None => "Compress file size".to_string(),
                                                }
                                                on:click=move |_| compress_open.set(true)
                                            >
                                                <Icon kind=IconKind::Minimize2 size=15 /><span class="hide-sm">"Compress"</span>
                                            </button>
                                        </div>
                                    }.into_any()
                                } else {
                                    let idx = active_page_index.get() + 1;
                                    let tot = pages.with(|p| p.len());
                                    let is_erase = erase_mode.get();
                                    view! {
                                        <div class="field-group scanner-mode-status">
                                            <span class="scanner-mode-chip">
                                                {if is_erase {
                                                    view! {
                                                        <>
                                                            <Icon kind=IconKind::Eraser size=13 />
                                                            <span>{format!("Clean up · Page {idx} of {tot}")}</span>
                                                        </>
                                                    }.into_any()
                                                } else {
                                                    view! {
                                                        <>
                                                            <Icon kind=IconKind::Crop size=13 />
                                                            <span>{format!("Crop · Page {idx} of {tot}")}</span>
                                                        </>
                                                    }.into_any()
                                                }}
                                            </span>
                                            {move || (crop_mode.get() && snapped_corner.get().is_some() && edge_snapping.get() && active_handle.get().is_some()).then(|| view! {
                                                <span class="scanner-snap-status" role="status" aria-live="polite">
                                                    <Icon kind=IconKind::Magnet size=13 />
                                                    <span>"Snap edges"</span>
                                                </span>
                                            })}
                                        </div>
                                    }.into_any()
                                }
                            }}
                        </div>

                        {/* Workspace Grid: Preview Column + Side Panel */}
                        <div class="scanner-workspace">
                            <div class="scanner-preview-col">
                                <div class="scanner-canvas-wrap">
                                    <div class="scanner-canvas-frame">
                                        <canvas node_ref=preview_canvas_ref class="scanner-canvas" aria-label="Scanned page preview" />

                                        {/* Perspective Crop Overlay */}
                                        {move || crop_mode.get().then(|| {
                                            let mask_d = move || {
                                                let q = crop_draft.get();
                                                format!(
                                                    "M0 0 H100 V100 H0 Z M{:.3} {:.3} L{:.3} {:.3} L{:.3} {:.3} L{:.3} {:.3} Z",
                                                    q.tl.x * 100.0, q.tl.y * 100.0,
                                                    q.tr.x * 100.0, q.tr.y * 100.0,
                                                    q.br.x * 100.0, q.br.y * 100.0,
                                                    q.bl.x * 100.0, q.bl.y * 100.0,
                                                )
                                            };
                                            let poly_pts = move || {
                                                let q = crop_draft.get();
                                                format!(
                                                    "{:.3},{:.3} {:.3},{:.3} {:.3},{:.3} {:.3},{:.3}",
                                                    q.tl.x * 100.0, q.tl.y * 100.0,
                                                    q.tr.x * 100.0, q.tr.y * 100.0,
                                                    q.br.x * 100.0, q.br.y * 100.0,
                                                    q.bl.x * 100.0, q.bl.y * 100.0,
                                                )
                                            };
                                            view! {
                                                <div
                                                    node_ref=crop_layer_ref
                                                    class="scanner-crop-layer"
                                                    role="application"
                                                    aria-label="Crop outline. Drag the corner handles to set the page corners, or the side handles to move an edge."
                                                    on:pointerdown=on_crop_pointer_down
                                                    on:pointermove=on_crop_pointer_move
                                                    on:pointerup=on_crop_pointer_up
                                                    on:pointercancel=on_crop_pointer_up
                                                    on:lostpointercapture=on_crop_pointer_up
                                                    on:dragstart=move |ev| ev.prevent_default()
                                                    on:contextmenu=move |ev| ev.prevent_default()
                                                >
                                                    <CropMagnifier
                                                        source_canvas=preview_canvas_ref
                                                        source_ready=magnifier_source_ready
                                                        point=magnifier_point
                                                    />
                                                    <svg class="scanner-crop-svg" viewBox="0 0 100 100" preserveAspectRatio="none">
                                                        <path class="scanner-crop-mask" fill-rule="evenodd" d=mask_d />
                                                        <polygon
                                                            class="scanner-crop-polygon"
                                                            points=poly_pts
                                                            fill="none"
                                                            stroke="#22c55e"
                                                            stroke-width="0.8"
                                                            vector-effect="non-scaling-stroke"
                                                        />
                                                        <g class="scanner-crop-grid" visibility=move || if active_handle.get().is_some() { "visible" } else { "hidden" } stroke="rgba(255, 255, 255, 0.45)" stroke-width="0.5" stroke-dasharray="1.5 1.5" vector-effect="non-scaling-stroke">
                                                            {[ (QuadEdge::Top, QuadEdge::Bottom), (QuadEdge::Left, QuadEdge::Right) ]
                                                                .into_iter().flat_map(|(first, second)| [1.0f32, 2.0].map(|step| (first, second, step)))
                                                                .map(|(first, second, step)| {
                                                                    let at = move |edge, axis: fn(Pt2) -> f32| {
                                                                        let q = crop_draft.get();
                                                                        let (mut a, mut b) = edge_corners(edge);
                                                                        if matches!(edge, QuadEdge::Bottom | QuadEdge::Left) {
                                                                            std::mem::swap(&mut a, &mut b);
                                                                        }
                                                                        ((axis(corner_get(&q, a)) * (3.0 - step)
                                                                            + axis(corner_get(&q, b)) * step) / 3.0 * 100.0).to_string()
                                                                    };
                                                                    view! { <line
                                                                        x1=move || at(first, |p| p.x)
                                                                        y1=move || at(first, |p| p.y)
                                                                        x2=move || at(second, |p| p.x)
                                                                        y2=move || at(second, |p| p.y)
                                                                    /> }
                                                                }).collect_view()}
                                                        </g>
                                                        {move || snap_lock.get().map(|lock| view! {
                                                            <g class="scanner-snap-reticle" stroke="#10b981" stroke-width="2">
                                                                {lock.b.map(|b| view! {
                                                                    <line
                                                                        x1=(lock.a.x * 100.0).to_string()
                                                                        y1=(lock.a.y * 100.0).to_string()
                                                                        x2=(b.x * 100.0).to_string()
                                                                        y2=(b.y * 100.0).to_string()
                                                                        vector-effect="non-scaling-stroke"
                                                                    />
                                                                })}
                                                                {lock.b.is_none().then(|| view! {
                                                                    <circle
                                                                        cx=(lock.a.x * 100.0).to_string()
                                                                        cy=(lock.a.y * 100.0).to_string()
                                                                        r="3.5"
                                                                        fill="none"
                                                                        stroke-dasharray="1.2 1.2"
                                                                        vector-effect="non-scaling-stroke"
                                                                    />
                                                                })}
                                                            </g>
                                                        })}
                                                    </svg>

                                                    {/* 4 Corner Handles */}
                                                    {[
                                                        (QuadCorner::Tl, "Top left"),
                                                        (QuadCorner::Tr, "Top right"),
                                                        (QuadCorner::Br, "Bottom right"),
                                                        (QuadCorner::Bl, "Bottom left"),
                                                    ].into_iter().map(|(c, name)| {
                                                        view! {
                                                            <button
                                                                type="button"
                                                                aria-label=format!("{name} crop corner. Arrow keys move one pixel; Shift moves ten.")
                                                                class="scanner-crop-handle"
                                                                class:active=move || active_handle.get() == Some(ActiveCropHandle::Corner(c))
                                                                class:snapped=move || snapped_corner.get() == Some(c)
                                                                style=move || {
                                                                    let pt = corner_get(&crop_draft.get(), c);
                                                                    format!("left: {:.3}%; top: {:.3}%;", pt.x * 100.0, pt.y * 100.0)
                                                                }
                                                                on:focus=move |_| focused_corner.set(Some(c))
                                                                on:blur=move |_| focused_corner.set(None)
                                                                on:keydown=move |ev| nudge_crop_corner(ev, c)
                                                            />
                                                        }
                                                    }).collect_view()}

                                                    {/* 4 Mid-Edge Handles */}
                                                    {[
                                                        QuadEdge::Top,
                                                        QuadEdge::Right,
                                                        QuadEdge::Bottom,
                                                        QuadEdge::Left,
                                                    ].into_iter().map(|edge| {
                                                        let (ca, cb) = edge_corners(edge);
                                                        view! {
                                                            <span
                                                                class="scanner-crop-handle mid"
                                                                class:active=move || active_handle.get() == Some(ActiveCropHandle::Edge(edge))
                                                                style=move || {
                                                                    let q = crop_draft.get();
                                                                    let a = corner_get(&q, ca);
                                                                    let b = corner_get(&q, cb);
                                                                    format!("left: {:.3}%; top: {:.3}%;", (a.x + b.x) * 50.0, (a.y + b.y) * 50.0)
                                                                }
                                                            />
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            }
                                        })}

                                        {/* Clean-up / Stain Eraser Overlay */}
                                        {move || erase_mode.get().then(|| view! {
                                            <div
                                                node_ref=erase_layer_ref
                                                class="scanner-erase-layer"
                                                role="application"
                                                aria-label=move || if cleanup_brush.get() == EraseMode::Erase {
                                                    "Erase brush. Brush over marks or stains to remove them."
                                                } else {
                                                    "Restore brush. Brush over erased areas to restore the original pixels."
                                                }
                                                on:pointerdown=on_erase_pointer_down
                                                on:pointermove=on_erase_pointer_move
                                                on:pointerup=on_erase_pointer_up
                                                on:pointercancel=on_erase_pointer_cancel
                                                on:pointerleave=move |_| hide_erase_ring()
                                                on:wheel=move |ev: web_sys::WheelEvent| {
                                                    ev.prevent_default();
                                                    let wx = ev.client_x() as f32;
                                                    let wy = ev.client_y() as f32;
                                                    let factor = (-(ev.delta_y() as f32) * 0.0015).exp();
                                                    zoom_at_point(
                                                        wx,
                                                        wy,
                                                        zoom_pct.get_untracked() * factor,
                                                    );
                                                    let _ = update_erase_cursor(wx, wy);
                                                }
                                            >
                                                <div
                                                    node_ref=erase_ring_ref
                                                    class="scanner-erase-ring"
                                                    attr:data-mode=move || if cleanup_brush.get() == EraseMode::Erase { "erase" } else { "restore" }
                                                />
                                            </div>
                                        })}
                                    </div>
                                </div>

                                {/* Bottom Contextual Action Bar under Canvas */}
                                {move || {
                                    if crop_mode.get() {
                                        let idx = active_page_index.get() + 1;
                                        let tot = pages.with(|p| p.len());
                                        view! {
                                            <div class="scanner-crop-actions" role="group" aria-label="Crop controls">
                                                <div class="scanner-crop-tools" role="group" aria-label="Crop tools">
                                                    <button
                                                        type="button"
                                                        aria-label="Snap to detected edges"
                                                        aria-pressed=move || edge_snapping.get().to_string()
                                                        title=move || if edge_snapping.get() {
                                                            "Edge snapping is ON (aligns to detected crop edges)"
                                                        } else {
                                                            "Edge snapping is OFF"
                                                        }
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        on:click=move |_| edge_snapping.update(|v| *v = !*v)
                                                    >
                                                        <Icon kind=IconKind::Magnet size=14 />
                                                        <span class="hide-sm">
                                                            {move || if edge_snapping.get() { "Snap: ON" } else { "Snap: OFF" }}
                                                        </span>
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        title="Rotate counter-clockwise 90°"
                                                        aria-label="Rotate counter-clockwise"
                                                        on:click=move |_| rotate_active(-1)
                                                    >
                                                        <Icon kind=IconKind::RotateCcw size=14 />
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        title="Rotate clockwise 90°"
                                                        aria-label="Rotate clockwise"
                                                        on:click=move |_| rotate_active(1)
                                                    >
                                                        <Icon kind=IconKind::RotateCw size=14 />
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        title="Auto-detect text direction and orient upright"
                                                        aria-label="Auto orient"
                                                        on:click=auto_orient_active
                                                    >
                                                        <Icon kind=IconKind::Compass size=14 />
                                                        <span class="hide-sm">"Auto orient"</span>
                                                    </button>
                                                    <button
                                                        type="button"
                                                        aria-pressed=move || same_quad(&crop_draft.get(), &FULL_IMAGE_QUAD).to_string()
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        title="Use the whole image"
                                                        aria-label="Use the whole image"
                                                        on:click=move |_| {
                                                            crop_manual.set(true);
                                                            snapped_corner.set(None);
                                                            snap_lock.set(None);
                                                            crop_draft.set(FULL_IMAGE_QUAD);
                                                        }
                                                    >
                                                        <Icon kind=IconKind::Maximize2 size=14 />
                                                        <span class="hide-sm">"Whole image"</span>
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm scanner-crop-tool-btn"
                                                        title="Auto-detect page edges"
                                                        aria-label="Auto-detect page edges"
                                                        on:click=detect_crop_now
                                                    >
                                                        <Icon kind=IconKind::ScanLine size=14 />
                                                        <span class="hide-sm">"Auto detect"</span>
                                                    </button>
                                                </div>
                                                {(tot > 1).then(|| view! {
                                                    <div class="scanner-crop-navigation" role="group" aria-label="Crop page navigation">
                                                        <button
                                                            type="button"
                                                            class="scanner-crop-nav"
                                                            aria-label="Apply edits and go to previous page"
                                                            title="Apply edits and go to previous page"
                                                            on:click=move |_| shift_crop_page(-1)
                                                        >
                                                            <Icon kind=IconKind::ChevronLeft size=20 />
                                                        </button>
                                                        <span class="scanner-crop-pagechip" aria-live="polite">
                                                            {format!("{idx} of {tot}")}
                                                        </span>
                                                        <button
                                                            type="button"
                                                            class="scanner-crop-nav"
                                                            aria-label="Apply edits and go to next page"
                                                            title="Apply edits and go to next page"
                                                            on:click=move |_| shift_crop_page(1)
                                                        >
                                                            <Icon kind=IconKind::ChevronRight size=20 />
                                                        </button>
                                                    </div>
                                                })}
                                                <div class="scanner-crop-confirm-actions" role="group" aria-label="Crop changes">
                                                    <button type="button" class="btn secondary btn-sm" aria-label="Cancel crop" title="Cancel crop" on:click=move |_| cancel_crop()>
                                                        <Icon kind=IconKind::X size=18 /><span>"Cancel"</span>
                                                    </button>
                                                    <button type="button" class="btn primary btn-sm scanner-crop-done-btn" aria-label="Apply crop" title="Apply crop" on:click=apply_crop>
                                                        <Icon kind=IconKind::Check size=18 /><span>"Apply crop"</span>
                                                    </button>
                                                </div>
                                                <span class="scanner-crop-hint scanner-detection-status">
                                                    "Drag the corners or focus one and use the arrow keys."
                                                </span>
                                            </div>
                                        }.into_any()
                                    } else if erase_mode.get() {
                                        view! {
                                            <div class="scanner-erase-bar" role="toolbar" aria-label="Erase and restore tools">
                                                <div class="scanner-erase-row-main">
                                                    <div class="scanner-brush-switch" role="group" aria-label="Brush mode">
                                                        <button
                                                            type="button"
                                                            aria-pressed=move || (cleanup_brush.get() == EraseMode::Erase).to_string()
                                                            aria-label="Erase"
                                                            title="Erase unwanted marks or dust"
                                                            class=move || if cleanup_brush.get() == EraseMode::Erase { "scanner-brush-btn active" } else { "scanner-brush-btn" }
                                                            on:click=move |_| cleanup_brush.set(EraseMode::Erase)
                                                        >
                                                            <Icon kind=IconKind::Eraser size=13 /><span>"Erase"</span>
                                                        </button>
                                                        <button
                                                            type="button"
                                                            aria-pressed=move || (cleanup_brush.get() == EraseMode::Restore).to_string()
                                                            aria-label="Restore original pixels"
                                                            title="Restore original pixels"
                                                            class=move || if cleanup_brush.get() == EraseMode::Restore { "scanner-brush-btn active" } else { "scanner-brush-btn" }
                                                            on:click=move |_| cleanup_brush.set(EraseMode::Restore)
                                                        >
                                                            <Icon kind=IconKind::Undo2 size=13 /><span>"Restore"</span>
                                                        </button>
                                                    </div>

                                                    <div class="scanner-erase-sep hide-sm" />

                                                    <div class="scanner-erase-size">
                                                        <span class="scanner-erase-label">"Size"</span>
                                                        <input
                                                            type="range"
                                                            min="8"
                                                            max="60"
                                                            step="2"
                                                            aria-label="Brush size"
                                                            class="scanner-erase-slider"
                                                            prop:value=move || brush_px.get().to_string()
                                                            on:input=move |ev| {
                                                                if let Ok(v) = event_target_value(&ev).parse::<u32>() {
                                                                    brush_px.set(v.clamp(8, 60));
                                                                }
                                                            }
                                                        />
                                                        <span class="scanner-erase-val">{move || format!("{}px", brush_px.get())}</span>
                                                    </div>

                                                    <div class="scanner-erase-sep hide-sm" />

                                                    <button
                                                        type="button"
                                                        aria-expanded=move || feather_popover_open.get().to_string()
                                                        aria-label=move || format!("Brush hardness: {}%", (brush_hardness.get() * 100.0).round() as u32)
                                                        class=move || if feather_popover_open.get() {
                                                            "btn quiet btn-sm scanner-hardness-btn active"
                                                        } else {
                                                            "btn quiet btn-sm scanner-hardness-btn"
                                                        }
                                                        title="Brush edge hardness (feathering)"
                                                        on:click=move |_| feather_popover_open.update(|o| *o = !*o)
                                                    >
                                                        <Icon kind=IconKind::Feather size=13 />
                                                        <span>{move || format!("{}%", (brush_hardness.get() * 100.0).round() as u32)}</span>
                                                    </button>

                                                    <div class="scanner-erase-sep hide-sm" />

                                                    <div class="hidden md:flex items-center gap-0.5">
                                                        <button
                                                            type="button"
                                                            class="btn quiet btn-sm px-1.5"
                                                            title="Zoom out"
                                                            disabled=move || zoom_pct.get() <= 1.001
                                                            on:click=move |_| zoom_step(1.0 / 1.4)
                                                        >
                                                            <Icon kind=IconKind::ZoomOut size=13 />
                                                        </button>
                                                        <span class="scanner-zoom-label text-xs font-semibold px-1">
                                                            {move || format!("{}%", (zoom_pct.get() * 100.0).round() as u32)}
                                                        </span>
                                                        <button
                                                            type="button"
                                                            class="btn quiet btn-sm px-1.5"
                                                            title="Zoom in"
                                                            disabled=move || !((zoom_pct.get()) < 7.999)
                                                            on:click=move |_| zoom_step(1.4)
                                                        >
                                                            <Icon kind=IconKind::ZoomIn size=13 />
                                                        </button>
                                                        <button
                                                            type="button"
                                                            class="btn quiet btn-sm px-1.5"
                                                            title="Fit page"
                                                            disabled=move || zoom_pct.get() <= 1.001
                                                            on:click=move |_| reset_zoom_transform()
                                                        >
                                                            <Icon kind=IconKind::Maximize2 size=13 />
                                                        </button>
                                                    </div>

                                                    <div class="spacer hide-sm" />

                                                    <div class="scanner-erase-actions">
                                                        <div class="scanner-erase-actions-history">
                                                            <button
                                                                type="button"
                                                                class="btn quiet btn-sm"
                                                                aria-label="Undo last stroke"
                                                                title="Undo last stroke"
                                                                disabled=move || active_page.with(|p| p.as_ref().map(|item| item.eraser.is_empty()).unwrap_or(true))
                                                                on:click=move |_| undo_erase_action()
                                                            >
                                                                <Icon kind=IconKind::Undo2 size=13 /><span>"Undo"</span>
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="btn quiet btn-sm"
                                                                aria-label="Redo stroke"
                                                                title="Redo stroke"
                                                                disabled=move || redo_count.get() == 0
                                                                on:click=move |_| redo_erase_action()
                                                            >
                                                                <Icon kind=IconKind::Redo2 size=13 /><span>"Redo"</span>
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="btn quiet btn-sm text-danger"
                                                                aria-label="Clear all strokes on this page"
                                                                title="Clear all strokes on this page"
                                                                disabled=move || active_page.with(|p| p.as_ref().map(|item| item.eraser.is_empty()).unwrap_or(true))
                                                                on:click=clear_erase
                                                            >
                                                                <Icon kind=IconKind::Trash2 size=13 /><span>"Clear"</span>
                                                            </button>
                                                        </div>
                                                        <button type="button" class="btn primary btn-sm scanner-erase-done" aria-label="Done" title="Done" on:click=exit_erase_mode>
                                                            <Icon kind=IconKind::Check size=14 /><span>"Done"</span>
                                                        </button>
                                                    </div>
                                                </div>

                                                {move || feather_popover_open.get().then(|| view! {
                                                    <div class="scanner-hardness-drawer animate-fadeIn" role="region" aria-label="Brush hardness settings">
                                                        <div class="scanner-hardness-drawer-title">
                                                            <Icon kind=IconKind::Feather size=13 />
                                                            <span>"Hardness:"</span>
                                                        </div>
                                                        <span class="text-[11px] text-secondary">"Soft"</span>
                                                        <input
                                                            type="range"
                                                            min="0"
                                                            max="1"
                                                            step="0.05"
                                                            aria-label="Brush hardness"
                                                            class="scanner-hardness-slider"
                                                            prop:value=move || brush_hardness.get().to_string()
                                                            on:input=move |ev| {
                                                                if let Ok(v) = event_target_value(&ev).parse::<f32>() {
                                                                    brush_hardness.set(v.clamp(0.0, 1.0));
                                                                }
                                                            }
                                                        />
                                                        <span class="text-[11px] text-secondary">"Hard"</span>
                                                        <span class="scanner-erase-val">
                                                            {move || format!("{}%", (brush_hardness.get() * 100.0).round() as u32)}
                                                        </span>
                                                        <button
                                                            type="button"
                                                            class="scanner-hardness-close"
                                                            aria-label="Close hardness slider"
                                                            title="Close hardness slider"
                                                            on:click=move |_| feather_popover_open.set(false)
                                                        >
                                                            <Icon kind=IconKind::X size=14 />
                                                        </button>
                                                    </div>
                                                })}
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <div class="scanner-page-actions">
                                                <button type="button" class="btn quiet btn-sm" title="Crop / perspective" on:click=enter_crop_mode>
                                                    <Icon kind=IconKind::Crop size=14 /><span class="hide-sm">"Crop"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm"
                                                    title="Clean up — erase marks and selectively restore erased parts"
                                                    on:click=enter_erase_mode
                                                >
                                                    <Icon kind=IconKind::Eraser size=14 /><span class="hide-sm">"Clean up"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm"
                                                    title="Rotate counter-clockwise 90°"
                                                    on:click=move |_| rotate_active(-1)
                                                >
                                                    <Icon kind=IconKind::RotateCcw size=14 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm"
                                                    title="Rotate 90° clockwise"
                                                    on:click=move |_| rotate_active(1)
                                                >
                                                    <Icon kind=IconKind::RotateCw size=14 /><span class="hide-sm">"Rotate"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm"
                                                    title="Automatically detect orientation and rotate this page upright"
                                                    on:click=auto_orient_active
                                                >
                                                    <Icon kind=IconKind::Compass size=14 /><span class="hide-sm">"Auto-orient"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm"
                                                    title="Detect page edges and auto-crop this page"
                                                    on:click=auto_crop_active
                                                >
                                                    <Icon kind=IconKind::ScanLine size=14 /><span class="hide-sm">"Auto-crop"</span>
                                                </button>
                                                <div class="spacer" />
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm danger-text"
                                                    title="Delete this page"
                                                    on:click=move |_| {
                                                        if let Some(cur) = active_page.get_untracked() {
                                                            delete_page(cur.id);
                                                        }
                                                    }
                                                >
                                                    <Icon kind=IconKind::Trash2 size=14 /><span class="hide-sm">"Delete page"</span>
                                                </button>
                                            </div>
                                        }.into_any()
                                    }
                                }}
                            </div>

                            {/* Right Sidebar / Mobile Bottom Sheet: Filters & Adjustments */}
                            {move || sheet_open.get().then(|| view! {
                                <div class="scanner-sheet-backdrop" on:click=move |_| sheet_open.set(false) />
                            })}

                            <aside class=move || if sheet_open.get() { "scanner-side sheet-open" } else { "scanner-side" }>
                                <div class="scanner-sheet-head">
                                    <strong>"Filters & Adjust"</strong>
                                    <button type="button" class="btn primary btn-sm" on:click=move |_| sheet_open.set(false)>
                                        <Icon kind=IconKind::Check size=14 /><span>"Done"</span>
                                    </button>
                                </div>

                                <section class="scanner-panel">
                                    <h3 class="scanner-panel-title">
                                        <Icon kind=IconKind::ScanLine size=14 />
                                        " Filter"
                                    </h3>
                                    <div class="scanner-filter-grid" role="group" aria-label="Scanner filters">
                                        {FILTER_META.into_iter().map(|(fid, label, hint)| {
                                            view! {
                                                <button
                                                    type="button"
                                                    aria-pressed=move || active_page.get().map(|p| p.filter == fid).unwrap_or(false).to_string()
                                                    class=move || {
                                                        if active_page.get().map(|p| p.filter == fid).unwrap_or(false) {
                                                            "scanner-filter-tile on"
                                                        } else {
                                                            "scanner-filter-tile"
                                                        }
                                                    }
                                                    title=hint
                                                    on:click=move |_| {
                                                        if let Some(cur) = active_page.get_untracked() {
                                                            if cur.filter != fid {
                                                                push_history(None);
                                                                pages.update(|list| {
                                                                    if let Some(item) = list.iter_mut().find(|p| p.id == cur.id) {
                                                                        item.filter = fid;
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    }
                                                >
                                                    <span class="scanner-filter-thumb">
                                                        {move || match filter_thumbs.get().get(&fid).cloned() {
                                                            Some(src) => view! { <img src=src alt="" /> }.into_any(),
                                                            None => view! {
                                                                <span class="scanner-filter-thumb-ph">
                                                                    <Icon kind=IconKind::Loader2 size=14 class="spin" />
                                                                </span>
                                                            }.into_any(),
                                                        }}
                                                    </span>
                                                    <span class="scanner-filter-name">{label}</span>
                                                </button>
                                            }
                                        }).collect_view()}
                                    </div>

                                    <p class="scanner-filter-hint">
                                        {move || active_page.get().map(|p| filter_hint(p.filter)).unwrap_or_default()}
                                    </p>

                                    <h3 class="scanner-panel-title" style="margin-top: 1.5rem;">
                                        <Icon kind=IconKind::Sliders size=14 />
                                        " Adjust"
                                    </h3>

                                    <label class="scanner-slider">
                                        <span>"Brightness"</span>
                                        <input
                                            type="range"
                                            min="0"
                                            max="100"
                                            prop:value=move || active_page.get().map(|p| p.adj.brightness.round() as i32).unwrap_or(50).to_string()
                                            on:input=move |ev| {
                                                if let (Some(cur), Ok(v)) = (active_page.get_untracked(), event_target_value(&ev).parse::<f32>()) {
                                                    push_history(Some(format!("adj:brightness:{}", cur.id)));
                                                    pages.update(|list| {
                                                        if let Some(it) = list.iter_mut().find(|p| p.id == cur.id) {
                                                            it.adj.brightness = v;
                                                        }
                                                    });
                                                }
                                            }
                                        />
                                    </label>
                                    <label class="scanner-slider">
                                        <span>"Contrast"</span>
                                        <input
                                            type="range"
                                            min="0"
                                            max="100"
                                            prop:value=move || active_page.get().map(|p| p.adj.contrast.round() as i32).unwrap_or(50).to_string()
                                            on:input=move |ev| {
                                                if let (Some(cur), Ok(v)) = (active_page.get_untracked(), event_target_value(&ev).parse::<f32>()) {
                                                    push_history(Some(format!("adj:contrast:{}", cur.id)));
                                                    pages.update(|list| {
                                                        if let Some(it) = list.iter_mut().find(|p| p.id == cur.id) {
                                                            it.adj.contrast = v;
                                                        }
                                                    });
                                                }
                                            }
                                        />
                                    </label>
                                    <label class="scanner-slider">
                                        <span>"Sharpness"</span>
                                        <input
                                            type="range"
                                            min="0"
                                            max="100"
                                            prop:value=move || active_page.get().map(|p| p.adj.sharpen.round() as i32).unwrap_or(0).to_string()
                                            on:input=move |ev| {
                                                if let (Some(cur), Ok(v)) = (active_page.get_untracked(), event_target_value(&ev).parse::<f32>()) {
                                                    push_history(Some(format!("adj:sharpen:{}", cur.id)));
                                                    pages.update(|list| {
                                                        if let Some(it) = list.iter_mut().find(|p| p.id == cur.id) {
                                                            it.adj.sharpen = v;
                                                        }
                                                    });
                                                }
                                            }
                                        />
                                    </label>
                                    <label class="scanner-slider">
                                        <span>"Saturation"</span>
                                        <input
                                            type="range"
                                            min="0"
                                            max="100"
                                            prop:value=move || active_page.get().map(|p| p.adj.saturation.round() as i32).unwrap_or(50).to_string()
                                            on:input=move |ev| {
                                                if let (Some(cur), Ok(v)) = (active_page.get_untracked(), event_target_value(&ev).parse::<f32>()) {
                                                    push_history(Some(format!("adj:saturation:{}", cur.id)));
                                                    pages.update(|list| {
                                                        if let Some(it) = list.iter_mut().find(|p| p.id == cur.id) {
                                                            it.adj.saturation = v;
                                                        }
                                                    });
                                                }
                                            }
                                        />
                                    </label>

                                    <div class="scanner-panel-actions" style="margin-top: 1rem; border-top: 1px solid var(--line); padding-top: 1rem; display: flex; flex-wrap: wrap; gap: 6px;">
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm"
                                            on:click=move |_| {
                                                if let Some(cur) = active_page.get_untracked() {
                                                    push_history(None);
                                                    pages.update(|list| {
                                                        if let Some(it) = list.iter_mut().find(|p| p.id == cur.id) {
                                                            it.adj = ScanAdjustments::default();
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::RefreshCcw size=13 /><span>"Reset"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm"
                                            on:click=move |_| {
                                                if let Some(cur) = active_page.get_untracked() {
                                                    push_history(None);
                                                    let lbl = filter_label(cur.filter);
                                                    pages.update(|list| {
                                                        for it in list.iter_mut() {
                                                            it.filter = cur.filter;
                                                            it.adj = cur.adj;
                                                        }
                                                    });
                                                    toast.success(format!("Applied “{lbl}” & adjustments to all pages."));
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Copy size=13 /><span>"Apply All to All Pages"</span>
                                        </button>
                                    </div>
                                </section>

                                <p class="scanner-side-note">
                                    "Viewing "
                                    <strong>{move || active_page.get().map(|p| filter_label(p.filter)).unwrap_or("SuperScan")}</strong>
                                    ". Exports always use the full-resolution capture, not the preview."
                                </p>
                            </aside>
                        </div>

                        {/* Bottom Filmstrip with keyed <For>, ObjectURL thumbnails & pointer sort */}
                        {move || (!erase_mode.get() && !crop_mode.get()).then(|| {
                            view! {
                                <div class="scanner-strip" role="listbox" aria-label="Scanned pages" attr:data-sort-scroll="">
                                    <For
                                        each=move || page_order.get()
                                        key=|id| id.clone()
                                        children=move |pid| {
                                            let pid_idx = pid.clone();
                                            let idx_memo = Memo::new(move |_| {
                                                page_order.with(|ord| ord.iter().position(|x| x == &pid_idx).unwrap_or(0))
                                            });
                                            let total_memo = Memo::new(move |_| page_order.with(Vec::len));
                                            let pid_on = pid.clone();
                                            let is_on = Memo::new(move |_| {
                                                active_page.with(|p| p.as_ref().is_some_and(|x| x.id == pid_on))
                                            });
                                            let pid_thumb = pid.clone();
                                            let thumb_info = Memo::new(move |_| {
                                                if let Some(url) = processed_thumbs.with(|m| m.get(&pid_thumb).map(|(_, u)| u.clone())) {
                                                    return (url, true);
                                                }
                                                let fallback = pages.with(|list| {
                                                    list.iter()
                                                        .find(|p| p.id == pid_thumb)
                                                        .map(|p| p.thumb_url.clone())
                                                        .unwrap_or_default()
                                                });
                                                (fallback, false)
                                            });
                                            let pid_meta = pid.clone();
                                            let meta_memo = Memo::new(move |_| {
                                                pages.with(|list| {
                                                    list.iter()
                                                        .find(|p| p.id == pid_meta)
                                                        .map(|p| (p.name.clone(), p.rotation, filter_label(p.filter)))
                                                        .unwrap_or_else(|| (String::new(), 0, "Original"))
                                                })
                                            });
                                            let pid_click = pid.clone();
                                            let pid_key = pid.clone();
                                            let pid_del = pid.clone();
                                            view! {
                                                <div
                                                    role="option"
                                                    aria-selected=move || is_on.get().to_string()
                                                    title=move || meta_memo.get().0
                                                    tabindex="0"
                                                    attr:data-sort-index=move || idx_memo.get().to_string()
                                                    draggable="true"
                                                    class=move || {
                                                        let idx = idx_memo.get();
                                                        let mut cls = String::from("scanner-thumb");
                                                        if is_on.get() { cls.push_str(" on"); }
                                                        let d = drag_index.get();
                                                        if d == Some(idx) { cls.push_str(" dragging"); }
                                                        if over_index.get() == Some(idx) && d != Some(idx) && d.is_some() {
                                                            cls.push_str(" over");
                                                        }
                                                        cls
                                                    }
                                                    on:pointerdown=move |ev| {
                                                        let idx = idx_memo.get_untracked();
                                                        let (src, _) = thumb_info.get_untracked();
                                                        start_pointer_sort(ev, idx, src);
                                                    }
                                                    on:click=move |ev| {
                                                        if suppress_sort_click.get_untracked() {
                                                            ev.prevent_default();
                                                            ev.stop_propagation();
                                                            suppress_sort_click.set(false);
                                                            return;
                                                        }
                                                        active_id.set(Some(pid_click.clone()));
                                                        crop_mode.set(false);
                                                        erase_mode.set(false);
                                                    }
                                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                        if ev.key() == "Enter" || ev.key() == " " {
                                                            ev.prevent_default();
                                                            active_id.set(Some(pid_key.clone()));
                                                            crop_mode.set(false);
                                                            erase_mode.set(false);
                                                        }
                                                    }
                                                    on:dragstart=move |ev| {
                                                        if pointer_sort_session.with_value(|slot| slot.is_some()) {
                                                            ev.prevent_default();
                                                        } else {
                                                            drag_index.set(Some(idx_memo.get_untracked()));
                                                        }
                                                    }
                                                    on:dragover=move |ev| {
                                                        ev.prevent_default();
                                                        let idx = idx_memo.get_untracked();
                                                        if over_index.get_untracked() != Some(idx) {
                                                            over_index.set(Some(idx));
                                                        }
                                                    }
                                                    on:drop=move |ev| {
                                                        ev.prevent_default();
                                                        if let Some(from) = drag_index.get_untracked() {
                                                            move_page_to(from, idx_memo.get_untracked());
                                                        }
                                                        drag_index.set(None);
                                                        over_index.set(None);
                                                    }
                                                    on:dragend=move |_| {
                                                        drag_index.set(None);
                                                        over_index.set(None);
                                                    }
                                                >
                                                    <span class="scanner-thumb-num">{move || idx_memo.get() + 1}</span>
                                                    <img
                                                        src=move || thumb_info.get().0
                                                        alt=move || format!("Page {}", idx_memo.get() + 1)
                                                        draggable="false"
                                                        loading="lazy"
                                                        decoding="async"
                                                        style=move || {
                                                            let (_, has_processed) = thumb_info.get();
                                                            if has_processed {
                                                                String::new()
                                                            } else {
                                                                format!("transform: rotate({}deg);", meta_memo.get().1)
                                                            }
                                                        }
                                                    />
                                                    <span class="scanner-thumb-filter">{move || meta_memo.get().2}</span>
                                                    <span class="scanner-thumb-actions">
                                                        <button
                                                            type="button"
                                                            title="Move earlier"
                                                            aria-label=move || format!("Move page {} earlier", idx_memo.get() + 1)
                                                            disabled=move || idx_memo.get() == 0
                                                            on:click=move |ev| {
                                                                ev.stop_propagation();
                                                                let idx = idx_memo.get_untracked();
                                                                if idx > 0 { move_page_to(idx, idx - 1); }
                                                            }
                                                        >
                                                            <Icon kind=IconKind::ArrowLeft size=12 />
                                                        </button>
                                                        <button
                                                            type="button"
                                                            title="Move later"
                                                            aria-label=move || format!("Move page {} later", idx_memo.get() + 1)
                                                            disabled=move || !(idx_memo.get() + 1 < total_memo.get())
                                                            on:click=move |ev| {
                                                                ev.stop_propagation();
                                                                let idx = idx_memo.get_untracked();
                                                                if idx + 1 < total_memo.get_untracked() {
                                                                    move_page_to(idx, idx + 1);
                                                                }
                                                            }
                                                        >
                                                            <Icon kind=IconKind::ArrowRight size=12 />
                                                        </button>
                                                        <button
                                                            type="button"
                                                            class="danger-text"
                                                            title="Delete page"
                                                            aria-label=move || format!("Delete page {}", idx_memo.get() + 1)
                                                            on:click=move |ev| {
                                                                ev.stop_propagation();
                                                                delete_page(pid_del.clone());
                                                            }
                                                        >
                                                            <Icon kind=IconKind::Trash2 size=12 />
                                                        </button>
                                                    </span>
                                                </div>
                                            }
                                        }
                                    />

                                    <button
                                        type="button"
                                        class="scanner-thumb scanner-thumb-add"
                                        title="Add images or a PDF"
                                        aria-label="Add more pages"
                                        on:click=move |_| {
                                            if let Some(inp) = file_input_ref.get() {
                                                inp.click();
                                            }
                                        }
                                    >
                                        <Icon kind=IconKind::Plus size=20 />
                                    </button>
                                </div>
                            }
                        })}

                        {/* Mobile Bottom Action Bar with upward Export menu (`CamScanner.tsx` lines 3596–3663) */}
                        <div class="scanner-mobile-bar" role="toolbar" aria-label="Scan actions">
                            <button
                                type="button"
                                class="bar-btn"
                                title="Back"
                                on:click=move |_| {
                                    if crop_mode.get_untracked() {
                                        cancel_crop();
                                    } else if erase_mode.get_untracked() {
                                        cancel_in_progress_stroke();
                                        feather_popover_open.set(false);
                                        hide_erase_ring();
                                        reset_zoom_transform();
                                        erase_mode.set(false);
                                        if let Some(canvas) = preview_canvas_ref.get_untracked() {
                                            schedule_fit_canvas_display(&canvas);
                                        }
                                    } else if sheet_open.get_untracked() {
                                        sheet_open.set(false);
                                    } else {
                                        on_change_mode.run(AppMode::Dashboard);
                                    }
                                }
                            >
                                <Icon kind=IconKind::ArrowLeft size=20 />
                                <span>"Back"</span>
                            </button>
                            <button type="button" class="bar-btn" disabled=move || busy.get().is_some() on:click=enter_crop_mode>
                                <Icon kind=IconKind::Crop size=20 /><span>"Crop"</span>
                            </button>
                            <button
                                type="button"
                                aria-label="Filters and adjustments"
                                aria-expanded=move || sheet_open.get().to_string()
                                class=move || if sheet_open.get() { "bar-btn active" } else { "bar-btn" }
                                on:click=move |_| sheet_open.update(|o| *o = !*o)
                            >
                                <Icon kind=IconKind::Sliders size=20 />
                                <span class="bar-label-wrap">"Filters & Adjust"</span>
                            </button>
                            <button type="button" class="bar-btn" disabled=move || busy.get().is_some() on:click=enter_erase_mode>
                                <Icon kind=IconKind::Eraser size=20 /><span>"Erase"</span>
                            </button>
                            <div class="scanner-export-wrap up">
                                <button
                                    type="button"
                                    class="bar-btn primary"
                                    aria-haspopup="menu"
                                    aria-expanded=move || mobile_export_menu_open.get().to_string()
                                    disabled=move || busy.get().is_some()
                                    on:click=move |_| mobile_export_menu_open.update(|o| *o = !*o)
                                >
                                    {move || if busy.get().is_some() {
                                        view! { <Icon kind=IconKind::Loader2 size=20 class="spin" /> }.into_any()
                                    } else {
                                        view! { <Icon kind=IconKind::Download size=20 /> }.into_any()
                                    }}
                                    <span>"Export"</span>
                                </button>
                                {move || mobile_export_menu_open.get().then(|| view! {
                                    <>
                                        <div class="scanner-menu-backdrop" on:click=move |_| mobile_export_menu_open.set(false) />
                                        <div class="scanner-export-menu" role="menu" aria-label="Export format">
                                            <button
                                                type="button"
                                                role="menuitem"
                                                on:click=move |_| {
                                                    mobile_export_menu_open.set(false);
                                                    run_export(ScanExportFormat::Pdf);
                                                }
                                            >
                                                <Icon kind=IconKind::FileText size=15 />
                                                <span>"Download as PDF"</span>
                                            </button>
                                            <button
                                                type="button"
                                                role="menuitem"
                                                on:click=move |_| {
                                                    mobile_export_menu_open.set(false);
                                                    run_export(ScanExportFormat::Jpg);
                                                }
                                            >
                                                <Icon kind=IconKind::Image size=15 />
                                                <span>"Download as JPG"</span>
                                            </button>
                                            <button
                                                type="button"
                                                role="menuitem"
                                                on:click=move |_| {
                                                    mobile_export_menu_open.set(false);
                                                    run_export(ScanExportFormat::Png);
                                                }
                                            >
                                                <Icon kind=IconKind::Image size=15 />
                                                <span>"Download as PNG"</span>
                                            </button>
                                        </div>
                                    </>
                                })}
                            </div>
                        </div>

                        {/* Compress Modal */}
                        {move || compress_open.get().then(|| view! {
                            <CompressDialog
                                format=export_format.get()
                                base_quality=base_jpeg_quality(&settings.get())
                                current=compression.get()
                                pages=pages.get()
                                on_apply=Callback::new(move |s: Option<CompressionSettings>| {
                                    compression.set(s);
                                    compress_open.set(false);
                                    if s.is_some() {
                                        toast.success("Compression will be applied to your next export.");
                                    } else {
                                        toast.success("Compression removed.");
                                    }
                                })
                                on_close=Callback::new(move |_| compress_open.set(false))
                            />
                        })}

                        {/* Rename Modal (for mobile compact pencil button) */}
                        {move || rename_open.get().then(|| view! {
                            <Modal
                                title="Rename document"
                                close_label="Close rename dialog"
                                width="sm"
                                on_close=Callback::new(move |_| rename_open.set(false))
                                footer=Box::new(move || view! {
                                    <button type="button" class="btn secondary btn-sm" on:click=move |_| rename_open.set(false)>
                                        "Cancel"
                                    </button>
                                    <button
                                        type="button"
                                        class="btn primary btn-sm"
                                        on:click=move |_| {
                                            let trimmed = rename_draft.get_untracked().trim().to_string();
                                            if !trimmed.is_empty() {
                                                doc_name.set(trimmed);
                                            }
                                            rename_open.set(false);
                                        }
                                    >
                                        "Save"
                                    </button>
                                }.into_any())
                            >
                                <label class="field-label" for="scanner-rename-dialog-input">"Document name"</label>
                                <input
                                    id="scanner-rename-dialog-input"
                                    type="text"
                                    class="input w-full"
                                    prop:value=move || rename_draft.get()
                                    on:input=move |ev| rename_draft.set(event_target_value(&ev))
                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                        if ev.key() == "Enter" && !ev.is_composing() && ev.key_code() != 229 {
                                            ev.prevent_default();
                                            let trimmed = rename_draft.get_untracked().trim().to_string();
                                            if !trimmed.is_empty() {
                                                doc_name.set(trimmed);
                                            }
                                            rename_open.set(false);
                                        }
                                    }
                                />
                            </Modal>
                        })}
                    </div>
                }.into_any(),
            }}
        </>
    }
}

/// Single-threaded WASM Send+Sync wrapper for `web_sys::MediaStream` stored inside Leptos signals.
#[derive(Clone)]
struct SendWrapperStream(web_sys::MediaStream);
// SAFETY: `wasm32-unknown-unknown` browser UI runs on a single thread.
unsafe impl Send for SendWrapperStream {}
unsafe impl Sync for SendWrapperStream {}
