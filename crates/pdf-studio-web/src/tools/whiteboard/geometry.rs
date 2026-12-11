//! Pure-Rust whiteboard geometry, hit-testing, 8-handle resize, rotation,
//! marquee selection, and custom add-on extension traits.

use pdf_studio_core::whiteboard::{
    CameraState, CustomElementPayload, ElementKind, WhiteboardElement, WhiteboardPage,
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Rotate,
}

impl ResizeHandle {
    pub fn cursor(self) -> &'static str {
        match self {
            ResizeHandle::Nw | ResizeHandle::Se => "nwse-resize",
            ResizeHandle::Ne | ResizeHandle::Sw => "nesw-resize",
            ResizeHandle::N | ResizeHandle::S => "ns-resize",
            ResizeHandle::E | ResizeHandle::W => "ew-resize",
            ResizeHandle::Rotate => "grab",
        }
    }
}

/// Extension hook trait for future custom element plugins (e.g. LaTeX blocks,
/// sticky notes, PDF excerpts, live widgets) without refactoring core loops.
pub trait CustomElementPlugin {
    fn plugin_id(&self) -> &'static str;
    fn default_size(&self) -> (f64, f64) {
        (220.0, 120.0)
    }
    fn label<'a>(&self, payload: &'a CustomElementPayload) -> &'a str {
        payload
            .data
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or(&payload.kind)
    }
}

pub fn screen_to_world(camera: &CameraState, sx: f64, sy: f64) -> (f64, f64) {
    let z = camera.zoom.max(0.05);
    ((sx - camera.x) / z, (sy - camera.y) / z)
}

pub fn world_to_screen(camera: &CameraState, wx: f64, wy: f64) -> (f64, f64) {
    (wx * camera.zoom + camera.x, wy * camera.zoom + camera.y)
}

pub fn snap_coord(val: f64, snap_enabled: bool, grid_size: f64) -> f64 {
    if !snap_enabled || grid_size <= 1.0 {
        val
    } else {
        (val / grid_size).round() * grid_size
    }
}

pub fn rotate_point(px: f64, py: f64, cx: f64, cy: f64, angle: f64) -> (f64, f64) {
    if angle.abs() < 1e-6 {
        return (px, py);
    }
    let dx = px - cx;
    let dy = py - cy;
    let c = angle.cos();
    let s = angle.sin();
    (cx + dx * c - dy * s, cy + dx * s + dy * c)
}

pub fn unrotate_point(px: f64, py: f64, cx: f64, cy: f64, angle: f64) -> (f64, f64) {
    rotate_point(px, py, cx, cy, -angle)
}

