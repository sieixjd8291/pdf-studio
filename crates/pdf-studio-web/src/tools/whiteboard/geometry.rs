//! Pure-Rust whiteboard geometry, hit-testing, 8-handle resize, rotation,
//! marquee selection, and custom add-on extension traits.

use pdf_studio_core::whiteboard::{
    ArrowBinding, ArrowRouting, Arrowhead, CameraState, CustomElementPayload, ElementKind,
    WhiteboardElement, WhiteboardPage,
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinearHandle {
    /// Existing vertex index (`0` = start, `len-1` = end, middle = bend/control point)
    Point(usize),
    /// Virtual midpoint on a straight 2-point line/arrow; dragging bends it into a 3-point curve
    Midpoint,
}

#[derive(Debug, Clone)]
pub struct SnapBindingCandidate {
    pub element_id: String,
    pub fixed_point: [f64; 2],
    pub snap_x: f64,
    pub snap_y: f64,
    pub gap: f64,
}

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
    match &mut el.kind {
        ElementKind::Line { points }
        | ElementKind::Arrow { points, .. }
        | ElementKind::Freehand { points, .. } => {
            if points.is_empty() {
                if el.width < 0.0 {
                    el.x += el.width;
                    el.width = -el.width;
                }
                if el.height < 0.0 {
                    el.y += el.height;
                    el.height = -el.height;
                }
                return;
            }
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for pt in points.iter() {
                min_x = min_x.min(pt[0]);
                min_y = min_y.min(pt[1]);
                max_x = max_x.max(pt[0]);
                max_y = max_y.max(pt[1]);
            }
            if min_x.is_finite() && min_y.is_finite() {
                el.x += min_x;
                el.y += min_y;
                for pt in points.iter_mut() {
                    pt[0] -= min_x;
                    pt[1] -= min_y;
                }
                el.width = (max_x - min_x).max(0.0);
                el.height = (max_y - min_y).max(0.0);
            }
        }
        _ => {
            if el.width < 0.0 {
                el.x += el.width;
                el.width = -el.width;
            }
            if el.height < 0.0 {
                el.y += el.height;
                el.height = -el.height;
            }
        }
    }
}

/// Returns the axis-aligned bounding box of an element in world space,
/// accounting for its rotation angle.
pub fn rotated_aabb(el: &WhiteboardElement) -> (f64, f64, f64, f64) {
    let (x1, y1, x2, y2) = el.bounds();
    if el.angle.abs() < 1e-6 {
        return (x1, y1, x2, y2);
    }
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let corners = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (px, py) in corners {
        let (rx, ry) = rotate_point(px, py, cx, cy, el.angle);
        min_x = min_x.min(rx);
        min_y = min_y.min(ry);
        max_x = max_x.max(rx);
        max_y = max_y.max(ry);
    }
    (min_x, min_y, max_x, max_y)
}

fn stroke_hit_pad(el: &WhiteboardElement, zoom: f64) -> f64 {
    let z = zoom.max(0.25);
    (el.style.stroke_width * 0.5 + 3.0 / z).max(5.0 / z)
}

/// Exact distance from `(wx, wy)` to the nearest actual stroke segment of a
/// `Freehand`, `Line`, or `Arrow` element, in world coordinates.
fn stroke_min_distance(el: &WhiteboardElement, wx: f64, wy: f64) -> Option<f64> {
    let (cx, cy) = el.center();
    let (lx, ly) = unrotate_point(wx, wy, cx, cy, el.angle);
    match &el.kind {
        ElementKind::Line { points } => {
            if points.is_empty() {
                return None;
            }
            if points.len() == 1 {
                let p = (el.x + points[0][0], el.y + points[0][1]);
                return Some(((lx - p.0).powi(2) + (ly - p.1).powi(2)).sqrt());
            }
            if points.len() == 3 {
                let p0 = (el.x + points[0][0], el.y + points[0][1]);
                let pm = (el.x + points[1][0], el.y + points[1][1]);
                let p2 = (el.x + points[2][0], el.y + points[2][1]);
                let cx_q = 2.0 * pm.0 - 0.5 * (p0.0 + p2.0);
                let cy_q = 2.0 * pm.1 - 0.5 * (p0.1 + p2.1);
                let mut prev = p0;
                let mut best = f64::INFINITY;
                for i in 1..=12 {
                    let t = i as f64 / 12.0;
                    let mt = 1.0 - t;
                    let cur = (
                        mt * mt * p0.0 + 2.0 * mt * t * cx_q + t * t * p2.0,
                        mt * mt * p0.1 + 2.0 * mt * t * cy_q + t * t * p2.1,
                    );
                    best = best.min(dist_to_segment(lx, ly, prev.0, prev.1, cur.0, cur.1));
                    prev = cur;
                }
                return Some(best);
            }
            let mut best = f64::INFINITY;
            for win in points.windows(2) {
                let d = dist_to_segment(
                    lx,
                    ly,
                    el.x + win[0][0],
                    el.y + win[0][1],
                    el.x + win[1][0],
                    el.y + win[1][1],
                );
                if d < best {
                    best = d;
                }
            }
            Some(best)
        }
        ElementKind::Arrow {
            points, routing, ..
        } => {
            if points.is_empty() {
                return None;
            }
            if points.len() == 1 {
                let p = (el.x + points[0][0], el.y + points[0][1]);
                return Some(((lx - p.0).powi(2) + (ly - p.1).powi(2)).sqrt());
            }
            if matches!(routing, ArrowRouting::Curved) {
                let p0 = (el.x + points[0][0], el.y + points[0][1]);
                let p2 = (
                    el.x + points[points.len() - 1][0],
                    el.y + points[points.len() - 1][1],
                );
                let (cx_q, cy_q) = if points.len() >= 3 {
                    let pm = (el.x + points[1][0], el.y + points[1][1]);
                    (
                        2.0 * pm.0 - 0.5 * (p0.0 + p2.0),
                        2.0 * pm.1 - 0.5 * (p0.1 + p2.1),
                    )
                } else {
                    (
                        (p0.0 + p2.0) * 0.5 - (p2.1 - p0.1) * 0.22,
                        (p0.1 + p2.1) * 0.5 + (p2.0 - p0.0) * 0.22,
                    )
                };
                let mut prev = p0;
                let mut best = f64::INFINITY;
                for i in 1..=12 {
                    let t = i as f64 / 12.0;
                    let mt = 1.0 - t;
                    let cur = (
                        mt * mt * p0.0 + 2.0 * mt * t * cx_q + t * t * p2.0,
                        mt * mt * p0.1 + 2.0 * mt * t * cy_q + t * t * p2.1,
                    );
                    best = best.min(dist_to_segment(lx, ly, prev.0, prev.1, cur.0, cur.1));
                    prev = cur;
                }
                return Some(best);
            }
            let mut best = f64::INFINITY;
            for win in points.windows(2) {
                let d = dist_to_segment(
                    lx,
                    ly,
                    el.x + win[0][0],
                    el.y + win[0][1],
                    el.x + win[1][0],
                    el.y + win[1][1],
                );
                if d < best {
                    best = d;
                }
            }
            Some(best)
        }
        ElementKind::Freehand { points, .. } => {
            if points.is_empty() {
                return None;
            }
            if points.len() == 1 {
                let p = (el.x + points[0][0], el.y + points[0][1]);
                return Some(((lx - p.0).powi(2) + (ly - p.1).powi(2)).sqrt());
            }
            let mut best = f64::INFINITY;
            for win in points.windows(2) {
                let d = dist_to_segment(
                    lx,
                    ly,
                    el.x + win[0][0],
                    el.y + win[0][1],
                    el.x + win[1][0],
                    el.y + win[1][1],
                );
                if d < best {
                    best = d;
                }
            }
            Some(best)
        }
        _ => None,
    }
}

/// Returns the world-space polyline for linear/freehand elements (accounting for rotation and curves).
fn element_world_polyline(el: &WhiteboardElement) -> Option<Vec<[f64; 2]>> {
    let (cx, cy) = el.center();
    let rot = |x: f64, y: f64| -> [f64; 2] {
        let (rx, ry) = rotate_point(x, y, cx, cy, el.angle);
        [rx, ry]
    };
    match &el.kind {
        ElementKind::Freehand { points, .. } => {
            if points.is_empty() {
                return Some(vec![rot(el.x, el.y)]);
            }
            Some(points.iter().map(|p| rot(el.x + p[0], el.y + p[1])).collect())
        }
        ElementKind::Line { points } => {
            if points.len() == 3 {
                let p0 = (el.x + points[0][0], el.y + points[0][1]);
                let pm = (el.x + points[1][0], el.y + points[1][1]);
                let p2 = (el.x + points[2][0], el.y + points[2][1]);
                let cx_q = 2.0 * pm.0 - 0.5 * (p0.0 + p2.0);
                let cy_q = 2.0 * pm.1 - 0.5 * (p0.1 + p2.1);
                let mut out = Vec::with_capacity(13);
                for i in 0..=12 {
                    let t = i as f64 / 12.0;
                    let mt = 1.0 - t;
                    out.push(rot(
                        mt * mt * p0.0 + 2.0 * mt * t * cx_q + t * t * p2.0,
                        mt * mt * p0.1 + 2.0 * mt * t * cy_q + t * t * p2.1,
                    ));
                }
                Some(out)
            } else if points.is_empty() {
                Some(vec![rot(el.x, el.y)])
            } else {
                Some(points.iter().map(|p| rot(el.x + p[0], el.y + p[1])).collect())
            }
        }
        ElementKind::Arrow {
            points, routing, ..
        } => {
            if points.is_empty() {
                return Some(vec![rot(el.x, el.y)]);
            }
            if matches!(routing, ArrowRouting::Curved) && points.len() >= 2 {
                let p0 = (el.x + points[0][0], el.y + points[0][1]);
                let p2 = (
                    el.x + points[points.len() - 1][0],
                    el.y + points[points.len() - 1][1],
                );
                let (cx_q, cy_q) = if points.len() >= 3 {
                    let pm = (el.x + points[1][0], el.y + points[1][1]);
                    (
                        2.0 * pm.0 - 0.5 * (p0.0 + p2.0),
                        2.0 * pm.1 - 0.5 * (p0.1 + p2.1),
                    )
                } else {
                    (
                        (p0.0 + p2.0) * 0.5 - (p2.1 - p0.1) * 0.22,
                        (p0.1 + p2.1) * 0.5 + (p2.0 - p0.0) * 0.22,
                    )
                };
                let mut out = Vec::with_capacity(13);
                for i in 0..=12 {
                    let t = i as f64 / 12.0;
                    let mt = 1.0 - t;
                    out.push(rot(
                        mt * mt * p0.0 + 2.0 * mt * t * cx_q + t * t * p2.0,
                        mt * mt * p0.1 + 2.0 * mt * t * cy_q + t * t * p2.1,
                    ));
                }
                Some(out)
            } else {
                Some(points.iter().map(|p| rot(el.x + p[0], el.y + p[1])).collect())
            }
        }
        _ => None,
    }
}

fn segment_intersects_rect(a: [f64; 2], b: [f64; 2], rx1: f64, ry1: f64, rx2: f64, ry2: f64) -> bool {
    if (a[0] >= rx1 && a[0] <= rx2 && a[1] >= ry1 && a[1] <= ry2)
        || (b[0] >= rx1 && b[0] <= rx2 && b[1] >= ry1 && b[1] <= ry2)
    {
        return true;
    }
    if a[0].max(b[0]) < rx1 || a[0].min(b[0]) > rx2 || a[1].max(b[1]) < ry1 || a[1].min(b[1]) > ry2
    {
        return false;
    }
    let edges = [
        ([rx1, ry1], [rx2, ry1]),
        ([rx2, ry1], [rx2, ry2]),
        ([rx2, ry2], [rx1, ry2]),
        ([rx1, ry2], [rx1, ry1]),
    ];
    edges.iter().any(|&(c, d)| segments_intersect(a, b, c, d))
}

