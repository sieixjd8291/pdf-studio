use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pt2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScanQuad {
    pub tl: Pt2,
    pub tr: Pt2,
    pub br: Pt2,
    pub bl: Pt2,
}

pub const FULL_IMAGE_QUAD: ScanQuad = ScanQuad {
    tl: Pt2 { x: 0.0, y: 0.0 },
    tr: Pt2 { x: 1.0, y: 0.0 },
    br: Pt2 { x: 1.0, y: 1.0 },
    bl: Pt2 { x: 0.0, y: 1.0 },
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScanHexagon {
    pub tl: Pt2,
    pub tc: Pt2,
    pub tr: Pt2,
    pub br: Pt2,
    pub bc: Pt2,
    pub bl: Pt2,
}

fn quad_area_norm(p: &[Pt2; 4]) -> f32 {
    let mut a = 0.0f32;
    for i in 0..4 {
        let j = (i + 1) % 4;
        a += p[i].x * p[j].y - p[j].x * p[i].y;
    }
    a.abs() * 0.5
}

fn quad_interior_angles_in_range(p: &[Pt2; 4], min_deg: f32, max_deg: f32) -> bool {
    for i in 0..4 {
        let prev = p[(i + 3) % 4];
        let curr = p[i];
        let next = p[(i + 1) % 4];
        let v1x = prev.x - curr.x;
        let v1y = prev.y - curr.y;
        let v2x = next.x - curr.x;
        let v2y = next.y - curr.y;
        let len1 = v1x.hypot(v1y);
        let len2 = v2x.hypot(v2y);
        if len1 < 1e-4 || len2 < 1e-4 {
            return false;
        }
        let cos_t = ((v1x * v2x + v1y * v2y) / (len1 * len2)).clamp(-1.0, 1.0);
        let deg = cos_t.acos().to_degrees();
        if !deg.is_finite() || deg < min_deg || deg > max_deg {
            return false;
        }
    }
    true
}

/// Validates a normalized quadrilateral for interactive cropping and de-warping.
pub fn is_sane_quad(quad: &ScanQuad) -> bool {
    let p = [quad.tl, quad.tr, quad.br, quad.bl];
    if !p.iter().all(|pt| {
        pt.x.is_finite()
            && pt.y.is_finite()
            && (-0.02..=1.02).contains(&pt.x)
            && (-0.02..=1.02).contains(&pt.y)
    }) {
        return false;
    }
    let mut sign = 0i32;
    for i in 0..4 {
        let a = p[i];
        let b = p[(i + 1) % 4];
        let c = p[(i + 2) % 4];
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        let s = if cross > 1e-5 {
            1
        } else if cross < -1e-5 {
            -1
        } else {
            0
        };
        if s == 0 {
            return false;
        }
        if sign == 0 {
            sign = s;
        } else if s != sign {
            return false;
        }
    }
    let sides = [
        (p[1].x - p[0].x).hypot(p[1].y - p[0].y),
        (p[2].x - p[1].x).hypot(p[2].y - p[1].y),
        (p[3].x - p[2].x).hypot(p[3].y - p[2].y),
        (p[0].x - p[3].x).hypot(p[0].y - p[3].y),
    ];
    let min_side = sides.into_iter().fold(f32::INFINITY, f32::min);
    if min_side < 0.12 || quad_area_norm(&p) < 0.035 {
        return false;
    }
    quad_interior_angles_in_range(&p, 25.0, 155.0)
}

/// Strict geometric sanity check for automatic document edge detection (normalized space).
pub fn is_sane_auto_quad(quad: &ScanQuad) -> bool {
    is_sane_auto_quad_impl(quad, 1.0, 1.0, 35.0, 145.0)
}

/// Strict geometric sanity check for automatic document edge detection in pixel aspect space,
/// avoiding false rejections on tall portrait (9:16) or wide landscape (16:9) phone photos.
pub fn is_sane_auto_quad_for_dims(quad: &ScanQuad, w: usize, h: usize) -> bool {
    let wf = (w.max(1)) as f32;
    let hf = (h.max(1)) as f32;
    is_sane_auto_quad_impl(quad, wf, hf, 42.0, 138.0)
}

fn is_sane_auto_quad_impl(
    quad: &ScanQuad,
    sx: f32,
    sy: f32,
    min_deg: f32,
    max_deg: f32,
) -> bool {
    if !is_sane_quad(quad) {
        return false;
    }
    let p = [quad.tl, quad.tr, quad.br, quad.bl];
    if !p
        .iter()
        .all(|pt| (0.0..=1.0).contains(&pt.x) && (0.0..=1.0).contains(&pt.y))
    {
        return false;
    }
    if quad.tl.x >= quad.br.x || quad.tl.y >= quad.br.y || quad.tr.x <= quad.bl.x {
        return false;
    }
    let area = quad_area_norm(&p);
    if !(0.09..=0.988).contains(&area) {
        return false;
    }
    let sp = [
        Pt2 { x: p[0].x * sx, y: p[0].y * sy },
        Pt2 { x: p[1].x * sx, y: p[1].y * sy },
        Pt2 { x: p[2].x * sx, y: p[2].y * sy },
        Pt2 { x: p[3].x * sx, y: p[3].y * sy },
    ];
    let top = (sp[1].x - sp[0].x).hypot(sp[1].y - sp[0].y);
    let right = (sp[2].x - sp[1].x).hypot(sp[2].y - sp[1].y);
    let bottom = (sp[3].x - sp[2].x).hypot(sp[3].y - sp[2].y);
    let left = (sp[0].x - sp[3].x).hypot(sp[0].y - sp[3].y);
    let min_norm_side = (p[1].x - p[0].x)
        .hypot(p[1].y - p[0].y)
        .min((p[2].x - p[1].x).hypot(p[2].y - p[1].y))
        .min((p[3].x - p[2].x).hypot(p[3].y - p[2].y))
        .min((p[0].x - p[3].x).hypot(p[0].y - p[3].y));
    if min_norm_side < 0.16 {
        return false;
    }
    let horiz_ratio = top.max(bottom) / top.min(bottom).max(1e-4);
    let vert_ratio = left.max(right) / left.min(right).max(1e-4);
    if horiz_ratio > 2.25 || vert_ratio > 2.25 {
        return false;
    }
    let aspect = ((top + bottom) * 0.5) / ((left + right) * 0.5).max(1e-4);
    if !(0.22..=4.5).contains(&aspect) {
        return false;
    }
    quad_interior_angles_in_range(&sp, min_deg, max_deg)
}

#[inline]
fn sample_bilinear_rgba(src: &[u8], w: usize, h: usize, fx: f32, fy: f32) -> [u8; 4] {
    let x = fx.clamp(0.0, (w.saturating_sub(1)) as f32);
    let y = fy.clamp(0.0, (h.saturating_sub(1)) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = x - (x0 as f32);
    let ty = y - (y0 as f32);

    let p00 = (y0 * w + x0) * 4;
    let p10 = (y0 * w + x1) * 4;
    let p01 = (y1 * w + x0) * 4;
    let p11 = (y1 * w + x1) * 4;

    let mut out = [255u8; 4];
    for c in 0..3 {
        let top = (src[p00 + c] as f32) * (1.0 - tx) + (src[p10 + c] as f32) * tx;
        let bot = (src[p01 + c] as f32) * (1.0 - tx) + (src[p11 + c] as f32) * tx;
        let val = top * (1.0 - ty) + bot * ty;
        out[c] = val.round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Computes exact 3x3 projective homography mapping unit square `(u, v) in [0, 1]^2`
/// onto quadrilateral `(p0=tl, p1=tr, p2=br, p3=bl)`.
fn compute_unit_to_quad_homography(p0: Pt2, p1: Pt2, p2: Pt2, p3: Pt2) -> Option<[f32; 9]> {
    let sx = p0.x - p1.x + p2.x - p3.x;
    let sy = p0.y - p1.y + p2.y - p3.y;
    if sx.abs() < 1e-4 && sy.abs() < 1e-4 {
        return Some([
            p1.x - p0.x,
            p2.x - p1.x,
            p0.x,
            p1.y - p0.y,
            p2.y - p1.y,
            p0.y,
            0.0,
            0.0,
            1.0,
        ]);
    }
    let dx1 = p1.x - p2.x;
    let dx2 = p3.x - p2.x;
    let dy1 = p1.y - p2.y;
    let dy2 = p3.y - p2.y;
    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-6 {
        return None;
    }
    let g = (sx * dy2 - sy * dx2) / det;
    let h = (dx1 * sy - dy1 * sx) / det;
    if !g.is_finite()
        || !h.is_finite()
        || (1.0 + g) <= 0.05
        || (1.0 + h) <= 0.05
        || (1.0 + g + h) <= 0.05
    {
        return None;
    }
    Some([
        p1.x - p0.x + g * p1.x,
        p3.x - p0.x + h * p3.x,
        p0.x,
        p1.y - p0.y + g * p1.y,
        p3.y - p0.y + h * p3.y,
        p0.y,
        g,
        h,
        1.0,
    ])
}

/// Projective homography / Coons perspective de-warp of an RGBA buffer for both 4-point quads
/// and 6-point curved book-gutter hexagons.
pub fn warp_quad_rgba(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    quad: &ScanQuad,
    hex: Option<&ScanHexagon>,
) -> (Vec<u8>, usize, usize) {
    let max_x = (src_w.saturating_sub(1)) as f32;
    let max_y = (src_h.saturating_sub(1)) as f32;
    let px = |p: Pt2| Pt2 {
        x: p.x.clamp(0.0, 1.0) * max_x,
        y: p.y.clamp(0.0, 1.0) * max_y,
    };
    let p0 = px(quad.tl);
    let p1 = px(quad.tr);
    let p2 = px(quad.br);
    let p3 = px(quad.bl);

    let dist = |a: Pt2, b: Pt2| (a.x - b.x).hypot(a.y - b.y);
    let w_top = dist(p0, p1);
    let w_bot = dist(p3, p2);
    let h_left = dist(p0, p3);
    let h_right = dist(p1, p2);
    let max_w = w_top.max(w_bot);
    let max_h = h_left.max(h_right);
    let geo_w = (w_top * w_bot).sqrt();
    let geo_h = (h_left * h_right).sqrt();
    let (est_w, est_h) = if geo_w > 4.0 && geo_h > 4.0 && max_w > 4.0 && max_h > 4.0 {
        let aspect = (geo_w / geo_h).clamp(0.2, 5.0);
        if max_w / max_h >= aspect {
            (max_w, (max_w / aspect).clamp(max_h * 0.85, max_h * 1.12))
        } else {
            ((max_h * aspect).clamp(max_w * 0.85, max_w * 1.12), max_h)
        }
    } else {
        (max_w, max_h)
    };
    let out_w = ((est_w + 1.0).round() as usize).max(8);
    let out_h = ((est_h + 1.0).round() as usize).max(8);

    let mut out = vec![255u8; out_w * out_h * 4];

    if let Some(hx) = hex {
        let s_tl = px(hx.tl);
        let s_tc = px(hx.tc);
        let s_tr = px(hx.tr);
        let s_br = px(hx.br);
        let s_bc = px(hx.bc);
        let s_bl = px(hx.bl);

        let top_split = dist(s_tl, s_tc) / (dist(s_tl, s_tc) + dist(s_tc, s_tr)).max(1e-6);
        let bot_split = dist(s_bl, s_bc) / (dist(s_bl, s_bc) + dist(s_bc, s_br)).max(1e-6);

        let edge_pt = |a: Pt2, m: Pt2, b: Pt2, split: f32, u: f32| -> Pt2 {
            if u <= split {
                let t = (u / split.max(1e-6)).clamp(0.0, 1.0);
                Pt2 {
                    x: a.x + (m.x - a.x) * t,
                    y: a.y + (m.y - a.y) * t,
                }
            } else {
                let t = ((u - split) / (1.0 - split).max(1e-6)).clamp(0.0, 1.0);
                Pt2 {
                    x: m.x + (b.x - m.x) * t,
                    y: m.y + (b.y - m.y) * t,
                }
            }
        };

        for y in 0..out_h {
            let v = (y as f32) / ((out_h - 1).max(1) as f32);
            for x in 0..out_w {
                let u = (x as f32) / ((out_w - 1).max(1) as f32);
                let top = edge_pt(s_tl, s_tc, s_tr, top_split, u);
                let bot = edge_pt(s_bl, s_bc, s_br, bot_split, u);
                let sx = top.x * (1.0 - v) + bot.x * v;
                let sy = top.y * (1.0 - v) + bot.y * v;
                let rgba = sample_bilinear_rgba(src, src_w, src_h, sx, sy);
                let idx = (y * out_w + x) * 4;
                out[idx..idx + 4].copy_from_slice(&rgba);
            }
        }
        return (out, out_w, out_h);
    }

    if let Some(hm) = compute_unit_to_quad_homography(p0, p1, p2, p3) {
        for y in 0..out_h {
            let v = (y as f32) / ((out_h - 1).max(1) as f32);
            for x in 0..out_w {
                let u = (x as f32) / ((out_w - 1).max(1) as f32);
                let den = (hm[6] * u + hm[7] * v + hm[8]).max(1e-6);
                let sx = (hm[0] * u + hm[1] * v + hm[2]) / den;
                let sy = (hm[3] * u + hm[4] * v + hm[5]) / den;
                let rgba = sample_bilinear_rgba(src, src_w, src_h, sx, sy);
                let idx = (y * out_w + x) * 4;
                out[idx..idx + 4].copy_from_slice(&rgba);
            }
        }
        return (out, out_w, out_h);
    }

    for y in 0..out_h {
        let v = (y as f32) / ((out_h - 1).max(1) as f32);
        for x in 0..out_w {
            let u = (x as f32) / ((out_w - 1).max(1) as f32);
            let sx = (1.0 - u) * (1.0 - v) * p0.x
                + u * (1.0 - v) * p1.x
                + u * v * p2.x
                + (1.0 - u) * v * p3.x;
            let sy = (1.0 - u) * (1.0 - v) * p0.y
                + u * (1.0 - v) * p1.y
                + u * v * p2.y
                + (1.0 - u) * v * p3.y;
            let rgba = sample_bilinear_rgba(src, src_w, src_h, sx, sy);
            let idx = (y * out_w + x) * 4;
            out[idx..idx + 4].copy_from_slice(&rgba);
        }
    }
    (out, out_w, out_h)
}