pub fn dist_to_segment(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-6 {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
}

pub fn normalize_element_bounds(el: &mut WhiteboardElement) {
    if matches!(
        el.kind,
        ElementKind::Line { .. } | ElementKind::Arrow { .. } | ElementKind::Freehand { .. }
    ) {
        return;
    }
    if el.width < 0.0 {
        el.x += el.width;
        el.width = -el.width;
    }
    if el.height < 0.0 {
        el.y += el.height;
        el.height = -el.height;
    }
}

pub fn hit_test_element(el: &WhiteboardElement, wx: f64, wy: f64, zoom: f64) -> bool {
    let pad = (8.0 / zoom.max(0.2)).max(el.style.stroke_width * 0.75 + 4.0);
    let (cx, cy) = el.center();
    let (lx, ly) = unrotate_point(wx, wy, cx, cy, el.angle);

    match &el.kind {
        ElementKind::Line { points }
        | ElementKind::Arrow { points, .. }
        | ElementKind::Freehand { points, .. } => {
            if points.len() < 2 {
                let (x1, y1, x2, y2) = el.bounds();
                return lx >= x1 - pad && lx <= x2 + pad && ly >= y1 - pad && ly <= y2 + pad;
            }
            for win in points.windows(2) {
                let x1 = el.x + win[0][0];
                let y1 = el.y + win[0][1];
                let x2 = el.x + win[1][0];
                let y2 = el.y + win[1][1];
                if dist_to_segment(lx, ly, x1, y1, x2, y2) <= pad {
                    return true;
                }
            }
            false
        }
        ElementKind::Ellipse => {
            let (x1, y1, x2, y2) = el.bounds();
            let rx = ((x2 - x1) * 0.5).max(1.0);
            let ry = ((y2 - y1) * 0.5).max(1.0);
            let nx = (lx - cx) / (rx + pad);
            let ny = (ly - cy) / (ry + pad);
            let outer = nx * nx + ny * ny <= 1.0;
            if el.style.fill_color != "transparent" {
                outer
            } else {
                let irx = (rx - pad).max(1.0);
                let iry = (ry - pad).max(1.0);
                let inx = (lx - cx) / irx;
                let iny = (ly - cy) / iry;
                outer && (inx * inx + iny * iny >= 0.72 || rx < pad * 2.0 || ry < pad * 2.0)
            }
        }
        ElementKind::Diamond => {
            let (x1, y1, x2, y2) = el.bounds();
            let rx = ((x2 - x1) * 0.5).max(1.0);
            let ry = ((y2 - y1) * 0.5).max(1.0);
            let d = (lx - cx).abs() / (rx + pad) + (ly - cy).abs() / (ry + pad);
            d <= 1.05
        }
        ElementKind::Rectangle
        | ElementKind::Text { .. }
        | ElementKind::Image { .. }
        | ElementKind::Custom(_) => {
            let (x1, y1, x2, y2) = el.bounds();
            lx >= x1 - pad && lx <= x2 + pad && ly >= y1 - pad && ly <= y2 + pad
        }
    }
}

pub fn hit_test_page<'a>(
    page: &'a WhiteboardPage,
    wx: f64,
    wy: f64,
) -> Option<&'a WhiteboardElement> {
    let mut sorted: Vec<&WhiteboardElement> = page.elements.iter().collect();
    sorted.sort_by_key(|e| e.z_index);
    sorted
        .into_iter()
        .rev()
        .find(|el| hit_test_element(el, wx, wy, page.camera.zoom))
}