pub fn hit_test_element(el: &WhiteboardElement, wx: f64, wy: f64, zoom: f64) -> bool {
    if let Some(d) = stroke_min_distance(el, wx, wy) {
        return d <= stroke_hit_pad(el, zoom);
    }
    let pad = (8.0 / zoom.max(0.2)).max(el.style.stroke_width * 0.75 + 4.0);
    let (cx, cy) = el.center();
    let (lx, ly) = unrotate_point(wx, wy, cx, cy, el.angle);

    match &el.kind {
        ElementKind::Line { .. }
        | ElementKind::Arrow { .. }
        | ElementKind::Freehand { .. } => {
            let (x1, y1, x2, y2) = el.bounds();
            let sp = stroke_hit_pad(el, zoom);
            lx >= x1 - sp && lx <= x2 + sp && ly >= y1 - sp && ly <= y2 + sp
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
        ElementKind::Frame { .. } => {
            let (x1, y1, x2, y2) = el.bounds();
            let in_label = lx >= x1 && lx <= (x1 + 140.0).min(x2) && ly >= y1 - 24.0 && ly <= y1 + pad;
            let on_border = lx >= x1 - pad
                && lx <= x2 + pad
                && ly >= y1 - pad
                && ly <= y2 + pad
                && (lx <= x1 + pad || lx >= x2 - pad || ly <= y1 + pad || ly >= y2 - pad);
            in_label || on_border
        }
        ElementKind::Rectangle
        | ElementKind::Text { .. }
        | ElementKind::StickyNote { .. }
        | ElementKind::Image { .. }
        | ElementKind::PdfDocument { .. }
        | ElementKind::FileCard { .. }
        | ElementKind::Custom(_) => {
            let (x1, y1, x2, y2) = el.bounds();
            lx >= x1 - pad && lx <= x2 + pad && ly >= y1 - pad && ly <= y2 + pad
        }
    }
}

/// Non-destructive Excalidraw-style image cropping via resize handles.
/// Trims the visible frame in place while updating normalized `ImageCrop` coordinates.
pub fn apply_crop_to_element(
    orig: &WhiteboardElement,
    handle: ResizeHandle,
    dx: f64,
    dy: f64,
) -> WhiteboardElement {
    let mut out = orig.clone();
    let ElementKind::Image { crop, .. } = &mut out.kind else {
        return out;
    };
    let c = crop.unwrap_or_default();
    let (ox1, oy1, ox2, oy2) = orig.bounds();
    let ow = (ox2 - ox1).max(1.0);
    let oh = (oy2 - oy1).max(1.0);
    let full_w = ow / c.width.clamp(0.01, 1.0);
    let full_h = oh / c.height.clamp(0.01, 1.0);
    let full_x = ox1 - c.x.clamp(0.0, 1.0) * full_w;
    let full_y = oy1 - c.y.clamp(0.0, 1.0) * full_h;
    let full_x2 = full_x + full_w;
    let full_y2 = full_y + full_h;

    // Rotate drag delta into the element's local frame
    let (ldx, ldy) = if orig.angle.abs() > 1e-4 {
        let cos = (-orig.angle).cos();
        let sin = (-orig.angle).sin();
        (dx * cos - dy * sin, dx * sin + dy * cos)
    } else {
        (dx, dy)
    };

    let min_w = (full_w * 0.05).max(16.0).min(full_w);
    let min_h = (full_h * 0.05).max(16.0).min(full_h);

    let mut nx1 = ox1;
    let mut ny1 = oy1;
    let mut nx2 = ox2;
    let mut ny2 = oy2;

    match handle {
        ResizeHandle::Nw => {
            nx1 = (ox1 + ldx).clamp(full_x, ox2 - min_w);
            ny1 = (oy1 + ldy).clamp(full_y, oy2 - min_h);
        }
        ResizeHandle::N => {
            ny1 = (oy1 + ldy).clamp(full_y, oy2 - min_h);
        }
        ResizeHandle::Ne => {
            nx2 = (ox2 + ldx).clamp(ox1 + min_w, full_x2);
            ny1 = (oy1 + ldy).clamp(full_y, oy2 - min_h);
        }
        ResizeHandle::E => {
            nx2 = (ox2 + ldx).clamp(ox1 + min_w, full_x2);
        }
        ResizeHandle::Se => {
            nx2 = (ox2 + ldx).clamp(ox1 + min_w, full_x2);
            ny2 = (oy2 + ldy).clamp(oy1 + min_h, full_y2);
        }
        ResizeHandle::S => {
            ny2 = (oy2 + ldy).clamp(oy1 + min_h, full_y2);
        }
        ResizeHandle::Sw => {
            nx1 = (ox1 + ldx).clamp(full_x, ox2 - min_w);
            ny2 = (oy2 + ldy).clamp(oy1 + min_h, full_y2);
        }
        ResizeHandle::W => {
            nx1 = (ox1 + ldx).clamp(full_x, ox2 - min_w);
        }
        ResizeHandle::Rotate => return out,
    }

    let cx = ((nx1 - full_x) / full_w).clamp(0.0, 0.99);
    let cy = ((ny1 - full_y) / full_h).clamp(0.0, 0.99);
    let cw = ((nx2 - nx1) / full_w).clamp(0.01, 1.0 - cx);
    let ch = ((ny2 - ny1) / full_h).clamp(0.01, 1.0 - cy);

    out.x = nx1;
    out.y = ny1;
    out.width = (nx2 - nx1).max(1.0);
    out.height = (ny2 - ny1).max(1.0);
    *crop = if cx <= 1e-3 && cy <= 1e-3 && cw >= 0.999 && ch >= 0.999 {
        None
    } else {
        Some(pdf_studio_core::whiteboard::ImageCrop {
            x: cx,
            y: cy,
            width: cw,
            height: ch,
        })
    };
    out
}

/// Restores a cropped image back to its full uncropped frame in place.
pub fn reset_image_crop(el: &mut WhiteboardElement) {
    let ElementKind::Image { crop, .. } = &mut el.kind else {
        return;
    };
    let Some(c) = crop.take() else {
        return;
    };
    let (ox1, oy1, ox2, oy2) = el.bounds();
    let ow = (ox2 - ox1).max(1.0);
    let oh = (oy2 - oy1).max(1.0);
    let full_w = ow / c.width.clamp(0.01, 1.0);
    let full_h = oh / c.height.clamp(0.01, 1.0);
    el.x = ox1 - c.x.clamp(0.0, 1.0) * full_w;
    el.y = oy1 - c.y.clamp(0.0, 1.0) * full_h;
    el.width = full_w;
    el.height = full_h;
}

/// Returns `true` for protected elements (`Image`, `PdfDocument`, `FileCard`, `Text`)
/// that must never be targeted, dimmed, or erased by the Eraser tool.
pub fn is_eraser_protected(el: &WhiteboardElement) -> bool {
    matches!(
        el.kind,
        ElementKind::Image { .. }
            | ElementKind::PdfDocument { .. }
            | ElementKind::FileCard { .. }
            | ElementKind::Text { .. }
    )
}

pub fn hit_test_erasable_page<'a>(
    page: &'a WhiteboardPage,
    wx: f64,
    wy: f64,
) -> Option<&'a WhiteboardElement> {
    let zoom = page.camera.zoom;
    let pad = (14.0 / zoom.max(0.2)).max(14.0);
    let mut best: Option<(i64, usize, &'a WhiteboardElement)> = None;
    for (idx, el) in page.elements.iter().enumerate() {
        if el.locked || is_eraser_protected(el) {
            continue;
        }
        if let Some((best_z, best_idx, _)) = best {
            if el.z_index < best_z || (el.z_index == best_z && idx < best_idx) {
                continue;
            }
        }
        if el.angle.abs() <= 1e-4 {
            let (x1, y1, x2, y2) = el.bounds();
            let extra = pad + el.style.stroke_width * 0.5;
            if wx < x1 - extra || wx > x2 + extra || wy < y1 - extra || wy > y2 + extra {
                continue;
            }
        }
        if hit_test_element(el, wx, wy, zoom) {
            best = Some((el.z_index, idx, el));
        }
    }
    best.map(|(_, _, el)| el)
}

