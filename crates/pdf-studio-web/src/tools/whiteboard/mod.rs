//! Pure-Rust Notebook-first Infinite Whiteboard with Excalidraw-parity tools,
//! tooltips, settings, and ultra-smooth cross-device (mouse/touch/stylus) drawing.

pub mod export;
pub mod geometry;
pub mod history;
pub mod notebook_library;
pub mod pen_settings_modal;
pub mod renderer;
pub mod sidebar;

use notebook_library::{EditorPagesPopover, NotebookLibrary, WhiteboardViewMode};
use pen_settings_modal::{PenSettingsModal, StylusButtonAction, StylusSettings, TabletTelemetry};

use base64::Engine as _;
use crate::components::auth_modal::{AuthModal, AuthMode};
use crate::components::toast::use_toast;
use crate::components::user_profile::UserProfile;
use crate::icons::{Icon, IconKind};
use crate::storage::{
    cache_wb_asset_bytes, compute_wb_asset_id, decode_base64_data_url, encode_bytes_to_data_url,
    get_wb_asset_bytes, get_wb_asset_data_url, get_wb_asset_data_url_sync,
    load_cloud_cached_notebook, load_local_notebook, next_uid, now_ms,
    offload_notebook_media_in_place, chunks,
};
use crate::supabase::{
    connect_whiteboard_realtime, disconnect_whiteboard_realtime, download_wb_asset_bytes,
    enqueue_cloud_notebook_save_with_callback, is_cloud_push_active,
    load_cloud_notebook_conditional, set_last_notebook_etag, set_notebook_sync_status, use_auth,
    CloudNotebookFetch, NotebookSyncState,
};
use crate::theme::{get_stored_theme, resolve_theme, THEME_EVENT};
use export::{
    export_canvas_to_pdf_bytes_async, export_page_png_data_url_async, export_page_to_svg,
    export_selection_png_data_url, export_selection_to_svg, trigger_download_bytes,
    trigger_download_data_url,
};
use geometry::{
    apply_resize_to_element, apply_resize_to_group, center_camera_on_element, elements_in_lasso,
    elements_in_marquee, erase_freehand_along_sweep, erase_freehand_points,
    find_arrow_endpoint_for_element, find_bindable_target, find_scribble_erase_targets,
    fit_camera_to_bounds,
    fit_camera_to_page, frame_contained_element_ids, group_should_lock_aspect,
    reset_camera_to_last_stroke,
    has_visible_elements_in_viewport, hit_test_erasable_page, hit_test_handle,
    hit_test_linear_handle, hit_test_page, is_eraser_protected, is_scribble_erase_gesture,
    is_straight_two_point_linear, latest_written_element, normalize_element_bounds, rotate_point,
    rotated_aabb, screen_to_world, selection_bounds, snap_coord, try_recognize_drawn_shape,
    update_bound_arrows, world_to_screen, wrap_text_lines, LinearHandle, ResizeHandle,
    SnapBindingCandidate,
};
use history::HistoryStack;
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{
    import_notebook_or_excalidraw_json, merge_notebooks,
    ArrowBinding, ArrowRouting, Arrowhead, ElementKind, ElementStyle, EraserMode, FillStyle,
    FontFamily, NotebookWorkspace, StrokeStyle, TextAlign, WhiteboardElement, WhiteboardPage,
    WhiteboardTool,
};
use renderer::{
    bump_scene_asset_gen, clear_overlay_canvas, interactive_canvas_dpr, minimap_viewport_rect,
    pan_snapshot_covers_viewport, preload_whiteboard_image, render_active_stroke_to_overlay,
    render_camera_gesture_from_static_cache, render_camera_gesture_preview_from_cache,
    render_eraser_overlay, render_laser_overlay, render_minimap, render_page_to_canvas,
    render_pan_preview_from_cache, render_single_element_overlay, snapshot_canvas_to_cache,
    stamp_element_on_static_cache, sync_text_element_bounds, AssetLoadStatus, BrushCursorOverlay,
    LaserStyle, RenderOverlay, TrailPoint, MINIMAP_HEIGHT, MINIMAP_WIDTH,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, HtmlElement, HtmlInputElement};

#[derive(Clone)]
enum DragAction {
    None,
    Pan {
        pointer_id: i32,
        start_sx: f64,
        start_sy: f64,
        orig_cx: f64,
        orig_cy: f64,
        is_right_button: bool,
        is_touch: bool,
        started_at: u64,
        moved: bool,
    },
    Pinch {
        gesture_id: u64,
        start_dist: f64,
        start_mid_x: f64,
        start_mid_y: f64,
        orig_cx: f64,
        orig_cy: f64,
        orig_zoom: f64,
        started_at: u64,
    },
    Create {
        element_id: String,
        start_wx: f64,
        start_wy: f64,
        started_at: u64,
        binding_highlight: Option<String>,
    },
    Freehand {
        started_at: u64,
    },
    Move {
        start_wx: f64,
        start_wy: f64,
        originals: Vec<(String, f64, f64)>,
        pending_arrow_snap: Option<(String, bool, SnapBindingCandidate)>,
    },
    EditLinearPoint {
        element_id: String,
        point_index: usize,
        binding_highlight: Option<String>,
    },
    Resize {
        handle: ResizeHandle,
        start_wx: f64,
        start_wy: f64,
        originals: Vec<WhiteboardElement>,
    },
    Rotate {
        cx: f64,
        cy: f64,
        start_angle: f64,
        originals: Vec<(String, f64)>,
    },
    Marquee {
        start_wx: f64,
        start_wy: f64,
        curr_wx: f64,
        curr_wy: f64,
    },
    Lasso {
        points: Vec<[f64; 2]>,
        base_selection: HashSet<String>,
        candidates: HashSet<String>,
    },
    Laser,
    Erase {
        pointer_id: i32,
        pushed_history: bool,
    },
}

fn canvas_dpr_for_size(css_w: f64, css_h: f64) -> f64 {
    interactive_canvas_dpr(css_w, css_h)
}

fn measure_canvas_rect(
    canvas: &HtmlCanvasElement,
    rect_rc: &Rc<RefCell<Option<(f64, f64, f64, f64)>>>,
) -> Option<(f64, f64, f64, f64)> {
    let cached = *rect_rc.borrow();
    if let Some(val) = cached {
        if val.2 >= 2.0 && val.3 >= 2.0 {
            return Some(val);
        }
    }
    let rect = canvas.get_bounding_client_rect();
    let w = rect.width();
    let h = rect.height();
    if !w.is_finite() || !h.is_finite() || w < 2.0 || h < 2.0 {
        return None;
    }
    let val = (rect.left(), rect.top(), w, h);
    *rect_rc.borrow_mut() = Some(val);
    Some(val)
}

fn is_document_hidden() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| d.hidden())
}

#[derive(Clone)]
struct ActiveFreehandStroke {
    element: WhiteboardElement,
    pointer_id: i32,
    is_pen: bool,
    has_hw_pressure: bool,
    last_sample_ms: f64,
    smooth_pressure: f64,
    glide_x: f64,
    glide_y: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    predicted_pts: Vec<[f64; 2]>,
    last_live_draw_ms: f64,
    hold_converted: bool,
    hold_anchor_sx: f64,
    hold_anchor_sy: f64,
}

/// Safely reads up to 2 browser-predicted stylus positions via Pointer Events Level 3
/// `ev.getPredictedEvents()` without requiring extra `web-sys` feature flags.
fn extract_predicted_pointer_samples(
    ev: &web_sys::PointerEvent,
    rect_left: f64,
    rect_top: f64,
) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let Ok(fn_val) = GET_PREDICTED_KEY.with(|k| js_sys::Reflect::get(ev.as_ref(), k)) else {
        return out;
    };
    let Ok(func) = fn_val.dyn_into::<js_sys::Function>() else {
        return out;
    };
    let Ok(res) = func.call0(ev.as_ref()) else {
        return out;
    };
    let Ok(arr) = res.dyn_into::<js_sys::Array>() else {
        return out;
    };
    let len = arr.length().min(2);
    for i in 0..len {
        let item = arr.get(i);
        if let Ok(pe) = item.dyn_into::<web_sys::PointerEvent>() {
            let (cx, cy) = pointer_client_xy(&pe);
            if cx.is_finite() && cy.is_finite() {
                out.push((cx - rect_left, cy - rect_top));
            }
        }
    }
    out
}

async fn measure_image_data_url(data_url: &str) -> Option<(u32, u32)> {
    let img = web_sys::HtmlImageElement::new().ok()?;
    let img_clone = img.clone();
    let url = data_url.to_string();
    let promise = js_sys::Promise::new(&mut move |resolve, reject| {
        let on_load = Closure::once(move || {
            let _ = resolve.call0(&JsValue::NULL);
        });
        let on_err = Closure::once(move || {
            let _ = reject.call0(&JsValue::NULL);
        });
        img_clone.set_onload(Some(on_load.as_ref().unchecked_ref()));
        img_clone.set_onerror(Some(on_err.as_ref().unchecked_ref()));
        on_load.forget();
        on_err.forget();
        img_clone.set_src(&url);
    });
    JsFuture::from(promise).await.ok()?;
    let w = img.natural_width();
    let h = img.natural_height();
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

thread_local! {
    static PDF_HANDLE_OPENING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

async fn run_with_timeout<T: 'static, F>(
    fut: F,
    timeout_ms: i32,
    timeout_msg: &'static str,
) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>> + 'static,
{
    let Some(win) = web_sys::window() else {
        return fut.await;
    };
    let slot: Rc<RefCell<Option<Result<T, String>>>> = Rc::new(RefCell::new(None));
    let slot_w = slot.clone();
    let p_work = wasm_bindgen_futures::future_to_promise(async move {
        let res = fut.await;
        *slot_w.borrow_mut() = Some(res);
        Ok(JsValue::UNDEFINED)
    });
    let p_timer = js_sys::Promise::new(&mut |resolve, _| {
        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, timeout_ms);
    });
    let pair = js_sys::Array::of2(&p_work, &p_timer);
    let _ = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::race(&pair)).await;
    let out = slot
        .borrow_mut()
        .take()
        .unwrap_or_else(|| Err(timeout_msg.to_string()));
    out
}

async fn ensure_pdf_live_handle(
    el_id: &str,
    pdf_asset_id: Option<&str>,
    uid_opt: Option<&str>,
) -> Result<u32, String> {
    if let Some(h) = renderer::get_live_pdf_handle(el_id) {
        return Ok(h);
    }
    let Some(aid) = pdf_asset_id.filter(|s| !s.is_empty()) else {
        return Err("Re-import PDF to view or extract pages".to_string());
    };
    let wait_start = now_ms();
    while PDF_HANDLE_OPENING.with(|s| s.borrow().contains(el_id)) {
        if now_ms().saturating_sub(wait_start) > 35_000 {
            return Err("PDF load timed out — click page to retry".to_string());
        }
        crate::pdf_interop::yield_to_ui().await;
        if let Some(h) = renderer::get_live_pdf_handle(el_id) {
            return Ok(h);
        }
    }
    if let Some(h) = renderer::get_live_pdf_handle(el_id) {
        return Ok(h);
    }
    struct OpenGuard(String);
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            PDF_HANDLE_OPENING.with(|s| {
                s.borrow_mut().remove(&self.0);
            });
        }
    }
    PDF_HANDLE_OPENING.with(|s| {
        s.borrow_mut().insert(el_id.to_string());
    });
    let _guard = OpenGuard(el_id.to_string());

    let bytes = if let Some((_, b)) = get_wb_asset_bytes(aid).await {
        b
    } else if let Some(uid) = uid_opt {
        let (_, b) = download_wb_asset_bytes(uid, aid).await?;
        b
    } else {
        return Err("Sign in to load synced PDF".to_string());
    };

    let arr = js_sys::Uint8Array::from(bytes.as_slice());
    let (handle, _) = run_with_timeout(
        crate::pdf_interop::open_raster_pdf_document(arr),
        30_000,
        "PDF engine timed out opening document — click to retry",
    )
    .await?;
    renderer::register_live_pdf_handle(el_id, handle);
    Ok(handle)
}

#[derive(Clone)]
enum DownloadableMedia {
    Pdf {
        filename: String,
        asset_id: Option<String>,
    },
    Image {
        filename: String,
        data_url: String,
        asset_id: Option<String>,
    },
}

fn mime_to_ext(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match base.as_str() {
        "application/pdf" => "pdf",
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "image/bmp" => "bmp",
        _ => "bin",
    }
}

fn data_url_mime(data_url: &str) -> &str {
    data_url
        .strip_prefix("data:")
        .and_then(|rest| rest.split(';').next())
        .filter(|m| !m.is_empty())
        .unwrap_or("image/png")
}

fn ensure_filename_ext(name: &str, ext: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return format!("file.{ext}");
    }
    let suffix = format!(".{ext}");
    if trimmed.to_ascii_lowercase().ends_with(&suffix) {
        trimmed.to_string()
    } else if trimmed.rsplit_once('.').is_some_and(|(_, e)| !e.is_empty() && e.len() <= 5) {
        trimmed.to_string()
    } else {
        format!("{trimmed}.{ext}")
    }
}

fn extract_downloadable_media(el: &WhiteboardElement) -> Option<DownloadableMedia> {
    match &el.kind {
        ElementKind::PdfDocument {
            filename, asset_id, ..
        } => {
            let clean = if filename.trim().is_empty() {
                "document.pdf".to_string()
            } else {
                ensure_filename_ext(filename, "pdf")
            };
            Some(DownloadableMedia::Pdf {
                filename: clean,
                asset_id: asset_id.clone(),
            })
        }
        ElementKind::Image {
            data_url, asset_id, ..
        } => {
            let ext = if !data_url.is_empty() {
                mime_to_ext(data_url_mime(data_url))
            } else {
                "png"
            };
            Some(DownloadableMedia::Image {
                filename: format!("image.{ext}"),
                data_url: data_url.clone(),
                asset_id: asset_id.clone(),
            })
        }
        _ => None,
    }
}

fn spawn_download_media(
    media: DownloadableMedia,
    uid_opt: Option<String>,
    ctx_toast: RwSignal<Option<String>>,
) {
    wasm_bindgen_futures::spawn_local(async move {
        match media {
            DownloadableMedia::Pdf { filename, asset_id } => {
                let Some(aid) = asset_id.filter(|s| !s.is_empty()) else {
                    let _ = ctx_toast.try_set(Some("Original PDF source unavailable".to_string()));
                    return;
                };
                let fetched = if let Some((_, b)) = get_wb_asset_bytes(&aid).await {
                    Ok(b)
                } else if let Some(uid) = uid_opt.as_deref() {
                    download_wb_asset_bytes(uid, &aid).await.map(|(_, b)| b)
                } else {
                    Err("Sign in to download synced PDF".to_string())
                };
                match fetched {
                    Ok(bytes) => {
                        trigger_download_bytes(&bytes, "application/pdf", &filename);
                        let _ = ctx_toast.try_set(Some(format!("Downloaded {filename}")));
                    }
                    Err(e) => {
                        let _ = ctx_toast.try_set(Some(e));
                    }
                }
            }
            DownloadableMedia::Image {
                filename,
                data_url,
                asset_id,
            } => {
                if let Some(aid) = asset_id.filter(|s| !s.is_empty()) {
                    let fetched = if let Some(res) = get_wb_asset_bytes(&aid).await {
                        Ok(res)
                    } else if let Some(uid) = uid_opt.as_deref() {
                        download_wb_asset_bytes(uid, &aid).await
                    } else {
                        Err("Sign in to download synced image".to_string())
                    };
                    if let Ok((mime, bytes)) = fetched {
                        let actual_mime = if mime.trim().is_empty() {
                            "image/png".to_string()
                        } else {
                            mime
                        };
                        let ext = mime_to_ext(&actual_mime);
                        let out_name = if filename.starts_with("image.") {
                            format!("image.{ext}")
                        } else {
                            ensure_filename_ext(&filename, ext)
                        };
                        trigger_download_bytes(&bytes, &actual_mime, &out_name);
                        let _ = ctx_toast.try_set(Some(format!("Downloaded {out_name}")));
                        return;
                    }
                }
                if !data_url.is_empty() {
                    let ext = mime_to_ext(data_url_mime(&data_url));
                    let out_name = if filename.starts_with("image.") {
                        format!("image.{ext}")
                    } else {
                        ensure_filename_ext(&filename, ext)
                    };
                    trigger_download_data_url(&data_url, &out_name);
                    let _ = ctx_toast.try_set(Some(format!("Downloaded {out_name}")));
                } else {
                    let _ = ctx_toast.try_set(Some("Original image source unavailable".to_string()));
                }
            }
        }
    });
}

#[derive(Clone)]
struct TextEditState {
    element_id: String,
    text: String,
    screen_x: f64,
    screen_y: f64,
    width: f64,
    height: f64,
    font_size: f64,
    font_family: FontFamily,
    align: TextAlign,
    color: String,
    wrap_width: Option<f64>,
    is_sticky: bool,
}

const POST_PEN_TOUCH_GUARD_MS: u64 = 900;
const TWO_FINGER_TAP_SLOP_PX: f64 = 18.0;
const TOUCH_PAN_DEADZONE_PX: f64 = 8.0;
const TWO_FINGER_PAIR_WINDOW_MS: u64 = 260;
const TWO_FINGER_TAP_MAX_MS: u64 = 460;
const TWO_FINGER_LIFT_GAP_MS: u64 = 260;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraUpdateOwner {
    Wheel,
    PointerPan(i32),
    TouchGesture(u64),
}

#[derive(Clone)]
struct PendingCameraUpdate {
    page_id: String,
    owner: CameraUpdateOwner,
    x: f64,
    y: f64,
    zoom: f64,
}

fn flush_pending_camera(
    pending_cam: &Arc<Mutex<Option<PendingCameraUpdate>>>,
    notebook: RwSignal<NotebookWorkspace>,
    live_zoom_pct: RwSignal<i32>,
) -> bool {
    let Some(upd) = pending_cam.lock().unwrap().take() else {
        return false;
    };
    let mut applied = false;
    notebook.update_untracked(|nb| {
        if let Some(p) = nb.active_page_mut() {
            if p.id == upd.page_id {
                p.camera.x = upd.x;
                p.camera.y = upd.y;
                p.camera.zoom = upd.zoom;
                applied = true;
            }
        }
    });
    if applied {
        let pct = (upd.zoom * 100.0).round() as i32;
        if live_zoom_pct.try_get_untracked() != Some(pct) {
            let _ = live_zoom_pct.try_set(pct);
        }
    }
    applied
}

fn discard_pending_camera_if(
    pending_cam: &Arc<Mutex<Option<PendingCameraUpdate>>>,
    predicate: impl FnOnce(&PendingCameraUpdate) -> bool,
) {
    let mut guard = pending_cam.lock().unwrap();
    if guard.as_ref().is_some_and(predicate) {
        *guard = None;
    }
}

#[derive(Clone, Default)]
enum TwoFingerState {
    #[default]
    Idle,
    /// Two admitted fingers landed together; sub-slop jitter must never write camera frames.
    PendingPair {
        gesture_id: u64,
        page_id: String,
        start_ms: u64,
        pts: [(i32, f64, f64); 2],
        first_up_ms: u64,
        undo_enabled: bool,
    },
    /// Clear movement beyond slop promoted the pair into pinch/two-finger pan navigation.
    CommittedNav {
        gesture_id: u64,
    },
    /// Disqualified or partially lifted multi-touch session; wait for all touches to drain.
    Draining,
}

#[derive(Clone, Default)]
struct TouchTracker {
    /// Admitted active pointers: pointer_id -> (sx, sy, effective_type)
    pointers: HashMap<i32, (f64, f64, String)>,
    /// Pointer IDs classified as stylus during their lifetime (sticky even if later events omit tilt/twist).
    stylus_pointer_ids: HashSet<i32>,
    /// Pointer IDs rejected (palm or suppressed touch) for their full contact lifetime.
    rejected_pointer_ids: HashSet<i32>,
    /// Sticky session flag: true once any dedicated stylus pointer has been observed.
    stylus_detected: bool,
    last_pen_ms: u64,
    /// Kind of most recent pointerdown: 0=none, 1=mouse, 2=finger_touch, 3=stylus, 4=rejected_palm.
    last_down_kind: u8,
    touch_start_ms: u64,
    touch_start_pos: (f64, f64),
    touch_moved: bool,
    first_touch_ms: u64,
    first_touch_page_id: Option<String>,
    next_gesture_id: u64,
    two_finger: TwoFingerState,
}

impl TouchTracker {
    fn classify_stylus(&mut self, ev: &web_sys::PointerEvent, ptype: &str) -> bool {
        let pid = ev.pointer_id();
        if self.stylus_pointer_ids.contains(&pid) {
            return true;
        }
        if is_stylus_pointer_with_type(ev, ptype) {
            self.stylus_pointer_ids.insert(pid);
            self.stylus_detected = true;
            return true;
        }
        false
    }

    fn has_active_touch(&self) -> bool {
        self.pointers.values().any(|(_, _, t)| t == "touch")
    }

    fn touch_count(&self) -> usize {
        self.pointers.values().filter(|(_, _, t)| t == "touch").count()
    }
}

const STROKE_SWATCHES: [&str; 5] = [
    "#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00",
];

const HIGHLIGHTER_SWATCHES: [&str; 5] = [
    "#facc15", "#4ade80", "#38bdf8", "#f472b6", "#fb923c",
];

fn default_highlighter_style() -> ElementStyle {
    ElementStyle {
        stroke_color: "#facc15".to_string(),
        fill_color: "transparent".to_string(),
        fill_style: FillStyle::Solid,
        stroke_width: 20.0,
        stroke_style: StrokeStyle::Solid,
        roughness: 0,
        roundness: 0.0,
        opacity: 0.38,
        simulate_pressure: false,
        is_highlighter: true,
    }
}

const FILL_SWATCHES: [&str; 5] = [
    "transparent",
    "#ffc9c9",
    "#b2f2bb",
    "#a5d8ff",
    "#ffec99",
];

/// Excalidraw-matching preset color families, each with 5 ordered shades (S1 lightest -> S5 darkest).
const EXCALIDRAW_COLOR_FAMILIES: [(&str, [&str; 5]); 12] = [
    ("Gray", ["#f8f9fa", "#e9ecef", "#ced4da", "#868e96", "#343a40"]),
    ("Bronze", ["#f8f1ee", "#eaddd7", "#d2bab0", "#a18072", "#846358"]),
    ("Red", ["#fff5f5", "#ffc9c9", "#ff8787", "#fa5252", "#e03131"]),
    ("Pink", ["#fff0f6", "#fcc2d7", "#f783ac", "#e64980", "#c2255c"]),
    ("Grape", ["#f8f0fc", "#eebefa", "#da77f2", "#be4bdb", "#9c36b5"]),
    ("Violet", ["#f3f0ff", "#d0bfff", "#9775fa", "#7950f2", "#6741d9"]),
    ("Blue", ["#e7f5ff", "#a5d8ff", "#4dabf7", "#228be6", "#1971c2"]),
    ("Cyan", ["#e3fafc", "#99e9f2", "#3bc9db", "#15aabf", "#0c8599"]),
    ("Teal", ["#e6fcf5", "#96f2d7", "#38d9a9", "#12b886", "#099268"]),
    ("Green", ["#ebfbee", "#b2f2bb", "#69db7c", "#40c057", "#2f9e44"]),
    ("Yellow", ["#fff9db", "#ffec99", "#ffd43b", "#fab005", "#f08c00"]),
    ("Orange", ["#fff4e6", "#ffd8a8", "#ffa94d", "#fd7e14", "#e8590c"]),
];

/// Top 15 preset grid entries (5x3): name, default color (index 4 for stroke, index 1 for fill).
const POPOVER_PRESETS: [(&str, &str, &str); 15] = [
    ("Transparent", "transparent", "transparent"),
    ("White", "#ffffff", "#ffffff"),
    ("Black", "#1e1e1e", "#1e1e1e"),
    ("Gray", "#343a40", "#e9ecef"),
    ("Bronze", "#846358", "#eaddd7"),
    ("Red", "#e03131", "#ffc9c9"),
    ("Pink", "#c2255c", "#fcc2d7"),
    ("Grape", "#9c36b5", "#eebefa"),
    ("Violet", "#6741d9", "#d0bfff"),
    ("Blue", "#1971c2", "#a5d8ff"),
    ("Cyan", "#0c8599", "#99e9f2"),
    ("Teal", "#099268", "#96f2d7"),
    ("Green", "#2f9e44", "#b2f2bb"),
    ("Yellow", "#f08c00", "#ffec99"),
    ("Orange", "#e8590c", "#ffd8a8"),
];

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> String {
    let t = t.clamp(0.0, 1.0);
    let r = (a.0 as f64 + (b.0 as f64 - a.0 as f64) * t).round().clamp(0.0, 255.0) as u8;
    let g = (a.1 as f64 + (b.1 as f64 - a.1 as f64) * t).round().clamp(0.0, 255.0) as u8;
    let bl = (a.2 as f64 + (b.2 as f64 - a.2 as f64) * t).round().clamp(0.0, 255.0) as u8;
    format!("#{r:02x}{g:02x}{bl:02x}")
}

/// Automatically returns 5 ordered shades (S1..S5) for any preset or custom hex color.
fn shades_for_color(color: &str) -> [String; 5] {
    let norm = color.trim().to_ascii_lowercase();
    for (_, shades) in EXCALIDRAW_COLOR_FAMILIES {
        if shades.iter().any(|s| *s == norm) {
            return shades.map(|s| s.to_string());
        }
    }
    if let Some(rgb) = parse_hex_rgb(&norm) {
        [
            mix_rgb(rgb, (255, 255, 255), 0.72),
            mix_rgb(rgb, (255, 255, 255), 0.38),
            format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2),
            mix_rgb(rgb, (0, 0, 0), 0.22),
            mix_rgb(rgb, (0, 0, 0), 0.46),
        ]
    } else {
        EXCALIDRAW_COLOR_FAMILIES[0].1.map(|s| s.to_string())
    }
}

const CANVAS_BG_SWATCHES: [(&str, Option<&str>); 7] = [
    ("Theme default", None),
    ("Pure white", Some("#ffffff")),
    ("Pure black", Some("#000000")),
    ("Cool gray", Some("#f8f9fa")),
    ("Soft blue", Some("#f5faff")),
    ("Warm paper", Some("#fffce8")),
    ("Blush", Some("#fdf8f6")),
];

fn is_input_focused() -> bool {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(active) = doc.active_element() else {
        return false;
    };
    let tag = active.tag_name().to_ascii_uppercase();
    if matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
        return true;
    }
    active
        .dyn_ref::<HtmlElement>()
        .map(|el| el.is_content_editable())
        .unwrap_or(false)
}

/// Iterative Ramer-Douglas-Peucker decimation for freehand strokes, keeping
/// matching pressure samples so strokes stay smooth while cutting point count.
#[allow(dead_code)]
fn decimate_freehand_points(points: &mut Vec<[f64; 2]>, pressures: &mut Vec<f64>, eps: f64) {
    let n = points.len();
    if n <= 6 || eps <= 0.0 {
        return;
    }
    let eps_sq = eps * eps;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = points[start];
        let b = points[end];
        let abx = b[0] - a[0];
        let aby = b[1] - a[1];
        let ab_len_sq = abx * abx + aby * aby;
        let mut max_d_sq = -1.0f64;
        let mut max_idx = start;
        for (i, p) in points.iter().enumerate().take(end).skip(start + 1) {
            let d_sq = if ab_len_sq < 1e-12 {
                let dx = p[0] - a[0];
                let dy = p[1] - a[1];
                dx * dx + dy * dy
            } else {
                let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / ab_len_sq).clamp(0.0, 1.0);
                let proj_x = a[0] + t * abx;
                let proj_y = a[1] + t * aby;
                let dx = p[0] - proj_x;
                let dy = p[1] - proj_y;
                dx * dx + dy * dy
            };
            if d_sq > max_d_sq {
                max_d_sq = d_sq;
                max_idx = i;
            }
        }
        if max_d_sq > eps_sq {
            keep[max_idx] = true;
            stack.push((start, max_idx));
            stack.push((max_idx, end));
        }
    }
    let has_pressures = pressures.len() == n;
    let mut new_pts = Vec::with_capacity(n / 2 + 2);
    let mut new_prs = if has_pressures {
        Vec::with_capacity(n / 2 + 2)
    } else {
        Vec::new()
    };
    for i in 0..n {
        if keep[i] {
            new_pts.push(points[i]);
            if has_pressures {
                new_prs.push(pressures[i]);
            }
        }
    }
    *points = new_pts;
    if has_pressures {
        *pressures = new_prs;
    }
}

fn expand_group_selection(page: &WhiteboardPage, ids: &mut HashSet<String>) {
    let mut group_set: HashSet<String> = HashSet::new();
    for el in &page.elements {
        if ids.contains(&el.id) {
            for g in &el.group_ids {
                group_set.insert(g.clone());
            }
        }
    }
    if group_set.is_empty() {
        return;
    }
    for el in &page.elements {
        if el.group_ids.iter().any(|g| group_set.contains(g)) {
            ids.insert(el.id.clone());
        }
    }
}

thread_local! {
    static CLIENT_X_KEY: JsValue = JsValue::from_str("clientX");
    static CLIENT_Y_KEY: JsValue = JsValue::from_str("clientY");
    static GET_COALESCED_KEY: JsValue = JsValue::from_str("getCoalescedEvents");
    static GET_PREDICTED_KEY: JsValue = JsValue::from_str("getPredictedEvents");
    static DOM_CURSOR_CACHE: RefCell<DomCursorCache> = RefCell::new(DomCursorCache::default());
}

#[derive(Default, PartialEq)]
struct DomCursorCache {
    visible: bool,
    radius_tenths: i32,
    color: String,
    is_eraser: bool,
    is_laser: bool,
    is_stylus: bool,
    is_dark: bool,
}

fn hide_dom_cursor(cursor_ref: &NodeRef<leptos::html::Div>) {
    let was_visible = DOM_CURSOR_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        let prev = cache.visible;
        cache.visible = false;
        prev
    });
    if !was_visible {
        return;
    }
    if let Some(el) = cursor_ref.get_untracked() {
        let _ = HtmlElement::style(&el).set_property("display", "none");
    }
}

fn update_dom_cursor(
    cursor_ref: &NodeRef<leptos::html::Div>,
    dot_ref: &NodeRef<leptos::html::Div>,
    brush_cursor: Option<BrushCursorOverlay<'_>>,
    is_dark: bool,
) {
    let Some(cur) = brush_cursor else {
        hide_dom_cursor(cursor_ref);
        return;
    };
    let Some(el) = cursor_ref.get_untracked() else {
        return;
    };
    let r = cur.radius_px.clamp(2.5, 64.0);
    let tx = cur.screen_x - r;
    let ty = cur.screen_y - r;
    let style = HtmlElement::style(&el);
    let _ = style.set_property(
        "transform",
        &format!("translate3d({tx:.2}px,{ty:.2}px,0)"),
    );

    let radius_tenths = (r * 10.0).round() as i32;
    let style_changed = DOM_CURSOR_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        let changed = !cache.visible
            || cache.radius_tenths != radius_tenths
            || cache.is_eraser != cur.is_eraser
            || cache.is_laser != cur.is_laser
            || cache.is_stylus != cur.is_stylus
            || cache.is_dark != is_dark
            || cache.color != cur.color;
        if changed {
            cache.visible = true;
            cache.radius_tenths = radius_tenths;
            cache.is_eraser = cur.is_eraser;
            cache.is_laser = cur.is_laser;
            cache.is_stylus = cur.is_stylus;
            cache.is_dark = is_dark;
            cache.color.clear();
            cache.color.push_str(cur.color);
        }
        changed
    });

    if !style_changed {
        return;
    }

    let diam = r * 2.0;
    let _ = style.set_property("display", "flex");
    let _ = style.set_property("width", &format!("{diam:.1}px"));
    let _ = style.set_property("height", &format!("{diam:.1}px"));

    let (border, bg, shadow, show_dot, dot_bg) = if cur.is_laser {
        (
            format!("2px solid {}", cur.color),
            "transparent".to_string(),
            format!("0 0 8px {}", cur.color),
            true,
            cur.color.to_string(),
        )
    } else if cur.is_eraser {
        let ring = if is_dark {
            "rgba(241,245,249,0.9)"
        } else {
            "rgba(15,23,42,0.8)"
        };
        let fill = if is_dark {
            "rgba(255,255,255,0.12)"
        } else {
            "rgba(15,23,42,0.06)"
        };
        (
            format!("1.5px solid {ring}"),
            fill.to_string(),
            if is_dark {
                "0 0 0 1px rgba(0,0,0,0.65)".to_string()
            } else {
                "0 0 0 1px rgba(255,255,255,0.85)".to_string()
            },
            r >= 9.0,
            ring.to_string(),
        )
    } else {
        let stroke_col = if cur.color.eq_ignore_ascii_case("#0f172a")
            || cur.color.eq_ignore_ascii_case("#000000")
            || cur.color.eq_ignore_ascii_case("#111827")
        {
            if is_dark { "#f8fafc" } else { cur.color }
        } else {
            cur.color
        };
        let halo = if is_dark {
            "0 0 0 1px rgba(0,0,0,0.75)"
        } else {
            "0 0 0 1px rgba(255,255,255,0.9)"
        };
        (
            "none".to_string(),
            stroke_col.to_string(),
            halo.to_string(),
            false,
            stroke_col.to_string(),
        )
    };

    let _ = style.set_property("border", &border);
    let _ = style.set_property("background", &bg);
    let _ = style.set_property("box-shadow", &shadow);

    if let Some(dot) = dot_ref.get_untracked() {
        let dstyle = HtmlElement::style(&dot);
        if show_dot {
            let _ = dstyle.set_property("display", "block");
            let _ = dstyle.set_property("background", &dot_bg);
        } else {
            let _ = dstyle.set_property("display", "none");
        }
    }
}

/// Cached-key sub-pixel `clientX`/`clientY` getter preserving fractional coordinates
/// on high-DPI displays and styluses without per-event JS string allocations.
#[inline]
fn pointer_client_xy(ev: &web_sys::PointerEvent) -> (f64, f64) {
    let cx = CLIENT_X_KEY
        .with(|k| js_sys::Reflect::get(ev.as_ref(), k))
        .ok()
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or_else(|| ev.client_x() as f64);
    let cy = CLIENT_Y_KEY
        .with(|k| js_sys::Reflect::get(ev.as_ref(), k))
        .ok()
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or_else(|| ev.client_y() as f64);
    (cx, cy)
}

/// Layout-aware minimum zoom (maximum zoom-out) for notebook mode so sheets never
/// shrink into tiny multi-page soup. Fits sheet width on portrait tablets/phones
/// and uses a balanced fit-width/height floor on landscape/desktop layouts.
fn notebook_min_zoom(stage_w: f64, stage_h: f64) -> f64 {
    let w = stage_w.max(1.0);
    let h = stage_h.max(1.0);
    let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
    let sheet_h = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT;
    if h >= w {
        ((w - 24.0) / sheet_w).clamp(0.35, 1.0)
    } else {
        let fit_w = (w - 48.0) / sheet_w;
        let fit_h = (h - 48.0) / sheet_h;
        fit_w.min(fit_h).clamp(0.35, 1.0)
    }
}

/// Clamps notebook camera zoom and pan bounds against the active viewport layout.
/// Centers the sheet horizontally when narrower than the viewport; otherwise keeps
/// horizontal/vertical edges reachable with a small margin.
fn clamp_notebook_camera(
    cx: f64,
    cy: f64,
    cz: f64,
    stage_w: f64,
    stage_h: f64,
    total_h: f64,
) -> (f64, f64, f64) {
    let w = stage_w.max(1.0);
    let h = stage_h.max(1.0);
    let z = cz.clamp(notebook_min_zoom(w, h), 6.0);
    let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH * z;
    let clamped_x = if sheet_w <= w {
        (w - sheet_w) * 0.5
    } else {
        let margin = 32.0;
        let min_x = w - sheet_w - margin;
        cx.clamp(min_x, margin)
    };
    let total_px = total_h * z;
    let min_y = -(total_px - h * 0.35).max(0.0);
    let clamped_y = cy.clamp(min_y, 64.0);
    (clamped_x, clamped_y, z)
}

/// Safely extracts high-frequency coalesced pointer samples (120Hz-240Hz mouse/stylus/touch)
/// using `PointerEvent.getCoalescedEvents()` when supported by the browser.
/// Filters out duplicate, non-finite, out-of-order, or bogus `(0, 0)` / spike Android samples.
/// Returns `(screen_x, screen_y, raw_pressure, time_stamp_ms)`.
fn extract_coalesced_samples(
    ev: &web_sys::PointerEvent,
    rect_left: f64,
    rect_top: f64,
) -> Vec<(f64, f64, f64, f64)> {
    let (ev_cx, ev_cy) = pointer_client_xy(ev);
    let ev_sx = ev_cx - rect_left;
    let ev_sy = ev_cy - rect_top;
    let ev_p = ev.pressure() as f64;
    let ev_ts = ev.time_stamp();

    let mut out: Vec<(f64, f64, f64, f64)> = Vec::new();
    let push_clean = |out: &mut Vec<(f64, f64, f64, f64)>, sx: f64, sy: f64, p: f64, ts: f64| {
        if !sx.is_finite() || !sy.is_finite() {
            return;
        }
        let clean_p = if p.is_finite() { p } else { 0.5 };
        if let Some(&(px, py, _, prev_ts)) = out.last() {
            let d = (sx - px).hypot(sy - py);
            if d < 0.15 {
                return;
            }
            let mono_ts = if ts.is_finite() && ts >= prev_ts {
                ts
            } else {
                prev_ts
            };
            out.push((sx, sy, clean_p, mono_ts));
        } else {
            let clean_ts = if ts.is_finite() { ts } else { ev_ts };
            out.push((sx, sy, clean_p, clean_ts));
        }
    };

    if let Ok(func_val) = GET_COALESCED_KEY.with(|k| js_sys::Reflect::get(ev.as_ref(), k)) {
        if let Ok(func) = func_val.dyn_into::<js_sys::Function>() {
            if let Ok(list) = func.call0(ev.as_ref()) {
                if let Ok(arr) = list.dyn_into::<js_sys::Array>() {
                    for i in 0..arr.length() {
                        if let Ok(pe) = arr.get(i).dyn_into::<web_sys::PointerEvent>() {
                            let (cx, cy) = pointer_client_xy(&pe);
                            // Skip bogus (0, 0) coalesced events emitted by some Android tablet browsers
                            if cx.abs() < 0.5 && cy.abs() < 0.5 && ev_cx.hypot(ev_cy) > 8.0 {
                                continue;
                            }
                            let sx = cx - rect_left;
                            let sy = cy - rect_top;
                            // Discard Android coalesced outlier spikes far from the parent event
                            if (sx - ev_sx).hypot(sy - ev_sy) > 260.0 {
                                continue;
                            }
                            push_clean(
                                &mut out,
                                sx,
                                sy,
                                pe.pressure() as f64,
                                pe.time_stamp(),
                            );
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        push_clean(&mut out, ev_sx, ev_sy, ev_p, ev_ts);
    } else if let Some(&(lx, ly, _, _)) = out.last() {
        // Ensure the parent PointerEvent tip is not dropped by Android WebView coalescing
        if (ev_sx - lx).hypot(ev_sy - ly) >= 0.15 {
            push_clean(&mut out, ev_sx, ev_sy, ev_p, ev_ts);
        }
    }
    out
}

/// Detects native & Bluetooth stylus input even when tablet browsers report quirky pointerType
/// values by checking both `pointerType == "pen"` and hardware tilt/twist telemetry.
#[inline]
fn is_stylus_pointer_with_type(ev: &web_sys::PointerEvent, ptype: &str) -> bool {
    if ptype == "pen" {
        return true;
    }
    ptype == "touch" && (ev.tilt_x() != 0 || ev.tilt_y() != 0 || ev.twist() != 0)
}

#[inline]
fn is_stylus_pointer(ev: &web_sys::PointerEvent) -> bool {
    let ptype = ev.pointer_type();
    is_stylus_pointer_with_type(ev, &ptype)
}

/// Detects resting palm/hand-edge contacts on tablets (Android/iPad/Windows) using contact geometry.
#[inline]
fn is_palm_touch_event(ev: &web_sys::PointerEvent) -> bool {
    if ev.pointer_type() != "touch" || is_stylus_pointer(ev) {
        return false;
    }
    let w = ev.width();
    let h = ev.height();
    w >= 28 || h >= 28 || (w * h) >= 750
}

/// Synthesizes smooth, dt-safe EMA-damped pressure from screen-space velocity for mouse/touch
/// and constant-pressure Bluetooth styluses, or responsive wide-range pressure for hardware styluses.
fn resolve_brush_pressure_damped(
    raw_pressure: f64,
    dist_screen: f64,
    dt_ms: f64,
    prev_pressure: f64,
    is_pen_hw: bool,
) -> f64 {
    let prev = if prev_pressure.is_finite() {
        prev_pressure.clamp(0.06, 1.0)
    } else {
        0.52
    };
    if is_pen_hw {
        if !raw_pressure.is_finite() || raw_pressure <= 0.01 || raw_pressure > 1.0 {
            return prev;
        }
        let target = raw_pressure.clamp(0.06, 1.0).powf(0.85);
        let damped = prev * 0.45 + target * 0.55;
        let max_delta = 0.22;
        return (prev + (damped - prev).clamp(-max_delta, max_delta)).clamp(0.06, 1.0);
    }
    let safe_dt = dt_ms.clamp(4.0, 64.0);
    let velocity = (dist_screen / safe_dt).clamp(0.0, 2.4);
    let target = (0.90 - velocity * 0.44).clamp(0.14, 0.92);
    (prev * 0.62 + target * 0.38).clamp(0.14, 0.92)
}

#[derive(Clone, Debug)]
struct ContextMenuState {
    screen_x: f64,
    screen_y: f64,
    world_x: f64,
    world_y: f64,
    arrange_open: bool,
    flip_sub_left: bool,
}

fn copy_text_to_clipboard(text: &str) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Ok(nav) = js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("navigator")) else {
        return;
    };
    let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")) else {
        return;
    };
    if let Some(write_fn) = js_sys::Reflect::get(&clip, &JsValue::from_str("writeText"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
    {
        let _ = write_fn.call1(&clip, &JsValue::from_str(text));
    }
}

fn copy_png_data_url_to_clipboard(
    data_url: &str,
    ctx_toast: RwSignal<Option<String>>,
    success_msg: &'static str,
) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let Some(b64) = data_url.split(',').nth(1) else {
        let _ = ctx_toast.try_set(Some("Failed to encode PNG image".to_string()));
        return;
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) else {
        let _ = ctx_toast.try_set(Some("Failed to decode PNG bytes".to_string()));
        return;
    };
    let arr = js_sys::Uint8Array::from(bytes.as_slice());
    let parts = js_sys::Array::new();
    parts.push(&arr);
    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type("image/png");
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bag) else {
        let _ = ctx_toast.try_set(Some("Failed to create PNG blob".to_string()));
        return;
    };
    let Ok(nav) = js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("navigator")) else {
        let _ = ctx_toast.try_set(Some("Clipboard API unavailable".to_string()));
        return;
    };
    let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")) else {
        let _ = ctx_toast.try_set(Some("Clipboard API unavailable".to_string()));
        return;
    };
    let item_ctor = js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("ClipboardItem"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
    let write_fn = js_sys::Reflect::get(&clip, &JsValue::from_str("write"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
    if let (Some(ctor), Some(write_fn)) = (item_ctor, write_fn) {
        let map = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&map, &JsValue::from_str("image/png"), &blob);
        let args = js_sys::Array::new();
        args.push(&map);
        if let Ok(item) = js_sys::Reflect::construct(&ctor, &args) {
            let items = js_sys::Array::new();
            items.push(&item);
            if let Ok(res) = write_fn.call1(&clip, &items) {
                if let Ok(promise) = res.dyn_into::<js_sys::Promise>() {
                    wasm_bindgen_futures::spawn_local(async move {
                        match JsFuture::from(promise).await {
                            Ok(_) => {
                                let _ = ctx_toast.try_set(Some(success_msg.to_string()));
                            }
                            Err(_) => {
                                let _ = ctx_toast.try_set(Some(
                                    "Clipboard write blocked by browser permissions".to_string(),
                                ));
                            }
                        }
                    });
                    return;
                }
                let _ = ctx_toast.try_set(Some(success_msg.to_string()));
                return;
            }
        }
    }
    copy_text_to_clipboard(data_url);
    let _ = ctx_toast.try_set(Some(success_msg.to_string()));
}

#[component]
pub fn WhiteboardView() -> impl IntoView {
    let toast = use_toast();
    let auth = use_auth();

    let initial_uid = auth.user.get_untracked().map(|u| u.uid);
    // Strict Cloud Mode vs Local Mode separation:
    // - Signed in: load ONLY this account's cloud cache (or clean empty workspace while immediate cloud pull runs).
    // - Signed out: load anonymous local storage notebook.
    let initial_nb = match initial_uid.as_deref() {
        Some(uid) => load_cloud_cached_notebook(uid)
            .unwrap_or_else(|| NotebookWorkspace::fresh(now_ms())),
        None => load_local_notebook(),
    };
    let notebook = RwSignal::new(initial_nb);
    let view_mode = RwSignal::new(WhiteboardViewMode::Library);
    let sidebar_open = RwSignal::new(false);
    let active_tool = RwSignal::new(WhiteboardTool::Select);
    let last_tool = RwSignal::new(WhiteboardTool::Select);
    let active_tool_tip = RwSignal::new(Option::<String>::None);
    let tool_tip_seq = StoredValue::new(0u64);
    let show_tool_tip = move |label: String| {
        let mut token = 0u64;
        tool_tip_seq.update_value(|seq| {
            *seq = seq.saturating_add(1);
            token = *seq;
        });
        let _ = active_tool_tip.try_set(Some(label));
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                let is_current = tool_tip_seq
                    .try_with_value(|seq| *seq == token)
                    .unwrap_or(false);
                if is_current {
                    let _ = active_tool_tip.try_set(None);
                }
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                1_000,
            );
        }
    };
    let tool_tip_label = |tool: &WhiteboardTool| -> &'static str {
        match tool {
            WhiteboardTool::Hand => "Hand (Pan) — H",
            WhiteboardTool::Select => "Selection — V",
            WhiteboardTool::Lasso => "Lasso Selection — S",
            WhiteboardTool::Rectangle => "Rectangle — R",
            WhiteboardTool::Diamond => "Diamond — D",
            WhiteboardTool::Ellipse => "Ellipse — O",
            WhiteboardTool::Arrow => "Arrow — A",
            WhiteboardTool::Line => "Line — L",
            WhiteboardTool::Pencil => "Pencil — P",
            WhiteboardTool::Highlighter => "Highlighter — M",
            WhiteboardTool::Text => "Text — T",
            WhiteboardTool::Eraser => "Eraser — E",
            WhiteboardTool::Image => "Insert Image",
            WhiteboardTool::Frame => "Frame — F",
            WhiteboardTool::StickyNote => "Sticky Note — N",
            WhiteboardTool::Laser => "Laser Pointer — K",
            WhiteboardTool::BucketFill => "Bucket Fill — G",
            WhiteboardTool::Custom(_) => "Custom Tool",
        }
    };
    let selected_ids = RwSignal::new(HashSet::<String>::new());
    let stylus_temp_prev_tool: StoredValue<Option<WhiteboardTool>> = StoredValue::new(None);
    let last_ink_tool = RwSignal::new(WhiteboardTool::Pencil);
    let switch_tool = move |target: WhiteboardTool| {
        stylus_temp_prev_tool.set_value(None);
        if matches!(target, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
            let _ = last_ink_tool.try_set(target.clone());
        }
        let cur = active_tool
            .try_get_untracked()
            .unwrap_or(WhiteboardTool::Select);
        if cur != target {
            let _ = last_tool.try_set(cur);
            let _ = active_tool.try_set(target.clone());
        }
        if !matches!(target, WhiteboardTool::Select | WhiteboardTool::Lasso)
            && !selected_ids.try_get_untracked().unwrap_or_default().is_empty()
        {
            let _ = selected_ids.try_set(HashSet::new());
        }
        show_tool_tip(tool_tip_label(&target).to_string());
    };
    let tool_locked = RwSignal::new(false);
    let default_style = RwSignal::new(ElementStyle::default());
    let default_routing = RwSignal::new(ArrowRouting::Straight);
    let default_start_head = RwSignal::new(Arrowhead::None);
    let default_end_head = RwSignal::new(Arrowhead::Arrow);
    let default_font_size = RwSignal::new(22.0f64);
    let default_font_family = RwSignal::new(FontFamily::Hand);
    let default_text_align = RwSignal::new(TextAlign::Left);
    let is_dark = RwSignal::new(resolve_theme(get_stored_theme()) == "dark");
    let space_down = RwSignal::new(false);
    let is_panning_ui = RwSignal::new(false);
    let show_menu = RwSignal::new(false);
    let show_export_menu = RwSignal::new(false);
    let export_flyout_top = RwSignal::new(Option::<f64>::None);
    let show_more_tools = RwSignal::new(false);
    let show_zoom_menu = RwSignal::new(false);
    let pen_menu_open = RwSignal::new(false);
    let context_menu = RwSignal::new(Option::<ContextMenuState>::None);
    let copied_style = RwSignal::new(Option::<ElementStyle>::None);
    let ctx_toast = RwSignal::new(Option::<String>::None);
    let open_color_popover = RwSignal::new(Option::<&'static str>::None);
    const WB_PREFS_STORAGE_KEY: &str = "pdf-studio-whiteboard-prefs-v1";
    fn default_true() -> bool {
        true
    }
    fn default_eraser_radius() -> f64 {
        14.0
    }
    fn default_laser_color() -> String {
        "#ef4444".to_string()
    }
    #[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
    struct WhiteboardPrefs {
        #[serde(default)]
        draw_to_shape: bool,
        #[serde(default)]
        hold_to_shape: bool,
        #[serde(default = "default_true")]
        scribble_to_erase: bool,
        #[serde(default)]
        pen_mode: bool,
        #[serde(default)]
        pressure_enabled: bool,
        #[serde(default = "default_true")]
        two_finger_tap_undo: bool,
        #[serde(default)]
        eraser_point_mode: bool,
        #[serde(default = "default_eraser_radius")]
        eraser_radius: f64,
        #[serde(default = "default_laser_color")]
        laser_color: String,
        #[serde(default)]
        minimap_open: bool,
        #[serde(default)]
        snap_to_objects: bool,
        #[serde(default = "default_true")]
        arrow_binding_enabled: bool,
        #[serde(default = "default_true")]
        snap_to_midpoints: bool,
        #[serde(default)]
        props_panel_pinned: bool,
        #[serde(default)]
        stylus_hover_dot: bool,
        #[serde(default)]
        stylus_settings: StylusSettings,
        #[serde(default = "default_highlighter_style")]
        highlighter_style: ElementStyle,
    }
    impl Default for WhiteboardPrefs {
        fn default() -> Self {
            Self {
                draw_to_shape: false,
                hold_to_shape: true,
                scribble_to_erase: true,
                pen_mode: false,
                pressure_enabled: false,
                two_finger_tap_undo: true,
                eraser_point_mode: false,
                eraser_radius: 14.0,
                laser_color: "#ef4444".to_string(),
                minimap_open: false,
                snap_to_objects: false,
                arrow_binding_enabled: true,
                snap_to_midpoints: true,
                props_panel_pinned: false,
                stylus_hover_dot: false,
                stylus_settings: StylusSettings::default(),
                highlighter_style: default_highlighter_style(),
            }
        }
    }
    let saved_prefs: WhiteboardPrefs = web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(WB_PREFS_STORAGE_KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str::<WhiteboardPrefs>(&raw).ok())
        .unwrap_or_default();

    let draw_to_shape = RwSignal::new(saved_prefs.draw_to_shape);
    let hold_to_shape = RwSignal::new(saved_prefs.hold_to_shape);
    let scribble_to_erase = RwSignal::new(saved_prefs.scribble_to_erase);
    let hold_shape_timer: StoredValue<Option<i32>> = StoredValue::new(None);
    let live_zoom_pct = RwSignal::new(
        notebook.with_untracked(|nb| {
            nb.active_page()
                .map(|p| (p.camera.zoom * 100.0).round() as i32)
                .unwrap_or(100)
        }),
    );
    let menu_scroll_ref = NodeRef::<leptos::html::Div>::new();
    let menu_can_scroll_down = RwSignal::new(false);
    let pen_mode = RwSignal::new(saved_prefs.pen_mode);
    let pressure_enabled = RwSignal::new(saved_prefs.pressure_enabled);
    let two_finger_tap_undo = RwSignal::new(saved_prefs.two_finger_tap_undo);
    let show_scroll_back = RwSignal::new(false);
    let last_written_element_id = RwSignal::new(Option::<String>::None);
    let eraser_mode = RwSignal::new(if saved_prefs.eraser_point_mode {
        EraserMode::Point
    } else {
        EraserMode::Stroke
    });
    let eraser_radius = RwSignal::new(saved_prefs.eraser_radius.clamp(6.0, 60.0));
    let laser_color = RwSignal::new(saved_prefs.laser_color);
    let laser_style = RwSignal::new(LaserStyle::Beam);
    let minimap_open = RwSignal::new(saved_prefs.minimap_open);
    let snap_to_objects = RwSignal::new(saved_prefs.snap_to_objects);
    let arrow_binding_enabled = RwSignal::new(saved_prefs.arrow_binding_enabled);
    let snap_to_midpoints = RwSignal::new(saved_prefs.snap_to_midpoints);
    let props_panel_pinned = RwSignal::new(saved_prefs.props_panel_pinned);
    let stylus_hover_dot = RwSignal::new(saved_prefs.stylus_hover_dot);
    let stylus_settings = RwSignal::new(saved_prefs.stylus_settings);
    let highlighter_style = RwSignal::new({
        let mut hs = saved_prefs.highlighter_style;
        hs.is_highlighter = true;
        hs.simulate_pressure = false;
        hs
    });
    let update_tool_style = move |f: impl FnOnce(&mut ElementStyle)| {
        if active_tool.try_get_untracked() == Some(WhiteboardTool::Highlighter) {
            let _ = highlighter_style.try_update(|s| {
                f(s);
                s.is_highlighter = true;
                s.simulate_pressure = false;
            });
        } else {
            let _ = default_style.try_update(f);
        }
    };
    let menu_btn_ref = NodeRef::<leptos::html::Button>::new();
    let pen_settings_open = RwSignal::new(false);
    let dock_drag_start: StoredValue<Option<(f64, f64)>> = StoredValue::new(None);
    let dock_drag_moved: StoredValue<bool> = StoredValue::new(false);
    // Collapse hamburger side flyouts whenever the hamburger menu closes (outside click, Esc, item click).
    Effect::new(move |_| {
        if !show_menu.get() {
            pen_menu_open.try_set(false);
            show_export_menu.try_set(false);
        }
    });
    let tablet_telemetry = RwSignal::new(TabletTelemetry::default());
    let stylus_prev_buttons_mask: StoredValue<u16> = StoredValue::new(0);

    Effect::new(move |_| {
        let prefs = WhiteboardPrefs {
            draw_to_shape: draw_to_shape.get(),
            hold_to_shape: hold_to_shape.get(),
            scribble_to_erase: scribble_to_erase.get(),
            pen_mode: pen_mode.get(),
            pressure_enabled: pressure_enabled.get(),
            two_finger_tap_undo: two_finger_tap_undo.get(),
            eraser_point_mode: eraser_mode.get() == EraserMode::Point,
            eraser_radius: eraser_radius.get(),
            laser_color: laser_color.get(),
            minimap_open: minimap_open.get(),
            snap_to_objects: snap_to_objects.get(),
            arrow_binding_enabled: arrow_binding_enabled.get(),
            snap_to_midpoints: snap_to_midpoints.get(),
            props_panel_pinned: props_panel_pinned.get(),
            stylus_hover_dot: stylus_hover_dot.get(),
            stylus_settings: stylus_settings.get(),
            highlighter_style: highlighter_style.get(),
        };
        if let Ok(json) = serde_json::to_string(&prefs) {
            if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
            {
                let _ = storage.set_item(WB_PREFS_STORAGE_KEY, &json);
            }
        }
    });
    let drop_active = RwSignal::new(false);
    let editing_text = RwSignal::new(Option::<TextEditState>::None);
    let cropping_image_id = RwSignal::new(Option::<String>::None);
    let pdf_extract_spec = RwSignal::new(String::new());
    let render_tick = RwSignal::new(0u64);
    fn parse_pdf_page_spec(spec: &str, total: usize) -> Vec<usize> {
        if total == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for raw in spec.split([',', ';', ' ']) {
            let tok = raw.trim();
            if tok.is_empty() {
                continue;
            }
            if let Some((a_s, b_s)) = tok.split_once('-') {
                if let (Ok(a), Ok(b)) = (a_s.trim().parse::<usize>(), b_s.trim().parse::<usize>()) {
                    if a >= 1 && b >= 1 {
                        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                        if lo <= total {
                            for p in lo..=hi.min(total) {
                                let idx = p - 1;
                                if seen.insert(idx) {
                                    out.push(idx);
                                }
                            }
                        }
                    }
                }
            } else if let Ok(p) = tok.parse::<usize>() {
                if p >= 1 && p <= total {
                    let idx = p - 1;
                    if seen.insert(idx) {
                        out.push(idx);
                    }
                }
            }
        }
        out
    }
    // Canvas-only text may not trigger web font downloads before the first paint.
    if let Some(doc) = web_sys::window().and_then(|window| window.document()) {
        if let Ok(fonts) = js_sys::Reflect::get(doc.as_ref(), &JsValue::from_str("fonts")) {
            if let Some(load) = js_sys::Reflect::get(&fonts, &JsValue::from_str("load"))
                .ok()
                .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
            {
                for family in ["Virgil", "Nunito", "Cascadia Code"] {
                    let spec = JsValue::from_str(&format!("16px '{family}'"));
                    let Ok(result) = load.call1(&fonts, &spec) else { continue };
                    let Ok(promise) = result.dyn_into::<js_sys::Promise>() else { continue };
                    wasm_bindgen_futures::spawn_local(async move {
                        if JsFuture::from(promise).await.is_ok() {
                            let _ = render_tick.try_update(|tick| *tick = tick.wrapping_add(1));
                        }
                    });
                }
            }
        }
    }
    let history_version = RwSignal::new(0u64);

    let history_map = StoredValue::new(HashMap::<String, HistoryStack>::new());
    let clipboard = RwSignal::new(Vec::<WhiteboardElement>::new());
    let drag_state: Rc<RefCell<DragAction>> = Rc::new(RefCell::new(DragAction::None));
    let active_freehand: Rc<RefCell<Option<ActiveFreehandStroke>>> = Rc::new(RefCell::new(None));
    let touch_tracker: Rc<RefCell<TouchTracker>> = Rc::new(RefCell::new(TouchTracker::default()));
    let laser_trail: Rc<RefCell<Vec<TrailPoint>>> = Rc::new(RefCell::new(Vec::new()));
    let laser_stroke_id: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
    let laser_fade_raf: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
    let eraser_trail: Rc<RefCell<Vec<TrailPoint>>> = Rc::new(RefCell::new(Vec::new()));
    let eraser_stroke_id: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
    let eraser_fade_raf: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
    let pressure_manual_uniform = StoredValue::new_local(false);
    let last_erase_world: Rc<RefCell<Option<(f64, f64)>>> = Rc::new(RefCell::new(None));
    let hover_cursor: Rc<RefCell<Option<(f64, f64, bool)>>> = Rc::new(RefCell::new(None));
    let cursor_idle_timer = StoredValue::new(Option::<i32>::None);
    let cursor_idle_last_sched = StoredValue::new(0u64);
    let last_stroke_end = StoredValue::new_local(Option::<(f64, f64, u64)>::None);
    let pending_camera: Arc<Mutex<Option<PendingCameraUpdate>>> = Arc::new(Mutex::new(None));
    let cached_canvas_rect: Rc<RefCell<Option<(f64, f64, f64, f64)>>> = Rc::new(RefCell::new(None));
    let minimap_transform: Rc<RefCell<(f64, f64, f64)>> = Rc::new(RefCell::new((0.0, 0.0, 1.0)));
    // Active minimap viewport drag: (start_mx, start_my, start_cam_x, start_cam_y, frozen_tf)
    let minimap_drag = StoredValue::new_local(Option::<(f64, f64, f64, f64, (f64, f64, f64))>::None);
    // Reusable offscreen bitmap cache for O(1) GPU-blitted panning & incremental stroke commits
    let pan_cache_canvas = StoredValue::new_local(Option::<HtmlCanvasElement>::None);
    let pan_cache_origin = StoredValue::new_local(Option::<(f64, f64, f64)>::None);
    // Signature: (page_id, cam_x_i64, cam_y_i64, zoom_i64, target_w, target_h, is_dark)
    let scene_cache_sig = StoredValue::new_local(Option::<(String, i64, i64, i64, u32, u32, bool)>::None);
    let raf_pending: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
    let suppress_next_context_menu: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
    let persist_timer = StoredValue::new(Option::<i32>::None);
    let is_drawing_freehand = StoredValue::new(false);
    let local_dirty = StoredValue::new(false);
    let local_dirty_rev = StoredValue::new(0u64);
    let last_local_edit_ms = StoredValue::new(0u64);
    let wheel_sync_timer = StoredValue::new(Option::<i32>::None);
    let page_tombstones = StoredValue::new(HashMap::<String, u64>::new());
    let last_cloud_etag = StoredValue::new(Option::<String>::None);
    let active_mode_uid = StoredValue::new(initial_uid);
    let cloud_hydrated_uid = StoredValue::new(Option::<String>::None);
    let last_known_element_ids = StoredValue::new({
        let mut ids = HashMap::<String, u64>::new();
        let _ = notebook.try_with_untracked(|nb| {
            for p in &nb.pages {
                for el in &p.elements {
                    ids.insert(el.id.clone(), el.updated_at);
                }
            }
        });
        ids
    });

    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let overlay_canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let cursor_dom_ref = NodeRef::<leptos::html::Div>::new();
    let cursor_dot_ref = NodeRef::<leptos::html::Div>::new();
    let last_pointer_activity_ms = StoredValue::new(0u64);
    let minimap_ref = NodeRef::<leptos::html::Canvas>::new();
    let stage_ref = NodeRef::<leptos::html::Div>::new();
    let image_input_ref = NodeRef::<leptos::html::Input>::new();
    let file_input_ref = NodeRef::<leptos::html::Input>::new();
    let text_editor_ref = NodeRef::<leptos::html::Textarea>::new();
    let cloud_status = RwSignal::new(if auth.user.get_untracked().is_some() {
        // Honest initial state: nothing has contacted the cloud yet this session.
        "syncing"
    } else {
        "local"
    });
    // Mirror real-time whiteboard-notebook sync state into the shared UserProfile indicator.
    Effect::new(move |_| {
        let status = cloud_status.get();
        let online = web_sys::window()
            .map(|w| w.navigator().on_line())
            .unwrap_or(true);
        let mapped = match status {
            "syncing" => NotebookSyncState::Syncing,
            "synced" => {
                if online {
                    NotebookSyncState::Synced
                } else {
                    NotebookSyncState::Offline
                }
            }
            "error" => NotebookSyncState::Error,
            _ => {
                if online {
                    NotebookSyncState::Idle
                } else {
                    NotebookSyncState::Offline
                }
            }
        };
        set_notebook_sync_status(mapped, None);
    });
    let auth_modal_open = RwSignal::new(false);
    let auth_modal_mode = RwSignal::new(AuthMode::SignIn);
    let profile_open = RwSignal::new(false);

    let record_element_tombstone = move |id: &str, el_updated_at: u64| {
        let tomb_ts = now_ms().max(el_updated_at.saturating_add(1));
        page_tombstones.update_value(|tombs| {
            let entry = tombs.entry(id.to_owned()).or_insert(0);
            if tomb_ts > *entry {
                *entry = tomb_ts;
            }
        });
    };

    let sync_element_tombstones = move |nb: &NotebookWorkspace| {
        let mut current_ids = HashMap::<String, u64>::new();
        for p in &nb.pages {
            for el in &p.elements {
                current_ids.insert(el.id.clone(), el.updated_at);
            }
        }
        let ts = now_ms();
        let prev_ids = last_known_element_ids.get_value();
        page_tombstones.update_value(|tombs| {
            for (old_id, old_updated_at) in &prev_ids {
                if !current_ids.contains_key(old_id) {
                    let tomb_ts = ts.max(old_updated_at.saturating_add(1));
                    let entry = tombs.entry(old_id.clone()).or_insert(0);
                    if tomb_ts > *entry {
                        *entry = tomb_ts;
                    }
                }
            }
            for (cur_id, cur_updated_at) in &current_ids {
                if let Some(&t) = tombs.get(cur_id) {
                    if *cur_updated_at > t {
                        tombs.remove(cur_id);
                    }
                }
            }
            if tombs.len() > 2000 {
                let cutoff = ts.saturating_sub(7 * 24 * 60 * 60 * 1000);
                tombs.retain(|_, v| *v >= cutoff);
            }
        });
        last_known_element_ids.set_value(current_ids);
    };

    let refresh_known_element_ids = move |nb: &NotebookWorkspace| {
        let mut ids = HashMap::<String, u64>::new();
        for p in &nb.pages {
            for el in &p.elements {
                ids.insert(el.id.clone(), el.updated_at);
            }
        }
        last_known_element_ids.set_value(ids);
    };

    let upload_in_flight = StoredValue::new(false);
    let upload_started_ms = StoredValue::new(0_u64);
    // Timestamp of the last pull that applied remote state locally; used to skip a
    // stale `merged_remote` snapshot when a pull ran during the upload.
    let last_remote_apply_ms = StoredValue::new(0_u64);
    let inflight_image_assets: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let inflight_pdf_pages: Arc<Mutex<HashSet<(String, usize)>>> =
        Arc::new(Mutex::new(HashSet::new()));

    let ensure_image_asset_hydrated: Arc<dyn Fn(String) + Send + Sync> = {
        let inflight = Arc::clone(&inflight_image_assets);
        Arc::new(move |aid: String| {
            if aid.is_empty()
                || matches!(
                    renderer::get_wb_asset_load_state(&aid),
                    Some(AssetLoadStatus::Failed(_))
                )
            {
                return;
            }
            let already = inflight
                .lock()
                .map(|s| s.contains(&aid))
                .unwrap_or(false);
            if already {
                return;
            }
            if let Ok(mut s) = inflight.lock() {
                s.insert(aid.clone());
            }
            let inflight_inner = Arc::clone(&inflight);
            let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
            wasm_bindgen_futures::spawn_local(async move {
                let res_url = if let Some(url) = get_wb_asset_data_url(&aid).await {
                    Ok(url)
                } else if let Some(uid) = uid_opt {
                    download_wb_asset_bytes(&uid, &aid)
                        .await
                        .map(|(mime, bytes)| encode_bytes_to_data_url(&mime, &bytes))
                } else {
                    Err("Sign in to load synced image".to_string())
                };
                match res_url {
                    Ok(url) => {
                        renderer::set_wb_asset_load_state(&aid, None);
                        preload_whiteboard_image(&url, move || {
                            scene_cache_sig.set_value(None);
                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                        });
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    }
                    Err(msg) => {
                        renderer::set_wb_asset_load_state(&aid, Some(AssetLoadStatus::Failed(msg)));
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    }
                }
                if let Ok(mut s) = inflight_inner.lock() {
                    s.remove(&aid);
                }
            });
        })
    };

    let request_pdf_page_render: Arc<dyn Fn(String, usize, Option<String>, Option<String>) + Send + Sync> = {
        let inflight = Arc::clone(&inflight_pdf_pages);
        Arc::new(move |el_id: String, page_idx: usize, pdf_asset_id: Option<String>, cover_asset_id: Option<String>| {
            if matches!(
                renderer::get_pdf_page_load_state(&el_id, page_idx),
                Some(AssetLoadStatus::Failed(_))
            ) {
                return;
            }
            let key = (el_id.clone(), page_idx);
            let already = inflight
                .lock()
                .map(|s| s.contains(&key))
                .unwrap_or(false);
            if already {
                return;
            }
            if let Ok(mut s) = inflight.lock() {
                s.insert(key.clone());
            }
            let inflight_inner = Arc::clone(&inflight);
            let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
            wasm_bindgen_futures::spawn_local(async move {
                if page_idx == 0 {
                    if let Some(cov_id) = cover_asset_id.as_deref().filter(|s| !s.is_empty()) {
                        let cov_url = if let Some(u) = get_wb_asset_data_url(cov_id).await {
                            Some(u)
                        } else if let Some(ref uid) = uid_opt {
                            download_wb_asset_bytes(uid, cov_id)
                                .await
                                .ok()
                                .map(|(mime, bytes)| encode_bytes_to_data_url(&mime, &bytes))
                        } else {
                            None
                        };
                        if let Some(url) = cov_url {
                            renderer::cache_pdf_page_url(&el_id, 0, url.clone());
                            preload_whiteboard_image(&url, move || {
                                scene_cache_sig.set_value(None);
                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                            });
                            scene_cache_sig.set_value(None);
                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                            if let Ok(mut s) = inflight_inner.lock() {
                                s.remove(&key);
                            }
                            if pdf_asset_id.as_deref().is_some_and(|s| !s.is_empty())
                                && uid_opt.is_some()
                                && renderer::get_live_pdf_handle(&el_id).is_none()
                            {
                                wasm_bindgen_futures::spawn_local(async move {
                                    let _ = ensure_pdf_live_handle(
                                        &el_id,
                                        pdf_asset_id.as_deref(),
                                        uid_opt.as_deref(),
                                    )
                                    .await;
                                });
                            }
                            return;
                        }
                    }
                }

                match ensure_pdf_live_handle(&el_id, pdf_asset_id.as_deref(), uid_opt.as_deref()).await {
                    Ok(handle) => {
                        match run_with_timeout(
                            crate::pdf_interop::render_pdf_page_jpeg_bytes_capped(
                                handle,
                                (page_idx + 1) as u32,
                                2.0,
                                1800,
                                0.88,
                            ),
                            20_000,
                            "PDF page render timed out — click to retry",
                        )
                        .await
                        {
                            Ok(jpg) => {
                                let url = encode_bytes_to_data_url("image/jpeg", &jpg);
                                renderer::cache_pdf_page_url(&el_id, page_idx, url.clone());
                                preload_whiteboard_image(&url, move || {
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                });
                                scene_cache_sig.set_value(None);
                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                if let Ok(mut s) = inflight_inner.lock() {
                                    s.remove(&key);
                                }

                                // Soft background prefetch for the next page (non-blocking)
                                let next_pg = page_idx + 1;
                                if renderer::get_cached_pdf_page_url(&el_id, next_pg).is_none() {
                                    wasm_bindgen_futures::spawn_local(async move {
                                        crate::pdf_interop::yield_to_ui().await;
                                        if let Ok(Ok(next_jpg)) = run_with_timeout(
                                            crate::pdf_interop::render_pdf_page_jpeg_bytes_capped(
                                                handle,
                                                (next_pg + 1) as u32,
                                                1.15,
                                                960,
                                                0.76,
                                            ),
                                            15_000,
                                            "Prefetch timeout",
                                        )
                                        .await
                                        .map(Ok::<Vec<u8>, String>)
                                        {
                                            let next_url =
                                                encode_bytes_to_data_url("image/jpeg", &next_jpg);
                                            renderer::cache_pdf_page_url(&el_id, next_pg, next_url);
                                        }
                                    });
                                }
                                return;
                            }
                            Err(err) => {
                                renderer::set_pdf_page_load_state(
                                    &el_id,
                                    page_idx,
                                    Some(AssetLoadStatus::Failed(err)),
                                );
                                scene_cache_sig.set_value(None);
                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                            }
                        }
                    }
                    Err(msg) => {
                        renderer::set_pdf_page_load_state(
                            &el_id,
                            page_idx,
                            Some(AssetLoadStatus::Failed(msg)),
                        );
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    }
                }
                if let Ok(mut s) = inflight_inner.lock() {
                    s.remove(&key);
                }
            });
        })
    };

    let cache_epoch = StoredValue::new(0u64);
    let restoring = StoredValue::new(true);
    let save_chunks = move |ws: &NotebookWorkspace| {
        let mode = active_mode_uid.get_value();
        if restoring.get_value() || mode != auth.user.try_get_untracked().flatten().map(|u| u.uid) {
            return;
        }
        let uid = mode.unwrap_or_default();
        sync_element_tombstones(ws);
        chunks::save(&uid, ws, &page_tombstones.get_value(), !uid.is_empty());
    };
    let pull_trigger = StoredValue::new_local(Option::<Rc<dyn Fn(bool)>>::None);
    let pending_remote_pull = StoredValue::new(false);
    let flush_persist_now = move |expected_rev: u64, show_error_toast: bool| {
        if restoring.get_value() || active_mode_uid.get_value() != auth.user.try_get_untracked().flatten().map(|u|u.uid) { return; }
        let _ = notebook.try_with_untracked(|latest| {
            sync_element_tombstones(latest);
            if let Some(u) = auth.user.try_get_untracked().flatten() {
                let uid = u.uid.clone();
                let tombs = page_tombstones.get_value();
                upload_in_flight.set_value(true);
                upload_started_ms.set_value(now_ms());
                let _ = cloud_status.try_set("syncing");
                let epoch = cache_epoch.get_value();
                enqueue_cloud_notebook_save_with_callback(
                    uid.clone(),
                    latest.clone(),
                    tombs,
                    last_cloud_etag.get_value(),
                    move |res| {
                        if cache_epoch.try_get_value() != Some(epoch) { return; }
                        if !auth
                            .user
                            .try_get_untracked()
                            .flatten()
                            .is_some_and(|cur| cur.uid == uid)
                        {
                            upload_in_flight.set_value(false);
                            let _ = cloud_status.try_set("local");
                            return;
                        }
                        match res {
                            Ok(outcome) => {
                                if outcome.etag.is_some() {
                                    last_cloud_etag.set_value(outcome.etag.clone());
                                }
                                if local_dirty_rev.get_value() != expected_rev || is_drawing_freehand.get_value() || editing_text.try_get_untracked().flatten().is_some() {
                                    upload_in_flight.set_value(false);
                                    return;
                                }
                                if let Some((mut merged_nb, merged_tombs)) = outcome.merged_remote {
                                    if !is_drawing_freehand.get_value()
                                        && editing_text.try_get_untracked().flatten().is_none()
                                        && local_dirty_rev.get_value() == expected_rev
                                        // Skip a stale snapshot if a pull applied newer remote
                                        // state while this upload was in flight.
                                        && last_remote_apply_ms.get_value() <= upload_started_ms.get_value()
                                    {
                                        // Preserve local viewport cameras & active page so background
                                        // sync never snaps zoom/pan back or drops local view state.
                                        let _ = notebook.try_update_untracked(|local| {
                                            let local_cameras: HashMap<String, _> = local
                                                .pages
                                                .iter()
                                                .map(|p| (p.id.clone(), p.camera.clone()))
                                                .collect();
                                            // Preserve hydrated in-memory data_urls so offloaded
                                            // merged snapshots never blank/glitch rendered media.
                                            let local_media: HashMap<(&str, &str), String> = local
                                                .pages
                                                .iter()
                                                .flat_map(|p| p.elements.iter())
                                                .filter_map(|el| match &el.kind {
                                                    ElementKind::Image { data_url, .. } if !data_url.is_empty() => {
                                                        Some(((el.id.as_str(), "img"), data_url.clone()))
                                                    }
                                                    _ => None,
                                                })
                                                .collect();
                                            let local_active = local.active_page_id.clone();
                                            for p in &mut merged_nb.pages {
                                                if let Some(cam) = local_cameras.get(&p.id) {
                                                    p.camera = cam.clone();
                                                }
                                                for el in &mut p.elements {
                                                    if let ElementKind::Image { data_url, .. } = &mut el.kind {
                                                        if data_url.is_empty() {
                                                            if let Some(url) = local_media.get(&(el.id.as_str(), "img")) {
                                                                *data_url = url.clone();
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            if local_active
                                                .as_deref()
                                                .is_some_and(|id| merged_nb.pages.iter().any(|p| p.id == id))
                                            {
                                                merged_nb.active_page_id = local_active;
                                            }
                                            *local = merged_nb.clone();
                                        });
                                        page_tombstones.set_value(merged_tombs);
                                        refresh_known_element_ids(&merged_nb);
                                        chunks::save(&uid, &merged_nb, &page_tombstones.get_value(), false);
                                        scene_cache_sig.set_value(None);
                                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                    }
                                }
                                upload_in_flight.set_value(false);
                                if local_dirty_rev.get_value() == expected_rev {
                                    local_dirty.set_value(false);
                                    let _ = cloud_status.try_set("synced");
                                    if pending_remote_pull.get_value() {
                                        pull_trigger.with_value(|f| {
                                            if let Some(pull) = f {
                                                pull(false);
                                            }
                                        });
                                    }
                                }
                            }
                            Err(err) => {
                                upload_in_flight.set_value(false);
                                local_dirty.set_value(true);
                                // A CAS conflict ("Notebook changed during sync;
                                // retrying later") self-heals on the next flush —
                                // surface it as syncing, not an error.
                                let is_conflict_retry =
                                    err.contains("changed during sync") || err.contains("retrying later");
                                if is_conflict_retry {
                                    let _ = cloud_status.try_set("syncing");
                                } else {
                                    let _ = cloud_status.try_set("error");
                                    if show_error_toast {
                                        toast.error(err);
                                    }
                                }
                            }
                        }
                    },
                );
            } else {
                upload_in_flight.set_value(false);
                if local_dirty_rev.get_value() == expected_rev {
                    local_dirty.set_value(false);
                }
                let _ = cloud_status.try_set("local");
            }
        });
    };

    let flush_before_unload = move || {
        if restoring.get_value() || active_mode_uid.get_value() != auth.user.try_get_untracked().flatten().map(|u| u.uid) { return; }
        if let Some(win) = web_sys::window() {
            if let Some(prev) = persist_timer.get_value() {
                win.clear_timeout_with_handle(prev);
                persist_timer.set_value(None);
            }
        }
        if !local_dirty.get_value() {
            return;
        }
        let _ = notebook.try_with_untracked(save_chunks);
    };

    let schedule_persist = {
        let flush_persist_now = flush_persist_now.clone();
        move || {
            local_dirty.set_value(true);
            let my_rev = local_dirty_rev.get_value().wrapping_add(1);
            local_dirty_rev.set_value(my_rev);
            last_local_edit_ms.set_value(now_ms());
            if auth.user.try_get_untracked().flatten().is_some() {
                let _ = cloud_status.try_set("syncing");
            } else {
                let _ = cloud_status.try_set("local");
            }
            let flush_now = flush_persist_now.clone();
            if let Some(win) = web_sys::window() {
                if let Some(prev) = persist_timer.get_value() {
                    win.clear_timeout_with_handle(prev);
                }
                let cb = Closure::once(move || {
                    persist_timer.set_value(None);
                    // If the user is mid-stroke, wait briefly; even if still drawing after the
                    // grace window, flush anyway so cloud_status never gets stranded on "syncing".
                    if is_drawing_freehand.get_value() {
                        if let Some(w) = web_sys::window() {
                            let flush_retry = flush_now.clone();
                            let retry_cb = Closure::once(move || {
                                persist_timer.set_value(None);
                                flush_retry(local_dirty_rev.get_value(), false);
                            });
                            if let Ok(h) = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                                retry_cb.as_ref().unchecked_ref(),
                                400,
                            ) {
                                persist_timer.set_value(Some(h));
                            }
                            retry_cb.forget();
                        }
                        return;
                    }
                    flush_now(local_dirty_rev.get_value(), false);
                });
                let debounce_ms = 180;
                if let Ok(handle) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    debounce_ms,
                ) {
                    persist_timer.set_value(Some(handle));
                }
                cb.forget();
            }
        }
    };
    let persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync> = {
        let schedule_persist = schedule_persist.clone();
        Arc::new(move |nb: &NotebookWorkspace| {
            save_chunks(nb);
            schedule_persist();
        })
    };
    let sync_cloud_now: Arc<dyn Fn() + Send + Sync> = {
        let flush_persist_now = flush_persist_now.clone();
        Arc::new(move || {
            let Some(u) = auth.user.try_get_untracked().flatten() else {
                let _ = cloud_status.try_set("local");
                return;
            };
            if restoring.get_value() {
                return;
            }
            if let Some(win) = web_sys::window() {
                if let Some(prev) = persist_timer.get_value() {
                    win.clear_timeout_with_handle(prev);
                    persist_timer.set_value(None);
                }
            }
            let hydrated = cloud_hydrated_uid.get_value().as_deref() == Some(u.uid.as_str());
            if !local_dirty.get_value() || !hydrated {
                toast.info("Syncing Whiteboard from Cloud…");
                pull_trigger.with_value(|f| {
                    if let Some(pull) = f {
                        pull(true);
                    }
                });
                return;
            }
            let rev_now = local_dirty_rev.get_value();
            let _ = cloud_status.try_set("syncing");
            toast.info("Syncing Whiteboard to Cloud…");
            flush_persist_now(rev_now, true);
        })
    };

    // Cloud notebook load + multi-device Realtime/ETag/focus/visibility/online sync
    {
        let active_fh_sync = active_freehand.clone();
        let drag_sync = drag_state.clone();
        let pull_in_flight = Rc::new(std::cell::Cell::new(false));
        let pull_started_ms = Rc::new(std::cell::Cell::new(0u64));
        let pull_cloud_now: Rc<dyn Fn(bool)> = {
            let active_fh_sync = active_fh_sync.clone();
            let drag_sync = drag_sync.clone();
            let pull_in_flight = pull_in_flight.clone();
            let pull_started_ms = pull_started_ms.clone();
            let schedule_repush = schedule_persist.clone();
            Rc::new(move |show_syncing: bool| {
                // A slow/stuck upload must NOT starve background pulls for minutes.
                // Pulling while an upload is in flight is safe when nothing is pending
                // locally: the upload path re-merges remote state before its CAS write.
                if restoring.get_value() || local_dirty.get_value() {
                    if !show_syncing {
                        pending_remote_pull.set_value(true);
                    }
                    return;
                }
                if pull_in_flight.get() {
                    // Recover if an earlier pull stalled past 30s
                    if pull_started_ms.get() > 0
                        && now_ms().saturating_sub(pull_started_ms.get()) > 30_000
                    {
                        pull_in_flight.set(false);
                        pull_started_ms.set(0);
                    } else {
                        return;
                    }
                }
                let Some(u) = auth.user.try_get_untracked().flatten() else {
                    return;
                };
                if is_cloud_push_active(&u.uid) {
                    // Don't lose the remote update: schedule a pull for after the
                    // push finishes (the 2s watchdog drains `pending_remote_pull`).
                    pending_remote_pull.set_value(true);
                    return;
                }
                if let Some(win) = web_sys::window() {
                    if !win.navigator().on_line() {
                        return;
                    }
                }
                // Never interrupt an active stroke, drag, or inline text edit
                if active_fh_sync.borrow().is_some()
                    || is_drawing_freehand.get_value()
                    || !matches!(*drag_sync.borrow(), DragAction::None)
                    || editing_text.try_get_untracked().flatten().is_some()
                {
                    if !show_syncing {
                        pending_remote_pull.set_value(true);
                    }
                    return;
                }
                if !show_syncing
                    && (local_dirty.get_value()
                        || persist_timer.get_value().is_some()
                        || now_ms().saturating_sub(last_local_edit_ms.get_value()) < 220)
                {
                    pending_remote_pull.set_value(true);
                    return;
                }
                pending_remote_pull.set_value(false);
                let rev_before = local_dirty_rev.get_value();
                pull_in_flight.set(true);
                pull_started_ms.set(now_ms());
                if show_syncing {
                    let _ = cloud_status.try_set("syncing");
                }
                let uid = u.uid.clone();
                let known_etag = if show_syncing {
                    None
                } else {
                    last_cloud_etag.get_value()
                };
                let pull_in_flight_inner = pull_in_flight.clone();
                let pull_started_inner = pull_started_ms.clone();
                let active_fh_inner = active_fh_sync.clone();
                let drag_inner = drag_sync.clone();
                let schedule_repush_inner = schedule_repush.clone();
                let epoch = cache_epoch.get_value();
                wasm_bindgen_futures::spawn_local(async move {
                    let response = load_cloud_notebook_conditional(&uid, known_etag.as_deref()).await;
                    if cache_epoch.try_get_value() != Some(epoch) { return; }
                    match response {
                        CloudNotebookFetch::Updated {
                            notebook: cloud_nb,
                            tombstones: mut cloud_tombs,
                            etag,
                        } => {
                            let local_changed_during_pull = local_dirty_rev.get_value() != rev_before
                                || persist_timer.get_value().is_some()
                                || local_dirty.get_value();
                            if !local_changed_during_pull
                                && auth
                                    .user
                                    .try_get_untracked()
                                    .flatten()
                                    .is_some_and(|user| user.uid == uid)
                                && active_fh_inner.borrow().is_none()
                                && !is_drawing_freehand.get_value()
                                && matches!(*drag_inner.borrow(), DragAction::None)
                                && editing_text.try_get_untracked().flatten().is_none()
                            {
                                for (k, v) in page_tombstones.get_value() {
                                    cloud_tombs
                                        .entry(k)
                                        .and_modify(|e| {
                                            if v > *e {
                                                *e = v;
                                            }
                                        })
                                        .or_insert(v);
                                }
                                let mut changed = false;
                                let mut needs_repush = false;
                                let needs_initial_cloud_hydration = cloud_hydrated_uid
                                    .get_value()
                                    .as_deref()
                                    != Some(uid.as_str());
                                let is_untouched_fresh_local = !local_dirty.get_value()
                                    && local_dirty_rev.get_value() == 0
                                    && !cloud_nb.pages.is_empty();
                                let _ = notebook.try_update(|local| {
                                    if let Some(ref e) = etag {
                                        set_last_notebook_etag(&uid, e.clone());
                                    }
                                    last_cloud_etag.set_value(etag);
                                    let local_is_blank_default = is_untouched_fresh_local
                                        && local.pages.len() == 1
                                        && local.pages[0].elements.is_empty()
                                        && local.folders.is_empty()
                                        && local.notebooks.len() <= 1
                                        && local.deleted_pages.is_empty()
                                        && local.quick_notes.is_empty();
                                    // In Cloud Mode, initial sync adopts the authoritative cloud state
                                    // directly so anonymous local files never leak into the signed-in view.
                                    let mut merged = if (needs_initial_cloud_hydration
                                        && is_untouched_fresh_local)
                                        || local_is_blank_default
                                    {
                                        let mut adopted = cloud_nb.clone();
                                        adopted.normalize_hierarchy(&cloud_tombs);
                                        // First hydration on a device opens the last-edited page
                                        if let Some(last_edited) =
                                            adopted.pages.iter().max_by_key(|p| p.updated_at)
                                        {
                                            adopted.active_page_id = Some(last_edited.id.clone());
                                        }
                                        adopted
                                    } else {
                                        merge_notebooks(local, &cloud_nb, &cloud_tombs)
                                    };
                                    // Never hijack the user's current pan/zoom or active page on background pull
                                    if !local_is_blank_default {
                                        let local_cameras: HashMap<String, _> = local
                                            .pages
                                            .iter()
                                            .map(|p| (p.id.clone(), p.camera.clone()))
                                            .collect();
                                        for p in &mut merged.pages {
                                            if let Some(cam) = local_cameras.get(&p.id) {
                                                p.camera = cam.clone();
                                            }
                                        }
                                        if local
                                            .active_page_id
                                            .as_deref()
                                            .is_some_and(|id| merged.pages.iter().any(|p| p.id == id))
                                        {
                                            merged.active_page_id = local.active_page_id.clone();
                                        }
                                    }
                                    needs_repush = !local_is_blank_default
                                        && !(needs_initial_cloud_hydration && is_untouched_fresh_local)
                                        && merged.pages.iter().any(|p| {
                                            cloud_nb
                                                .pages
                                                .iter()
                                                .find(|cp| cp.id == p.id)
                                                .is_none_or(|cp| {
                                                    p.updated_at > cp.updated_at
                                                        || p.elements.len() != cp.elements.len()
                                                })
                                        });
                                    if merged != *local
                                        || show_syncing
                                        || needs_repush
                                        || cloud_tombs != page_tombstones.get_value()
                                    {
                                        chunks::save(&uid, &merged, &cloud_tombs, needs_repush);
                                        page_tombstones.set_value(cloud_tombs);
                                        refresh_known_element_ids(&merged);
                                        *local = merged;
                                        last_remote_apply_ms.set_value(now_ms());
                                        changed = true;
                                    }
                                });
                                cloud_hydrated_uid.set_value(Some(uid.clone()));
                                if needs_repush {
                                    schedule_repush_inner();
                                }
                                if changed {
                                    renderer::clear_all_asset_failures();
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            } else if local_dirty.get_value() {
                                // Local edits landed during the pull: drop the fetched snapshot
                                // (applying it now could clobber the fresh local state) and repush
                                // immediately so the upload path merges remote into the fresher
                                // local copy instead of waiting for the next timer tick.
                                schedule_repush_inner();
                            }
                            if auth
                                .user
                                .try_get_untracked()
                                .flatten()
                                .is_some_and(|user| user.uid == uid)
                                && !local_dirty.get_value()
                            {
                                let _ = cloud_status.try_set("synced");
                            }
                        }
                        CloudNotebookFetch::NotModified | CloudNotebookFetch::NotFound => {
                            if auth
                                .user
                                .try_get_untracked()
                                .flatten()
                                .is_some_and(|user| user.uid == uid)
                            {
                                cloud_hydrated_uid.set_value(Some(uid.clone()));
                                if show_syncing && !local_dirty.get_value() {
                                    let _ = cloud_status.try_set("synced");
                                }
                            }
                        }
                        CloudNotebookFetch::Error(_) => {
                            if show_syncing || cloud_status.try_get_untracked() == Some("syncing") {
                                let _ = cloud_status.try_set("error");
                            }
                        }
                    }
                    pull_in_flight_inner.set(false);
                    pull_started_inner.set(0);
                    if pending_remote_pull.get_value() && !local_dirty.get_value() {
                        pull_trigger.with_value(|f| {
                            if let Some(pull) = f {
                                pull(false);
                            }
                        });
                    }
                });
            })
        };
        pull_trigger.set_value(Some(pull_cloud_now.clone()));

        let pull_on_auth = pull_cloud_now.clone();
        let pull_in_flight_auth = pull_in_flight.clone();
        let pull_started_auth = pull_started_ms.clone();
        let restore_epoch = cache_epoch;
        let mut previous_mode = None;
        Effect::new(move |_| {
            let user = auth.user.get();
            let mode = user.as_ref().map(|u|u.uid.clone());
            if previous_mode.as_ref() == Some(&mode) { return; }
            previous_mode = Some(mode.clone());
            restoring.set_value(true);
            let epoch = restore_epoch.get_value().wrapping_add(1);
            restore_epoch.set_value(epoch);
            pull_in_flight_auth.set(false);
            pull_started_auth.set(0);
            if !local_dirty.get_value() {
                page_tombstones.set_value(HashMap::new());
            }
            upload_in_flight.set_value(false);
            if let (Some(win),Some(timer))=(web_sys::window(),persist_timer.get_value()) {
                win.clear_timeout_with_handle(timer);
                persist_timer.set_value(None);
            }
            let pull = pull_on_auth.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let uid = mode.unwrap_or_default();
                let result = chunks::restore(&uid).await;
                if restore_epoch.try_get_value()!=Some(epoch) {return;}
                let mut pending = local_dirty.get_value();
                match result {
                    Ok(Some((mut ws, mut tombs, queued))) => {
                        if pending {
                            for (id, deleted_at) in page_tombstones.get_value() {
                                let current = tombs.entry(id).or_default();
                                *current = (*current).max(deleted_at);
                            }
                            notebook.with_untracked(|cur|ws=merge_notebooks(cur,&ws,&tombs));
                        }
                        pending |= queued;
                        // Open on the page that was last edited (max updated_at) instead of
                        // the first page when (re)entering the whiteboard on this device.
                        if let Some(last_edited) = ws.pages.iter().max_by_key(|p| p.updated_at) {
                            ws.active_page_id = Some(last_edited.id.clone());
                        }
                        page_tombstones.set_value(tombs);
                        refresh_known_element_ids(&ws);
                        notebook.set(ws);
                        scene_cache_sig.set_value(None);
                        render_tick.update(|t|*t=t.wrapping_add(1));
                    }
                    Ok(None) => {
                        notebook.update(offload_notebook_media_in_place);
                    }
                    Err(err) => {
                        if uid.is_empty() {
                            restoring.set_value(false);
                            toast.error(err);
                            cloud_status.set("error");
                            return;
                        }
                        // In Cloud Mode, local IndexedDB is only a cache; always recover from cloud.
                    }
                }
                restoring.set_value(false);
                local_dirty.set_value(pending && !uid.is_empty());
                if pending || uid.is_empty() {notebook.with_untracked(save_chunks);}
                if !uid.is_empty() {
                    if pending {flush_persist_now(local_dirty_rev.get_value(),false)} else {pull(true)}
                }
            });
            let Some(u) = user else {
                disconnect_whiteboard_realtime();
                last_cloud_etag.set_value(None);
                cloud_hydrated_uid.set_value(None);
                // Transitioning from Cloud Mode -> Local Mode: swap back to local storage only.
                if active_mode_uid.get_value().is_some() {
                    let local_nb = load_local_notebook();
                    refresh_known_element_ids(&local_nb);
                    let _ = notebook.try_set(local_nb);
                    local_dirty.set_value(false);
                    local_dirty_rev.set_value(0);
                    active_mode_uid.set_value(None);
                    scene_cache_sig.set_value(None);
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                }
                let _ = cloud_status.try_set("local");
                return;
            };
            let _ = auth_modal_open.try_set(false);
            // Transitioning from Local Mode (or another account) -> Cloud Mode:
            // immediately show ONLY this account's cloud cache (never anonymous local files)
            // and kick off an immediate cloud sync.
            if active_mode_uid.get_value().as_deref() != Some(u.uid.as_str()) {
                let cached_cloud = load_cloud_cached_notebook(&u.uid)
                    .unwrap_or_else(|| NotebookWorkspace::fresh(now_ms()));
                refresh_known_element_ids(&cached_cloud);
                let _ = notebook.try_set(cached_cloud);
                local_dirty.set_value(false);
                local_dirty_rev.set_value(0);
                last_cloud_etag.set_value(None);
                cloud_hydrated_uid.set_value(None);
                active_mode_uid.set_value(Some(u.uid.clone()));
            }
            renderer::clear_all_asset_failures();
            scene_cache_sig.set_value(None);
            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
            let pull_rt = pull_on_auth.clone();
            let pull_flag_rt = pull_in_flight_auth.clone();
            let rt_coalesce_timer: StoredValue<Option<i32>> = StoredValue::new(None);
            connect_whiteboard_realtime(u.uid, move || {
                if pull_flag_rt.get() {
                    // Coalesce concurrent realtime notifications so a burst of remote
                    // strokes arriving mid-pull is never dropped: keep a helper timer
                    // alive until the in-flight pull finishes, then pull once more.
                    if rt_coalesce_timer.with_value(|v| v.is_some()) {
                        return;
                    }
                    let Some(win) = web_sys::window() else {
                        return;
                    };
                    let pull_retry = pull_rt.clone();
                    let flag_rt = pull_flag_rt.clone();
                    let timer_slot = rt_coalesce_timer.clone();
                    let cb = Closure::<dyn FnMut()>::new(move || {
                        if flag_rt.get() {
                            return;
                        }
                        let mut taken: Option<i32> = None;
                        timer_slot.update_value(|v| taken = v.take());
                        if let Some(id) = taken {
                            if let Some(w) = web_sys::window() {
                                w.clear_interval_with_handle(id);
                            }
                        }
                        pull_retry(false);
                    });
                    if let Ok(h) = win.set_interval_with_callback_and_timeout_and_arguments_0(
                        cb.as_ref().unchecked_ref(),
                        280,
                    ) {
                        timer_slot.set_value(Some(h));
                    }
                    cb.forget();
                } else {
                    pull_rt(false);
                }
            });
        });
        on_cleanup(disconnect_whiteboard_realtime);

        if let Some(win) = web_sys::window() {
            let pull_interval = pull_cloud_now.clone();
            let flush_interval = flush_persist_now.clone();
            let pull_flag_watchdog = pull_in_flight.clone();
            let pull_started_watchdog = pull_started_ms.clone();
            let drag_interval = drag_state.clone();
            let interval_cb = Closure::<dyn FnMut()>::new(move || {
                let visible = web_sys::window()
                    .and_then(|w| w.document())
                    .map(|d| !d.hidden())
                    .unwrap_or(true);
                if visible {
                    if upload_in_flight.get_value()
                        && upload_started_ms.get_value() > 0
                        && now_ms().saturating_sub(upload_started_ms.get_value()) > 30_000
                    {
                        upload_in_flight.set_value(false);
                        upload_started_ms.set_value(0);
                        let _ = cloud_status.try_set("error");
                    }
                    if pull_flag_watchdog.get()
                        && pull_started_watchdog.get() > 0
                        && now_ms().saturating_sub(pull_started_watchdog.get()) > 90_000
                    {
                        pull_flag_watchdog.set(false);
                        pull_started_watchdog.set(0);
                        let _ = cloud_status.try_set("error");
                    }
                    let pointer_busy = is_drawing_freehand.get_value()
                        || !matches!(&*drag_interval.borrow(), DragAction::None);
                    if pointer_busy {
                        return;
                    }
                    let dirty = local_dirty.get_value();
                    let no_timer = persist_timer.get_value().is_none();
                    let not_uploading = !upload_in_flight.get_value();
                    if dirty && no_timer && not_uploading {
                        flush_interval(local_dirty_rev.get_value(), false);
                    } else if !dirty
                        && no_timer
                        && not_uploading
                        && !pull_flag_watchdog.get()
                        && pending_remote_pull.get_value()
                    {
                        pending_remote_pull.set_value(false);
                        pull_interval(false);
                    } else if cloud_status.try_get_untracked() == Some("syncing")
                        && no_timer
                        && not_uploading
                        && !pull_flag_watchdog.get()
                    {
                        // Watchdog: never leave UI stranded on "Syncing..." when nothing is queued
                        if auth.user.try_get_untracked().flatten().is_none() {
                            let _ = cloud_status.try_set("local");
                        } else if dirty {
                            flush_interval(local_dirty_rev.get_value(), false);
                        } else {
                            let _ = cloud_status.try_set("synced");
                        }
                    } else {
                        pull_interval(false);
                    }
                }
            });
            let interval_id = win
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    interval_cb.as_ref().unchecked_ref(),
                    2_000,
                )
                .ok();

            let pull_focus = pull_cloud_now.clone();
            let flush_focus = flush_persist_now.clone();
            let focus_cb = Closure::<dyn FnMut()>::new(move || {
                if local_dirty.get_value()
                    && persist_timer.get_value().is_none()
                    && !upload_in_flight.get_value()
                {
                    flush_focus(local_dirty_rev.get_value(), false);
                } else {
                    pull_focus(false);
                }
            });
            let _ = win.add_event_listener_with_callback("focus", focus_cb.as_ref().unchecked_ref());

            let pull_online = pull_cloud_now.clone();
            let flush_online = flush_persist_now.clone();
            let online_cb = Closure::<dyn FnMut()>::new(move || {
                if local_dirty.get_value() {
                    flush_online(local_dirty_rev.get_value(), false);
                } else {
                    pull_online(false);
                }
            });
            let _ = win.add_event_listener_with_callback("online", online_cb.as_ref().unchecked_ref());

            let pagehide_cb = Closure::<dyn FnMut()>::new(move || {
                flush_before_unload();
            });
            let _ = win.add_event_listener_with_callback(
                "pagehide",
                pagehide_cb.as_ref().unchecked_ref(),
            );
            pagehide_cb.forget();

            let doc_opt = win.document();
            let pull_vis = pull_cloud_now.clone();
            let flush_vis = flush_persist_now.clone();
            let vis_cb = Closure::<dyn FnMut()>::new(move || {
                let visible = web_sys::window()
                    .and_then(|w| w.document())
                    .map(|d| !d.hidden())
                    .unwrap_or(false);
                if visible {
                    if local_dirty.get_value()
                        && persist_timer.get_value().is_none()
                        && !upload_in_flight.get_value()
                    {
                        flush_vis(local_dirty_rev.get_value(), false);
                    } else {
                        pull_vis(false);
                    }
                } else {
                    flush_before_unload();
                }
            });
            if let Some(doc) = doc_opt.as_ref() {
                let _ = doc.add_event_listener_with_callback(
                    "visibilitychange",
                    vis_cb.as_ref().unchecked_ref(),
                );
            }

            let cleanup_state = StoredValue::new_local((
                win.clone(),
                doc_opt,
                interval_id,
                interval_cb,
                focus_cb,
                online_cb,
                vis_cb,
            ));
            on_cleanup(move || {
                cleanup_state.with_value(
                    |(win_clean, doc_clean, interval_id, _interval_cb, focus_cb, online_cb, vis_cb)| {
                        if let Some(id) = *interval_id {
                            win_clean.clear_interval_with_handle(id);
                        }
                        let _ = win_clean.remove_event_listener_with_callback(
                            "focus",
                            focus_cb.as_ref().unchecked_ref(),
                        );
                        let _ = win_clean.remove_event_listener_with_callback(
                            "online",
                            online_cb.as_ref().unchecked_ref(),
                        );
                        if let Some(doc) = doc_clean.as_ref() {
                            let _ = doc.remove_event_listener_with_callback(
                                "visibilitychange",
                                vis_cb.as_ref().unchecked_ref(),
                            );
                        }
                    },
                );
            });
        }
    }

    // Schedule dirty-redraw on requestAnimationFrame
    let is_unmounted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let unmounted_clean = Arc::clone(&is_unmounted);
        on_cleanup(move || {
            unmounted_clean.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(win) = web_sys::window() {
                if let Some(h) = wheel_sync_timer.get_value() {
                    win.clear_timeout_with_handle(h);
                    wheel_sync_timer.set_value(None);
                }
                if let Some(h) = hold_shape_timer.get_value() {
                    win.clear_timeout_with_handle(h);
                    hold_shape_timer.set_value(None);
                }
            }
        });
    }

    // Direct synchronous active-stroke renderer onto the dedicated transparent overlay
    // canvas for near-zero input-to-pixel latency on mouse, touch, and stylus.
    let overlay_clear_gen = Rc::new(std::cell::Cell::new(0_u64));
    let active_stroke_dirty = Rc::new(std::cell::Cell::new(false));
    let draw_active_stroke_now = {
        let active_fh_rc = active_freehand.clone();
        let drag_rc = drag_state.clone();
        let hover_rc = hover_cursor.clone();
        let rect_rc = cached_canvas_rect.clone();
        let unmounted_rc = Arc::clone(&is_unmounted);
        let clear_gen_rc = overlay_clear_gen.clone();
        let stroke_dirty_rc = active_stroke_dirty.clone();
        move || {
            if unmounted_rc.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                return;
            }
            clear_gen_rc.set(clear_gen_rc.get().wrapping_add(1));
            stroke_dirty_rc.set(false);
            let Some(overlay_canvas) = overlay_canvas_ref.get_untracked() else {
                return;
            };
            let Some(main_canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((_, _, css_w, css_h)) = measure_canvas_rect(&main_canvas, &rect_rc) else {
                return;
            };
            let dpr = canvas_dpr_for_size(css_w, css_h);
            let dark = is_dark.try_get_untracked().unwrap_or(false);
            let def_style = default_style.try_get_untracked().unwrap_or_default();
            let is_space = space_down.try_get_untracked().unwrap_or(false);
            let is_panning = matches!(
                &*drag_rc.borrow(),
                DragAction::Pan { .. } | DragAction::Pinch { .. }
            );
            let show_stylus_dot = stylus_hover_dot.try_get_untracked().unwrap_or(false);
            let hover_pt = (*hover_rc.borrow()).filter(|&(_, _, is_sty)| !is_sty || show_stylus_dot);
            let _ = notebook.try_with_untracked(|nb| {
                let Some(page) = nb.active_page() else {
                    return;
                };
                if let Some(active_stroke) = active_fh_rc.borrow().as_ref() {
                    let live_pt = if !is_space
                        && !is_panning
                        && (!active_stroke.is_pen || show_stylus_dot)
                    {
                        hover_pt.or_else(|| {
                            if let ElementKind::Freehand { points, .. } = &active_stroke.element.kind {
                                points.last().map(|p| {
                                    let sx = page.camera.x + (active_stroke.element.x + p[0]) * page.camera.zoom;
                                    let sy = page.camera.y + (active_stroke.element.y + p[1]) * page.camera.zoom;
                                    (sx, sy, active_stroke.is_pen)
                                })
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let brush_cursor = live_pt.map(|(hx, hy, is_sty)| BrushCursorOverlay {
                        screen_x: hx,
                        screen_y: hy,
                        radius_px: (active_stroke.element.style.stroke_width * 0.5 * page.camera.zoom).clamp(2.0, 64.0),
                        color: &active_stroke.element.style.stroke_color,
                        is_eraser: false,
                        is_laser: false,
                        is_stylus: is_sty,
                    });
                    let bounds_hint = if matches!(active_stroke.element.kind, ElementKind::Freehand { .. }) {
                        Some((
                            active_stroke.min_x,
                            active_stroke.min_y,
                            active_stroke.max_x,
                            active_stroke.max_y,
                        ))
                    } else {
                        None
                    };
                    // Keep the in-progress preview separate from the committed scene.
                    render_active_stroke_to_overlay(
                        &overlay_canvas,
                        page,
                        &active_stroke.element,
                        &active_stroke.predicted_pts,
                        bounds_hint,
                        css_w,
                        css_h,
                        dpr,
                        None,
                        dark,
                    );
                    if !active_stroke.is_pen || show_stylus_dot {
                        update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
                    }
                }
            });
        }
    };

    // Coalesce high-frequency pointermove active-stroke redraws to at most 1 per animation frame
    // using a single reusable Closure (zero per-frame Closure leaks).
    let active_stroke_raf_pending = Rc::new(std::cell::Cell::new(false));
    let schedule_active_stroke_draw: Rc<dyn Fn()> = {
        let pending = active_stroke_raf_pending.clone();
        let dirty = active_stroke_dirty.clone();
        let unmounted = Arc::clone(&is_unmounted);
        let raf_cb: Rc<Closure<dyn FnMut()>> = {
            let pending_cb = pending.clone();
            let dirty_cb = dirty.clone();
            let draw_cb = draw_active_stroke_now.clone();
            let unmounted_cb = Arc::clone(&unmounted);
            Rc::new(Closure::new(move || {
                pending_cb.set(false);
                if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                    return;
                }
                if !dirty_cb.get() {
                    return;
                }
                draw_cb();
            }))
        };
        Rc::new(move || {
            dirty.set(true);
            if unmounted.load(std::sync::atomic::Ordering::Relaxed) || pending.get() {
                return;
            }
            pending.set(true);
            if let Some(win) = web_sys::window() {
                if win
                    .request_animation_frame(raf_cb.as_ref().as_ref().unchecked_ref())
                    .is_ok()
                {
                    return;
                }
            }
            pending.set(false);
        })
    };

    // Zero-canvas GPU-composited hover cursor updater (`transform: translate3d`).
    // Never touches any 2D canvas, never allocates/clears a HiDPI backing store,
    // and never triggers full-scene redraws on hover.
    let draw_hover_cursor_now = {
        let active_fh_rc = active_freehand.clone();
        let drag_rc = drag_state.clone();
        let hover_rc = hover_cursor.clone();
        let unmounted_rc = Arc::clone(&is_unmounted);
        move || {
            if unmounted_rc.load(std::sync::atomic::Ordering::Relaxed)
                || is_document_hidden()
                || active_fh_rc.borrow().is_some()
            {
                return;
            }
            let dark = is_dark.try_get_untracked().unwrap_or(false);
            let cur_tool = active_tool.try_get_untracked().unwrap_or_default();
            let cur_style = if cur_tool == WhiteboardTool::Highlighter {
                highlighter_style
                    .try_get_untracked()
                    .unwrap_or_else(default_highlighter_style)
            } else {
                default_style.try_get_untracked().unwrap_or_default()
            };
            let cur_eraser_mode = eraser_mode.try_get_untracked().unwrap_or_default();
            let cur_eraser_rad = eraser_radius.try_get_untracked().unwrap_or(14.0);
            let cur_laser_color = laser_color
                .try_get_untracked()
                .unwrap_or_else(|| "#ef4444".to_string());
            let is_space = space_down.try_get_untracked().unwrap_or(false);
            let is_panning = matches!(
                &*drag_rc.borrow(),
                DragAction::Pan { .. } | DragAction::Pinch { .. }
            );
            let show_stylus_dot = stylus_hover_dot.try_get_untracked().unwrap_or(false);
            let hover_pt = (*hover_rc.borrow()).filter(|&(_, _, is_sty)| !is_sty || show_stylus_dot);
            let _ = notebook.try_with_untracked(|nb| {
                let zoom = nb.active_page().map(|p| p.camera.zoom).unwrap_or(1.0);
                let brush_cursor = if !nb.view_mode && !is_space && !is_panning {
                    hover_pt.and_then(|(hx, hy, is_stylus)| match cur_tool {
                        WhiteboardTool::Pencil | WhiteboardTool::Highlighter => Some(BrushCursorOverlay {
                            screen_x: hx,
                            screen_y: hy,
                            radius_px: (cur_style.stroke_width * zoom * 0.5).clamp(2.0, 64.0),
                            color: &cur_style.stroke_color,
                            is_eraser: false,
                            is_laser: false,
                            is_stylus,
                        }),
                        WhiteboardTool::Eraser => Some(BrushCursorOverlay {
                            screen_x: hx,
                            screen_y: hy,
                            radius_px: if cur_eraser_mode == EraserMode::Point {
                                cur_eraser_rad
                            } else {
                                10.0
                            },
                            color: "#64748b",
                            is_eraser: true,
                            is_laser: false,
                            is_stylus,
                        }),
                        WhiteboardTool::Laser => Some(BrushCursorOverlay {
                            screen_x: hx,
                            screen_y: hy,
                            radius_px: 6.0,
                            color: &cur_laser_color,
                            is_eraser: false,
                            is_laser: true,
                            is_stylus,
                        }),
                        _ => None,
                    })
                } else {
                    None
                };
                update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
            });
        }
    };

    // Coalesce hover cursor draws to at most 1 per animation frame using a reusable Closure.
    let hover_raf_pending = Rc::new(std::cell::Cell::new(false));
    let schedule_hover_cursor_draw: Rc<dyn Fn()> = {
        let pending = hover_raf_pending.clone();
        let unmounted = Arc::clone(&is_unmounted);
        let raf_cb: Rc<Closure<dyn FnMut()>> = {
            let pending_cb = pending.clone();
            let draw_cb = draw_hover_cursor_now.clone();
            let unmounted_cb = Arc::clone(&unmounted);
            Rc::new(Closure::new(move || {
                pending_cb.set(false);
                if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                    return;
                }
                draw_cb();
            }))
        };
        Rc::new(move || {
            if unmounted.load(std::sync::atomic::Ordering::Relaxed) || pending.get() {
                return;
            }
            pending.set(true);
            if let Some(win) = web_sys::window() {
                if win
                    .request_animation_frame(raf_cb.as_ref().as_ref().unchecked_ref())
                    .is_ok()
                {
                    return;
                }
            }
            pending.set(false);
        })
    };

    let cancel_cursor_idle_hide = move || {
        if let Some(handle) = cursor_idle_timer.get_value() {
            if let Some(win) = web_sys::window() {
                win.clear_timeout_with_handle(handle);
            }
            cursor_idle_timer.set_value(None);
        }
    };

    let schedule_cursor_idle_hide: Rc<dyn Fn()> = {
        let hover_rc = hover_cursor.clone();
        let active_fh_rc = active_freehand.clone();
        let drag_rc = drag_state.clone();
        let unmounted = Arc::clone(&is_unmounted);
        let idle_cb: Rc<Closure<dyn FnMut()>> = Rc::new(Closure::new(move || {
            cursor_idle_timer.set_value(None);
            if unmounted.load(std::sync::atomic::Ordering::Relaxed)
                || active_fh_rc.borrow().is_some()
                || !matches!(&*drag_rc.borrow(), DragAction::None)
            {
                return;
            }
            *hover_rc.borrow_mut() = None;
            hide_dom_cursor(&cursor_dom_ref);
        }));
        Rc::new(move || {
            let now = now_ms();
            if cursor_idle_timer.get_value().is_some()
                && now.saturating_sub(cursor_idle_last_sched.get_value()) < 250
            {
                return;
            }
            cancel_cursor_idle_hide();
            if let Some(win) = web_sys::window() {
                if let Ok(handle) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    idle_cb.as_ref().as_ref().unchecked_ref(),
                    700,
                ) {
                    cursor_idle_timer.set_value(Some(handle));
                    cursor_idle_last_sched.set_value(now);
                }
            }
        })
    };

    // Lightweight O(1) overlay-only eraser trail + cursor renderer & self-stopping fade rAF.
    // Never touches the main scene canvas or invalidates scene_cache during eraser drags.
    let draw_eraser_overlay_now: Rc<dyn Fn()> = {
        let eraser_rc = eraser_trail.clone();
        let fade_raf_rc = eraser_fade_raf.clone();
        let hover_rc = hover_cursor.clone();
        let active_fh_rc = active_freehand.clone();
        let rect_rc = cached_canvas_rect.clone();
        let unmounted_rc = Arc::clone(&is_unmounted);
        let slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let slot_clone = slot.clone();
        let fade_cb: Rc<Closure<dyn FnMut()>> = {
            let flag = fade_raf_rc.clone();
            let next_slot = slot_clone.clone();
            let unmounted_cb = Arc::clone(&unmounted_rc);
            Rc::new(Closure::new(move || {
                *flag.borrow_mut() = false;
                if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                    return;
                }
                if let Some(func) = next_slot.borrow().as_ref().cloned() {
                    func();
                }
            }))
        };
        let f: Rc<dyn Fn()> = Rc::new(move || {
            if unmounted_rc.load(std::sync::atomic::Ordering::Relaxed)
                || is_document_hidden()
                || active_fh_rc.borrow().is_some()
            {
                return;
            }
            let Some(overlay_canvas) = overlay_canvas_ref.get_untracked() else {
                return;
            };
            let Some(main_canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((_, _, css_w, css_h)) = measure_canvas_rect(&main_canvas, &rect_rc) else {
                return;
            };
            let dpr = canvas_dpr_for_size(css_w, css_h);
            let dark = is_dark.try_get_untracked().unwrap_or(false);
            let now = now_ms() as f64;
            {
                let mut tr = eraser_rc.borrow_mut();
                tr.retain(|p| now - p.t < 290.0);
            }
            let trail_snap = eraser_rc.borrow().clone();
            let cur_tool = active_tool.try_get_untracked().unwrap_or_default();
            let cur_eraser_mode = eraser_mode.try_get_untracked().unwrap_or_default();
            let cur_eraser_rad = eraser_radius.try_get_untracked().unwrap_or(14.0);
            let show_stylus_dot = stylus_hover_dot.try_get_untracked().unwrap_or(false);
            let hover_pt = (*hover_rc.borrow()).filter(|&(_, _, is_sty)| !is_sty || show_stylus_dot);
            let brush_cursor = if cur_tool == WhiteboardTool::Eraser {
                hover_pt.map(|(hx, hy, is_stylus)| BrushCursorOverlay {
                    screen_x: hx,
                    screen_y: hy,
                    radius_px: if cur_eraser_mode == EraserMode::Point {
                        cur_eraser_rad
                    } else {
                        10.0
                    },
                    color: "#64748b",
                    is_eraser: true,
                    is_laser: false,
                    is_stylus,
                })
            } else {
                None
            };
            let _ = notebook.try_with_untracked(|nb| {
                if let Some(page) = nb.active_page() {
                    render_eraser_overlay(
                        &overlay_canvas,
                        page,
                        css_w,
                        css_h,
                        dpr,
                        &trail_snap,
                        now,
                        None,
                        dark,
                    );
                }
            });
            update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
            if !trail_snap.is_empty() && !*fade_raf_rc.borrow() {
                *fade_raf_rc.borrow_mut() = true;
                let ok = web_sys::window().is_some_and(|win| {
                    win.request_animation_frame(fade_cb.as_ref().as_ref().unchecked_ref())
                        .is_ok()
                });
                if !ok {
                    *fade_raf_rc.borrow_mut() = false;
                }
            }
        });
        *slot.borrow_mut() = Some(f.clone());
        f
    };

    // Lightweight O(1) overlay-only laser trail + cursor renderer & self-stopping fade rAF.
    // Never touches the main scene canvas or triggers Leptos reactive effects during laser use.
    let draw_laser_overlay_now: Rc<dyn Fn()> = {
        let laser_rc = laser_trail.clone();
        let fade_raf_rc = laser_fade_raf.clone();
        let hover_rc = hover_cursor.clone();
        let active_fh_rc = active_freehand.clone();
        let rect_rc = cached_canvas_rect.clone();
        let unmounted_rc = Arc::clone(&is_unmounted);
        let slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let slot_clone = slot.clone();
        let fade_cb: Rc<Closure<dyn FnMut()>> = {
            let flag = fade_raf_rc.clone();
            let next_slot = slot_clone.clone();
            let unmounted_cb = Arc::clone(&unmounted_rc);
            Rc::new(Closure::new(move || {
                *flag.borrow_mut() = false;
                if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                    return;
                }
                if let Some(func) = next_slot.borrow().as_ref().cloned() {
                    func();
                }
            }))
        };
        let f: Rc<dyn Fn()> = Rc::new(move || {
            if unmounted_rc.load(std::sync::atomic::Ordering::Relaxed)
                || is_document_hidden()
                || active_fh_rc.borrow().is_some()
            {
                return;
            }
            let Some(overlay_canvas) = overlay_canvas_ref.get_untracked() else {
                return;
            };
            let Some(main_canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((_, _, css_w, css_h)) = measure_canvas_rect(&main_canvas, &rect_rc) else {
                return;
            };
            let dpr = canvas_dpr_for_size(css_w, css_h);
            let dark = is_dark.try_get_untracked().unwrap_or(false);
            let now = now_ms() as f64;
            let cur_laser_style = laser_style.try_get_untracked().unwrap_or(LaserStyle::Beam);
            let cur_laser_color = laser_color
                .try_get_untracked()
                .unwrap_or_else(|| "#ef4444".to_string());
            let laser_ttl = match cur_laser_style {
                LaserStyle::Dot => 200.0,
                LaserStyle::Beam => 900.0,
                LaserStyle::Trail => 1650.0,
            };
            {
                let mut tr = laser_rc.borrow_mut();
                tr.retain(|p| now - p.t < laser_ttl);
            }
            let trail_snap = laser_rc.borrow().clone();
            let cur_tool = active_tool.try_get_untracked().unwrap_or_default();
            let show_stylus_dot = stylus_hover_dot.try_get_untracked().unwrap_or(false);
            let hover_pt = (*hover_rc.borrow()).filter(|&(_, _, is_sty)| !is_sty || show_stylus_dot);
            let brush_cursor = if cur_tool == WhiteboardTool::Laser {
                hover_pt.map(|(hx, hy, is_stylus)| BrushCursorOverlay {
                    screen_x: hx,
                    screen_y: hy,
                    radius_px: 6.0,
                    color: &cur_laser_color,
                    is_eraser: false,
                    is_laser: true,
                    is_stylus,
                })
            } else {
                None
            };
            let _ = notebook.try_with_untracked(|nb| {
                if let Some(page) = nb.active_page() {
                    render_laser_overlay(
                        &overlay_canvas,
                        page,
                        css_w,
                        css_h,
                        dpr,
                        &trail_snap,
                        now,
                        &cur_laser_color,
                        cur_laser_style,
                        None,
                        dark,
                    );
                }
            });
            update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
            if !trail_snap.is_empty() && !*fade_raf_rc.borrow() {
                *fade_raf_rc.borrow_mut() = true;
                let ok = web_sys::window().is_some_and(|win| {
                    win.request_animation_frame(fade_cb.as_ref().as_ref().unchecked_ref())
                        .is_ok()
                });
                if !ok {
                    *fade_raf_rc.borrow_mut() = false;
                }
            }
        });
        *slot.borrow_mut() = Some(f.clone());
        f
    };

    let laser_raf_pending = Rc::new(std::cell::Cell::new(false));
    let schedule_laser_overlay_draw: Rc<dyn Fn()> = {
        let pending = laser_raf_pending.clone();
        let unmounted = Arc::clone(&is_unmounted);
        let raf_cb: Rc<Closure<dyn FnMut()>> = {
            let pending_cb = pending.clone();
            let draw_cb = draw_laser_overlay_now.clone();
            let unmounted_cb = Arc::clone(&unmounted);
            Rc::new(Closure::new(move || {
                pending_cb.set(false);
                if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                    return;
                }
                draw_cb();
            }))
        };
        Rc::new(move || {
            if unmounted.load(std::sync::atomic::Ordering::Relaxed) || pending.get() {
                return;
            }
            pending.set(true);
            if let Some(win) = web_sys::window() {
                if win
                    .request_animation_frame(raf_cb.as_ref().as_ref().unchecked_ref())
                    .is_ok()
                {
                    return;
                }
            }
            pending.set(false);
        })
    };

    let (schedule_redraw, redraw_now) = {
        let raf_flag = raf_pending.clone();
        let rect_rc = cached_canvas_rect.clone();
        let flag_inner = raf_flag.clone();
        let drag_inner = drag_state.clone();
        let active_fh_inner = active_freehand.clone();
        let laser_inner = laser_trail.clone();
        let eraser_inner = eraser_trail.clone();
        let hover_inner = hover_cursor.clone();
        let pending_cam_inner = pending_camera.clone();
        let mm_tf_inner = minimap_transform.clone();
        let need_img_inner = Arc::clone(&ensure_image_asset_hydrated);
        let need_pdf_inner = Arc::clone(&request_pdf_page_render);
        let unmounted_cb = Arc::clone(&is_unmounted);
        let unmounted_sched = Arc::clone(&is_unmounted);
        let paint = Rc::new(move || {
            if unmounted_cb.load(std::sync::atomic::Ordering::Relaxed) || is_document_hidden() {
                return;
            }
            flush_pending_camera(&pending_cam_inner, notebook, live_zoom_pct);
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((_, _, css_w, css_h)) = measure_canvas_rect(&canvas, &rect_rc) else {
                return;
            };
            let dpr = canvas_dpr_for_size(css_w, css_h);

                    let _ = notebook.try_with_untracked(|nb| {
                        let blank_page = WhiteboardPage::new_draft(
                            "__blank__".to_string(),
                            String::new(),
                            0,
                        );
                        let page = nb.active_page().unwrap_or(&blank_page);
                        let sel = selected_ids.try_get_untracked().unwrap_or_default();
                        let dark = is_dark.try_get_untracked().unwrap_or(false);
                        let edit_id = editing_text
                            .try_get_untracked()
                            .flatten()
                            .map(|e| e.element_id);
                        let now = now_ms() as f64;
                        let cur_laser_style =
                            laser_style.try_get_untracked().unwrap_or(LaserStyle::Beam);
                        let cur_laser_color = laser_color
                            .try_get_untracked()
                            .unwrap_or_else(|| "#ef4444".to_string());
                        let laser_ttl = match cur_laser_style {
                            LaserStyle::Dot => 200.0,
                            LaserStyle::Beam => 900.0,
                            LaserStyle::Trail => 1650.0,
                        };
                        laser_inner.borrow_mut().retain(|p| now - p.t < laser_ttl);
                        eraser_inner.borrow_mut().retain(|p| now - p.t < 290.0);
                        let laser_snap = laser_inner.borrow().clone();
                        let eraser_snap = eraser_inner.borrow().clone();
                        let cur_tool = active_tool.try_get_untracked().unwrap_or_default();
                        let cur_style = if cur_tool == WhiteboardTool::Highlighter {
                            highlighter_style
                                .try_get_untracked()
                                .unwrap_or_else(default_highlighter_style)
                        } else {
                            default_style.try_get_untracked().unwrap_or_default()
                        };
                        let cur_eraser_mode = eraser_mode.try_get_untracked().unwrap_or_default();
                        let cur_eraser_rad = eraser_radius.try_get_untracked().unwrap_or(14.0);
                        let is_space = space_down.try_get_untracked().unwrap_or(false);
                        let is_panning = matches!(
                            &*drag_inner.borrow(),
                            DragAction::Pan { .. } | DragAction::Pinch { .. }
                        );
                        let show_stylus_dot =
                            stylus_hover_dot.try_get_untracked().unwrap_or(false);
                        let brush_cursor = if !nb.view_mode && !is_space && !is_panning {
                            hover_inner
                                .borrow()
                                .filter(|&(_, _, is_sty)| !is_sty || show_stylus_dot)
                                .and_then(|(hx, hy, is_stylus)| match cur_tool {
                                WhiteboardTool::Pencil | WhiteboardTool::Highlighter => Some(BrushCursorOverlay {
                                    screen_x: hx,
                                    screen_y: hy,
                                    radius_px: (cur_style.stroke_width * page.camera.zoom * 0.5)
                                        .clamp(2.0, 64.0),
                                    color: &cur_style.stroke_color,
                                    is_eraser: false,
                                    is_laser: false,
                                    is_stylus,
                                }),
                                WhiteboardTool::Eraser => Some(BrushCursorOverlay {
                                    screen_x: hx,
                                    screen_y: hy,
                                    radius_px: if cur_eraser_mode == EraserMode::Point {
                                        cur_eraser_rad
                                    } else {
                                        10.0
                                    },
                                    color: "#64748b",
                                    is_eraser: true,
                                    is_laser: false,
                                    is_stylus,
                                }),
                                WhiteboardTool::Laser => Some(BrushCursorOverlay {
                                    screen_x: hx,
                                    screen_y: hy,
                                    radius_px: 6.0,
                                    color: &cur_laser_color,
                                    is_eraser: false,
                                    is_laser: true,
                                    is_stylus,
                                }),
                                _ => None,
                            })
                        } else {
                            None
                        };
                        let (marquee, lasso_snap, lasso_cands, binding_hi, moving_ids) =
                            match &*drag_inner.borrow() {
                                DragAction::Marquee {
                                    start_wx,
                                    start_wy,
                                    curr_wx,
                                    curr_wy,
                                } => (
                                    Some((*start_wx, *start_wy, *curr_wx, *curr_wy)),
                                    None,
                                    None,
                                    None,
                                    None,
                                ),
                                DragAction::Create {
                                    element_id,
                                    binding_highlight,
                                    ..
                                } => {
                                    let text_preview = page
                                        .elements
                                        .iter()
                                        .find(|e| e.id == *element_id)
                                        .and_then(|el| {
                                            if matches!(el.kind, ElementKind::Text { .. })
                                                && (el.width.abs() > 2.0 || el.height.abs() > 2.0)
                                            {
                                                Some((
                                                    el.x,
                                                    el.y,
                                                    el.x + el.width,
                                                    el.y + el.height,
                                                ))
                                            } else {
                                                None
                                            }
                                        });
                                    (text_preview, None, None, binding_highlight.clone(), None)
                                }
                                DragAction::EditLinearPoint {
                                    binding_highlight, ..
                                } => (None, None, None, binding_highlight.clone(), None),
                                DragAction::Move {
                                    originals,
                                    pending_arrow_snap,
                                    ..
                                } => {
                                    let mut ids: HashSet<String> =
                                        originals.iter().map(|(id, _, _)| id.clone()).collect();
                                    for el in &page.elements {
                                        if let ElementKind::Arrow {
                                            start_binding,
                                            end_binding,
                                            ..
                                        } = &el.kind
                                        {
                                            let bound_start = start_binding
                                                .as_ref()
                                                .is_some_and(|b| ids.contains(&b.element_id));
                                            let bound_end = end_binding
                                                .as_ref()
                                                .is_some_and(|b| ids.contains(&b.element_id));
                                            if bound_start || bound_end {
                                                ids.insert(el.id.clone());
                                            }
                                        }
                                    }
                                    (
                                        None,
                                        None,
                                        None,
                                        pending_arrow_snap
                                            .as_ref()
                                            .map(|(_, _, cand)| cand.element_id.clone()),
                                        Some(ids),
                                    )
                                }
                                DragAction::Lasso {
                                    points, candidates, ..
                                } => (
                                    None,
                                    Some(points.clone()),
                                    Some(candidates.clone()),
                                    None,
                                    None,
                                ),
                                _ => (None, None, None, None, None),
                            };

                        let canvas_el: &HtmlCanvasElement = &canvas;
                        // Zero-lag O(1) fast path while drawing a freehand stroke:
                        // render ONLY onto the dedicated transparent overlay canvas.
                        if let Some(active_stroke) = active_fh_inner.borrow().as_ref() {
                            if let Some(overlay_canvas) = overlay_canvas_ref.get_untracked() {
                                let bounds_hint = if matches!(
                                    active_stroke.element.kind,
                                    ElementKind::Freehand { .. }
                                ) {
                                    Some((
                                        active_stroke.min_x,
                                        active_stroke.min_y,
                                        active_stroke.max_x,
                                        active_stroke.max_y,
                                    ))
                                } else {
                                    None
                                };
                                render_active_stroke_to_overlay(
                                    &overlay_canvas,
                                    page,
                                    &active_stroke.element,
                                    &active_stroke.predicted_pts,
                                    bounds_hint,
                                    css_w,
                                    css_h,
                                    dpr,
                                    None,
                                    dark,
                                );
                                update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
                                return;
                            }
                            render_single_element_overlay(
                                canvas_el,
                                page,
                                &active_stroke.element,
                                dpr,
                                brush_cursor,
                                dark,
                            );
                            return;
                        }
            let crop_id = cropping_image_id.try_get_untracked().flatten();
            let overlay_canvas_opt = overlay_canvas_ref.get_untracked();
            let overlay = RenderOverlay {
                selected_ids: &sel,
                marquee,
                lasso_points: lasso_snap.as_deref(),
                lasso_candidates: lasso_cands.as_ref(),
                laser_trail: if overlay_canvas_opt.is_some() {
                    &[]
                } else {
                    &laser_snap
                },
                laser_color: &cur_laser_color,
                laser_style: cur_laser_style,
                eraser_trail: if overlay_canvas_opt.is_some() {
                    &[]
                } else {
                    &eraser_snap
                },
                brush_cursor: if overlay_canvas_opt.is_some() {
                    None
                } else {
                    brush_cursor
                },
                now_ms: now,
                editing_text_id: edit_id.as_deref(),
                cropping_image_id: crop_id.as_deref(),
                binding_highlight_id: binding_hi.as_deref(),
                excluded_ids: moving_ids.as_ref(),
                            is_dark: dark,
                            on_image_loaded: Some(Rc::new(move || {
                                bump_scene_asset_gen();
                                scene_cache_sig.set_value(None);
                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                            })),
                            on_need_image_asset: Some(Rc::new({
                                let f = Arc::clone(&need_img_inner);
                                move |aid: String| f(aid)
                            })),
                            on_need_pdf_page: Some(Rc::new({
                                let f = Arc::clone(&need_pdf_inner);
                                move |eid: String, pg: usize, pdf_aid: Option<String>, cov_aid: Option<String>| {
                                    f(eid, pg, pdf_aid, cov_aid)
                                }
                            })),
                        };
                        let in_pan_or_pinch = matches!(
                            &*drag_inner.borrow(),
                            DragAction::Pan { .. } | DragAction::Pinch { .. }
                        );
                        let in_wheel_gesture = wheel_sync_timer.get_value().is_some();
                        let nb_camera_gesture = page.is_notebook_mode()
                            && (in_pan_or_pinch || in_wheel_gesture)
                            && laser_snap.is_empty()
                            && eraser_snap.is_empty()
                            && edit_id.is_none()
                            && crop_id.is_none();
                        let blitted_pan = if nb_camera_gesture {
                            if render_camera_gesture_from_static_cache(
                                canvas_el, page, css_w, css_h, dpr, &overlay,
                            ) {
                                true
                            } else if sel.is_empty() {
                                if let Some((orig_x, orig_y, orig_zoom)) = pan_cache_origin.get_value() {
                                    let ratio = page.camera.zoom / orig_zoom.max(1e-4);
                                    let dx = (page.camera.x - ratio * orig_x).abs();
                                    let dy = (page.camera.y - ratio * orig_y).abs();
                                    if (0.55..=1.85).contains(&ratio)
                                        && dx <= css_w * 0.48
                                        && dy <= css_h * 0.48
                                    {
                                        pan_cache_canvas.with_value(|cache_opt| {
                                            cache_opt.as_ref().is_some_and(|cache| {
                                                render_camera_gesture_preview_from_cache(
                                                    canvas_el, cache, page, orig_x, orig_y, orig_zoom,
                                                    css_w, css_h, dpr, dark,
                                                )
                                            })
                                        })
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else if matches!(&*drag_inner.borrow(), DragAction::Pan { .. })
                            && sel.is_empty()
                            && laser_snap.is_empty()
                            && eraser_snap.is_empty()
                            && edit_id.is_none()
                            && crop_id.is_none()
                        {
                            if let Some((orig_x, orig_y, orig_zoom)) = pan_cache_origin.get_value() {
                                let dx_css = page.camera.x - orig_x;
                                let dy_css = page.camera.y - orig_y;
                                if (page.camera.zoom - orig_zoom).abs() < 1e-4
                                    && pan_snapshot_covers_viewport(
                                        page, orig_x, orig_y, dx_css, dy_css, css_w, css_h,
                                    )
                                {
                                    pan_cache_canvas.with_value(|cache_opt| {
                                        cache_opt.as_ref().is_some_and(|cache| {
                                            render_pan_preview_from_cache(
                                                canvas_el, cache, page, dx_css, dy_css, css_w,
                                                css_h, dpr, dark,
                                            )
                                        })
                                    })
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if !blitted_pan {
                            render_page_to_canvas(canvas_el, page, css_w, css_h, dpr, &overlay);
                            if nb_camera_gesture && sel.is_empty() {
                                pan_cache_canvas.update_value(|cache| {
                                    snapshot_canvas_to_cache(canvas_el, cache);
                                });
                                pan_cache_origin.set_value(Some((
                                    page.camera.x,
                                    page.camera.y,
                                    page.camera.zoom,
                                )));
                                scene_cache_sig.set_value(Some((
                                    page.id.clone(),
                                    (page.camera.x * 100.0).round() as i64,
                                    (page.camera.y * 100.0).round() as i64,
                                    (page.camera.zoom * 1000.0).round() as i64,
                                    canvas_el.width(),
                                    canvas_el.height(),
                                    dark,
                                )));
                            } else {
                                pan_cache_origin.set_value(None);
                                scene_cache_sig.set_value(None);
                            }
                        }
                        let camera_gesture = is_panning || wheel_sync_timer.get_value().is_some();
                        if !camera_gesture {
                            let want_scroll_back = !page.elements.is_empty()
                                && !has_visible_elements_in_viewport(page, css_w, css_h);
                            if show_scroll_back.try_get_untracked().unwrap_or(false) != want_scroll_back {
                                let _ = show_scroll_back.try_set(want_scroll_back);
                            }
                        }
                        if let Some(ov) = overlay_canvas_opt {
                            if !laser_snap.is_empty() {
                                render_laser_overlay(
                                    &ov,
                                    page,
                                    css_w,
                                    css_h,
                                    dpr,
                                    &laser_snap,
                                    now,
                                    &cur_laser_color,
                                    cur_laser_style,
                                    None,
                                    dark,
                                );
                            } else if !eraser_snap.is_empty() {
                                render_eraser_overlay(
                                    &ov,
                                    page,
                                    css_w,
                                    css_h,
                                    dpr,
                                    &eraser_snap,
                                    now,
                                    None,
                                    dark,
                                );
                            } else {
                                clear_overlay_canvas(&ov);
                            }
                        }
                        update_dom_cursor(&cursor_dom_ref, &cursor_dot_ref, brush_cursor, dark);
                        if minimap_open.try_get_untracked().unwrap_or(false) {
                            if let Some(mm_canvas) = minimap_ref.get_untracked() {
                                let frozen_tf = minimap_drag.get_value().map(|(_, _, _, _, tf)| tf);
                                let tf = render_minimap(
                                    &mm_canvas,
                                    page,
                                    css_w,
                                    css_h,
                                    dark,
                                    frozen_tf,
                                    camera_gesture,
                                );
                                if frozen_tf.is_none() {
                                    *mm_tf_inner.borrow_mut() = tf;
                                }
                            }
                        }
                        if overlay_canvas_ref.get_untracked().is_none()
                            && (!laser_snap.is_empty() || !eraser_snap.is_empty())
                        {
                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                        }
                    });
        });
        let raf_cb: Rc<Closure<dyn FnMut()>> = Rc::new(Closure::new({
            let paint = paint.clone();
            let flag = flag_inner.clone();
            move || {
                if flag.replace(false) { paint(); }
            }
        }));
        let schedule = move || {
            if unmounted_sched.load(std::sync::atomic::Ordering::Relaxed) || *raf_flag.borrow() {
                return;
            }
            *raf_flag.borrow_mut() = true;
            let ok = web_sys::window().is_some_and(|win| {
                win.request_animation_frame(raf_cb.as_ref().as_ref().unchecked_ref())
                    .is_ok()
            });
            if !ok {
                *raf_flag.borrow_mut() = false;
            }
        };
        let paint_now = move || {
            flag_inner.replace(false);
            paint();
        };
        (schedule, paint_now)
    };

    // Reactive redraw trigger whenever signals or canvas mount state change
    {
        let redraw = schedule_redraw.clone();
        let rect_eff = cached_canvas_rect.clone();
        let prev_sidebar = Rc::new(std::cell::Cell::new(None::<bool>));
        Effect::new(move |_| {
            let _ = canvas_ref.get();
            let _ = minimap_ref.get();
            notebook.with(|nb| {
                if let Some(p) = nb.active_page() {
                    let pct = (p.camera.zoom * 100.0).round() as i32;
                    if live_zoom_pct.try_get_untracked() != Some(pct) {
                        let _ = live_zoom_pct.try_set(pct);
                    }
                }
            });
            let _ = selected_ids.get();
            let _ = is_dark.get();
            let _ = editing_text.get();
            let sb = sidebar_open.get();
            if prev_sidebar.get() != Some(sb) {
                prev_sidebar.set(Some(sb));
                *rect_eff.borrow_mut() = None;
            }
            let _ = minimap_open.get();
            let _ = render_tick.get();
            redraw();
        });
    }

    // Sub-vsync `pointerrawupdate` fast-path for Android/Chromium styluses so hardware
    // samples hit the low-latency desynchronized overlay immediately without waiting for
    // compositor frame alignment. Falls back seamlessly when unsupported.
    {
        let drag_raw = drag_state.clone();
        let active_fh_raw = active_freehand.clone();
        let rect_raw = cached_canvas_rect.clone();
        let draw_raw = draw_active_stroke_now.clone();
        let raw_holder: StoredValue<
            Option<(HtmlCanvasElement, Closure<dyn FnMut(web_sys::PointerEvent)>)>,
            LocalStorage,
        > = StoredValue::new_local(None);
        Effect::new(move |_| {
            let Some(canvas) = canvas_ref.get() else {
                return;
            };
            if raw_holder.with_value(|v| v.is_some()) {
                return;
            }
            let drag_cb = drag_raw.clone();
            let active_cb = active_fh_raw.clone();
            let rect_cb = rect_raw.clone();
            let draw_cb = draw_raw.clone();
            let cb = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
                move |ev: web_sys::PointerEvent| {
                    if !matches!(&*drag_cb.borrow(), DragAction::Freehand { .. }) {
                        return;
                    }
                    let ev_pid = ev.pointer_id();
                    let Some(canvas_el) = canvas_ref.get_untracked() else {
                        return;
                    };
                    let Some((rect_left, rect_top, _, _)) = measure_canvas_rect(&canvas_el, &rect_cb)
                    else {
                        return;
                    };
                    let cam_nb_opt = notebook
                        .try_with_untracked(|nb| {
                            nb.active_page().map(|p| {
                                (p.camera.clone(), p.is_notebook_mode(), p.sheet_count.max(1))
                            })
                        })
                        .flatten();
                    let Some((cam, is_nb_mode, nb_sheets)) = cam_nb_opt else {
                        return;
                    };
                    let samples = extract_coalesced_samples(&ev, rect_left, rect_top);
                    if samples.is_empty() {
                        return;
                    }
                    let use_pressure = pressure_enabled.try_get_untracked().unwrap_or(false);
                    let mut changed = false;
                    {
                        let mut guard = active_cb.borrow_mut();
                        let Some(active) = guard.as_mut() else {
                            return;
                        };
                        if !active.is_pen || active.hold_converted || active.pointer_id != ev_pid {
                            return;
                        }
                        let origin_x = active.element.x;
                        let origin_y = active.element.y;
                        let nb_sheet_idx = if is_nb_mode {
                            let step = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT
                                + pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
                            let idx = if origin_y <= 0.0 {
                                0
                            } else {
                                (origin_y / step).floor() as u32
                            };
                            Some(idx.min(nb_sheets - 1))
                        } else {
                            None
                        };
                        if let ElementKind::Freehand { points, pressures } =
                            &mut active.element.kind
                        {
                            for (sample_sx, sample_sy, raw_p, sample_ts) in samples {
                                let (mut rw_x, mut rw_y) =
                                    screen_to_world(&cam, sample_sx, sample_sy);
                                if let Some(sidx) = nb_sheet_idx {
                                    let (cx, cy) =
                                        WhiteboardPage::clamp_to_notebook_sheet(sidx, rw_x, rw_y);
                                    rw_x = cx;
                                    rw_y = cy;
                                }
                                let rx = rw_x - origin_x;
                                let ry = rw_y - origin_y;
                                active.glide_x = rx;
                                active.glide_y = ry;
                                if let Some(last) = points.last().copied() {
                                    let screen_dist =
                                        (rx - last[0]).hypot(ry - last[1]) * cam.zoom.max(0.05);
                                    if screen_dist >= 0.20_f64 {
                                        let dt = if sample_ts.is_finite()
                                            && sample_ts > active.last_sample_ms
                                        {
                                            (sample_ts - active.last_sample_ms).clamp(2.0, 64.0)
                                        } else {
                                            8.0
                                        };
                                        if sample_ts.is_finite()
                                            && sample_ts > active.last_sample_ms
                                        {
                                            active.last_sample_ms = sample_ts;
                                        }
                                        let p_val = if use_pressure {
                                            if raw_p.is_finite()
                                                && raw_p > 0.01
                                                && (raw_p - 0.5).abs() > 0.02
                                            {
                                                active.has_hw_pressure = true;
                                            }
                                            let next_p = if active.has_hw_pressure {
                                                resolve_brush_pressure_damped(
                                                    raw_p,
                                                    screen_dist,
                                                    dt,
                                                    active.smooth_pressure,
                                                    true,
                                                )
                                            } else {
                                                0.5
                                            };
                                            active.smooth_pressure = next_p;
                                            next_p
                                        } else {
                                            0.5
                                        };
                                        points.push([rx, ry]);
                                        pressures.push(p_val);
                                        active.min_x = active.min_x.min(rx);
                                        active.min_y = active.min_y.min(ry);
                                        active.max_x = active.max_x.max(rx);
                                        active.max_y = active.max_y.max(ry);
                                        changed = true;
                                    }
                                }
                            }
                            active.predicted_pts.clear();
                            if let Some(last_pt) = points.last().copied() {
                                let max_pred_jump = 80.0 / cam.zoom.max(0.25);
                                for (pred_sx, pred_sy) in
                                    extract_predicted_pointer_samples(&ev, rect_left, rect_top)
                                {
                                    let (mut pw_x, mut pw_y) =
                                        screen_to_world(&cam, pred_sx, pred_sy);
                                    if let Some(sidx) = nb_sheet_idx {
                                        let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(
                                            sidx, pw_x, pw_y,
                                        );
                                        pw_x = cx;
                                        pw_y = cy;
                                    }
                                    let prx = pw_x - origin_x;
                                    let pry = pw_y - origin_y;
                                    let jump = (prx - last_pt[0]).hypot(pry - last_pt[1]);
                                    if jump > 0.5 && jump <= max_pred_jump {
                                        active.predicted_pts.push([prx, pry]);
                                    }
                                }
                            }
                        }
                        if changed {
                            let ev_ts = ev.time_stamp();
                            if ev_ts.is_finite() {
                                active.last_live_draw_ms = ev_ts;
                            }
                        }
                    }
                    if changed {
                        renderer::note_ink_input(ev.time_stamp());
                        draw_cb();
                    }
                },
            );
            let opts = web_sys::AddEventListenerOptions::new();
            opts.set_passive(true);
            let _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
                "pointerrawupdate",
                cb.as_ref().unchecked_ref(),
                &opts,
            );
            raw_holder.set_value(Some((canvas, cb)));
        });
        on_cleanup(move || {
            raw_holder.update_value(|slot| {
                if let Some((canvas, cb)) = slot.take() {
                    let _ = canvas.remove_event_listener_with_callback(
                        "pointerrawupdate",
                        cb.as_ref().unchecked_ref(),
                    );
                }
            });
        });
    }

    // Observe actual stage layout changes (initial settle, sidebar animation, split-screen)
    // via browser ResizeObserver without adding web-sys/Cargo.lock dependencies.
    {
        let redraw_ro = schedule_redraw.clone();
        let rect_ro = cached_canvas_rect.clone();
        let ro_holder: StoredValue<Option<(JsValue, Closure<dyn FnMut(JsValue)>)>, LocalStorage> =
            StoredValue::new_local(None);
        Effect::new(move |_| {
            let Some(stage_el) = stage_ref.get() else {
                return;
            };
            if ro_holder.with_value(|v| v.is_some()) {
                return;
            }
            let Some(win) = web_sys::window() else {
                return;
            };
            let Ok(ctor_val) = js_sys::Reflect::get(&win, &JsValue::from_str("ResizeObserver")) else {
                return;
            };
            let Ok(ctor) = ctor_val.dyn_into::<js_sys::Function>() else {
                return;
            };
            let r_cb = rect_ro.clone();
            let d_cb = redraw_ro.clone();
            let cb = Closure::<dyn FnMut(JsValue)>::new(move |_entries: JsValue| {
                *r_cb.borrow_mut() = None;
                d_cb();
            });
            let args = js_sys::Array::of1(cb.as_ref().unchecked_ref());
            if let Ok(observer) = js_sys::Reflect::construct(&ctor, &args) {
                if let Ok(obs_fn) = js_sys::Reflect::get(&observer, &JsValue::from_str("observe"))
                    .and_then(|v| v.dyn_into::<js_sys::Function>())
                {
                    let _ = obs_fn.call1(&observer, stage_el.as_ref());
                    ro_holder.set_value(Some((observer, cb)));
                }
            }
        });
        on_cleanup(move || {
            ro_holder.update_value(|slot| {
                if let Some((observer, _cb)) = slot.take() {
                    if let Ok(disc_fn) =
                        js_sys::Reflect::get(&observer, &JsValue::from_str("disconnect"))
                            .and_then(|v| v.dyn_into::<js_sys::Function>())
                    {
                        let _ = disc_fn.call0(&observer);
                    }
                }
            });
        });
    }

    let push_history = move || {
        let _ = notebook.try_with_untracked(|nb| {
            if let Some(page) = nb.active_page() {
                history_map.update_value(|map| {
                    map.entry(page.id.clone())
                        .or_default()
                        .push(&page.elements);
                });
                let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
            }
        });
    };
    let record_added_history =
        move |el: &WhiteboardElement, before_elements: &[WhiteboardElement], page_id: &str| {
            history_map.update_value(|map| {
                map.entry(page_id.to_string())
                    .or_default()
                    .record_added(el, before_elements);
            });
            let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
        };

    // Universal file / PDF / image / JSON importer (used by file picker, drag-drop, & Ctrl+V paste)
    let import_file: Rc<dyn Fn(web_sys::File, Option<(f64, f64)>)> = {
        let persist = persist_notebook.clone();
        Rc::new(move |file: web_sys::File, drop_world: Option<(f64, f64)>| {
            let persist_inner = persist.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let name = file.name();
                let lower = name.to_ascii_lowercase();
                let mime = file.type_();

                // 1. Excalidraw / native notebook JSON
                if lower.ends_with(".excalidraw")
                    || lower.ends_with(".json")
                    || mime == "application/json"
                {
                    if let Ok(txt_val) = JsFuture::from(file.text()).await {
                        if let Some(raw) = txt_val.as_string() {
                            match import_notebook_or_excalidraw_json(&raw, now_ms()) {
                                Ok(mut imported) => {
                                    offload_notebook_media_in_place(&mut imported);
                                    history_map.update_value(|map| map.clear());
                                    scene_cache_sig.set_value(None);
                                    let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                                    let _ = notebook.try_set(imported.clone());
                                    let _ = selected_ids.try_set(HashSet::new());
                                    persist_inner(&imported);
                                    toast.success("Imported whiteboard scene.");
                                }
                                Err(e) => toast.error(format!("Import failed: {e}")),
                            }
                        }
                    }
                    return;
                }

                // 2. Images (PNG/JPG/WebP/GIF/SVG)
                let is_img = mime.starts_with("image/")
                    || lower.ends_with(".png")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                    || lower.ends_with(".webp")
                    || lower.ends_with(".gif")
                    || lower.ends_with(".svg");
                if is_img {
                    let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                        return;
                    };
                    let bytes = js_sys::Uint8Array::new(&ab).to_vec();
                    let resolved_mime = if mime.is_empty() {
                        "image/png".to_string()
                    } else {
                        mime
                    };
                    let data_url = encode_bytes_to_data_url(&resolved_mime, &bytes);
                    let asset_id = compute_wb_asset_id("img", &bytes);
                    cache_wb_asset_bytes(&asset_id, &resolved_mime, bytes);
                    let (nat_w, nat_h) = measure_image_data_url(&data_url).await.unwrap_or((320, 220));
                    let img_w = nat_w as f64;
                    let img_h = nat_h as f64;

                    push_history();
                    let id = next_uid("img");
                    let ts = now_ms();
                    let stage_dims = stage_ref
                        .get_untracked()
                        .map(|s| {
                            let r = s.get_bounding_client_rect();
                            (r.width(), r.height())
                        })
                        .unwrap_or((960.0, 640.0));
                    let mut updated_nb = None;
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (wx, wy) = drop_world.unwrap_or_else(|| {
                                let (cx, cy) = screen_to_world(
                                    &p.camera,
                                    stage_dims.0 * 0.5,
                                    stage_dims.1 * 0.5,
                                );
                                (cx - img_w * 0.5, cy - img_h * 0.5)
                            });
                            let max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                            p.elements.push(WhiteboardElement {
                                id: id.clone(),
                                x: wx,
                                y: wy,
                                width: img_w,
                                height: img_h,
                                angle: 0.0,
                                seed: (ts as u32).max(1),
                                style: ElementStyle::default(),
                                kind: ElementKind::Image {
                                    data_url: String::new(),
                                    natural_width: nat_w,
                                    natural_height: nat_h,
                                    crop: None,
                                    asset_id: Some(asset_id.clone()),
                                },
                                group_ids: Vec::new(),
                                locked: false,
                                z_index: max_z + 1,
                                updated_at: ts,
                            });
                            p.updated_at = ts;
                            nb.updated_at = ts;
                            updated_nb = Some(nb.clone());
                        }
                    });
                    let _ = last_written_element_id.try_set(Some(id.clone()));
                    preload_whiteboard_image(&data_url, move || {
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    });
                    let mut sel = HashSet::new();
                    sel.insert(id);
                    let _ = selected_ids.try_set(sel);
                    let _ = active_tool.try_set(WhiteboardTool::Select);
                    if let Some(nb) = updated_nb {
                        persist_inner(&nb);
                    }
                    return;
                }

                // 3. PDF documents: instant page-count + content-addressed IDB/Cloud binary store + bounded on-demand page rendering
                if mime == "application/pdf" || lower.ends_with(".pdf") {
                    let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                        toast.error("Could not read PDF file.");
                        return;
                    };
                    let pdf_bytes = js_sys::Uint8Array::new(&ab).to_vec();
                    let pdf_asset_id = compute_wb_asset_id("pdf", &pdf_bytes);
                    cache_wb_asset_bytes(&pdf_asset_id, "application/pdf", pdf_bytes.clone());
                    let u8_arr = js_sys::Uint8Array::from(pdf_bytes.as_slice());
                    match crate::pdf_interop::open_raster_pdf_document(u8_arr).await {
                        Ok((handle, num_pages)) => {
                            let total_pages = (num_pages as usize).max(1);
                            let Ok(first_png) = crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                handle,
                                1,
                                2.5,
                                2800,
                            )
                            .await
                            else {
                                crate::pdf_interop::close_pdf_document(handle);
                                toast.error("Could not render PDF pages.");
                                return;
                            };
                            let cover_asset_id = compute_wb_asset_id("pdfcov", &first_png);
                            let first_url = encode_bytes_to_data_url("image/png", &first_png);
                            cache_wb_asset_bytes(&cover_asset_id, "image/png", first_png);
                            push_history();
                            let ts = now_ms();
                            let eid = next_uid("pdfdoc");
                            renderer::cache_pdf_page_url(&eid, 0, first_url.clone());
                            if total_pages > 1 {
                                renderer::register_live_pdf_handle(&eid, handle);
                            } else {
                                crate::pdf_interop::close_pdf_document(handle);
                            }
                            let mut updated_nb = None;
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    let (base_wx, base_wy) = drop_world
                                        .unwrap_or_else(|| screen_to_world(&p.camera, 240.0, 120.0));
                                    let max_z =
                                        p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                    p.elements.push(WhiteboardElement {
                                        id: eid.clone(),
                                        x: base_wx,
                                        y: base_wy,
                                        width: 340.0,
                                        height: 468.0,
                                        angle: 0.0,
                                        seed: (ts as u32).max(1),
                                        style: ElementStyle::default(),
                                        kind: ElementKind::PdfDocument {
                                            filename: name.clone(),
                                            pages: Vec::new(),
                                            current_page: 0,
                                            total_pages,
                                            natural_width: 612,
                                            natural_height: 792,
                                            asset_id: Some(pdf_asset_id.clone()),
                                            cover_asset_id: Some(cover_asset_id.clone()),
                                        },
                                        group_ids: Vec::new(),
                                        locked: false,
                                        z_index: max_z + 1,
                                        updated_at: ts,
                                    });
                                    p.updated_at = ts;
                                    nb.updated_at = ts;
                                    updated_nb = Some(nb.clone());
                                }
                            });
                            preload_whiteboard_image(&first_url, move || {
                                scene_cache_sig.set_value(None);
                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                            });
                            let mut new_sel = HashSet::new();
                            new_sel.insert(eid.clone());
                            let _ = selected_ids.try_set(new_sel);
                            let _ = active_tool.try_set(WhiteboardTool::Select);
                            if let Some(nb) = updated_nb {
                                persist_inner(&nb);
                            }
                            toast.success(format!(
                                "Imported PDF ({total_pages} page{}).",
                                if total_pages == 1 { "" } else { "s" }
                            ));
                            // Lightweight prefetch of page 2 only (in-memory cache; never bloats signal/localStorage)
                            if total_pages > 1 {
                                let prefetch_eid = eid.clone();
                                wasm_bindgen_futures::spawn_local(async move {
                                    crate::pdf_interop::yield_to_ui().await;
                                    if renderer::get_cached_pdf_page_url(&prefetch_eid, 1).is_some() {
                                        return;
                                    }
                                    if let Ok(png) = crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                        handle,
                                        2,
                                        2.5,
                                        2800,
                                    )
                                    .await
                                    {
                                        let url = encode_bytes_to_data_url("image/png", &png);
                                        renderer::cache_pdf_page_url(&prefetch_eid, 1, url.clone());
                                        preload_whiteboard_image(&url, move || {
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        });
                                    }
                                });
                            }
                        }
                        Err(e) => toast.error(format!("PDF import failed: {e}")),
                    }
                    return;
                }

                // 4. Universal file card for any other dropped/selected file
                let size_bytes = file.size().max(0.0) as u64;
                let is_text = mime.starts_with("text/")
                    || lower.ends_with(".md")
                    || lower.ends_with(".txt")
                    || lower.ends_with(".csv")
                    || lower.ends_with(".rs")
                    || lower.ends_with(".ts")
                    || lower.ends_with(".js")
                    || lower.ends_with(".py");
                let preview_text = if is_text && size_bytes <= 262_144 {
                    JsFuture::from(file.text())
                        .await
                        .ok()
                        .and_then(|v| v.as_string())
                        .map(|s| s.chars().take(220).collect::<String>())
                        .unwrap_or_default()
                } else {
                    String::new()
                };

                // Store raw original file bytes losslessly in content-addressed storage
                // so duplicate files across pages/notebooks share a single binary blob.
                let file_asset_id = JsFuture::from(file.array_buffer())
                    .await
                    .ok()
                    .map(|buf| js_sys::Uint8Array::new(&buf).to_vec())
                    .filter(|b| !b.is_empty())
                    .map(|bytes| {
                        let aid = compute_wb_asset_id("file", &bytes);
                        cache_wb_asset_bytes(&aid, &mime, bytes);
                        aid
                    });

                push_history();
                let id = next_uid("file");
                let ts = now_ms();
                let mut updated_nb = None;
                let _ = notebook.try_update(|nb| {
                    if let Some(p) = nb.active_page_mut() {
                        let (wx, wy) = drop_world
                            .unwrap_or_else(|| screen_to_world(&p.camera, 280.0, 180.0));
                        let max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                        p.elements.push(WhiteboardElement {
                            id: id.clone(),
                            x: wx,
                            y: wy,
                            width: 264.0,
                            height: 112.0,
                            angle: 0.0,
                            seed: (ts as u32).max(1),
                            style: ElementStyle::default(),
                            kind: ElementKind::FileCard {
                                filename: name.clone(),
                                mime: mime.clone(),
                                size_bytes,
                                preview_text: preview_text.clone(),
                                asset_id: file_asset_id.clone(),
                            },
                            group_ids: Vec::new(),
                            locked: false,
                            z_index: max_z + 1,
                            updated_at: ts,
                        });
                        p.updated_at = ts;
                        nb.updated_at = ts;
                        updated_nb = Some(nb.clone());
                    }
                });
                let mut sel = HashSet::new();
                sel.insert(id);
                let _ = selected_ids.try_set(sel);
                let _ = active_tool.try_set(WhiteboardTool::Select);
                if let Some(nb) = updated_nb {
                    persist_inner(&nb);
                }
                toast.info(format!("Added file card: {name}"));
            });
        })
    };

    let do_undo = {
        let persist = persist_notebook.clone();
        let pending_cam_undo = pending_camera.clone();
        move || {
            // Flush any valid same-page wheel/pan/pinch camera frame once before reading
            // or mutating page state so undo never snaps the viewport.
            flush_pending_camera(&pending_cam_undo, notebook, live_zoom_pct);
            pan_cache_origin.set_value(None);
            let mut did_change = false;
            let mut preload_urls: Vec<String> = Vec::new();
            let _ = notebook.try_update_untracked(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let saved_camera = page.camera.clone();
                    let prev = history_map
                        .try_update_value(|map| {
                            map.entry(page.id.clone())
                                .or_default()
                                .undo(&page.elements)
                        })
                        .flatten();
                    if let Some(mut prev) = prev {
                        let ts = now_ms();
                        let prev_ids: HashSet<&str> =
                            prev.iter().map(|e| e.id.as_str()).collect();
                        for cur_el in &page.elements {
                            if !prev_ids.contains(cur_el.id.as_str()) {
                                record_element_tombstone(&cur_el.id, cur_el.updated_at);
                            }
                        }
                        let cur_by_id: HashMap<&str, &WhiteboardElement> = page
                            .elements
                            .iter()
                            .map(|e| (e.id.as_str(), e))
                            .collect();
                        let existing_tombs = page_tombstones.get_value();
                        let mut restored_ids: Vec<String> = Vec::new();
                        for el in &mut prev {
                            let changed = match cur_by_id.get(el.id.as_str()) {
                                None => true,
                                Some(cur) => **cur != *el,
                            };
                            if changed {
                                let prev_tomb = existing_tombs.get(&el.id).copied().unwrap_or(0);
                                el.updated_at = ts.max(prev_tomb.saturating_add(1));
                                restored_ids.push(el.id.clone());
                            }
                            match &el.kind {
                                ElementKind::Image { data_url, asset_id, .. } => {
                                    let resolved = if !data_url.is_empty() {
                                        Some(data_url.clone())
                                    } else {
                                        asset_id.as_deref().and_then(get_wb_asset_data_url_sync)
                                    };
                                    if let Some(u) = resolved {
                                        preload_urls.push(u);
                                    }
                                }
                                ElementKind::PdfDocument {
                                    pages,
                                    current_page,
                                    cover_asset_id,
                                    ..
                                } => {
                                    if let Some(url) = renderer::get_cached_pdf_page_url(&el.id, *current_page)
                                        .or_else(|| pages.get(*current_page).and_then(crate::storage::pdf_snapshot_url))
                                        .or_else(|| {
                                            cover_asset_id
                                                .as_deref()
                                                .and_then(get_wb_asset_data_url_sync)
                                                .or_else(|| pages.first().and_then(crate::storage::pdf_snapshot_url))
                                        })
                                    {
                                        preload_urls.push(url);
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !restored_ids.is_empty() {
                            page_tombstones.update_value(|tombs| {
                                for rid in &restored_ids {
                                    tombs.remove(rid);
                                }
                            });
                        }
                        page.elements = prev;
                        page.updated_at = ts;
                        page.camera = saved_camera;
                        nb.updated_at = ts;
                        did_change = true;
                    }
                }
            });
            if did_change {
                scene_cache_sig.set_value(None);
                let _ = selected_ids.try_set(HashSet::new());
                let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                for url in preload_urls {
                    preload_whiteboard_image(&url, move || {
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    });
                }
                let _ = notebook.try_with_untracked(|nb| persist(nb));
                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
            }
        }
    };

    let do_redo = {
        let persist = persist_notebook.clone();
        let pending_cam_redo = pending_camera.clone();
        move || {
            // Flush any valid same-page wheel/pan/pinch camera frame once before reading
            // or mutating page state so redo never snaps the viewport.
            flush_pending_camera(&pending_cam_redo, notebook, live_zoom_pct);
            pan_cache_origin.set_value(None);
            let mut did_change = false;
            let mut preload_urls: Vec<String> = Vec::new();
            let _ = notebook.try_update_untracked(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let saved_camera = page.camera.clone();
                    let next = history_map
                        .try_update_value(|map| {
                            map.entry(page.id.clone())
                                .or_default()
                                .redo(&page.elements)
                        })
                        .flatten();
                    if let Some(mut next) = next {
                        let ts = now_ms();
                        let next_ids: HashSet<&str> =
                            next.iter().map(|e| e.id.as_str()).collect();
                        for cur_el in &page.elements {
                            if !next_ids.contains(cur_el.id.as_str()) {
                                record_element_tombstone(&cur_el.id, cur_el.updated_at);
                            }
                        }
                        let cur_by_id: HashMap<&str, &WhiteboardElement> = page
                            .elements
                            .iter()
                            .map(|e| (e.id.as_str(), e))
                            .collect();
                        let existing_tombs = page_tombstones.get_value();
                        let mut restored_ids: Vec<String> = Vec::new();
                        for el in &mut next {
                            let changed = match cur_by_id.get(el.id.as_str()) {
                                None => true,
                                Some(cur) => **cur != *el,
                            };
                            if changed {
                                let prev_tomb = existing_tombs.get(&el.id).copied().unwrap_or(0);
                                el.updated_at = ts.max(prev_tomb.saturating_add(1));
                                restored_ids.push(el.id.clone());
                            }
                            match &el.kind {
                                ElementKind::Image { data_url, asset_id, .. } => {
                                    let resolved = if !data_url.is_empty() {
                                        Some(data_url.clone())
                                    } else {
                                        asset_id.as_deref().and_then(get_wb_asset_data_url_sync)
                                    };
                                    if let Some(u) = resolved {
                                        preload_urls.push(u);
                                    }
                                }
                                ElementKind::PdfDocument {
                                    pages,
                                    current_page,
                                    cover_asset_id,
                                    ..
                                } => {
                                    if let Some(url) = renderer::get_cached_pdf_page_url(&el.id, *current_page)
                                        .or_else(|| pages.get(*current_page).and_then(crate::storage::pdf_snapshot_url))
                                        .or_else(|| {
                                            cover_asset_id
                                                .as_deref()
                                                .and_then(get_wb_asset_data_url_sync)
                                                .or_else(|| pages.first().and_then(crate::storage::pdf_snapshot_url))
                                        })
                                    {
                                        preload_urls.push(url);
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !restored_ids.is_empty() {
                            page_tombstones.update_value(|tombs| {
                                for rid in &restored_ids {
                                    tombs.remove(rid);
                                }
                            });
                        }
                        page.elements = next;
                        page.updated_at = ts;
                        page.camera = saved_camera;
                        nb.updated_at = ts;
                        did_change = true;
                    }
                }
            });
            if did_change {
                scene_cache_sig.set_value(None);
                let _ = selected_ids.try_set(HashSet::new());
                let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                for url in preload_urls {
                    preload_whiteboard_image(&url, move || {
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    });
                }
                let _ = notebook.try_with_untracked(|nb| persist(nb));
                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
            }
        }
    };

    let dispatch_stylus_action: Arc<dyn Fn(StylusButtonAction, bool) + Send + Sync> = {
        let undo_act = do_undo.clone();
        let redo_act = do_redo.clone();
        Arc::new(move |action: StylusButtonAction, is_press: bool| match action {
            StylusButtonAction::None => {}
            StylusButtonAction::HoldToErase => {
                if is_press {
                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                    if cur != WhiteboardTool::Eraser {
                        stylus_temp_prev_tool.set_value(Some(cur));
                        let _ = active_tool.try_set(WhiteboardTool::Eraser);
                    }
                } else if let Some(prev) = stylus_temp_prev_tool.get_value() {
                    stylus_temp_prev_tool.set_value(None);
                    let _ = active_tool.try_set(prev);
                }
            }
            StylusButtonAction::ToggleEraser => {
                if !is_press {
                    return;
                }
                stylus_temp_prev_tool.set_value(None);
                let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                let is_pen_tool = |t: &WhiteboardTool| {
                    matches!(
                        t,
                        WhiteboardTool::Pencil
                            | WhiteboardTool::Highlighter
                            | WhiteboardTool::Custom(_)
                    )
                };
                if cur == WhiteboardTool::Eraser {
                    // Strictly Eraser ⇄ Pen/Highlighter: return to the remembered ink-family tool.
                    let back = last_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                    let _ = active_tool.try_set(if is_pen_tool(&back) {
                        back
                    } else {
                        last_ink_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil)
                    });
                } else {
                    let _ = last_tool.try_set(if is_pen_tool(&cur) {
                        cur
                    } else {
                        last_ink_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil)
                    });
                    let _ = active_tool.try_set(WhiteboardTool::Eraser);
                }
                if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                    let _ = selected_ids.try_set(HashSet::new());
                }
            }
            StylusButtonAction::ToggleHighlighter => {
                if !is_press {
                    return;
                }
                stylus_temp_prev_tool.set_value(None);
                let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                let next = if cur == WhiteboardTool::Highlighter {
                    WhiteboardTool::Pencil
                } else {
                    WhiteboardTool::Highlighter
                };
                let _ = last_tool.try_set(cur);
                let _ = last_ink_tool.try_set(next.clone());
                let _ = active_tool.try_set(next.clone());
                show_tool_tip(tool_tip_label(&next).to_string());
                if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                    let _ = selected_ids.try_set(HashSet::new());
                }
            }
            StylusButtonAction::SwitchLastTool => {
                if !is_press {
                    return;
                }
                stylus_temp_prev_tool.set_value(None);
                let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                let prev = last_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                let _ = last_tool.try_set(cur);
                let _ = active_tool.try_set(prev.clone());
                if !matches!(prev, WhiteboardTool::Select | WhiteboardTool::Lasso)
                    && !selected_ids.try_get_untracked().unwrap_or_default().is_empty()
                {
                    let _ = selected_ids.try_set(HashSet::new());
                }
            }
            StylusButtonAction::Undo => {
                if is_press {
                    undo_act();
                }
            }
            StylusButtonAction::Redo => {
                if is_press {
                    redo_act();
                }
            }
            StylusButtonAction::LassoSelect => {
                if is_press {
                    stylus_temp_prev_tool.set_value(None);
                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                    if cur != WhiteboardTool::Lasso {
                        let _ = last_tool.try_set(cur);
                    }
                    let _ = active_tool.try_set(WhiteboardTool::Lasso);
                }
            }
            StylusButtonAction::HandPan => {
                if is_press {
                    stylus_temp_prev_tool.set_value(None);
                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                    if cur != WhiteboardTool::Hand {
                        let _ = last_tool.try_set(cur);
                    }
                    let _ = active_tool.try_set(WhiteboardTool::Hand);
                    if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                }
            }
            StylusButtonAction::LaserPointer => {
                if is_press {
                    stylus_temp_prev_tool.set_value(None);
                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil);
                    if cur != WhiteboardTool::Laser {
                        let _ = last_tool.try_set(cur);
                    }
                    let _ = active_tool.try_set(WhiteboardTool::Laser);
                    if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                }
            }
            StylusButtonAction::NextPage | StylusButtonAction::PrevPage => {
                if !is_press {
                    return;
                }
                let forward = action == StylusButtonAction::NextPage;
                let mut switched = false;
                let _ = notebook.try_update(|nb| {
                    let active_id = nb.active_page_id.clone();
                    let active_book = active_id
                        .as_deref()
                        .and_then(|id| nb.pages.iter().find(|p| p.id == id))
                        .and_then(|p| p.notebook_id.clone());
                    let mut ids: Vec<String> = nb
                        .pages
                        .iter()
                        .filter(|p| active_book.is_none() || p.notebook_id == active_book)
                        .map(|p| p.id.clone())
                        .collect();
                    if ids.len() <= 1 {
                        ids = nb.pages.iter().map(|p| p.id.clone()).collect();
                    }
                    if ids.len() > 1 {
                        let cur_idx = active_id
                            .as_deref()
                            .and_then(|id| ids.iter().position(|x| x == id))
                            .unwrap_or(0);
                        let next_idx = if forward {
                            (cur_idx + 1) % ids.len()
                        } else if cur_idx == 0 {
                            ids.len() - 1
                        } else {
                            cur_idx - 1
                        };
                        nb.active_page_id = Some(ids[next_idx].clone());
                        switched = true;
                    }
                });
                if switched {
                    scene_cache_sig.set_value(None);
                    let _ = selected_ids.try_set(HashSet::new());
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                }
            }
            StylusButtonAction::CyclePenColor => {
                if is_press {
                    if active_tool.try_get_untracked() == Some(WhiteboardTool::Highlighter) {
                        let _ = highlighter_style.try_update(|st| {
                            let idx = HIGHLIGHTER_SWATCHES
                                .iter()
                                .position(|c| c.eq_ignore_ascii_case(&st.stroke_color))
                                .unwrap_or(0);
                            st.stroke_color =
                                HIGHLIGHTER_SWATCHES[(idx + 1) % HIGHLIGHTER_SWATCHES.len()].to_string();
                        });
                    } else {
                        let _ = default_style.try_update(|st| {
                            let idx = STROKE_SWATCHES
                                .iter()
                                .position(|c| c.eq_ignore_ascii_case(&st.stroke_color))
                                .unwrap_or(0);
                            st.stroke_color =
                                STROKE_SWATCHES[(idx + 1) % STROKE_SWATCHES.len()].to_string();
                        });
                    }
                }
            }
        })
    };

    let delete_selected = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    page.elements.retain(|el| {
                        let keep = el.locked || !sel.contains(&el.id);
                        if !keep {
                            record_element_tombstone(&el.id, el.updated_at);
                        }
                        keep
                    });
                    page.updated_at = now_ms();
                    nb.updated_at = page.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let duplicate_selected = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut new_sel = HashSet::new();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let mut max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                    let mut clones = Vec::new();
                    let ts = now_ms();
                    for el in &page.elements {
                        if sel.contains(&el.id) {
                            max_z += 1;
                            let mut c = el.clone();
                            c.id = next_uid("el");
                            c.x += 20.0;
                            c.y += 20.0;
                            c.z_index = max_z;
                            c.locked = false;
                            c.updated_at = ts;
                            new_sel.insert(c.id.clone());
                            clones.push(c);
                        }
                    }
                    page.elements.extend(clones);
                    page.updated_at = ts;
                    nb.updated_at = ts;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = selected_ids.try_set(new_sel);
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let toggle_group = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.len() < 2 {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let all_grouped = p
                        .elements
                        .iter()
                        .filter(|e| sel.contains(&e.id))
                        .all(|e| !e.group_ids.is_empty());
                    if all_grouped {
                        for el in &mut p.elements {
                            if sel.contains(&el.id) {
                                el.group_ids.pop();
                            }
                        }
                    } else {
                        let gid = next_uid("grp");
                        for el in &mut p.elements {
                            if sel.contains(&el.id) {
                                el.group_ids.push(gid.clone());
                            }
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let toggle_lock = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let any_unlocked = p
                        .elements
                        .iter()
                        .filter(|e| sel.contains(&e.id))
                        .any(|e| !e.locked);
                    for el in &mut p.elements {
                        if sel.contains(&el.id) {
                            el.locked = any_unlocked;
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let align_selected = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move |mode: &'static str| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.len() < 2 {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let Some((bx1, by1, bx2, by2)) = selection_bounds(&p.elements, &sel) else {
                        return;
                    };
                    let b_cx = (bx1 + bx2) * 0.5;
                    let b_cy = (by1 + by2) * 0.5;
                    let ts = now_ms();
                    for el in &mut p.elements {
                        if sel.contains(&el.id) && !el.locked {
                            let (x1, y1, x2, y2) = el.bounds();
                            let dx = match mode {
                                "left" => bx1 - x1,
                                "center-x" => b_cx - (x1 + x2) * 0.5,
                                "right" => bx2 - x2,
                                _ => 0.0,
                            };
                            let dy = match mode {
                                "top" => by1 - y1,
                                "middle-y" => b_cy - (y1 + y2) * 0.5,
                                "bottom" => by2 - y2,
                                _ => 0.0,
                            };
                            el.x += dx;
                            el.y += dy;
                            el.updated_at = ts;
                        }
                    }
                    p.updated_at = ts;
                    nb.updated_at = ts;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let commit_text_edit = {
        let persist = persist_notebook.clone();
        move || {
            let Some(ed) = editing_text.try_get_untracked().flatten() else {
                return;
            };
            let trimmed = ed.text.trim_end().to_string();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    if let Some(el) =
                        page.elements.iter_mut().find(|e| e.id == ed.element_id)
                    {
                        match &mut el.kind {
                            ElementKind::Text { text, .. } => {
                                if trimmed.is_empty() {
                                    page.elements.retain(|e| e.id != ed.element_id);
                                } else {
                                    *text = trimmed;
                                    sync_text_element_bounds(el);
                                    el.updated_at = now_ms();
                                }
                            }
                            ElementKind::StickyNote { text, .. } => {
                                *text = trimmed;
                                el.updated_at = now_ms();
                            }
                            ElementKind::Frame { label, .. } => {
                                *label = if trimmed.is_empty() {
                                    "Frame".to_string()
                                } else {
                                    trimmed
                                };
                                el.updated_at = now_ms();
                            }
                            _ => {}
                        }
                    }
                    page.updated_at = now_ms();
                    nb.updated_at = page.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = editing_text.try_set(None);
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    // Window listeners: theme sync, resize redraw, full Excalidraw keyboard shortcuts
    {
        let redraw_res = schedule_redraw.clone();
        let rect_res = cached_canvas_rect.clone();
        let undo_kb = do_undo.clone();
        let redo_kb = do_redo.clone();
        let del_kb = delete_selected.clone();
        let dup_kb = duplicate_selected.clone();
        let grp_kb = toggle_group.clone();
        let lck_kb = toggle_lock.clone();
        let push_kb = push_history;
        let persist_kb = persist_notebook.clone();

        if let Some(win) = web_sys::window() {
            let on_theme = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                let _ = is_dark.try_set(resolve_theme(get_stored_theme()) == "dark");
            });
            let _ = win.add_event_listener_with_callback(
                THEME_EVENT,
                on_theme.as_ref().unchecked_ref(),
            );

            let on_resize = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                *rect_res.borrow_mut() = None;
                redraw_res();
            });
            let _ = win.add_event_listener_with_callback(
                "resize",
                on_resize.as_ref().unchecked_ref(),
            );
            let rect_vis = cached_canvas_rect.clone();
            let redraw_vis = schedule_redraw.clone();
            let on_vis_redraw = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                if !is_document_hidden() {
                    *rect_vis.borrow_mut() = None;
                    redraw_vis();
                }
            });
            let doc_vis = win.document();
            if let Some(ref doc) = doc_vis {
                let _ = doc.add_event_listener_with_callback(
                    "visibilitychange",
                    on_vis_redraw.as_ref().unchecked_ref(),
                );
            }

            let stylus_act_kb = Arc::clone(&dispatch_stylus_action);
            let on_keydown = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if view_mode.try_get_untracked() != Some(WhiteboardViewMode::Editor)
                        || is_input_focused()
                        || pen_settings_open.try_get_untracked().unwrap_or(false)
                    {
                        return;
                    }
                    let key = ev.key();
                    let code = ev.code();
                    if let Some(st) = stylus_settings.try_get_untracked() {
                        if let Some(action) = st.resolve_key_action(&key, &code) {
                            ev.prevent_default();
                            if !ev.repeat() {
                                stylus_act_kb(action, true);
                            }
                            return;
                        }
                    }
                    let lower = key.to_ascii_lowercase();
                    let ctrl = ev.ctrl_key() || ev.meta_key();
                    let shift = ev.shift_key();
                    let alt = ev.alt_key();

                    if key == " " {
                        ev.prevent_default();
                        let _ = space_down.try_set(true);
                        return;
                    }
                if key == "Enter" && cropping_image_id.try_get_untracked().flatten().is_some() {
                    let _ = cropping_image_id.try_set(None);
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    return;
                }
                if key == "Escape" {
                    if cropping_image_id.try_get_untracked().flatten().is_some() {
                        let _ = cropping_image_id.try_set(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                        return;
                    }
                    let _ = selected_ids.try_set(HashSet::new());
                        let _ = active_tool.try_set(WhiteboardTool::Select);
                        let _ = show_menu.try_set(false);
                        let _ = show_more_tools.try_set(false);
                        let _ = show_zoom_menu.try_set(false);
                        let _ = context_menu.try_set(None);
                        let _ = open_color_popover.try_set(None);
                        return;
                    }

                    // Alt+Z: Zen mode, Alt+R: View mode (Excalidraw shortcuts)
                    if alt && !ctrl {
                        match lower.as_str() {
                            "z" => {
                                ev.prevent_default();
                                let mut out = None;
                                let _ = notebook.try_update(|nb| {
                                    nb.zen_mode = !nb.zen_mode;
                                    out = Some(nb.clone());
                                });
                                if let Some(nb) = out {
                                    persist_kb(&nb);
                                }
                                return;
                            }
                            "r" => {
                                ev.prevent_default();
                                let mut out = None;
                                let _ = notebook.try_update(|nb| {
                                    nb.view_mode = !nb.view_mode;
                                    out = Some(nb.clone());
                                });
                                if let Some(nb) = out {
                                    persist_kb(&nb);
                                }
                                return;
                            }
                            "s" => {
                                ev.prevent_default();
                                let mut next_val = false;
                                let _ = snap_to_objects.try_update(|v| {
                                    *v = !*v;
                                    next_val = *v;
                                });
                                let _ = ctx_toast.try_set(Some(if next_val {
                                    "Snap to objects enabled".to_string()
                                } else {
                                    "Snap to objects disabled".to_string()
                                }));
                                return;
                            }
                            "/" => {
                                ev.prevent_default();
                                let _ = props_panel_pinned.try_update(|v| *v = !*v);
                                return;
                            }
                            "c" if shift => {
                                ev.prevent_default();
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if let Some(nb) = notebook.try_get_untracked() {
                                    if let Some(page) = nb.active_page() {
                                        let has_sel = !sel.is_empty();
                                        let msg = if has_sel {
                                            "Copied selection as PNG"
                                        } else {
                                            "Copied canvas as PNG"
                                        };
                                        match export_selection_png_data_url(
                                            page,
                                            has_sel.then_some(&sel),
                                            is_dark.try_get_untracked().unwrap_or(false),
                                        ) {
                                            Ok(url) => copy_png_data_url_to_clipboard(&url, ctx_toast, msg),
                                            Err(e) => {
                                                let _ = ctx_toast.try_set(Some(e));
                                            }
                                        }
                                    }
                                }
                                return;
                            }
                            _ => {}
                        }
                    }

                    if ctrl {
                        match lower.as_str() {
                            "b" | "\\" => {
                                ev.prevent_default();
                                let _ = sidebar_open.try_update(|v| *v = !*v);
                            }
                            "'" => {
                                ev.prevent_default();
                                let mut out = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        p.grid_enabled = !p.grid_enabled;
                                        out = Some(nb.clone());
                                    }
                                });
                                if let Some(nb) = out {
                                    persist_kb(&nb);
                                }
                            }
                            "g" => {
                                ev.prevent_default();
                                grp_kb();
                            }
                            "l" if shift => {
                                ev.prevent_default();
                                lck_kb();
                            }
                            "z" if shift => {
                                ev.prevent_default();
                                redo_kb();
                            }
                            "z" => {
                                ev.prevent_default();
                                undo_kb();
                            }
                            "y" => {
                                ev.prevent_default();
                                redo_kb();
                            }
                            "d" => {
                                ev.prevent_default();
                                dup_kb();
                            }
                            "c" if alt => {
                                ev.prevent_default();
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if let Some(nb) = notebook.try_get_untracked() {
                                    if let Some(page) = nb.active_page() {
                                        if let Some(first) =
                                            page.elements.iter().find(|e| sel.contains(&e.id))
                                        {
                                            let _ = copied_style.try_set(Some(first.style.clone()));
                                            let _ = ctx_toast
                                                .try_set(Some("Copied styles".to_string()));
                                        }
                                    }
                                }
                            }
                            "v" if alt => {
                                ev.prevent_default();
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if let Some(st) = copied_style.try_get_untracked().flatten() {
                                    if !sel.is_empty() {
                                        push_kb();
                                        let mut updated_nb = None;
                                        let _ = notebook.try_update(|nb| {
                                            if let Some(page) = nb.active_page_mut() {
                                                let ts = now_ms();
                                                for el in &mut page.elements {
                                                    if sel.contains(&el.id) && !el.locked {
                                                        el.style = st.clone();
                                                        el.updated_at = ts;
                                                    }
                                                }
                                                page.updated_at = ts;
                                                nb.updated_at = ts;
                                                updated_nb = Some(nb.clone());
                                            }
                                        });
                                        if let Some(nb) = updated_nb {
                                            persist_kb(&nb);
                                        }
                                        let _ =
                                            ctx_toast.try_set(Some("Pasted styles".to_string()));
                                    }
                                }
                            }
                            "x" => {
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if !sel.is_empty() {
                                    ev.prevent_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(page) = nb.active_page() {
                                            let copied: Vec<WhiteboardElement> = page
                                                .elements
                                                .iter()
                                                .filter(|e| sel.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            let _ = clipboard.try_set(copied);
                                        }
                                    }
                                    del_kb();
                                }
                            }
                            "c" => {
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if !sel.is_empty() {
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(page) = nb.active_page() {
                                            let copied: Vec<WhiteboardElement> = page
                                                .elements
                                                .iter()
                                                .filter(|e| sel.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            let _ = clipboard.try_set(copied);
                                        }
                                    }
                                }
                            }
                            "v" => {
                                let items = clipboard.try_get_untracked().unwrap_or_default();
                                if !items.is_empty() {
                                    ev.prevent_default();
                                    push_kb();
                                    let mut new_sel = HashSet::new();
                                    let mut updated_nb = None;
                                    let _ = notebook.try_update(|nb| {
                                        if let Some(page) = nb.active_page_mut() {
                                            let mut max_z = page
                                                .elements
                                                .iter()
                                                .map(|e| e.z_index)
                                                .max()
                                                .unwrap_or(0);
                                            let ts = now_ms();
                                            for mut item in items {
                                                max_z += 1;
                                                item.id = next_uid("el");
                                                item.x += 24.0;
                                                item.y += 24.0;
                                                item.z_index = max_z;
                                                item.locked = false;
                                                item.updated_at = ts;
                                                new_sel.insert(item.id.clone());
                                                page.elements.push(item);
                                            }
                                            page.updated_at = ts;
                                            nb.updated_at = ts;
                                            updated_nb = Some(nb.clone());
                                        }
                                    });
                                    let _ = selected_ids.try_set(new_sel);
                                    if let Some(nb) = updated_nb {
                                        persist_kb(&nb);
                                    }
                                }
                            }
                            "a" => {
                                ev.prevent_default();
                                if let Some(nb) = notebook.try_get_untracked() {
                                    if let Some(page) = nb.active_page() {
                                        let all: HashSet<String> =
                                            page.elements.iter().map(|e| e.id.clone()).collect();
                                        let _ = selected_ids.try_set(all);
                                    }
                                }
                            }
                            "0" => {
                                ev.prevent_default();
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let _ = notebook.try_update(|nb| {
                                    if let Some(page) = nb.active_page_mut() {
                                        page.camera = reset_camera_to_last_stroke(page, vw, vh);
                                    }
                                });
                            }
                            _ => {}
                        }
                        return;
                    }

                    // Excalidraw single-key tool & action shortcuts
                    match lower.as_str() {
                        "q" => {
                            let _ = tool_locked.try_update(|v| *v = !*v);
                        }
                        "h" => {
                            switch_tool(WhiteboardTool::Hand);
                        }
                        "v" | "1" => {
                            stylus_temp_prev_tool.set_value(None);
                            let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Select);
                            let next = if cur == WhiteboardTool::Select {
                                WhiteboardTool::Lasso
                            } else {
                                WhiteboardTool::Select
                            };
                            let _ = last_tool.try_set(cur);
                            let _ = active_tool.try_set(next);
                        }
                        "r" | "2" => {
                            switch_tool(WhiteboardTool::Rectangle);
                        }
                        "d" | "3" => {
                            switch_tool(WhiteboardTool::Diamond);
                        }
                        "o" | "4" => {
                            switch_tool(WhiteboardTool::Ellipse);
                        }
                        "a" | "5" => {
                            switch_tool(WhiteboardTool::Arrow);
                        }
                        "l" | "6" => {
                            switch_tool(WhiteboardTool::Line);
                        }
                        "p" | "7" => {
                            let target = last_ink_tool
                                .try_get_untracked()
                                .unwrap_or(WhiteboardTool::Pencil);
                            let cur = active_tool
                                .try_get_untracked()
                                .unwrap_or(WhiteboardTool::Select);
                            if matches!(cur, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
                                let next = if cur == WhiteboardTool::Pencil {
                                    WhiteboardTool::Highlighter
                                } else {
                                    WhiteboardTool::Pencil
                                };
                                switch_tool(next);
                            } else {
                                switch_tool(target);
                            }
                        }
                        "m" => {
                            switch_tool(WhiteboardTool::Highlighter);
                        }
                        "t" | "8" => {
                            switch_tool(WhiteboardTool::Text);
                        }
                        "9" => {
                            if let Some(inp) = image_input_ref.get_untracked() {
                                inp.click();
                            }
                        }
                        "e" | "0" => {
                            switch_tool(WhiteboardTool::Eraser);
                        }
                        "f" => {
                            switch_tool(WhiteboardTool::Frame);
                        }
                        "n" => {
                            switch_tool(WhiteboardTool::StickyNote);
                        }
                        "k" => {
                            switch_tool(WhiteboardTool::Laser);
                        }
                        "s" => {
                            switch_tool(WhiteboardTool::Lasso);
                        }
                        "b" => {
                            switch_tool(WhiteboardTool::BucketFill);
                        }
                        "backspace" | "delete" => {
                            ev.prevent_default();
                            del_kb();
                        }
                        "arrowup" | "arrowdown" | "arrowleft" | "arrowright" => {
                            let sel = selected_ids.try_get_untracked().unwrap_or_default();
                            if !sel.is_empty() {
                                ev.prevent_default();
                                let step = if shift { 10.0 } else { 1.0 };
                                let (dx, dy) = match lower.as_str() {
                                    "arrowup" => (0.0, -step),
                                    "arrowdown" => (0.0, step),
                                    "arrowleft" => (-step, 0.0),
                                    _ => (step, 0.0),
                                };
                                push_kb();
                                let mut updated_nb = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(page) = nb.active_page_mut() {
                                        let ts = now_ms();
                                        for el in &mut page.elements {
                                            if sel.contains(&el.id) && !el.locked {
                                                el.x += dx;
                                                el.y += dy;
                                                el.updated_at = ts;
                                            }
                                        }
                                        page.updated_at = ts;
                                        nb.updated_at = ts;
                                        updated_nb = Some(nb.clone());
                                    }
                                });
                                if let Some(nb) = updated_nb {
                                    persist_kb(&nb);
                                }
                            } else if matches!(lower.as_str(), "arrowup" | "arrowdown") {
                                let step_y = if lower == "arrowdown" { -80.0 } else { 80.0 };
                                let mut scrolled = false;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(page) = nb.active_page_mut() {
                                        if page.is_notebook_mode() {
                                            let total_h = page.notebook_total_height() * page.camera.zoom;
                                            let min_y = -(total_h - 240.0).max(0.0);
                                            page.camera.y = (page.camera.y + step_y).clamp(min_y, 64.0);
                                            scrolled = true;
                                        }
                                    }
                                });
                                if scrolled {
                                    ev.prevent_default();
                                }
                            }
                        }
                        "pagedown" | "pageup" => {
                            let step_y = if lower == "pagedown" { -480.0 } else { 480.0 };
                            let mut scrolled = false;
                            let _ = notebook.try_update(|nb| {
                                if let Some(page) = nb.active_page_mut() {
                                    if page.is_notebook_mode() {
                                        let total_h = page.notebook_total_height() * page.camera.zoom;
                                        let min_y = -(total_h - 240.0).max(0.0);
                                        page.camera.y = (page.camera.y + step_y).clamp(min_y, 64.0);
                                        scrolled = true;
                                    }
                                }
                            });
                            if scrolled {
                                ev.prevent_default();
                            }
                        }
                        _ => {}
                    }
                },
            );
            let _ = win.add_event_listener_with_callback(
                "keydown",
                on_keydown.as_ref().unchecked_ref(),
            );

            let stylus_act_ku = Arc::clone(&dispatch_stylus_action);
            let on_keyup = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if ev.key() == " " {
                        let _ = space_down.try_set(false);
                    }
                    if let Some(st) = stylus_settings.try_get_untracked() {
                        if st.resolve_key_action(&ev.key(), &ev.code())
                            == Some(StylusButtonAction::HoldToErase)
                        {
                            stylus_act_ku(StylusButtonAction::HoldToErase, false);
                        }
                    }
                },
            );
            let _ = win.add_event_listener_with_callback(
                "keyup",
                on_keyup.as_ref().unchecked_ref(),
            );

            let import_paste = import_file.clone();
            let on_paste = Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
                if is_input_focused() || editing_text.try_get_untracked().flatten().is_some() {
                    return;
                }
                let Ok(cd_val) = js_sys::Reflect::get(ev.as_ref(), &JsValue::from_str("clipboardData"))
                else {
                    return;
                };
                let Ok(dt) = cd_val.dyn_into::<web_sys::DataTransfer>() else {
                    return;
                };
                if let Some(files) = dt.files() {
                    let len = files.length();
                    if len > 0 {
                        ev.prevent_default();
                        let base_pos = if len > 1 {
                            notebook.try_get_untracked().and_then(|nb| {
                                nb.active_page()
                                    .map(|p| screen_to_world(&p.camera, 280.0, 180.0))
                            })
                        } else {
                            None
                        };
                        for i in 0..len {
                            if let Some(f) = files.get(i) {
                                let pos = base_pos.map(|(x, y)| {
                                    (x + (i as f64) * 32.0, y + (i as f64) * 32.0)
                                });
                                import_paste(f, pos);
                            }
                        }
                    }
                }
            });
            let _ = win.add_event_listener_with_callback(
                "paste",
                on_paste.as_ref().unchecked_ref(),
            );

            let listeners = StoredValue::new_local((
                on_theme,
                on_resize,
                on_keydown,
                on_keyup,
                on_paste,
                on_vis_redraw,
                doc_vis,
            ));
            on_cleanup(move || {
                if let Some(w) = web_sys::window() {
                    listeners.with_value(
                        |(on_theme, on_resize, on_keydown, on_keyup, on_paste, on_vis_redraw, doc_vis)| {
                            let _ = w.remove_event_listener_with_callback(
                                THEME_EVENT,
                                on_theme.as_ref().unchecked_ref(),
                            );
                            let _ = w.remove_event_listener_with_callback(
                                "resize",
                                on_resize.as_ref().unchecked_ref(),
                            );
                            let _ = w.remove_event_listener_with_callback(
                                "keydown",
                                on_keydown.as_ref().unchecked_ref(),
                            );
                            let _ = w.remove_event_listener_with_callback(
                                "keyup",
                                on_keyup.as_ref().unchecked_ref(),
                            );
                            let _ = w.remove_event_listener_with_callback(
                                "paste",
                                on_paste.as_ref().unchecked_ref(),
                            );
                            if let Some(ref doc) = doc_vis {
                                let _ = doc.remove_event_listener_with_callback(
                                    "visibilitychange",
                                    on_vis_redraw.as_ref().unchecked_ref(),
                                );
                            }
                        },
                    );
                }
            });
        }
    }

    let update_selected_elements = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move |mutator: Rc<dyn Fn(&mut WhiteboardElement)>| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let ts = now_ms();
                    for el in &mut page.elements {
                        if sel.contains(&el.id) && !el.locked {
                            mutator(el);
                            el.updated_at = ts;
                        }
                    }
                    page.updated_at = ts;
                    nb.updated_at = ts;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let slider_drag_pushed: Rc<std::cell::Cell<bool>> = Rc::new(std::cell::Cell::new(false));
    let inspector_preview_tick = RwSignal::new(0u32);
    let preview_selected_elements = {
        let push = push_history;
        let pushed_flag = slider_drag_pushed.clone();
        let redraw = schedule_redraw.clone();
        move |mutator: Rc<dyn Fn(&mut WhiteboardElement)>| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                redraw();
                return;
            }
            if !pushed_flag.get() {
                push();
                pushed_flag.set(true);
            }
            notebook.update_untracked(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let ts = now_ms();
                    for el in &mut page.elements {
                        if sel.contains(&el.id) && !el.locked {
                            mutator(el);
                            el.updated_at = ts;
                        }
                    }
                    page.updated_at = ts;
                    nb.updated_at = ts;
                }
            });
            let _ = inspector_preview_tick.try_update(|t| *t = t.wrapping_add(1));
            redraw();
        }
    };
    let preview_selected_elements_sv = StoredValue::new_local(preview_selected_elements);
    let preview_selected_elements = move |mutator: Rc<dyn Fn(&mut WhiteboardElement)>| {
        preview_selected_elements_sv.with_value(|f| f(mutator));
    };
    let commit_slider_drag = {
        let pushed_flag = slider_drag_pushed.clone();
        let persist = persist_notebook.clone();
        move || {
            let was_pushed = pushed_flag.replace(false);
            if was_pushed {
                let mut updated_nb = None;
                let _ = notebook.try_update(|nb| {
                    updated_nb = Some(nb.clone());
                });
                if let Some(nb) = updated_nb {
                    persist(&nb);
                }
            }
        }
    };
    let commit_slider_drag_sv = StoredValue::new_local(commit_slider_drag);
    let commit_slider_drag = move || {
        commit_slider_drag_sv.with_value(|f| f());
    };

    // Canvas pointer down (mouse, stylus, multi-touch pinch/pan, palm rejection)
    let on_pointer_down = {
        let drag_rc = drag_state.clone();
        let active_fh_rc = active_freehand.clone();
        let tracker_rc = touch_tracker.clone();
        let laser_rc = laser_trail.clone();
        let laser_sid_rc = laser_stroke_id.clone();
        let eraser_rc = eraser_trail.clone();
        let eraser_sid_rc = eraser_stroke_id.clone();
        let last_erase_rc = last_erase_world.clone();
        let hover_rc = hover_cursor.clone();
        let rect_rc = cached_canvas_rect.clone();
        let suppress_ctx_rc = suppress_next_context_menu.clone();
        let redraw = schedule_redraw.clone();
        let draw_active_now = draw_active_stroke_now.clone();
        let draw_eraser_now = draw_eraser_overlay_now.clone();
        let draw_laser_now = schedule_laser_overlay_draw.clone();
        let persist = persist_notebook.clone();
        let push = push_history;
        let commit_txt = commit_text_edit.clone();
        let req_pdf_render = request_pdf_page_render.clone();
        let stylus_act_down = Arc::clone(&dispatch_stylus_action);
        let pending_cam_down = pending_camera.clone();
        move |ev: web_sys::PointerEvent| {
            let ev_pid = ev.pointer_id();
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((rect_left, rect_top, _, _)) = measure_canvas_rect(&canvas, &rect_rc) else {
                return;
            };
            let (ev_cx, ev_cy) = pointer_client_xy(&ev);
            let sx = ev_cx - rect_left;
            let sy = ev_cy - rect_top;
            let ptype = ev.pointer_type();
            let ts = now_ms();
            let cur_page_id = notebook
                .try_with_untracked(|nb| nb.active_page().map(|p| p.id.clone()))
                .flatten();

            let is_stylus = tracker_rc.borrow_mut().classify_stylus(&ev, &ptype);
            let eff_ptype: String = if is_stylus {
                "pen".to_string()
            } else {
                ptype.clone()
            };

            // Central pointer admission BEFORE capturing or mutating UI/gesture state.
            if eff_ptype == "touch" {
                let pen_active_now = active_fh_rc
                    .borrow()
                    .as_ref()
                    .is_some_and(|a| a.is_pen)
                    || tracker_rc
                        .borrow()
                        .pointers
                        .values()
                        .any(|(_, _, t)| t == "pen");
                let pen_mode_now = pen_mode.try_get_untracked().unwrap_or(false)
                    || tracker_rc.borrow().stylus_detected;
                let in_post_pen_guard =
                    ts.saturating_sub(tracker_rc.borrow().last_pen_ms) < POST_PEN_TOUCH_GUARD_MS;
                let is_palm_contact = is_palm_touch_event(&ev);
                if pen_active_now || in_post_pen_guard || (pen_mode_now && is_palm_contact) {
                    let mut tr = tracker_rc.borrow_mut();
                    tr.rejected_pointer_ids.insert(ev_pid);
                    tr.last_down_kind = 4;
                    return;
                }
            }
            tracker_rc.borrow_mut().last_down_kind = if is_stylus {
                3
            } else if eff_ptype == "touch" {
                2
            } else {
                1
            };

            // Record stylus detection, pen mode, and provisional touch takeover BEFORE
            // any barrel-button early return so pen presence always protects against palms.
            let mut stylus_barrel_hold_erase = false;
            if is_stylus {
                {
                    let mut tr = tracker_rc.borrow_mut();
                    tr.last_pen_ms = ts;
                    if let TwoFingerState::CommittedNav { gesture_id } = tr.two_finger {
                        discard_pending_camera_if(&pending_cam_down, |u| {
                            u.owner == CameraUpdateOwner::TouchGesture(gesture_id)
                        });
                    }
                    if !matches!(tr.two_finger, TwoFingerState::Idle) {
                        tr.two_finger = if tr.has_active_touch() {
                            TwoFingerState::Draining
                        } else {
                            TwoFingerState::Idle
                        };
                    }
                    if !pen_mode.try_get_untracked().unwrap_or(false) {
                        let _ = pen_mode.try_set(true);
                    }
                    if !pressure_manual_uniform.get_value()
                        && !pressure_enabled.try_get_untracked().unwrap_or(false)
                    {
                        let _ = pressure_enabled.try_set(true);
                    }
                    // If a resting palm/touch landed <350ms before the stylus tip and started a
                    // provisional touch pan/pinch/stroke, cancel and revert only that provisional work.
                    let had_recent_touch = tr.has_active_touch()
                        && ts.saturating_sub(tr.touch_start_ms) < 350;
                    if had_recent_touch {
                        let prev = drag_rc.borrow().clone();
                        match prev {
                            DragAction::Pan {
                                pointer_id,
                                orig_cx,
                                orig_cy,
                                is_touch: true,
                                started_at,
                                ..
                            } if ts.saturating_sub(started_at) < 350 => {
                                discard_pending_camera_if(&pending_cam_down, |u| {
                                    u.owner == CameraUpdateOwner::PointerPan(pointer_id)
                                });
                                let _ = is_panning_ui.try_set(false);
                                pan_cache_origin.set_value(None);
                                notebook.update_untracked(|nb_m| {
                                    if let Some(p) = nb_m.active_page_mut() {
                                        p.camera.x = orig_cx;
                                        p.camera.y = orig_cy;
                                    }
                                });
                                *drag_rc.borrow_mut() = DragAction::None;
                                redraw();
                            }
                            DragAction::Pinch {
                                gesture_id,
                                orig_cx,
                                orig_cy,
                                orig_zoom,
                                started_at,
                                ..
                            } if ts.saturating_sub(started_at) < 350 => {
                                discard_pending_camera_if(&pending_cam_down, |u| {
                                    u.owner == CameraUpdateOwner::TouchGesture(gesture_id)
                                });
                                pan_cache_origin.set_value(None);
                                notebook.update_untracked(|nb_m| {
                                    if let Some(p) = nb_m.active_page_mut() {
                                        p.camera.x = orig_cx;
                                        p.camera.y = orig_cy;
                                        p.camera.zoom = orig_zoom;
                                    }
                                });
                                *drag_rc.borrow_mut() = DragAction::None;
                                redraw();
                            }
                            DragAction::Freehand { started_at }
                                if ts.saturating_sub(started_at) < 350
                                    && active_fh_rc.borrow().as_ref().is_some_and(|a| !a.is_pen) =>
                            {
                                *active_fh_rc.borrow_mut() = None;
                                is_drawing_freehand.set_value(false);
                                if let Some(h) = hold_shape_timer.get_value() {
                                    if let Some(win) = web_sys::window() {
                                        win.clear_timeout_with_handle(h);
                                    }
                                    hold_shape_timer.set_value(None);
                                }
                                if let Some(ov) = overlay_canvas_ref.get_untracked() {
                                    clear_overlay_canvas(&ov);
                                }
                                *drag_rc.borrow_mut() = DragAction::None;
                            }
                            DragAction::Create { element_id, started_at, .. }
                                if ts.saturating_sub(started_at) < 350 =>
                            {
                                let _ = notebook.try_update(|nb_m| {
                                    if let Some(p) = nb_m.active_page_mut() {
                                        p.elements.retain(|e| e.id != element_id);
                                    }
                                });
                                *drag_rc.borrow_mut() = DragAction::None;
                                redraw();
                            }
                            _ => {}
                        }
                    }
                }
                let mask = ev.buttons();
                let prev_mask = stylus_prev_buttons_mask.get_value();
                stylus_prev_buttons_mask.set_value(mask);
                TabletTelemetry::record_pen_pointer(
                    tablet_telemetry,
                    &ev,
                    ts,
                    pen_settings_open.try_get_untracked().unwrap_or(false),
                );
                let btn = ev.button();
                let newly_pressed = (mask & 62) & !(prev_mask & 62);
                if !pen_settings_open.try_get_untracked().unwrap_or(false) {
                    if let Some(st) = stylus_settings.try_get_untracked() {
                        if let Some(mapped) = st.resolve_pointer_button_action(btn, mask) {
                            *suppress_ctx_rc.borrow_mut() = true;
                            if mapped == StylusButtonAction::HoldToErase {
                                if stylus_temp_prev_tool.get_value().is_none() {
                                    stylus_act_down(mapped, true);
                                }
                                stylus_barrel_hold_erase = true;
                            } else if newly_pressed != 0 || btn > 0 {
                                stylus_act_down(mapped, true);
                                return;
                            }
                        }
                    }
                }
            }

            flush_pending_camera(&pending_cam_down, notebook, live_zoom_pct);
            if ev.button() == 2 {
                *suppress_ctx_rc.borrow_mut() = false;
            } else {
                let _ = context_menu.try_set(None);
                let _ = ctx_toast.try_set(None);
            }
            let _ = show_menu.try_set(false);
            let _ = show_more_tools.try_set(false);
            let _ = show_zoom_menu.try_set(false);
            let _ = open_color_popover.try_set(None);
            if editing_text.try_get_untracked().flatten().is_some() {
                commit_txt();
            }
            let _ = canvas.set_pointer_capture(ev_pid);
            cancel_cursor_idle_hide();
            if eff_ptype != "touch" {
                *hover_rc.borrow_mut() = Some((sx, sy, is_stylus));
            }

            {
                let mut tr = tracker_rc.borrow_mut();
                let had_touch = tr.has_active_touch();
                if eff_ptype == "touch" && !had_touch {
                    tr.touch_start_ms = ts;
                    tr.touch_start_pos = (sx, sy);
                    tr.touch_moved = false;
                    tr.first_touch_ms = ts;
                    tr.first_touch_page_id = cur_page_id.clone();
                    tr.two_finger = TwoFingerState::Idle;
                }
                tr.pointers.insert(ev_pid, (sx, sy, eff_ptype.clone()));

                if eff_ptype == "touch" && matches!(tr.two_finger, TwoFingerState::Draining) {
                    return;
                }

                // Two-finger gesture arbitration: separate PendingPair (tap-to-undo)
                // from CommittedNav (pinch/two-finger pan) so tap jitter never moves the camera.
                let has_pen_pointer = tr.pointers.values().any(|(_, _, t)| t == "pen");
                let touch_entries: Vec<(i32, f64, f64)> = tr
                    .pointers
                    .iter()
                    .filter(|(_, (_, _, t))| t == "touch")
                    .map(|(&pid, &(x, y, _))| (pid, x, y))
                    .collect();
                if touch_entries.len() >= 3 && !has_pen_pointer {
                    if let TwoFingerState::CommittedNav { gesture_id } = tr.two_finger {
                        discard_pending_camera_if(&pending_cam_down, |u| {
                            u.owner == CameraUpdateOwner::TouchGesture(gesture_id)
                        });
                    }
                    tr.two_finger = TwoFingerState::Draining;
                    if matches!(&*drag_rc.borrow(), DragAction::Pinch { .. }) {
                        *drag_rc.borrow_mut() = DragAction::None;
                    }
                    return;
                }
                if touch_entries.len() == 2 && !has_pen_pointer {
                    let landed_together =
                        ts.saturating_sub(tr.first_touch_ms) <= TWO_FINGER_PAIR_WINDOW_MS;
                    let prev_action = drag_rc.borrow().clone();
                    let was_pan_moved = matches!(
                        prev_action,
                        DragAction::Pan { moved: true, .. } | DragAction::Pinch { .. }
                    );
                    let has_drawn_pts = active_fh_rc.borrow().as_ref().is_some_and(|a| {
                        matches!(&a.element.kind, ElementKind::Freehand { points, .. } if points.len() >= 4)
                    });
                    let was_real_stroke = match prev_action {
                        DragAction::Freehand { started_at } => {
                            ts.saturating_sub(started_at) >= 220 || has_drawn_pts
                        }
                        DragAction::Create { started_at, .. } => {
                            ts.saturating_sub(started_at) >= 220
                        }
                        DragAction::Move { .. }
                        | DragAction::Resize { .. }
                        | DragAction::Rotate { .. }
                        | DragAction::EditLinearPoint { .. }
                        | DragAction::Erase { .. } => true,
                        _ => false,
                    };
                    // Cancel provisional <220ms 1-finger tap dot or unmoved 1-finger pan
                    // without polluting HistoryStack or shifting the camera.
                    if let DragAction::Pan {
                        pointer_id,
                        moved: false,
                        ..
                    } = prev_action
                    {
                        discard_pending_camera_if(&pending_cam_down, |u| {
                            u.owner == CameraUpdateOwner::PointerPan(pointer_id)
                        });
                        let _ = is_panning_ui.try_set(false);
                        pan_cache_origin.set_value(None);
                        *drag_rc.borrow_mut() = DragAction::None;
                    } else if let DragAction::Freehand { started_at } = prev_action {
                        is_drawing_freehand.set_value(false);
                        if let Some(h) = hold_shape_timer.get_value() {
                            if let Some(win) = web_sys::window() {
                                win.clear_timeout_with_handle(h);
                            }
                            hold_shape_timer.set_value(None);
                        }
                        if ts.saturating_sub(started_at) < 220 && !has_drawn_pts {
                            *active_fh_rc.borrow_mut() = None;
                            if let Some(ov) = overlay_canvas_ref.get_untracked() {
                                clear_overlay_canvas(&ov);
                            }
                        } else if let Some(active) = active_fh_rc.borrow_mut().take() {
                            push();
                            let mut el = active.element;
                            normalize_element_bounds(&mut el);
                            el.updated_at = ts;
                            renderer::preseed_freehand_outline_cache(&el);
                            let dpr = canvas_ref
                                .get_untracked()
                                .and_then(|c| measure_canvas_rect(&c, &rect_rc))
                                .map(|(_, _, cw, ch)| canvas_dpr_for_size(cw, ch))
                                .unwrap_or_else(|| canvas_dpr_for_size(1280.0, 800.0));
                            let dark = is_dark.try_get_untracked().unwrap_or(false);
                            notebook.update_untracked(|nb_m| {
                                if let Some(p) = nb_m.active_page_mut() {
                                    if let Some(main_canvas) = canvas_ref.get_untracked() {
                                        render_single_element_overlay(
                                            &main_canvas, p, &el, dpr, None, dark,
                                        );
                                        let cur_sig = (
                                            p.id.clone(),
                                            (p.camera.x * 100.0).round() as i64,
                                            (p.camera.y * 100.0).round() as i64,
                                            (p.camera.zoom * 1000.0).round() as i64,
                                            main_canvas.width(),
                                            main_canvas.height(),
                                            dark,
                                        );
                                        if scene_cache_sig.get_value().as_ref() == Some(&cur_sig) {
                                            pan_cache_canvas.with_value(|cache_opt| {
                                                if let Some(cache) = cache_opt.as_ref() {
                                                    render_single_element_overlay(
                                                        cache, p, &el, dpr, None, dark,
                                                    );
                                                }
                                            });
                                        } else {
                                            scene_cache_sig.set_value(None);
                                        }
                                    }
                                    p.elements.push(el);
                                    p.updated_at = ts;
                                    nb_m.updated_at = ts;
                                }
                            });
                            if let Some(ov) = overlay_canvas_ref.get_untracked() {
                                clear_overlay_canvas(&ov);
                            }
                            let _ = notebook.try_with_untracked(|nb_m| persist(nb_m));
                        }
                    } else if let DragAction::Create {
                        element_id,
                        started_at,
                        ..
                    } = prev_action
                    {
                        if ts.saturating_sub(started_at) < 180 {
                            let _ = notebook.try_update(|nb_m| {
                                if let Some(p) = nb_m.active_page_mut() {
                                    p.elements.retain(|e| e.id != element_id);
                                }
                            });
                        }
                    }

                    tr.next_gesture_id = tr.next_gesture_id.wrapping_add(1).max(1);
                    let gid = tr.next_gesture_id;
                    let tap_enabled = two_finger_tap_undo.try_get_untracked().unwrap_or(false);
                    let same_page = tr.first_touch_page_id.is_some()
                        && tr.first_touch_page_id == cur_page_id;
                    if tap_enabled
                        && landed_together
                        && !tr.touch_moved
                        && !was_pan_moved
                        && !was_real_stroke
                        && same_page
                    {
                        tr.two_finger = TwoFingerState::PendingPair {
                            gesture_id: gid,
                            page_id: cur_page_id.unwrap_or_default(),
                            start_ms: ts,
                            pts: [touch_entries[0], touch_entries[1]],
                            first_up_ms: 0,
                            undo_enabled: true,
                        };
                        let _ = is_panning_ui.try_set(false);
                        *drag_rc.borrow_mut() = DragAction::None;
                    } else {
                        tr.two_finger = TwoFingerState::CommittedNav { gesture_id: gid };
                        let dist = (touch_entries[1].1 - touch_entries[0].1)
                            .hypot(touch_entries[1].2 - touch_entries[0].2)
                            .max(10.0);
                        let mid_x = (touch_entries[0].1 + touch_entries[1].1) * 0.5;
                        let mid_y = (touch_entries[0].2 + touch_entries[1].2) * 0.5;
                        let _ = notebook.try_with_untracked(|nb| {
                            if let Some(page) = nb.active_page() {
                                *drag_rc.borrow_mut() = DragAction::Pinch {
                                    gesture_id: gid,
                                    start_dist: dist,
                                    start_mid_x: mid_x,
                                    start_mid_y: mid_y,
                                    orig_cx: page.camera.x,
                                    orig_cy: page.camera.y,
                                    orig_zoom: page.camera.zoom,
                                    started_at: ts,
                                };
                            }
                        });
                    }
                    return;
                }
            }

            let tool = active_tool.try_get_untracked().unwrap_or_default();
            let pen_active = pen_mode.try_get_untracked().unwrap_or(false);
            let is_space = space_down.try_get_untracked().unwrap_or(false);

            // O(1) zero-clone fast path for Pencil & Pan so pointerdown NEVER clones the
            // entire NotebookWorkspace (500+ strokes + multi-MB PDF images) on every stroke!
            if matches!(tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter)
                && ev.button() != 1
                && ev.button() != 2
                && !is_space
                && !(pen_active && eff_ptype == "touch")
            {
                let needs_page = notebook
                    .try_with_untracked(|nb| !nb.view_mode && nb.active_page().is_none())
                    .unwrap_or(false);
                if needs_page {
                    let _ = notebook.try_update(|nb_mut| {
                        nb_mut.ensure_active_page_mut(ts);
                    });
                }
                let start_info = notebook
                    .try_with_untracked(|nb| {
                        if nb.view_mode {
                            return None;
                        }
                        let page = nb.active_page()?;
                        let (rwx, rwy) = screen_to_world(&page.camera, sx, sy);
                        if page.is_notebook_mode() && page.notebook_sheet_index_at(rwx, rwy).is_none() {
                            return None;
                        }
                        let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                        Some((rwx, rwy, max_z))
                    })
                    .flatten();
                if let Some((raw_wx, raw_wy, max_z)) = start_info {
                    let id = next_uid("el");
                    let is_hl = tool == WhiteboardTool::Highlighter;
                    let mut style = if is_hl {
                        highlighter_style
                            .try_get_untracked()
                            .unwrap_or_else(default_highlighter_style)
                    } else {
                        default_style.try_get_untracked().unwrap_or_default()
                    };
                    let is_pen = is_stylus;
                    let use_pressure = !is_hl && pressure_enabled.try_get_untracked().unwrap_or(false);
                    style.simulate_pressure = use_pressure;
                    style.is_highlighter = is_hl;
                    let raw_p = ev.pressure() as f64;
                    let has_hw_pressure = is_pen
                        && raw_p.is_finite()
                        && raw_p > 0.01
                        && (raw_p - 0.5).abs() > 0.02;
                    let init_p = if use_pressure {
                        if has_hw_pressure {
                            resolve_brush_pressure_damped(raw_p, 0.0, 16.0, raw_p.clamp(0.06, 1.0), true)
                        } else {
                            0.65
                        }
                    } else {
                        0.5
                    };
                    if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                    let el = WhiteboardElement {
                        id,
                        x: raw_wx,
                        y: raw_wy,
                        width: 1.0,
                        height: 1.0,
                        angle: 0.0,
                        seed: ((ts & 0xFFFF_FFFF) as u32).wrapping_mul(2654435761).max(1),
                        style,
                        kind: ElementKind::Freehand {
                            points: vec![[0.0, 0.0]],
                            pressures: vec![init_p],
                        },
                        group_ids: Vec::new(),
                        locked: false,
                        z_index: max_z + 1,
                        updated_at: ts,
                    };
                    let start_ts = if ev.time_stamp().is_finite() {
                        ev.time_stamp()
                    } else {
                        ts as f64
                    };
                    *active_fh_rc.borrow_mut() = Some(ActiveFreehandStroke {
                        element: el,
                        pointer_id: ev.pointer_id(),
                        is_pen,
                        has_hw_pressure,
                        last_sample_ms: start_ts,
                        smooth_pressure: init_p,
                        glide_x: 0.0,
                        glide_y: 0.0,
                        min_x: 0.0,
                        min_y: 0.0,
                        max_x: 0.0,
                        max_y: 0.0,
                        predicted_pts: Vec::new(),
                        last_live_draw_ms: start_ts,
                        hold_converted: false,
                        hold_anchor_sx: sx,
                        hold_anchor_sy: sy,
                    });
                    *drag_rc.borrow_mut() = DragAction::Freehand { started_at: ts };
                    is_drawing_freehand.set_value(true);
                    draw_active_now();
                    return;
                }
            }

            let is_view_mode = notebook
                .try_with_untracked(|nb| nb.view_mode)
                .unwrap_or(false);
            let is_pan = is_view_mode
                || tool == WhiteboardTool::Hand
                || (pen_active && eff_ptype == "touch")
                || ev.button() == 1
                || (ev.button() == 2 && !stylus_barrel_hold_erase)
                || is_space;
            if is_pan {
                let pan_info = notebook
                    .try_with_untracked(|nb| {
                        let page = nb.active_page()?;
                        Some((page.id.clone(), page.camera.x, page.camera.y, page.camera.zoom))
                    })
                    .flatten();
                let Some((page_id, cam_x, cam_y, cam_zoom)) = pan_info else {
                    return;
                };
                let _ = is_panning_ui.try_set(true);
                if let Some(ov) = overlay_canvas_ref.get_untracked() {
                    clear_overlay_canvas(&ov);
                }
                if let Some(main_canvas) = canvas_ref.get_untracked() {
                    let dark = is_dark.try_get_untracked().unwrap_or(false);
                    let want_sig = (
                        page_id,
                        (cam_x * 100.0).round() as i64,
                        (cam_y * 100.0).round() as i64,
                        (cam_zoom * 1000.0).round() as i64,
                        main_canvas.width(),
                        main_canvas.height(),
                        dark,
                    );
                    if scene_cache_sig.get_value().as_ref() != Some(&want_sig) {
                        pan_cache_canvas.update_value(|cache| {
                            snapshot_canvas_to_cache(&main_canvas, cache);
                        });
                        scene_cache_sig.set_value(Some(want_sig));
                    }
                    pan_cache_origin.set_value(Some((cam_x, cam_y, cam_zoom)));
                }
                *drag_rc.borrow_mut() = DragAction::Pan {
                    pointer_id: ev_pid,
                    start_sx: sx,
                    start_sy: sy,
                    orig_cx: cam_x,
                    orig_cy: cam_y,
                    is_right_button: ev.button() == 2,
                    is_touch: eff_ptype == "touch",
                    started_at: ts,
                    moved: false,
                };
                return;
            }

            let Some(mut nb) = notebook.try_get_untracked() else {
                return;
            };
            if nb.active_page().is_none() {
                let creates_content = matches!(
                    tool,
                    WhiteboardTool::Rectangle
                        | WhiteboardTool::Diamond
                        | WhiteboardTool::Ellipse
                        | WhiteboardTool::Arrow
                        | WhiteboardTool::Line
                        | WhiteboardTool::Pencil
                        | WhiteboardTool::Highlighter
                        | WhiteboardTool::Text
                        | WhiteboardTool::Image
                        | WhiteboardTool::Frame
                        | WhiteboardTool::StickyNote
                );
                if !creates_content {
                    return;
                }
                let _ = notebook.try_update(|nb_mut| {
                    nb_mut.ensure_active_page_mut(ts);
                });
                let Some(fresh_nb) = notebook.try_get_untracked() else {
                    return;
                };
                nb = fresh_nb;
            }
            let Some(page) = nb.active_page() else {
                return;
            };
            let (raw_wx, raw_wy) = screen_to_world(&page.camera, sx, sy);
            let wx = snap_coord(raw_wx, page.snap_to_grid, page.grid_size);
            let wy = snap_coord(raw_wy, page.snap_to_grid, page.grid_size);

            if tool == WhiteboardTool::Laser {
                let sid = {
                    let mut s = laser_sid_rc.borrow_mut();
                    *s = s.wrapping_add(1);
                    *s
                };
                laser_rc.borrow_mut().push(TrailPoint {
                    x: raw_wx,
                    y: raw_wy,
                    t: ts as f64,
                    stroke_id: sid,
                });
                *drag_rc.borrow_mut() = DragAction::Laser;
                draw_laser_now();
                return;
            }

            if tool == WhiteboardTool::BucketFill {
                if let Some(hit) = hit_test_page(page, raw_wx, raw_wy) {
                    if !hit.locked {
                        let hid = hit.id.clone();
                        let style = default_style.try_get_untracked().unwrap_or_default();
                        let fill_c = if style.fill_color == "transparent" || style.fill_color.is_empty() {
                            style.stroke_color.clone()
                        } else {
                            style.fill_color.clone()
                        };
                        let fill_s = if style.fill_color == "transparent" {
                            FillStyle::Solid
                        } else {
                            style.fill_style
                        };
                        push();
                        let mut updated_nb = None;
                        let _ = notebook.try_update(|nb_mut| {
                            if let Some(p) = nb_mut.active_page_mut() {
                                if let Some(el) = p.elements.iter_mut().find(|e| e.id == hid) {
                                    el.style.fill_color = fill_c.clone();
                                    el.style.fill_style = fill_s;
                                    el.updated_at = ts;
                                }
                                p.updated_at = ts;
                                nb_mut.updated_at = ts;
                                updated_nb = Some(nb_mut.clone());
                            }
                        });
                        if let Some(saved) = updated_nb {
                            persist(&saved);
                        }
                    }
                }
                return;
            }

            if tool == WhiteboardTool::Eraser {
                let sid = {
                    let mut s = eraser_sid_rc.borrow_mut();
                    *s = s.wrapping_add(1);
                    *s
                };
                eraser_rc.borrow_mut().push(TrailPoint {
                    x: raw_wx,
                    y: raw_wy,
                    t: ts as f64,
                    stroke_id: sid,
                });
                *last_erase_rc.borrow_mut() = Some((raw_wx, raw_wy));
                let emode = eraser_mode.try_get_untracked().unwrap_or_default();
                let eradius = eraser_radius.try_get_untracked().unwrap_or(14.0);
                let mut pushed_history = false;
                let mut did_erase = false;
                let mut stroke_hit_id: Option<String> = None;
                let mut point_replacements: Vec<(usize, Vec<WhiteboardElement>)> = Vec::new();
                let _ = notebook.try_with_untracked(|nb_cur| {
                    if let Some(p) = nb_cur.active_page() {
                        match emode {
                            EraserMode::Stroke => {
                                stroke_hit_id = hit_test_erasable_page(p, raw_wx, raw_wy)
                                    .map(|e| e.id.clone());
                            }
                            EraserMode::Point => {
                                let r = eradius / p.camera.zoom.max(0.25);
                                for (idx, el) in p.elements.iter().enumerate() {
                                    if !el.locked && !is_eraser_protected(el) {
                                        if let Some(pieces) = erase_freehand_points(
                                            el,
                                            raw_wx,
                                            raw_wy,
                                            r,
                                            &mut || next_uid("fh"),
                                        ) {
                                            point_replacements.push((idx, pieces));
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                let will_hit = stroke_hit_id.is_some() || !point_replacements.is_empty();
                if will_hit {
                    push();
                    pushed_history = true;
                    notebook.update_untracked(|nb_mut| {
                        if let Some(p) = nb_mut.active_page_mut() {
                            match emode {
                                EraserMode::Stroke => {
                                    if let Some(hid) = stroke_hit_id.take() {
                                        p.elements.retain(|e| {
                                            if e.id == hid {
                                                record_element_tombstone(&e.id, e.updated_at);
                                                false
                                            } else {
                                                true
                                            }
                                        });
                                        did_erase = true;
                                    }
                                }
                                EraserMode::Point => {
                                    if !point_replacements.is_empty() {
                                        let mut next_els = Vec::with_capacity(
                                            p.elements.len() + point_replacements.len(),
                                        );
                                        let mut rep_iter =
                                            point_replacements.drain(..).peekable();
                                        for (idx, el) in p.elements.drain(..).enumerate() {
                                            if rep_iter.peek().is_some_and(|(ri, _)| *ri == idx) {
                                                let (_, pieces) = rep_iter.next().unwrap();
                                                if !pieces.iter().any(|pc| pc.id == el.id) {
                                                    record_element_tombstone(&el.id, el.updated_at);
                                                }
                                                next_els.extend(pieces);
                                            } else {
                                                next_els.push(el);
                                            }
                                        }
                                        p.elements = next_els;
                                        did_erase = true;
                                    }
                                }
                            }
                        }
                    });
                    if did_erase {
                        scene_cache_sig.set_value(None);
                    }
                }
                *drag_rc.borrow_mut() = DragAction::Erase { pointer_id: ev.pointer_id(), pushed_history };
                if did_erase {
                    eraser_rc.borrow_mut().clear();
                    *hover_rc.borrow_mut() = None;
                    redraw();
                } else {
                    draw_eraser_now();
                }
                return;
            }

            if tool == WhiteboardTool::Text {
                push();
                let id = next_uid("txt");
                let fs = default_font_size.try_get_untracked().unwrap_or(22.0);
                let ff = default_font_family.try_get_untracked().unwrap_or_default();
                let align = default_text_align.try_get_untracked().unwrap_or_default();
                let style = default_style.try_get_untracked().unwrap_or_default();
                let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                let el = WhiteboardElement {
                    id: id.clone(),
                    x: wx,
                    y: wy,
                    width: 1.0,
                    height: fs * 1.4,
                    angle: 0.0,
                    seed: (ts as u32) ^ 0x5A17,
                    style,
                    kind: ElementKind::Text {
                        text: String::new(),
                        font_size: fs,
                        font_family: ff,
                        align,
                        wrap_width: None,
                    },
                    group_ids: Vec::new(),
                    locked: false,
                    z_index: max_z + 1,
                    updated_at: ts,
                };
                let _ = notebook.try_update(|nb_mut| {
                    if let Some(p) = nb_mut.active_page_mut() {
                        p.elements.push(el);
                    }
                });
                let _ = selected_ids.try_set(HashSet::new());
                *drag_rc.borrow_mut() = DragAction::Create {
                    element_id: id,
                    start_wx: wx,
                    start_wy: wy,
                    started_at: ts,
                    binding_highlight: None,
                };
                return;
            }

            if matches!(tool, WhiteboardTool::Select | WhiteboardTool::Lasso) {
                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                if !sel.is_empty() {
                    let single_el = if sel.len() == 1 {
                        page.elements.iter().find(|e| sel.contains(&e.id))
                    } else {
                        None
                    };
                    // Excalidraw-style linear point & midpoint bend handles for single Line/Arrow
                    if let Some(el) = single_el {
                        if !el.locked {
                            if let Some(lh) =
                                hit_test_linear_handle(el, raw_wx, raw_wy, page.camera.zoom)
                            {
                                let target_id = el.id.clone();
                                push();
                                let point_index = match lh {
                                    LinearHandle::Point(idx) => idx,
                                    LinearHandle::Midpoint => {
                                        let _ = notebook.try_update(|nb_mut| {
                                            if let Some(p) = nb_mut.active_page_mut() {
                                                if let Some(item) =
                                                    p.elements.iter_mut().find(|e| e.id == target_id)
                                                {
                                                    match &mut item.kind {
                                                        ElementKind::Line { points }
                                                            if points.len() == 2 =>
                                                        {
                                                            let mx = (points[0][0] + points[1][0]) * 0.5;
                                                            let my = (points[0][1] + points[1][1]) * 0.5;
                                                            points.insert(1, [mx, my]);
                                                        }
                                                        ElementKind::Arrow {
                                                            points, routing, ..
                                                        } if points.len() == 2 => {
                                                            let mx = (points[0][0] + points[1][0]) * 0.5;
                                                            let my = (points[0][1] + points[1][1]) * 0.5;
                                                            points.insert(1, [mx, my]);
                                                            *routing = ArrowRouting::Curved;
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                        });
                                        1
                                    }
                                };
                                *drag_rc.borrow_mut() = DragAction::EditLinearPoint {
                                    element_id: target_id,
                                    point_index,
                                    binding_highlight: None,
                                };
                                redraw();
                                return;
                            }
                        }
                    }

                    let skip_bbox_handles = single_el
                        .map(is_straight_two_point_linear)
                        .unwrap_or(false);
                    if !skip_bbox_handles {
                        if let Some(b) = selection_bounds(&page.elements, &sel) {
                            let inv = 1.0 / page.camera.zoom.max(0.2);
                            let pad = 6.0 * inv;
                            let padded = (b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad);
                            let single_angle = single_el.map(|e| e.angle).unwrap_or(0.0);
                            if let Some(handle) =
                                hit_test_handle(padded, single_angle, raw_wx, raw_wy, page.camera.zoom)
                            {
                                let originals: Vec<WhiteboardElement> = page
                                    .elements
                                    .iter()
                                    .filter(|e| sel.contains(&e.id) && !e.locked)
                                    .cloned()
                                    .collect();
                                if !originals.is_empty() {
                                    push();
                                    if handle == ResizeHandle::Rotate {
                                        let cx = (b.0 + b.2) * 0.5;
                                        let cy = (b.1 + b.3) * 0.5;
                                        let start_angle = (raw_wy - cy).atan2(raw_wx - cx);
                                        *drag_rc.borrow_mut() = DragAction::Rotate {
                                            cx,
                                            cy,
                                            start_angle,
                                            originals: originals
                                                .into_iter()
                                                .map(|e| (e.id, e.angle))
                                                .collect(),
                                        };
                                    } else {
                                        *drag_rc.borrow_mut() = DragAction::Resize {
                                            handle,
                                            start_wx: raw_wx,
                                            start_wy: raw_wy,
                                            originals,
                                        };
                                    }
                                    return;
                                }
                            }
                        }
                    }
                }

                if let Some(hit) = hit_test_page(page, raw_wx, raw_wy) {
                    // Direct canvas header click for interactive PdfDocument prev/next page navigation
                    // plus click-to-retry when a PDF page or image asset previously failed to hydrate.
                    if let ElementKind::PdfDocument {
                        pages,
                        current_page,
                        total_pages,
                        asset_id,
                        cover_asset_id,
                        ..
                    } = &hit.kind
                    {
                        let (_, y1, x2, y2) = hit.bounds();
                        let is_touch_ptr = ptype == "touch";
                        let header_h = (if is_touch_ptr { 38.0_f64 } else { 30.0_f64 }).min((y2 - y1) * 0.25);
                        let nav_w = if is_touch_ptr { 112.0 } else { 96.0 };
                        let total = (*total_pages).max(pages.len()).max(1);
                        if total > 1
                            && raw_wy >= y1
                            && raw_wy <= y1 + header_h
                            && raw_wx >= x2 - nav_w
                        {
                            let delta: isize = if raw_wx < x2 - nav_w * 0.5 { -1 } else { 1 };
                            let next_pg = ((*current_page as isize + delta)
                                .clamp(0, total.saturating_sub(1) as isize))
                                as usize;
                            if next_pg != *current_page {
                                let target_id = hit.id.clone();
                                let pdf_aid = asset_id.clone();
                                let cov_aid = cover_asset_id.clone();
                                renderer::clear_pdf_page_failures(&target_id);
                                if let Some(ref aid) = pdf_aid {
                                    renderer::set_wb_asset_load_state(aid, None);
                                }
                                let preload_url = renderer::get_cached_pdf_page_url(&target_id, next_pg)
                                    .or_else(|| pages.get(next_pg).and_then(crate::storage::pdf_snapshot_url));
                                let mut updated_nb = None;
                                let _ = notebook.try_update(|nb_mut| {
                                    if let Some(p) = nb_mut.active_page_mut() {
                                        if let Some(el) = p.elements.iter_mut().find(|e| e.id == target_id) {
                                            if let ElementKind::PdfDocument { current_page: ref mut cp, .. } = el.kind {
                                                *cp = next_pg;
                                                el.updated_at = ts;
                                            }
                                        }
                                        p.updated_at = ts;
                                        nb_mut.updated_at = ts;
                                        updated_nb = Some(nb_mut.clone());
                                    }
                                });
                                if let Some(u) = preload_url {
                                    preload_whiteboard_image(&u, move || {
                                        scene_cache_sig.set_value(None);
                                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                    });
                                } else {
                                    req_pdf_render(
                                        target_id,
                                        next_pg,
                                        pdf_aid,
                                        cov_aid,
                                    );
                                }
                                let mut sel_only = HashSet::new();
                                sel_only.insert(hit.id.clone());
                                let _ = selected_ids.try_set(sel_only);
                                if let Some(nb_u) = updated_nb {
                                    persist(&nb_u);
                                }
                                redraw();
                                return;
                            }
                        } else if matches!(
                            renderer::get_pdf_page_load_state(&hit.id, *current_page),
                            Some(AssetLoadStatus::Failed(_))
                        ) {
                            renderer::clear_pdf_page_failures(&hit.id);
                            if let Some(ref aid) = asset_id {
                                renderer::set_wb_asset_load_state(aid, None);
                            }
                            req_pdf_render(
                                hit.id.clone(),
                                *current_page,
                                asset_id.clone(),
                                cover_asset_id.clone(),
                            );
                            scene_cache_sig.set_value(None);
                            redraw();
                        }
                    } else if let ElementKind::Image {
                        data_url,
                        asset_id: Some(aid),
                        ..
                    } = &hit.kind
                    {
                        if data_url.is_empty()
                            && matches!(
                                renderer::get_wb_asset_load_state(aid),
                                Some(AssetLoadStatus::Failed(_))
                            )
                        {
                            renderer::set_wb_asset_load_state(aid, None);
                            ensure_image_asset_hydrated(aid.clone());
                            scene_cache_sig.set_value(None);
                            redraw();
                        }
                    }

                    let mut next_sel = if ev.shift_key() {
                        sel
                    } else if sel.contains(&hit.id) {
                        sel
                    } else {
                        HashSet::new()
                    };
                    if ev.shift_key() && next_sel.contains(&hit.id) {
                        next_sel.remove(&hit.id);
                    } else {
                        next_sel.insert(hit.id.clone());
                        expand_group_selection(page, &mut next_sel);
                    }
                    let _ = selected_ids.try_set(next_sel.clone());

                    let mut move_ids = next_sel.clone();
                    for el in &page.elements {
                        if next_sel.contains(&el.id) && matches!(el.kind, ElementKind::Frame { .. }) {
                            for child_id in frame_contained_element_ids(page, el) {
                                move_ids.insert(child_id);
                            }
                        }
                    }

                    let originals: Vec<(String, f64, f64)> = page
                        .elements
                        .iter()
                        .filter(|e| move_ids.contains(&e.id) && !e.locked)
                        .map(|e| (e.id.clone(), e.x, e.y))
                        .collect();
                    if !originals.is_empty() {
                        push();
                        *drag_rc.borrow_mut() = DragAction::Move {
                            start_wx: raw_wx,
                            start_wy: raw_wy,
                            originals,
                            pending_arrow_snap: None,
                        };
                    }
                } else if !ev.shift_key()
                    && !sel.is_empty()
                    && selection_bounds(&page.elements, &sel).is_some_and(|b| {
                        let inv = 1.0 / page.camera.zoom.max(0.2);
                        let pad = 6.0 * inv;
                        let padded = (b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad);
                        let single_angle = if sel.len() == 1 {
                            page.elements
                                .iter()
                                .find(|e| sel.contains(&e.id))
                                .map(|e| e.angle)
                                .unwrap_or(0.0)
                        } else {
                            0.0
                        };
                        let (tx, ty) = if single_angle.abs() > 1e-4 {
                            let cx = (b.0 + b.2) * 0.5;
                            let cy = (b.1 + b.3) * 0.5;
                            let (dx, dy) = (raw_wx - cx, raw_wy - cy);
                            let (s, c) = (-single_angle).sin_cos();
                            (cx + dx * c - dy * s, cy + dx * s + dy * c)
                        } else {
                            (raw_wx, raw_wy)
                        };
                        tx >= padded.0 && tx <= padded.2 && ty >= padded.1 && ty <= padded.3
                    })
                {
                    let mut move_ids = sel.clone();
                    for el in &page.elements {
                        if sel.contains(&el.id) && matches!(el.kind, ElementKind::Frame { .. }) {
                            for child_id in frame_contained_element_ids(page, el) {
                                move_ids.insert(child_id);
                            }
                        }
                    }
                    let originals: Vec<(String, f64, f64)> = page
                        .elements
                        .iter()
                        .filter(|e| move_ids.contains(&e.id) && !e.locked)
                        .map(|e| (e.id.clone(), e.x, e.y))
                        .collect();
                    if !originals.is_empty() {
                        push();
                        *drag_rc.borrow_mut() = DragAction::Move {
                            start_wx: raw_wx,
                            start_wy: raw_wy,
                            originals,
                            pending_arrow_snap: None,
                        };
                    }
                } else if tool == WhiteboardTool::Lasso {
                    let base_selection = if ev.shift_key() {
                        selected_ids.try_get_untracked().unwrap_or_default()
                    } else {
                        let _ = selected_ids.try_set(HashSet::new());
                        HashSet::new()
                    };
                    *drag_rc.borrow_mut() = DragAction::Lasso {
                        points: vec![[raw_wx, raw_wy]],
                        base_selection,
                        candidates: HashSet::new(),
                    };
                    redraw();
                } else {
                    if !ev.shift_key() {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                    *drag_rc.borrow_mut() = DragAction::Marquee {
                        start_wx: raw_wx,
                        start_wy: raw_wy,
                        curr_wx: raw_wx,
                        curr_wy: raw_wy,
                    };
                }
                return;
            }

            // Fast-path zero-lag Freehand (Pencil): keep active stroke in Rc<RefCell<...>>
            // and snapshot the existing scene once so pointermove never mutates `notebook`
            // or re-renders other elements.
            if matches!(tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
                if page.is_notebook_mode() && page.notebook_sheet_index_at(raw_wx, raw_wy).is_none() {
                    return;
                }
                let id = next_uid("el");
                let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                let is_hl = tool == WhiteboardTool::Highlighter;
                let mut style = if is_hl {
                    highlighter_style
                        .try_get_untracked()
                        .unwrap_or_else(default_highlighter_style)
                } else {
                    default_style.try_get_untracked().unwrap_or_default()
                };
                let is_pen = is_stylus;
                let use_pressure = !is_hl && pressure_enabled.try_get_untracked().unwrap_or(false);
                style.simulate_pressure = use_pressure;
                style.is_highlighter = is_hl;
                let raw_p = ev.pressure() as f64;
                let has_hw_pressure = is_pen
                    && raw_p.is_finite()
                    && raw_p > 0.01
                    && (raw_p - 0.5).abs() > 0.02;
                let init_p = if use_pressure {
                    if has_hw_pressure {
                        resolve_brush_pressure_damped(raw_p, 0.0, 16.0, raw_p.clamp(0.06, 1.0), true)
                    } else {
                        0.65
                    }
                } else {
                    0.5
                };
                if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                    let _ = selected_ids.try_set(HashSet::new());
                }
                let el = WhiteboardElement {
                    id,
                    x: raw_wx,
                    y: raw_wy,
                    width: 1.0,
                    height: 1.0,
                    angle: 0.0,
                    seed: ((ts & 0xFFFF_FFFF) as u32).wrapping_mul(2654435761).max(1),
                    style,
                    kind: ElementKind::Freehand {
                        points: vec![[0.0, 0.0]],
                        pressures: vec![init_p],
                    },
                    group_ids: Vec::new(),
                    locked: false,
                    z_index: max_z + 1,
                    updated_at: ts,
                };
                let start_ts = if ev.time_stamp().is_finite() {
                    ev.time_stamp()
                } else {
                    ts as f64
                };
                *active_fh_rc.borrow_mut() = Some(ActiveFreehandStroke {
                    element: el,
                    pointer_id: ev.pointer_id(),
                    is_pen,
                    has_hw_pressure,
                    last_sample_ms: start_ts,
                    smooth_pressure: init_p,
                    glide_x: 0.0,
                    glide_y: 0.0,
                    min_x: 0.0,
                    min_y: 0.0,
                    max_x: 0.0,
                    max_y: 0.0,
                    predicted_pts: Vec::new(),
                    last_live_draw_ms: start_ts,
                    hold_converted: false,
                    hold_anchor_sx: sx,
                    hold_anchor_sy: sy,
                });
                *drag_rc.borrow_mut() = DragAction::Freehand { started_at: ts };
                is_drawing_freehand.set_value(true);
                // Immediate synchronous dot render onto the transparent overlay canvas
                // for near-zero pen-down latency (zero full-scene re-render or cache copy).
                draw_active_now();
                return;
            }

            // Drawing tools: Rectangle, Diamond, Ellipse, Arrow, Line, StickyNote, Frame
            if page.is_notebook_mode() && page.notebook_sheet_index_at(raw_wx, raw_wy).is_none() {
                return;
            }
            push();
            let id = next_uid("el");
            let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
            let min_z = page.elements.iter().map(|e| e.z_index).min().unwrap_or(0);
            let mut style = default_style.try_get_untracked().unwrap_or_default();
            let mut arrow_start_snap: Option<SnapBindingCandidate> = None;
            let kind = match tool {
                WhiteboardTool::Rectangle => ElementKind::Rectangle,
                WhiteboardTool::Diamond => ElementKind::Diamond,
                WhiteboardTool::Ellipse => ElementKind::Ellipse,
                WhiteboardTool::Line => ElementKind::Line {
                    points: vec![[0.0, 0.0], [1.0, 1.0]],
                },
                WhiteboardTool::Arrow => {
                    arrow_start_snap = if arrow_binding_enabled.try_get_untracked().unwrap_or(true) {
                        find_bindable_target(&page.elements, raw_wx, raw_wy, "", page.camera.zoom)
                    } else {
                        None
                    };
                    let start_binding = arrow_start_snap.as_ref().map(|c| ArrowBinding {
                        element_id: c.element_id.clone(),
                        fixed_point: c.fixed_point,
                        gap: c.gap,
                    });
                    ElementKind::Arrow {
                        points: vec![[0.0, 0.0], [1.0, 1.0]],
                        routing: default_routing.try_get_untracked().unwrap_or_default(),
                        start_head: default_start_head
                            .try_get_untracked()
                            .unwrap_or(Arrowhead::None),
                        end_head: default_end_head.try_get_untracked().unwrap_or_default(),
                        start_binding,
                        end_binding: None,
                    }
                }
                WhiteboardTool::StickyNote => {
                    if style.fill_color == "transparent" {
                        style.fill_color = "#fff3bf".to_string();
                    }
                    ElementKind::StickyNote {
                        text: String::new(),
                        font_size: 16.0,
                        font_family: default_font_family.try_get_untracked().unwrap_or_default(),
                        align: default_text_align.try_get_untracked().unwrap_or_default(),
                    }
                }
                WhiteboardTool::Frame => {
                    let count = page
                        .elements
                        .iter()
                        .filter(|e| matches!(e.kind, ElementKind::Frame { .. }))
                        .count()
                        + 1;
                    ElementKind::Frame {
                        label: format!("Frame {count}"),
                        clip_content: true,
                    }
                }
                _ => return,
            };

            let start_x = if matches!(tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
                raw_wx
            } else {
                wx
            };
            let start_y = if matches!(tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
                raw_wy
            } else {
                wy
            };
            let target_z = if tool == WhiteboardTool::Frame {
                min_z - 1
            } else {
                max_z + 1
            };

            let el = WhiteboardElement {
                id: id.clone(),
                x: start_x,
                y: start_y,
                width: 1.0,
                height: 1.0,
                angle: 0.0,
                seed: ((ts & 0xFFFF_FFFF) as u32).wrapping_mul(2654435761).max(1),
                style,
                kind,
                group_ids: Vec::new(),
                locked: false,
                z_index: target_z,
                updated_at: ts,
            };

            let mut el = el;
            let mut eff_start_x = start_x;
            let mut eff_start_y = start_y;
            let mut init_binding_hi: Option<String> = None;
            if let Some(cand) = arrow_start_snap {
                el.x = cand.snap_x;
                el.y = cand.snap_y;
                eff_start_x = cand.snap_x;
                eff_start_y = cand.snap_y;
                init_binding_hi = Some(cand.element_id);
            }

            let _ = notebook.try_update(|nb_mut| {
                if let Some(p) = nb_mut.active_page_mut() {
                    p.elements.push(el);
                }
            });
            let _ = selected_ids.try_set(HashSet::new());
            *drag_rc.borrow_mut() = DragAction::Create {
                element_id: id,
                start_wx: eff_start_x,
                start_wy: eff_start_y,
                started_at: ts,
                binding_highlight: init_binding_hi,
            };
        }
    };

    // Canvas pointer move (coalesced high-frequency strokes + pinch-zoom + pan)
    type PointerSample = (f64, f64, f64, f64);
    // Hold-to-shape adjust state: the as-converted element plus the anchor the
    // user keeps dragging from, enabling move/stretch while still holding.
    // Shared between handle_pointer_move (drives it) and finish_pointer (clears it).
    let hold_adjust_orig: Rc<RefCell<Option<WhiteboardElement>>> = Rc::new(RefCell::new(None));
    let hold_adjust_anchor: Rc<RefCell<Option<(f64, f64)>>> = Rc::new(RefCell::new(None));
    let handle_pointer_move = {
        let drag_rc = drag_state.clone();
        let active_fh_rc = active_freehand.clone();
        let tracker_rc = touch_tracker.clone();
        let laser_rc = laser_trail.clone();
        let laser_sid_rc = laser_stroke_id.clone();
        let eraser_rc = eraser_trail.clone();
        let eraser_sid_rc = eraser_stroke_id.clone();
        let last_erase_rc = last_erase_world.clone();
        let hover_rc = hover_cursor.clone();
        let pending_cam_mv = pending_camera.clone();
        let schedule_idle_hide = schedule_cursor_idle_hide.clone();
        let rect_rc = cached_canvas_rect.clone();
        let push = push_history;
        let redraw = schedule_redraw.clone();
        let hold_stroke_id = Rc::new(RefCell::new(None::<String>));
        let hold_adjust_orig_inner = hold_adjust_orig.clone();
        let hold_adjust_anchor_inner = hold_adjust_anchor.clone();
        // Hold-to-shape adjust state: the as-converted element plus the anchor the
        // user keeps dragging from, enabling move/stretch while still holding.
        let hold_callback: Closure<dyn FnMut()> = {
            let target = hold_stroke_id.clone();
            let active_fh = active_freehand.clone();
            let draw = draw_active_stroke_now.clone();
            let unmounted = Arc::clone(&is_unmounted);
            let adj_orig = hold_adjust_orig_inner.clone();
            let adj_anchor = hold_adjust_anchor_inner.clone();
            Closure::new(move || {
                if unmounted.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                hold_shape_timer.set_value(None);
                let Some(stroke_id) = target.borrow_mut().take() else { return };
                if !is_drawing_freehand.get_value()
                    || !hold_to_shape.try_get_untracked().unwrap_or(false)
                {
                    return;
                }
                {
                    let mut guard = active_fh.borrow_mut();
                    let Some(active) = guard.as_mut() else { return };
                    if active.element.id != stroke_id || active.hold_converted {
                        return;
                    }
                    let ElementKind::Freehand { points, .. } = &active.element.kind else { return };
                    let Some((kind, x, y, width, height)) =
                        try_recognize_drawn_shape(active.element.x, active.element.y, points)
                    else { return };
                    active.element.kind = kind;
                    active.element.x = x;
                    active.element.y = y;
                    active.element.width = width;
                    active.element.height = height;
                    normalize_element_bounds(&mut active.element);
                    active.predicted_pts.clear();
                    active.hold_converted = true;
                    // Snapshot the as-converted geometry so continued holding can drag
                    // (move) the shape or stretch Line/Arrow endpoints until release.
                    *adj_orig.borrow_mut() = Some(active.element.clone());
                    *adj_anchor.borrow_mut() = None;
                }
                draw();
            })
        };
        let draw_active_now = draw_active_stroke_now.clone();
        let draw_active_raf = schedule_active_stroke_draw.clone();
        let draw_hover_raf = schedule_hover_cursor_draw.clone();
        let draw_eraser_now = draw_eraser_overlay_now.clone();
        let draw_laser_raf = schedule_laser_overlay_draw.clone();
        let paint_erasure = redraw_now.clone();
        move |ev: web_sys::PointerEvent, erase_samples: Option<Vec<PointerSample>>| {
            let ev_pid = ev.pointer_id();
            if tracker_rc.borrow().rejected_pointer_ids.contains(&ev_pid) {
                return;
            }
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let is_idle = matches!(&*drag_rc.borrow(), DragAction::None);
            let Some((rect_left, rect_top, rect_w, rect_h)) =
                measure_canvas_rect(&canvas, &rect_rc)
            else {
                return;
            };
            let (ev_cx, ev_cy) = pointer_client_xy(&ev);
            let sx = ev_cx - rect_left;
            let sy = ev_cy - rect_top;
            let ptype = ev.pointer_type();
            let is_stylus = tracker_rc.borrow_mut().classify_stylus(&ev, &ptype);
            let is_touch = ptype == "touch" && !is_stylus;
            let ts_activity = now_ms();
            if ts_activity.saturating_sub(last_pointer_activity_ms.get_value()) > 500 {
                last_pointer_activity_ms.set_value(ts_activity);
            }

            // Track live hover cursor (mouse & optional stylus proximity hover) for circular brush/eraser/laser indicator.
            // Ignore tiny post-lift jitter right after finishing a stroke, and skip all hover work when stylus hover dot is off.
            if !is_touch {
                let show_stylus_dot = stylus_hover_dot.try_get_untracked().unwrap_or(false);
                if is_stylus && !show_stylus_dot {
                    if hover_rc.borrow_mut().take().is_some() {
                        cancel_cursor_idle_hide();
                        hide_dom_cursor(&cursor_dom_ref);
                    }
                } else {
                    let ts_mv = now_ms();
                    let post_lift_jitter = is_idle
                        && last_stroke_end
                            .get_value()
                            .is_some_and(|(ex, ey, ets)| {
                                ts_mv.saturating_sub(ets) < 140 && (sx - ex).hypot(sy - ey) < 3.0
                            });
                    if !post_lift_jitter {
                        *hover_rc.borrow_mut() = Some((sx, sy, is_stylus));
                        if is_idle {
                            if matches!(
                                active_tool.try_get_untracked().unwrap_or_default(),
                                WhiteboardTool::Pencil
                                    | WhiteboardTool::Highlighter
                                    | WhiteboardTool::Eraser
                                    | WhiteboardTool::Laser
                            ) {
                                draw_hover_raf();
                                schedule_idle_hide();
                            }
                        } else {
                            cancel_cursor_idle_hide();
                        }
                    }
                }
            }

            // Late palm classification on touch move: remove from participation for the rest of its lifetime.
            if is_touch {
                let pen_mode_now = pen_mode.try_get_untracked().unwrap_or(false)
                    || tracker_rc.borrow().stylus_detected;
                if pen_mode_now && is_palm_touch_event(&ev) {
                    let mut tr = tracker_rc.borrow_mut();
                    tr.pointers.remove(&ev_pid);
                    tr.rejected_pointer_ids.insert(ev_pid);
                    tr.last_down_kind = 4;
                    let remaining = tr.touch_count();
                    match tr.two_finger {
                        TwoFingerState::PendingPair { .. } => {
                            tr.two_finger = if remaining > 0 {
                                TwoFingerState::Draining
                            } else {
                                TwoFingerState::Idle
                            };
                        }
                        TwoFingerState::CommittedNav { gesture_id } => {
                            discard_pending_camera_if(&pending_cam_mv, |u| {
                                u.owner == CameraUpdateOwner::TouchGesture(gesture_id)
                            });
                            tr.two_finger = if remaining > 0 {
                                TwoFingerState::Draining
                            } else {
                                TwoFingerState::Idle
                            };
                            if matches!(&*drag_rc.borrow(), DragAction::Pinch { .. }) {
                                *drag_rc.borrow_mut() = DragAction::None;
                            }
                        }
                        _ => {}
                    }
                    let prev_drag = drag_rc.borrow().clone();
                    if let DragAction::Pan {
                        pointer_id,
                        moved: false,
                        ..
                    } = prev_drag
                    {
                        if pointer_id == ev_pid {
                            discard_pending_camera_if(&pending_cam_mv, |u| {
                                u.owner == CameraUpdateOwner::PointerPan(pointer_id)
                            });
                            let _ = is_panning_ui.try_set(false);
                            pan_cache_origin.set_value(None);
                            *drag_rc.borrow_mut() = DragAction::None;
                        }
                    }
                    return;
                }
            }

            // Update tracked pointer coordinates, PendingPair -> CommittedNav promotion, and long-press pan.
            let mut long_press_pan = false;
            let mut promote_pinch: Option<(u64, [(f64, f64); 2])> = None;
            let pinch_pts: Option<(u64, Vec<(f64, f64)>)> = {
                let mut tr = tracker_rc.borrow_mut();
                if let Some(slot) = tr.pointers.get_mut(&ev_pid) {
                    slot.0 = sx;
                    slot.1 = sy;
                }
                if is_stylus {
                    tr.last_pen_ms = ts_activity;
                    if matches!(tr.two_finger, TwoFingerState::PendingPair { .. }) {
                        tr.two_finger = if tr.has_active_touch() {
                            TwoFingerState::Draining
                        } else {
                            TwoFingerState::Idle
                        };
                    }
                    // Arm stylus/palm-rejection mode immediately on dedicated stylus hover
                    // so resting the palm before touching the pen tip down is cleanly rejected.
                    if !pen_mode.try_get_untracked().unwrap_or(false) {
                        let _ = pen_mode.try_set(true);
                    }
                    if !pressure_manual_uniform.get_value()
                        && !pressure_enabled.try_get_untracked().unwrap_or(false)
                    {
                        let _ = pressure_enabled.try_set(true);
                    }
                }
                let has_pen_active = tr.pointers.values().any(|(_, _, t)| t == "pen");
                let touch_count = tr.touch_count();
                if is_touch && matches!(tr.two_finger, TwoFingerState::Draining) {
                    return;
                }
                if let TwoFingerState::PendingPair {
                    gesture_id,
                    ref page_id,
                    pts,
                    first_up_ms,
                    ..
                } = tr.two_finger
                {
                    let cur_pid = notebook
                        .try_with_untracked(|nb| nb.active_page().map(|p| p.id.clone()))
                        .flatten();
                    let stale_page = cur_pid.as_deref() != Some(page_id.as_str());
                    if has_pen_active || stale_page || touch_count > 2 {
                        tr.two_finger = if touch_count > 0 {
                            TwoFingerState::Draining
                        } else {
                            TwoFingerState::Idle
                        };
                        return;
                    }
                    let moved_beyond_slop = pts.iter().any(|&(pid, sx0, sy0)| {
                        tr.pointers
                            .get(&pid)
                            .is_some_and(|&(cx, cy, _)| (cx - sx0).hypot(cy - sy0) > TWO_FINGER_TAP_SLOP_PX)
                    });
                    if moved_beyond_slop && touch_count == 2 && first_up_ms == 0 {
                        if let (Some(&(x0, y0, _)), Some(&(x1, y1, _))) =
                            (tr.pointers.get(&pts[0].0), tr.pointers.get(&pts[1].0))
                        {
                            tr.two_finger = TwoFingerState::CommittedNav { gesture_id };
                            promote_pinch = Some((gesture_id, [(x0, y0), (x1, y1)]));
                        }
                    } else if moved_beyond_slop {
                        tr.two_finger = if touch_count > 0 {
                            TwoFingerState::Draining
                        } else {
                            TwoFingerState::Idle
                        };
                        return;
                    } else {
                        // Sub-slop jitter while PendingPair is active: never write any camera frame.
                        return;
                    }
                }

                if let TwoFingerState::CommittedNav { gesture_id } = tr.two_finger {
                    if touch_count >= 2 && !has_pen_active {
                        let pts: Vec<(f64, f64)> = tr
                            .pointers
                            .values()
                            .filter(|(_, _, t)| t == "touch")
                            .map(|(x, y, _)| (*x, *y))
                            .collect();
                        Some((gesture_id, pts))
                    } else {
                        None
                    }
                } else {
                    if is_touch
                        && touch_count == 1
                        && !tr.touch_moved
                        && !has_pen_active
                        && !pen_mode.try_get_untracked().unwrap_or(false)
                        && !tr.stylus_detected
                    {
                        let dist = (sx - tr.touch_start_pos.0).hypot(sy - tr.touch_start_pos.1);
                        if dist > 20.0 {
                            tr.touch_moved = true;
                        } else if ts_activity.saturating_sub(tr.touch_start_ms) >= 420 {
                            tr.touch_moved = true;
                            long_press_pan = true;
                        }
                    }
                    None
                }
            };

            if let Some((gid, [(x0, y0), (x1, y1)])) = promote_pinch {
                let dist = (x1 - x0).hypot(y1 - y0).max(10.0);
                let mid_x = (x0 + x1) * 0.5;
                let mid_y = (y0 + y1) * 0.5;
                let _ = notebook.try_with_untracked(|nb| {
                    if let Some(page) = nb.active_page() {
                        *drag_rc.borrow_mut() = DragAction::Pinch {
                            gesture_id: gid,
                            start_dist: dist,
                            start_mid_x: mid_x,
                            start_mid_y: mid_y,
                            orig_cx: page.camera.x,
                            orig_cy: page.camera.y,
                            orig_zoom: page.camera.zoom,
                            started_at: ts_activity,
                        };
                    }
                });
                return;
            }

            if long_press_pan
                && !matches!(&*drag_rc.borrow(), DragAction::Pan { .. } | DragAction::Pinch { .. })
                && !active_fh_rc.borrow().as_ref().is_some_and(|a| {
                    a.is_pen
                        || matches!(
                            &a.element.kind,
                            ElementKind::Freehand { points, .. } if points.len() >= 3
                        )
                })
            {
                let prev = drag_rc.borrow().clone();
                if matches!(prev, DragAction::Freehand { .. }) {
                    *active_fh_rc.borrow_mut() = None;
                    is_drawing_freehand.set_value(false);
                    if let Some(h) = hold_shape_timer.get_value() {
                        if let Some(win) = web_sys::window() {
                            win.clear_timeout_with_handle(h);
                        }
                        hold_shape_timer.set_value(None);
                    }
                } else if let DragAction::Create { element_id, .. } = prev {
                    let _ = notebook.try_update(|nb_m| {
                        if let Some(p) = nb_m.active_page_mut() {
                            p.elements.retain(|e| e.id != element_id);
                        }
                    });
                }
                if let Some(ov) = overlay_canvas_ref.get_untracked() {
                    clear_overlay_canvas(&ov);
                }
                let _ = is_panning_ui.try_set(true);
                let pan_info = notebook
                    .try_with_untracked(|nb| {
                        let p = nb.active_page()?;
                        Some((p.id.clone(), p.camera.x, p.camera.y, p.camera.zoom))
                    })
                    .flatten();
                if let Some((page_id, cam_x, cam_y, cam_zoom)) = pan_info {
                    let dark = is_dark.try_get_untracked().unwrap_or(false);
                    let want_sig = (
                        page_id,
                        (cam_x * 100.0).round() as i64,
                        (cam_y * 100.0).round() as i64,
                        (cam_zoom * 1000.0).round() as i64,
                        canvas.width(),
                        canvas.height(),
                        dark,
                    );
                    if scene_cache_sig.get_value().as_ref() != Some(&want_sig) {
                        pan_cache_canvas.update_value(|cache| {
                            snapshot_canvas_to_cache(&canvas, cache);
                        });
                        scene_cache_sig.set_value(Some(want_sig));
                    }
                    pan_cache_origin.set_value(Some((cam_x, cam_y, cam_zoom)));
                    *drag_rc.borrow_mut() = DragAction::Pan {
                        pointer_id: ev_pid,
                        start_sx: sx,
                        start_sy: sy,
                        orig_cx: cam_x,
                        orig_cy: cam_y,
                        is_right_button: false,
                        is_touch: true,
                        started_at: ts_activity,
                        moved: true,
                    };
                }
            }

            let action = drag_rc.borrow().clone();
            if matches!(action, DragAction::None) {
                return;
            }

            match action {
                DragAction::Pinch {
                    gesture_id,
                    start_dist,
                    start_mid_x,
                    start_mid_y,
                    orig_cx,
                    orig_cy,
                    orig_zoom,
                    ..
                } => {
                    if let Some((active_gid, pts)) = pinch_pts {
                        if active_gid == gesture_id && pts.len() >= 2 {
                            if let Some(page_id) = notebook
                                .try_with_untracked(|nb| nb.active_page().map(|p| p.id.clone()))
                                .flatten()
                            {
                                let curr_dist = (pts[1].0 - pts[0].0)
                                    .hypot(pts[1].1 - pts[0].1)
                                    .max(10.0);
                                let mid_x = (pts[0].0 + pts[1].0) * 0.5;
                                let mid_y = (pts[0].1 + pts[1].1) * 0.5;
                                let new_z = (orig_zoom * (curr_dist / start_dist)).clamp(0.1, 6.0);
                                let ratio = new_z / orig_zoom;
                                let new_cx = mid_x - (start_mid_x - orig_cx) * ratio;
                                let new_cy = mid_y - (start_mid_y - orig_cy) * ratio;
                                *pending_cam_mv.lock().unwrap() = Some(PendingCameraUpdate {
                                    page_id,
                                    owner: CameraUpdateOwner::TouchGesture(gesture_id),
                                    x: new_cx,
                                    y: new_cy,
                                    zoom: new_z,
                                });
                                pan_cache_origin.set_value(None);
                                redraw();
                            }
                        }
                    }
                }
                DragAction::Pan {
                    pointer_id,
                    start_sx,
                    start_sy,
                    orig_cx,
                    orig_cy,
                    is_right_button,
                    is_touch: pan_is_touch,
                    moved,
                    ..
                } => {
                    if ev_pid != pointer_id {
                        return;
                    }
                    let dx = sx - start_sx;
                    let dy = sy - start_sy;
                    if !moved {
                        let deadzone = if pan_is_touch {
                            TOUCH_PAN_DEADZONE_PX
                        } else if is_right_button {
                            4.0
                        } else {
                            0.0
                        };
                        if deadzone > 0.0 && dx.hypot(dy) <= deadzone {
                            return;
                        }
                        if let DragAction::Pan {
                            moved: ref mut m, ..
                        } = &mut *drag_rc.borrow_mut()
                        {
                            *m = true;
                        }
                        if pan_is_touch {
                            tracker_rc.borrow_mut().touch_moved = true;
                        }
                    }
                    let Some((page_id, page_zoom)) = notebook
                        .try_with_untracked(|nb| {
                            nb.active_page().map(|p| (p.id.clone(), p.camera.zoom))
                        })
                        .flatten()
                    else {
                        return;
                    };
                    let new_cx = orig_cx + dx;
                    let new_cy = orig_cy + dy;
                    let cur_z = pending_cam_mv
                        .lock()
                        .unwrap()
                        .as_ref()
                        .filter(|u| u.page_id == page_id)
                        .map(|u| u.zoom)
                        .unwrap_or(page_zoom);
                    *pending_cam_mv.lock().unwrap() = Some(PendingCameraUpdate {
                        page_id,
                        owner: CameraUpdateOwner::PointerPan(pointer_id),
                        x: new_cx,
                        y: new_cy,
                        zoom: cur_z,
                    });
                    redraw();
                }
                DragAction::Freehand { .. } => {
                    let samples = extract_coalesced_samples(&ev, rect_left, rect_top);
                    let cam_nb_opt = notebook
                        .try_with_untracked(|nb| {
                            nb.active_page().map(|p| {
                                (p.camera.clone(), p.is_notebook_mode(), p.sheet_count.max(1))
                            })
                        })
                        .flatten();
                    if let Some((cam, is_nb_mode, nb_sheets)) = cam_nb_opt {
                        // Excalidraw/perfect-freehand continuous EMA streamlining + screen-space
                        // distance & raw jitter filtering: eliminates quantized Android/tablet
                        // micro-jitter and choppy/spiky segments across all zoom/DPR levels.
                        let is_touch = ptype == "touch";
                        let use_pressure = pressure_enabled.try_get_untracked().unwrap_or(false);
                        let mut changed = false;
                        let mut schedule_hold_id: Option<String> = None;
                        let ev_pid = ev.pointer_id();
                        let hold_enabled = hold_to_shape.try_get_untracked().unwrap_or(false);
                        if let Some(active) = active_fh_rc.borrow_mut().as_mut() {
                            if active.pointer_id != ev_pid {
                                return;
                            }
                            if active.hold_converted {
                                // Hold-adjust mode: the shape was already recognized, so
                                // dragging now moves the whole shape — or stretches the
                                // nearest Line/Arrow endpoint — until the pointer lifts.
                                if let Some(&(lsx, lsy, ..)) = samples.last() {
                                    let (wx, wy) = screen_to_world(&cam, lsx, lsy);
                                    let orig = hold_adjust_orig_inner.borrow().clone();
                                    let anchor_snapshot = *hold_adjust_anchor_inner.borrow();
                                    if let Some(orig) = orig {
                                        match anchor_snapshot {
                                            None => {
                                                *hold_adjust_anchor_inner.borrow_mut() = Some((wx, wy));
                                            }
                                            Some((ax, ay)) => {
                                                let dx = wx - ax;
                                                let dy = wy - ay;
                                                let mut el = orig.clone();
                                                match &mut el.kind {
                                                    ElementKind::Line { points }
                                                    | ElementKind::Arrow { points, .. } => {
                                                        if let (Some(&first), Some(&last)) =
                                                            (points.first(), points.last())
                                                        {
                                                            let fx = el.x + first[0];
                                                            let fy = el.y + first[1];
                                                            let lx = el.x + last[0];
                                                            let ly = el.y + last[1];
                                                            if (wx - fx).hypot(wy - fy)
                                                                <= (wx - lx).hypot(wy - ly)
                                                            {
                                                                points[0] =
                                                                    [first[0] + dx, first[1] + dy];
                                                            } else {
                                                                let n = points.len();
                                                                points[n - 1] =
                                                                    [last[0] + dx, last[1] + dy];
                                                            }
                                                        }
                                                    }
                                                    _ => {
                                                        el.x = orig.x + dx;
                                                        el.y = orig.y + dy;
                                                    }
                                                }
                                                normalize_element_bounds(&mut el);
                                                active.element = el;
                                                // RAF fires after this closure returns, so the
                                                // overlay redraws with the adjusted geometry.
                                                draw_active_raf();
                                            }
                                        }
                                    }
                                }
                                return;
                            }
                            let is_pen = active.is_pen;
                            // Preserve direct high-frequency coordinates for stylus & mouse (let
                            // perfect-freehand smooth once without stoppage/lag); keep light EMA for touch.
                            let min_screen_px = if is_pen {
                                0.20_f64
                            } else if is_touch {
                                0.60_f64
                            } else {
                                0.25_f64
                            };
                            let origin_x = active.element.x;
                            let origin_y = active.element.y;
                            let nb_sheet_idx = if is_nb_mode {
                                let step = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT
                                    + pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
                                let idx = if origin_y <= 0.0 {
                                    0
                                } else {
                                    (origin_y / step).floor() as u32
                                };
                                Some(idx.min(nb_sheets - 1))
                            } else {
                                None
                            };
                            if let ElementKind::Freehand { points, pressures } =
                                &mut active.element.kind
                            {
                                for (sample_sx, sample_sy, raw_p, sample_ts) in samples {
                                    let (mut rw_x, mut rw_y) = screen_to_world(&cam, sample_sx, sample_sy);
                                    if let Some(sidx) = nb_sheet_idx {
                                        let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(sidx, rw_x, rw_y);
                                        rw_x = cx;
                                        rw_y = cy;
                                    }
                                    let raw_rx = rw_x - origin_x;
                                    let raw_ry = rw_y - origin_y;
                                    let (rx, ry) = if is_pen || !is_touch {
                                        active.glide_x = raw_rx;
                                        active.glide_y = raw_ry;
                                        (raw_rx, raw_ry)
                                    } else {
                                        let raw_step_px = (raw_rx - active.glide_x)
                                            .hypot(raw_ry - active.glide_y)
                                            * cam.zoom.max(0.05);
                                        let alpha = (0.58 + (raw_step_px / 28.0).clamp(0.0, 0.24))
                                            .clamp(0.58, 0.82);
                                        active.glide_x += (raw_rx - active.glide_x) * alpha;
                                        active.glide_y += (raw_ry - active.glide_y) * alpha;
                                        (active.glide_x, active.glide_y)
                                    };
                                    if let Some(last) = points.last().copied() {
                                        let world_dist = (rx - last[0]).hypot(ry - last[1]);
                                        let screen_dist = world_dist * cam.zoom.max(0.05);
                                        if screen_dist >= min_screen_px {
                                            let dt = if sample_ts.is_finite()
                                                && sample_ts > active.last_sample_ms
                                            {
                                                (sample_ts - active.last_sample_ms).clamp(2.0, 64.0)
                                            } else {
                                                8.0
                                            };
                                            if sample_ts.is_finite()
                                                && sample_ts > active.last_sample_ms
                                            {
                                                active.last_sample_ms = sample_ts;
                                            }
                                            let p_val = if use_pressure {
                                                if is_pen
                                                    && raw_p.is_finite()
                                                    && raw_p > 0.01
                                                    && (raw_p - 0.5).abs() > 0.02
                                                {
                                                    active.has_hw_pressure = true;
                                                }
                                                let next_p = if active.has_hw_pressure {
                                                    resolve_brush_pressure_damped(
                                                        raw_p,
                                                        screen_dist,
                                                        dt,
                                                        active.smooth_pressure,
                                                        true,
                                                    )
                                                } else {
                                                    0.5
                                                };
                                                active.smooth_pressure = next_p;
                                                next_p
                                            } else {
                                                0.5
                                            };
                                            points.push([rx, ry]);
                                            pressures.push(p_val);
                                            active.min_x = active.min_x.min(rx);
                                            active.min_y = active.min_y.min(ry);
                                            active.max_x = active.max_x.max(rx);
                                            active.max_y = active.max_y.max(ry);
                                            changed = true;
                                        }
                                    }
                                }
                                active.predicted_pts.clear();
                                if is_pen {
                                    if let Some(last_pt) = points.last().copied() {
                                        let max_pred_jump = 80.0 / cam.zoom.max(0.25);
                                        for (pred_sx, pred_sy) in extract_predicted_pointer_samples(&ev, rect_left, rect_top) {
                                            let (mut pw_x, mut pw_y) = screen_to_world(&cam, pred_sx, pred_sy);
                                            if let Some(sidx) = nb_sheet_idx {
                                                let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(sidx, pw_x, pw_y);
                                                pw_x = cx;
                                                pw_y = cy;
                                            }
                                            let prx = pw_x - origin_x;
                                            let pry = pw_y - origin_y;
                                            let jump = (prx - last_pt[0]).hypot(pry - last_pt[1]);
                                            if jump > 0.5 && jump <= max_pred_jump {
                                                active.predicted_pts.push([prx, pry]);
                                            }
                                        }
                                    }
                                }
                                let anchor_drift = (sx - active.hold_anchor_sx)
                                    .hypot(sy - active.hold_anchor_sy);
                                if hold_enabled
                                    && points.len() >= 2
                                    && (hold_shape_timer.get_value().is_none()
                                        || anchor_drift > 14.0)
                                {
                                    active.hold_anchor_sx = sx;
                                    active.hold_anchor_sy = sy;
                                    schedule_hold_id = Some(active.element.id.clone());
                                }
                            }
                        }
                        if let Some(stroke_id) = schedule_hold_id {
                            if let Some(win) = web_sys::window() {
                                if let Some(prev) = hold_shape_timer.get_value() {
                                    win.clear_timeout_with_handle(prev);
                                }
                                hold_shape_timer.set_value(None);
                                *hold_stroke_id.borrow_mut() = Some(stroke_id);
                                if let Ok(h) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                                    hold_callback.as_ref().unchecked_ref(),
                                    600,
                                ) {
                                    hold_shape_timer.set_value(Some(h));
                                }
                            }
                        }
                        if changed {
                            renderer::note_ink_input(ev.time_stamp());
                        }
                        if changed || ptype != "touch" {
                            let ev_ts = ev.time_stamp();
                            let paint_sync = changed
                                && !is_touch
                                && active_fh_rc.borrow_mut().as_mut().is_some_and(|a| {
                                    let min_interval = if a.is_pen { 1.0 } else { 3.0 };
                                    let due = !ev_ts.is_finite()
                                        || a.last_live_draw_ms == 0.0
                                        || (ev_ts - a.last_live_draw_ms) >= min_interval;
                                    if due && ev_ts.is_finite() {
                                        a.last_live_draw_ms = ev_ts;
                                    }
                                    due
                                });
                            if paint_sync {
                                draw_active_now();
                            } else {
                                draw_active_raf();
                            }
                        }
                    }
                }
                DragAction::Create {
                    element_id,
                    start_wx,
                    start_wy,
                    ..
                } => {
                    let shift = ev.shift_key();
                    let alt = ev.alt_key();
                    let allow_bind = arrow_binding_enabled.try_get_untracked().unwrap_or(true);
                    let mut arrow_binding_hi: Option<Option<String>> = None;
                    notebook.update_untracked(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let cam = p.camera.clone();
                            let snap = p.snap_to_grid;
                            let gsize = p.grid_size;
                            let nb_sheet_idx = if p.is_notebook_mode() {
                                Some(
                                    p.notebook_sheet_index_at(start_wx, start_wy)
                                        .unwrap_or_else(|| p.notebook_nearest_sheet_index(start_wy)),
                                )
                            } else {
                                None
                            };
                            let is_arrow = p.elements.iter().any(|e| {
                                e.id == element_id && matches!(e.kind, ElementKind::Arrow { .. })
                            });
                            let arrow_snap_cand = if is_arrow && !alt && allow_bind {
                                let (raw_wx, raw_wy) = screen_to_world(&cam, sx, sy);
                                find_bindable_target(
                                    &p.elements,
                                    raw_wx,
                                    raw_wy,
                                    &element_id,
                                    cam.zoom,
                                )
                            } else {
                                None
                            };
                            if let Some(el) = p.elements.iter_mut().find(|e| e.id == element_id) {
                                match &mut el.kind {
                                    ElementKind::Freehand { .. } => {}
                                    ElementKind::Line { points } => {
                                        let (mut raw_wx, mut raw_wy) = screen_to_world(&cam, sx, sy);
                                        if let Some(sidx) = nb_sheet_idx {
                                            let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(sidx, raw_wx, raw_wy);
                                            raw_wx = cx;
                                            raw_wy = cy;
                                        }
                                        let wx = snap_coord(raw_wx, snap, gsize);
                                        let wy = snap_coord(raw_wy, snap, gsize);
                                        let mut dx = wx - start_wx;
                                        let mut dy = wy - start_wy;
                                        if shift {
                                            // Snap angle to 15-degree increments like Excalidraw
                                            let dist = dx.hypot(dy);
                                            let step = std::f64::consts::PI / 12.0;
                                            let ang = (dy.atan2(dx) / step).round() * step;
                                            dx = dist * ang.cos();
                                            dy = dist * ang.sin();
                                        }
                                        if points.len() >= 2 {
                                            points[1] = [dx, dy];
                                        }
                                        el.width = dx;
                                        el.height = dy;
                                    }
                                    ElementKind::Arrow {
                                        points,
                                        end_binding,
                                        ..
                                    } => {
                                        let (dx, dy) = if let Some(cand) = arrow_snap_cand {
                                            *end_binding = Some(ArrowBinding {
                                                element_id: cand.element_id.clone(),
                                                fixed_point: cand.fixed_point,
                                                gap: cand.gap,
                                            });
                                            arrow_binding_hi = Some(Some(cand.element_id));
                                            (cand.snap_x - el.x, cand.snap_y - el.y)
                                        } else {
                                            *end_binding = None;
                                            arrow_binding_hi = Some(None);
                                            let (mut raw_wx, mut raw_wy) = screen_to_world(&cam, sx, sy);
                                            if let Some(sidx) = nb_sheet_idx {
                                                let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(sidx, raw_wx, raw_wy);
                                                raw_wx = cx;
                                                raw_wy = cy;
                                            }
                                            let wx = snap_coord(raw_wx, snap, gsize);
                                            let wy = snap_coord(raw_wy, snap, gsize);
                                            let mut dx = wx - el.x;
                                            let mut dy = wy - el.y;
                                            if shift {
                                                let dist = dx.hypot(dy);
                                                let step = std::f64::consts::PI / 12.0;
                                                let ang = (dy.atan2(dx) / step).round() * step;
                                                dx = dist * ang.cos();
                                                dy = dist * ang.sin();
                                            }
                                            (dx, dy)
                                        };
                                        if points.len() >= 2 {
                                            points[1] = [dx, dy];
                                        }
                                        el.width = dx;
                                        el.height = dy;
                                    }
                                    _ => {
                                        let (mut raw_wx, mut raw_wy) = screen_to_world(&cam, sx, sy);
                                        if let Some(sidx) = nb_sheet_idx {
                                            let (cx, cy) = WhiteboardPage::clamp_to_notebook_sheet(sidx, raw_wx, raw_wy);
                                            raw_wx = cx;
                                            raw_wy = cy;
                                        }
                                        let wx = snap_coord(raw_wx, snap, gsize);
                                        let wy = snap_coord(raw_wy, snap, gsize);
                                        let mut dx = wx - start_wx;
                                        let mut dy = wy - start_wy;
                                        if shift {
                                            let m = dx.abs().max(dy.abs());
                                            dx = m * dx.signum();
                                            dy = m * dy.signum();
                                        }
                                        el.width = dx;
                                        el.height = dy;
                                    }
                                }
                            }
                        }
                    });
                    if let Some(hi) = arrow_binding_hi {
                        if let DragAction::Create {
                            binding_highlight, ..
                        } = &mut *drag_rc.borrow_mut()
                        {
                            *binding_highlight = hi;
                        }
                    }
                    redraw();
                }
                DragAction::EditLinearPoint {
                    element_id,
                    point_index,
                    ..
                } => {
                    let shift = ev.shift_key();
                    let alt = ev.alt_key();
                    let mut new_binding_hi: Option<String> = None;
                    notebook.update_untracked(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let cam = p.camera.clone();
                            let snap = p.snap_to_grid;
                            let gsize = p.grid_size;
                            let (raw_wx, raw_wy) = screen_to_world(&cam, sx, sy);
                            let is_arrow_endpoint = p
                                .elements
                                .iter()
                                .find(|e| e.id == element_id)
                                .map(|e| {
                                    if let ElementKind::Arrow { points, .. } = &e.kind {
                                        points.len() >= 2
                                            && (point_index == 0
                                                || point_index + 1 == points.len())
                                    } else {
                                        false
                                    }
                                })
                                .unwrap_or(false);
                            let snap_cand = if is_arrow_endpoint && !alt {
                                find_bindable_target(
                                    &p.elements,
                                    raw_wx,
                                    raw_wy,
                                    &element_id,
                                    cam.zoom,
                                )
                            } else {
                                None
                            };
                            if let Some(el) = p.elements.iter_mut().find(|e| e.id == element_id) {
                                if el.angle.abs() > 1e-4 {
                                    let (cx, cy) = el.center();
                                    let angle = el.angle;
                                    let (ox, oy) = (el.x, el.y);
                                    match &mut el.kind {
                                        ElementKind::Line { points }
                                        | ElementKind::Arrow { points, .. } => {
                                            for pt in points.iter_mut() {
                                                let (rx, ry) =
                                                    rotate_point(ox + pt[0], oy + pt[1], cx, cy, angle);
                                                pt[0] = rx - ox;
                                                pt[1] = ry - oy;
                                            }
                                        }
                                        _ => {}
                                    }
                                    el.angle = 0.0;
                                }
                                let (ox, oy) = (el.x, el.y);
                                match &mut el.kind {
                                    ElementKind::Line { points } => {
                                        if point_index < points.len() {
                                            let mut tx = snap_coord(raw_wx, snap, gsize);
                                            let mut ty = snap_coord(raw_wy, snap, gsize);
                                            if shift && points.len() == 2 {
                                                let other_idx = 1 - point_index;
                                                let ax = ox + points[other_idx][0];
                                                let ay = oy + points[other_idx][1];
                                                let dx = tx - ax;
                                                let dy = ty - ay;
                                                let dist = dx.hypot(dy);
                                                let step = std::f64::consts::PI / 12.0;
                                                let ang = (dy.atan2(dx) / step).round() * step;
                                                tx = ax + dist * ang.cos();
                                                ty = ay + dist * ang.sin();
                                            }
                                            points[point_index] = [tx - ox, ty - oy];
                                        }
                                    }
                                    ElementKind::Arrow {
                                        points,
                                        start_binding,
                                        end_binding,
                                        ..
                                    } => {
                                        if point_index < points.len() {
                                            let last_idx = points.len() - 1;
                                            let (tx, ty) = if let Some(cand) = snap_cand {
                                                let b = Some(ArrowBinding {
                                                    element_id: cand.element_id.clone(),
                                                    fixed_point: cand.fixed_point,
                                                    gap: cand.gap,
                                                });
                                                if point_index == 0 {
                                                    *start_binding = b;
                                                } else if point_index == last_idx {
                                                    *end_binding = b;
                                                }
                                                new_binding_hi = Some(cand.element_id);
                                                (cand.snap_x, cand.snap_y)
                                            } else {
                                                if point_index == 0 {
                                                    *start_binding = None;
                                                } else if point_index == last_idx {
                                                    *end_binding = None;
                                                }
                                                let mut tx = snap_coord(raw_wx, snap, gsize);
                                                let mut ty = snap_coord(raw_wy, snap, gsize);
                                                if shift && points.len() == 2 {
                                                    let other_idx = 1 - point_index;
                                                    let ax = ox + points[other_idx][0];
                                                    let ay = oy + points[other_idx][1];
                                                    let dx = tx - ax;
                                                    let dy = ty - ay;
                                                    let dist = dx.hypot(dy);
                                                    let step = std::f64::consts::PI / 12.0;
                                                    let ang = (dy.atan2(dx) / step).round() * step;
                                                    tx = ax + dist * ang.cos();
                                                    ty = ay + dist * ang.sin();
                                                }
                                                (tx, ty)
                                            };
                                            points[point_index] = [tx - ox, ty - oy];
                                        }
                                    }
                                    _ => {}
                                }
                                normalize_element_bounds(el);
                            }
                        }
                    });
                    if let DragAction::EditLinearPoint {
                        binding_highlight, ..
                    } = &mut *drag_rc.borrow_mut()
                    {
                        *binding_highlight = new_binding_hi;
                    }
                    redraw();
                }
                DragAction::Move {
                    start_wx,
                    start_wy,
                    originals,
                    ..
                } => {
                    let alt = ev.alt_key();
                    let mut new_pending_snap: Option<(String, bool, SnapBindingCandidate)> = None;
                    notebook.update_untracked(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let dx = raw_wx - start_wx;
                            let dy = raw_wy - start_wy;
                            let orig_map: HashMap<&str, (f64, f64)> = originals
                                .iter()
                                .map(|(id, ox, oy)| (id.as_str(), (*ox, *oy)))
                                .collect();
                            let mut moved_ids = HashSet::with_capacity(originals.len());
                            for el in &mut p.elements {
                                if let Some(&(ox, oy)) = orig_map.get(el.id.as_str()) {
                                    el.x = snap_coord(ox + dx, p.snap_to_grid, p.grid_size);
                                    el.y = snap_coord(oy + dy, p.snap_to_grid, p.grid_size);
                                    moved_ids.insert(el.id.clone());
                                }
                            }
                            update_bound_arrows(&mut p.elements, &moved_ids);
                            if originals.len() == 1 && !alt {
                                if let Some(moving_el) =
                                    p.elements.iter().find(|e| e.id == originals[0].0)
                                {
                                    new_pending_snap = find_arrow_endpoint_for_element(
                                        &p.elements,
                                        moving_el,
                                        p.camera.zoom,
                                    );
                                }
                            }
                        }
                    });
                    if let DragAction::Move {
                        pending_arrow_snap, ..
                    } = &mut *drag_rc.borrow_mut()
                    {
                        *pending_arrow_snap = new_pending_snap;
                    }
                    redraw();
                }
                DragAction::Resize {
                    handle,
                    start_wx,
                    start_wy,
                    originals,
                } => {
                    let keep_aspect = ev.shift_key();
                    notebook.update_untracked(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let dx = raw_wx - start_wx;
                            let dy = raw_wy - start_wy;
                            let mut moved_ids = HashSet::with_capacity(originals.len());
                            let active_crop_id = cropping_image_id.try_get_untracked().flatten();
                            if originals.len() > 1 {
                                let mut gx1 = f64::INFINITY;
                                let mut gy1 = f64::INFINITY;
                                let mut gx2 = f64::NEG_INFINITY;
                                let mut gy2 = f64::NEG_INFINITY;
                                for orig in &originals {
                                    let (x1, y1, x2, y2) = rotated_aabb(orig);
                                    gx1 = gx1.min(x1);
                                    gy1 = gy1.min(y1);
                                    gx2 = gx2.max(x2);
                                    gy2 = gy2.max(y2);
                                }
                                let lock_aspect =
                                    group_should_lock_aspect(&originals, handle, keep_aspect);
                                let pairs: Vec<(String, WhiteboardElement)> = originals
                                    .iter()
                                    .map(|o| (o.id.clone(), o.clone()))
                                    .collect();
                                let resized_group = apply_resize_to_group(
                                    &pairs,
                                    (gx1, gy1, gx2, gy2),
                                    handle,
                                    dx,
                                    dy,
                                    lock_aspect,
                                );
                                for (id, resized) in resized_group {
                                    if let Some(el) = p.elements.iter_mut().find(|e| e.id == id) {
                                        *el = resized;
                                        moved_ids.insert(id);
                                    }
                                }
                            } else {
                                for orig in &originals {
                                    if let Some(el) = p.elements.iter_mut().find(|e| e.id == orig.id) {
                                        *el = if active_crop_id.as_deref() == Some(orig.id.as_str()) {
                                            geometry::apply_crop_to_element(orig, handle, dx, dy)
                                        } else {
                                            let mut resized = apply_resize_to_element(
                                                orig,
                                                handle,
                                                dx,
                                                dy,
                                                keep_aspect,
                                            );
                                            if matches!(resized.kind, ElementKind::Text { .. }) {
                                                let (ox1, oy1, ox2, oy2) = orig.bounds();
                                                sync_text_element_bounds(&mut resized);
                                                match handle {
                                                    ResizeHandle::Se => {
                                                        resized.x = ox1;
                                                        resized.y = oy1;
                                                    }
                                                    ResizeHandle::Sw => {
                                                        resized.x = ox2 - resized.width;
                                                        resized.y = oy1;
                                                    }
                                                    ResizeHandle::Ne => {
                                                        resized.x = ox1;
                                                        resized.y = oy2 - resized.height;
                                                    }
                                                    ResizeHandle::Nw => {
                                                        resized.x = ox2 - resized.width;
                                                        resized.y = oy2 - resized.height;
                                                    }
                                                    ResizeHandle::W => {
                                                        resized.x = ox2 - resized.width;
                                                        resized.y = oy1;
                                                    }
                                                    ResizeHandle::E => {
                                                        resized.x = ox1;
                                                        resized.y = oy1;
                                                    }
                                                    _ => {}
                                                }
                                            }
                                            resized
                                        };
                                        moved_ids.insert(orig.id.clone());
                                    }
                                }
                            }
                            update_bound_arrows(&mut p.elements, &moved_ids);
                        }
                    });
                    redraw();
                }
                DragAction::Rotate {
                    cx,
                    cy,
                    start_angle,
                    originals,
                } => {
                    let snap_15 = ev.shift_key();
                    notebook.update_untracked(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let mut delta = (raw_wy - cy).atan2(raw_wx - cx) - start_angle;
                            if snap_15 {
                                let step = std::f64::consts::PI / 12.0;
                                delta = (delta / step).round() * step;
                            }
                            let mut moved_ids = HashSet::with_capacity(originals.len());
                            for (id, orig_a) in &originals {
                                if let Some(el) = p.elements.iter_mut().find(|e| &e.id == id) {
                                    el.angle = orig_a + delta;
                                    moved_ids.insert(id.clone());
                                }
                            }
                            update_bound_arrows(&mut p.elements, &moved_ids);
                        }
                    });
                    redraw();
                }
                DragAction::Marquee {
                    start_wx, start_wy, ..
                } => {
                    let _ = notebook.try_with_untracked(|nb| {
                        if let Some(p) = nb.active_page() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            *drag_rc.borrow_mut() = DragAction::Marquee {
                                start_wx,
                                start_wy,
                                curr_wx: raw_wx,
                                curr_wy: raw_wy,
                            };
                            let ids = elements_in_marquee(p, start_wx, start_wy, raw_wx, raw_wy);
                            let _ = selected_ids.try_set(ids);
                            redraw();
                        }
                    });
                }
                DragAction::Lasso {
                    mut points,
                    base_selection,
                    ..
                } => {
                    let _ = notebook.try_with_untracked(|nb| {
                        if let Some(p) = nb.active_page() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let min_d = (2.5 / p.camera.zoom.max(0.25)).clamp(1.0, 6.0);
                            if points
                                .last()
                                .map(|last| (raw_wx - last[0]).hypot(raw_wy - last[1]) >= min_d)
                                .unwrap_or(true)
                            {
                                points.push([raw_wx, raw_wy]);
                            }
                            let mut cands = elements_in_lasso(p, &points);
                            expand_group_selection(p, &mut cands);
                            *drag_rc.borrow_mut() = DragAction::Lasso {
                                points,
                                base_selection,
                                candidates: cands,
                            };
                            redraw();
                        }
                    });
                }
                DragAction::Laser => {
                    let _ = notebook.try_with_untracked(|nb| {
                        if let Some(p) = nb.active_page() {
                            let samples = extract_coalesced_samples(&ev, rect_left, rect_top);
                            let t_now = now_ms() as f64;
                            let sid = *laser_sid_rc.borrow();
                            let mut tr = laser_rc.borrow_mut();
                            for (ssx, ssy, _, _) in samples {
                                let (wx, wy) = screen_to_world(&p.camera, ssx, ssy);
                                if let Some(last) = tr.last() {
                                    if last.stroke_id == sid && (wx - last.x).hypot(wy - last.y) < 1.2 {
                                        continue;
                                    }
                                }
                                tr.push(TrailPoint { x: wx, y: wy, t: t_now, stroke_id: sid });
                            }
                            drop(tr);
                            draw_laser_raf();
                        }
                    });
                }
                DragAction::Erase { pushed_history, .. } => {
                    let emode = eraser_mode.try_get_untracked().unwrap_or_default();
                    let eradius = eraser_radius.try_get_untracked().unwrap_or(14.0);
                    let samples = erase_samples.unwrap_or_else(|| extract_coalesced_samples(&ev, rect_left, rect_top));
                    let t_now = now_ms() as f64;
                    let cam_opt = notebook
                        .try_with_untracked(|nb| nb.active_page().map(|p| p.camera.clone()))
                        .flatten();
                    let Some(cam) = cam_opt else {
                        return;
                    };

                    // Start a fresh stroke_id whenever a new erase drag begins so trails never bridge
                    let is_new_erase = last_erase_rc.borrow().is_none();
                    let sid = {
                        let mut s = eraser_sid_rc.borrow_mut();
                        if is_new_erase {
                            *s = s.wrapping_add(1);
                        }
                        *s
                    };

                    // Build continuous world-space sweep polyline + fast AABB
                    let mut sweep: Vec<(f64, f64)> = Vec::with_capacity(samples.len() + 1);
                    if let Some(prev) = *last_erase_rc.borrow() {
                        sweep.push(prev);
                    }
                    let mut sw_x1 = f64::INFINITY;
                    let mut sw_y1 = f64::INFINITY;
                    let mut sw_x2 = f64::NEG_INFINITY;
                    let mut sw_y2 = f64::NEG_INFINITY;
                    if let Some(&(px, py)) = sweep.first() {
                        sw_x1 = sw_x1.min(px);
                        sw_y1 = sw_y1.min(py);
                        sw_x2 = sw_x2.max(px);
                        sw_y2 = sw_y2.max(py);
                    }
                    {
                        let mut tr = eraser_rc.borrow_mut();
                        for (ssx, ssy, _, _) in &samples {
                            let (wx, wy) = screen_to_world(&cam, *ssx, *ssy);
                            sweep.push((wx, wy));
                            sw_x1 = sw_x1.min(wx);
                            sw_y1 = sw_y1.min(wy);
                            sw_x2 = sw_x2.max(wx);
                            sw_y2 = sw_y2.max(wy);
                            let skip_dup = tr.last().is_some_and(|last| {
                                last.stroke_id == sid && (wx - last.x).hypot(wy - last.y) < 1.2
                            });
                            if !skip_dup {
                                tr.push(TrailPoint { x: wx, y: wy, t: t_now, stroke_id: sid });
                            }
                        }
                    }
                    if let Some(&last_pt) = sweep.last() {
                        *last_erase_rc.borrow_mut() = Some(last_pt);
                    }

                    // Fast viewport + sweep AABB bounds to skip off-viewport and distant elements
                    let z = cam.zoom.max(0.05);
                    let pad = (eradius.max(14.0) / z.max(0.25)) + 16.0;
                    let vis_x1 = -cam.x / z - pad;
                    let vis_y1 = -cam.y / z - pad;
                    let vis_x2 = (rect_w - cam.x) / z + pad;
                    let vis_y2 = (rect_h - cam.y) / z + pad;
                    let qx1 = (sw_x1 - pad).max(vis_x1);
                    let qy1 = (sw_y1 - pad).max(vis_y1);
                    let qx2 = (sw_x2 + pad).min(vis_x2);
                    let qy2 = (sw_y2 + pad).min(vis_y2);

                    // Single-pass erase computation: compute hits/splits once so point-erase never
                    // runs erase_freehand_along_sweep twice per pointermove.
                    let mut stroke_hit_ids: HashSet<String> = HashSet::new();
                    let mut point_replacements: Vec<(usize, Vec<WhiteboardElement>)> = Vec::new();
                    let _ = notebook.try_with_untracked(|nb_cur| {
                        if let Some(p) = nb_cur.active_page() {
                            match emode {
                                EraserMode::Stroke => {
                                    for &(raw_wx, raw_wy) in &sweep {
                                        if let Some(el) = hit_test_erasable_page(p, raw_wx, raw_wy) {
                                            stroke_hit_ids.insert(el.id.clone());
                                        }
                                    }
                                }
                                EraserMode::Point => {
                                    let r = eradius / p.camera.zoom.max(0.25);
                                    for (idx, el) in p.elements.iter().enumerate() {
                                        if el.locked || is_eraser_protected(el) {
                                            continue;
                                        }
                                        let (ex1, ey1, ex2, ey2) = if el.angle.abs() <= 1e-4 {
                                            el.bounds()
                                        } else {
                                            rotated_aabb(el)
                                        };
                                        if ex2 < qx1 || ex1 > qx2 || ey2 < qy1 || ey1 > qy2 {
                                            continue;
                                        }
                                        if let Some(pieces) = erase_freehand_along_sweep(
                                            el,
                                            &sweep,
                                            r,
                                            &mut || next_uid("fh"),
                                        ) {
                                            point_replacements.push((idx, pieces));
                                        }
                                    }
                                }
                            }
                        }
                    });

                    let any_changed = !stroke_hit_ids.is_empty() || !point_replacements.is_empty();
                    if any_changed {
                        if !pushed_history {
                            push();
                            if let DragAction::Erase {
                                pushed_history: ref mut ph, ..
                            } = *drag_rc.borrow_mut()
                            {
                                *ph = true;
                            }
                        }
                        notebook.update_untracked(|nb| {
                            if let Some(p) = nb.active_page_mut() {
                                match emode {
                                    EraserMode::Stroke => {
                                        p.elements.retain(|e| {
                                            if stroke_hit_ids.contains(&e.id) {
                                                record_element_tombstone(&e.id, e.updated_at);
                                                false
                                            } else {
                                                true
                                            }
                                        });
                                    }
                                    EraserMode::Point => {
                                        let mut next_els = Vec::with_capacity(
                                            p.elements.len() + point_replacements.len(),
                                        );
                                        let mut rep_iter =
                                            point_replacements.drain(..).peekable();
                                        for (idx, el) in p.elements.drain(..).enumerate() {
                                            if rep_iter.peek().is_some_and(|(ri, _)| *ri == idx) {
                                                let (_, pieces) = rep_iter.next().unwrap();
                                                if !pieces.iter().any(|pc| pc.id == el.id) {
                                                    record_element_tombstone(&el.id, el.updated_at);
                                                }
                                                next_els.extend(pieces);
                                            } else {
                                                next_els.push(el);
                                            }
                                        }
                                        p.elements = next_els;
                                    }
                                }
                            }
                        });
                        scene_cache_sig.set_value(None);
                        eraser_rc.borrow_mut().clear();
                        *hover_rc.borrow_mut() = None;
                        paint_erasure();
                    } else {
                        draw_eraser_now();
                    }
                }
                DragAction::None => {}
            }
        }
    };

    type EraseBatch = (web_sys::PointerEvent, String, u32, Vec<PointerSample>);
    let erase_pending = Rc::new(RefCell::new(None::<EraseBatch>));
    let frame_pending = Rc::new(std::cell::Cell::new(false));
    let handle_pointer_move = Rc::new(handle_pointer_move);
    let flush_erase = {
        let drag = drag_state.clone();
        let stroke_id = eraser_stroke_id.clone();
        let handler = handle_pointer_move.clone();
        let unmounted = Arc::clone(&is_unmounted);
        move |(ev, page, sid, samples): EraseBatch| {
            let owns_erase = matches!(&*drag.borrow(), DragAction::Erase { pointer_id, .. } if *pointer_id == ev.pointer_id());
            if owns_erase && *stroke_id.borrow() == sid
                && !unmounted.load(std::sync::atomic::Ordering::Relaxed)
                && active_tool.try_get_untracked() == Some(WhiteboardTool::Eraser)
                && notebook.try_with_untracked(|nb| nb.active_page().is_some_and(|p| p.id == page)) == Some(true)
            {
                handler(ev, Some(samples));
            }
        }
    };
    let on_pointer_move = {
        let drag = drag_state.clone();
        let rect = cached_canvas_rect.clone();
        let stroke_id = eraser_stroke_id.clone();
        let pending = erase_pending.clone();
        let flush = flush_erase.clone();
        let stylus_act_move = Arc::clone(&dispatch_stylus_action);
        move |ev: web_sys::PointerEvent| {
            if is_stylus_pointer(&ev) {
                let mask = ev.buttons();
                let prev_mask = stylus_prev_buttons_mask.get_value();
                stylus_prev_buttons_mask.set_value(mask);
                let modal_open = pen_settings_open.try_get_untracked().unwrap_or(false);
                if modal_open
                    || !tablet_telemetry
                        .try_with_untracked(|t| t.any_pen_seen())
                        .unwrap_or(false)
                {
                    TabletTelemetry::record_pen_pointer(tablet_telemetry, &ev, now_ms(), modal_open);
                }
                let newly_pressed = (mask & 62) & !(prev_mask & 62);
                if newly_pressed != 0 && !modal_open {
                    if let Some(st) = stylus_settings.try_get_untracked() {
                        if let Some(mapped) = st.resolve_pointer_button_action(-1, newly_pressed) {
                            stylus_act_move(mapped, true);
                        }
                    }
                }
                if stylus_temp_prev_tool.get_value().is_some() && (mask & 62) == 0 {
                    stylus_act_move(StylusButtonAction::HoldToErase, false);
                }
            }
            let erase_pointer = match &*drag.borrow() {
                DragAction::Erase { pointer_id, .. } => Some(*pointer_id),
                _ => None,
            };
            let Some(pointer_id) = erase_pointer else {
                handle_pointer_move(ev, None);
                return;
            };
            if pointer_id != ev.pointer_id() { return; }
            let Some(canvas) = canvas_ref.get_untracked() else { return };
            let Some((left, top, _, _)) = measure_canvas_rect(&canvas, &rect) else { return };
            let Some(page) = notebook.try_with_untracked(|nb| nb.active_page().map(|p| p.id.clone())).flatten() else { return };
            let sid = *stroke_id.borrow();
            let batch = pending.borrow_mut().take();
            let mut samples = match batch {
                Some((last, previous, generation, samples))
                    if last.pointer_id() == ev.pointer_id() && previous == page && generation == sid => samples,
                _ => Vec::new(),
            };
            samples.extend(extract_coalesced_samples(&ev, left, top));
            *pending.borrow_mut() = Some((ev, page, sid, samples));
            if frame_pending.replace(true) { return; }
            let run = {
                let frame = frame_pending.clone();
                let pending = pending.clone();
                let flush = flush.clone();
                move || {
                    frame.set(false);
                    let batch = pending.borrow_mut().take();
                    if let Some(batch) = batch { flush(batch); }
                }
            };
            let cb = wasm_bindgen::closure::Closure::once_into_js(run.clone());
            if !web_sys::window().is_some_and(|win| win.request_animation_frame(cb.unchecked_ref()).is_ok()) {
                run();
            }
        }
    };

    // Canvas pointer up / cancel
    let finish_pointer = {
        let drag_rc = drag_state.clone();
        let active_fh_rc = active_freehand.clone();
        let tracker_rc = touch_tracker.clone();
        let last_erase_rc = last_erase_world.clone();
        let suppress_ctx_rc = suppress_next_context_menu.clone();
        let persist = persist_notebook.clone();
        let push = push_history;
        let redraw = schedule_redraw.clone();
        let hover_rc = hover_cursor.clone();
        let pending_cam_up = pending_camera.clone();
        let draw_hover_up = draw_hover_cursor_now.clone();
        let draw_laser_up = schedule_laser_overlay_draw.clone();
        let rect_up = cached_canvas_rect.clone();
        let eraser_up = eraser_trail.clone();
        let paint_commit = redraw_now.clone();
        let pending_paint = raf_pending.clone();
        let undo_on_two_finger = do_undo.clone();
        let hold_adj_orig_up = hold_adjust_orig.clone();
        let hold_adj_anchor_up = hold_adjust_anchor.clone();
        let clear_gen_up = overlay_clear_gen.clone();
        move |ev: web_sys::PointerEvent, is_cancel: bool| -> bool {
            let ev_pid = ev.pointer_id();
            if tracker_rc.borrow_mut().rejected_pointer_ids.remove(&ev_pid) {
                return false;
            }
            let ptype = ev.pointer_type();
            let ev_is_stylus = {
                let mut tr = tracker_rc.borrow_mut();
                tr.stylus_pointer_ids.remove(&ev_pid) || is_stylus_pointer_with_type(&ev, &ptype)
            };
            let ev_is_touch = ptype == "touch" && !ev_is_stylus;
            if matches!(&*drag_rc.borrow(), DragAction::Erase { pointer_id, .. } if *pointer_id != ev_pid) {
                tracker_rc.borrow_mut().pointers.remove(&ev_pid);
                return ev_is_stylus;
            }
            // Ignore stray palm/other-pointer lift or cancel while a different pointer is actively drawing
            if active_fh_rc
                .borrow()
                .as_ref()
                .is_some_and(|a| a.pointer_id != ev_pid)
            {
                let mut tr = tracker_rc.borrow_mut();
                tr.pointers.remove(&ev_pid);
                if matches!(tr.two_finger, TwoFingerState::PendingPair { .. }) {
                    tr.two_finger = if tr.has_active_touch() {
                        TwoFingerState::Draining
                    } else {
                        TwoFingerState::Idle
                    };
                }
                return ev_is_stylus;
            }
            cancel_cursor_idle_hide();
            let ts_up_now = now_ms();
            let up_screen_pos = canvas_ref.get_untracked().and_then(|c| {
                measure_canvas_rect(&c, &rect_up).map(|(rl, rt, _, _)| {
                    let (cx, cy) = pointer_client_xy(&ev);
                    (cx - rl, cy - rt)
                })
            });
            let cur_page_id = notebook
                .try_with_untracked(|nb| nb.active_page().map(|p| p.id.clone()))
                .flatten();

            let mut trigger_two_finger_undo = false;
            let mut consume_without_drag_commit = false;
            {
                let mut tr = tracker_rc.borrow_mut();
                let ts_up = ts_up_now;
                if ev_is_stylus {
                    tr.last_pen_ms = ts_up;
                    if matches!(tr.two_finger, TwoFingerState::PendingPair { .. }) {
                        tr.two_finger = if tr.has_active_touch() {
                            TwoFingerState::Draining
                        } else {
                            TwoFingerState::Idle
                        };
                    }
                }
                let prev_pos = tr.pointers.remove(&ev_pid).map(|(x, y, _)| (x, y));
                let has_pen_remaining = tr.pointers.values().any(|(_, _, t)| t == "pen");
                let remaining_touch = tr.touch_count();
                let recent_pen = has_pen_remaining
                    || ts_up.saturating_sub(tr.last_pen_ms) < POST_PEN_TOUCH_GUARD_MS;

                if ev_is_touch {
                    let state = std::mem::take(&mut tr.two_finger);
                    match state {
                        TwoFingerState::Idle => {
                            tr.two_finger = TwoFingerState::Idle;
                        }
                        TwoFingerState::PendingPair {
                            gesture_id,
                            page_id,
                            start_ms,
                            pts,
                            first_up_ms,
                            undo_enabled,
                        } => {
                            consume_without_drag_commit = true;
                            let is_palm_up = is_palm_touch_event(&ev);
                            let moved_up = is_palm_up
                                || pts
                                    .iter()
                                    .find(|&&(pid, _, _)| pid == ev_pid)
                                    .map(|&(_, sx0, sy0)| {
                                        let cur = up_screen_pos.or(prev_pos);
                                        cur.is_some_and(|(cx, cy)| {
                                            (cx - sx0).hypot(cy - sy0) > TWO_FINGER_TAP_SLOP_PX
                                        })
                                    })
                                    .unwrap_or(false);
                            let stale_page = cur_page_id.as_deref() != Some(page_id.as_str());
                            let timed_out = ts_up.saturating_sub(start_ms) > TWO_FINGER_TAP_MAX_MS
                                || ts_up.saturating_sub(tr.first_touch_ms) > TWO_FINGER_TAP_MAX_MS;
                            if is_cancel || recent_pen || moved_up || stale_page || timed_out {
                                tr.two_finger = if remaining_touch > 0 {
                                    TwoFingerState::Draining
                                } else {
                                    TwoFingerState::Idle
                                };
                            } else if remaining_touch == 1 {
                                tr.two_finger = TwoFingerState::PendingPair {
                                    gesture_id,
                                    page_id,
                                    start_ms,
                                    pts,
                                    first_up_ms: if first_up_ms == 0 { ts_up } else { first_up_ms },
                                    undo_enabled,
                                };
                            } else if remaining_touch == 0 {
                                let lifted_together = first_up_ms > 0
                                    && ts_up.saturating_sub(first_up_ms) <= TWO_FINGER_LIFT_GAP_MS;
                                tr.two_finger = TwoFingerState::Idle;
                                trigger_two_finger_undo = lifted_together
                                    && undo_enabled
                                    && two_finger_tap_undo.try_get_untracked().unwrap_or(false);
                            } else {
                                tr.two_finger = TwoFingerState::Draining;
                            }
                        }
                        TwoFingerState::CommittedNav { .. } => {
                            if remaining_touch > 0 {
                                tr.two_finger = TwoFingerState::Draining;
                            } else {
                                tr.two_finger = TwoFingerState::Idle;
                            }
                        }
                        TwoFingerState::Draining => {
                            consume_without_drag_commit = true;
                            tr.two_finger = if remaining_touch > 0 {
                                TwoFingerState::Draining
                            } else {
                                TwoFingerState::Idle
                            };
                        }
                    }
                }
            }
            if let Some(canvas) = canvas_ref.get_untracked() {
                let _ = canvas.release_pointer_capture(ev_pid);
            }
            if trigger_two_finger_undo {
                // PendingPair never wrote a camera frame, so Undo preserves the exact viewport.
                let _ = is_panning_ui.try_set(false);
                pan_cache_origin.set_value(None);
                *drag_rc.borrow_mut() = DragAction::None;
                undo_on_two_finger();
                redraw();
                return ev_is_stylus;
            }
            if consume_without_drag_commit {
                return ev_is_stylus;
            }
            if matches!(&*drag_rc.borrow(), DragAction::Pan { pointer_id, .. } if *pointer_id != ev_pid) {
                return ev_is_stylus;
            }
            *last_erase_rc.borrow_mut() = None;
            let action = drag_rc.borrow().clone();
            *drag_rc.borrow_mut() = DragAction::None;
            match action {
                DragAction::Freehand { .. } => {
                    is_drawing_freehand.set_value(false);
                    if let Some(h) = hold_shape_timer.get_value() {
                        if let Some(win) = web_sys::window() {
                            win.clear_timeout_with_handle(h);
                        }
                        hold_shape_timer.set_value(None);
                    }
                    let taken_active = active_fh_rc.borrow_mut().take();
                    // Hold-adjust session over: drop the adjust snapshots so the next
                    // stroke starts from a clean state.
                    *hold_adj_orig_up.borrow_mut() = None;
                    *hold_adj_anchor_up.borrow_mut() = None;
                    if let Some(active) = taken_active {
                        let convert_shape =
                            !is_cancel && draw_to_shape.try_get_untracked().unwrap_or(false);
                        let mut el = active.element;
                        let mut was_converted = active.hold_converted;
                        if !was_converted {
                            if convert_shape {
                                if let ElementKind::Freehand { ref points, .. } = el.kind {
                                    if let Some((new_kind, nx, ny, nw, nh)) =
                                        try_recognize_drawn_shape(el.x, el.y, points)
                                    {
                                        el.kind = new_kind;
                                        el.x = nx;
                                        el.y = ny;
                                        el.width = nw;
                                        el.height = nh;
                                        was_converted = true;
                                    }
                                }
                            }
                        }
                        normalize_element_bounds(&mut el);
                        let ts = now_ms();
                        el.updated_at = ts;
                        if !was_converted {
                            renderer::preseed_freehand_outline_cache(&el);
                        }

                        // OneNote-style "Scribble to erase" with 2-step HistoryStack commit:
                        // State 0 (already pushed above) = original drawings without scribble
                        // State 1 (pushed below) = original drawings + scribble stroke
                        // State 2 (current) = overlapped drawn elements & scribble removed
                        // => 1st Undo restores scribble + erased drawings; 2nd Undo removes scribble.
                        let scribble_targets: HashSet<String> = if !is_cancel
                            && !was_converted
                            && scribble_to_erase.try_get_untracked().unwrap_or(true)
                        {
                            let is_scribble = match &el.kind {
                                ElementKind::Freehand { points, .. } => {
                                    is_scribble_erase_gesture(points)
                                }
                                _ => false,
                            };
                            if is_scribble {
                                notebook
                                    .try_with_untracked(|nb| {
                                        nb.active_page()
                                            .map(|p| find_scribble_erase_targets(p, &el))
                                            .unwrap_or_default()
                                    })
                                    .unwrap_or_default()
                            } else {
                                HashSet::new()
                            }
                        } else {
                            HashSet::new()
                        };

                        if !scribble_targets.is_empty() {
                            push();
                            let scribble_id = el.id.clone();
                            notebook.update_untracked(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.elements.push(el);
                                    p.updated_at = ts;
                                    nb.updated_at = ts;
                                }
                            });
                            // Step 2 snapshot: State 1 (original drawings + scribble stroke)
                            push();
                            notebook.update_untracked(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.elements.retain(|e| {
                                        let keep = e.id != scribble_id
                                            && !scribble_targets.contains(&e.id);
                                        if !keep {
                                            record_element_tombstone(&e.id, e.updated_at);
                                        }
                                        keep
                                    });
                                    p.updated_at = ts;
                                    nb.updated_at = ts;
                                }
                            });
                            let _ = selected_ids.try_update(|sel| {
                                sel.retain(|id| !scribble_targets.contains(id));
                            });
                            scene_cache_sig.set_value(None);
                            eraser_up.borrow_mut().clear();
                            *hover_rc.borrow_mut() = None;
                            paint_commit();
                            let _ = notebook.try_with_untracked(|nb| persist(nb));
                        } else if !was_converted {
                            // Zero-lag O(1) commit: stamp the finalized stroke directly onto both
                            // the main canvas and the valid scene_cache bitmap BEFORE clearing
                            // the overlay so pointerup never flickers or triggers a full redraw.
                            let surface = canvas_ref.get_untracked().and_then(|canvas| {
                                let (_, _, w, h) = measure_canvas_rect(&canvas, &rect_up)?;
                                let dpr = canvas_dpr_for_size(w, h);
                                (!*pending_paint.borrow()
                                    && canvas.width() == (w * dpr).round().max(1.0) as u32
                                    && canvas.height() == (h * dpr).round().max(1.0) as u32)
                                    .then_some((canvas, dpr))
                            });
                            let dark = is_dark.try_get_untracked().unwrap_or(false);
                            let mut did_update = false;
                            notebook.update_untracked(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    let top_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                    if el.z_index <= top_z {
                                        el.z_index = top_z + 1;
                                    }
                                    if let Some((main_canvas, dpr)) = surface.as_ref() {
                                        let dpr = *dpr;
                                        render_single_element_overlay(
                                            main_canvas,
                                            p,
                                            &el,
                                            dpr,
                                            None,
                                            dark,
                                        );
                                        stamp_element_on_static_cache(
                                            p,
                                            &el,
                                            main_canvas.width(),
                                            main_canvas.height(),
                                            dpr,
                                            dark,
                                        );
                                        let cur_sig = (
                                            p.id.clone(),
                                            (p.camera.x * 100.0).round() as i64,
                                            (p.camera.y * 100.0).round() as i64,
                                            (p.camera.zoom * 1000.0).round() as i64,
                                            main_canvas.width(),
                                            main_canvas.height(),
                                            dark,
                                        );
                                        if scene_cache_sig.get_value().as_ref() == Some(&cur_sig) {
                                            pan_cache_canvas.with_value(|cache_opt| {
                                                if let Some(cache) = cache_opt.as_ref() {
                                                    render_single_element_overlay(
                                                        cache, p, &el, dpr, None, dark,
                                                    );
                                                }
                                            });
                                        } else {
                                            scene_cache_sig.set_value(None);
                                        }
                                    }
                                    record_added_history(&el, &p.elements, &p.id);
                                    let committed_id = el.id.clone();
                                    p.elements.push(el);
                                    p.updated_at = ts;
                                    nb.updated_at = ts;
                                    let _ = last_written_element_id.try_set(Some(committed_id));
                                    did_update = true;
                                }
                            });
                            if did_update && surface.is_none() {
                                scene_cache_sig.set_value(None);
                                *hover_rc.borrow_mut() = None;
                                paint_commit();
                            }
                            if let Some(ov) = overlay_canvas_ref.get_untracked() {
                                // Defer clearing the desynchronized overlay by one animation frame
                                // so it stays visible until the stamped main canvas commits (no blink).
                                let gen = clear_gen_up.get();
                                let gen_cb = clear_gen_up.clone();
                                let active_cb = active_fh_rc.clone();
                                let ov_cb = ov.clone();
                                let clear_cb = Closure::once_into_js(move || {
                                    if gen_cb.get() == gen && active_cb.borrow().is_none() {
                                        clear_overlay_canvas(&ov_cb);
                                    }
                                });
                                let scheduled = web_sys::window().is_some_and(|win| {
                                    win.request_animation_frame(clear_cb.unchecked_ref()).is_ok()
                                });
                                if !scheduled {
                                    clear_overlay_canvas(&ov);
                                }
                            }
                            hide_dom_cursor(&cursor_dom_ref);
                            *hover_rc.borrow_mut() = None;
                            if did_update {
                                let _ = notebook.try_with_untracked(|nb| persist(nb));
                            }
                        } else {
                            push();
                            if let Some(ov) = overlay_canvas_ref.get_untracked() {
                                clear_overlay_canvas(&ov);
                            }
                            hide_dom_cursor(&cursor_dom_ref);
                            *hover_rc.borrow_mut() = None;
                            let mut did_update = false;
                            let committed_id = el.id.clone();
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.elements.push(el);
                                    p.updated_at = ts;
                                    nb.updated_at = ts;
                                    did_update = true;
                                }
                            });
                            if did_update {
                                let _ = last_written_element_id.try_set(Some(committed_id));
                                let _ = notebook.try_with_untracked(|nb| persist(nb));
                            }
                            redraw();
                        }
                        if !selected_ids.try_get_untracked().unwrap_or_default().is_empty() {
                            let _ = selected_ids.try_set(HashSet::new());
                        }
                    }
                    if let Some((ux, uy)) = up_screen_pos {
                        last_stroke_end.set_value(Some((ux, uy, ts_up_now)));
                    }
                }
                DragAction::Pan {
                    is_right_button,
                    moved,
                    ..
                } => {
                    flush_pending_camera(&pending_cam_up, notebook, live_zoom_pct);
                    let _ = is_panning_ui.try_set(false);
                    pan_cache_origin.set_value(None);
                    scene_cache_sig.set_value(None);
                    if is_right_button && moved {
                        *suppress_ctx_rc.borrow_mut() = true;
                    }
                    if moved || !is_right_button {
                        let _ = notebook.try_update(|_| {});
                        redraw();
                    } else {
                        draw_hover_up();
                    }
                }
                DragAction::Pinch { .. } => {
                    flush_pending_camera(&pending_cam_up, notebook, live_zoom_pct);
                    pan_cache_origin.set_value(None);
                    scene_cache_sig.set_value(None);
                    let _ = notebook.try_update(|_| {});
                    redraw();
                }
                DragAction::Create { element_id, .. } => {
                    *hover_rc.borrow_mut() = None;
                    hide_dom_cursor(&cursor_dom_ref);
                    if let Some((ux, uy)) = up_screen_pos {
                        last_stroke_end.set_value(Some((ux, uy, ts_up_now)));
                    }
                    let _ = last_written_element_id.try_set(Some(element_id.clone()));
                    let curr_tool = active_tool.try_get_untracked().unwrap_or_default();
                    let convert_shape = matches!(curr_tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter)
                        && draw_to_shape.try_get_untracked().unwrap_or(false);
                    let mut did_update = false;
                    let mut open_editor: Option<TextEditState> = None;
                    let dark_now = is_dark.try_get_untracked().unwrap_or(false);
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let cam = p.camera.clone();
                            if let Some(el) = p.elements.iter_mut().find(|e| e.id == element_id) {
                                if convert_shape {
                                    if let ElementKind::Freehand { ref points, .. } = el.kind {
                                        if let Some((new_kind, nx, ny, nw, nh)) =
                                            try_recognize_drawn_shape(el.x, el.y, points)
                                        {
                                            el.kind = new_kind;
                                            el.x = nx;
                                            el.y = ny;
                                            el.width = nw;
                                            el.height = nh;
                                        }
                                    }
                                }
                                normalize_element_bounds(el);
                                match &mut el.kind {
                                    ElementKind::Text {
                                        font_size,
                                        font_family,
                                        align,
                                        wrap_width,
                                        ..
                                    } => {
                                        if el.width >= 36.0 {
                                            let w = el.width.max(80.0);
                                            *wrap_width = Some(w);
                                            el.width = w;
                                            el.height = el.height.max(*font_size * 1.4);
                                        } else {
                                            *wrap_width = None;
                                            el.width = (*font_size * 1.6).max(24.0);
                                            el.height = *font_size * 1.35;
                                        }
                                        let (esx, esy) = world_to_screen(&cam, el.x, el.y);
                                        open_editor = Some(TextEditState {
                                            element_id: el.id.clone(),
                                            text: String::new(),
                                            screen_x: esx,
                                            screen_y: esy,
                                            width: (el.width * cam.zoom).max(24.0),
                                            height: (el.height * cam.zoom)
                                                .max(*font_size * 1.35 * cam.zoom),
                                            font_size: *font_size * cam.zoom,
                                            font_family: *font_family,
                                            align: *align,
                                            color: renderer::resolve_theme_stroke(
                                                &el.style.stroke_color,
                                                dark_now,
                                            ),
                                            wrap_width: wrap_width.map(|w| w * cam.zoom),
                                            is_sticky: false,
                                        });
                                    }
                                    ElementKind::StickyNote {
                                        font_size,
                                        font_family,
                                        align,
                                        ..
                                    } => {
                                        if el.width < 80.0 && el.height < 80.0 {
                                            el.width = 220.0;
                                            el.height = 220.0;
                                        } else {
                                            el.width = el.width.max(140.0);
                                            el.height = el.height.max(120.0);
                                        }
                                        let (esx, esy) =
                                            world_to_screen(&cam, el.x + 16.0, el.y + 16.0);
                                        open_editor = Some(TextEditState {
                                            element_id: el.id.clone(),
                                            text: String::new(),
                                            screen_x: esx,
                                            screen_y: esy,
                                            width: ((el.width - 32.0) * cam.zoom).max(100.0),
                                            height: ((el.height - 32.0) * cam.zoom).max(80.0),
                                            font_size: *font_size * cam.zoom,
                                            font_family: *font_family,
                                            align: *align,
                                            color: "#1e1e1e".to_string(),
                                            wrap_width: Some(((el.width - 32.0) * cam.zoom).max(100.0)),
                                            is_sticky: true,
                                        });
                                    }
                                    ElementKind::Frame { .. } => {
                                        if el.width < 24.0 && el.height < 24.0 {
                                            el.width = 320.0;
                                            el.height = 240.0;
                                        }
                                    }
                                    _ => {
                                        if el.width.abs() < 4.0 && el.height.abs() < 4.0 {
                                            if !matches!(el.kind, ElementKind::Freehand { .. }) {
                                                el.width = 120.0;
                                                el.height = 80.0;
                                            }
                                        }
                                    }
                                }
                                el.updated_at = now_ms();
                            }
                            p.updated_at = now_ms();
                            nb.updated_at = p.updated_at;
                            did_update = true;
                        }
                    });
                    if did_update {
                        let _ = notebook.try_with_untracked(|nb| persist(nb));
                    }
                    if let Some(ed) = open_editor {
                        let _ = editing_text.try_set(Some(ed));
                    }
                    let locked = tool_locked.try_get_untracked().unwrap_or(false);
                    if matches!(curr_tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter) {
                        let _ = selected_ids.try_set(HashSet::new());
                    } else if !locked {
                        let mut sel = HashSet::new();
                        sel.insert(element_id);
                        let _ = selected_ids.try_set(sel);
                        let _ = active_tool.try_set(WhiteboardTool::Select);
                    } else {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                }
                DragAction::Move {
                    originals,
                    pending_arrow_snap,
                    ..
                } => {
                    let mut did_update = false;
                    let move_ts = now_ms();
                    let moved_ids: HashSet<String> =
                        originals.iter().map(|(id, _, _)| id.clone()).collect();
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            for el in &mut p.elements {
                                let is_moved = moved_ids.contains(&el.id);
                                let is_bound_arrow = matches!(
                                    &el.kind,
                                    ElementKind::Arrow {
                                        start_binding,
                                        end_binding,
                                        ..
                                    } if start_binding
                                        .as_ref()
                                        .is_some_and(|b| moved_ids.contains(&b.element_id))
                                        || end_binding
                                            .as_ref()
                                            .is_some_and(|b| moved_ids.contains(&b.element_id))
                                );
                                if is_moved || is_bound_arrow {
                                    el.updated_at = move_ts;
                                }
                            }
                            if let Some((arrow_id, is_start, cand)) = pending_arrow_snap {
                                if let Some(arrow) =
                                    p.elements.iter_mut().find(|e| e.id == arrow_id)
                                {
                                    if arrow.angle.abs() > 1e-4 {
                                        let (cx, cy) = arrow.center();
                                        let angle = arrow.angle;
                                        let (ox, oy) = (arrow.x, arrow.y);
                                        if let ElementKind::Arrow { points, .. } = &mut arrow.kind {
                                            for pt in points.iter_mut() {
                                                let (rx, ry) = rotate_point(
                                                    ox + pt[0],
                                                    oy + pt[1],
                                                    cx,
                                                    cy,
                                                    angle,
                                                );
                                                pt[0] = rx - ox;
                                                pt[1] = ry - oy;
                                            }
                                        }
                                        arrow.angle = 0.0;
                                    }
                                    let (ox, oy) = (arrow.x, arrow.y);
                                    if let ElementKind::Arrow {
                                        points,
                                        start_binding,
                                        end_binding,
                                        ..
                                    } = &mut arrow.kind
                                    {
                                        if points.len() >= 2 {
                                            let idx = if is_start { 0 } else { points.len() - 1 };
                                            points[idx] = [cand.snap_x - ox, cand.snap_y - oy];
                                            let b = Some(ArrowBinding {
                                                element_id: cand.element_id,
                                                fixed_point: cand.fixed_point,
                                                gap: cand.gap,
                                            });
                                            if is_start {
                                                *start_binding = b;
                                            } else {
                                                *end_binding = b;
                                            }
                                        }
                                    }
                                    normalize_element_bounds(arrow);
                                }
                            }
                            p.updated_at = now_ms();
                            nb.updated_at = p.updated_at;
                            did_update = true;
                        }
                    });
                    if did_update {
                        let _ = notebook.try_with_untracked(|nb| persist(nb));
                    }
                    redraw();
                }
                DragAction::EditLinearPoint { .. }
                | DragAction::Resize { .. }
                | DragAction::Rotate { .. } => {
                    let mut did_update = false;
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            p.updated_at = now_ms();
                            nb.updated_at = p.updated_at;
                            did_update = true;
                        }
                    });
                    if did_update {
                        let _ = notebook.try_with_untracked(|nb| persist(nb));
                    }
                }
                DragAction::Erase { pushed_history, .. } => {
                    eraser_up.borrow_mut().clear();
                    if let Some(ov) = overlay_canvas_ref.get_untracked() {
                        clear_overlay_canvas(&ov);
                    }
                    *hover_rc.borrow_mut() = None;
                    hide_dom_cursor(&cursor_dom_ref);
                    if let Some((ux, uy)) = up_screen_pos {
                        last_stroke_end.set_value(Some((ux, uy, ts_up_now)));
                    }
                    if pushed_history {
                        let mut did_update = false;
                        let _ = notebook.try_update(|nb| {
                            if let Some(p) = nb.active_page_mut() {
                                p.updated_at = now_ms();
                                nb.updated_at = p.updated_at;
                                did_update = true;
                            }
                        });
                        if did_update {
                            let _ = notebook.try_with_untracked(|nb| persist(nb));
                        }
                    }
                }
                DragAction::Lasso {
                    mut base_selection,
                    candidates,
                    ..
                } => {
                    base_selection.extend(candidates);
                    let _ = selected_ids.try_set(base_selection);
                    redraw();
                }
                DragAction::Marquee { .. } => {
                    redraw();
                }
                DragAction::Laser => {
                    *hover_rc.borrow_mut() = None;
                    hide_dom_cursor(&cursor_dom_ref);
                    if let Some((ux, uy)) = up_screen_pos {
                        last_stroke_end.set_value(Some((ux, uy, ts_up_now)));
                    }
                    draw_laser_up();
                }
                _ => {}
            }
            ev_is_stylus
        }
    };
    let take_erase_batch = move |pid: i32| {
        let owns_batch = erase_pending.borrow().as_ref().is_some_and(|(last, _, _, _)| last.pointer_id() == pid);
        if owns_batch { erase_pending.borrow_mut().take() } else { None }
    };
    let on_pointer_up = {
        let f = finish_pointer.clone();
        let take = take_erase_batch.clone();
        let stylus_act_up = Arc::clone(&dispatch_stylus_action);
        move |ev: web_sys::PointerEvent| {
            if let Some(batch) = take(ev.pointer_id()) { flush_erase(batch); }
            let was_stylus = f(ev, false);
            if was_stylus && stylus_temp_prev_tool.get_value().is_some() {
                stylus_act_up(StylusButtonAction::HoldToErase, false);
            }
        }
    };
    let on_pointer_cancel = {
        let stylus_act_cancel = Arc::clone(&dispatch_stylus_action);
        move |ev: web_sys::PointerEvent| {
            take_erase_batch(ev.pointer_id());
            let was_stylus = finish_pointer(ev, true);
            if was_stylus && stylus_temp_prev_tool.get_value().is_some() {
                stylus_act_cancel(StylusButtonAction::HoldToErase, false);
            }
        }
    };
    let on_lost_pointer_capture = {
        let cancel = on_pointer_cancel.clone();
        let drag = drag_state.clone();
        move |ev: web_sys::PointerEvent| {
            let pid = ev.pointer_id();
            let should_cancel = matches!(
                &*drag.borrow(),
                DragAction::Erase { pointer_id, .. } | DragAction::Pan { pointer_id, .. }
                    if *pointer_id == pid
            ) || matches!(&*drag.borrow(), DragAction::Pinch { .. });
            if should_cancel {
                cancel(ev);
            }
        }
    };

    // Double-click to edit existing text element (or create text on blank canvas)
    let on_dblclick = move |ev: web_sys::MouseEvent| {
        let cur_tool = active_tool
            .try_get_untracked()
            .unwrap_or(WhiteboardTool::Select);
        if matches!(
            cur_tool,
            WhiteboardTool::Pencil
                | WhiteboardTool::Highlighter
                | WhiteboardTool::Eraser
                | WhiteboardTool::Laser
                | WhiteboardTool::BucketFill
                | WhiteboardTool::Hand
        ) {
            return;
        }
        let Some(nb) = notebook.try_get_untracked() else {
            return;
        };
        if nb.view_mode {
            return;
        }
        let Some(canvas) = canvas_ref.get_untracked() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let sx = ev.client_x() as f64 - rect.left();
        let sy = ev.client_y() as f64 - rect.top();
        let Some(page) = nb.active_page() else {
            return;
        };
        let (wx, wy) = screen_to_world(&page.camera, sx, sy);
        if let Some(hit) = hit_test_page(page, wx, wy) {
            if !hit.locked {
                match &hit.kind {
                    ElementKind::Image { .. } => {
                        let cur_crop = cropping_image_id.try_get_untracked().flatten();
                        let next_crop = if cur_crop.as_deref() == Some(hit.id.as_str()) {
                            None
                        } else {
                            let mut sel = HashSet::new();
                            sel.insert(hit.id.clone());
                            let _ = selected_ids.try_set(sel);
                            let _ = active_tool.try_set(WhiteboardTool::Select);
                            Some(hit.id.clone())
                        };
                        let _ = cropping_image_id.try_set(next_crop);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    }
                    ElementKind::Text {
                        text,
                        font_size,
                        font_family,
                        align,
                        wrap_width,
                    } => {
                        let (esx, esy) = world_to_screen(&page.camera, hit.x, hit.y);
                        let _ = editing_text.try_set(Some(TextEditState {
                            element_id: hit.id.clone(),
                            text: text.clone(),
                            screen_x: esx,
                            screen_y: esy,
                            width: (hit.width * page.camera.zoom).max(24.0),
                            height: (hit.height * page.camera.zoom)
                                .max(font_size * 1.35 * page.camera.zoom),
                            font_size: font_size * page.camera.zoom,
                            font_family: *font_family,
                            align: *align,
                            color: renderer::resolve_theme_stroke(
                                &hit.style.stroke_color,
                                is_dark.try_get_untracked().unwrap_or(false),
                            ),
                            wrap_width: wrap_width.map(|w| w * page.camera.zoom),
                            is_sticky: false,
                        }));
                    }
                    ElementKind::StickyNote {
                        text,
                        font_size,
                        font_family,
                        align,
                    } => {
                        let (esx, esy) =
                            world_to_screen(&page.camera, hit.x + 16.0, hit.y + 16.0);
                        let w_px = ((hit.width - 32.0) * page.camera.zoom).max(100.0);
                        let _ = editing_text.try_set(Some(TextEditState {
                            element_id: hit.id.clone(),
                            text: text.clone(),
                            screen_x: esx,
                            screen_y: esy,
                            width: w_px,
                            height: ((hit.height - 32.0) * page.camera.zoom).max(80.0),
                            font_size: font_size * page.camera.zoom,
                            font_family: *font_family,
                            align: *align,
                            color: "#1e1e1e".to_string(),
                            wrap_width: Some(w_px),
                            is_sticky: true,
                        }));
                    }
                    ElementKind::Frame { label, .. } => {
                        let (esx, esy) = world_to_screen(&page.camera, hit.x + 4.0, hit.y - 24.0);
                        let _ = editing_text.try_set(Some(TextEditState {
                            element_id: hit.id.clone(),
                            text: label.clone(),
                            screen_x: esx,
                            screen_y: esy,
                            width: 180.0,
                            height: 24.0,
                            font_size: 13.0,
                            font_family: FontFamily::Sans,
                            align: TextAlign::Left,
                            color: if is_dark.try_get_untracked().unwrap_or(false) {
                                "#e2e8f0".to_string()
                            } else {
                                "#0f172a".to_string()
                            },
                            wrap_width: None,
                            is_sticky: false,
                        }));
                    }
                    _ => {}
                }
            }
        }
    };

    // Smooth cursor-centered wheel zoom & trackpad two-finger pan (rAF camera-state coalesced)
    let on_wheel = {
        let redraw = schedule_redraw.clone();
        let rect_rc = cached_canvas_rect.clone();
        let pending_cam_w = pending_camera.clone();
        let unmounted_w = Arc::clone(&is_unmounted);
        let wheel_sync_cb: Rc<Closure<dyn FnMut()>> = Rc::new(Closure::new(move || {
            wheel_sync_timer.set_value(None);
            pan_cache_origin.set_value(None);
            scene_cache_sig.set_value(None);
            if unmounted_w.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let _ = notebook.try_update(|_| {});
        }));
        move |ev: web_sys::WheelEvent| {
            ev.prevent_default();
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let Some((rect_left, rect_top, vw, vh)) = measure_canvas_rect(&canvas, &rect_rc) else {
                return;
            };
            let sx = ev.client_x() as f64 - rect_left;
            let sy = ev.client_y() as f64 - rect_top;
            let dx = ev.delta_x();
            let dy = ev.delta_y();

            let page_info = notebook
                .try_with_untracked(|nb| {
                    nb.active_page().map(|p| {
                        (
                            p.id.clone(),
                            p.camera.x,
                            p.camera.y,
                            p.camera.zoom,
                            p.is_notebook_mode(),
                            p.notebook_total_height(),
                        )
                    })
                })
                .flatten();
            if let Some((page_id, base_x, base_y, base_z, is_nb, nb_total_h)) = page_info {
                let (mut cx, mut cy, mut cz) = pending_cam_w
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|u| u.page_id == page_id)
                    .map(|u| (u.x, u.y, u.zoom))
                    .unwrap_or((base_x, base_y, base_z));
                let zoom_gesture = if is_nb {
                    ev.ctrl_key() || ev.meta_key()
                } else {
                    ev.ctrl_key() || ev.meta_key() || dx.abs() < 0.01
                };
                if zoom_gesture {
                    let step = (-dy * 0.0022).clamp(-0.22, 0.22);
                    let factor = step.exp();
                    let min_z = if is_nb { notebook_min_zoom(vw, vh) } else { 0.1 };
                    let new_z = (cz * factor).clamp(min_z, 6.0);
                    let ratio = new_z / cz;
                    cx = sx - (sx - cx) * ratio;
                    cy = sy - (sy - cy) * ratio;
                    cz = new_z;
                    if is_nb {
                        let (nx, ny, nz) = clamp_notebook_camera(cx, cy, cz, vw, vh, nb_total_h);
                        cx = nx;
                        cy = ny;
                        cz = nz;
                    }
                } else {
                    cx -= dx;
                    cy -= dy;
                    if is_nb {
                        let (nx, ny, nz) = clamp_notebook_camera(cx, cy, cz, vw, vh, nb_total_h);
                        cx = nx;
                        cy = ny;
                        cz = nz;
                    }
                }
                if is_nb {
                    if pan_cache_origin.get_value().is_none() {
                        let dark = is_dark.try_get_untracked().unwrap_or(false);
                        let want_sig = (
                            page_id.clone(),
                            (base_x * 100.0).round() as i64,
                            (base_y * 100.0).round() as i64,
                            (base_z * 1000.0).round() as i64,
                            canvas.width(),
                            canvas.height(),
                            dark,
                        );
                        if scene_cache_sig.get_value().as_ref() != Some(&want_sig) {
                            pan_cache_canvas.update_value(|cache| {
                                snapshot_canvas_to_cache(&canvas, cache);
                            });
                            scene_cache_sig.set_value(Some(want_sig));
                        }
                        pan_cache_origin.set_value(Some((base_x, base_y, base_z)));
                    }
                } else {
                    pan_cache_origin.set_value(None);
                    scene_cache_sig.set_value(None);
                }
                *pending_cam_w.lock().unwrap() = Some(PendingCameraUpdate {
                    page_id,
                    owner: CameraUpdateOwner::Wheel,
                    x: cx,
                    y: cy,
                    zoom: cz,
                });
            }
            redraw();
            if let Some(win) = web_sys::window() {
                if let Some(prev) = wheel_sync_timer.get_value() {
                    win.clear_timeout_with_handle(prev);
                }
                if let Ok(handle) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    wheel_sync_cb.as_ref().as_ref().unchecked_ref(),
                    180,
                ) {
                    wheel_sync_timer.set_value(Some(handle));
                }
            }
        }
    };

    // Image insertion (supports selecting multiple images at once)
    let on_image_selected = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move |ev: web_sys::Event| {
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            let Some(files) = input.files() else {
                return;
            };
            let mut picked: Vec<web_sys::File> = Vec::new();
            for i in 0..files.length() {
                if let Some(f) = files.get(i) {
                    picked.push(f);
                }
            }
            input.set_value("");
            if picked.is_empty() {
                return;
            }
            let persist_inner = persist.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let mut prepared: Vec<(String, String, u32, u32, f64, f64)> = Vec::new();
                for file in picked {
                    let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                        continue;
                    };
                    let bytes = js_sys::Uint8Array::new(&ab).to_vec();
                    let mime = {
                        let t = file.type_();
                        if t.is_empty() {
                            "image/png".to_string()
                        } else {
                            t
                        }
                    };
                    let data_url = encode_bytes_to_data_url(&mime, &bytes);
                    let asset_id = compute_wb_asset_id("img", &bytes);
                    cache_wb_asset_bytes(&asset_id, &mime, bytes);
                    let (nat_w, nat_h) = measure_image_data_url(&data_url)
                        .await
                        .unwrap_or((320, 220));
                    let disp_w = (nat_w as f64).clamp(120.0, 560.0);
                    let disp_h = if nat_w > 0 {
                        (disp_w * (nat_h as f64 / nat_w as f64)).max(40.0)
                    } else {
                        220.0
                    };
                    prepared.push((data_url, asset_id, nat_w, nat_h, disp_w, disp_h));
                }
                if prepared.is_empty() {
                    return;
                }

                push();
                let ts = now_ms();
                let mut inserted_ids: Vec<String> = Vec::with_capacity(prepared.len());
                let mut preload_urls: Vec<String> = Vec::with_capacity(prepared.len());
                let mut updated_nb = None;
                let _ = notebook.try_update(|nb| {
                    if let Some(p) = nb.active_page_mut() {
                        let mut next_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                        for (idx, (data_url, asset_id, nat_w, nat_h, disp_w, disp_h)) in
                            prepared.into_iter().enumerate()
                        {
                            let id = next_uid("img");
                            let offset = (idx as f64) * 28.0;
                            let (wx, wy) =
                                screen_to_world(&p.camera, 280.0 + offset, 180.0 + offset);
                            next_z += 1;
                            p.elements.push(WhiteboardElement {
                                id: id.clone(),
                                x: wx,
                                y: wy,
                                width: disp_w,
                                height: disp_h,
                                angle: 0.0,
                                seed: ((ts as u32).wrapping_add(idx as u32)).max(1),
                                style: ElementStyle::default(),
                                kind: ElementKind::Image {
                                    data_url: String::new(),
                                    natural_width: nat_w,
                                    natural_height: nat_h,
                                    crop: None,
                                    asset_id: Some(asset_id),
                                },
                                group_ids: Vec::new(),
                                locked: false,
                                z_index: next_z,
                                updated_at: ts,
                            });
                            inserted_ids.push(id);
                            preload_urls.push(data_url);
                        }
                        p.updated_at = ts;
                        nb.updated_at = ts;
                        updated_nb = Some(nb.clone());
                    }
                });
                if let Some(last_id) = inserted_ids.last() {
                    let _ = last_written_element_id.try_set(Some(last_id.clone()));
                }
                for data_url in preload_urls {
                    preload_whiteboard_image(&data_url, move || {
                        scene_cache_sig.set_value(None);
                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                    });
                }
                let sel: HashSet<String> = inserted_ids.into_iter().collect();
                let _ = selected_ids.try_set(sel);
                let _ = active_tool.try_set(WhiteboardTool::Select);
                if let Some(nb) = updated_nb {
                    persist_inner(&nb);
                }
            });
        }
    };

    // Universal file / PDF picker handler
    let on_file_selected = {
        let imp = import_file.clone();
        move |ev: web_sys::Event| {
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            let Some(files) = input.files() else {
                return;
            };
            let len = files.length();
            let base_pos = if len > 1 {
                notebook.try_get_untracked().and_then(|nb| {
                    nb.active_page()
                        .map(|p| screen_to_world(&p.camera, 280.0, 180.0))
                })
            } else {
                None
            };
            for i in 0..len {
                if let Some(f) = files.get(i) {
                    let pos = base_pos.map(|(x, y)| {
                        (x + (i as f64) * 32.0, y + (i as f64) * 32.0)
                    });
                    imp(f, pos);
                }
            }
            input.set_value("");
        }
    };

    // Minimap click-to-pan navigation
    let mm_tf_sv = StoredValue::new_local(minimap_transform.clone());
    let mm_redraw_sv = StoredValue::new_local(schedule_redraw.clone());
    let on_minimap_pointer_down = {
        move |ev: web_sys::PointerEvent| {
            ev.stop_propagation();
            let Some(mm) = minimap_ref.get_untracked() else {
                return;
            };
            let Some(stage) = stage_ref.get_untracked() else {
                return;
            };
            let _ = mm.set_pointer_capture(ev.pointer_id());
            let mrect = mm.get_bounding_client_rect();
            let srect = stage.get_bounding_client_rect();
            let sx_scale = MINIMAP_WIDTH / mrect.width().max(1.0);
            let sy_scale = MINIMAP_HEIGHT / mrect.height().max(1.0);
            let mx = (ev.client_x() as f64 - mrect.left()) * sx_scale;
            let my = (ev.client_y() as f64 - mrect.top()) * sy_scale;
            let tf = mm_tf_sv.with_value(|tf| *tf.borrow());
            let (ox_w, oy_w, scale) = tf;
            let mut jumped = false;
            notebook.update_untracked(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let (bx, by, bw, bh) =
                        minimap_viewport_rect(p, srect.width(), srect.height(), tf);
                    let in_vp = mx >= bx - 4.0
                        && mx <= bx + bw + 4.0
                        && my >= by - 4.0
                        && my <= by + bh + 4.0;
                    if !in_vp {
                        let wx = ox_w + mx / scale.max(1e-6);
                        let wy = oy_w + my / scale.max(1e-6);
                        let z = p.camera.zoom.max(0.05);
                        p.camera.x = srect.width() * 0.5 - wx * z;
                        p.camera.y = srect.height() * 0.5 - wy * z;
                        jumped = true;
                    }
                    minimap_drag.set_value(Some((mx, my, p.camera.x, p.camera.y, tf)));
                }
            });
            if jumped {
                mm_redraw_sv.with_value(|f| f());
            }
        }
    };
    let on_minimap_pointer_move = {
        move |ev: web_sys::PointerEvent| {
            let Some((start_mx, start_my, start_cx, start_cy, frozen_tf)) =
                minimap_drag.get_value()
            else {
                return;
            };
            let Some(mm) = minimap_ref.get_untracked() else {
                return;
            };
            ev.stop_propagation();
            let mrect = mm.get_bounding_client_rect();
            let sx_scale = MINIMAP_WIDTH / mrect.width().max(1.0);
            let sy_scale = MINIMAP_HEIGHT / mrect.height().max(1.0);
            let mx = (ev.client_x() as f64 - mrect.left()) * sx_scale;
            let my = (ev.client_y() as f64 - mrect.top()) * sy_scale;
            let dmx = mx - start_mx;
            let dmy = my - start_my;
            let frozen_scale = frozen_tf.2;
            notebook.update_untracked(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let z = p.camera.zoom.max(0.05);
                    p.camera.x = start_cx - (dmx / frozen_scale.max(1e-6)) * z;
                    p.camera.y = start_cy - (dmy / frozen_scale.max(1e-6)) * z;
                }
            });
            mm_redraw_sv.with_value(|f| f());
        }
    };
    let on_minimap_pointer_up = {
        move |ev: web_sys::PointerEvent| {
            if minimap_drag.get_value().is_some() {
                minimap_drag.set_value(None);
                if let Some(mm) = minimap_ref.get_untracked() {
                    let _ = mm.release_pointer_capture(ev.pointer_id());
                }
                let _ = notebook.try_update(|_| {});
                mm_redraw_sv.with_value(|f| f());
            }
        }
    };

    // Derived UI helpers
    let zoom_pct = Signal::derive(move || live_zoom_pct.get());

    let can_undo = Signal::derive(move || {
        let _ = history_version.get();
        notebook.with(|nb| {
            nb.active_page()
                .and_then(|p| history_map.with_value(|map| map.get(&p.id).map(HistoryStack::can_undo)))
                .unwrap_or(false)
        })
    });

    let can_redo = Signal::derive(move || {
        let _ = history_version.get();
        notebook.with(|nb| {
            nb.active_page()
                .and_then(|p| history_map.with_value(|map| map.get(&p.id).map(HistoryStack::can_redo)))
                .unwrap_or(false)
        })
    });

    let cursor_style = Signal::derive(move || {
        if is_panning_ui.get() {
            "grabbing"
        } else if notebook.with(|nb| nb.view_mode)
            || space_down.get()
            || active_tool.get() == WhiteboardTool::Hand
        {
            "grab"
        } else if active_tool.get() == WhiteboardTool::Select {
            "default"
        } else if active_tool.get() == WhiteboardTool::Text {
            "text"
        } else if matches!(
            active_tool.get(),
            WhiteboardTool::Pencil
                | WhiteboardTool::Highlighter
                | WhiteboardTool::Eraser
                | WhiteboardTool::Laser
        ) {
            "none"
        } else {
            "crosshair"
        }
    });

    let adjust_z_order = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move |mode: &'static str| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let min_z = p.elements.iter().map(|e| e.z_index).min().unwrap_or(0);
                    let max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                    for el in &mut p.elements {
                        if sel.contains(&el.id) {
                            match mode {
                                "front" => el.z_index = max_z + 1,
                                "forward" => el.z_index += 1,
                                "backward" => el.z_index -= 1,
                                "back" => el.z_index = min_z - 1,
                                _ => {}
                            }
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let clear_canvas = {
        let push = push_history;
        let persist = persist_notebook.clone();
        move || {
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    p.elements.clear();
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated_nb {
                persist(&nb);
                toast.info("Canvas cleared (Ctrl+Z to undo).");
            }
        }
    };

    let tool_buttons: Vec<(WhiteboardTool, &'static str, &'static str, &'static str, IconKind)> = vec![
        (WhiteboardTool::Hand, "Hand (panning tool)", "H", "H", IconKind::Hand),
        (WhiteboardTool::Select, "Selection", "1", "V or 1", IconKind::MousePointer),
        (WhiteboardTool::Rectangle, "Rectangle", "2", "R or 2", IconKind::Square),
        (WhiteboardTool::Diamond, "Diamond", "3", "D or 3", IconKind::Diamond),
        (WhiteboardTool::Ellipse, "Ellipse", "4", "O or 4", IconKind::Circle),
        (WhiteboardTool::Arrow, "Arrow", "5", "A or 5", IconKind::ArrowRight),
        (WhiteboardTool::Line, "Line", "6", "L or 6", IconKind::Minus),
        (WhiteboardTool::Pencil, "Draw (Freehand)", "7", "P or 7", IconKind::Pencil),
        (WhiteboardTool::Text, "Text", "8", "T or 8", IconKind::Type),
        (WhiteboardTool::Eraser, "Eraser", "0", "E or 0", IconKind::Eraser),
    ];

    let show_properties = Signal::derive(move || {
        if notebook.with(|nb| nb.zen_mode || nb.view_mode) {
            return false;
        }
        let tool = active_tool.get();
        let has_active_selection = matches!(tool, WhiteboardTool::Select | WhiteboardTool::Lasso)
            && !selected_ids.get().is_empty();
        props_panel_pinned.get()
            || has_active_selection
            || !matches!(
                tool,
                WhiteboardTool::Select
                    | WhiteboardTool::Hand
                    | WhiteboardTool::Eraser
                    | WhiteboardTool::Laser
                    | WhiteboardTool::Lasso
            )
    });

    let persist_for_library = persist_notebook.clone();
    let sync_for_library = Arc::clone(&sync_cloud_now);
    let persist_for_sidebar = persist_notebook.clone();
    let persist_for_mode_banners = persist_notebook.clone();
    let persist_for_quick_controls = Arc::clone(&persist_notebook);
    let persist_for_ctx = persist_notebook.clone();
    let persist_for_pdf_bar = persist_notebook.clone();
    let persist_for_nb_sheets = Arc::clone(&persist_notebook);
    let req_pdf_for_bar = Arc::clone(&request_pdf_page_render);
    let req_pdf_for_props = Arc::clone(&request_pdf_page_render);
    let del_for_ctx = delete_selected.clone();
    let dup_for_ctx = duplicate_selected.clone();
    let grp_for_ctx = toggle_group.clone();
    let lck_for_ctx = toggle_lock.clone();
    let z_for_ctx = adjust_z_order.clone();

    // Keep canvas sized & redrawn when entering Editor, and return to Library if sync removes all pages.
    Effect::new(move |_| {
        let mode = view_mode.get();
        if mode == WhiteboardViewMode::Editor {
            let has_pages = notebook.with(|nb| !nb.pages.is_empty());
            if !has_pages {
                let _ = sidebar_open.try_set(false);
                let _ = view_mode.try_set(WhiteboardViewMode::Library);
                return;
            }
            if let Some(win) = web_sys::window() {
                let cb = Closure::once(move || {
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                });
                let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
                cb.forget();
            }
        }
    });

    let show_pages_drawer = Memo::new(move |_| {
        view_mode.get() == WhiteboardViewMode::Editor
            && sidebar_open.get()
            && !notebook.with(|nb| nb.zen_mode)
    });

    view! {
        <div class=move || {
            if view_mode.get() == WhiteboardViewMode::Library {
                "wb-shell in-library"
            } else {
                "wb-shell"
            }
        }>
            {move || {
                (view_mode.get() == WhiteboardViewMode::Library).then(|| {
                    let p_lib = persist_for_library.clone();
                    let s_lib = Arc::clone(&sync_for_library);
                    view! {
                        <NotebookLibrary
                            notebook=notebook
                            selected_ids=selected_ids
                            view_mode=view_mode
                            page_tombstones=page_tombstones
                            persist_notebook=p_lib
                            on_sync_now=s_lib
                        />
                    }
                })
            }}

            // Infinite Whiteboard Canvas Stage (hidden in Library mode to preserve canvas/ResizeObserver refs)
            <div
                class="wb-stage"
                node_ref=stage_ref
                on:dragover=move |ev: web_sys::DragEvent| {
                    ev.prevent_default();
                    let _ = drop_active.try_set(true);
                }
                on:dragleave=move |_| {
                    let _ = drop_active.try_set(false);
                }
                on:drop={
                    let imp = import_file.clone();
                    move |ev: web_sys::DragEvent| {
                        ev.prevent_default();
                        let _ = drop_active.try_set(false);
                        let drop_pos = canvas_ref.get_untracked().and_then(|c| {
                            let r = c.get_bounding_client_rect();
                            let sx = ev.client_x() as f64 - r.left();
                            let sy = ev.client_y() as f64 - r.top();
                            notebook
                                .try_get_untracked()
                                .and_then(|nb| nb.active_page().map(|p| screen_to_world(&p.camera, sx, sy)))
                        });
                        if let Some(dt) = ev.data_transfer() {
                            if let Some(files) = dt.files() {
                                let len = files.length();
                                let base_pos = drop_pos.or_else(|| {
                                    if len > 1 {
                                        notebook.try_get_untracked().and_then(|nb| {
                                            nb.active_page()
                                                .map(|p| screen_to_world(&p.camera, 280.0, 180.0))
                                        })
                                    } else {
                                        None
                                    }
                                });
                                for i in 0..len {
                                    if let Some(f) = files.get(i) {
                                        let pos = base_pos.map(|(x, y)| {
                                            (x + (i as f64) * 28.0, y + (i as f64) * 28.0)
                                        });
                                        imp(f, pos);
                                    }
                                }
                            }
                        }
                    }
                }
            >
                <input
                    type="file"
                    accept="image/*"
                    multiple=true
                    class="wb-hidden-input"
                    node_ref=image_input_ref
                    on:change=on_image_selected
                />
                <input
                    type="file"
                    multiple=true
                    class="wb-hidden-input"
                    node_ref=file_input_ref
                    on:change=on_file_selected
                />

                {move || drop_active.get().then(|| view! {
                    <div class="wb-drop-overlay">
                        <Icon kind=IconKind::Upload size=24 />
                        <div>"Drop files onto canvas"</div>
                        <span>"PDF pages, images, .excalidraw scenes, or file cards"</span>
                    </div>
                })}

                <canvas
                    node_ref=canvas_ref
                    class="wb-canvas"
                    style:touch-action="none"
                    style:user-select="none"
                    style:-webkit-user-select="none"
                    style:cursor=move || cursor_style.get()
                    on:pointerdown=on_pointer_down
                    on:pointermove=on_pointer_move
                    on:pointerup=on_pointer_up
                    on:pointercancel=on_pointer_cancel
                    on:lostpointercapture=on_lost_pointer_capture
                    on:pointerleave={
                        let hover_rc = hover_cursor.clone();
                        let draw_hover_now = draw_hover_cursor_now.clone();
                        move |_: web_sys::PointerEvent| {
                            cancel_cursor_idle_hide();
                            *hover_rc.borrow_mut() = None;
                            hide_dom_cursor(&cursor_dom_ref);
                            draw_hover_now();
                        }
                    }
                    on:contextmenu={
                        let suppress_ctx_rc = suppress_next_context_menu.clone();
                        let drag_rc = drag_state.clone();
                        let tracker_rc = touch_tracker.clone();
                        let active_fh_ctx = active_freehand.clone();
                        move |ev: web_sys::MouseEvent| {
                            ev.prevent_default();
                            if *suppress_ctx_rc.borrow() {
                                *suppress_ctx_rc.borrow_mut() = false;
                                return;
                            }
                            if active_fh_ctx.borrow().as_ref().is_some_and(|a| a.is_pen) {
                                return;
                            }
                            {
                                let tr = tracker_rc.borrow();
                                let pen_active = tr.pointers.values().any(|(_, _, t)| t == "pen");
                                if pen_active || tr.last_down_kind == 3 || tr.last_down_kind == 4 {
                                    return;
                                }
                                if tr.last_down_kind == 2 {
                                    let in_post_pen_guard =
                                        now_ms().saturating_sub(tr.last_pen_ms) < POST_PEN_TOUCH_GUARD_MS;
                                    let multi_touch = tr.touch_count() >= 2
                                        || !matches!(tr.two_finger, TwoFingerState::Idle);
                                    if in_post_pen_guard || multi_touch {
                                        return;
                                    }
                                }
                            }
                            if matches!(
                                &*drag_rc.borrow(),
                                DragAction::Pan {
                                    is_right_button: true,
                                    moved: true,
                                    ..
                                }
                            ) {
                                return;
                            }
                            let _ = show_menu.try_set(false);
                            let _ = show_more_tools.try_set(false);
                            let _ = show_zoom_menu.try_set(false);
                            let _ = open_color_popover.try_set(None);
                            let Some(canvas) = canvas_ref.get_untracked() else {
                                return;
                            };
                            let rect = canvas.get_bounding_client_rect();
                            let sx = ev.client_x() as f64 - rect.left();
                            let sy = ev.client_y() as f64 - rect.top();
                            let _ = notebook.try_with_untracked(|nb| {
                                let Some(page) = nb.active_page() else {
                                    return;
                                };
                                let (wx, wy) = screen_to_world(&page.camera, sx, sy);
                                let cur_sel = selected_ids.try_get_untracked().unwrap_or_default();
                                let pad = 6.0 / page.camera.zoom.max(0.25);
                                let inside_current_sel_box = if !cur_sel.is_empty() {
                                    selection_bounds(&page.elements, &cur_sel).is_some_and(
                                        |(x1, y1, x2, y2)| {
                                            wx >= x1 - pad
                                                && wx <= x2 + pad
                                                && wy >= y1 - pad
                                                && wy <= y2 + pad
                                        },
                                    )
                                } else {
                                    false
                                };
                                let cur_tool = active_tool
                                    .try_get_untracked()
                                    .unwrap_or(WhiteboardTool::Select);
                                let allow_ctx_select = matches!(
                                    cur_tool,
                                    WhiteboardTool::Select | WhiteboardTool::Lasso
                                );
                                let has_sel = if inside_current_sel_box {
                                    true
                                } else if allow_ctx_select {
                                    if let Some(hit) = hit_test_page(page, wx, wy) {
                                        if !cur_sel.contains(&hit.id) {
                                            let mut next_sel = HashSet::new();
                                            next_sel.insert(hit.id.clone());
                                            expand_group_selection(page, &mut next_sel);
                                            let _ = selected_ids.try_set(next_sel);
                                        }
                                        true
                                    } else {
                                        if !cur_sel.is_empty() {
                                            let _ = selected_ids.try_set(HashSet::new());
                                        }
                                        false
                                    }
                                } else {
                                    !cur_sel.is_empty()
                                };
                                let menu_w = 264.0;
                                let menu_h = if has_sel { 530.0 } else { 392.0 };
                                let stage_w = rect.width().max(menu_w + 16.0);
                                let stage_h = rect.height().max(menu_h + 16.0);
                                let clamped_x = sx.clamp(8.0, (stage_w - menu_w - 8.0).max(8.0));
                                let clamped_y = sy.clamp(8.0, (stage_h - menu_h - 8.0).max(8.0));
                                let flip_sub_left = clamped_x + menu_w + 186.0 > stage_w;
                                let _ = context_menu.try_set(Some(ContextMenuState {
                                    screen_x: clamped_x,
                                    screen_y: clamped_y,
                                    world_x: wx,
                                    world_y: wy,
                                    arrange_open: false,
                                    flip_sub_left,
                                }));
                            });
                        }
                    }
                    on:dblclick=on_dblclick
                    on:wheel=on_wheel
                />
                <canvas
                    node_ref=overlay_canvas_ref
                    class="wb-canvas wb-overlay-canvas"
                    style="pointer-events: none; position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none; will-change: transform; transform: translateZ(0);"
                />
                <div
                    node_ref=cursor_dom_ref
                    class="wb-dom-cursor"
                    aria-hidden="true"
                >
                    <div node_ref=cursor_dot_ref class="wb-dom-cursor-dot" />
                </div>

            // Excalidraw-style Right-Click Contextual Menu
                {move || {
                    let cm = context_menu.get()?;
                    let sel = selected_ids.get();
                    let has_sel = !sel.is_empty();
                    let can_group = sel.len() >= 2;
                    let has_clip = clipboard.with(|items| !items.is_empty());
                    let has_copied_style = copied_style.get().is_some();
                    let snap_obj_now = snap_to_objects.get();
                    let arrow_bind_now = arrow_binding_enabled.get();
                    let snap_mid_now = snap_to_midpoints.get();
                    let minimap_now = minimap_open.get();
                    let (
                        all_grouped,
                        all_locked,
                        has_text_sel,
                        has_text_or_sticky_sel,
                        download_media,
                        show_grid_now,
                        zen_now,
                        view_now,
                    ) = notebook
                        .try_with_untracked(|nb| {
                            let p = nb.active_page()?;
                            let items: Vec<&WhiteboardElement> =
                                p.elements.iter().filter(|e| sel.contains(&e.id)).collect();
                            let ag = !items.is_empty()
                                && items.iter().all(|e| !e.group_ids.is_empty());
                            let al = !items.is_empty() && items.iter().all(|e| e.locked);
                            let ht = items
                                .iter()
                                .any(|e| matches!(e.kind, ElementKind::Text { .. }));
                            let hts = items.iter().any(|e| {
                                matches!(
                                    e.kind,
                                    ElementKind::Text { .. } | ElementKind::StickyNote { .. }
                                )
                            });
                            let dm = if items.len() == 1 {
                                extract_downloadable_media(items[0])
                            } else {
                                None
                            };
                            Some((ag, al, ht, hts, dm, p.grid_enabled, nb.zen_mode, nb.view_mode))
                        })
                        .flatten()
                        .unwrap_or((false, false, false, false, None, false, false, false));

                    let del_cut = del_for_ctx.clone();
                    let persist_paste = persist_for_ctx.clone();
                    let persist_paste_blank = persist_for_ctx.clone();
                    let persist_grid_blank = persist_for_ctx.clone();
                    let persist_zen_blank = persist_for_ctx.clone();
                    let persist_view_blank = persist_for_ctx.clone();
                    let persist_frame = persist_for_ctx.clone();
                    let persist_style = persist_for_ctx.clone();
                    let persist_wrap = persist_for_ctx.clone();
                    let grp_act = grp_for_ctx.clone();
                    let z_front = z_for_ctx.clone();
                    let z_fwd = z_for_ctx.clone();
                    let z_bwd = z_for_ctx.clone();
                    let z_back = z_for_ctx.clone();
                    let dup_act = dup_for_ctx.clone();
                    let lck_act = lck_for_ctx.clone();
                    let del_act = del_for_ctx.clone();
                    let wx_paste = cm.world_x;
                    let wy_paste = cm.world_y;
                    let arrange_open = cm.arrange_open;
                    let sub_class = if cm.flip_sub_left {
                        "wb-ctx-submenu flip-left"
                    } else {
                        "wb-ctx-submenu"
                    };

                    Some(view! {
                        <div
                            class="wb-ctx-menu"
                            role="menu"
                            aria-label=if has_sel { "Selection context menu" } else { "Canvas context menu" }
                            style:left=format!("{:.0}px", cm.screen_x)
                            style:top=format!("{:.0}px", cm.screen_y)
                            on:contextmenu=move |ev: web_sys::MouseEvent| ev.prevent_default()
                        >
                            {(!has_sel).then(move || {
                                view! {
                                    // Paste
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        disabled=!has_clip
                                        on:click=move |_| {
                                            let items = clipboard.try_get_untracked().unwrap_or_default();
                                            if !items.is_empty() {
                                                push_history();
                                                let mut min_x = f64::INFINITY;
                                                let mut min_y = f64::INFINITY;
                                                for el in &items {
                                                    let (x1, y1, _, _) = el.bounds();
                                                    min_x = min_x.min(x1);
                                                    min_y = min_y.min(y1);
                                                }
                                                let dx = if min_x.is_finite() { wx_paste - min_x } else { 20.0 };
                                                let dy = if min_y.is_finite() { wy_paste - min_y } else { 20.0 };
                                                let ts = now_ms();
                                                let mut new_sel = HashSet::new();
                                                let _ = notebook.try_update(|nb| {
                                                    if let Some(p) = nb.active_page_mut() {
                                                        let mut z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                                        for item in items {
                                                            z += 1;
                                                            let mut c = item;
                                                            c.id = next_uid("el");
                                                            c.x += dx;
                                                            c.y += dy;
                                                            c.z_index = z;
                                                            c.updated_at = ts;
                                                            new_sel.insert(c.id.clone());
                                                            p.elements.push(c);
                                                        }
                                                        p.updated_at = ts;
                                                        nb.updated_at = ts;
                                                    }
                                                });
                                                let _ = selected_ids.try_set(new_sel);
                                                let _ = notebook.try_with_untracked(|nb| persist_paste_blank(nb));
                                            }
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><rect x="8" y="2" width="8" height="4" rx="1"/></svg>
                                        <span>"Paste"</span>
                                        <span class="wb-menu-kbd">"Ctrl+V"</span>
                                    </button>

                                    <div class="wb-menu-sep" />

                                    // Copy to clipboard as PNG / SVG
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let s = selected_ids.try_get_untracked().unwrap_or_default();
                                            if let Some(nb) = notebook.try_get_untracked() {
                                                if let Some(p) = nb.active_page() {
                                                    let has_sel_now = !s.is_empty();
                                                    let msg = if has_sel_now {
                                                        "Copied selection as PNG"
                                                    } else {
                                                        "Copied canvas as PNG"
                                                    };
                                                    match export_selection_png_data_url(
                                                        p,
                                                        has_sel_now.then_some(&s),
                                                        is_dark.try_get_untracked().unwrap_or(false),
                                                    ) {
                                                        Ok(url) => copy_png_data_url_to_clipboard(&url, ctx_toast, msg),
                                                        Err(e) => {
                                                            let _ = ctx_toast.try_set(Some(e));
                                                        }
                                                    }
                                                }
                                            }
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <Icon kind=IconKind::Image size=14 />
                                        <span>"Copy to clipboard as PNG"</span>
                                        <span class="wb-menu-kbd">"Shift+Alt+C"</span>
                                    </button>
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let s = selected_ids.try_get_untracked().unwrap_or_default();
                                            if let Some(nb) = notebook.try_get_untracked() {
                                                if let Some(p) = nb.active_page() {
                                                    let has_sel_now = !s.is_empty();
                                                    let svg = export_selection_to_svg(
                                                        p,
                                                        &s,
                                                        is_dark.try_get_untracked().unwrap_or(false),
                                                    );
                                                    copy_text_to_clipboard(&svg);
                                                    let _ = ctx_toast.try_set(Some(
                                                        if has_sel_now {
                                                            "Copied selection as SVG"
                                                        } else {
                                                            "Copied canvas as SVG"
                                                        }
                                                        .to_string(),
                                                    ));
                                                }
                                            }
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <Icon kind=IconKind::Code2 size=14 />
                                        <span>"Copy to clipboard as SVG"</span>
                                    </button>

                                    <div class="wb-menu-sep" />

                                    // Select all
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = notebook.try_with_untracked(|nb| {
                                                if let Some(p) = nb.active_page() {
                                                    let all: HashSet<String> = p
                                                        .elements
                                                        .iter()
                                                        .filter(|e| !e.locked)
                                                        .map(|e| e.id.clone())
                                                        .collect();
                                                    let _ = selected_ids.try_set(all);
                                                }
                                            });
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-dasharray="3 2" stroke-linecap="round"><rect x="3" y="3" width="18" height="18" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1" stroke-dasharray="none"/></svg>
                                        <span>"Select all"</span>
                                        <span class="wb-menu-kbd">"Ctrl+A"</span>
                                    </button>

                                    <div class="wb-menu-sep" />

                                    // Toggle grid
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = notebook.try_update(|nb| {
                                                if let Some(p) = nb.active_page_mut() {
                                                    p.grid_enabled = !p.grid_enabled;
                                                    p.updated_at = now_ms();
                                                    nb.updated_at = p.updated_at;
                                                }
                                            });
                                            let _ = notebook.try_with_untracked(|nb| persist_grid_blank(nb));
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M3 9h18M3 15h18M9 3v18M15 3v18"/></svg>
                                        <span>"Toggle grid"</span>
                                        <span class="wb-menu-kbd">{if show_grid_now { "✓  Ctrl+'" } else { "Ctrl+'" }}</span>
                                    </button>

                                    // Snap to objects
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = snap_to_objects.try_update(|v| *v = !*v);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 15V7a6 6 0 0 1 12 0v8"/><path d="M6 11h3v4H6z"/><path d="M15 11h3v4h-3z"/></svg>
                                        <span>"Snap to objects"</span>
                                        <span class="wb-menu-kbd">{if snap_obj_now { "✓  Alt+S" } else { "Alt+S" }}</span>
                                    </button>

                                    // Arrow binding (checkmark toggle)
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = arrow_binding_enabled.try_update(|v| *v = !*v);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h12"/><path d="M12 8l4 4-4 4"/><path d="M20 5v14"/></svg>
                                        <span>"Arrow binding"</span>
                                        <span class="wb-menu-kbd">{if arrow_bind_now { "✓" } else { "" }}</span>
                                    </button>

                                    // Snap to midpoints (checkmark toggle)
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = snap_to_midpoints.try_update(|v| *v = !*v);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 3v6M12 15v6"/><circle cx="12" cy="12" r="3"/></svg>
                                        <span>"Snap to midpoints"</span>
                                        <span class="wb-menu-kbd">{if snap_mid_now { "✓" } else { "" }}</span>
                                    </button>

                                    // Zen mode
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = notebook.try_update(|nb| {
                                                nb.zen_mode = !nb.zen_mode;
                                            });
                                            let _ = notebook.try_with_untracked(|nb| persist_zen_blank(nb));
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <Icon kind=IconKind::Coffee size=14 />
                                        <span>"Zen mode"</span>
                                        <span class="wb-menu-kbd">{if zen_now { "✓  Alt+Z" } else { "Alt+Z" }}</span>
                                    </button>

                                    // View mode
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = notebook.try_update(|nb| {
                                                nb.view_mode = !nb.view_mode;
                                            });
                                            let _ = notebook.try_with_untracked(|nb| persist_view_blank(nb));
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>
                                        <span>"View mode"</span>
                                        <span class="wb-menu-kbd">{if view_now { "✓  Alt+R" } else { "Alt+R" }}</span>
                                    </button>

                                    // Minimap (checkmark toggle)
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = minimap_open.try_update(|v| *v = !*v);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="3 6 9 3 15 6 21 3 21 18 15 21 9 18 3 21"/><line x1="9" y1="3" x2="9" y2="18"/><line x1="15" y1="6" x2="15" y2="21"/></svg>
                                        <span>"Minimap"</span>
                                        <span class="wb-menu-kbd">{if minimap_now { "✓" } else { "" }}</span>
                                    </button>

                                    // Canvas & Shape properties
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let _ = props_panel_pinned.try_update(|v| *v = !*v);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="1" y1="14" x2="7" y2="14"/><line x1="9" y1="8" x2="15" y2="8"/><line x1="17" y1="16" x2="23" y2="16"/></svg>
                                        <span>"Canvas & Shape properties"</span>
                                        <span class="wb-menu-kbd">"Alt+/"</span>
                                    </button>
                                }
                            })}
                            {has_sel.then(move || view! {
                            // Group 1: Cut / Copy / Paste
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let copied: Vec<WhiteboardElement> = p
                                                .elements
                                                .iter()
                                                .filter(|e| s.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            let _ = clipboard.try_set(copied);
                                        }
                                    }
                                    del_cut();
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><line x1="20" y1="4" x2="8.12" y2="15.88"/><line x1="14.47" y1="14.48" x2="20" y2="20"/><line x1="8.12" y1="8.12" x2="12" y2="12"/></svg>
                                <span>"Cut"</span>
                                <span class="wb-menu-kbd">"Ctrl+X"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let copied: Vec<WhiteboardElement> = p
                                                .elements
                                                .iter()
                                                .filter(|e| s.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            let _ = clipboard.try_set(copied);
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
                                <span>"Copy"</span>
                                <span class="wb-menu-kbd">"Ctrl+C"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_clip
                                on:click=move |_| {
                                    let items = clipboard.try_get_untracked().unwrap_or_default();
                                    if !items.is_empty() {
                                        push_history();
                                        let mut min_x = f64::INFINITY;
                                        let mut min_y = f64::INFINITY;
                                        let mut max_x = f64::NEG_INFINITY;
                                        let mut max_y = f64::NEG_INFINITY;
                                        for it in &items {
                                            let (a, b, c, d) = it.bounds();
                                            min_x = min_x.min(a);
                                            min_y = min_y.min(b);
                                            max_x = max_x.max(c);
                                            max_y = max_y.max(d);
                                        }
                                        let dx = wx_paste - (min_x + max_x) * 0.5;
                                        let dy = wy_paste - (min_y + max_y) * 0.5;
                                        let mut new_sel = HashSet::new();
                                        let mut updated_nb = None;
                                        let _ = notebook.try_update(|nb| {
                                            if let Some(p) = nb.active_page_mut() {
                                                let mut max_z = p
                                                    .elements
                                                    .iter()
                                                    .map(|e| e.z_index)
                                                    .max()
                                                    .unwrap_or(0);
                                                let ts = now_ms();
                                                for mut item in items {
                                                    max_z += 1;
                                                    item.id = next_uid("el");
                                                    item.x += dx;
                                                    item.y += dy;
                                                    item.z_index = max_z;
                                                    item.locked = false;
                                                    item.updated_at = ts;
                                                    new_sel.insert(item.id.clone());
                                                    p.elements.push(item);
                                                }
                                                p.updated_at = ts;
                                                nb.updated_at = ts;
                                                updated_nb = Some(nb.clone());
                                            }
                                        });
                                        let _ = selected_ids.try_set(new_sel);
                                        if let Some(nb) = updated_nb {
                                            persist_paste(&nb);
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><rect x="8" y="2" width="8" height="4" rx="1"/></svg>
                                <span>"Paste"</span>
                                <span class="wb-menu-kbd">"Ctrl+V"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 2: Wrap selection in frame
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if !s.is_empty() {
                                        push_history();
                                        let mut updated_nb = None;
                                        let mut next_sel = s.clone();
                                        let _ = notebook.try_update(|nb| {
                                            if let Some(p) = nb.active_page_mut() {
                                                if let Some((x1, y1, x2, y2)) =
                                                    selection_bounds(&p.elements, &s)
                                                {
                                                    let pad = 24.0;
                                                    let min_z = p
                                                        .elements
                                                        .iter()
                                                        .filter(|e| s.contains(&e.id))
                                                        .map(|e| e.z_index)
                                                        .min()
                                                        .unwrap_or(0);
                                                    let frame_n = p
                                                        .elements
                                                        .iter()
                                                        .filter(|e| {
                                                            matches!(
                                                                e.kind,
                                                                ElementKind::Frame { .. }
                                                            )
                                                        })
                                                        .count()
                                                        + 1;
                                                    let ts = now_ms();
                                                    let fid = next_uid("el");
                                                    p.elements.push(WhiteboardElement {
                                                        id: fid.clone(),
                                                        x: x1 - pad,
                                                        y: y1 - pad,
                                                        width: (x2 - x1 + pad * 2.0).max(80.0),
                                                        height: (y2 - y1 + pad * 2.0).max(60.0),
                                                        angle: 0.0,
                                                        seed: (ts as u32).max(1),
                                                        style: ElementStyle::default(),
                                                        kind: ElementKind::Frame {
                                                            label: format!("Frame {frame_n}"),
                                                            clip_content: true,
                                                        },
                                                        group_ids: Vec::new(),
                                                        locked: false,
                                                        z_index: min_z - 1,
                                                        updated_at: ts,
                                                    });
                                                    next_sel.insert(fid);
                                                    p.updated_at = ts;
                                                    nb.updated_at = ts;
                                                    updated_nb = Some(nb.clone());
                                                }
                                            }
                                        });
                                        let _ = selected_ids.try_set(next_sel);
                                        if let Some(nb) = updated_nb {
                                            persist_frame(&nb);
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::Frame size=14 />
                                <span>"Wrap selection in frame"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 3: Copy to clipboard as PNG / SVG / text
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            match export_selection_png_data_url(
                                                p,
                                                (!s.is_empty()).then_some(&s),
                                                is_dark.try_get_untracked().unwrap_or(false),
                                            ) {
                                                Ok(url) => copy_png_data_url_to_clipboard(
                                                    &url,
                                                    ctx_toast,
                                                    "Copied selection as PNG",
                                                ),
                                                Err(e) => {
                                                    let _ = ctx_toast.try_set(Some(e));
                                                }
                                            }
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::Image size=14 />
                                <span>"Copy to clipboard as PNG"</span>
                                <span class="wb-menu-kbd">"Shift+Alt+C"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let svg = export_selection_to_svg(
                                                p,
                                                &s,
                                                is_dark.try_get_untracked().unwrap_or(false),
                                            );
                                            copy_text_to_clipboard(&svg);
                                            let _ = ctx_toast.try_set(Some(
                                                "Copied selection as SVG".to_string(),
                                            ));
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::Code2 size=14 />
                                <span>"Copy to clipboard as SVG"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_text_or_sticky_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let mut rows: Vec<(f64, f64, String)> = p
                                                .elements
                                                .iter()
                                                .filter(|e| s.contains(&e.id))
                                                .filter_map(|e| match &e.kind {
                                                    ElementKind::Text { text, .. }
                                                    | ElementKind::StickyNote { text, .. }
                                                        if !text.trim().is_empty() =>
                                                    {
                                                        Some((e.y, e.x, text.clone()))
                                                    }
                                                    ElementKind::Frame { label, .. }
                                                        if !label.trim().is_empty() =>
                                                    {
                                                        Some((e.y, e.x, label.clone()))
                                                    }
                                                    _ => None,
                                                })
                                                .collect();
                                            rows.sort_by(|a, b| {
                                                a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1))
                                            });
                                            let joined = rows
                                                .into_iter()
                                                .map(|(_, _, t)| t)
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                            copy_text_to_clipboard(&joined);
                                            let msg = if joined.is_empty() {
                                                "No text in selection"
                                            } else {
                                                "Copied text to clipboard"
                                            };
                                            let _ = ctx_toast.try_set(Some(msg.to_string()));
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::FileText size=14 />
                                <span>"Copy to clipboard as text"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 4: Copy styles / Paste styles
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            if let Some(first) =
                                                p.elements.iter().find(|e| s.contains(&e.id))
                                            {
                                                let _ = copied_style
                                                    .try_set(Some(first.style.clone()));
                                                let _ = ctx_toast
                                                    .try_set(Some("Copied styles".to_string()));
                                            }
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="14" height="6" rx="1.5"/><path d="M17 6h2a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-7v3"/><rect x="10" y="15" width="4" height="6" rx="1"/></svg>
                                <span>"Copy styles"</span>
                                <span class="wb-menu-kbd">"Ctrl+Alt+C"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!(has_sel && has_copied_style)
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(st) = copied_style.try_get_untracked().flatten() {
                                        if !s.is_empty() {
                                            push_history();
                                            let mut updated_nb = None;
                                            let _ = notebook.try_update(|nb| {
                                                if let Some(p) = nb.active_page_mut() {
                                                    let ts = now_ms();
                                                    for el in &mut p.elements {
                                                        if s.contains(&el.id) && !el.locked {
                                                            el.style = st.clone();
                                                            el.updated_at = ts;
                                                        }
                                                    }
                                                    p.updated_at = ts;
                                                    nb.updated_at = ts;
                                                    updated_nb = Some(nb.clone());
                                                }
                                            });
                                            if let Some(nb) = updated_nb {
                                                persist_style(&nb);
                                            }
                                            let _ = ctx_toast
                                                .try_set(Some("Pasted styles".to_string()));
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="14" height="6" rx="1.5"/><path d="M17 6h2a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-7v3"/><rect x="10" y="15" width="4" height="6" rx="1"/></svg>
                                <span>"Paste styles"</span>
                                <span class="wb-menu-kbd">"Ctrl+Alt+V"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 5: Group selection / Wrap text in a container
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!(can_group || all_grouped)
                                on:click=move |_| {
                                    grp_act();
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="7" height="7" rx="1"/><rect x="13" y="13" width="7" height="7" rx="1"/><path d="M4 16v3a1 1 0 0 0 1 1h3"/><path d="M16 4h3a1 1 0 0 1 1 1v3"/></svg>
                                <span>{if all_grouped { "Ungroup selection" } else { "Group selection" }}</span>
                                <span class="wb-menu-kbd">"Ctrl+G"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_text_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    push_history();
                                    let mut updated_nb = None;
                                    let mut next_sel = s.clone();
                                    let _ = notebook.try_update(|nb| {
                                        if let Some(p) = nb.active_page_mut() {
                                            let ts = now_ms();
                                            let mut added = Vec::new();
                                            for el in &mut p.elements {
                                                if s.contains(&el.id)
                                                    && matches!(el.kind, ElementKind::Text { .. })
                                                {
                                                    let (x1, y1, x2, y2) = el.bounds();
                                                    let pad_x = 18.0;
                                                    let pad_y = 12.0;
                                                    let gid = next_uid("grp");
                                                    el.group_ids.push(gid.clone());
                                                    let cid = next_uid("el");
                                                    let mut cstyle = el.style.clone();
                                                    cstyle.roundness = 10.0;
                                                    added.push(WhiteboardElement {
                                                        id: cid.clone(),
                                                        x: x1 - pad_x,
                                                        y: y1 - pad_y,
                                                        width: (x2 - x1 + pad_x * 2.0).max(60.0),
                                                        height: (y2 - y1 + pad_y * 2.0).max(36.0),
                                                        angle: el.angle,
                                                        seed: (ts as u32).max(1),
                                                        style: cstyle,
                                                        kind: ElementKind::Rectangle,
                                                        group_ids: vec![gid],
                                                        locked: false,
                                                        z_index: el.z_index - 1,
                                                        updated_at: ts,
                                                    });
                                                    next_sel.insert(cid);
                                                }
                                            }
                                            if !added.is_empty() {
                                                p.elements.extend(added);
                                                p.updated_at = ts;
                                                nb.updated_at = ts;
                                                updated_nb = Some(nb.clone());
                                            }
                                        }
                                    });
                                    let _ = selected_ids.try_set(next_sel);
                                    if let Some(nb) = updated_nb {
                                        persist_wrap(&nb);
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3"/><path d="M8 9h8"/><path d="M12 9v7"/></svg>
                                <span>"Wrap text in a container"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 6: Add to library
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    let s = selected_ids.try_get_untracked().unwrap_or_default();
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let mut items: Vec<WhiteboardElement> = p
                                                .elements
                                                .iter()
                                                .filter(|e| s.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            if !items.is_empty() {
                                                if let Some((x1, y1, _, _)) =
                                                    selection_bounds(&items, &s)
                                                {
                                                    for it in &mut items {
                                                        it.x -= x1;
                                                        it.y -= y1;
                                                    }
                                                }
                                                if let Some(storage) = web_sys::window()
                                                    .and_then(|w| w.local_storage().ok())
                                                    .flatten()
                                                {
                                                    let key = "pdf_studio_wb_library_v1";
                                                    let mut lib: Vec<Vec<WhiteboardElement>> =
                                                        storage
                                                            .get_item(key)
                                                            .ok()
                                                            .flatten()
                                                            .and_then(|raw| {
                                                                serde_json::from_str(&raw).ok()
                                                            })
                                                            .unwrap_or_default();
                                                    lib.push(items);
                                                    if let Ok(json) = serde_json::to_string(&lib) {
                                                        let _ = storage.set_item(key, &json);
                                                    }
                                                }
                                                let _ = ctx_toast
                                                    .try_set(Some("Added to library".to_string()));
                                            }
                                        }
                                    }
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/></svg>
                                <span>"Add to library"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 7: Arrange submenu
                            <div
                                class="wb-ctx-submenu-wrap"
                                on:mouseenter=move |_| {
                                    let _ = context_menu.try_update(|m| {
                                        if let Some(st) = m.as_mut() {
                                            st.arrange_open = true;
                                        }
                                    });
                                }
                                on:mouseleave=move |_| {
                                    let _ = context_menu.try_update(|m| {
                                        if let Some(st) = m.as_mut() {
                                            st.arrange_open = false;
                                        }
                                    });
                                }
                            >
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    disabled=!has_sel
                                    on:click=move |_| {
                                        let _ = context_menu.try_update(|m| {
                                            if let Some(st) = m.as_mut() {
                                                st.arrange_open = !st.arrange_open;
                                            }
                                        });
                                    }
                                >
                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/></svg>
                                    <span>"Arrange"</span>
                                    <span class="wb-menu-kbd">"›"</span>
                                </button>
                                {(arrange_open && has_sel).then(|| view! {
                                    <div class=sub_class role="menu" aria-label="Arrange selection">
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                z_front("front");
                                                let _ = context_menu.try_set(None);
                                            }
                                        >
                                            <span>"Bring to front"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                z_fwd("forward");
                                                let _ = context_menu.try_set(None);
                                            }
                                        >
                                            <span>"Bring forward"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                z_bwd("backward");
                                                let _ = context_menu.try_set(None);
                                            }
                                        >
                                            <span>"Send backward"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                z_back("back");
                                                let _ = context_menu.try_set(None);
                                            }
                                        >
                                            <span>"Send to back"</span>
                                        </button>
                                    </div>
                                })}
                            </div>

                            <div class="wb-menu-sep" />

                            {download_media.map(|media| {
                                view! {
                                    <button
                                        type="button"
                                        class="wb-menu-item"
                                        on:click=move |_| {
                                            let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                            spawn_download_media(media.clone(), uid_opt, ctx_toast);
                                            let _ = context_menu.try_set(None);
                                        }
                                    >
                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>
                                        <span>"Download"</span>
                                    </button>
                                }
                            })}

                            // Group 8: Duplicate / Lock
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    dup_act();
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/><line x1="14" y1="11" x2="14" y2="17"/><line x1="11" y1="14" x2="17" y2="14"/></svg>
                                <span>"Duplicate"</span>
                                <span class="wb-menu-kbd">"Ctrl+D"</span>
                            </button>
                            <button
                                type="button"
                                class="wb-menu-item"
                                disabled=!has_sel
                                on:click=move |_| {
                                    lck_act();
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::LockKeyhole size=14 />
                                <span>{if all_locked { "Unlock" } else { "Lock" }}</span>
                                <span class="wb-menu-kbd">"Ctrl+Shift+L"</span>
                            </button>

                            <div class="wb-menu-sep" />

                            // Group 9: Delete
                            <button
                                type="button"
                                class="wb-menu-item danger"
                                disabled=!has_sel
                                on:click=move |_| {
                                    del_act();
                                    let _ = context_menu.try_set(None);
                                }
                            >
                                <Icon kind=IconKind::Trash2 size=14 />
                                <span>"Delete"</span>
                                <span class="wb-menu-kbd">"Delete"</span>
                            </button>
                            })}
                        </div>
                    })
                }}

                {move || ctx_toast.get().map(|msg| view! {
                    <div class="wb-ctx-toast" style="pointer-events: none;" role="status" aria-live="polite">{msg}</div>
                })}

                // Floating PDF Card Action Bar (visible above selected PdfDocument; hidden while drawing/erasing)
                {move || {
                    if editing_text.get().is_some()
                        || matches!(
                            active_tool.get(),
                            WhiteboardTool::Pencil
                                | WhiteboardTool::Highlighter
                                | WhiteboardTool::Eraser
                                | WhiteboardTool::Laser
                        )
                    {
                        return None;
                    }
                    let sel = selected_ids.get();
                    if sel.len() != 1 {
                        return None;
                    }
                    let pdf_bar_info = notebook.with(|nb_now| {
                        if nb_now.view_mode {
                            return None;
                        }
                        let page = nb_now.active_page()?;
                        let el = page.elements.iter().find(|e| sel.contains(&e.id))?;
                        let ElementKind::PdfDocument {
                            pages,
                            current_page,
                            total_pages,
                            natural_width,
                            natural_height,
                            asset_id,
                            cover_asset_id,
                            ..
                        } = &el.kind
                        else {
                            return None;
                        };
                        let total = (*total_pages).max(pages.len()).max(1);
                        let cur = (*current_page).min(total.saturating_sub(1));
                        let (sx, sy) = world_to_screen(&page.camera, el.x, el.y);
                        Some((
                            total,
                            cur,
                            sx.max(12.0),
                            (sy - 44.0).max(12.0),
                            el.id.clone(),
                            el.x,
                            el.y,
                            el.width,
                            el.height,
                            *natural_width,
                            *natural_height,
                            pages.clone(),
                            asset_id.clone(),
                            cover_asset_id.clone(),
                        ))
                    });
                    let (
                        total,
                        cur,
                        bar_left,
                        bar_top,
                        pdf_id,
                        src_x,
                        src_y,
                        src_w,
                        src_h,
                        nat_w,
                        nat_h,
                        pages_snap,
                        pdf_asset_id,
                        cover_asset_id,
                    ) = pdf_bar_info?;

                    let id_prev = pdf_id.clone();
                    let id_next = pdf_id.clone();
                    let id_ext_one = pdf_id.clone();
                    let id_ext_all = pdf_id.clone();
                    let pages_prev = pages_snap.clone();
                    let pages_next = pages_snap.clone();
                    let pages_one = pages_snap.clone();
                    let pages_all = pages_snap;
                    let aid_prev = pdf_asset_id.clone();
                    let aid_next = pdf_asset_id.clone();
                    let aid_one = pdf_asset_id.clone();
                    let aid_all = pdf_asset_id;
                    let cov_prev = cover_asset_id.clone();
                    let cov_next = cover_asset_id.clone();
                    let cov_one = cover_asset_id.clone();
                    let cov_all = cover_asset_id;
                    let req_prev = Arc::clone(&req_pdf_for_bar);
                    let req_next = Arc::clone(&req_pdf_for_bar);
                    let p_bar_prev = persist_for_pdf_bar.clone();
                    let p_bar_next = persist_for_pdf_bar.clone();
                    let p_bar_one = persist_for_pdf_bar.clone();
                    let p_bar_all = persist_for_pdf_bar.clone();

                    Some(view! {
                        <div
                            class="wb-pdf-float-bar"
                            style=format!(
                                "position:absolute;left:{bar_left:.1}px;top:{bar_top:.1}px;z-index:40;display:flex;align-items:center;gap:6px;padding:4px 8px;border-radius:10px;background:var(--surface, #ffffff);border:1px solid var(--border, #e2e8f0);box-shadow:0 4px 14px rgba(15,23,42,0.12);font-size:12px;"
                            )
                            on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                        >
                            <button
                                type="button"
                                class="wb-seg-btn"
                                style="padding:4px 6px;min-width:26px;display:inline-flex;align-items:center;justify-content:center;"
                                title="Previous PDF page"
                                aria-label="Previous PDF page"
                                disabled=move || cur == 0
                                on:click=move |_| {
                                    if cur == 0 {
                                        return;
                                    }
                                    let target_pg = cur - 1;
                                    renderer::clear_pdf_page_failures(&id_prev);
                                    if let Some(ref aid) = aid_prev {
                                        renderer::set_wb_asset_load_state(aid, None);
                                    }
                                    let mut out = None;
                                    let _ = notebook.try_update(|nb_m| {
                                        if let Some(p) = nb_m.active_page_mut() {
                                            if let Some(e) = p.elements.iter_mut().find(|e| e.id == id_prev) {
                                                if let ElementKind::PdfDocument { current_page: ref mut cp, .. } = e.kind {
                                                    *cp = target_pg;
                                                    e.updated_at = now_ms();
                                                }
                                            }
                                            out = Some(nb_m.clone());
                                        }
                                    });
                                    if let Some(u) = renderer::get_cached_pdf_page_url(&id_prev, target_pg)
                                        .or_else(|| pages_prev.get(target_pg).filter(|s| !s.is_empty()).cloned())
                                    {
                                        preload_whiteboard_image(&u, move || {
                                            scene_cache_sig.set_value(None);
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        });
                                        scene_cache_sig.set_value(None);
                                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                    } else {
                                        req_prev(
                                            id_prev.clone(),
                                            target_pg,
                                            aid_prev.clone(),
                                            cov_prev.clone(),
                                        );
                                    }
                                    if let Some(saved) = out {
                                        p_bar_prev(&saved);
                                    }
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                    <polyline points="15 18 9 12 15 6" />
                                </svg>
                            </button>
                            <span style="font-weight:600;min-width:42px;text-align:center;user-select:none;font-variant-numeric:tabular-nums;">
                                {format!("{} / {total}", cur + 1)}
                            </span>
                            <button
                                type="button"
                                class="wb-seg-btn"
                                style="padding:4px 6px;min-width:26px;display:inline-flex;align-items:center;justify-content:center;"
                                title="Next PDF page"
                                aria-label="Next PDF page"
                                disabled={move || cur + 1 >= total}
                                on:click=move |_| {
                                    if cur + 1 >= total {
                                        return;
                                    }
                                    let target_pg = cur + 1;
                                    renderer::clear_pdf_page_failures(&id_next);
                                    if let Some(ref aid) = aid_next {
                                        renderer::set_wb_asset_load_state(aid, None);
                                    }
                                    let mut out = None;
                                    let _ = notebook.try_update(|nb_m| {
                                        if let Some(p) = nb_m.active_page_mut() {
                                            if let Some(e) = p.elements.iter_mut().find(|e| e.id == id_next) {
                                                if let ElementKind::PdfDocument { current_page: ref mut cp, .. } = e.kind {
                                                    *cp = target_pg;
                                                    e.updated_at = now_ms();
                                                }
                                            }
                                            out = Some(nb_m.clone());
                                        }
                                    });
                                    if let Some(u) = renderer::get_cached_pdf_page_url(&id_next, target_pg)
                                        .or_else(|| pages_next.get(target_pg).filter(|s| !s.is_empty()).cloned())
                                    {
                                        preload_whiteboard_image(&u, move || {
                                            scene_cache_sig.set_value(None);
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        });
                                        scene_cache_sig.set_value(None);
                                        let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                    } else {
                                        req_next(
                                            id_next.clone(),
                                            target_pg,
                                            aid_next.clone(),
                                            cov_next.clone(),
                                        );
                                    }
                                    if let Some(saved) = out {
                                        p_bar_next(&saved);
                                    }
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                    <polyline points="9 18 15 12 9 6" />
                                </svg>
                            </button>
                            <span style="width:1px;height:16px;background:var(--border, #e2e8f0);" />
                            <button
                                type="button"
                                class="wb-seg-btn"
                                style="padding:4px 6px;min-width:26px;display:inline-flex;align-items:center;justify-content:center;"
                                title="Extract all PDF pages onto canvas"
                                aria-label="Extract all PDF pages"
                                on:click=move |_| {
                                    let eid = id_ext_one.clone();
                                    let pages_fallback = pages_one.clone();
                                    let pdf_aid = aid_one.clone();
                                    let cov_aid = cov_one.clone();
                                    let persist_fn = p_bar_one.clone();
                                    let target_indices: Vec<usize> = (0..total.min(100)).collect();
                                    let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                    wasm_bindgen_futures::spawn_local(async move {
                                        let handle_opt = ensure_pdf_live_handle(
                                            &eid,
                                            pdf_aid.as_deref(),
                                            uid_opt.as_deref(),
                                        )
                                        .await
                                        .ok();
                                        push_history();
                                        let pw = src_w.min(300.0);
                                        let ph = (src_h - 30.0).clamp(160.0, 390.0);
                                        let gap_x = 36.0;
                                        let gap_y = 36.0;
                                        let mut extracted = 0usize;
                                        let mut batch: Vec<WhiteboardElement> = Vec::new();
                                        let mut batch_urls: Vec<String> = Vec::new();
                                        let ts_base = now_ms();
                                        for page_idx in target_indices {
                                            crate::pdf_interop::yield_to_ui().await;
                                            let rendered: Option<(String, Vec<u8>, String)> =
                                                if let Some(u) = renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                    .filter(|s| s.starts_with("data:image/png"))
                                                    .or_else(|| {
                                                        pages_fallback
                                                            .get(page_idx)
                                                            .filter(|s| s.starts_with("data:image/png"))
                                                            .cloned()
                                                    })
                                                {
                                                    decode_base64_data_url(&u).map(|(m, b)| (m, b, u))
                                                } else if let Some(handle) = handle_opt {
                                                    crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                                        handle, (page_idx + 1) as u32, 2.5, 2800,
                                                    )
                                                    .await
                                                    .ok()
                                                    .map(|png| {
                                                        let u = encode_bytes_to_data_url("image/png", &png);
                                                        renderer::cache_pdf_page_url(&eid, page_idx, u.clone());
                                                        ("image/png".to_string(), png, u)
                                                    })
                                                } else if page_idx == 0 {
                                                    if let Some(ref cid) = cov_aid {
                                                        if let Some((m, b)) = get_wb_asset_bytes(cid).await {
                                                            let u = encode_bytes_to_data_url(&m, &b);
                                                            Some((m, b, u))
                                                        } else if let Some(ref uid) = uid_opt {
                                                            download_wb_asset_bytes(uid, cid).await.ok().map(|(m, b)| {
                                                                let u = encode_bytes_to_data_url(&m, &b);
                                                                (m, b, u)
                                                            })
                                                        } else {
                                                            None
                                                        }
                                                    } else {
                                                        renderer::get_cached_pdf_page_url(&eid, 0)
                                                            .or_else(|| pages_fallback.first().and_then(crate::storage::pdf_snapshot_url))
                                                            .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                    }
                                                } else {
                                                    renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                        .or_else(|| pages_fallback.get(page_idx).filter(|s| !s.is_empty()).cloned())
                                                        .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                };
                                            if let Some((mime, bytes, u)) = rendered {
                                                let img_aid = compute_wb_asset_id("img", &bytes);
                                                cache_wb_asset_bytes(&img_aid, &mime, bytes);
                                                let col = (extracted % 3) as f64;
                                                let row = (extracted / 3) as f64;
                                                batch_urls.push(u);
                                                batch.push(WhiteboardElement {
                                                    id: next_uid("pdfpg"),
                                                    x: src_x + src_w + 40.0 + col * (pw + gap_x),
                                                    y: src_y + row * (ph + gap_y),
                                                    width: pw,
                                                    height: ph,
                                                    angle: 0.0,
                                                    seed: (ts_base as u32).wrapping_add(page_idx as u32).max(1),
                                                    style: ElementStyle::default(),
                                                    kind: ElementKind::Image {
                                                        data_url: String::new(),
                                                        natural_width: nat_w,
                                                        natural_height: nat_h,
                                                        crop: None,
                                                        asset_id: Some(img_aid),
                                                    },
                                                    group_ids: Vec::new(),
                                                    locked: false,
                                                    z_index: 0,
                                                    updated_at: ts_base,
                                                });
                                                extracted += 1;
                                            }
                                        }
                                        if batch.is_empty() {
                                            toast.error("Could not load PDF asset from cloud. Sign in or re-import PDF.");
                                            return;
                                        }
                                        let new_ids: HashSet<String> = batch.iter().map(|e| e.id.clone()).collect();
                                        let last_id = batch.last().map(|e| e.id.clone());
                                        let mut out = None;
                                        let _ = notebook.try_update(|nb_m| {
                                            if let Some(p) = nb_m.active_page_mut() {
                                                let mut max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                                for mut el in batch {
                                                    max_z += 1;
                                                    el.z_index = max_z;
                                                    p.elements.push(el);
                                                }
                                                p.updated_at = ts_base;
                                                nb_m.updated_at = ts_base;
                                                out = Some(nb_m.clone());
                                            }
                                        });
                                        for u in &batch_urls {
                                            preload_whiteboard_image(u, move || {
                                                scene_cache_sig.set_value(None);
                                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                            });
                                        }
                                        if let Some(lid) = last_id {
                                            let _ = last_written_element_id.try_set(Some(lid));
                                        }
                                        let _ = selected_ids.try_set(new_ids);
                                        toast.success(format!("Extracted all {extracted} pages."));
                                        if let Some(saved) = out {
                                            persist_fn(&saved);
                                        }
                                    });
                                }
                            >
                                <Icon kind=IconKind::ExtractAllPages size=15 />
                            </button>
                            <input
                                type="text"
                                placeholder="1,3-5"
                                title="Pages to extract (e.g. 1,3-5). Leave blank to extract all."
                                aria-label="PDF pages to extract"
                                style="width:68px;height:24px;padding:0 6px;font-size:11px;border-radius:6px;border:1px solid var(--border, #e2e8f0);background:var(--bg, #f8fafc);color:var(--text, #0f172a);outline:none;"
                                prop:value=move || pdf_extract_spec.get()
                                on:input=move |ev| {
                                    let _ = pdf_extract_spec.try_set(event_target_value(&ev));
                                }
                                on:keydown=move |ev: web_sys::KeyboardEvent| {
                                    ev.stop_propagation();
                                }
                            />
                            <button
                                type="button"
                                class="wb-seg-btn wb-seg-active"
                                style="padding:4px 6px;min-width:26px;display:inline-flex;align-items:center;justify-content:center;"
                                title="Extract specified pages (or all pages if blank)"
                                aria-label="Extract PDF pages"
                                on:click=move |_| {
                                    let eid = id_ext_all.clone();
                                    let pages_fallback = pages_all.clone();
                                    let pdf_aid = aid_all.clone();
                                    let cov_aid = cov_all.clone();
                                    let persist_fn = p_bar_all.clone();
                                    let raw_spec = pdf_extract_spec.get_untracked();
                                    let target_indices: Vec<usize> = if raw_spec.trim().is_empty() {
                                        (0..total.min(24)).collect()
                                    } else {
                                        let parsed = parse_pdf_page_spec(&raw_spec, total);
                                        if parsed.is_empty() {
                                            toast.error(format!("Enter valid page numbers (1-{total}), e.g. 1,3-5."));
                                            return;
                                        }
                                        parsed.into_iter().take(24).collect()
                                    };
                                    let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                    wasm_bindgen_futures::spawn_local(async move {
                                        let handle_opt = ensure_pdf_live_handle(
                                            &eid,
                                            pdf_aid.as_deref(),
                                            uid_opt.as_deref(),
                                        )
                                        .await
                                        .ok();
                                        let total_targets = target_indices.len();
                                        push_history();
                                        let pw = src_w.min(300.0);
                                        let ph = (src_h - 30.0).clamp(160.0, 390.0);
                                        let mut extracted = 0usize;
                                        let mut batch: Vec<WhiteboardElement> = Vec::new();
                                        let mut batch_urls: Vec<String> = Vec::new();
                                        let ts_base = now_ms();
                                        for (step_idx, page_idx) in target_indices.into_iter().enumerate() {
                                            crate::pdf_interop::yield_to_ui().await;
                                            let rendered: Option<(String, Vec<u8>, String)> =
                                                if let Some(u) = renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                    .filter(|s| s.starts_with("data:image/png"))
                                                    .or_else(|| {
                                                        pages_fallback
                                                            .get(page_idx)
                                                            .filter(|s| s.starts_with("data:image/png"))
                                                            .cloned()
                                                    })
                                                {
                                                    decode_base64_data_url(&u).map(|(m, b)| (m, b, u))
                                                } else if let Some(handle) = handle_opt {
                                                    crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                                        handle, (page_idx + 1) as u32, 2.5, 2800,
                                                    )
                                                    .await
                                                    .ok()
                                                    .map(|png| {
                                                        let u = encode_bytes_to_data_url("image/png", &png);
                                                        renderer::cache_pdf_page_url(&eid, page_idx, u.clone());
                                                        ("image/png".to_string(), png, u)
                                                    })
                                                } else if page_idx == 0 {
                                                    if let Some(ref cid) = cov_aid {
                                                        if let Some((m, b)) = get_wb_asset_bytes(cid).await {
                                                            let u = encode_bytes_to_data_url(&m, &b);
                                                            Some((m, b, u))
                                                        } else if let Some(ref uid) = uid_opt {
                                                            download_wb_asset_bytes(uid, cid).await.ok().map(|(m, b)| {
                                                                let u = encode_bytes_to_data_url(&m, &b);
                                                                (m, b, u)
                                                            })
                                                        } else {
                                                            None
                                                        }
                                                    } else {
                                                        renderer::get_cached_pdf_page_url(&eid, 0)
                                                            .or_else(|| pages_fallback.first().and_then(crate::storage::pdf_snapshot_url))
                                                            .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                    }
                                                } else {
                                                    renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                        .or_else(|| pages_fallback.get(page_idx).filter(|s| !s.is_empty()).cloned())
                                                        .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                };
                                            if let Some((mime, bytes, u)) = rendered {
                                                let img_aid = compute_wb_asset_id("img", &bytes);
                                                cache_wb_asset_bytes(&img_aid, &mime, bytes);
                                                let col = (extracted % 3) as f64;
                                                let row = (extracted / 3) as f64;
                                                batch_urls.push(u);
                                                batch.push(WhiteboardElement {
                                                    id: next_uid("pdfpg"),
                                                    x: src_x + src_w + 40.0 + col * (pw + 36.0),
                                                    y: src_y + row * (ph + 36.0),
                                                    width: pw,
                                                    height: ph,
                                                    angle: 0.0,
                                                    seed: (ts_base as u32).wrapping_add(page_idx as u32).max(1),
                                                    style: ElementStyle::default(),
                                                    kind: ElementKind::Image {
                                                        data_url: String::new(),
                                                        natural_width: nat_w,
                                                        natural_height: nat_h,
                                                        crop: None,
                                                        asset_id: Some(img_aid),
                                                    },
                                                    group_ids: Vec::new(),
                                                    locked: false,
                                                    z_index: 0,
                                                    updated_at: ts_base,
                                                });
                                                extracted += 1;
                                            }
                                            if batch.len() >= 4 || step_idx + 1 == total_targets {
                                                if !batch.is_empty() {
                                                    let to_insert = std::mem::take(&mut batch);
                                                    let urls = std::mem::take(&mut batch_urls);
                                                    let _ = notebook.try_update(|nb_m| {
                                                        if let Some(p) = nb_m.active_page_mut() {
                                                            let mut max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                                            for mut el in to_insert {
                                                                max_z += 1;
                                                                el.z_index = max_z;
                                                                p.elements.push(el);
                                                            }
                                                            p.updated_at = now_ms();
                                                            nb_m.updated_at = p.updated_at;
                                                        }
                                                    });
                                                    for u in &urls {
                                                        preload_whiteboard_image(u, move || {
                                                            scene_cache_sig.set_value(None);
                                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                        });
                                                    }
                                                }
                                            }
                                        }
                                        if extracted > 0 {
                                            if let Some(nb_done) = notebook.try_get_untracked() {
                                                persist_fn(&nb_done);
                                            }
                                            toast.success(format!("Extracted {extracted} PDF page{}.", if extracted == 1 { "" } else { "s" }));
                                        } else {
                                            toast.error("Could not load PDF asset from cloud. Sign in or re-import PDF.");
                                        }
                                    });
                                }
                            >
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                    <rect x="8" y="2" width="12" height="15" rx="2" />
                                    <path d="M4 6v14a2 2 0 0 0 2 2h10" />
                                </svg>
                            </button>
                        </div>
                    })
                }}

                // Inline Canvas Text Editor Overlay
                {move || {
                    let ed = editing_text.get()?;
                    let commit_blur = commit_text_edit.clone();
                    let commit_key = commit_text_edit.clone();
                    let line_h = (ed.font_size * 1.32).max(16.0);
                    let (box_w, box_h) = if ed.is_sticky {
                        (ed.wrap_width.unwrap_or(ed.width), ed.height)
                    } else if let Some(ww) = ed.wrap_width {
                        let wrapped = wrap_text_lines(&ed.text, ww.max(40.0), ed.font_size);
                        let h = ((wrapped.len().max(1) as f64) * line_h + 6.0).max(ed.height);
                        (ww.max(40.0), h)
                    } else {
                        let lines: Vec<&str> = ed.text.split('\n').collect();
                        let max_chars = lines
                            .iter()
                            .map(|l| l.chars().count())
                            .max()
                            .unwrap_or(0);
                        let w = ((max_chars as f64) * ed.font_size * 0.62 + 20.0)
                            .max(ed.font_size * 1.8)
                            .max(28.0);
                        let h = ((lines.len().max(1) as f64) * line_h + 6.0)
                            .max(line_h + 6.0);
                        (w, h)
                    };
                    let pad_x = if ed.is_sticky { 0.0 } else { 4.5 };
                    let pad_y = if ed.is_sticky { 0.0 } else { 2.5 };
                    Some(view! {
                        <textarea
                            node_ref=text_editor_ref
                            autofocus=true
                            class=if ed.is_sticky { "wb-text-editor wb-sticky-editor" } else { "wb-text-editor" }
                            style:left=format!("{}px", ed.screen_x - pad_x)
                            style:top=format!("{}px", ed.screen_y - pad_y)
                            style:width=format!("{box_w}px")
                            style:height=format!("{box_h}px")
                            style:min-width=if ed.is_sticky { format!("{}px", ed.width) } else { "24px".to_string() }
                            style:min-height=if ed.is_sticky { format!("{}px", ed.height) } else { format!("{}px", line_h + 4.0) }
                            style:background=if ed.is_sticky { "transparent" } else { "" }
                            style:border=if ed.is_sticky { "none" } else { "1.5px dashed rgba(99, 102, 241, 0.85)" }
                            style:box-shadow="none"
                            style:padding=if ed.is_sticky { "0" } else { "1px 3px" }
                            style:white-space=if ed.wrap_width.is_some() { "pre-wrap" } else { "pre" }
                            style:font-size=format!("{}px", ed.font_size)
                            style:font-family=ed.font_family.css_stack()
                            style:color=ed.color
                            style:text-align=match ed.align {
                                TextAlign::Left => "left",
                                TextAlign::Center => "center",
                                TextAlign::Right => "right",
                            }
                            prop:value=ed.text
                            on:input=move |ev| {
                                let val = event_target_value(&ev);
                                let _ = editing_text.try_update(|slot| {
                                    if let Some(s) = slot {
                                        s.text = val;
                                    }
                                });
                            }
                            on:blur=move |_| commit_blur()
                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                if ev.key() == "Escape" || (ev.key() == "Enter" && (ev.ctrl_key() || ev.meta_key())) {
                                    ev.prevent_default();
                                    commit_key();
                                }
                            }
                        />
                    })
                }}

                // Responsive non-overlapping Top Overlay Bar (Sidebar toggle + Tool Dock + Quick Controls)
                <div class="wb-topbar">
                // Top-Left Sidebar Toggle (when collapsed) + Active File Indicator
                {move || {
                    let (zen_mode, active_name) = notebook.with(|nb| {
                        (
                            nb.zen_mode,
                            if !nb.zen_mode {
                                nb.active_page()
                                    .map(|p| p.name.clone())
                                    .unwrap_or_else(|| "Notebook".to_string())
                            } else {
                                String::new()
                            },
                        )
                    });
                    (!zen_mode).then(|| {
                        let p_drawer = persist_for_sidebar.clone();
                        let page_title = format!("Pages — {active_name} (Ctrl+B)");
                        let page_aria = format!("Pages: {active_name}");
                        view! {
                            <div class="wb-top-left">
                                <button
                                    type="button"
                                    class="wb-pill-btn wb-top-icon-btn"
                                    title="Back to Notebook Library"
                                    aria-label="Back to Notebook Library"
                                    on:click=move |_| {
                                        let _ = editing_text.try_set(None);
                                        let _ = active_tool_tip.try_set(None);
                                        let _ = show_menu.try_set(false);
                                        let _ = show_more_tools.try_set(false);
                                        let _ = show_zoom_menu.try_set(false);
                                        let _ = context_menu.try_set(None);
                                        let _ = sidebar_open.try_set(false);
                                        let _ = selected_ids.try_set(HashSet::new());
                                        let _ = view_mode.try_set(WhiteboardViewMode::Library);
                                    }
                                >
                                    <Icon kind=IconKind::ArrowLeft size=15 />
                                </button>
                                <button
                                    type="button"
                                    class=move || if sidebar_open.get() { "wb-pill-btn wb-top-icon-btn active" } else { "wb-pill-btn wb-top-icon-btn" }
                                    title=page_title
                                    aria-label=page_aria
                                    aria-expanded=move || sidebar_open.get().to_string()
                                    on:click=move |_| {
                                        let _ = sidebar_open.try_update(|v| *v = !*v);
                                    }
                                >
                                    <Icon kind=IconKind::FileText size=14 />
                                </button>
                                {move || show_pages_drawer.get().then(|| view! {
                                    <EditorPagesPopover
                                        notebook=notebook
                                        selected_ids=selected_ids
                                        pages_open=sidebar_open
                                        view_mode=view_mode
                                        persist_notebook=p_drawer.clone()
                                    />
                                })}
                            </div>
                        }
                    })
                }}

                // Top Floating Excalidraw-Parity Tool Dock
                {move || {
                    (!notebook.with(|nb| nb.view_mode)).then(|| {
                        let tools = tool_buttons.clone();
                        view! {
                            <div
                                class="wb-dock"
                                role="toolbar"
                                aria-label="Whiteboard tools"
                                on:pointerdown=move |ev: web_sys::PointerEvent| {
                                    dock_drag_start.set_value(Some((ev.client_x() as f64, ev.client_y() as f64)));
                                    dock_drag_moved.set_value(false);
                                }
                                on:pointermove=move |ev: web_sys::PointerEvent| {
                                    if let Some((sx, sy)) = dock_drag_start.get_value() {
                                        let dx = (ev.client_x() as f64 - sx).abs();
                                        let dy = (ev.client_y() as f64 - sy).abs();
                                        if dx > 8.0 || dy > 8.0 {
                                            dock_drag_moved.set_value(true);
                                        }
                                    }
                                }
                                on:pointercancel=move |_| {
                                    dock_drag_start.set_value(None);
                                    dock_drag_moved.set_value(false);
                                }
                            >
                                <button
                                    type="button"
                                    class=move || if tool_locked.get() { "wb-dock-btn locked-on" } else { "wb-dock-btn" }
                                    aria-label="Lock tool (Q)"
                                    on:click=move |_| {
                                        if dock_drag_moved.get_value() {
                                            dock_drag_moved.set_value(false);
                                            dock_drag_start.set_value(None);
                                            return;
                                        }
                                        let mut now_locked = false;
                                        let _ = tool_locked.try_update(|v| {
                                            *v = !*v;
                                            now_locked = *v;
                                        });
                                        show_tool_tip(if now_locked {
                                            "Tool locked — Q".to_string()
                                        } else {
                                            "Tool unlocked — Q".to_string()
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::LockKeyhole size=15 />
                                    <span class="wb-dock-kbd">"Q"</span>
                                </button>
                                <button
                                    type="button"
                                    class=move || if pen_mode.get() { "wb-dock-btn active" } else { "wb-dock-btn" }
                                    aria-label="Toggle pen mode"
                                    on:click=move |_| {
                                        if dock_drag_moved.get_value() {
                                            dock_drag_moved.set_value(false);
                                            dock_drag_start.set_value(None);
                                            return;
                                        }
                                        let mut now_pen = false;
                                        let _ = pen_mode.try_update(|v| {
                                            *v = !*v;
                                            now_pen = *v;
                                        });
                                        show_tool_tip(if now_pen {
                                            "Pen mode on (stylus draws, touch pans)".to_string()
                                        } else {
                                            "Pen mode off".to_string()
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::PenTool size=15 />
                                </button>
                                <div class="wb-dock-sep" />
                                {tools.into_iter().map(|(tool, label, badge, shortcut_hint, icon)| {
                                    let t_check = tool.clone();
                                    let t_click = tool.clone();
                                    let t_icon = tool.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || {
                                                let cur = active_tool.get();
                                                let is_active = if t_check == WhiteboardTool::Select {
                                                    matches!(cur, WhiteboardTool::Select | WhiteboardTool::Lasso)
                                                } else if t_check == WhiteboardTool::Pencil {
                                                    matches!(cur, WhiteboardTool::Pencil | WhiteboardTool::Highlighter)
                                                } else {
                                                    cur == t_check
                                                };
                                                if is_active { "wb-dock-btn active" } else { "wb-dock-btn" }
                                            }
                                            aria-label=format!("{label} ({shortcut_hint})")
                                            on:click=move |_| {
                                                if dock_drag_moved.get_value() {
                                                    dock_drag_moved.set_value(false);
                                                    dock_drag_start.set_value(None);
                                                    return;
                                                }
                                                if t_click == WhiteboardTool::Select {
                                                    stylus_temp_prev_tool.set_value(None);
                                                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Select);
                                                    let next = if cur == WhiteboardTool::Select {
                                                        WhiteboardTool::Lasso
                                                    } else {
                                                        WhiteboardTool::Select
                                                    };
                                                    let _ = last_tool.try_set(cur);
                                                    let _ = active_tool.try_set(next.clone());
                                                    show_tool_tip(tool_tip_label(&next).to_string());
                                                } else if t_click == WhiteboardTool::Pencil {
                                                    let cur = active_tool.try_get_untracked().unwrap_or(WhiteboardTool::Select);
                                                    let next = if cur == WhiteboardTool::Pencil {
                                                        WhiteboardTool::Highlighter
                                                    } else if cur == WhiteboardTool::Highlighter {
                                                        WhiteboardTool::Pencil
                                                    } else {
                                                        last_ink_tool.try_get_untracked().unwrap_or(WhiteboardTool::Pencil)
                                                    };
                                                    switch_tool(next);
                                                } else {
                                                    switch_tool(t_click.clone());
                                                }
                                            }
                                        >
                                            {move || {
                                                let effective_icon = if t_icon == WhiteboardTool::Select
                                                    && active_tool.get() == WhiteboardTool::Lasso
                                                {
                                                    IconKind::Lasso
                                                } else if t_icon == WhiteboardTool::Pencil
                                                    && (active_tool.get() == WhiteboardTool::Highlighter
                                                        || (!matches!(active_tool.get(), WhiteboardTool::Pencil | WhiteboardTool::Highlighter)
                                                            && last_ink_tool.get() == WhiteboardTool::Highlighter))
                                                {
                                                    IconKind::Highlighter
                                                } else {
                                                    icon
                                                };
                                                view! { <Icon kind=effective_icon size=16 /> }
                                            }}
                                            <span class="wb-dock-kbd">{badge}</span>
                                        </button>
                                    }
                                }).collect_view()}
                                <div class="wb-dock-sep" />
                                <div class="wb-more-wrap">
                                    <button
                                        type="button"
                                        class=move || {
                                            let more_active = matches!(
                                                active_tool.get(),
                                                WhiteboardTool::Image
                                                    | WhiteboardTool::Frame
                                                    | WhiteboardTool::StickyNote
                                                    | WhiteboardTool::Laser
                                                    | WhiteboardTool::BucketFill
                                            );
                                            if show_more_tools.get() || more_active {
                                                "wb-dock-btn active"
                                            } else {
                                                "wb-dock-btn"
                                            }
                                        }
                                        aria-label="More tools"
                                        aria-expanded=move || if show_more_tools.get() { "true" } else { "false" }
                                        aria-haspopup="menu"
                                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                                            ev.stop_propagation();
                                        }
                                        on:click=move |ev: web_sys::MouseEvent| {
                                            ev.stop_propagation();
                                            if dock_drag_moved.get_value() {
                                                dock_drag_moved.set_value(false);
                                                dock_drag_start.set_value(None);
                                                return;
                                            }
                                            let _ = show_menu.try_set(false);
                                            let _ = show_zoom_menu.try_set(false);
                                            let _ = show_more_tools.try_update(|v| *v = !*v);
                                        }
                                    >
                                        <Icon kind=IconKind::MoreVertical size=16 />
                                    </button>
                                </div>
                            </div>
                        }
                    })
                }}

                // Top-Right Quick Controls (Grid, Snap, Canvas Settings & Export Menu)
                {move || {
                    let zen_mode = notebook.with(|nb| nb.zen_mode);
                    let persist_grid = Arc::clone(&persist_for_quick_controls);
                    let persist_snap = Arc::clone(&persist_for_quick_controls);
                    let persist_bg = Arc::clone(&persist_for_quick_controls);
                    let persist_zen = Arc::clone(&persist_for_quick_controls);
                    let persist_view = Arc::clone(&persist_for_quick_controls);
                    let clr = clear_canvas.clone();

                    (!zen_mode).then(|| view! {
                        <div class="wb-top-right">
                            <div class=move || if pen_menu_open.get() || show_export_menu.get() { "wb-menu-wrap flyout-open" } else { "wb-menu-wrap" }>
                                <button
                                    node_ref=menu_btn_ref
                                    type="button"
                                    class="wb-pill-btn primary wb-menu-icon-btn"
                                    title="Menu"
                                    aria-label="Menu"
                                    on:click=move |_| {
                                        let _ = show_more_tools.try_set(false);
                                        let _ = show_zoom_menu.try_set(false);
                                        let _ = show_export_menu.try_set(false);
                                        let mut opening = false;
                                        let _ = show_menu.try_update(|v| {
                                            *v = !*v;
                                            opening = *v;
                                        });
                                        if opening {
                                            if let Some(win) = web_sys::window() {
                                                let cb = Closure::once(move || {
                                                    if let Some(el) = menu_scroll_ref.get_untracked() {
                                                        let can_down = el.scroll_height() > el.client_height() + 4
                                                            && el.scroll_top() + el.client_height() < el.scroll_height() - 6;
                                                        let _ = menu_can_scroll_down.try_set(can_down);
                                                    }
                                                });
                                                let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
                                                cb.forget();
                                            }
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::Menu size=15 />
                                </button>

                                {move || show_menu.get().then(|| {
                                    let p_grid = persist_grid.clone();
                                    let p_snap = persist_snap.clone();
                                    let p_bg = persist_bg.clone();
                                    let p_zen = persist_zen.clone();
                                    let p_view = persist_view.clone();
                                    let clr_fn = clr.clone();
                                    let (curr_bg, grid_on, snap_on, is_view) = notebook.with(|nb_now| {
                                        (
                                            nb_now.active_page().and_then(|p| p.background_color.clone()),
                                            nb_now.active_page().map(|p| p.grid_enabled).unwrap_or(true),
                                            nb_now.active_page().map(|p| p.snap_to_grid).unwrap_or(false),
                                            nb_now.view_mode,
                                        )
                                    });

                                    view! {
                                        <div
                                            class="wb-menu"
                                            node_ref=menu_scroll_ref
                                            on:scroll=move |_| {
                                                if let Some(el) = menu_scroll_ref.get_untracked() {
                                                    let can_down = el.scroll_height() > el.client_height() + 4
                                                        && el.scroll_top() + el.client_height() < el.scroll_height() - 6;
                                                    if menu_can_scroll_down.try_get_untracked() != Some(can_down) {
                                                        let _ = menu_can_scroll_down.try_set(can_down);
                                                    }
                                                }
                                            }
                                        >
                                            <div class="wb-menu-section-label">"Canvas & Grid"</div>
                                            <button
                                                type="button"
                                                class=if grid_on { "wb-menu-item active" } else { "wb-menu-item" }
                                                on:click=move |_| {
                                                    let mut out = None;
                                                    let _ = notebook.try_update(|nb_m| {
                                                        if let Some(p) = nb_m.active_page_mut() {
                                                            p.grid_enabled = !p.grid_enabled;
                                                            out = Some(nb_m.clone());
                                                        }
                                                    });
                                                    if let Some(saved) = out {
                                                        p_grid(&saved);
                                                    }
                                                }
                                            >
                                                <Icon kind=IconKind::Grid size=14 />
                                                <span>{if grid_on { "Grid: On" } else { "Grid: Off" }}</span>
                                                <span class="wb-menu-kbd">"Ctrl+'"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class=if snap_on { "wb-menu-item active" } else { "wb-menu-item" }
                                                on:click=move |_| {
                                                    let mut out = None;
                                                    let _ = notebook.try_update(|nb_m| {
                                                        if let Some(p) = nb_m.active_page_mut() {
                                                            p.snap_to_grid = !p.snap_to_grid;
                                                            out = Some(nb_m.clone());
                                                        }
                                                    });
                                                    if let Some(saved) = out {
                                                        p_snap(&saved);
                                                    }
                                                }
                                            >
                                                <Icon kind=IconKind::Magnet size=14 />
                                                <span>{if snap_on { "Snap to grid: On" } else { "Snap to grid: Off" }}</span>
                                            </button>
                                            <button
                                                type="button"
                                                class=move || if pen_menu_open.get() { "wb-menu-item active" } else { "wb-menu-item" }
                                                aria-haspopup="menu"
                                                aria-expanded=move || if pen_menu_open.get() { "true" } else { "false" }
                                                on:click=move |_| {
                                                    let _ = show_export_menu.try_set(false);
                                                    let _ = pen_menu_open.try_update(|v| *v = !*v);
                                                }
                                            >
                                                <Icon kind=IconKind::PenTool size=14 />
                                                <span>"Pen & Stylus"</span>
                                                <span class="wb-menu-kbd">"›"</span>
                                            </button>

                                            <div class="wb-menu-sep" />
                                            <div class="wb-menu-section-label">"Canvas background"</div>
                                            <div class="wb-bg-swatches">
                                                {CANVAS_BG_SWATCHES.into_iter().map(|(label, bg_opt)| {
                                                    let p_b = p_bg.clone();
                                                    let active = curr_bg.as_deref() == bg_opt;
                                                    let bg_css = bg_opt.unwrap_or(if is_dark.get() { "#000000" } else { "#ffffff" });
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class=if active { "wb-swatch active" } else { "wb-swatch" }
                                                            style:background-color=bg_css
                                                            title=label
                                                            on:click=move |_| {
                                                                let mut out = None;
                                                                let _ = notebook.try_update(|nb_m| {
                                                                    if let Some(p) = nb_m.active_page_mut() {
                                                                        p.background_color = bg_opt.map(|s| s.to_string());
                                                                        p.updated_at = now_ms();
                                                                        nb_m.updated_at = p.updated_at;
                                                                        out = Some(nb_m.clone());
                                                                    }
                                                                });
                                                                if let Some(saved) = out {
                                                                    p_b(&saved);
                                                                }
                                                            }
                                                        />
                                                    }
                                                }).collect_view()}
                                            </div>

                                            <div class="wb-menu-sep" />
                                            <button
                                                type="button"
                                                class="wb-menu-item"
                                                on:click=move |_| {
                                                    let _ = show_menu.try_set(false);
                                                    let mut out = None;
                                                    let _ = notebook.try_update(|nb_m| {
                                                        nb_m.zen_mode = !nb_m.zen_mode;
                                                        out = Some(nb_m.clone());
                                                    });
                                                    if let Some(saved) = out {
                                                        p_zen(&saved);
                                                    }
                                                }
                                            >
                                                <Icon kind=IconKind::Coffee size=14 />
                                                <span>"Zen mode"</span>
                                                <span class="wb-menu-kbd">"Alt+Z"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class="wb-menu-item"
                                                on:click=move |_| {
                                                    let _ = show_menu.try_set(false);
                                                    let mut out = None;
                                                    let _ = notebook.try_update(|nb_m| {
                                                        nb_m.view_mode = !nb_m.view_mode;
                                                        out = Some(nb_m.clone());
                                                    });
                                                    if let Some(saved) = out {
                                                        p_view(&saved);
                                                    }
                                                }
                                            >
                                                <Icon kind=if is_view { IconKind::EyeOff } else { IconKind::Eye } size=14 />
                                                <span>{if is_view { "Exit view mode" } else { "View mode (read-only)" }}</span>
                                                <span class="wb-menu-kbd">"Alt+R"</span>
                                            </button>

                                            <div class="wb-menu-sep" />
                                            <button
                                                type="button"
                                                class=move || {
                                                    if show_export_menu.get() {
                                                        "wb-menu-item active"
                                                    } else {
                                                        "wb-menu-item"
                                                    }
                                                }
                                                aria-haspopup="menu"
                                                aria-expanded=move || if show_export_menu.get() { "true" } else { "false" }
                                                on:click=move |ev: web_sys::MouseEvent| {
                                                    let _ = pen_menu_open.try_set(false);
                                                    if let Some(btn) = ev
                                                        .current_target()
                                                        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                                                    {
                                                        if let Ok(Some(wrap)) = btn.closest(".wb-menu-wrap") {
                                                            let btn_rect = btn.get_bounding_client_rect();
                                                            let wrap_rect = wrap.get_bounding_client_rect();
                                                            let rel_top = (btn_rect.top() - wrap_rect.top() - 8.0).max(0.0);
                                                            let win_h = web_sys::window()
                                                                .and_then(|w| w.inner_height().ok())
                                                                .and_then(|v| v.as_f64())
                                                                .unwrap_or(800.0);
                                                            let max_top = (win_h - wrap_rect.top() - 310.0).max(0.0);
                                                            let _ = export_flyout_top.try_set(Some(rel_top.min(max_top)));
                                                        }
                                                    }
                                                    let _ = show_export_menu.try_update(|v| *v = !*v);
                                                }
                                            >
                                                <Icon kind=IconKind::FileText size=14 />
                                                <span>"Export & Import"</span>
                                                <span class="wb-menu-kbd">"›"</span>
                                            </button>

                                            <div class="wb-menu-sep" />
                                            <button
                                                type="button"
                                                class="wb-menu-item danger"
                                                on:click=move |_| {
                                                    let _ = show_menu.try_set(false);
                                                    clr_fn();
                                                }
                                            >
                                                <Icon kind=IconKind::Trash2 size=14 />
                                                <span>"Reset active canvas"</span>
                                            </button>
                                            {move || menu_can_scroll_down.get().then(|| view! {
                                                <button
                                                    type="button"
                                                    class="wb-menu-scroll-cue"
                                                    title="Scroll down for more options"
                                                    aria-label="Scroll menu down"
                                                    on:click=move |_| {
                                                        if let Some(el) = menu_scroll_ref.get_untracked() {
                                                            el.set_scroll_top(el.scroll_top() + 140);
                                                        }
                                                    }
                                                >
                                                    <Icon kind=IconKind::ChevronDown size=13 />
                                                    <span>"More"</span>
                                                </button>
                                            })}
                                        </div>
                                    }
                                })}

                                {move || (show_menu.get() && show_export_menu.get()).then(|| view! {
                                    <div
                                        class="wb-menu-flyout wb-menu-flyout-export"
                                        style=move || {
                                            export_flyout_top
                                                .get()
                                                .map(|t| format!("--flyout-top: {:.0}px;", t))
                                                .unwrap_or_default()
                                        }
                                        role="menu"
                                        aria-label="Export & Import"
                                    >
                                        <button
                                            type="button"
                                            class="wb-menu-flyout-back"
                                            on:click=move |_| {
                                                let _ = show_export_menu.try_set(false);
                                            }
                                        >
                                            <Icon kind=IconKind::ArrowLeft size=14 />
                                            <span>"Export & Import"</span>
                                        </button>
                                        <div class="wb-menu-section-label">"Export & Import"</div>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                let _ = show_menu.try_set(false);
                                                let page_opt = notebook
                                                    .try_get_untracked()
                                                    .and_then(|nb_u| nb_u.active_page().cloned());
                                                let dark = is_dark.try_get_untracked().unwrap_or(false);
                                                if let Some(p) = page_opt {
                                                    let _ = ctx_toast.try_set(Some("Exporting PNG...".to_string()));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match export_page_png_data_url_async(&p, dark).await {
                                                            Ok(url) => {
                                                                trigger_download_data_url(&url, &format!("{}.png", p.name.replace(' ', "_")));
                                                                let _ = ctx_toast.try_set(None);
                                                                toast.success("Exported PNG.");
                                                            }
                                                            Err(e) => {
                                                                let _ = ctx_toast.try_set(None);
                                                                toast.error(e);
                                                            }
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Image size=14 />
                                            <span>"Export canvas as PNG"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                let _ = show_menu.try_set(false);
                                                if let Some(nb_u) = notebook.try_get_untracked() {
                                                    if let Some(p) = nb_u.active_page() {
                                                        let svg = export_page_to_svg(p, is_dark.try_get_untracked().unwrap_or(false));
                                                        trigger_download_bytes(svg.as_bytes(), "image/svg+xml", &format!("{}.svg", p.name.replace(' ', "_")));
                                                        toast.success("Exported SVG.");
                                                    }
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Code2 size=14 />
                                            <span>"Export canvas as SVG"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            on:click=move |_| {
                                                let _ = show_menu.try_set(false);
                                                let page_opt = notebook
                                                    .try_get_untracked()
                                                    .and_then(|nb_u| nb_u.active_page().cloned());
                                                let dark = is_dark.try_get_untracked().unwrap_or(false);
                                                if let Some(p) = page_opt {
                                                    let filename = format!("{}.pdf", p.name.replace(' ', "_"));
                                                    let _ = ctx_toast.try_set(Some("Exporting high-res PDF...".to_string()));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match export_canvas_to_pdf_bytes_async(&p, dark, |msg| {
                                                            let _ = ctx_toast.try_set(Some(msg.to_string()));
                                                        }).await {
                                                            Ok(bytes) => {
                                                                trigger_download_bytes(&bytes, "application/pdf", &filename);
                                                                let _ = ctx_toast.try_set(None);
                                                                toast.success("Exported Canvas PDF.");
                                                            }
                                                            Err(e) => {
                                                                let _ = ctx_toast.try_set(None);
                                                                toast.error(e);
                                                            }
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::FileText size=14 />
                                            <span>"Export canvas as PDF"</span>
                                        </button>
                                    </div>
                                })}

                                {move || (show_menu.get() && pen_menu_open.get()).then(|| view! {
                                    <div class="wb-menu-flyout" role="menu" aria-label="Pen & Stylus gestures">
                                        <button
                                            type="button"
                                            class="wb-menu-flyout-back"
                                            on:click=move |_| {
                                                let _ = pen_menu_open.try_set(false);
                                            }
                                        >
                                            <Icon kind=IconKind::ArrowLeft size=14 />
                                            <span>"Canvas & Gestures"</span>
                                        </button>
                                        <div class="wb-menu-section-label">"Canvas & Gestures"</div>
                                        <label
                                            class=move || if two_finger_tap_undo.get() { "wb-menu-toggle-row is-on" } else { "wb-menu-toggle-row" }
                                        >
                                            <span class="wb-menu-toggle-label">"Two-finger tap to Undo"</span>
                                            <span class="wb-menu-switch">
                                                <input
                                                    type="checkbox"
                                                    class="wb-menu-switch-input"
                                                    prop:checked=move || two_finger_tap_undo.get()
                                                    on:change=move |ev| {
                                                        let _ = two_finger_tap_undo.try_set(event_target_checked(&ev));
                                                    }
                                                />
                                                <span class="wb-menu-switch-track">
                                                    <span class="wb-menu-switch-thumb" />
                                                </span>
                                            </span>
                                        </label>
                                        <label
                                            class=move || if stylus_hover_dot.get() { "wb-menu-toggle-row is-on" } else { "wb-menu-toggle-row" }
                                        >
                                            <span class="wb-menu-toggle-label">"Stylus hover dot"</span>
                                            <span class="wb-menu-switch">
                                                <input
                                                    type="checkbox"
                                                    class="wb-menu-switch-input"
                                                    prop:checked=move || stylus_hover_dot.get()
                                                    on:change=move |ev| {
                                                        let next = event_target_checked(&ev);
                                                        let _ = stylus_hover_dot.try_set(next);
                                                        if !next {
                                                            hide_dom_cursor(&cursor_dom_ref);
                                                        }
                                                    }
                                                />
                                                <span class="wb-menu-switch-track">
                                                    <span class="wb-menu-switch-thumb" />
                                                </span>
                                            </span>
                                        </label>
                                        <label
                                            class=move || if hold_to_shape.get() { "wb-menu-toggle-row is-on" } else { "wb-menu-toggle-row" }
                                        >
                                            <span class="wb-menu-toggle-label">"Hold to create shapes & lines"</span>
                                            <span class="wb-menu-switch">
                                                <input
                                                    type="checkbox"
                                                    class="wb-menu-switch-input"
                                                    prop:checked=move || hold_to_shape.get()
                                                    on:change=move |ev| {
                                                        let _ = hold_to_shape.try_set(event_target_checked(&ev));
                                                    }
                                                />
                                                <span class="wb-menu-switch-track">
                                                    <span class="wb-menu-switch-thumb" />
                                                </span>
                                            </span>
                                        </label>
                                        <label
                                            class=move || if scribble_to_erase.get() { "wb-menu-toggle-row is-on" } else { "wb-menu-toggle-row" }
                                        >
                                            <span class="wb-menu-toggle-label">"Scribble to erase"</span>
                                            <span class="wb-menu-switch">
                                                <input
                                                    type="checkbox"
                                                    class="wb-menu-switch-input"
                                                    prop:checked=move || scribble_to_erase.get()
                                                    on:change=move |ev| {
                                                        let _ = scribble_to_erase.try_set(event_target_checked(&ev));
                                                    }
                                                />
                                                <span class="wb-menu-switch-track">
                                                    <span class="wb-menu-switch-thumb" />
                                                </span>
                                            </span>
                                        </label>
                                        <button
                                            type="button"
                                            class="wb-menu-item wb-menu-flyout-more"
                                            on:click=move |_| {
                                                let _ = show_menu.try_set(false);
                                                let _ = pen_settings_open.try_set(true);
                                            }
                                        >
                                            <span>"More options…"</span>
                                            <span class="wb-menu-kbd">"›"</span>
                                        </button>
                                    </div>
                                })}
                            </div>
                        </div>
                    })
                }}
                </div>

                // Two-Mode Eraser Sub-bar (Stroke delete vs Precision point split)
                {move || {
                    (!notebook.with(|nb| nb.view_mode) && active_tool.get() == WhiteboardTool::Eraser).then(|| view! {
                        <div class="wb-eraser-bar" role="toolbar" aria-label="Eraser mode">
                            <button
                                type="button"
                                class=move || if eraser_mode.get() == EraserMode::Stroke { "wb-eraser-btn active" } else { "wb-eraser-btn" }
                                title="Stroke eraser: removes whole elements touched"
                                on:click=move |_| {
                                    let _ = eraser_mode.try_set(EraserMode::Stroke);
                                }
                            >
                                <Icon kind=IconKind::Eraser size=13 />
                                <span>"Stroke"</span>
                            </button>
                            <button
                                type="button"
                                class=move || if eraser_mode.get() == EraserMode::Point { "wb-eraser-btn active" } else { "wb-eraser-btn" }
                                title="Precision point eraser: splits freehand strokes locally"
                                on:click=move |_| {
                                    let _ = eraser_mode.try_set(EraserMode::Point);
                                }
                            >
                                <span>"Point"</span>
                            </button>
                            {move || (eraser_mode.get() == EraserMode::Point).then(|| view! {
                                <label class="wb-eraser-size">
                                    <span>{move || format!("{}px", eraser_radius.get().round() as i32)}</span>
                                    <input
                                        type="range"
                                        min="6"
                                        max="40"
                                        prop:value=move || format!("{}", eraser_radius.get().round() as i32)
                                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                                            ev.stop_propagation();
                                        }
                                        on:mousedown=move |ev: web_sys::MouseEvent| {
                                            ev.stop_propagation();
                                        }
                                        on:input=move |ev| {
                                            if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                                let _ = eraser_radius.try_set(v.clamp(6.0, 40.0));
                                            }
                                        }
                                    />
                                </label>
                            })}
                        </div>
                    })
                }}

                // Laser Pointer Context Bar (Color & Type selector)
                {move || {
                    (!notebook.with(|nb| nb.view_mode) && active_tool.get() == WhiteboardTool::Laser).then(|| view! {
                        <div class="wb-eraser-bar" role="toolbar" aria-label="Laser pointer options">
                            {["#ef4444", "#3b82f6", "#22c55e", "#f97316", "#a855f7"].into_iter().map(|c| {
                                view! {
                                    <button
                                        type="button"
                                        class=move || if laser_color.get().eq_ignore_ascii_case(c) { "wb-swatch active" } else { "wb-swatch" }
                                        style:background-color=c
                                        title=format!("Laser color {c}")
                                        on:click=move |_| {
                                            let _ = laser_color.try_set(c.to_string());
                                        }
                                    />
                                }
                            }).collect_view()}
                            <input
                                type="color"
                                class="wb-color-picker"
                                title="Custom laser color"
                                prop:value=move || laser_color.get()
                                on:input=move |ev| {
                                    let _ = laser_color.try_set(event_target_value(&ev));
                                }
                            />
                            <div class="wb-swatch-sep" aria-hidden="true" />
                            {[(LaserStyle::Beam, "Beam"), (LaserStyle::Dot, "Dot"), (LaserStyle::Trail, "Trail")].into_iter().map(|(st, lbl)| {
                                view! {
                                    <button
                                        type="button"
                                        class=move || if laser_style.get() == st { "wb-eraser-btn active" } else { "wb-eraser-btn" }
                                        title=format!("Laser style: {lbl}")
                                        on:click=move |_| {
                                            let _ = laser_style.try_set(st);
                                        }
                                    >
                                        <span>{lbl}</span>
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    })
                }}

                // Left Floating Excalidraw-Parity Properties Panel
                {move || show_properties.get().then(|| {
                    let upd_stroke = update_selected_elements.clone();
                    let upd_stroke_pick = update_selected_elements.clone();
                    let upd_op_preview = preview_selected_elements.clone();
                    let upd_op_commit = commit_slider_drag.clone();
                    let update_background = update_selected_elements.clone();
                    let update_stroke = update_selected_elements.clone();
                    let update_pressure = update_selected_elements.clone();
                    let update_shape = update_selected_elements.clone();
                    let update_arrow = update_selected_elements.clone();
                    let update_typography = update_selected_elements.clone();
                    let p_pdf_nav = persist_notebook.clone();
                    let p_pdf_ext = persist_notebook.clone();
                    let p_pdf_ext_all = persist_notebook.clone();
                    let req_pdf_panel = Arc::clone(&req_pdf_for_props);
                    let p_crop_reset = persist_notebook.clone();
                    let push_pdf = push_history;
                    let z_ord = adjust_z_order.clone();
                    let al_sel = align_selected.clone();
                    let grp = toggle_group.clone();
                    let lck = toggle_lock.clone();
                    let dup = duplicate_selected.clone();
                    let del = delete_selected.clone();

                    let upd_sw_slider = StoredValue::new_local(preview_selected_elements.clone());
                    let upd_sw_commit = StoredValue::new_local(commit_slider_drag.clone());
                    let upd_sw_num = update_selected_elements.clone();

                    // Tool/selection-aware context for Excalidraw-parity properties panel
                    let prop_ctx = Memo::new(move |_| {
                        let tool = active_tool.get();
                        let sel = selected_ids.get();
                        if matches!(tool, WhiteboardTool::Select | WhiteboardTool::Lasso)
                            && !sel.is_empty()
                        {
                            if let Some(res) = notebook.with(|nb_now| {
                                nb_now.active_page().map(|p| {
                                    let mut has_pen = false;
                                    let mut has_shape = false;
                                    let mut has_line = false;
                                    let mut has_arrow = false;
                                    let mut has_text = false;
                                    let mut has_sticky = false;
                                    for e in p.elements.iter().filter(|e| sel.contains(&e.id)) {
                                        match &e.kind {
                                            ElementKind::Freehand { .. } => has_pen = true,
                                            ElementKind::Rectangle
                                            | ElementKind::Diamond
                                            | ElementKind::Ellipse
                                            | ElementKind::Frame { .. } => has_shape = true,
                                            ElementKind::Line { .. } => has_line = true,
                                            ElementKind::Arrow { .. } => has_arrow = true,
                                            ElementKind::Text { .. } => has_text = true,
                                            ElementKind::StickyNote { .. } => has_sticky = true,
                                            _ => {}
                                        }
                                    }
                                    (has_pen, has_shape, has_line, has_arrow, has_text, has_sticky)
                                })
                            }) {
                                return res;
                            }
                        }
                        (
                            matches!(
                                tool,
                                WhiteboardTool::Pencil
                                    | WhiteboardTool::Highlighter
                                    | WhiteboardTool::Custom(_)
                            ),
                            matches!(
                                tool,
                                WhiteboardTool::Rectangle
                                    | WhiteboardTool::Diamond
                                    | WhiteboardTool::Ellipse
                                    | WhiteboardTool::Frame
                            ),
                            tool == WhiteboardTool::Line,
                            tool == WhiteboardTool::Arrow,
                            tool == WhiteboardTool::Text,
                            tool == WhiteboardTool::StickyNote,
                        )
                    });

                    // Effective inspector values: reflect active selection when non-empty,
                    // otherwise fall back to future drawing defaults.
                    #[derive(Clone, PartialEq)]
                    struct InspectorValues {
                        stroke_color: String,
                        fill_color: String,
                        fill_style: FillStyle,
                        stroke_width: f64,
                        stroke_style: StrokeStyle,
                        simulate_pressure: bool,
                        roughness: u8,
                        roundness: f64,
                        opacity: f64,
                        routing: ArrowRouting,
                        start_head: Arrowhead,
                        end_head: Arrowhead,
                        font_size: f64,
                        font_family: FontFamily,
                        text_align: TextAlign,
                    }

                    let inspector_vals = Memo::new(move |_| {
                        let _ = inspector_preview_tick.get();
                        let sel = selected_ids.get();
                        let is_hl_tool = active_tool.get() == WhiteboardTool::Highlighter;
                        let def_style = if is_hl_tool {
                            highlighter_style.get()
                        } else {
                            default_style.get()
                        };
                        let mut vals = InspectorValues {
                            stroke_color: def_style.stroke_color,
                            fill_color: def_style.fill_color,
                            fill_style: def_style.fill_style,
                            stroke_width: def_style.stroke_width,
                            stroke_style: def_style.stroke_style,
                            simulate_pressure: !is_hl_tool && pressure_enabled.get(),
                            roughness: def_style.roughness,
                            roundness: def_style.roundness,
                            opacity: def_style.opacity,
                            routing: default_routing.get(),
                            start_head: default_start_head.get(),
                            end_head: default_end_head.get(),
                            font_size: default_font_size.get(),
                            font_family: default_font_family.get(),
                            text_align: default_text_align.get(),
                        };
                        if !sel.is_empty() {
                            notebook.with(|nb_now| {
                                if let Some(p) = nb_now.active_page() {
                                    let selected: Vec<&WhiteboardElement> = p
                                        .elements
                                        .iter()
                                        .filter(|e| sel.contains(&e.id))
                                        .collect();
                                    if let Some(first) = selected.first() {
                                        vals.opacity = first.style.opacity;
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Freehand { .. }
                                                    | ElementKind::Rectangle
                                                    | ElementKind::Diamond
                                                    | ElementKind::Ellipse
                                                    | ElementKind::Frame { .. }
                                                    | ElementKind::Line { .. }
                                                    | ElementKind::Arrow { .. }
                                                    | ElementKind::Text { .. }
                                                    | ElementKind::StickyNote { .. }
                                            )
                                        }) {
                                            vals.stroke_color = el.style.stroke_color.clone();
                                        } else {
                                            vals.stroke_color = first.style.stroke_color.clone();
                                        }
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Freehand { .. }
                                                    | ElementKind::Rectangle
                                                    | ElementKind::Diamond
                                                    | ElementKind::Ellipse
                                                    | ElementKind::Frame { .. }
                                                    | ElementKind::Line { .. }
                                                    | ElementKind::Arrow { .. }
                                            )
                                        }) {
                                            vals.stroke_width = el.style.stroke_width;
                                            vals.stroke_style = el.style.stroke_style;
                                        }
                                        if let Some(el) = selected
                                            .iter()
                                            .find(|e| matches!(e.kind, ElementKind::Freehand { .. }))
                                        {
                                            vals.simulate_pressure = el.style.simulate_pressure;
                                        }
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Rectangle
                                                    | ElementKind::Diamond
                                                    | ElementKind::Ellipse
                                                    | ElementKind::Frame { .. }
                                                    | ElementKind::StickyNote { .. }
                                            )
                                        }) {
                                            vals.fill_color = el.style.fill_color.clone();
                                            vals.fill_style = el.style.fill_style;
                                        }
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Rectangle
                                                    | ElementKind::Diamond
                                                    | ElementKind::Ellipse
                                                    | ElementKind::Frame { .. }
                                                    | ElementKind::Line { .. }
                                                    | ElementKind::Arrow { .. }
                                            )
                                        }) {
                                            vals.roughness = el.style.roughness;
                                        }
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Rectangle
                                                    | ElementKind::Diamond
                                                    | ElementKind::Ellipse
                                                    | ElementKind::Frame { .. }
                                            )
                                        }) {
                                            vals.roundness = el.style.roundness;
                                        }
                                        if let Some(el) = selected
                                            .iter()
                                            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
                                        {
                                            if let ElementKind::Arrow {
                                                routing,
                                                start_head,
                                                end_head,
                                                ..
                                            } = &el.kind
                                            {
                                                vals.routing = *routing;
                                                vals.start_head = *start_head;
                                                vals.end_head = *end_head;
                                            }
                                        }
                                        if let Some(el) = selected.iter().find(|e| {
                                            matches!(
                                                e.kind,
                                                ElementKind::Text { .. }
                                                    | ElementKind::StickyNote { .. }
                                            )
                                        }) {
                                            match &el.kind {
                                                ElementKind::Text {
                                                    font_size,
                                                    font_family,
                                                    align,
                                                    ..
                                                }
                                                | ElementKind::StickyNote {
                                                    font_size,
                                                    font_family,
                                                    align,
                                                    ..
                                                } => {
                                                    vals.font_size = *font_size;
                                                    vals.font_family = *font_family;
                                                    vals.text_align = *align;
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                            });
                        }
                        vals
                    });

                    // Horizontal drag-to-scroll for stylus & mouse on the compact toolstrip (.wb-props)
                    // so pen drags scroll left/right immediately without native touch-scroll limitations.
                    let props_drag_scroll =
                        StoredValue::new_local(Option::<(i32, f64, f64, bool)>::None);

                    view! {
                        <aside
                            class="wb-props"
                            aria-label="Element properties"
                            on:pointerdown=move |ev: web_sys::PointerEvent| {
                                let ptype = ev.pointer_type();
                                let is_pen_or_mouse = ptype == "pen"
                                    || ptype == "mouse"
                                    || is_stylus_pointer_with_type(&ev, &ptype);
                                if !is_pen_or_mouse || ev.button() != 0 {
                                    return;
                                }
                                let is_form_ctrl = ev
                                    .target()
                                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                                    .is_some_and(|el| {
                                        el.closest("input, select, textarea").ok().flatten().is_some()
                                    });
                                if is_form_ctrl {
                                    return;
                                }
                                let Some(aside) = ev
                                    .current_target()
                                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                else {
                                    return;
                                };
                                if aside.scroll_width() <= aside.client_width() + 2 {
                                    return;
                                }
                                props_drag_scroll.set_value(Some((
                                    ev.pointer_id(),
                                    ev.client_x() as f64,
                                    aside.scroll_left() as f64,
                                    false,
                                )));
                            }
                            on:pointermove=move |ev: web_sys::PointerEvent| {
                                let pid = ev.pointer_id();
                                let Some((track_pid, start_x, start_scroll, mut did_drag)) =
                                    props_drag_scroll.get_value()
                                else {
                                    return;
                                };
                                if track_pid != pid {
                                    return;
                                }
                                let Some(aside) = ev
                                    .current_target()
                                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                else {
                                    return;
                                };
                                let dx = ev.client_x() as f64 - start_x;
                                if !did_drag && dx.abs() > 4.0 {
                                    did_drag = true;
                                    let _ = aside.set_pointer_capture(pid);
                                    props_drag_scroll.set_value(Some((
                                        track_pid,
                                        start_x,
                                        start_scroll,
                                        true,
                                    )));
                                }
                                if did_drag {
                                    ev.prevent_default();
                                    aside.set_scroll_left((start_scroll - dx).round() as i32);
                                }
                            }
                            on:pointerup=move |ev: web_sys::PointerEvent| {
                                let pid = ev.pointer_id();
                                if let Some((track_pid, _, _, did_drag)) =
                                    props_drag_scroll.get_value()
                                {
                                    if track_pid == pid {
                                        props_drag_scroll.set_value(None);
                                        if did_drag {
                                            if let Some(aside) = ev
                                                .current_target()
                                                .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                            {
                                                let _ = aside.release_pointer_capture(pid);
                                            }
                                        }
                                    }
                                }
                            }
                            on:pointercancel=move |ev: web_sys::PointerEvent| {
                                let pid = ev.pointer_id();
                                if let Some((track_pid, _, _, did_drag)) =
                                    props_drag_scroll.get_value()
                                {
                                    if track_pid == pid {
                                        props_drag_scroll.set_value(None);
                                        if did_drag {
                                            if let Some(aside) = ev
                                                .current_target()
                                                .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                            {
                                                let _ = aside.release_pointer_capture(pid);
                                            }
                                        }
                                    }
                                }
                            }
                        >
                            // Quick Pen | Highlighter mode toggle when no elements are selected
                            {move || {
                                let tool = active_tool.get();
                                let show_ink_switch = selected_ids.get().is_empty()
                                    && matches!(tool, WhiteboardTool::Pencil | WhiteboardTool::Highlighter);
                                show_ink_switch.then(move || view! {
                                    <div class="wb-prop-group">
                                        <div class="wb-seg wb-seg-2">
                                            <button
                                                type="button"
                                                class=move || if active_tool.get() == WhiteboardTool::Pencil { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                aria-label="Pen"
                                                on:click=move |_| switch_tool(WhiteboardTool::Pencil)
                                            >
                                                <Icon kind=IconKind::Pencil size=14 />
                                                <span>"Pen"</span>
                                            </button>
                                            <button
                                                type="button"
                                                class=move || if active_tool.get() == WhiteboardTool::Highlighter { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                aria-label="Highlighter"
                                                on:click=move |_| switch_tool(WhiteboardTool::Highlighter)
                                            >
                                                <Icon kind=IconKind::Highlighter size=14 />
                                                <span>"Highlighter"</span>
                                            </button>
                                        </div>
                                    </div>
                                })
                            }}
                            // Stroke Color (hidden for pure media selections like Image/PDF/FileCard)
                            {move || {
                                let (has_pen, has_shape, has_line, has_arrow, has_text, has_sticky) = prop_ctx.get();
                                let show_stroke = has_pen || has_shape || has_line || has_arrow || has_text || has_sticky;
                                let u_stroke = upd_stroke.clone();
                                let u_stroke_pick = upd_stroke_pick.clone();
                                show_stroke.then(move || {
                                    let u_pop = u_stroke.clone();
                                    let u_pick_pop = u_stroke_pick.clone();
                                    let is_hl_mode = active_tool.get() == WhiteboardTool::Highlighter
                                        && selected_ids.get().is_empty();
                                    let swatches = if is_hl_mode { HIGHLIGHTER_SWATCHES } else { STROKE_SWATCHES };
                                    view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">{if is_hl_mode { "Highlighter" } else { "Stroke" }}</span>
                                        <div class="wb-swatches">
                                            {swatches.into_iter().map(|c| {
                                                let u = u_stroke.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().stroke_color.eq_ignore_ascii_case(c) { "wb-swatch active" } else { "wb-swatch" }
                                                        style:background-color=c
                                                        title=c
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                update_tool_style(|s| s.stroke_color = c.to_string());
                                                            } else {
                                                                u(Rc::new(move |el| el.style.stroke_color = c.to_string()));
                                                            }
                                                        }
                                                    />
                                                }
                                            }).collect_view()}
                                            <div class="wb-swatch-sep" aria-hidden="true" />
                                            <button
                                                type="button"
                                                class=move || {
                                                    let open = open_color_popover.get() == Some("stroke");
                                                    let is_tr = inspector_vals.get().stroke_color == "transparent";
                                                    match (open, is_tr) {
                                                        (true, true) => "wb-color-trigger transparent open",
                                                        (true, false) => "wb-color-trigger open",
                                                        (false, true) => "wb-color-trigger transparent",
                                                        (false, false) => "wb-color-trigger",
                                                    }
                                                }
                                                style:background-color=move || {
                                                    let c = inspector_vals.get().stroke_color;
                                                    if c == "transparent" { String::new() } else { c }
                                                }
                                                title="Open stroke color presets, shades & custom wheel"
                                                aria-label="Open stroke color picker"
                                                on:click=move |_| {
                                                    let _ = open_color_popover.try_update(|v| {
                                                        *v = if *v == Some("stroke") { None } else { Some("stroke") };
                                                    });
                                                }
                                            />
                                        </div>
                                        {move || {
                                            let u_preset = u_pop.clone();
                                            let u_shade = u_pop.clone();
                                            let u_hex = u_pick_pop.clone();
                                            let u_wheel = u_pick_pop.clone();
                                            (open_color_popover.get() == Some("stroke")).then(move || {
                                                let active_col = inspector_vals.get().stroke_color;
                                                let shades = shades_for_color(&active_col);
                                                view! {
                                                    <div class="wb-color-popover">
                                                        <span class="wb-color-pop-title">"Colors"</span>
                                                        <div class="wb-color-grid">
                                                            {POPOVER_PRESETS.into_iter().map(|(name, stroke_hex, _)| {
                                                                let u = u_preset.clone();
                                                                let is_tr = stroke_hex == "transparent";
                                                                view! {
                                                                    <button
                                                                        type="button"
                                                                        class=move || {
                                                                            let active = inspector_vals.get().stroke_color.eq_ignore_ascii_case(stroke_hex);
                                                                            match (active, is_tr) {
                                                                                (true, true) => "wb-swatch transparent active",
                                                                                (true, false) => "wb-swatch active",
                                                                                (false, true) => "wb-swatch transparent",
                                                                                (false, false) => "wb-swatch",
                                                                            }
                                                                        }
                                                                        style:background-color=if is_tr { "" } else { stroke_hex }
                                                                        title=name
                                                                        on:click=move |_| {
                                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                                update_tool_style(|s| s.stroke_color = stroke_hex.to_string());
                                                                            } else {
                                                                                u(Rc::new(move |el| el.style.stroke_color = stroke_hex.to_string()));
                                                                            }
                                                                        }
                                                                    />
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                        <span class="wb-color-pop-title">"Shades"</span>
                                                        <div class="wb-shade-row">
                                                            {shades.into_iter().enumerate().map(|(idx, sh)| {
                                                                let u = u_shade.clone();
                                                                let sh_click = sh.clone();
                                                                let sh_cls = sh.clone();
                                                                let sh_bg = sh.clone();
                                                                let lbl = format!("S{}", idx + 1);
                                                                view! {
                                                                    <button
                                                                        type="button"
                                                                        class=move || if inspector_vals.get().stroke_color.eq_ignore_ascii_case(&sh_cls) { "wb-shade-btn active" } else { "wb-shade-btn" }
                                                                        style:background-color=sh_bg
                                                                        title=sh
                                                                        on:click=move |_| {
                                                                            let c = sh_click.clone();
                                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                                update_tool_style(|s| s.stroke_color = c);
                                                                            } else {
                                                                                u(Rc::new(move |el| el.style.stroke_color = c.clone()));
                                                                            }
                                                                        }
                                                                    >{lbl}</button>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                        <span class="wb-color-pop-title">"Hex code & Custom wheel"</span>
                                                        <div class="wb-hex-row">
                                                            <input
                                                                type="text"
                                                                class="wb-hex-input"
                                                                aria-label="Stroke hex color"
                                                                prop:value=move || inspector_vals.get().stroke_color
                                                                on:change=move |ev| {
                                                                    let raw = event_target_value(&ev).trim().to_string();
                                                                    if raw == "transparent" || parse_hex_rgb(&raw).is_some() {
                                                                        if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                            update_tool_style(|s| s.stroke_color = raw);
                                                                        } else {
                                                                            u_hex(Rc::new(move |el| el.style.stroke_color = raw.clone()));
                                                                        }
                                                                    }
                                                                }
                                                            />
                                                            <input
                                                                type="color"
                                                                class="wb-color-picker"
                                                                title="Custom color wheel"
                                                                prop:value=move || {
                                                                    let sc = inspector_vals.get().stroke_color;
                                                                    if sc == "transparent" { "#1e1e1e".to_string() } else { sc }
                                                                }
                                                                on:input=move |ev| {
                                                                    let c = event_target_value(&ev);
                                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                        update_tool_style(|s| s.stroke_color = c);
                                                                    } else {
                                                                        u_wheel(Rc::new(move |el| el.style.stroke_color = c.clone()));
                                                                    }
                                                                }
                                                            />
                                                        </div>
                                                    </div>
                                                }
                                            })
                                        }}
                                    </div>
                                    }
                                })
                            }}

                            // Background Fill (+ Fill Style only for shapes)
                            {move || {
                                let (_, has_shape, _, _, _, has_sticky) = prop_ctx.get();
                                let show_bg = has_shape || has_sticky;
                                let u_fill = update_background.clone();
                                let u_fill_pick = update_background.clone();
                                let u_fill_style = update_background.clone();
                                show_bg.then(move || {
                                    let u_fill_pop = u_fill.clone();
                                    let u_fill_pick_pop = u_fill_pick.clone();
                                    view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Background"</span>
                                        <div class="wb-swatches">
                                            {FILL_SWATCHES.into_iter().map(|c| {
                                                let u = u_fill.clone();
                                                let is_tr = c == "transparent";
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || {
                                                            let active = inspector_vals.get().fill_color.eq_ignore_ascii_case(c);
                                                            match (active, is_tr) {
                                                                (true, true) => "wb-swatch transparent active",
                                                                (true, false) => "wb-swatch active",
                                                                (false, true) => "wb-swatch transparent",
                                                                (false, false) => "wb-swatch",
                                                            }
                                                        }
                                                        style:background-color=if is_tr { "" } else { c }
                                                        title=c
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_style.try_update(|s| s.fill_color = c.to_string());
                                                            } else {
                                                                u(Rc::new(move |el| el.style.fill_color = c.to_string()));
                                                            }
                                                        }
                                                    />
                                                }
                                            }).collect_view()}
                                            <div class="wb-swatch-sep" aria-hidden="true" />
                                            <button
                                                type="button"
                                                class=move || {
                                                    let open = open_color_popover.get() == Some("fill");
                                                    let is_tr = inspector_vals.get().fill_color == "transparent";
                                                    match (open, is_tr) {
                                                        (true, true) => "wb-color-trigger transparent open",
                                                        (true, false) => "wb-color-trigger open",
                                                        (false, true) => "wb-color-trigger transparent",
                                                        (false, false) => "wb-color-trigger",
                                                    }
                                                }
                                                style:background-color=move || {
                                                    let c = inspector_vals.get().fill_color;
                                                    if c == "transparent" { String::new() } else { c }
                                                }
                                                title="Open background color presets, shades & custom wheel"
                                                aria-label="Open background color picker"
                                                on:click=move |_| {
                                                    let _ = open_color_popover.try_update(|v| {
                                                        *v = if *v == Some("fill") { None } else { Some("fill") };
                                                    });
                                                }
                                            />
                                        </div>
                                        {move || {
                                            let u_preset = u_fill_pop.clone();
                                            let u_shade = u_fill_pop.clone();
                                            let u_hex = u_fill_pick_pop.clone();
                                            let u_wheel = u_fill_pick_pop.clone();
                                            (open_color_popover.get() == Some("fill")).then(move || {
                                                let active_col = inspector_vals.get().fill_color;
                                                let shades = shades_for_color(&active_col);
                                                view! {
                                                    <div class="wb-color-popover">
                                                        <span class="wb-color-pop-title">"Colors"</span>
                                                        <div class="wb-color-grid">
                                                            {POPOVER_PRESETS.into_iter().map(|(name, _, fill_hex)| {
                                                                let u = u_preset.clone();
                                                                let is_tr = fill_hex == "transparent";
                                                                view! {
                                                                    <button
                                                                        type="button"
                                                                        class=move || {
                                                                            let active = inspector_vals.get().fill_color.eq_ignore_ascii_case(fill_hex);
                                                                            match (active, is_tr) {
                                                                                (true, true) => "wb-swatch transparent active",
                                                                                (true, false) => "wb-swatch active",
                                                                                (false, true) => "wb-swatch transparent",
                                                                                (false, false) => "wb-swatch",
                                                                            }
                                                                        }
                                                                        style:background-color=if is_tr { "" } else { fill_hex }
                                                                        title=name
                                                                        on:click=move |_| {
                                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                                let _ = default_style.try_update(|s| s.fill_color = fill_hex.to_string());
                                                                            } else {
                                                                                u(Rc::new(move |el| el.style.fill_color = fill_hex.to_string()));
                                                                            }
                                                                        }
                                                                    />
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                        <span class="wb-color-pop-title">"Shades"</span>
                                                        <div class="wb-shade-row">
                                                            {shades.into_iter().enumerate().map(|(idx, sh)| {
                                                                let u = u_shade.clone();
                                                                let sh_click = sh.clone();
                                                                let sh_cls = sh.clone();
                                                                let sh_bg = sh.clone();
                                                                let lbl = format!("S{}", idx + 1);
                                                                view! {
                                                                    <button
                                                                        type="button"
                                                                        class=move || if inspector_vals.get().fill_color.eq_ignore_ascii_case(&sh_cls) { "wb-shade-btn active" } else { "wb-shade-btn" }
                                                                        style:background-color=sh_bg
                                                                        title=sh
                                                                        on:click=move |_| {
                                                                            let c = sh_click.clone();
                                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                                let _ = default_style.try_update(|s| s.fill_color = c);
                                                                            } else {
                                                                                u(Rc::new(move |el| el.style.fill_color = c.clone()));
                                                                            }
                                                                        }
                                                                    >{lbl}</button>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                        <span class="wb-color-pop-title">"Hex code & Custom wheel"</span>
                                                        <div class="wb-hex-row">
                                                            <input
                                                                type="text"
                                                                class="wb-hex-input"
                                                                aria-label="Background hex color"
                                                                prop:value=move || inspector_vals.get().fill_color
                                                                on:change=move |ev| {
                                                                    let raw = event_target_value(&ev).trim().to_string();
                                                                    if raw == "transparent" || parse_hex_rgb(&raw).is_some() {
                                                                        if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                            let _ = default_style.try_update(|s| s.fill_color = raw);
                                                                        } else {
                                                                            u_hex(Rc::new(move |el| el.style.fill_color = raw.clone()));
                                                                        }
                                                                    }
                                                                }
                                                            />
                                                            <input
                                                                type="color"
                                                                class="wb-color-picker"
                                                                title="Custom color wheel"
                                                                prop:value=move || {
                                                                    let fc = inspector_vals.get().fill_color;
                                                                    if fc == "transparent" { "#ffffff".to_string() } else { fc }
                                                                }
                                                                on:input=move |ev| {
                                                                    let c = event_target_value(&ev);
                                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                        let _ = default_style.try_update(|s| s.fill_color = c);
                                                                    } else {
                                                                        u_wheel(Rc::new(move |el| el.style.fill_color = c.clone()));
                                                                    }
                                                                }
                                                            />
                                                        </div>
                                                    </div>
                                                }
                                            })
                                        }}
                                        {has_shape.then(move || {
                                            let u_fs = u_fill_style.clone();
                                            view! {
                                                <div class="wb-seg wb-seg-3">
                                                    {[
                                                        (FillStyle::Hachure, "Hachure", IconKind::FillHachure),
                                                        (FillStyle::CrossHatch, "Cross-hatch", IconKind::FillCrossHatch),
                                                        (FillStyle::Solid, "Solid", IconKind::FillSolid),
                                                    ].into_iter().map(|(fs, lbl, icon)| {
                                                        let u = u_fs.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class=move || if inspector_vals.get().fill_style == fs { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                                title=lbl
                                                                aria-label=lbl
                                                                on:click=move |_| {
                                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                        let _ = default_style.try_update(|s| s.fill_style = fs);
                                                                    } else {
                                                                        u(Rc::new(move |el| el.style.fill_style = fs));
                                                                    }
                                                                }
                                                            ><Icon kind=icon size=15 /></button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            }
                                        })}
                                    </div>
                                    }
                                })
                            }}

                            // Stroke / Brush Width (Presets + Custom Number & Slider) + Explicit Stroke Style
                            {move || {
                                let (has_pen, has_shape, has_line, has_arrow, _, _) = prop_ctx.get();
                                let show_width = has_pen || has_shape || has_line || has_arrow;
                                let is_pen_only = has_pen && !(has_shape || has_line || has_arrow);
                                let u_sw = update_stroke.clone();
                                let u_sw_num = upd_sw_num.clone();
                                let u_ss = update_stroke.clone();
                                show_width.then(move || {
                                    let is_hl_mode = active_tool.get() == WhiteboardTool::Highlighter
                                        && selected_ids.get().is_empty();
                                    let width_presets = if is_hl_mode {
                                        [(12.0, "Thin", IconKind::StrokeThin), (20.0, "Medium", IconKind::StrokeBold), (32.0, "Bold", IconKind::StrokeExtra)]
                                    } else {
                                        [(1.5, "Thin", IconKind::StrokeThin), (2.0, "Medium", IconKind::StrokeBold), (3.0, "Bold", IconKind::StrokeExtra)]
                                    };
                                    view! {
                                    <div class="wb-prop-group">
                                        <div class="wb-prop-label">
                                            <span>{if is_hl_mode { "Highlighter width" } else if is_pen_only { "Brush width" } else { "Stroke width" }}</span>
                                            <span>{move || format!("{:.1}px", inspector_vals.get().stroke_width)}</span>
                                        </div>
                                        <div class="wb-seg wb-seg-3">
                                            {width_presets.into_iter().map(|(w, lbl, icon)| {
                                                let u = u_sw.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if (inspector_vals.get().stroke_width - w).abs() < 0.2 { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        title=lbl
                                                        aria-label=lbl
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                update_tool_style(|s| s.stroke_width = w);
                                                            } else {
                                                                u(Rc::new(move |el| el.style.stroke_width = w));
                                                            }
                                                        }
                                                    ><Icon kind=icon size=16 /></button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <div class="wb-width-slider-row">
                                            <input
                                                type="range"
                                                class="wb-range"
                                                min="1"
                                                max="32"
                                                step="0.5"
                                                aria-label="Custom brush width slider"
                                                prop:value=move || format!("{:.1}", inspector_vals.get().stroke_width.clamp(1.0, 32.0))
                                                on:pointerdown=move |ev: web_sys::PointerEvent| {
                                                    ev.stop_propagation();
                                                }
                                                on:mousedown=move |ev: web_sys::MouseEvent| {
                                                    ev.stop_propagation();
                                                }
                                                on:input=move |ev| {
                                                    if let Ok(w) = event_target_value(&ev).parse::<f64>() {
                                                        let w = w.clamp(1.0, 64.0);
                                                        if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                            update_tool_style(|s| s.stroke_width = w);
                                                        } else {
                                                            upd_sw_slider.with_value(|f| f(Rc::new(move |el| el.style.stroke_width = w)));
                                                        }
                                                    }
                                                }
                                                on:change=move |_| {
                                                    upd_sw_commit.with_value(|f| f());
                                                }
                                            />
                                            <input
                                                type="number"
                                                class="wb-brush-num"
                                                min="1"
                                                max="64"
                                                step="0.5"
                                                aria-label="Custom brush width value"
                                                prop:value=move || format!("{}", (inspector_vals.get().stroke_width * 10.0).round() / 10.0)
                                                on:input=move |ev| {
                                                    if let Ok(w) = event_target_value(&ev).parse::<f64>() {
                                                        let w = w.clamp(1.0, 64.0);
                                                        if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                            update_tool_style(|s| s.stroke_width = w);
                                                        } else {
                                                            u_sw_num(Rc::new(move |el| el.style.stroke_width = w));
                                                        }
                                                    }
                                                }
                                            />
                                        </div>
                                    </div>
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Stroke style"</span>
                                        <div class="wb-seg wb-seg-3">
                                            {[(StrokeStyle::Solid, "Solid", IconKind::LineSolid), (StrokeStyle::Dashed, "Dashed", IconKind::LineDashed), (StrokeStyle::Dotted, "Dotted", IconKind::LineDotted)].into_iter().map(|(ss, lbl, icon)| {
                                                let u = u_ss.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().stroke_style == ss { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        title=lbl
                                                        aria-label=lbl
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                update_tool_style(|s| s.stroke_style = ss);
                                                            } else {
                                                                u(Rc::new(move |el| el.style.stroke_style = ss));
                                                            }
                                                        }
                                                    ><Icon kind=icon size=16 /></button>
                                                }
                                            }).collect_view()}
                                        </div>
                                    </div>
                                    }
                                })
                            }}

                            // Pen Pressure Sensitivity (always shown under Pencil / Freehand properties)
                            {move || {
                                let (has_pen, _, _, _, _, _) = prop_ctx.get();
                                let hide_for_hl = active_tool.get() == WhiteboardTool::Highlighter
                                    && selected_ids.get().is_empty();
                                let u_press_on = update_pressure.clone();
                                let u_press_off = update_pressure.clone();
                                (has_pen && !hide_for_hl).then(move || view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Pressure"</span>
                                        <div class="wb-seg wb-seg-2">
                                            <button
                                                type="button"
                                                class=move || if inspector_vals.get().simulate_pressure { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                title="Pressure sensitivity on (variable width)"
                                                aria-label="Pressure sensitivity on"
                                                on:click=move |_| {
                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                        pressure_manual_uniform.set_value(false);
                                                        let _ = pressure_enabled.try_set(true);
                                                        let _ = default_style.try_update(|s| s.simulate_pressure = true);
                                                    } else {
                                                        u_press_on(Rc::new(|el| el.style.simulate_pressure = true));
                                                    }
                                                }
                                            ><Icon kind=IconKind::PressureVariable size=16 /></button>
                                            <button
                                                type="button"
                                                class=move || if !inspector_vals.get().simulate_pressure { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                title="Uniform stroke width (pressure off)"
                                                aria-label="Uniform stroke width"
                                                on:click=move |_| {
                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                        pressure_manual_uniform.set_value(true);
                                                        let _ = pressure_enabled.try_set(false);
                                                        let _ = default_style.try_update(|s| s.simulate_pressure = false);
                                                    } else {
                                                        u_press_off(Rc::new(|el| el.style.simulate_pressure = false));
                                                    }
                                                }
                                            ><Icon kind=IconKind::PressureUniform size=16 /></button>
                                        </div>
                                    </div>
                                })
                            }}

                            // Sloppiness & Edges (ONLY for shapes/lines, never Pen/Text/StickyNote)
                            {move || {
                                let (_, has_shape, has_line, has_arrow, _, _) = prop_ctx.get();
                                let show_slop = has_shape || has_line || has_arrow;
                                let u_rough = update_shape.clone();
                                let u_round = update_shape.clone();
                                show_slop.then(move || view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Sloppiness & Edges"</span>
                                        <div class="wb-seg wb-seg-3">
                                            {[(0u8, "Architect", IconKind::RoughArchitect), (1u8, "Artist", IconKind::RoughArtist), (2u8, "Cartoonist", IconKind::RoughCartoon)].into_iter().map(|(r, lbl, icon)| {
                                                let u = u_rough.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().roughness == r { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        title=lbl
                                                        aria-label=lbl
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_style.try_update(|s| s.roughness = r);
                                                            } else {
                                                                u(Rc::new(move |el| el.style.roughness = r));
                                                            }
                                                        }
                                                    ><Icon kind=icon size=16 /></button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        {has_shape.then(move || {
                                            let u_rd = u_round.clone();
                                            view! {
                                                <div class="wb-seg wb-seg-2" style="margin-top:6px;">
                                                    {[(0.0, "Sharp corners", IconKind::EdgeSharp), (10.0, "Round corners", IconKind::EdgeRound)].into_iter().map(|(rd, lbl, icon)| {
                                                        let u = u_rd.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class=move || if (inspector_vals.get().roundness - rd).abs() < 0.5 { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                                title=lbl
                                                                aria-label=lbl
                                                                on:click=move |_| {
                                                                    if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                        let _ = default_style.try_update(|s| s.roundness = rd);
                                                                    } else {
                                                                        u(Rc::new(move |el| el.style.roundness = rd));
                                                                    }
                                                                }
                                                            ><Icon kind=icon size=16 /></button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            }
                                        })}
                                    </div>
                                })
                            }}

                            // Arrow Routing & Start/End Arrowheads (only for Arrow tool/selection)
                            {move || {
                                let (_, _, _, has_arrow, _, _) = prop_ctx.get();
                                let u_route = update_arrow.clone();
                                let u_sh = update_arrow.clone();
                                let u_eh = update_arrow.clone();
                                has_arrow.then(move || view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Arrow routing & heads"</span>
                                        <div class="wb-seg wb-seg-3">
                                            {[(ArrowRouting::Straight, "Straight"), (ArrowRouting::Curved, "Curved"), (ArrowRouting::Elbow, "Elbow")].into_iter().map(|(rt, lbl)| {
                                                let u = u_route.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().routing == rt { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_routing.try_set(rt);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    if let ElementKind::Arrow { routing, .. } = &mut el.kind {
                                                                        *routing = rt;
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    >{lbl}</button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <div class="wb-seg wb-seg-5" title="Start arrowhead">
                                            {[(Arrowhead::None, "—"), (Arrowhead::Arrow, "←"), (Arrowhead::Triangle, "◀"), (Arrowhead::Dot, "•"), (Arrowhead::Bar, "|")].into_iter().map(|(ah, lbl)| {
                                                let u = u_sh.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().start_head == ah { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_start_head.try_set(ah);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    if let ElementKind::Arrow { start_head, .. } = &mut el.kind {
                                                                        *start_head = ah;
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    >{lbl}</button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <div class="wb-seg wb-seg-5" title="End arrowhead">
                                            {[(Arrowhead::None, "—"), (Arrowhead::Arrow, "→"), (Arrowhead::Triangle, "▶"), (Arrowhead::Dot, "•"), (Arrowhead::Bar, "|")].into_iter().map(|(ah, lbl)| {
                                                let u = u_eh.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().end_head == ah { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_end_head.try_set(ah);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    if let ElementKind::Arrow { end_head, .. } = &mut el.kind {
                                                                        *end_head = ah;
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    >{lbl}</button>
                                                }
                                            }).collect_view()}
                                        </div>
                                    </div>
                                })
                            }}

                            // Typography (only for Text & StickyNote)
                            {move || {
                                let (_, _, _, _, has_text, has_sticky) = prop_ctx.get();
                                let show_typo = has_text || has_sticky;
                                let u_fs = update_typography.clone();
                                let u_ff = update_typography.clone();
                                let u_align = update_typography.clone();
                                let u_wrap_outer = update_typography.clone();
                                show_typo.then(move || view! {
                                    <div class="wb-prop-group">
                                        <span class="wb-prop-label">"Typography"</span>
                                        <div class="wb-seg wb-seg-4">
                                            {[(16.0, "S"), (22.0, "M"), (30.0, "L"), (42.0, "XL")].into_iter().map(|(fs, lbl)| {
                                                let u = u_fs.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if (inspector_vals.get().font_size - fs).abs() < 1.0 { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_font_size.try_set(fs);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    let mut is_text = false;
                                                                    match &mut el.kind {
                                                                        ElementKind::Text { font_size, .. } => {
                                                                            *font_size = fs;
                                                                            is_text = true;
                                                                        }
                                                                        ElementKind::StickyNote { font_size, .. } => {
                                                                            *font_size = fs;
                                                                        }
                                                                        _ => {}
                                                                    }
                                                                    if is_text {
                                                                        sync_text_element_bounds(el);
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    >{lbl}</button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <div class="wb-seg wb-seg-3">
                                            {[(FontFamily::Hand, "Hand"), (FontFamily::Sans, "Sans"), (FontFamily::Mono, "Mono")].into_iter().map(|(ff, lbl)| {
                                                let u = u_ff.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().font_family == ff { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_font_family.try_set(ff);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    let mut is_text = false;
                                                                    match &mut el.kind {
                                                                        ElementKind::Text { font_family, .. } => {
                                                                            *font_family = ff;
                                                                            is_text = true;
                                                                        }
                                                                        ElementKind::StickyNote { font_family, .. } => {
                                                                            *font_family = ff;
                                                                        }
                                                                        _ => {}
                                                                    }
                                                                    if is_text {
                                                                        sync_text_element_bounds(el);
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    >{lbl}</button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        <div class="wb-seg wb-seg-3">
                                            {[(TextAlign::Left, IconKind::AlignLeft), (TextAlign::Center, IconKind::AlignCenter), (TextAlign::Right, IconKind::AlignRight)].into_iter().map(|(al, ic)| {
                                                let u = u_align.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if inspector_vals.get().text_align == al { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                        on:click=move |_| {
                                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                                let _ = default_text_align.try_set(al);
                                                            } else {
                                                                u(Rc::new(move |el| {
                                                                    match &mut el.kind {
                                                                        ElementKind::Text { align, .. }
                                                                        | ElementKind::StickyNote { align, .. } => {
                                                                            *align = al;
                                                                        }
                                                                        _ => {}
                                                                    }
                                                                }));
                                                            }
                                                        }
                                                    ><Icon kind=ic size=13 /></button>
                                                }
                                            }).collect_view()}
                                        </div>
                                        {move || {
                                            let sel = selected_ids.get();
                                            let text_wrap_state = notebook.with(|nb_now| {
                                                nb_now.active_page().and_then(|p| {
                                                    p.elements.iter().find(|e| sel.contains(&e.id)).and_then(|e| {
                                                        if let ElementKind::Text { wrap_width, .. } = &e.kind {
                                                            Some(wrap_width.is_some())
                                                        } else {
                                                            None
                                                        }
                                                    })
                                                })
                                            });
                                            let u_wrap = u_wrap_outer.clone();
                                            text_wrap_state.map(|is_wrapped| {
                                                let u1 = u_wrap.clone();
                                                let u2 = u_wrap;
                                                view! {
                                                    <div class="wb-seg wb-seg-2" style="margin-top: 6px;">
                                                        <button
                                                            type="button"
                                                            class=if is_wrapped { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                            title="Wrap text to box width"
                                                            on:click=move |_| {
                                                                u1(Rc::new(|el| {
                                                                    let cur_w = el.width.max(180.0);
                                                                    if let ElementKind::Text { wrap_width, .. } = &mut el.kind {
                                                                        *wrap_width = Some(cur_w);
                                                                    }
                                                                    sync_text_element_bounds(el);
                                                                }));
                                                            }
                                                        >"Wrap"</button>
                                                        <button
                                                            type="button"
                                                            class=if !is_wrapped { "wb-seg-btn active" } else { "wb-seg-btn" }
                                                            title="Single-line / auto-width text"
                                                            on:click=move |_| {
                                                                u2(Rc::new(|el| {
                                                                    if let ElementKind::Text { wrap_width, .. } = &mut el.kind {
                                                                        *wrap_width = None;
                                                                    }
                                                                    sync_text_element_bounds(el);
                                                                }));
                                                            }
                                                        >"Auto"</button>
                                                    </div>
                                                }
                                            })
                                        }}
                                    </div>
                                })
                            }}

                            // Interactive Multi-Page PDF Container Controls
                            {move || {
                                let sel = selected_ids.get();
                                let pdf_info = notebook.with(|nb_now| {
                                    nb_now.active_page().and_then(|p| {
                                        p.elements.iter().find(|e| sel.contains(&e.id)).and_then(|e| {
                                            if let ElementKind::PdfDocument {
                                                pages,
                                                current_page,
                                                total_pages,
                                                asset_id,
                                                cover_asset_id,
                                                ..
                                            } = &e.kind {
                                                Some((
                                                    e.id.clone(),
                                                    *current_page,
                                                    (*total_pages).max(pages.len()).max(1),
                                                    asset_id.clone(),
                                                    cover_asset_id.clone(),
                                                ))
                                            } else {
                                                None
                                            }
                                        })
                                    })
                                });
                                let p_nav = p_pdf_nav.clone();
                                let p_ext = p_pdf_ext.clone();
                                let p_ext_all = p_pdf_ext_all.clone();
                                let req_p_prev = Arc::clone(&req_pdf_panel);
                                let req_p_next = Arc::clone(&req_pdf_panel);
                                pdf_info.map(|(pdf_id, cur_pg, total_pgs, pdf_aid, cov_aid)| {
                                    let id_prev = pdf_id.clone();
                                    let id_next = pdf_id.clone();
                                    let id_ext = pdf_id.clone();
                                    let id_all = pdf_id;
                                    let aid_prev = pdf_aid.clone();
                                    let aid_next = pdf_aid;
                                    let cov_prev = cov_aid.clone();
                                    let cov_next = cov_aid;
                                    let p_nav1 = p_nav.clone();
                                    let p_nav2 = p_nav;
                                    let req_prev_btn = Arc::clone(&req_p_prev);
                                    let req_next_btn = Arc::clone(&req_p_next);
                                    view! {
                                        <div class="wb-prop-divider" />
                                        <div class="wb-prop-group">
                                            <span class="wb-prop-label">{format!("PDF Page {} / {}", cur_pg + 1, total_pgs.max(1))}</span>
                                            <div class="wb-seg wb-seg-4">
                                                <button
                                                    type="button"
                                                    class="wb-seg-btn"
                                                    title="Previous PDF page"
                                                    aria-label="Previous PDF page"
                                                    disabled=move || cur_pg == 0
                                                    on:click=move |_| {
                                                        let mut out = None;
                                                        let mut target_pg = None;
                                                        let mut preload_url = None;
                                                        renderer::clear_pdf_page_failures(&id_prev);
                                                        if let Some(ref aid) = aid_prev {
                                                            renderer::set_wb_asset_load_state(aid, None);
                                                        }
                                                        let _ = notebook.try_update(|nb_m| {
                                                            if let Some(p) = nb_m.active_page_mut() {
                                                                if let Some(el) = p.elements.iter_mut().find(|e| e.id == id_prev) {
                                                                    if let ElementKind::PdfDocument { pages, current_page, .. } = &mut el.kind {
                                                                        if *current_page > 0 {
                                                                            *current_page -= 1;
                                                                            target_pg = Some(*current_page);
                                                                            preload_url = renderer::get_cached_pdf_page_url(&id_prev, *current_page)
                                                                                .or_else(|| pages.get(*current_page).and_then(crate::storage::pdf_snapshot_url));
                                                                            el.updated_at = now_ms();
                                                                        }
                                                                    }
                                                                }
                                                                out = Some(nb_m.clone());
                                                            }
                                                        });
                                                        if let Some(u) = preload_url {
                                                            preload_whiteboard_image(&u, move || {
                                                                scene_cache_sig.set_value(None);
                                                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                            });
                                                            scene_cache_sig.set_value(None);
                                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                        } else if let Some(pg) = target_pg {
                                                            req_prev_btn(
                                                                id_prev.clone(),
                                                                pg,
                                                                aid_prev.clone(),
                                                                cov_prev.clone(),
                                                            );
                                                        }
                                                        if let Some(saved) = out {
                                                            p_nav1(&saved);
                                                        }
                                                    }
                                                >
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <polyline points="15 18 9 12 15 6" />
                                                    </svg>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-seg-btn"
                                                    title="Next PDF page"
                                                    aria-label="Next PDF page"
                                                    disabled={move || cur_pg + 1 >= total_pgs}
                                                    on:click=move |_| {
                                                        let mut out = None;
                                                        let mut target_pg = None;
                                                        let mut preload_url = None;
                                                        renderer::clear_pdf_page_failures(&id_next);
                                                        if let Some(ref aid) = aid_next {
                                                            renderer::set_wb_asset_load_state(aid, None);
                                                        }
                                                        let _ = notebook.try_update(|nb_m| {
                                                            if let Some(p) = nb_m.active_page_mut() {
                                                                if let Some(el) = p.elements.iter_mut().find(|e| e.id == id_next) {
                                                                    if let ElementKind::PdfDocument { pages, current_page, total_pages, .. } = &mut el.kind {
                                                                        let tot = (*total_pages).max(pages.len()).max(1);
                                                                        if *current_page + 1 < tot {
                                                                            *current_page += 1;
                                                                            target_pg = Some(*current_page);
                                                                            preload_url = renderer::get_cached_pdf_page_url(&id_next, *current_page)
                                                                                .or_else(|| pages.get(*current_page).and_then(crate::storage::pdf_snapshot_url));
                                                                            el.updated_at = now_ms();
                                                                        }
                                                                    }
                                                                }
                                                                out = Some(nb_m.clone());
                                                            }
                                                        });
                                                        if let Some(u) = preload_url {
                                                            preload_whiteboard_image(&u, move || {
                                                                scene_cache_sig.set_value(None);
                                                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                            });
                                                            scene_cache_sig.set_value(None);
                                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                        } else if let Some(pg) = target_pg {
                                                            req_next_btn(
                                                                id_next.clone(),
                                                                pg,
                                                                aid_next.clone(),
                                                                cov_next.clone(),
                                                            );
                                                        }
                                                        if let Some(saved) = out {
                                                            p_nav2(&saved);
                                                        }
                                                    }
                                                >
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <polyline points="9 18 15 12 9 6" />
                                                    </svg>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-seg-btn"
                                                    title="Extract all PDF pages onto canvas"
                                                    aria-label="Extract all PDF pages"
                                                    on:click=move |_| {
                                                        let eid = id_ext.clone();
                                                        let persist_fn = p_ext.clone();
                                                        let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                                        wasm_bindgen_futures::spawn_local(async move {
                                                            let meta = notebook.try_get_untracked().and_then(|nb_m| {
                                                                nb_m.active_page().and_then(|p| {
                                                                    p.elements.iter().find(|e| e.id == eid).and_then(|src| {
                                                                        if let ElementKind::PdfDocument { pages, total_pages, natural_width, natural_height, asset_id, cover_asset_id, .. } = &src.kind {
                                                                            let tot = (*total_pages).max(pages.len()).max(1);
                                                                            Some((src.x, src.y, src.width, src.height, tot, *natural_width, *natural_height, pages.clone(), asset_id.clone(), cover_asset_id.clone()))
                                                                        } else {
                                                                            None
                                                                        }
                                                                    })
                                                                })
                                                            });
                                                            let Some((sx, sy, sw, sh, tot, nw, nh, pages_fb, pdf_aid, cov_aid)) = meta else { return; };
                                                            let target_indices: Vec<usize> = (0..tot.min(100)).collect();
                                                            let handle_opt = ensure_pdf_live_handle(
                                                                &eid,
                                                                pdf_aid.as_deref(),
                                                                uid_opt.as_deref(),
                                                            )
                                                            .await
                                                            .ok();
                                                            push_pdf();
                                                            let pw = sw.min(300.0);
                                                            let ph = (sh - 30.0).clamp(160.0, 390.0);
                                                            let gap_x = 36.0;
                                                            let gap_y = 36.0;
                                                            let ts_base = now_ms();
                                                            let mut extracted = 0usize;
                                                            let mut batch = Vec::new();
                                                            let mut batch_urls: Vec<String> = Vec::new();
                                                            for page_idx in target_indices {
                                                                crate::pdf_interop::yield_to_ui().await;
                                                                let rendered: Option<(String, Vec<u8>, String)> =
                                                                    if let Some(u) = renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                                        .filter(|s| s.starts_with("data:image/png"))
                                                                        .or_else(|| {
                                                                            pages_fb
                                                                                .get(page_idx)
                                                                                .filter(|s| s.starts_with("data:image/png"))
                                                                                .cloned()
                                                                        })
                                                                    {
                                                                        decode_base64_data_url(&u).map(|(m, b)| (m, b, u))
                                                                    } else if let Some(handle) = handle_opt {
                                                                        crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                                                            handle, (page_idx + 1) as u32, 2.5, 2800,
                                                                        )
                                                                        .await
                                                                        .ok()
                                                                        .map(|png| {
                                                                            let u = encode_bytes_to_data_url("image/png", &png);
                                                                            renderer::cache_pdf_page_url(&eid, page_idx, u.clone());
                                                                            ("image/png".to_string(), png, u)
                                                                        })
                                                                    } else if page_idx == 0 {
                                                                        if let Some(ref cid) = cov_aid {
                                                                            if let Some((m, b)) = get_wb_asset_bytes(cid).await {
                                                                                let u = encode_bytes_to_data_url(&m, &b);
                                                                                Some((m, b, u))
                                                                            } else if let Some(ref uid) = uid_opt {
                                                                                download_wb_asset_bytes(uid, cid).await.ok().map(|(m, b)| {
                                                                                    let u = encode_bytes_to_data_url(&m, &b);
                                                                                    (m, b, u)
                                                                                })
                                                                            } else {
                                                                                None
                                                                            }
                                                                        } else {
                                                                            renderer::get_cached_pdf_page_url(&eid, 0)
                                                                                .or_else(|| pages_fb.first().and_then(crate::storage::pdf_snapshot_url))
                                                                                .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                                        }
                                                                    } else {
                                                                        renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                                            .or_else(|| pages_fb.get(page_idx).filter(|s| !s.is_empty()).cloned())
                                                                            .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                                    };
                                                                if let Some((mime, bytes, u)) = rendered {
                                                                    let img_aid = compute_wb_asset_id("img", &bytes);
                                                                    cache_wb_asset_bytes(&img_aid, &mime, bytes);
                                                                    let col = (extracted % 3) as f64;
                                                                    let row = (extracted / 3) as f64;
                                                                    batch_urls.push(u);
                                                                    batch.push(WhiteboardElement {
                                                                        id: next_uid("pdfpg"),
                                                                        x: sx + sw + 40.0 + col * (pw + gap_x),
                                                                        y: sy + row * (ph + gap_y),
                                                                        width: pw,
                                                                        height: ph,
                                                                        angle: 0.0,
                                                                        seed: (ts_base as u32).wrapping_add(page_idx as u32).max(1),
                                                                        style: ElementStyle::default(),
                                                                        kind: ElementKind::Image {
                                                                            data_url: String::new(),
                                                                            natural_width: nw,
                                                                            natural_height: nh,
                                                                            crop: None,
                                                                            asset_id: Some(img_aid),
                                                                        },
                                                                        group_ids: Vec::new(),
                                                                        locked: false,
                                                                        z_index: 0,
                                                                        updated_at: ts_base,
                                                                    });
                                                                    extracted += 1;
                                                                }
                                                            }
                                                            if batch.is_empty() {
                                                                toast.error("Could not load PDF asset from cloud. Sign in or re-import PDF.");
                                                                return;
                                                            }
                                                            let new_ids: HashSet<String> = batch.iter().map(|e| e.id.clone()).collect();
                                                            let last_id = batch.last().map(|e| e.id.clone());
                                                            let mut out = None;
                                                            let _ = notebook.try_update(|nb_m| {
                                                                if let Some(p) = nb_m.active_page_mut() {
                                                                    let mut max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                                                    for mut el in batch {
                                                                        max_z += 1;
                                                                        el.z_index = max_z;
                                                                        p.elements.push(el);
                                                                    }
                                                                    p.updated_at = ts_base;
                                                                    nb_m.updated_at = ts_base;
                                                                    out = Some(nb_m.clone());
                                                                }
                                                            });
                                                            for u in &batch_urls {
                                                                preload_whiteboard_image(u, move || {
                                                                    scene_cache_sig.set_value(None);
                                                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                                });
                                                            }
                                                            if let Some(lid) = last_id {
                                                                let _ = last_written_element_id.try_set(Some(lid));
                                                            }
                                                            let _ = selected_ids.try_set(new_ids);
                                                            toast.success(format!("Extracted all {extracted} pages."));
                                                            if let Some(saved) = out {
                                                                persist_fn(&saved);
                                                            }
                                                        });
                                                    }
                                                >
                                                    <Icon kind=IconKind::ExtractAllPages size=15 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-seg-btn"
                                                    title="Extract specified pages (or all if blank)"
                                                    aria-label="Extract PDF pages"
                                                    on:click=move |_| {
                                                        let eid = id_all.clone();
                                                        let persist_fn = p_ext_all.clone();
                                                        let raw_spec = pdf_extract_spec.get_untracked();
                                                        let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                                        wasm_bindgen_futures::spawn_local(async move {
                                                            let meta = notebook.try_get_untracked().and_then(|nb_m| {
                                                                nb_m.active_page().and_then(|p| {
                                                                    p.elements.iter().find(|e| e.id == eid).and_then(|src| {
                                                                        if let ElementKind::PdfDocument { pages, total_pages, natural_width, natural_height, asset_id, cover_asset_id, .. } = &src.kind {
                                                                            let tot = (*total_pages).max(pages.len()).max(1);
                                                                            Some((src.x, src.y, src.width, src.height, tot, *natural_width, *natural_height, pages.clone(), asset_id.clone(), cover_asset_id.clone()))
                                                                        } else {
                                                                            None
                                                                        }
                                                                    })
                                                                })
                                                            });
                                                            let Some((sx, sy, sw, sh, tot, nw, nh, pages_fb, pdf_aid, cov_aid)) = meta else { return; };
                                                            let target_indices: Vec<usize> = if raw_spec.trim().is_empty() {
                                                                (0..tot.min(24)).collect()
                                                            } else {
                                                                let parsed = parse_pdf_page_spec(&raw_spec, tot);
                                                                if parsed.is_empty() {
                                                                    toast.error(format!("Enter valid page numbers (1-{tot}), e.g. 1,3-5."));
                                                                    return;
                                                                }
                                                                parsed.into_iter().take(24).collect()
                                                            };
                                                            let handle_opt = ensure_pdf_live_handle(
                                                                &eid,
                                                                pdf_aid.as_deref(),
                                                                uid_opt.as_deref(),
                                                            )
                                                            .await
                                                            .ok();
                                                            let total_targets = target_indices.len();
                                                            push_pdf();
                                                            let pw = sw.min(300.0);
                                                            let ph = (sh - 30.0).clamp(160.0, 390.0);
                                                            let ts_base = now_ms();
                                                            let mut extracted = 0usize;
                                                            let mut batch = Vec::new();
                                                            let mut batch_urls: Vec<String> = Vec::new();
                                                            for (step_idx, page_idx) in target_indices.into_iter().enumerate() {
                                                                crate::pdf_interop::yield_to_ui().await;
                                                                let rendered: Option<(String, Vec<u8>, String)> =
                                                                    if let Some(u) = renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                                        .filter(|s| s.starts_with("data:image/png"))
                                                                        .or_else(|| {
                                                                            pages_fb
                                                                                .get(page_idx)
                                                                                .filter(|s| s.starts_with("data:image/png"))
                                                                                .cloned()
                                                                        })
                                                                    {
                                                                        decode_base64_data_url(&u).map(|(m, b)| (m, b, u))
                                                                    } else if let Some(handle) = handle_opt {
                                                                        crate::pdf_interop::render_pdf_page_png_bytes_capped(
                                                                            handle, (page_idx + 1) as u32, 2.5, 2800,
                                                                        )
                                                                        .await
                                                                        .ok()
                                                                        .map(|png| {
                                                                            let u = encode_bytes_to_data_url("image/png", &png);
                                                                            renderer::cache_pdf_page_url(&eid, page_idx, u.clone());
                                                                            ("image/png".to_string(), png, u)
                                                                        })
                                                                    } else if page_idx == 0 {
                                                                        if let Some(ref cid) = cov_aid {
                                                                            if let Some((m, b)) = get_wb_asset_bytes(cid).await {
                                                                                let u = encode_bytes_to_data_url(&m, &b);
                                                                                Some((m, b, u))
                                                                            } else if let Some(ref uid) = uid_opt {
                                                                                download_wb_asset_bytes(uid, cid).await.ok().map(|(m, b)| {
                                                                                    let u = encode_bytes_to_data_url(&m, &b);
                                                                                    (m, b, u)
                                                                                })
                                                                            } else {
                                                                                None
                                                                            }
                                                                        } else {
                                                                            renderer::get_cached_pdf_page_url(&eid, 0)
                                                                                .or_else(|| pages_fb.first().and_then(crate::storage::pdf_snapshot_url))
                                                                                .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                                        }
                                                                    } else {
                                                                        renderer::get_cached_pdf_page_url(&eid, page_idx)
                                                                            .or_else(|| pages_fb.get(page_idx).filter(|s| !s.is_empty()).cloned())
                                                                            .and_then(|u| decode_base64_data_url(&u).map(|(m, b)| (m, b, u)))
                                                                    };
                                                                if let Some((mime, bytes, u)) = rendered {
                                                                    let img_aid = compute_wb_asset_id("img", &bytes);
                                                                    cache_wb_asset_bytes(&img_aid, &mime, bytes);
                                                                    let col = (extracted % 3) as f64;
                                                                    let row = (extracted / 3) as f64;
                                                                    batch_urls.push(u);
                                                                    batch.push(WhiteboardElement {
                                                                        id: next_uid("pdfpg"),
                                                                        x: sx + sw + 32.0 + col * (pw + 24.0),
                                                                        y: sy + row * (ph + 24.0),
                                                                        width: pw,
                                                                        height: ph,
                                                                        angle: 0.0,
                                                                        seed: (ts_base as u32).wrapping_add(page_idx as u32).max(1),
                                                                        style: ElementStyle::default(),
                                                                        kind: ElementKind::Image {
                                                                            data_url: String::new(),
                                                                            natural_width: nw,
                                                                            natural_height: nh,
                                                                            crop: None,
                                                                            asset_id: Some(img_aid),
                                                                        },
                                                                        group_ids: Vec::new(),
                                                                        locked: false,
                                                                        z_index: 0,
                                                                        updated_at: ts_base,
                                                                    });
                                                                    extracted += 1;
                                                                }
                                                                if batch.len() >= 4 || step_idx + 1 == total_targets {
                                                                    if !batch.is_empty() {
                                                                        let to_insert = std::mem::take(&mut batch);
                                                                        let urls = std::mem::take(&mut batch_urls);
                                                                        let _ = notebook.try_update(|nb_m| {
                                                                            if let Some(p) = nb_m.active_page_mut() {
                                                                                let mut max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                                                                                for mut el in to_insert {
                                                                                    max_z += 1;
                                                                                    el.z_index = max_z;
                                                                                    p.elements.push(el);
                                                                                }
                                                                                p.updated_at = now_ms();
                                                                                nb_m.updated_at = p.updated_at;
                                                                            }
                                                                        });
                                                                        for u in &urls {
                                                                            preload_whiteboard_image(u, move || {
                                                                                scene_cache_sig.set_value(None);
                                                                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                                            });
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if extracted > 0 {
                                                                if let Some(nb_done) = notebook.try_get_untracked() {
                                                                    persist_fn(&nb_done);
                                                                }
                                                                toast.success(format!("Extracted {extracted} PDF page{}.", if extracted == 1 { "" } else { "s" }));
                                                            } else {
                                                                toast.error("Could not load PDF asset from cloud. Sign in or re-import PDF.");
                                                            }
                                                        });
                                                    }
                                                >
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <rect x="8" y="2" width="12" height="15" rx="2" />
                                                        <path d="M4 6v14a2 2 0 0 0 2 2h10" />
                                                    </svg>
                                                </button>
                                            </div>
                                            <input
                                                type="text"
                                                placeholder="Pages: 1,3-5 (blank = all)"
                                                title="Custom page numbers or ranges to extract (e.g. 1,3-5)"
                                                aria-label="PDF pages to extract"
                                                style="margin-top:6px;width:100%;height:26px;padding:0 8px;font-size:11px;border-radius:6px;border:1px solid var(--border, #e2e8f0);background:var(--bg, #f8fafc);color:var(--text, #0f172a);outline:none;box-sizing:border-box;"
                                                prop:value=move || pdf_extract_spec.get()
                                                on:input=move |ev| {
                                                    let _ = pdf_extract_spec.try_set(event_target_value(&ev));
                                                }
                                                on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                    ev.stop_propagation();
                                                }
                                            />
                                        </div>
                                    }
                                })
                            }}

                            // Opacity
                            <div class="wb-prop-group">
                                <div class="wb-prop-label">
                                    <span>"Opacity"</span>
                                    <span>{move || format!("{}%", (inspector_vals.get().opacity * 100.0).round() as i32)}</span>
                                </div>
                                <input
                                    type="range"
                                    class="wb-range"
                                    min="10"
                                    max="100"
                                    prop:value=move || format!("{}", (inspector_vals.get().opacity * 100.0).round() as i32)
                                    on:pointerdown=move |ev: web_sys::PointerEvent| {
                                        ev.stop_propagation();
                                    }
                                    on:mousedown=move |ev: web_sys::MouseEvent| {
                                        ev.stop_propagation();
                                    }
                                    on:input=move |ev| {
                                        if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                            let op = (v / 100.0).clamp(0.1, 1.0);
                                            if selected_ids.try_get_untracked().map(|s| s.is_empty()).unwrap_or(true) {
                                                update_tool_style(|s| s.opacity = op);
                                            } else {
                                                upd_op_preview(Rc::new(move |el| el.style.opacity = op));
                                            }
                                        }
                                    }
                                    on:change=move |_| {
                                        upd_op_commit();
                                    }
                                />
                            </div>

                            // Selection Actions (Layers, Align, Group, Lock, Duplicate, Delete)
                            {move || {
                                let sel = selected_ids.get();
                                let sel_count = sel.len();
                                (sel_count > 0).then(|| {
                                    let z1 = z_ord.clone();
                                    let z2 = z_ord.clone();
                                    let z3 = z_ord.clone();
                                    let z4 = z_ord.clone();
                                    let a1 = al_sel.clone();
                                    let a2 = al_sel.clone();
                                    let a3 = al_sel.clone();
                                    let a4 = al_sel.clone();
                                    let a5 = al_sel.clone();
                                    let a6 = al_sel.clone();
                                    let g = grp.clone();
                                    let l = lck.clone();
                                    let d1 = dup.clone();
                                    let d2 = del.clone();
                                    let p_crop = p_crop_reset.clone();
                                    view! {
                                        <div class="wb-prop-divider" />
                                        <div class="wb-prop-group">
                                            <span class="wb-prop-label">"Layers"</span>
                                            <div class="wb-seg wb-seg-4">
                                                <button type="button" class="wb-seg-btn" title="Send to back" aria-label="Send to back" on:click=move |_| z1("back")>
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <path d="M12 4v12" />
                                                        <path d="m7 11 5 5 5-5" />
                                                        <path d="M5 20h14" />
                                                    </svg>
                                                </button>
                                                <button type="button" class="wb-seg-btn" title="Send backward" aria-label="Send backward" on:click=move |_| z2("backward")>
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <path d="M12 5v14" />
                                                        <path d="m7 14 5 5 5-5" />
                                                    </svg>
                                                </button>
                                                <button type="button" class="wb-seg-btn" title="Bring forward" aria-label="Bring forward" on:click=move |_| z3("forward")>
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <path d="M12 19V5" />
                                                        <path d="m7 10 5-5 5 5" />
                                                    </svg>
                                                </button>
                                                <button type="button" class="wb-seg-btn" title="Bring to front" aria-label="Bring to front" on:click=move |_| z4("front")>
                                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                        <path d="M5 4h14" />
                                                        <path d="M12 20V8" />
                                                        <path d="m7 13 5-5 5 5" />
                                                    </svg>
                                                </button>
                                            </div>
                                        </div>
                                        {(sel_count >= 2).then(|| view! {
                                            <div class="wb-prop-group">
                                                <span class="wb-prop-label">"Align"</span>
                                                <div class="wb-seg wb-seg-6">
                                                    <button type="button" class="wb-seg-btn" title="Align left" aria-label="Align left" on:click=move |_| a1("left")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="4" y1="4" x2="4" y2="20" />
                                                            <rect x="8" y="6" width="12" height="4" rx="1" />
                                                            <rect x="8" y="14" width="8" height="4" rx="1" />
                                                        </svg>
                                                    </button>
                                                    <button type="button" class="wb-seg-btn" title="Align center X" aria-label="Align center horizontally" on:click=move |_| a2("center-x")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="12" y1="4" x2="12" y2="20" />
                                                            <rect x="5" y="6" width="14" height="4" rx="1" />
                                                            <rect x="7" y="14" width="10" height="4" rx="1" />
                                                        </svg>
                                                    </button>
                                                    <button type="button" class="wb-seg-btn" title="Align right" aria-label="Align right" on:click=move |_| a3("right")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="20" y1="4" x2="20" y2="20" />
                                                            <rect x="4" y="6" width="12" height="4" rx="1" />
                                                            <rect x="8" y="14" width="8" height="4" rx="1" />
                                                        </svg>
                                                    </button>
                                                    <button type="button" class="wb-seg-btn" title="Align top" aria-label="Align top" on:click=move |_| a4("top")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="4" y1="4" x2="20" y2="4" />
                                                            <rect x="6" y="8" width="4" height="12" rx="1" />
                                                            <rect x="14" y="8" width="4" height="8" rx="1" />
                                                        </svg>
                                                    </button>
                                                    <button type="button" class="wb-seg-btn" title="Align middle Y" aria-label="Align middle vertically" on:click=move |_| a5("middle-y")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="4" y1="12" x2="20" y2="12" />
                                                            <rect x="6" y="5" width="4" height="14" rx="1" />
                                                            <rect x="14" y="7" width="4" height="10" rx="1" />
                                                        </svg>
                                                    </button>
                                                    <button type="button" class="wb-seg-btn" title="Align bottom" aria-label="Align bottom" on:click=move |_| a6("bottom")>
                                                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                            <line x1="4" y1="20" x2="20" y2="20" />
                                                            <rect x="6" y="4" width="4" height="12" rx="1" />
                                                            <rect x="14" y="8" width="4" height="8" rx="1" />
                                                        </svg>
                                                    </button>
                                                </div>
                                            </div>
                                        })}
                                        <div class="wb-prop-group">
                                            <span class="wb-prop-label">"Actions"</span>
                                            {
                                                let single_image_sel = if sel.len() == 1 {
                                                    let target_id = sel.iter().next().cloned();
                                                    target_id.and_then(|id| {
                                                        notebook.try_with_untracked(|nb| {
                                                            nb.active_page()
                                                                .and_then(|p| p.elements.iter().find(|e| e.id == id))
                                                                .and_then(|el| match &el.kind {
                                                                    ElementKind::Image { crop, .. } => {
                                                                        Some((id.clone(), crop.is_some()))
                                                                    }
                                                                    _ => None,
                                                                })
                                                        }).flatten()
                                                    })
                                                } else {
                                                    None
                                                };
                                                let seg_class = if single_image_sel.is_some() {
                                                    "wb-seg wb-seg-5"
                                                } else {
                                                    "wb-seg wb-seg-4"
                                                };
                                                let crop_btn = single_image_sel.as_ref().map(|(img_id, _)| {
                                                    let id_toggle = img_id.clone();
                                                    let id_active = img_id.clone();
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class=move || {
                                                                if cropping_image_id.get().as_deref() == Some(id_active.as_str()) {
                                                                    "wb-seg-btn active"
                                                                } else {
                                                                    "wb-seg-btn"
                                                                }
                                                            }
                                                            title=move || {
                                                                if cropping_image_id.get().as_deref() == Some(id_toggle.as_str()) {
                                                                    "Finish cropping (Enter / Esc)"
                                                                } else {
                                                                    "Crop image (or double-click image)"
                                                                }
                                                            }
                                                            aria-label="Crop image"
                                                            on:click={
                                                                let id_click = img_id.clone();
                                                                move |_| {
                                                                    let cur = cropping_image_id.try_get_untracked().flatten();
                                                                    if cur.as_deref() == Some(id_click.as_str()) {
                                                                        let _ = cropping_image_id.try_set(None);
                                                                    } else {
                                                                        let _ = cropping_image_id.try_set(Some(id_click.clone()));
                                                                    }
                                                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                                }
                                                            }
                                                        >
                                                            <Icon kind=IconKind::Crop size=14 />
                                                        </button>
                                                    }
                                                });
                                                let reset_crop_btn = single_image_sel.and_then(|(img_id, has_crop)| {
                                                    if !has_crop {
                                                        return None;
                                                    }
                                                    let id_reset = img_id;
                                                    let push_reset = push_history;
                                                    let persist_reset = p_crop.clone();
                                                    Some(view! {
                                                        <button
                                                            type="button"
                                                            class="wb-seg-btn"
                                                            style="margin-top: 6px; width: 100%; justify-content: center; gap: 6px;"
                                                            title="Reset image crop"
                                                            aria-label="Reset image crop"
                                                            on:click=move |_| {
                                                                push_reset();
                                                                let ts = now_ms();
                                                                let mut updated_nb = None;
                                                                let _ = notebook.try_update(|nb_mut| {
                                                                    if let Some(p) = nb_mut.active_page_mut() {
                                                                        if let Some(target) = p.elements.iter_mut().find(|e| e.id == id_reset) {
                                                                            geometry::reset_image_crop(target);
                                                                            target.updated_at = ts;
                                                                        }
                                                                        p.updated_at = ts;
                                                                        nb_mut.updated_at = ts;
                                                                        updated_nb = Some(nb_mut.clone());
                                                                    }
                                                                });
                                                                if let Some(nb_save) = updated_nb {
                                                                    persist_reset(&nb_save);
                                                                }
                                                                let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                                            }
                                                        >
                                                            <Icon kind=IconKind::RotateCcw size=13 />
                                                            <span>"Reset crop"</span>
                                                        </button>
                                                    })
                                                });
                                                let single_download_media = if sel.len() == 1 {
                                                    let target_id = sel.iter().next().cloned();
                                                    target_id.and_then(|id| {
                                                        notebook.try_with_untracked(|nb| {
                                                            nb.active_page()
                                                                .and_then(|p| p.elements.iter().find(|e| e.id == id))
                                                                .and_then(extract_downloadable_media)
                                                        }).flatten()
                                                    })
                                                } else {
                                                    None
                                                };
                                                let download_media_btn = single_download_media.map(|media| {
                                                    let label = match &media {
                                                        DownloadableMedia::Pdf { .. } => "Download PDF",
                                                        DownloadableMedia::Image { .. } => "Download image",
                                                    };
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="wb-seg-btn"
                                                            title=label
                                                            aria-label=label
                                                            on:click=move |_| {
                                                                let uid_opt = auth.user.try_get_untracked().flatten().map(|u| u.uid);
                                                                spawn_download_media(media.clone(), uid_opt, ctx_toast);
                                                            }
                                                        >
                                                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                                                                <polyline points="7 10 12 15 17 10" />
                                                                <line x1="12" y1="15" x2="12" y2="3" />
                                                            </svg>
                                                        </button>
                                                    }
                                                });
                                                view! {
                                                    <div class=seg_class>
                                                        {crop_btn}
                                                        <button type="button" class="wb-seg-btn" title="Group / Ungroup (Ctrl+G)" aria-label="Group or ungroup" on:click=move |_| g()>
                                                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                                <rect x="3" y="3" width="7" height="7" rx="1" />
                                                                <rect x="14" y="14" width="7" height="7" rx="1" />
                                                                <path d="M10 6h4a2 2 0 0 1 2 2v6" />
                                                                <path d="M6 10v6a2 2 0 0 0 2 2h6" />
                                                            </svg>
                                                        </button>
                                                        <button type="button" class="wb-seg-btn" title="Lock / Unlock (Ctrl+Shift+L)" aria-label="Lock or unlock" on:click=move |_| l()>
                                                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                                <rect x="5" y="11" width="14" height="10" rx="2" />
                                                                <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                                                            </svg>
                                                        </button>
                                                        <button type="button" class="wb-seg-btn" title="Duplicate (Ctrl+D)" aria-label="Duplicate" on:click=move |_| d1()>
                                                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                                <rect x="9" y="9" width="13" height="13" rx="2" />
                                                                <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
                                                            </svg>
                                                        </button>
                                                        <button type="button" class="wb-seg-btn danger" title="Delete (Del)" aria-label="Delete" on:click=move |_| d2()>
                                                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                                                <path d="M3 6h18" />
                                                                <path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" />
                                                                <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                                                            </svg>
                                                        </button>
                                                    </div>
                                                    {reset_crop_btn}
                                                    {download_media_btn}
                                                }
                                            }
                                        </div>
                                    }
                                })
                            }}
                        </aside>
                    }
                })}

                // Bottom-Left Compact Zoom Bar (with Zoom Menu) & Notebook Mode Sheet Controls
                <div class="wb-bottom-left">
                    {move || {
                        let nb_info = notebook.with(|nb| {
                            nb.active_page().and_then(|p| {
                                p.is_notebook_mode().then_some(p.sheet_count.max(1))
                            })
                        });
                        nb_info.map(|sheets| {
                            let persist_add = Arc::clone(&persist_for_nb_sheets);
                            view! {
                                <div class="wb-pill-group">
                                    <span
                                        class="wb-ctrl-btn"
                                        style="pointer-events: none; font-size: 11px; padding: 0 8px; width: auto;"
                                        title="Notebook Mode (paged vertical document)"
                                    >
                                        {format!("{sheets} {}", if sheets == 1 { "Sheet" } else { "Sheets" })}
                                    </span>
                                    <button
                                        type="button"
                                        class="wb-ctrl-btn"
                                        style="width: auto; padding: 0 8px; gap: 4px; font-size: 11px;"
                                        title="Add new page sheet below"
                                        aria-label="Add new notebook sheet"
                                        on:click=move |_| {
                                            let ts = now_ms();
                                            let mut saved = None;
                                            let _ = notebook.try_update(|nb| {
                                                if let Some(p) = nb.active_page_mut() {
                                                    p.sheet_count = p.sheet_count.max(1).saturating_add(1);
                                                    let new_idx = (p.sheet_count - 1) as f64;
                                                    let sheet_step = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_HEIGHT
                                                        + pdf_studio_core::whiteboard::NOTEBOOK_SHEET_GAP;
                                                    p.camera.y = -(new_idx * sheet_step * p.camera.zoom) + 28.0;
                                                    p.updated_at = ts;
                                                    nb.updated_at = ts;
                                                    saved = Some(nb.clone());
                                                }
                                            });
                                            if let Some(nb) = saved {
                                                persist_add(&nb);
                                            }
                                            scene_cache_sig.set_value(None);
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        }
                                    >
                                        <Icon kind=IconKind::Plus size=12 />
                                        <span>"Page"</span>
                                    </button>
                                    <button
                                        type="button"
                                        class="wb-ctrl-btn"
                                        style="width: auto; padding: 0 8px; font-size: 11px;"
                                        title="Fit page width to screen"
                                        aria-label="Fit notebook width"
                                        on:click=move |_| {
                                            let vw = canvas_ref
                                                .get_untracked()
                                                .map(|c| c.get_bounding_client_rect().width())
                                                .unwrap_or(1024.0)
                                                .max(320.0);
                                            let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
                                            let new_z = ((vw - 48.0) / sheet_w).clamp(0.25, 2.0);
                                            let _ = notebook.try_update(|nb| {
                                                if let Some(p) = nb.active_page_mut() {
                                                    p.camera.zoom = new_z;
                                                    p.camera.x = (vw - sheet_w * new_z) * 0.5;
                                                }
                                            });
                                            let _ = live_zoom_pct.try_set((new_z * 100.0).round() as i32);
                                            scene_cache_sig.set_value(None);
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        }
                                    >"Fit"</button>
                                </div>
                            }
                        })
                    }}
                    <div class="wb-pill-group">
                        <button
                            type="button"
                            class="wb-ctrl-btn"
                            title="Zoom out"
                            aria-label="Zoom out"
                            on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                            on:click=move |ev: web_sys::MouseEvent| {
                                ev.stop_propagation();
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        let old_z = p.camera.zoom.max(0.05);
                                        let new_z = (old_z / 1.2).clamp(0.1, 6.0);
                                        if vw > 1.0 && vh > 1.0 {
                                            let cx = vw * 0.5;
                                            let cy = vh * 0.5;
                                            let ratio = new_z / old_z;
                                            p.camera.x = cx - (cx - p.camera.x) * ratio;
                                            p.camera.y = cy - (cy - p.camera.y) * ratio;
                                        }
                                        p.camera.zoom = new_z;
                                        final_z = Some(new_z);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        ><Icon kind=IconKind::Minus size=14 /></button>
                        <button
                            type="button"
                            class=move || if show_zoom_menu.get() { "wb-ctrl-btn wb-zoom-val active" } else { "wb-ctrl-btn wb-zoom-val" }
                            title="Zoom options"
                            aria-label="Zoom options"
                            aria-expanded=move || if show_zoom_menu.get() { "true" } else { "false" }
                            aria-haspopup="menu"
                            on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                            on:click=move |ev: web_sys::MouseEvent| {
                                ev.stop_propagation();
                                let _ = show_menu.try_set(false);
                                let _ = show_more_tools.try_set(false);
                                let _ = show_zoom_menu.try_update(|v| *v = !*v);
                            }
                        >{move || format!("{}%", zoom_pct.get())}</button>
                        <button
                            type="button"
                            class="wb-ctrl-btn"
                            title="Zoom in"
                            aria-label="Zoom in"
                            on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                            on:click=move |ev: web_sys::MouseEvent| {
                                ev.stop_propagation();
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        let old_z = p.camera.zoom.max(0.05);
                                        let new_z = (old_z * 1.2).clamp(0.1, 6.0);
                                        if vw > 1.0 && vh > 1.0 {
                                            let cx = vw * 0.5;
                                            let cy = vh * 0.5;
                                            let ratio = new_z / old_z;
                                            p.camera.x = cx - (cx - p.camera.x) * ratio;
                                            p.camera.y = cy - (cy - p.camera.y) * ratio;
                                        }
                                        p.camera.zoom = new_z;
                                        final_z = Some(new_z);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        ><Icon kind=IconKind::Plus size=14 /></button>
                    </div>

                    <div class="wb-pill-group">
                        <button
                            type="button"
                            class="wb-ctrl-btn"
                            title="Undo (Ctrl+Z)"
                            disabled=move || !can_undo.get()
                            on:click={
                                let u = do_undo.clone();
                                move |_| u()
                            }
                        ><Icon kind=IconKind::Undo2 size=14 /></button>
                        <button
                            type="button"
                            class="wb-ctrl-btn"
                            title="Redo (Ctrl+Y / Ctrl+Shift+Z)"
                            disabled=move || !can_redo.get()
                            on:click={
                                let r = do_redo.clone();
                                move |_| r()
                            }
                        ><Icon kind=IconKind::Redo2 size=14 /></button>
                    </div>

                    <div class="wb-pill-group">
                        <button
                            type="button"
                            class=move || if minimap_open.get() { "wb-ctrl-btn active" } else { "wb-ctrl-btn" }
                            title="Toggle canvas minimap"
                            aria-label="Toggle canvas minimap"
                            on:click=move |_| {
                                let _ = minimap_open.try_update(|v| *v = !*v);
                            }
                        ><Icon kind=IconKind::Map size=14 /></button>
                    </div>
                </div>

                // Stage-level Zoom Preset Popover (outside overflow-x:auto / backdrop-filter ancestors so never clipped)
                {move || show_zoom_menu.get().then(|| view! {
                    <div
                        class="wb-menu wb-zoom-menu"
                        role="menu"
                        aria-label="Zoom actions"
                        on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                        on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                    >
                        <div class="wb-menu-section-label">"Quick zoom"</div>
                        <div class="wb-zoom-presets">
                            {[0.5_f64, 1.0_f64, 1.5_f64, 2.0_f64].into_iter().map(|target_z| {
                                let label = format!("{}%", (target_z * 100.0).round() as i32);
                                let target_pct = (target_z * 100.0).round() as i32;
                                view! {
                                    <button
                                        type="button"
                                        class=move || if (zoom_pct.get() - target_pct).abs() <= 1 { "wb-zoom-preset-btn active" } else { "wb-zoom-preset-btn" }
                                        on:click=move |_| {
                                            let _ = show_zoom_menu.try_set(false);
                                            let (vw, vh) = stage_ref
                                                .get_untracked()
                                                .map(|s| {
                                                    let r = s.get_bounding_client_rect();
                                                    (r.width(), r.height())
                                                })
                                                .unwrap_or((0.0, 0.0));
                                            let _ = notebook.try_update(|nb| {
                                                if let Some(p) = nb.active_page_mut() {
                                                    let old_z = p.camera.zoom.max(0.05);
                                                    if vw > 1.0 && vh > 1.0 {
                                                        let cx = vw * 0.5;
                                                        let cy = vh * 0.5;
                                                        let ratio = target_z / old_z;
                                                        p.camera.x = cx - (cx - p.camera.x) * ratio;
                                                        p.camera.y = cy - (cy - p.camera.y) * ratio;
                                                    }
                                                    p.camera.zoom = target_z;
                                                }
                                            });
                                            let _ = live_zoom_pct.try_set(target_pct);
                                            scene_cache_sig.set_value(None);
                                            let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                        }
                                    >{label}</button>
                                }
                            }).collect_view()}
                        </div>
                        <div class="wb-menu-sep" />
                        <button
                            type="button"
                            class="wb-menu-item"
                            on:click=move |_| {
                                let _ = show_zoom_menu.try_set(false);
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        let old_z = p.camera.zoom.max(0.05);
                                        let new_z = (old_z * 1.2).clamp(0.1, 6.0);
                                        if vw > 1.0 && vh > 1.0 {
                                            let cx = vw * 0.5;
                                            let cy = vh * 0.5;
                                            let ratio = new_z / old_z;
                                            p.camera.x = cx - (cx - p.camera.x) * ratio;
                                            p.camera.y = cy - (cy - p.camera.y) * ratio;
                                        }
                                        p.camera.zoom = new_z;
                                        final_z = Some(new_z);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        >
                            <Icon kind=IconKind::ZoomIn size=14 />
                            <span>"Zoom in"</span>
                        </button>
                        <button
                            type="button"
                            class="wb-menu-item"
                            on:click=move |_| {
                                let _ = show_zoom_menu.try_set(false);
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        let old_z = p.camera.zoom.max(0.05);
                                        let new_z = (old_z / 1.2).clamp(0.1, 6.0);
                                        if vw > 1.0 && vh > 1.0 {
                                            let cx = vw * 0.5;
                                            let cy = vh * 0.5;
                                            let ratio = new_z / old_z;
                                            p.camera.x = cx - (cx - p.camera.x) * ratio;
                                            p.camera.y = cy - (cy - p.camera.y) * ratio;
                                        }
                                        p.camera.zoom = new_z;
                                        final_z = Some(new_z);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        >
                            <Icon kind=IconKind::ZoomOut size=14 />
                            <span>"Zoom out"</span>
                        </button>
                        <button
                            type="button"
                            class="wb-menu-item"
                            on:click=move |_| {
                                let _ = show_zoom_menu.try_set(false);
                                let (vw, vh) = stage_ref
                                    .get_untracked()
                                    .map(|s| {
                                        let r = s.get_bounding_client_rect();
                                        (r.width(), r.height())
                                    })
                                    .unwrap_or((0.0, 0.0));
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        p.camera = reset_camera_to_last_stroke(p, vw, vh);
                                        final_z = Some(p.camera.zoom);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        >
                            <span>"Reset to 100%"</span>
                            <span class="wb-menu-kbd">"Ctrl+0"</span>
                        </button>
                        <div class="wb-menu-sep" />
                        <button
                            type="button"
                            class="wb-menu-item"
                            on:click=move |_| {
                                let _ = show_zoom_menu.try_set(false);
                                let Some(stage) = stage_ref.get_untracked() else {
                                    return;
                                };
                                let r = stage.get_bounding_client_rect();
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        p.camera = fit_camera_to_page(p, r.width(), r.height());
                                        final_z = Some(p.camera.zoom);
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        >
                            <Icon kind=IconKind::Maximize2 size=14 />
                            <span>"Zoom to fit"</span>
                        </button>
                        <button
                            type="button"
                            class="wb-menu-item"
                            disabled=move || selected_ids.get().is_empty()
                            on:click=move |_| {
                                let _ = show_zoom_menu.try_set(false);
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if sel.is_empty() {
                                    return;
                                }
                                let Some(stage) = stage_ref.get_untracked() else {
                                    return;
                                };
                                let r = stage.get_bounding_client_rect();
                                let mut final_z = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(p) = nb.active_page_mut() {
                                        if let Some(b) = selection_bounds(&p.elements, &sel) {
                                            p.camera = fit_camera_to_bounds(b, r.width(), r.height());
                                            final_z = Some(p.camera.zoom);
                                        }
                                    }
                                });
                                if let Some(z) = final_z {
                                    let _ = live_zoom_pct.try_set((z * 100.0).round() as i32);
                                    scene_cache_sig.set_value(None);
                                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                                }
                            }
                        >
                            <span>"Zoom to selection"</span>
                        </button>
                    </div>
                })}

                // Stage-level Tool Feedback Toast (outside .wb-dock overflow-x:auto so never clipped or scrolling the dock)
                {move || {
                    let editable = !notebook.with(|nb| nb.view_mode);
                    if !editable {
                        return None;
                    }
                    active_tool_tip.get().map(|tip| {
                        let has_subbar = active_tool.get() == WhiteboardTool::Eraser;
                        let cls = if has_subbar {
                            "wb-tool-toast has-subbar"
                        } else {
                            "wb-tool-toast"
                        };
                        view! {
                            <div class=cls role="status" aria-live="polite">{tip}</div>
                        }
                    })
                }}

                // Stage-level More Tools Popover (outside .wb-dock overflow-x:auto / backdrop-filter so never clipped on touch/tablet)
                {move || show_more_tools.get().then(|| view! {
                    <div
                        class="wb-menu wb-more-menu"
                        role="menu"
                        aria-label="More tools"
                        on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                        on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                    >
                        <div class="wb-menu-section-label">"More tools"</div>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::Image { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                let _ = show_more_tools.try_set(false);
                                if let Some(inp) = image_input_ref.get_untracked() {
                                    inp.click();
                                }
                            }
                        >
                            <Icon kind=IconKind::ImagePlus size=14 />
                            <span>"Insert image"</span>
                            <span class="wb-menu-kbd">"9"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::Frame { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::Frame);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::Frame size=14 />
                            <span>"Frame tool"</span>
                            <span class="wb-menu-kbd">"F"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::StickyNote { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::StickyNote);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::FileText size=14 />
                            <span>"Sticky note"</span>
                            <span class="wb-menu-kbd">"N"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::Laser { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::Laser);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::Sparkles size=14 />
                            <span>"Laser pointer"</span>
                            <span class="wb-menu-kbd">"K"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::Highlighter { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::Highlighter);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::Highlighter size=14 />
                            <span>"Highlighter"</span>
                            <span class="wb-menu-kbd">"M"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::Lasso { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::Lasso);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::Lasso size=14 />
                            <span>"Lasso selection"</span>
                            <span class="wb-menu-kbd">"S"</span>
                        </button>
                        <button
                            type="button"
                            class=move || if active_tool.get() == WhiteboardTool::BucketFill { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                switch_tool(WhiteboardTool::BucketFill);
                                let _ = show_more_tools.try_set(false);
                            }
                        >
                            <Icon kind=IconKind::PaintBucket size=14 />
                            <span>"Bucket fill"</span>
                            <span class="wb-menu-kbd">"B"</span>
                        </button>
                        <div class="wb-menu-sep" />
                        <button
                            type="button"
                            class=move || if draw_to_shape.get() { "wb-menu-item active" } else { "wb-menu-item" }
                            on:click=move |_| {
                                let _ = draw_to_shape.try_update(|v| *v = !*v);
                            }
                        >
                            <Icon kind=IconKind::Shapes size=14 />
                            <span>"Draw-to-shape"</span>
                            <span class="wb-menu-kbd">{move || if draw_to_shape.get() { "On" } else { "Off" }}</span>
                        </button>
                        <button
                            type="button"
                            class="wb-menu-item"
                            on:click=move |_| {
                                let _ = show_more_tools.try_set(false);
                                if let Some(inp) = file_input_ref.get_untracked() {
                                    inp.click();
                                }
                            }
                        >
                            <Icon kind=IconKind::Upload size=14 />
                            <span>"Import file / PDF"</span>
                        </button>
                    </div>
                })}

                // Bottom-Center "Scroll back to content" pill (direct child of stage so left:50% centers within viewport)
                {move || show_scroll_back.get().then(|| view! {
                    <button
                        type="button"
                        class="wb-scroll-back-pill"
                        title="Center view on latest written content"
                        on:pointerdown=move |ev: web_sys::PointerEvent| ev.stop_propagation()
                        on:click=move |ev: web_sys::MouseEvent| {
                            ev.stop_propagation();
                            let stage_dims = stage_ref
                                .get_untracked()
                                .map(|s| {
                                    let r = s.get_bounding_client_rect();
                                    (r.width(), r.height())
                                })
                                .unwrap_or((960.0, 640.0));
                            let last_id = last_written_element_id.try_get_untracked().flatten();
                            let _ = notebook.try_update(|nb_m| {
                                if let Some(p) = nb_m.active_page_mut() {
                                    if let Some(target) = latest_written_element(p, last_id.as_deref()) {
                                        p.camera = center_camera_on_element(
                                            target,
                                            p.camera.zoom,
                                            stage_dims.0,
                                            stage_dims.1,
                                        );
                                    } else {
                                        p.camera = fit_camera_to_page(p, stage_dims.0, stage_dims.1);
                                    }
                                }
                            });
                            let _ = show_scroll_back.try_set(false);
                        }
                    >
                        <Icon kind=IconKind::Compass size=14 />
                        <span>"Scroll back to content"</span>
                    </button>
                })}

                // Bottom-Right Minimap Panel (when toggled on) & Zen / View Mode Exit Pills
                <div class="wb-bottom-right">
                    {move || {
                        let (zen_mode, view_mode) = notebook.with(|nb| (nb.zen_mode, nb.view_mode));
                        let p_v = persist_for_mode_banners.clone();
                        let p_z = persist_for_mode_banners.clone();
                    let mm_down = on_minimap_pointer_down.clone();
                    let mm_move = on_minimap_pointer_move.clone();
                    let mm_up = on_minimap_pointer_up.clone();
                    view! {
                        {(!zen_mode && minimap_open.get()).then(move || {
                            let mm_d = mm_down.clone();
                            let mm_m = mm_move.clone();
                            let mm_u = mm_up.clone();
                            let mm_c = mm_up.clone();
                            view! {
                                <div class="wb-minimap-wrap" aria-label="Canvas minimap">
                                    <div class="wb-minimap-head">
                                        <span>"Minimap"</span>
                                        <button
                                            type="button"
                                            class="wb-ctrl-btn"
                                            title="Hide minimap"
                                            on:click=move |_| {
                                                let _ = minimap_open.try_set(false);
                                            }
                                        >
                                            <Icon kind=IconKind::Minimize2 size=12 />
                                        </button>
                                    </div>
                                    <canvas
                                        node_ref=minimap_ref
                                        class="wb-minimap-canvas"
                                        style="touch-action:none;cursor:grab;"
                                        on:pointerdown=mm_d
                                        on:pointermove=mm_m
                                        on:pointerup=mm_u
                                        on:pointercancel=mm_c
                                    />
                                </div>
                            }
                        })}
                            {view_mode.then(|| view! {
                                <button
                                    type="button"
                                    class="wb-pill-btn active"
                                    title="Exit read-only View Mode (Alt+R)"
                                    on:click=move |_| {
                                        let _ = notebook.try_update(|nb_m| {
                                            nb_m.view_mode = false;
                                        });
                                        let _ = notebook.try_with_untracked(|saved| p_v(saved));
                                    }
                                >
                                    <Icon kind=IconKind::Eye size=13 />
                                    <span>"View mode (Exit)"</span>
                                </button>
                            })}
                            {zen_mode.then(|| view! {
                                <button
                                    type="button"
                                    class="wb-pill-btn active"
                                    title="Exit Zen Mode (Alt+Z)"
                                    on:click=move |_| {
                                        let _ = notebook.try_update(|nb_m| {
                                            nb_m.zen_mode = false;
                                        });
                                        let _ = notebook.try_with_untracked(|saved| p_z(saved));
                                    }
                                >
                                    <Icon kind=IconKind::Coffee size=13 />
                                    <span>"Exit Zen Mode"</span>
                                </button>
                            })}
                        }
                    }}
                </div>
            </div>

            <PenSettingsModal
                is_open=pen_settings_open
                settings=stylus_settings
                telemetry=tablet_telemetry
                return_focus_to=menu_btn_ref
            />

            <AuthModal
                is_open=auth_modal_open
                initial_mode=auth_modal_mode.get()
                on_close=Callback::new(move |_| auth_modal_open.set(false))
            />

            <UserProfile
                is_open=profile_open
                on_close=Callback::new(move |_| profile_open.set(false))
            />
        </div>
    }
}