pub fn selection_bounds(
    elements: &[WhiteboardElement],
    selected: &HashSet<String>,
) -> Option<(f64, f64, f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut found = false;

    for el in elements {
        if !selected.contains(&el.id) {
            continue;
        }
        found = true;
        let (x1, y1, x2, y2) = el.bounds();
        min_x = min_x.min(x1);
        min_y = min_y.min(y1);
        max_x = max_x.max(x2);
        max_y = max_y.max(y2);
    }

    if found {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

pub fn handle_positions(bounds: (f64, f64, f64, f64), zoom: f64) -> [(ResizeHandle, f64, f64); 9] {
    let (x1, y1, x2, y2) = bounds;
    let mx = (x1 + x2) * 0.5;
    let my = (y1 + y2) * 0.5;
    let rot_offset = 28.0 / zoom.max(0.2);
    [
        (ResizeHandle::Nw, x1, y1),
        (ResizeHandle::N, mx, y1),
        (ResizeHandle::Ne, x2, y1),
        (ResizeHandle::E, x2, my),
        (ResizeHandle::Se, x2, y2),
        (ResizeHandle::S, mx, y2),
        (ResizeHandle::Sw, x1, y2),
        (ResizeHandle::W, x1, my),
        (ResizeHandle::Rotate, mx, y1 - rot_offset),
    ]
}

pub fn hit_test_handle(
    bounds: (f64, f64, f64, f64),
    angle: f64,
    wx: f64,
    wy: f64,
    zoom: f64,
) -> Option<ResizeHandle> {
    let (x1, y1, x2, y2) = bounds;
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let (lx, ly) = unrotate_point(wx, wy, cx, cy, angle);
    let r = 10.0 / zoom.max(0.2);
    for (handle, hx, hy) in handle_positions(bounds, zoom) {
        if (lx - hx).abs() <= r && (ly - hy).abs() <= r {
            return Some(handle);
        }
    }
    None
}

pub fn elements_in_marquee(
    page: &WhiteboardPage,
    mx1: f64,
    my1: f64,
    mx2: f64,
    my2: f64,
) -> HashSet<String> {
    let rx1 = mx1.min(mx2);
    let ry1 = my1.min(my2);
    let rx2 = mx1.max(mx2);
    let ry2 = my1.max(my2);
    page.elements
        .iter()
        .filter(|el| {
            let (x1, y1, x2, y2) = el.bounds();
            x2 >= rx1 && x1 <= rx2 && y2 >= ry1 && y1 <= ry2
        })
        .map(|el| el.id.clone())
        .collect()
}

pub fn apply_resize_to_element(
    orig: &WhiteboardElement,
    handle: ResizeHandle,
    dx: f64,
    dy: f64,
    keep_aspect: bool,
) -> WhiteboardElement {
    let mut el = orig.clone();
    let (mut x1, mut y1, mut x2, mut y2) = orig.bounds();
    match handle {
        ResizeHandle::Nw => {
            x1 += dx;
            y1 += dy;
        }
        ResizeHandle::N => {
            y1 += dy;
        }
        ResizeHandle::Ne => {
            x2 += dx;
            y1 += dy;
        }
        ResizeHandle::E => {
            x2 += dx;
        }
        ResizeHandle::Se => {
            x2 += dx;
            y2 += dy;
        }
        ResizeHandle::S => {
            y2 += dy;
        }
        ResizeHandle::Sw => {
            x1 += dx;
            y2 += dy;
        }
        ResizeHandle::W => {
            x1 += dx;
        }
        ResizeHandle::Rotate => return el,
    }

    let nw = (x2 - x1).max(12.0);
    let mut nh = (y2 - y1).max(12.0);
    if keep_aspect && orig.width.abs() > 1.0 && orig.height.abs() > 1.0 {
        let ratio = orig.width.abs() / orig.height.abs();
        if (nw / nh - ratio).abs() > 1e-4 {
            nh = (nw / ratio).max(12.0);
        }
    }

    let old_w = orig.width.abs().max(1.0);
    let old_h = orig.height.abs().max(1.0);
    let sx = nw / old_w;
    let sy = nh / old_h;

    el.x = x1.min(x2 - nw);
    el.y = y1.min(y2 - nh);
    if matches!(handle, ResizeHandle::E | ResizeHandle::Se | ResizeHandle::Ne) {
        el.x = x1;
    }
    if matches!(handle, ResizeHandle::S | ResizeHandle::Se | ResizeHandle::Sw) {
        el.y = y1;
    }
    el.width = nw;
    el.height = nh;

    match &mut el.kind {
        ElementKind::Line { points }
        | ElementKind::Arrow { points, .. }
        | ElementKind::Freehand { points, .. } => {
            for pt in points.iter_mut() {
                pt[0] *= sx;
                pt[1] *= sy;
            }
        }
        _ => {}
    }

    el
}

pub fn fit_camera_to_page(
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
) -> CameraState {
    if page.elements.is_empty() || viewport_w < 10.0 || viewport_h < 10.0 {
        return CameraState::default();
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for el in &page.elements {
        let (x1, y1, x2, y2) = el.bounds();
        min_x = min_x.min(x1);
        min_y = min_y.min(y1);
        max_x = max_x.max(x2);
        max_y = max_y.max(y2);
    }
    let content_w = (max_x - min_x).max(40.0);
    let content_h = (max_y - min_y).max(40.0);
    let pad = 80.0;
    let zoom = ((viewport_w - pad * 2.0) / content_w)
        .min((viewport_h - pad * 2.0) / content_h)
        .clamp(0.15, 2.5);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    CameraState {
        x: viewport_w * 0.5 - cx * zoom,
        y: viewport_h * 0.5 - cy * zoom,
        zoom,
    }
}