pub fn hit_test_page<'a>(
    page: &'a WhiteboardPage,
    wx: f64,
    wy: f64,
) -> Option<&'a WhiteboardElement> {
    let zoom = page.camera.zoom;
    let pad = (10.0 / zoom.max(0.25)).max(10.0);
    // Prefer closest hit when multiple strokes overlap the click tolerance,
    // while still respecting z-order against background shapes/images/PDFs.
    let mut best_stroke: Option<(f64, i64, usize, &'a WhiteboardElement)> = None;
    let mut best_shape: Option<(i64, usize, &'a WhiteboardElement)> = None;

    for (idx, el) in page.elements.iter().enumerate() {
        let (x1, y1, x2, y2) = rotated_aabb(el);
        let extra = pad + el.style.stroke_width * 0.5;
        if wx < x1 - extra || wx > x2 + extra || wy < y1 - extra || wy > y2 + extra {
            continue;
        }
        if let Some(d) = stroke_min_distance(el, wx, wy) {
            if d <= stroke_hit_pad(el, zoom) {
                let effective_d = (d - el.style.stroke_width * 0.5).max(0.0);
                let better = match best_stroke {
                    None => true,
                    Some((bd, bz, bidx, _)) => {
                        if (effective_d - bd).abs() <= 1.25 {
                            el.z_index > bz || (el.z_index == bz && idx > bidx)
                        } else {
                            effective_d < bd
                        }
                    }
                };
                if better {
                    best_stroke = Some((effective_d, el.z_index, idx, el));
                }
            }
            continue;
        }
        if let Some((best_z, best_idx, _)) = best_shape {
            if el.z_index < best_z || (el.z_index == best_z && idx < best_idx) {
                continue;
            }
        }
        if hit_test_element(el, wx, wy, zoom) {
            best_shape = Some((el.z_index, idx, el));
        }
    }

    match (best_stroke, best_shape) {
        (Some((_, sz, sidx, sel)), Some((bz, bidx, bel))) => {
            if sz > bz || (sz == bz && sidx >= bidx) {
                Some(sel)
            } else {
                Some(bel)
            }
        }
        (Some((_, _, _, sel)), None) => Some(sel),
        (None, Some((_, _, bel))) => Some(bel),
        (None, None) => None,
    }
}

pub fn selection_bounds(
    elements: &[WhiteboardElement],
    selected: &HashSet<String>,
) -> Option<(f64, f64, f64, f64)> {
    let mut selected_els: Vec<&WhiteboardElement> = elements
        .iter()
        .filter(|el| selected.contains(&el.id))
        .collect();
    if selected_els.is_empty() {
        return None;
    }
    if selected_els.len() == 1 {
        return Some(selected_els.remove(0).bounds());
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for el in selected_els {
        let (x1, y1, x2, y2) = rotated_aabb(el);
        min_x = min_x.min(x1);
        min_y = min_y.min(y1);
        max_x = max_x.max(x2);
        max_y = max_y.max(y2);
    }

    Some((min_x, min_y, max_x, max_y))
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
    let r = 13.0 / zoom.max(0.2);
    for (handle, hx, hy) in handle_positions(bounds, zoom) {
        if (lx - hx).abs() <= r && (ly - hy).abs() <= r {
            return Some(handle);
        }
    }
    None
}

/// True when `el` is a single straight 2-point line or arrow (Excalidraw shows only
/// endpoint + midpoint handles without a bounding box until bent/curved).
pub fn is_straight_two_point_linear(el: &WhiteboardElement) -> bool {
    if el.angle.abs() > 1e-4 {
        return false;
    }
    match &el.kind {
        ElementKind::Line { points } => points.len() == 2,
        ElementKind::Arrow {
            points, routing, ..
        } => points.len() == 2 && matches!(routing, ArrowRouting::Straight),
        _ => false,
    }
}

/// World-space positions of endpoint / control-point / midpoint handles for Line & Arrow elements.
pub fn linear_handle_positions(el: &WhiteboardElement) -> Vec<(LinearHandle, f64, f64)> {
    let pts = match &el.kind {
        ElementKind::Line { points } | ElementKind::Arrow { points, .. } => points,
        _ => return Vec::new(),
    };
    if pts.len() < 2 {
        return Vec::new();
    }
    let (cx, cy) = el.center();
    let mut out = Vec::with_capacity(pts.len() + 1);
    for (i, p) in pts.iter().enumerate() {
        let (wx, wy) = rotate_point(el.x + p[0], el.y + p[1], cx, cy, el.angle);
        out.push((LinearHandle::Point(i), wx, wy));
    }
    if pts.len() == 2 {
        let mx = el.x + (pts[0][0] + pts[1][0]) * 0.5;
        let my = el.y + (pts[0][1] + pts[1][1]) * 0.5;
        let (wx, wy) = rotate_point(mx, my, cx, cy, el.angle);
        out.push((LinearHandle::Midpoint, wx, wy));
    }
    out
}

pub fn hit_test_linear_handle(
    el: &WhiteboardElement,
    wx: f64,
    wy: f64,
    zoom: f64,
) -> Option<LinearHandle> {
    let r = 10.5 / zoom.max(0.2);
    for (handle, hx, hy) in linear_handle_positions(el) {
        let hit_r = match handle {
            LinearHandle::Point(_) => r,
            LinearHandle::Midpoint => r * 0.92,
        };
        if (wx - hx).hypot(wy - hy) <= hit_r {
            return Some(handle);
        }
    }
    None
}

pub fn is_bindable_element(el: &WhiteboardElement) -> bool {
    !matches!(
        el.kind,
        ElementKind::Line { .. } | ElementKind::Arrow { .. } | ElementKind::Freehand { .. }
    )
}

/// Projects `(wx, wy)` onto `el`'s outer perimeter plus `gap` outward, returning
/// `(fixed_point_normalized, snap_wx, snap_wy)`.
pub fn project_point_to_element_border(
    el: &WhiteboardElement,
    wx: f64,
    wy: f64,
    gap: f64,
) -> ([f64; 2], f64, f64) {
    let (x1, y1, x2, y2) = el.bounds();
    let w = (x2 - x1).max(1.0);
    let h = (y2 - y1).max(1.0);
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let (lx, ly) = unrotate_point(wx, wy, cx, cy, el.angle);

    let (bx, by) = match &el.kind {
        ElementKind::Ellipse => {
            let rx = w * 0.5;
            let ry = h * 0.5;
            let dx = lx - cx;
            let dy = ly - cy;
            let ang = dy.atan2(dx);
            (cx + (rx + gap) * ang.cos(), cy + (ry + gap) * ang.sin())
        }
        ElementKind::Diamond => {
            let rx = w * 0.5;
            let ry = h * 0.5;
            let dx = lx - cx;
            let dy = ly - cy;
            let norm = (dx.abs() / rx.max(1.0)) + (dy.abs() / ry.max(1.0));
            if norm > 1e-4 {
                let s = 1.0 / norm;
                let px = cx + dx * s;
                let py = cy + dy * s;
                let len = (px - cx).hypot(py - cy).max(1.0);
                (px + ((px - cx) / len) * gap, py + ((py - cy) / len) * gap)
            } else {
                (cx + rx + gap, cy)
            }
        }
        _ => {
            // Clamp to nearest box edge + outward gap
            let clamped_x = lx.clamp(x1, x2);
            let clamped_y = ly.clamp(y1, y2);
            let dl = (lx - x1).abs();
            let dr = (x2 - lx).abs();
            let dt = (ly - y1).abs();
            let db = (y2 - ly).abs();
            let inside = lx >= x1 && lx <= x2 && ly >= y1 && ly <= y2;
            if inside {
                let min_d = dl.min(dr).min(dt).min(db);
                if (min_d - dl).abs() < 1e-6 {
                    (x1 - gap, clamped_y)
                } else if (min_d - dr).abs() < 1e-6 {
                    (x2 + gap, clamped_y)
                } else if (min_d - dt).abs() < 1e-6 {
                    (clamped_x, y1 - gap)
                } else {
                    (clamped_x, y2 + gap)
                }
            } else {
                let vx = lx - clamped_x;
                let vy = ly - clamped_y;
                let len = vx.hypot(vy).max(1e-4);
                (clamped_x + (vx / len) * gap, clamped_y + (vy / len) * gap)
            }
        }
    };

    let fp = [
        ((bx - x1) / w).clamp(0.0, 1.0),
        ((by - y1) / h).clamp(0.0, 1.0),
    ];
    let (sx, sy) = rotate_point(bx, by, cx, cy, el.angle);
    (fp, sx, sy)
}

/// Finds the top-most bindable element near `(wx, wy)` for Excalidraw arrow snap-binding.
pub fn find_bindable_target(
    elements: &[WhiteboardElement],
    wx: f64,
    wy: f64,
    exclude_id: &str,
    zoom: f64,
) -> Option<SnapBindingCandidate> {
    let snap_pad = (18.0 / zoom.max(0.25)).clamp(10.0, 28.0);
    let mut sorted: Vec<&WhiteboardElement> = elements
        .iter()
        .filter(|e| e.id != exclude_id && is_bindable_element(e))
        .collect();
    sorted.sort_by_key(|e| e.z_index);

    for el in sorted.into_iter().rev() {
        let (x1, y1, x2, y2) = el.bounds();
        let cx = (x1 + x2) * 0.5;
        let cy = (y1 + y2) * 0.5;
        let (lx, ly) = unrotate_point(wx, wy, cx, cy, el.angle);
        if lx >= x1 - snap_pad
            && lx <= x2 + snap_pad
            && ly >= y1 - snap_pad
            && ly <= y2 + snap_pad
        {
            let gap = 6.0;
            let (fixed_point, snap_x, snap_y) = project_point_to_element_border(el, wx, wy, gap);
            return Some(SnapBindingCandidate {
                element_id: el.id.clone(),
                fixed_point,
                snap_x,
                snap_y,
                gap,
            });
        }
    }
    None
}

/// Resolves the world-space anchor point on `target` for an existing `ArrowBinding`.
pub fn resolve_binding_world_point(
    target: &WhiteboardElement,
    binding: &ArrowBinding,
    other_x: f64,
    other_y: f64,
) -> (f64, f64) {
    let (x1, y1, x2, y2) = target.bounds();
    let w = (x2 - x1).max(1.0);
    let h = (y2 - y1).max(1.0);
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let gap = binding.gap.max(0.0);

    // If fixed_point is near center, dynamically intersect ray from center toward other endpoint
    let fx = binding.fixed_point[0];
    let fy = binding.fixed_point[1];
    if (fx - 0.5).abs() < 0.08 && (fy - 0.5).abs() < 0.08 {
        let (_, sx, sy) = project_point_to_element_border(target, other_x, other_y, gap);
        return (sx, sy);
    }

    // Otherwise preserve the anchored edge side on target + outward gap
    let ax = x1 + fx.clamp(0.0, 1.0) * w;
    let ay = y1 + fy.clamp(0.0, 1.0) * h;
    let (rx, ry) = rotate_point(ax, ay, cx, cy, target.angle);
    let (_, sx, sy) = project_point_to_element_border(target, rx, ry, gap);
    (sx, sy)
}

/// Bidirectional snap: when dragging a bindable element (e.g. a Text box) near an arrow's
/// start or end point, finds that arrow endpoint so the element snaps & binds to the arrowhead!
pub fn find_arrow_endpoint_for_element(
    elements: &[WhiteboardElement],
    moving_el: &WhiteboardElement,
    zoom: f64,
) -> Option<(String, bool, SnapBindingCandidate)> {
    if !is_bindable_element(moving_el) {
        return None;
    }
    let snap_pad = (22.0 / zoom.max(0.25)).clamp(12.0, 34.0);
    let (x1, y1, x2, y2) = moving_el.bounds();
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;

    let mut best: Option<(f64, String, bool, SnapBindingCandidate)> = None;
    for el in elements {
        if el.id == moving_el.id {
            continue;
        }
        let ElementKind::Arrow {
            points,
            start_binding,
            end_binding,
            ..
        } = &el.kind
        else {
            continue;
        };
        if points.len() < 2 {
            continue;
        }
        let (acx, acy) = el.center();
        let endpoints = [
            (true, points[0], start_binding),
            (false, points[points.len() - 1], end_binding),
        ];
        for (is_start, pt, existing_binding) in endpoints {
            // Skip endpoints already bound to a different element
            if let Some(b) = existing_binding {
                if b.element_id != moving_el.id {
                    continue;
                }
            }
            let (ewx, ewy) = rotate_point(el.x + pt[0], el.y + pt[1], acx, acy, el.angle);
            let (lx, ly) = unrotate_point(ewx, ewy, cx, cy, moving_el.angle);
            if lx >= x1 - snap_pad
                && lx <= x2 + snap_pad
                && ly >= y1 - snap_pad
                && ly <= y2 + snap_pad
            {
                let clx = lx.clamp(x1, x2);
                let cly = ly.clamp(y1, y2);
                let dist = (lx - clx).hypot(ly - cly);
                let gap = 6.0;
                let (fixed_point, snap_x, snap_y) =
                    project_point_to_element_border(moving_el, ewx, ewy, gap);
                let cand = SnapBindingCandidate {
                    element_id: moving_el.id.clone(),
                    fixed_point,
                    snap_x,
                    snap_y,
                    gap,
                };
                if best.as_ref().map(|b| dist < b.0).unwrap_or(true) {
                    best = Some((dist, el.id.clone(), is_start, cand));
                }
            }
        }
    }
    best.map(|(_, arrow_id, is_start, cand)| (arrow_id, is_start, cand))
}

/// Re-computes endpoints of any arrows bound to elements in `moved_ids` (skipping arrows
/// that were themselves moved in the same drag).
pub fn update_bound_arrows(elements: &mut [WhiteboardElement], moved_ids: &HashSet<String>) {
    if moved_ids.is_empty() {
        return;
    }
    let snapshot: Vec<WhiteboardElement> = elements
        .iter()
        .filter(|e| moved_ids.contains(&e.id))
        .cloned()
        .collect();
    if snapshot.is_empty() {
        return;
    }

    for el in elements.iter_mut() {
        if moved_ids.contains(&el.id) {
            continue;
        }
        let mut changed = false;
        let (orig_x, orig_y) = (el.x, el.y);
        if let ElementKind::Arrow {
            points,
            start_binding,
            end_binding,
            ..
        } = &mut el.kind
        {
            if points.len() < 2 {
                continue;
            }
            let last_idx = points.len() - 1;
            let cur_end = (orig_x + points[last_idx][0], orig_y + points[last_idx][1]);

            if let Some(sb) = start_binding.as_ref() {
                if let Some(target) = snapshot.iter().find(|t| t.id == sb.element_id) {
                    let (nx, ny) = resolve_binding_world_point(target, sb, cur_end.0, cur_end.1);
                    points[0] = [nx - orig_x, ny - orig_y];
                    changed = true;
                }
            }
            if let Some(eb) = end_binding.as_ref() {
                if let Some(target) = snapshot.iter().find(|t| t.id == eb.element_id) {
                    let updated_start = (orig_x + points[0][0], orig_y + points[0][1]);
                    let (nx, ny) =
                        resolve_binding_world_point(target, eb, updated_start.0, updated_start.1);
                    points[last_idx] = [nx - orig_x, ny - orig_y];
                    changed = true;
                }
            }
        }
        if changed {
            el.angle = 0.0;
            normalize_element_bounds(el);
        }
    }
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
    let mut out = HashSet::new();
    for el in &page.elements {
        let (ax1, ay1, ax2, ay2) = rotated_aabb(el);
        let half_w = (el.style.stroke_width * 0.5).max(0.5);
        if ax2 + half_w < rx1 || ax1 - half_w > rx2 || ay2 + half_w < ry1 || ay1 - half_w > ry2 {
            continue;
        }
        if let Some(poly) = element_world_polyline(el) {
            let ex1 = rx1 - half_w;
            let ey1 = ry1 - half_w;
            let ex2 = rx2 + half_w;
            let ey2 = ry2 + half_w;
            let hit = if poly.len() == 1 {
                let p = poly[0];
                p[0] >= ex1 && p[0] <= ex2 && p[1] >= ey1 && p[1] <= ey2
            } else {
                poly.windows(2)
                    .any(|w| segment_intersects_rect(w[0], w[1], ex1, ey1, ex2, ey2))
            };
            if hit {
                out.insert(el.id.clone());
            }
            continue;
        }
        match &el.kind {
            ElementKind::Diamond => {
                let (x1, y1, x2, y2) = el.bounds();
                let (cx, cy) = el.center();
                let rot = |x: f64, y: f64| -> [f64; 2] {
                    let (rx, ry) = rotate_point(x, y, cx, cy, el.angle);
                    [rx, ry]
                };
                let verts = [
                    rot(cx, y1),
                    rot(x2, cy),
                    rot(cx, y2),
                    rot(x1, cy),
                ];
                let hit = (0..4).any(|i| {
                    segment_intersects_rect(verts[i], verts[(i + 1) % 4], rx1, ry1, rx2, ry2)
                }) || (el.style.fill_color != "transparent"
                    && point_in_polygon((rx1 + rx2) * 0.5, (ry1 + ry2) * 0.5, &verts));
                if hit {
                    out.insert(el.id.clone());
                }
            }
            ElementKind::Ellipse => {
                let (x1, y1, x2, y2) = el.bounds();
                let (cx, cy) = el.center();
                let erx = ((x2 - x1) * 0.5).max(1.0);
                let ery = ((y2 - y1) * 0.5).max(1.0);
                let mut pts = [[0.0_f64; 2]; 16];
                for (i, slot) in pts.iter_mut().enumerate() {
                    let a = (i as f64) * std::f64::consts::TAU / 16.0;
                    let (px, py) = rotate_point(cx + erx * a.cos(), cy + ery * a.sin(), cx, cy, el.angle);
                    *slot = [px, py];
                }
                let hit = (0..16).any(|i| {
                    segment_intersects_rect(pts[i], pts[(i + 1) % 16], rx1, ry1, rx2, ry2)
                }) || (el.style.fill_color != "transparent"
                    && point_in_polygon((rx1 + rx2) * 0.5, (ry1 + ry2) * 0.5, &pts));
                if hit {
                    out.insert(el.id.clone());
                }
            }
            _ => {
                out.insert(el.id.clone());
            }
        }
    }
    out
}

/// Returns `true` for imported/embedded visual assets (`Image`, `PdfDocument`, `FileCard`)
/// whose corner handles resize proportionally by default while edge handles resize a single axis.
pub fn is_aspect_locked_asset(el: &WhiteboardElement) -> bool {
    matches!(
        el.kind,
        ElementKind::Image { .. }
            | ElementKind::PdfDocument { .. }
            | ElementKind::FileCard { .. }
    )
}

pub fn apply_resize_to_element(
    orig: &WhiteboardElement,
    handle: ResizeHandle,
    dx: f64,
    dy: f64,
    keep_aspect: bool,
) -> WhiteboardElement {
    let mut el = orig.clone();
    let (ox1, oy1, ox2, oy2) = orig.bounds();
    let old_w = (ox2 - ox1).max(1.0);
    let old_h = (oy2 - oy1).max(1.0);
    let min_dim = 12.0;

    if is_aspect_locked_asset(orig) {
        if handle == ResizeHandle::Rotate {
            return el;
        }
        let cos_a = orig.angle.cos();
        let sin_a = orig.angle.sin();
        let (ldx, ldy) = if orig.angle.abs() > 1e-4 {
            (dx * cos_a + dy * sin_a, -dx * sin_a + dy * cos_a)
        } else {
            (dx, dy)
        };
        let is_corner = matches!(
            handle,
            ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::Se | ResizeHandle::Sw
        );
        let (nw, nh) = if is_corner {
            let cand_w = match handle {
                ResizeHandle::Nw | ResizeHandle::Sw => old_w - ldx,
                ResizeHandle::Ne | ResizeHandle::Se => old_w + ldx,
                _ => old_w,
            };
            let cand_h = match handle {
                ResizeHandle::Nw | ResizeHandle::Ne => old_h - ldy,
                ResizeHandle::Sw | ResizeHandle::Se => old_h + ldy,
                _ => old_h,
            };
            let sx = cand_w / old_w;
            let sy = cand_h / old_h;
            let raw_scale = if (sx - 1.0).abs() >= (sy - 1.0).abs() {
                sx
            } else {
                sy
            };
            let min_scale = (min_dim / old_w).max(min_dim / old_h);
            let scale = raw_scale.max(min_scale);
            (old_w * scale, old_h * scale)
        } else {
            match handle {
                ResizeHandle::E => ((old_w + ldx).max(min_dim), old_h),
                ResizeHandle::W => ((old_w - ldx).max(min_dim), old_h),
                ResizeHandle::S => (old_w, (old_h + ldy).max(min_dim)),
                ResizeHandle::N => (old_w, (old_h - ldy).max(min_dim)),
                _ => (old_w, old_h),
            }
        };
        let dcx_l = match handle {
            ResizeHandle::Nw | ResizeHandle::Sw | ResizeHandle::W => (old_w - nw) * 0.5,
            ResizeHandle::Ne | ResizeHandle::Se | ResizeHandle::E => (nw - old_w) * 0.5,
            _ => 0.0,
        };
        let dcy_l = match handle {
            ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::N => (old_h - nh) * 0.5,
            ResizeHandle::Sw | ResizeHandle::Se | ResizeHandle::S => (nh - old_h) * 0.5,
            _ => 0.0,
        };
        let (dcx_w, dcy_w) = if orig.angle.abs() > 1e-4 {
            (
                dcx_l * cos_a - dcy_l * sin_a,
                dcx_l * sin_a + dcy_l * cos_a,
            )
        } else {
            (dcx_l, dcy_l)
        };
        let (ocx, ocy) = orig.center();
        let ncx = ocx + dcx_w;
        let ncy = ocy + dcy_w;
        el.x = ncx - nw * 0.5;
        el.y = ncy - nh * 0.5;
        el.width = nw;
        el.height = nh;
        return el;
    }

    let (mut x1, mut y1, mut x2, mut y2) = (ox1, oy1, ox2, oy2);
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

    let nw = (x2 - x1).max(min_dim);
    let mut nh = (y2 - y1).max(min_dim);
    if keep_aspect && old_w > 1.0 && old_h > 1.0 {
        let ratio = old_w / old_h;
        if (nw / nh - ratio).abs() > 1e-4 {
            nh = (nw / ratio).max(min_dim);
        }
    }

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
                let wx = orig.x + pt[0];
                let wy = orig.y + pt[1];
                let nx = el.x + ((wx - ox1) / old_w) * nw;
                let ny = el.y + ((wy - oy1) / old_h) * nh;
                pt[0] = nx - el.x;
                pt[1] = ny - el.y;
            }
        }
        ElementKind::Text {
            text,
            font_size,
            wrap_width,
            ..
        } => {
            if matches!(
                handle,
                ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::Se | ResizeHandle::Sw
            ) {
                let orig_fs = (*font_size).max(8.0);
                let scale_x = (nw / old_w).max(0.05);
                let scale_y = (nh / old_h).max(0.05);
                let scale = if (scale_x - 1.0).abs() >= (scale_y - 1.0).abs() {
                    scale_x
                } else {
                    scale_y
                };
                let new_fs = (orig_fs * scale).clamp(8.0, 240.0);
                let actual_scale = new_fs / orig_fs;
                *font_size = new_fs;
                if let Some(w) = wrap_width.as_mut() {
                    *w = (*w * actual_scale).max(40.0);
                }
                let scaled_w = (old_w * actual_scale).max(12.0);
                let scaled_h = (old_h * actual_scale).max(new_fs * 1.32);
                match handle {
                    ResizeHandle::Se => {
                        el.x = ox1;
                        el.y = oy1;
                    }
                    ResizeHandle::Sw => {
                        el.x = ox2 - scaled_w;
                        el.y = oy1;
                    }
                    ResizeHandle::Ne => {
                        el.x = ox1;
                        el.y = oy2 - scaled_h;
                    }
                    ResizeHandle::Nw => {
                        el.x = ox2 - scaled_w;
                        el.y = oy2 - scaled_h;
                    }
                    _ => {}
                }
                el.width = scaled_w;
                el.height = scaled_h;
            } else if matches!(handle, ResizeHandle::E | ResizeHandle::W) {
                let w = nw.max(40.0);
                *wrap_width = Some(w);
                let lines = wrap_text_lines(text, w, *font_size);
                el.width = w;
                el.height = ((lines.len().max(1) as f64) * (*font_size) * 1.32).max(*font_size * 1.32);
                if matches!(handle, ResizeHandle::W) {
                    el.x = ox2 - w;
                } else {
                    el.x = ox1;
                }
                el.y = oy1;
            } else {
                el.x = ox1;
                el.y = oy1;
                el.width = old_w;
                el.height = old_h;
            }
        }
        _ => {}
    }

    el
}

/// Returns true when multi-selection corner resizing should lock aspect ratio (Excalidraw behavior:
/// Shift held, or selection contains aspect-sensitive media/text items).
pub fn group_should_lock_aspect(
    originals: &[WhiteboardElement],
    handle: ResizeHandle,
    shift_key: bool,
) -> bool {
    let is_corner = matches!(
        handle,
        ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::Se | ResizeHandle::Sw
    );
    if !is_corner {
        return false;
    }
    if shift_key {
        return true;
    }
    originals.iter().any(|el| {
        matches!(
            el.kind,
            ElementKind::Image { .. }
                | ElementKind::PdfDocument { .. }
                | ElementKind::FileCard { .. }
                | ElementKind::Text { .. }
                | ElementKind::StickyNote { .. }
        )
    })
}

/// Excalidraw-accurate multi-selection resize from the opposite anchor corner/edge.
/// Scales element positions, dimensions, inter-element gaps, linear/freehand points,
/// and text/sticky font sizes proportionally without flipping, colliding, or distorting.
pub fn apply_resize_to_group(
    originals: &[(String, WhiteboardElement)],
    orig_group_bounds: (f64, f64, f64, f64),
    handle: ResizeHandle,
    dx: f64,
    dy: f64,
    lock_aspect: bool,
) -> Vec<(String, WhiteboardElement)> {
    let (gx1, gy1, gx2, gy2) = orig_group_bounds;
    let gw = (gx2 - gx1).max(1.0);
    let gh = (gy2 - gy1).max(1.0);
    let min_dim = 20.0;

    let (mut nx1, mut ny1, mut nx2, mut ny2) = (gx1, gy1, gx2, gy2);
    match handle {
        ResizeHandle::Nw => {
            nx1 = (gx1 + dx).min(gx2 - min_dim);
            ny1 = (gy1 + dy).min(gy2 - min_dim);
        }
        ResizeHandle::N => {
            ny1 = (gy1 + dy).min(gy2 - min_dim);
        }
        ResizeHandle::Ne => {
            nx2 = (gx2 + dx).max(gx1 + min_dim);
            ny1 = (gy1 + dy).min(gy2 - min_dim);
        }
        ResizeHandle::E => {
            nx2 = (gx2 + dx).max(gx1 + min_dim);
        }
        ResizeHandle::Se => {
            nx2 = (gx2 + dx).max(gx1 + min_dim);
            ny2 = (gy2 + dy).max(gy1 + min_dim);
        }
        ResizeHandle::S => {
            ny2 = (gy2 + dy).max(gy1 + min_dim);
        }
        ResizeHandle::Sw => {
            nx1 = (gx1 + dx).min(gx2 - min_dim);
            ny2 = (gy2 + dy).max(gy1 + min_dim);
        }
        ResizeHandle::W => {
            nx1 = (gx1 + dx).min(gx2 - min_dim);
        }
        ResizeHandle::Rotate => return originals.to_vec(),
    }

    let is_corner = matches!(
        handle,
        ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::Se | ResizeHandle::Sw
    );
    let mut sx = ((nx2 - nx1) / gw).max(0.05);
    let mut sy = ((ny2 - ny1) / gh).max(0.05);
    if is_corner && lock_aspect {
        let min_scale = (min_dim / gw).max(min_dim / gh).max(0.05);
        let uniform = if (sx - 1.0).abs() >= (sy - 1.0).abs() {
            sx
        } else {
            sy
        }
        .max(min_scale);
        sx = uniform;
        sy = uniform;
    }

    let new_gx1 = if matches!(handle, ResizeHandle::Nw | ResizeHandle::Sw | ResizeHandle::W) {
        gx2 - gw * sx
    } else {
        gx1
    };
    let new_gy1 = if matches!(handle, ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::N) {
        gy2 - gh * sy
    } else {
        gy1
    };

    let font_scale = if is_corner {
        sx.min(sy)
    } else {
        (sx * sy).sqrt()
    };

    originals
        .iter()
        .map(|(id, orig)| {
            let mut el = orig.clone();
            match &mut el.kind {
                ElementKind::Line { points }
                | ElementKind::Arrow { points, .. }
                | ElementKind::Freehand { points, .. } => {
                    let (ocx, ocy) = orig.center();
                    let ncx = new_gx1 + (ocx - gx1) * sx;
                    let ncy = new_gy1 + (ocy - gy1) * sy;
                    let nw = (orig.width * sx).max(0.0);
                    let nh = (orig.height * sy).max(0.0);
                    if orig.angle.abs() > 1e-4 {
                        el.x = ncx - nw * 0.5;
                        el.y = ncy - nh * 0.5;
                    } else {
                        el.x = new_gx1 + (orig.x - gx1) * sx;
                        el.y = new_gy1 + (orig.y - gy1) * sy;
                    }
                    el.width = nw;
                    el.height = nh;
                    for pt in points.iter_mut() {
                        pt[0] *= sx;
                        pt[1] *= sy;
                    }
                }
                ElementKind::Text {
                    font_size,
                    wrap_width,
                    ..
                } => {
                    let (ox1, oy1, ox2, oy2) = orig.bounds();
                    let ow = (ox2 - ox1).max(1.0);
                    let oh = (oy2 - oy1).max(1.0);
                    let ocx = (ox1 + ox2) * 0.5;
                    let ocy = (oy1 + oy2) * 0.5;
                    let ncx = new_gx1 + (ocx - gx1) * sx;
                    let ncy = new_gy1 + (ocy - gy1) * sy;
                    let nw = (ow * sx).max(12.0);
                    let nh = (oh * sy).max(12.0);
                    *font_size = (*font_size * font_scale).clamp(8.0, 240.0);
                    if let Some(w) = wrap_width.as_mut() {
                        *w = (*w * sx).max(40.0);
                    }
                    el.x = ncx - nw * 0.5;
                    el.y = ncy - nh * 0.5;
                    el.width = nw;
                    el.height = nh;
                }
                ElementKind::StickyNote { font_size, .. } => {
                    let (ox1, oy1, ox2, oy2) = orig.bounds();
                    let ow = (ox2 - ox1).max(1.0);
                    let oh = (oy2 - oy1).max(1.0);
                    let ocx = (ox1 + ox2) * 0.5;
                    let ocy = (oy1 + oy2) * 0.5;
                    let ncx = new_gx1 + (ocx - gx1) * sx;
                    let ncy = new_gy1 + (ocy - gy1) * sy;
                    let nw = (ow * sx).max(24.0);
                    let nh = (oh * sy).max(24.0);
                    *font_size = (*font_size * font_scale).clamp(10.0, 72.0);
                    el.x = ncx - nw * 0.5;
                    el.y = ncy - nh * 0.5;
                    el.width = nw;
                    el.height = nh;
                }
                _ => {
                    let (ox1, oy1, ox2, oy2) = orig.bounds();
                    let ow = (ox2 - ox1).max(1.0);
                    let oh = (oy2 - oy1).max(1.0);
                    let ocx = (ox1 + ox2) * 0.5;
                    let ocy = (oy1 + oy2) * 0.5;
                    let ncx = new_gx1 + (ocx - gx1) * sx;
                    let ncy = new_gy1 + (ocy - gy1) * sy;
                    let nw = (ow * sx).max(8.0);
                    let nh = (oh * sy).max(8.0);
                    el.x = ncx - nw * 0.5;
                    el.y = ncy - nh * 0.5;
                    el.width = nw;
                    el.height = nh;
                }
            }
            (id.clone(), el)
        })
        .collect()
}

/// Returns true when at least one page element intersects the current viewport (or page is empty).
pub fn has_visible_elements_in_viewport(
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
) -> bool {
    if page.elements.is_empty() || viewport_w < 10.0 || viewport_h < 10.0 {
        return true;
    }
    let (vx1, vy1) = screen_to_world(&page.camera, 0.0, 0.0);
    let (vx2, vy2) = screen_to_world(&page.camera, viewport_w, viewport_h);
    page.elements.iter().any(|el| {
        let (x1, y1, x2, y2) = rotated_aabb(el);
        x2 >= vx1 && x1 <= vx2 && y2 >= vy1 && y1 <= vy2
    })
}

/// Centers the camera on a specific target element while keeping a comfortable zoom level.
pub fn center_camera_on_element(
    el: &WhiteboardElement,
    current_zoom: f64,
    viewport_w: f64,
    viewport_h: f64,
) -> CameraState {
    if viewport_w < 10.0 || viewport_h < 10.0 {
        return CameraState::default();
    }
    let (x1, y1, x2, y2) = rotated_aabb(el);
    let cx = (x1 + x2) * 0.5;
    let cy = (y1 + y2) * 0.5;
    let ew = (x2 - x1).max(40.0);
    let eh = (y2 - y1).max(40.0);
    let pad = 80.0;
    let fit_z = ((viewport_w - pad * 2.0) / ew)
        .min((viewport_h - pad * 2.0) / eh)
        .clamp(0.2, 2.0);
    let zoom = current_zoom.clamp(0.35, 2.0).min(fit_z.max(0.5));
    CameraState {
        x: viewport_w * 0.5 - cx * zoom,
        y: viewport_h * 0.5 - cy * zoom,
        zoom,
    }
}

/// Returns the most recently written/edited element on the page, falling back to the last element.
pub fn latest_written_element<'a>(
    page: &'a WhiteboardPage,
    last_edited_id: Option<&str>,
) -> Option<&'a WhiteboardElement> {
    if let Some(id) = last_edited_id {
        if let Some(el) = page.elements.iter().find(|e| e.id == id) {
            return Some(el);
        }
    }
    page.elements.last()
}

/// Word-wraps text to fit inside `max_width` world pixels at `font_size`.
pub fn wrap_text_lines(text: &str, max_width: f64, font_size: f64) -> Vec<String> {
    let char_w = (font_size * 0.56).max(4.0);
    let max_chars = ((max_width / char_w).floor() as usize).max(4);
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut cur_len = 0usize;
        for word in raw_line.split_inclusive(' ') {
            let wlen = word.chars().count();
            if cur_len > 0 && cur_len + wlen > max_chars {
                out.push(current.trim_end().to_string());
                current.clear();
                cur_len = 0;
            }
            if wlen > max_chars && cur_len == 0 {
                let mut chunk = String::new();
                let mut clen = 0usize;
                for ch in word.chars() {
                    if clen >= max_chars {
                        out.push(chunk);
                        chunk = String::new();
                        clen = 0;
                    }
                    chunk.push(ch);
                    clen += 1;
                }
                if !chunk.is_empty() {
                    current = chunk;
                    cur_len = clen;
                }
            } else {
                current.push_str(word);
                cur_len += wlen;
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

/// Returns IDs of all unlocked non-frame elements whose center falls inside `frame`.
pub fn frame_contained_element_ids(page: &WhiteboardPage, frame: &WhiteboardElement) -> Vec<String> {
    let (fx1, fy1, fx2, fy2) = frame.bounds();
    page.elements
        .iter()
        .filter(|el| {
            el.id != frame.id
                && !el.locked
                && !matches!(el.kind, ElementKind::Frame { .. })
                && {
                    let (cx, cy) = el.center();
                    cx >= fx1 && cx <= fx2 && cy >= fy1 && cy <= fy2
                }
        })
        .map(|el| el.id.clone())
        .collect()
}

pub fn fit_camera_to_bounds(
    bounds: (f64, f64, f64, f64),
    viewport_w: f64,
    viewport_h: f64,
) -> CameraState {
    if viewport_w < 10.0 || viewport_h < 10.0 {
        return CameraState::default();
    }
    let (min_x, min_y, max_x, max_y) = bounds;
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

pub fn fit_camera_to_page(
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
) -> CameraState {
    if viewport_w < 10.0 || viewport_h < 10.0 {
        return CameraState::default();
    }
    if page.is_notebook_mode() && page.elements.is_empty() {
        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
        let z = ((viewport_w - 48.0) / sheet_w).clamp(0.35, 1.25);
        return CameraState {
            x: ((viewport_w - sheet_w * z) * 0.5).max(12.0),
            y: 28.0,
            zoom: z,
        };
    }
    if page.elements.is_empty() {
        return CameraState::default();
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for el in &page.elements {
        let (x1, y1, x2, y2) = rotated_aabb(el);
        min_x = min_x.min(x1);
        min_y = min_y.min(y1);
        max_x = max_x.max(x2);
        max_y = max_y.max(y2);
    }
    fit_camera_to_bounds((min_x, min_y, max_x, max_y), viewport_w, viewport_h)
}

pub fn reset_camera_to_last_stroke(
    page: &WhiteboardPage,
    viewport_w: f64,
    viewport_h: f64,
) -> CameraState {
    if viewport_w < 10.0 || viewport_h < 10.0 {
        return CameraState::default();
    }
    let target = page
        .elements
        .iter()
        .rev()
        .find(|el| matches!(el.kind, ElementKind::Freehand { .. }))
        .or_else(|| page.elements.last());
    let Some(el) = target else {
        if page.is_notebook_mode() {
            let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
            return CameraState {
                x: ((viewport_w - sheet_w) * 0.5).max(16.0),
                y: 28.0,
                zoom: 1.0,
            };
        }
        return CameraState::default();
    };
    let (min_x, min_y, max_x, max_y) = rotated_aabb(el);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    CameraState {
        x: viewport_w * 0.5 - cx,
        y: viewport_h * 0.5 - cy,
        zoom: 1.0,
    }
}

#[allow(dead_code)]
pub fn point_in_polygon(px: f64, py: f64, poly: &[[f64; 2]]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-12) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segments_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| -> f64 {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    (o1 * o2 < 0.0) && (o3 * o4 < 0.0)
}

fn polyline_intersects_polygon(line: &[[f64; 2]], poly: &[[f64; 2]]) -> bool {
    if line.is_empty() || poly.len() < 3 {
        return false;
    }
    if line.iter().any(|p| point_in_polygon(p[0], p[1], poly)) {
        return true;
    }
    for seg in line.windows(2) {
        let s1 = seg[0];
        let s2 = seg[1];
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            if segments_intersect(s1, s2, a, b) {
                return true;
            }
        }
    }
    false
}

fn closed_shape_intersects_polygon(shape: &[[f64; 2]], filled: bool, poly: &[[f64; 2]]) -> bool {
    if shape.is_empty() || poly.len() < 3 {
        return false;
    }
    if shape.iter().any(|p| point_in_polygon(p[0], p[1], poly)) {
        return true;
    }
    for i in 0..shape.len() {
        let s1 = shape[i];
        let s2 = shape[(i + 1) % shape.len()];
        for j in 0..poly.len() {
            let a = poly[j];
            let b = poly[(j + 1) % poly.len()];
            if segments_intersect(s1, s2, a, b) {
                return true;
            }
        }
    }
    if filled && point_in_polygon(poly[0][0], poly[0][1], shape) {
        return true;
    }
    false
}

#[allow(dead_code)]
pub fn elements_in_lasso(page: &WhiteboardPage, poly: &[[f64; 2]]) -> HashSet<String> {
    if poly.len() < 3 {
        return HashSet::new();
    }
    let mut l_min_x = f64::INFINITY;
    let mut l_min_y = f64::INFINITY;
    let mut l_max_x = f64::NEG_INFINITY;
    let mut l_max_y = f64::NEG_INFINITY;
    for p in poly {
        l_min_x = l_min_x.min(p[0]);
        l_min_y = l_min_y.min(p[1]);
        l_max_x = l_max_x.max(p[0]);
        l_max_y = l_max_y.max(p[1]);
    }

    let mut out = HashSet::new();
    for el in &page.elements {
        let (ax1, ay1, ax2, ay2) = rotated_aabb(el);
        if ax2 < l_min_x || ax1 > l_max_x || ay2 < l_min_y || ay1 > l_max_y {
            continue;
        }
        // Strokes (Freehand, Line, Arrow): test actual stroke points & segments ONLY,
        // never the bounding box, so nearby untouched strokes are never accidentally selected.
        if let Some(stroke_pts) = element_world_polyline(el) {
            if polyline_intersects_polygon(&stroke_pts, poly) {
                out.insert(el.id.clone());
            }
            continue;
        }
        let (x1, y1, x2, y2) = el.bounds();
        let (cx, cy) = el.center();
        let rot = |x: f64, y: f64| -> [f64; 2] {
            let (rx, ry) = rotate_point(x, y, cx, cy, el.angle);
            [rx, ry]
        };
        let filled = el.style.fill_color != "transparent";
        let hit = match &el.kind {
            ElementKind::Diamond => {
                let verts = [rot(cx, y1), rot(x2, cy), rot(cx, y2), rot(x1, cy)];
                closed_shape_intersects_polygon(&verts, filled, poly)
            }
            ElementKind::Ellipse => {
                let rx = ((x2 - x1) * 0.5).max(1.0);
                let ry = ((y2 - y1) * 0.5).max(1.0);
                let mut verts = [[0.0_f64; 2]; 16];
                for (i, slot) in verts.iter_mut().enumerate() {
                    let a = (i as f64) * std::f64::consts::TAU / 16.0;
                    *slot = rot(cx + rx * a.cos(), cy + ry * a.sin());
                }
                closed_shape_intersects_polygon(&verts, filled, poly)
            }
            ElementKind::Frame { .. } => {
                let verts = [rot(x1, y1), rot(x2, y1), rot(x2, y2), rot(x1, y2)];
                closed_shape_intersects_polygon(&verts, false, poly)
            }
            _ => {
                let verts = [rot(x1, y1), rot(x2, y1), rot(x2, y2), rot(x1, y2)];
                let is_opaque = filled
                    || !matches!(el.kind, ElementKind::Rectangle);
                closed_shape_intersects_polygon(&verts, is_opaque, poly)
            }
        };
        if hit {
            out.insert(el.id.clone());
        }
    }
    out
}

/// Attempts to recognize a rough freehand stroke as a clean Line, Arrow, Ellipse, Diamond, or Rectangle.
/// Returns `Some((ElementKind, x, y, width, height))` in world coordinates when matched.
pub fn try_recognize_drawn_shape(
    origin_x: f64,
    origin_y: f64,
    points: &[[f64; 2]],
) -> Option<(ElementKind, f64, f64, f64, f64)> {
    if points.len() < 2 {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut path_len = 0.0;
    for (i, p) in points.iter().enumerate() {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
        if i > 0 {
            let dx = p[0] - points[i - 1][0];
            let dy = p[1] - points[i - 1][1];
            path_len += (dx * dx + dy * dy).sqrt();
        }
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    let diag = (w * w + h * h).sqrt();
    if diag < 18.0 || path_len < 18.0 {
        return None;
    }

    let start = points[0];
    let end = points[points.len() - 1];
    let end_dist = ((end[0] - start[0]).powi(2) + (end[1] - start[1]).powi(2)).sqrt();

    // 1. Single-stroke Arrow (checked BEFORE straight Line so hooked/V-head arrows
    //    are not swallowed by the straight-line detector):
    //    straight/gentle shaft from start to farthest tip, followed by a reversing barb/V-wing.
    if points.len() >= 5 {
        let mut tip_idx = 0usize;
        let mut max_d = 0.0_f64;
        for (i, p) in points.iter().enumerate() {
            let d = (p[0] - start[0]).hypot(p[1] - start[1]);
            if d > max_d {
                max_d = d;
                tip_idx = i;
            }
        }
        if tip_idx >= 2 && tip_idx + 1 < points.len() && max_d > diag * 0.62 && max_d >= 20.0 {
            let tip = points[tip_idx];
            let shaft_dx = tip[0] - start[0];
            let shaft_dy = tip[1] - start[1];
            let shaft_ux = shaft_dx / max_d;
            let shaft_uy = shaft_dy / max_d;
            let barb_len: f64 = points[tip_idx..]
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            let shaft_len: f64 = points[..=tip_idx]
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            let mut shaft_dev = 0.0_f64;
            for p in &points[..=tip_idx] {
                shaft_dev = shaft_dev.max(dist_to_segment(
                    p[0], p[1], start[0], start[1], tip[0], tip[1],
                ));
            }
            // Measure how far the barb hooks back along -shaft and flares off-axis
            let mut max_back_proj = 0.0_f64;
            let mut max_perp_flare = 0.0_f64;
            for p in &points[tip_idx + 1..] {
                let bdx = p[0] - tip[0];
                let bdy = p[1] - tip[1];
                let back = -(bdx * shaft_ux + bdy * shaft_uy);
                let perp = (bdx * shaft_uy - bdy * shaft_ux).abs();
                if back > max_back_proj {
                    max_back_proj = back;
                }
                if perp > max_perp_flare {
                    max_perp_flare = perp;
                }
            }
            let min_barb = (max_d * 0.08).clamp(8.0, 22.0);
            let min_flare = (max_d * 0.045).clamp(4.5, 16.0);
            if shaft_len <= max_d * 1.40
                && shaft_dev <= (max_d * 0.17).max(16.0)
                && barb_len >= min_barb
                && barb_len <= max_d * 1.15
                && max_back_proj >= (min_barb * 0.65).max(5.5)
                && max_perp_flare >= min_flare
                && max_back_proj <= max_d * 0.65
            {
                return Some((
                    ElementKind::Arrow {
                        points: vec![[0.0, 0.0], [shaft_dx, shaft_dy]],
                        routing: ArrowRouting::Straight,
                        start_head: Arrowhead::None,
                        end_head: Arrowhead::Arrow,
                        start_binding: None,
                        end_binding: None,
                    },
                    origin_x + start[0],
                    origin_y + start[1],
                    shaft_dx,
                    shaft_dy,
                ));
            }
        }
    }

    // 2. Nearly straight Line
    if end_dist > diag * 0.72 && path_len <= end_dist * 1.38 {
        let mut max_dev = 0.0_f64;
        for p in points {
            max_dev = max_dev.max(dist_to_segment(
                p[0], p[1], start[0], start[1], end[0], end[1],
            ));
        }
        if max_dev <= (diag * 0.16).max(16.0) {
            return Some((
                ElementKind::Line {
                    points: vec![[0.0, 0.0], [end[0] - start[0], end[1] - start[1]]],
                },
                origin_x + start[0],
                origin_y + start[1],
                end[0] - start[0],
                end[1] - start[1],
            ));
        }
    }

    // Closed or nearly closed loop -> Ellipse, Diamond, or Rectangle
    if points.len() < 6 || w < 14.0 || h < 14.0 || end_dist > diag * 0.55 {
        return None;
    }

    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let rx = (w * 0.5).max(1.0);
    let ry = (h * 0.5).max(1.0);

    let mut ellipse_err = 0.0;
    let mut diamond_err = 0.0;
    let mut rect_err = 0.0;
    let n = points.len() as f64;
    for p in points {
        let nx = (p[0] - cx).abs() / rx;
        let ny = (p[1] - cy).abs() / ry;
        ellipse_err += ((nx * nx + ny * ny).sqrt() - 1.0).abs();
        diamond_err += (nx + ny - 1.0).abs();
        rect_err += (nx.max(ny) - 1.0).abs();
    }
    ellipse_err /= n;
    diamond_err /= n;
    rect_err /= n;

    let wx = origin_x + min_x;
    let wy = origin_y + min_y;
    let best = ellipse_err.min(diamond_err).min(rect_err);
    if best > 0.36 {
        return None;
    }
    let kind = if ellipse_err <= diamond_err && ellipse_err <= rect_err {
        ElementKind::Ellipse
    } else if diamond_err < rect_err {
        ElementKind::Diamond
    } else {
        ElementKind::Rectangle
    };
    Some((kind, wx, wy, w, h))
}

/// Splits a `Freehand` stroke smoothly along a swept polyline of eraser positions
/// (`sweep_pts`, in world coordinates) with fast AABB rejection so fast pointer/stylus
/// erasing has zero jitter, zero gaps, and minimal allocations.
#[allow(dead_code)]
pub fn erase_freehand_along_sweep<F>(
    el: &WhiteboardElement,
    sweep_pts: &[(f64, f64)],
    radius: f64,
    next_id: &mut F,
) -> Option<Vec<WhiteboardElement>>
where
    F: FnMut() -> String,
{
    if sweep_pts.is_empty() || is_eraser_protected(el) {
        return None;
    }
    let ElementKind::Freehand { points, pressures } = &el.kind else {
        return None;
    };
    if points.is_empty() {
        return None;
    }

    // Fast AABB reject against the swept eraser path
    let (bx1, by1, bx2, by2) = rotated_aabb(el);
    let mut s_min_x = f64::INFINITY;
    let mut s_min_y = f64::INFINITY;
    let mut s_max_x = f64::NEG_INFINITY;
    let mut s_max_y = f64::NEG_INFINITY;
    for &(sx, sy) in sweep_pts {
        s_min_x = s_min_x.min(sx);
        s_min_y = s_min_y.min(sy);
        s_max_x = s_max_x.max(sx);
        s_max_y = s_max_y.max(sy);
    }
    let pad = radius + el.style.stroke_width * 0.5 + 2.0;
    if bx2 < s_min_x - pad || bx1 > s_max_x + pad || by2 < s_min_y - pad || by1 > s_max_y + pad {
        return None;
    }

    let (el_cx, el_cy) = el.center();
    let local_sweep: Vec<(f64, f64)> = if el.angle.abs() > 1e-4 {
        sweep_pts
            .iter()
            .map(|&(sx, sy)| unrotate_point(sx, sy, el_cx, el_cy, el.angle))
            .collect()
    } else {
        sweep_pts.to_vec()
    };
    let mut ls_min_x = f64::INFINITY;
    let mut ls_min_y = f64::INFINITY;
    let mut ls_max_x = f64::NEG_INFINITY;
    let mut ls_max_y = f64::NEG_INFINITY;
    for &(lx, ly) in &local_sweep {
        ls_min_x = ls_min_x.min(lx);
        ls_min_y = ls_min_y.min(ly);
        ls_max_x = ls_max_x.max(lx);
        ls_max_y = ls_max_y.max(ly);
    }
    let lx1 = ls_min_x - radius;
    let ly1 = ls_min_y - radius;
    let lx2 = ls_max_x + radius;
    let ly2 = ls_max_y + radius;
    let r_sq = radius * radius;

    let hit_point = |wx: f64, wy: f64| -> bool {
        if wx < lx1 || wx > lx2 || wy < ly1 || wy > ly2 {
            return false;
        }
        if local_sweep.len() == 1 {
            let (cx, cy) = local_sweep[0];
            (wx - cx).powi(2) + (wy - cy).powi(2) <= r_sq
        } else {
            for win in local_sweep.windows(2) {
                if dist_to_segment(wx, wy, win[0].0, win[0].1, win[1].0, win[1].1) <= radius {
                    return true;
                }
            }
            false
        }
    };

    let mut erased_any = false;
    let mut runs: Vec<Vec<([f64; 2], f64)>> = Vec::new();
    let mut current: Vec<([f64; 2], f64)> = Vec::new();

    for (i, pt) in points.iter().enumerate() {
        let wx = el.x + pt[0];
        let wy = el.y + pt[1];
        let mut hit = hit_point(wx, wy);
        if !hit && i > 0 {
            let prev = points[i - 1];
            let px = el.x + prev[0];
            let py = el.y + prev[1];
            let seg_min_x = px.min(wx);
            let seg_max_x = px.max(wx);
            let seg_min_y = py.min(wy);
            let seg_max_y = py.max(wy);
            if seg_max_x >= lx1 && seg_min_x <= lx2 && seg_max_y >= ly1 && seg_min_y <= ly2 {
                let mx = (px + wx) * 0.5;
                let my = (py + wy) * 0.5;
                hit = hit_point(mx, my)
                    || local_sweep
                        .iter()
                        .any(|&(cx, cy)| dist_to_segment(cx, cy, px, py, wx, wy) <= radius);
            }
        }
        if hit {
            erased_any = true;
            if current.len() >= 2 {
                runs.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        } else {
            let p = pressures.get(i).copied().unwrap_or(0.5);
            current.push(([wx, wy], p));
        }
    }
    if current.len() >= 2 {
        runs.push(current);
    }

    if !erased_any {
        return None;
    }

    let mut pieces = Vec::with_capacity(runs.len());
    for (idx, run) in runs.into_iter().enumerate() {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (pt, _) in &run {
            min_x = min_x.min(pt[0]);
            min_y = min_y.min(pt[1]);
            max_x = max_x.max(pt[0]);
            max_y = max_y.max(pt[1]);
        }
        let rel_pts: Vec<[f64; 2]> = run.iter().map(|(p, _)| [p[0] - min_x, p[1] - min_y]).collect();
        let rel_press: Vec<f64> = run.iter().map(|(_, pr)| *pr).collect();
        let mut piece = el.clone();
        if idx > 0 {
            piece.id = next_id();
        }
        piece.updated_at = el.updated_at.wrapping_add(1);
        piece.x = min_x;
        piece.y = min_y;
        piece.width = (max_x - min_x).max(2.0);
        piece.height = (max_y - min_y).max(2.0);
        piece.kind = ElementKind::Freehand {
            points: rel_pts,
            pressures: rel_press,
        };
        pieces.push(piece);
    }
    Some(pieces)
}

#[allow(dead_code)]
pub fn erase_freehand_points<F>(
    el: &WhiteboardElement,
    cx: f64,
    cy: f64,
    radius: f64,
    next_id: &mut F,
) -> Option<Vec<WhiteboardElement>>
where
    F: FnMut() -> String,
{
    erase_freehand_along_sweep(el, &[(cx, cy)], radius, next_id)
}

/// Strictly limits scribble-to-erase targets to drawn vector/freehand elements
/// (never erasing Image, PdfDocument, FileCard, Text, StickyNote, or Frame).
pub fn is_scribble_erasable_element(el: &WhiteboardElement) -> bool {
    matches!(
        el.kind,
        ElementKind::Freehand { .. }
            | ElementKind::Rectangle
            | ElementKind::Diamond
            | ElementKind::Ellipse
            | ElementKind::Line { .. }
            | ElementKind::Arrow { .. }
    )
}

/// Detects a deliberate OneNote-style back-and-forth scratch/scribble gesture
/// across any handwriting style (cursive or print) without false positives.
/// Requires compact high-density ink, >= 3 back-and-forth passes along a dominant
/// oscillation axis that repeatedly overlap the same band, and self-crossings
/// between non-adjacent passes.
pub fn is_scribble_erase_gesture(points: &[[f64; 2]]) -> bool {
    if points.len() < 8 {
        return false;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut path_len = 0.0;
    let mut s_xx = 0.0;
    let mut s_xy = 0.0;
    let mut s_yy = 0.0;
    let mut prev_sx = 0i8;
    let mut prev_sy = 0i8;
    let mut axis_reversals = 0usize;
    for i in 0..points.len() {
        let p = points[i];
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
        if i > 0 {
            let prev = points[i - 1];
            let dx = p[0] - prev[0];
            let dy = p[1] - prev[1];
            let seg = dx.hypot(dy);
            path_len += seg;
            if seg > 1e-3 {
                s_xx += dx * dx / seg;
                s_xy += dx * dy / seg;
                s_yy += dy * dy / seg;
            }
            if dx.abs() > 2.0 {
                let sx = if dx > 0.0 { 1 } else { -1 };
                if prev_sx != 0 && sx != prev_sx {
                    axis_reversals += 1;
                }
                prev_sx = sx;
            }
            if dy.abs() > 2.0 {
                let sy = if dy > 0.0 { 1 } else { -1 };
                if prev_sy != 0 && sy != prev_sy {
                    axis_reversals += 1;
                }
                prev_sy = sy;
            }
        }
    }
    let bw = (max_x - min_x).max(0.0);
    let bh = (max_y - min_y).max(0.0);
    let diag = bw.hypot(bh);
    // Reject tiny cramped letters (e, a, o, s, 8, m, w) and short strokes
    if axis_reversals < 2 || path_len < 75.0 || bw.max(bh) < 22.0 || diag < 24.0 {
        return false;
    }
    // Deliberate scratch-outs pack significantly more ink per bounding diagonal than normal writing
    let density = path_len / diag;
    if density < 2.2 {
        return false;
    }

    // Dominant oscillation axis via 2x2 structure tensor of length-weighted segments
    let theta = 0.5 * (2.0 * s_xy).atan2(s_xx - s_yy);
    let (ux, uy) = (theta.cos(), theta.sin());
    let (vx, vy) = (-uy, ux);

    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    let mut v_min = f64::INFINITY;
    let mut v_max = f64::NEG_INFINITY;
    for p in points {
        let u = p[0] * ux + p[1] * uy;
        let v = p[0] * vx + p[1] * vy;
        u_min = u_min.min(u);
        u_max = u_max.max(u);
        v_min = v_min.min(v);
        v_max = v_max.max(v);
    }
    let u_span = (u_max - u_min).max(1.0);
    let v_span = (v_max - v_min).max(1.0);

    // Count back-and-forth oscillation passes along the dominant axis with hysteresis
    let first = points[0];
    let min_swing = (u_span * 0.18).max(9.0);
    let mut passes: Vec<(f64, f64, f64)> = Vec::new();
    let mut dir_sign: i8 = 0;
    let mut extreme_u = first[0] * ux + first[1] * uy;
    let mut pass_start_u = extreme_u;
    let mut pass_v_sum = first[0] * vx + first[1] * vy;
    let mut pass_v_cnt = 1usize;
    for p in points.iter().skip(1) {
        let u = p[0] * ux + p[1] * uy;
        let v = p[0] * vx + p[1] * vy;
        pass_v_sum += v;
        pass_v_cnt += 1;
        match dir_sign {
            0 => {
                if u - extreme_u >= min_swing {
                    dir_sign = 1;
                    extreme_u = u;
                } else if extreme_u - u >= min_swing {
                    dir_sign = -1;
                    extreme_u = u;
                }
            }
            1 => {
                if u > extreme_u {
                    extreme_u = u;
                } else if extreme_u - u >= min_swing {
                    passes.push((
                        pass_start_u.min(extreme_u),
                        pass_start_u.max(extreme_u),
                        pass_v_sum / (pass_v_cnt as f64),
                    ));
                    pass_start_u = extreme_u;
                    extreme_u = u;
                    pass_v_sum = v;
                    pass_v_cnt = 1;
                    dir_sign = -1;
                }
            }
            _ => {
                if u < extreme_u {
                    extreme_u = u;
                } else if u - extreme_u >= min_swing {
                    passes.push((
                        pass_start_u.min(extreme_u),
                        pass_start_u.max(extreme_u),
                        pass_v_sum / (pass_v_cnt as f64),
                    ));
                    pass_start_u = extreme_u;
                    extreme_u = u;
                    pass_v_sum = v;
                    pass_v_cnt = 1;
                    dir_sign = 1;
                }
            }
        }
    }
    if dir_sign != 0 && (extreme_u - pass_start_u).abs() >= min_swing {
        passes.push((
            pass_start_u.min(extreme_u),
            pass_start_u.max(extreme_u),
            pass_v_sum / (pass_v_cnt as f64),
        ));
    }

    // Resample to clean chords to measure sharp hairpin reversals, signed winding,
    // and self-crossings / retraces.
    let step = (diag * 0.055).clamp(3.5, 11.0);
    let mut chords: Vec<[f64; 2]> = Vec::with_capacity(64);
    chords.push(first);
    let mut anchor = first;
    for &p in points.iter().skip(1) {
        if (p[0] - anchor[0]).hypot(p[1] - anchor[1]) >= step {
            chords.push(p);
            anchor = p;
        }
    }
    if let Some(&last) = points.last() {
        if (last[0] - anchor[0]).hypot(last[1] - anchor[1]) > 2.0 {
            chords.push(last);
        }
    }
    if chords.len() < 4 {
        return false;
    }

    // Measure turning sharpness & net signed winding:
    // - Circles, ovals, spirals, and smooth cursive loops turn continuously in one
    //   handedness with very few acute (>100 deg) hairpin reversals.
    // - Deliberate back-and-forth scribbles have >= 2 sharp hairpin reversals and
    //   alternating left/right turns (low net winding ratio).
    let mut net_winding = 0.0_f64;
    let mut total_abs_turn = 0.0_f64;
    let mut sharp_reversals = 0usize;
    let mut last_sharp_idx: isize = -3;
    for i in 1..chords.len() - 1 {
        let ax = chords[i][0] - chords[i - 1][0];
        let ay = chords[i][1] - chords[i - 1][1];
        let bx = chords[i + 1][0] - chords[i][0];
        let by = chords[i + 1][1] - chords[i][1];
        let la = ax.hypot(ay);
        let lb = bx.hypot(by);
        if la < 1e-3 || lb < 1e-3 {
            continue;
        }
        let dot = (ax * bx + ay * by) / (la * lb);
        let cross = (ax * by - ay * bx) / (la * lb);
        let turn = cross.atan2(dot);
        net_winding += turn;
        total_abs_turn += turn.abs();

        // Check both 1-chord sharp corner and 2-chord rounded hairpin (for fast stylus turns)
        let mut is_sharp = dot < -0.22; // > ~103 deg turn
        if !is_sharp && i >= 2 && i + 2 < chords.len() {
            let ax2 = chords[i][0] - chords[i - 2][0];
            let ay2 = chords[i][1] - chords[i - 2][1];
            let bx2 = chords[i + 2][0] - chords[i][0];
            let by2 = chords[i + 2][1] - chords[i][1];
            let la2 = ax2.hypot(ay2);
            let lb2 = bx2.hypot(by2);
            if la2 > 1e-3 && lb2 > 1e-3 {
                let dot2 = (ax2 * bx2 + ay2 * by2) / (la2 * lb2);
                if dot2 < -0.35 {
                    is_sharp = true;
                }
            }
        }
        if is_sharp && (i as isize - last_sharp_idx) >= 2 {
            sharp_reversals += 1;
            last_sharp_idx = i as isize;
        }
    }

    // Hard rejection of circles, ovals, spirals, and smooth cursive letters/loops
    if sharp_reversals < 2 {
        return false;
    }
    let winding_ratio = net_winding.abs() / total_abs_turn.max(1e-3);
    if net_winding.abs() > 4.0 && winding_ratio > 0.55 && sharp_reversals < 4 {
        return false;
    }

    // Measure consecutive-pass overlap along the oscillation axis and perpendicular progression
    let avg_swing = if passes.is_empty() {
        0.0
    } else {
        passes.iter().map(|&(a, b, _)| b - a).sum::<f64>() / (passes.len() as f64)
    };
    let mut overlap_sum = 0.0;
    let mut overlap_pairs = 0usize;
    let mut v_step_sum = 0.0;
    for w in passes.windows(2) {
        let (a0, a1, av) = w[0];
        let (b0, b1, bv) = w[1];
        let inter = (a1.min(b1) - a0.max(b0)).max(0.0);
        let denom = (a1 - a0).min(b1 - b0).max(1.0);
        overlap_sum += inter / denom;
        overlap_pairs += 1;
        v_step_sum += (bv - av).abs();
    }
    let avg_overlap = if overlap_pairs > 0 {
        overlap_sum / (overlap_pairs as f64)
    } else {
        0.0
    };

    // Hard cursive-word rejection: cursive words march monotonically along the baseline `v`
    // with low back-and-forth hairpin count.
    let v_drift = if passes.len() >= 2 {
        (passes[passes.len() - 1].2 - passes[0].2).abs()
    } else {
        0.0
    };
    let v_monotonicity = v_drift / v_step_sum.max(1e-3);
    if v_monotonicity > 0.68 && v_span > u_span * 0.90 && sharp_reversals < 4 {
        return false;
    }
    if v_span > u_span * 1.25 && v_monotonicity > 0.55 && sharp_reversals < 5 {
        return false;
    }

    // Cap chord count so O(n^2) intersection check stays instant even on huge strokes
    let max_chords = chords.len().min(72);
    let strict_cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| -> bool {
        let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| -> f64 {
            (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
        };
        let o1 = orient(a, b, c);
        let o2 = orient(a, b, d);
        let o3 = orient(c, d, a);
        let o4 = orient(c, d, b);
        o1 * o2 < 0.0 && o3 * o4 < 0.0
    };
    let close_band = (v_span * 0.25).clamp(4.5, 13.0);
    let mut self_crossings = 0usize;
    let mut close_retraces = 0usize;
    for i in 0..max_chords.saturating_sub(1) {
        let a = chords[i];
        let b = chords[i + 1];
        for j in (i + 2)..max_chords.saturating_sub(1) {
            let c = chords[j];
            let d = chords[j + 1];
            if strict_cross(a, b, c, d) {
                self_crossings += 1;
            } else if dist_to_segment(c[0], c[1], a[0], a[1], b[0], b[1]) <= close_band {
                close_retraces += 1;
            }
        }
    }

    // 1. Classic back-and-forth scratch-out (horizontal, diagonal, or vertical)
    let standard_scratch = sharp_reversals >= 3
        && passes.len() >= 3
        && avg_overlap >= 0.36
        && density >= 2.15
        && (self_crossings >= 1 || close_retraces >= 2 || passes.len() >= 4);

    // 2. Quick tight 3-pass Z / back-and-forth scratch-out over a word or stroke
    let tight_three_pass = sharp_reversals >= 2
        && passes.len() >= 3
        && avg_swing >= u_span * 0.45
        && avg_overlap >= 0.54
        && v_span <= u_span * 0.72
        && density >= 2.30
        && (self_crossings >= 1 || close_retraces >= 2 || density >= 2.65);

    // 3. Wide zigzag scratch-out across a word or line (many sharp reversals + dense ink)
    let zigzag_scratch = sharp_reversals >= 4
        && density >= 2.55
        && (self_crossings >= 1 || close_retraces >= 3);

    // 4. Dense chaotic/overlapping scribble patch
    let dense_patch = sharp_reversals >= 3
        && v_monotonicity <= 0.58
        && density >= 2.50
        && (self_crossings >= 2 || close_retraces >= 3);

    standard_scratch || tight_three_pass || zigzag_scratch || dense_patch
}

fn segments_intersect_2d(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    dx: f64,
    dy: f64,
) -> bool {
    let orient = |px: f64, py: f64, qx: f64, qy: f64, rx: f64, ry: f64| -> f64 {
        (qx - px) * (ry - py) - (qy - py) * (rx - px)
    };
    let o1 = orient(ax, ay, bx, by, cx, cy);
    let o2 = orient(ax, ay, bx, by, dx, dy);
    let o3 = orient(cx, cy, dx, dy, ax, ay);
    let o4 = orient(cx, cy, dx, dy, bx, by);
    (o1 * o2 < 0.0 && o3 * o4 < 0.0)
        || dist_to_segment(cx, cy, ax, ay, bx, by) <= 4.0
        || dist_to_segment(dx, dy, ax, ay, bx, by) <= 4.0
        || dist_to_segment(ax, ay, cx, cy, dx, dy) <= 4.0
        || dist_to_segment(bx, by, cx, cy, dx, dy) <= 4.0
}

fn polyline_intersects_element(
    scribble_pts: &[(f64, f64)],
    scribble_stroke_w: f64,
    el: &WhiteboardElement,
) -> bool {
    let (cx, cy) = el.center();
    let local: Vec<(f64, f64)> = if el.angle.abs() > 1e-4 {
        scribble_pts
            .iter()
            .map(|&(wx, wy)| unrotate_point(wx, wy, cx, cy, el.angle))
            .collect()
    } else {
        scribble_pts.to_vec()
    };
    let tol = ((el.style.stroke_width + scribble_stroke_w) * 0.5 + 3.5).max(5.5);
    let seg_hits_poly = |poly: &[(f64, f64)]| -> bool {
        if poly.len() < 2 {
            return poly.first().is_some_and(|&(px, py)| {
                local
                    .windows(2)
                    .any(|w| dist_to_segment(px, py, w[0].0, w[0].1, w[1].0, w[1].1) <= tol)
            });
        }
        for s in local.windows(2) {
            for t in poly.windows(2) {
                if segments_intersect_2d(
                    s[0].0, s[0].1, s[1].0, s[1].1, t[0].0, t[0].1, t[1].0, t[1].1,
                ) || dist_to_segment(s[0].0, s[0].1, t[0].0, t[0].1, t[1].0, t[1].1) <= tol
                    || dist_to_segment(t[0].0, t[0].1, s[0].0, s[0].1, s[1].0, s[1].1) <= tol
                    || dist_to_segment(t[1].0, t[1].1, s[0].0, s[0].1, s[1].0, s[1].1) <= tol
                {
                    return true;
                }
            }
        }
        false
    };
    match &el.kind {
        ElementKind::Freehand { points, .. }
        | ElementKind::Line { points }
        | ElementKind::Arrow { points, .. } => {
            let poly: Vec<(f64, f64)> = points.iter().map(|p| (el.x + p[0], el.y + p[1])).collect();
            seg_hits_poly(&poly)
        }
        ElementKind::Rectangle => {
            let (x1, y1, x2, y2) = el.bounds();
            if el.style.fill_color != "transparent"
                && local
                    .iter()
                    .any(|&(lx, ly)| lx >= x1 && lx <= x2 && ly >= y1 && ly <= y2)
            {
                return true;
            }
            let edges = [(x1, y1), (x2, y1), (x2, y2), (x1, y2), (x1, y1)];
            seg_hits_poly(&edges)
        }
        ElementKind::Diamond => {
            let (x1, y1, x2, y2) = el.bounds();
            let mx = (x1 + x2) * 0.5;
            let my = (y1 + y2) * 0.5;
            if el.style.fill_color != "transparent" {
                let rx = ((x2 - x1) * 0.5).max(1.0);
                let ry = ((y2 - y1) * 0.5).max(1.0);
                if local
                    .iter()
                    .any(|&(lx, ly)| (lx - mx).abs() / rx + (ly - my).abs() / ry <= 1.0)
                {
                    return true;
                }
            }
            let edges = [(mx, y1), (x2, my), (mx, y2), (x1, my), (mx, y1)];
            seg_hits_poly(&edges)
        }
        ElementKind::Ellipse => {
            let (x1, y1, x2, y2) = el.bounds();
            let mx = (x1 + x2) * 0.5;
            let my = (y1 + y2) * 0.5;
            let rx = ((x2 - x1) * 0.5).max(1.0);
            let ry = ((y2 - y1) * 0.5).max(1.0);
            if el.style.fill_color != "transparent"
                && local.iter().any(|&(lx, ly)| {
                    let nx = (lx - mx) / rx;
                    let ny = (ly - my) / ry;
                    nx * nx + ny * ny <= 1.0
                })
            {
                return true;
            }
            let mut ring = Vec::with_capacity(25);
            for i in 0..=24 {
                let a = (i as f64) * std::f64::consts::TAU / 24.0;
                ring.push((mx + rx * a.cos(), my + ry * a.sin()));
            }
            seg_hits_poly(&ring)
        }
        _ => false,
    }
}

/// Finds all unlocked drawn elements on `page` directly intersected by the scribble stroke.
pub fn find_scribble_erase_targets(
    page: &WhiteboardPage,
    scribble: &WhiteboardElement,
) -> HashSet<String> {
    let mut targets = HashSet::new();
    let ElementKind::Freehand { points, .. } = &scribble.kind else {
        return targets;
    };
    if points.len() < 2 {
        return targets;
    }
    let pad = (scribble.style.stroke_width * 0.5 + 5.0).max(7.0);
    let (sx1, sy1, sx2, sy2) = rotated_aabb(scribble);
    let ex1 = sx1 - pad;
    let ey1 = sy1 - pad;
    let ex2 = sx2 + pad;
    let ey2 = sy2 + pad;

    let world_pts: Vec<(f64, f64)> = points
        .iter()
        .map(|p| (scribble.x + p[0], scribble.y + p[1]))
        .collect();

    for el in &page.elements {
        if el.id == scribble.id || el.locked || !is_scribble_erasable_element(el) {
            continue;
        }
        let (tx1, ty1, tx2, ty2) = rotated_aabb(el);
        if tx2 < ex1 || tx1 > ex2 || ty2 < ey1 || ty1 > ey2 {
            continue;
        }
        if polyline_intersects_element(&world_pts, scribble.style.stroke_width, el) {
            targets.insert(el.id.clone());
        }
    }
    targets
}
