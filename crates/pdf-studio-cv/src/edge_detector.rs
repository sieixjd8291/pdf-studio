use crate::filters::box_blur_channel;
use crate::warp::{is_sane_auto_quad_for_dims, Pt2, ScanQuad, FULL_IMAGE_QUAD};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const MAX_DETECT_DIM: usize = 768;

#[derive(Debug, Clone, Copy)]
struct Line2D {
    a: f32,
    b: f32,
    c: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedDocumentSpread {
    pub full_quad: ScanQuad,
    pub is_two_page: bool,
    pub side_a_quad: Option<ScanQuad>,
    pub side_b_quad: Option<ScanQuad>,
    #[serde(default)]
    pub single_quad: Option<ScanQuad>,
    #[serde(default)]
    pub confident: bool,
}

struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    fn new() -> Self {
        Self { state: 0x9e37_79b9 }
    }
    fn next_f32(&mut self) -> f32 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = (self.state ^ (self.state >> 15)).wrapping_mul(1 | self.state);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f32) / 4_294_967_296.0
    }
}

#[inline]
fn color_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    let dy = 0.299 * dr + 0.587 * dg + 0.114 * db;
    (0.55 * (dr * dr + dg * dg + db * db) / 3.0 + 0.45 * dy * dy).sqrt()
}

#[inline]
fn scaled_chroma_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let ya = (0.299 * a[0] + 0.587 * a[1] + 0.114 * a[2]).max(24.0);
    let yb = (0.299 * b[0] + 0.587 * b[1] + 0.114 * b[2]).max(24.0);
    let scale = (yb / ya).clamp(0.45, 2.2);
    let cr = a[0] * scale - b[0];
    let cg = a[1] * scale - b[1];
    let cb = a[2] * scale - b[2];
    ((cr * cr + cg * cg + cb * cb) / 3.0).sqrt()
}

#[inline]
fn chroma_paper_dist(rgb: [f32; 3], norm_luma: f32, paper_rgb: [f32; 3]) -> f32 {
    let py = (0.299 * paper_rgb[0] + 0.587 * paper_rgb[1] + 0.114 * paper_rgb[2]).max(24.0);
    let y = (0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]).max(24.0);
    let chroma = scaled_chroma_dist(rgb, paper_rgb);
    let dy = (norm_luma - py).abs();
    let raw = color_dist(rgb, paper_rgb);
    let dy_w = if y >= py * 0.34 && chroma < 14.0 {
        0.30
    } else {
        0.42
    };
    raw.min(dy_w * dy + 0.85 * chroma)
}

pub fn polygon_area(pts: &[Pt2]) -> f32 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0f32;
    for i in 0..n {
        let j = (i + 1) % n;
        a += pts[i].x * pts[j].y - pts[j].x * pts[i].y;
    }
    a.abs() * 0.5
}

pub fn convex_hull(pts: &[Pt2]) -> Vec<Pt2> {
    if pts.len() <= 3 {
        return pts.to_vec();
    }
    let mut sorted = pts.to_vec();
    sorted.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    let cross = |o: Pt2, a: Pt2, b: Pt2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);

    let mut lower: Vec<Pt2> = Vec::new();
    for &p in &sorted {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }

    let mut upper: Vec<Pt2> = Vec::new();
    for &p in sorted.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub fn order_quad_corners(pts: [Pt2; 4]) -> [Pt2; 4] {
    let cx = (pts[0].x + pts[1].x + pts[2].x + pts[3].x) * 0.25;
    let cy = (pts[0].y + pts[1].y + pts[2].y + pts[3].y) * 0.25;
    let mut sorted = pts;
    sorted.sort_by(|a, b| {
        let aa = (a.y - cy).atan2(a.x - cx);
        let bb = (b.y - cy).atan2(b.x - cx);
        aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut best_tl = 0usize;
    let mut min_sum = f32::INFINITY;
    for (i, p) in sorted.iter().enumerate() {
        let s = p.x + p.y;
        if s < min_sum {
            min_sum = s;
            best_tl = i;
        }
    }
    [
        sorted[best_tl],
        sorted[(best_tl + 1) % 4],
        sorted[(best_tl + 2) % 4],
        sorted[(best_tl + 3) % 4],
    ]
}

fn is_convex_quad(q: &[Pt2; 4]) -> bool {
    let mut sign = 0i32;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let c = q[(i + 2) % 4];
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        let s = if cross > 1e-3 {
            1
        } else if cross < -1e-3 {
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
    true
}

fn quad_angles_score(q: &[Pt2; 4]) -> f32 {
    let mut score = 1.0f32;
    for i in 0..4 {
        let prev = q[(i + 3) % 4];
        let curr = q[i];
        let next = q[(i + 1) % 4];
        let v1x = prev.x - curr.x;
        let v1y = prev.y - curr.y;
        let v2x = next.x - curr.x;
        let v2y = next.y - curr.y;
        let len1 = v1x.hypot(v1y);
        let len2 = v2x.hypot(v2y);
        if len1 < 1e-4 || len2 < 1e-4 {
            return 0.0;
        }
        let cos_t = ((v1x * v2x + v1y * v2y) / (len1 * len2)).clamp(-1.0, 1.0);
        let deg = cos_t.acos().to_degrees();
        if !(45.0..=135.0).contains(&deg) {
            return 0.0;
        }
        score *= deg.to_radians().sin();
    }
    score
}

fn intersect_lines(l1: Line2D, l2: Line2D) -> Option<Pt2> {
    let det = l1.a * l2.b - l1.b * l2.a;
    if det.abs() < 1e-5 {
        return None;
    }
    Some(Pt2 {
        x: (l1.b * l2.c - l2.b * l1.c) / det,
        y: (l2.a * l1.c - l1.a * l2.c) / det,
    })
}

fn line_from_two_points(p1: Pt2, p2: Pt2) -> Option<Line2D> {
    let dx = p2.x - p1.x;
    let dy = p2.y - p1.y;
    let len = dx.hypot(dy);
    if len < 1e-3 {
        return None;
    }
    let a = -dy / len;
    let b = dx / len;
    let c = -(a * p1.x + b * p1.y);
    Some(Line2D { a, b, c })
}

fn fit_line_least_squares(pts: &[Pt2]) -> Option<Line2D> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f32;
    let mx: f32 = pts.iter().map(|p| p.x).sum::<f32>() / n;
    let my: f32 = pts.iter().map(|p| p.y).sum::<f32>() / n;
    let mut cov_xx = 0.0f32;
    let mut cov_xy = 0.0f32;
    let mut cov_yy = 0.0f32;
    for p in pts {
        let rx = p.x - mx;
        let ry = p.y - my;
        cov_xx += rx * rx;
        cov_xy += rx * ry;
        cov_yy += ry * ry;
    }
    let theta = 0.5 * (2.0 * cov_xy).atan2(cov_xx - cov_yy);
    let a = -theta.sin();
    let b = theta.cos();
    let c = -(a * mx + b * my);
    Some(Line2D { a, b, c })
}

fn fit_line_ransac_impl(
    pts: &[Pt2],
    axis_constraint: Option<bool>,
    dist_threshold: f32,
    rng: &mut Mulberry32,
) -> Option<Line2D> {
    if pts.len() < 5 {
        return None;
    }
    let n = pts.len();
    let mut best_inliers = 0usize;
    let mut best_line: Option<Line2D> = None;

    for _ in 0..240 {
        let idx1 = ((rng.next_f32() * (n as f32)).floor() as usize).min(n - 1);
        let mut idx2 = ((rng.next_f32() * (n as f32)).floor() as usize).min(n - 1);
        if idx1 == idx2 {
            idx2 = (idx1 + 1) % n;
        }
        let p1 = pts[idx1];
        let p2 = pts[idx2];
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let len = dx.hypot(dy);
        if len < 8.0 {
            continue;
        }
        if let Some(is_horizontal) = axis_constraint {
            if is_horizontal && (dy / len).abs() > 0.68 {
                continue;
            }
            if !is_horizontal && (dx / len).abs() > 0.68 {
                continue;
            }
        }
        let la = -dy / len;
        let lb = dx / len;
        let lc = -(la * p1.x + lb * p1.y);
        let inliers = pts
            .iter()
            .filter(|p| (la * p.x + lb * p.y + lc).abs() <= dist_threshold)
            .count();
        if inliers > best_inliers {
            best_inliers = inliers;
            best_line = Some(Line2D {
                a: la,
                b: lb,
                c: lc,
            });
        }
    }

    if let Some(bl) = best_line {
        if best_inliers >= (((n as f32) * 0.20).round() as usize).max(5) {
            let inlier_pts: Vec<Pt2> = pts
                .iter()
                .copied()
                .filter(|p| (bl.a * p.x + bl.b * p.y + bl.c).abs() <= dist_threshold * 1.45)
                .collect();
            return fit_line_least_squares(&inlier_pts);
        }
    }
    None
}

fn quad_from_4_lines(
    top: Line2D,
    right: Line2D,
    bottom: Line2D,
    left: Line2D,
) -> Option<[Pt2; 4]> {
    let tl = intersect_lines(top, left)?;
    let tr = intersect_lines(top, right)?;
    let br = intersect_lines(bottom, right)?;
    let bl = intersect_lines(bottom, left)?;
    let q = order_quad_corners([tl, tr, br, bl]);
    if !is_convex_quad(&q) || quad_angles_score(&q) <= 0.0 {
        return None;
    }
    Some(q)
}

fn downsample_rgba_max_edge(
    rgba: &[u8],
    w: usize,
    h: usize,
    max_dim: usize,
) -> Option<(Vec<u8>, usize, usize)> {
    let longest = w.max(h);
    if longest <= max_dim || max_dim < 24 {
        return None;
    }
    let scale = (max_dim as f32) / (longest as f32);
    let nw = (((w as f32) * scale).round() as usize).max(24);
    let nh = (((h as f32) * scale).round() as usize).max(24);
    let mut out = vec![255u8; nw * nh * 4];

    for ny in 0..nh {
        let y0 = (ny * h) / nh;
        let y1 = (((ny + 1) * h) / nh).max(y0 + 1).min(h);
        for nx in 0..nw {
            let x0 = (nx * w) / nw;
            let x1 = (((nx + 1) * w) / nw).max(x0 + 1).min(w);
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let mut cnt = 0u32;
            for sy in y0..y1 {
                let row = sy * w;
                for sx in x0..x1 {
                    let p = (row + sx) * 4;
                    sr += rgba[p] as u32;
                    sg += rgba[p + 1] as u32;
                    sb += rgba[p + 2] as u32;
                    cnt += 1;
                }
            }
            let dst = (ny * nw + nx) * 4;
            if cnt > 0 {
                out[dst] = ((sr + cnt / 2) / cnt) as u8;
                out[dst + 1] = ((sg + cnt / 2) / cnt) as u8;
                out[dst + 2] = ((sb + cnt / 2) / cnt) as u8;
            }
        }
    }
    Some((out, nw, nh))
}

pub struct EdgeField {
    pub w: usize,
    pub h: usize,
    pub gray: Vec<u8>,
    pub horiz_edge_grad: Vec<f32>,
    pub vert_edge_grad: Vec<f32>,
    pub blur_bg: Vec<f32>,
    pub horiz_mag_ref: f32,
    pub vert_mag_ref: f32,
    pub border_luma: f32,
    sm_r: Vec<f32>,
    sm_g: Vec<f32>,
    sm_b: Vec<f32>,
    norm_y: Vec<f32>,
    grad_x: Vec<f32>,
    grad_y: Vec<f32>,
    grad_mag_ref: f32,
    paper_rgb: [f32; 3],
    side_border_rgb: [[f32; 3]; 4],
    paper_border_dist: f32,
}

impl EdgeField {
    pub fn from_rgba(rgba: &[u8], w: usize, h: usize) -> Self {
        let n = w * h;
        let mut r_ch = vec![0.0f32; n];
        let mut g_ch = vec![0.0f32; n];
        let mut b_ch = vec![0.0f32; n];
        let mut gray = vec![0u8; n];

        for i in 0..n {
            let r = rgba[i * 4] as u32;
            let g = rgba[i * 4 + 1] as u32;
            let b = rgba[i * 4 + 2] as u32;
            r_ch[i] = r as f32;
            g_ch[i] = g as f32;
            b_ch[i] = b as f32;
            gray[i] = ((r * 77 + g * 150 + b * 29) >> 8) as u8;
        }

        // Edge-preserving bilateral-weighted 3x3 smoothing suppresses desk grain & sensor noise
        // while keeping paper boundary step transitions crisp.
        let mut sm_r = r_ch.clone();
        let mut sm_g = g_ch.clone();
        let mut sm_b = b_ch.clone();
        let mut smooth = vec![0.0f32; n];
        for i in 0..n {
            smooth[i] = gray[i] as f32;
        }
        let k_weights = [1.0f32, 2.0, 1.0, 2.0, 4.0, 2.0, 1.0, 2.0, 1.0];
        for y in 1..h.saturating_sub(1) {
            let rc = y * w;
            for x in 1..w.saturating_sub(1) {
                let c_idx = rc + x;
                let cy = gray[c_idx] as f32;
                let mut wr_sum = 0.0f32;
                let mut wg_sum = 0.0f32;
                let mut wb_sum = 0.0f32;
                let mut wy_sum = 0.0f32;
                let mut w_tot = 0.0f32;
                let mut ki = 0usize;
                for dy in -1isize..=1 {
                    let row = ((y as isize + dy) as usize) * w;
                    for dx in -1isize..=1 {
                        let idx = row + ((x as isize + dx) as usize);
                        let ny = gray[idx] as f32;
                        let diff = (ny - cy).abs();
                        let range_w = if diff <= 18.0 {
                            1.0
                        } else if diff <= 48.0 {
                            0.35
                        } else {
                            0.08
                        };
                        let kw = k_weights[ki] * range_w;
                        ki += 1;
                        wr_sum += r_ch[idx] * kw;
                        wg_sum += g_ch[idx] * kw;
                        wb_sum += b_ch[idx] * kw;
                        wy_sum += ny * kw;
                        w_tot += kw;
                    }
                }
                let inv = 1.0 / w_tot.max(1e-4);
                sm_r[c_idx] = wr_sum * inv;
                sm_g[c_idx] = wg_sum * inv;
                sm_b[c_idx] = wb_sum * inv;
                smooth[c_idx] = wy_sum * inv;
            }
        }

        let bg_r = (((w.min(h) as f32) / 16.0).round() as usize).max(6);
        let blur_bg = box_blur_channel(&smooth, w, h, bg_r);

        // Estimate interior paper RGB from the 45th..78th luma percentile of the central region
        // so dark ink/text AND narrow bright sunlit strips/glare do not bias the paper substrate color.
        let ix0 = ((w as f32) * 0.22).round() as usize;
        let ix1 = (((w as f32) * 0.78).round() as usize).max(ix0 + 1).min(w);
        let iy0 = ((h as f32) * 0.22).round() as usize;
        let iy1 = (((h as f32) * 0.78).round() as usize).max(iy0 + 1).min(h);
        let mut interior_samples: Vec<(f32, [f32; 3])> = Vec::new();
        for y in (iy0..iy1).step_by(3) {
            for x in (ix0..ix1).step_by(3) {
                let idx = y * w + x;
                interior_samples.push((smooth[idx], [sm_r[idx], sm_g[idx], sm_b[idx]]));
            }
        }
        interior_samples.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let paper_rgb = if interior_samples.is_empty() {
            [220.0, 220.0, 220.0]
        } else {
            let s0 = (interior_samples.len() * 45) / 100;
            let s1 = ((interior_samples.len() * 78) / 100)
                .max(s0 + 1)
                .min(interior_samples.len());
            let mut acc = [0.0f64; 3];
            for &(_, rgb) in &interior_samples[s0..s1] {
                acc[0] += rgb[0] as f64;
                acc[1] += rgb[1] as f64;
                acc[2] += rgb[2] as f64;
            }
            let cnt = (s1 - s0) as f64;
            [
                (acc[0] / cnt) as f32,
                (acc[1] / cnt) as f32,
                (acc[2] / cnt) as f32,
            ]
        };
        let paper_y = (0.299 * paper_rgb[0] + 0.587 * paper_rgb[1] + 0.114 * paper_rgb[2]).max(32.0);

        let broad_r = (((w.min(h) as f32) / 7.0).round() as usize).max(12);
        let broad_bg = box_blur_channel(&smooth, w, h, broad_r);
        let mut norm_y = vec![0.0f32; n];
        for i in 0..n {
            let local_env = broad_bg[i].max(40.0);
            let leveled = (smooth[i] / local_env) * paper_y;
            norm_y[i] = (0.55 * smooth[i] + 0.45 * leveled).clamp(0.0, 255.0);
        }

        // Per-side outer border color model (top=0, right=1, bottom=2, left=3)
        let strip_x = (((w as f32) * 0.025).round() as usize).clamp(2, 10).min(w / 4);
        let strip_y = (((h as f32) * 0.025).round() as usize).clamp(2, 10).min(h / 4);
        let median_rgb = |coords: &[(usize, usize)]| -> [f32; 3] {
            if coords.is_empty() {
                return [128.0, 128.0, 128.0];
            }
            let mut v: Vec<(f32, [f32; 3])> = coords
                .iter()
                .map(|&(x, y)| {
                    let idx = y * w + x;
                    (smooth[idx], [sm_r[idx], sm_g[idx], sm_b[idx]])
                })
                .collect();
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let lo = v.len() / 4;
            let hi = ((v.len() * 3) / 4).max(lo + 1).min(v.len());
            let mut acc = [0.0f64; 3];
            for &(_, rgb) in &v[lo..hi] {
                acc[0] += rgb[0] as f64;
                acc[1] += rgb[1] as f64;
                acc[2] += rgb[2] as f64;
            }
            let c = (hi - lo) as f64;
            [(acc[0] / c) as f32, (acc[1] / c) as f32, (acc[2] / c) as f32]
        };

        let mut top_c = Vec::new();
        let mut btm_c = Vec::new();
        for y in 0..strip_y {
            for x in (0..w).step_by(2) {
                top_c.push((x, y));
                btm_c.push((x, h - 1 - y));
            }
        }
        let mut left_c = Vec::new();
        let mut right_c = Vec::new();
        for y in (0..h).step_by(2) {
            for x in 0..strip_x {
                left_c.push((x, y));
                right_c.push((w - 1 - x, y));
            }
        }
        let side_border_rgb = [
            median_rgb(&top_c),
            median_rgb(&right_c),
            median_rgb(&btm_c),
            median_rgb(&left_c),
        ];
        // Measure separation against the most distinct outer borders (robust when 1 side touches frame)
        let mut side_dists = [
            color_dist(paper_rgb, side_border_rgb[0]),
            color_dist(paper_rgb, side_border_rgb[1]),
            color_dist(paper_rgb, side_border_rgb[2]),
            color_dist(paper_rgb, side_border_rgb[3]),
        ];
        side_dists.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let paper_border_dist = (side_dists[1] + side_dists[2] + side_dists[3]) / 3.0;

        let mut horiz_edge_grad = vec![0.0f32; n];
        let mut vert_edge_grad = vec![0.0f32; n];
        let mut grad_x = vec![0.0f32; n];
        let mut grad_y = vec![0.0f32; n];
        let mut h_sum = 0.0f64;
        let mut v_sum = 0.0f64;
        let mut m_sum = 0.0f64;
        let mut cnt = 0usize;

        let sobel = |plane: &[f32], rp: usize, rc: usize, rn: usize, x: usize| -> (f32, f32) {
            let gx = -plane[rp + x - 1] + plane[rp + x + 1]
                - 2.0 * plane[rc + x - 1]
                + 2.0 * plane[rc + x + 1]
                - plane[rn + x - 1]
                + plane[rn + x + 1];
            let gy = -plane[rp + x - 1] - 2.0 * plane[rp + x] - plane[rp + x + 1]
                + plane[rn + x - 1]
                + 2.0 * plane[rn + x]
                + plane[rn + x + 1];
            (gx, gy)
        };

        for y in 1..h.saturating_sub(1) {
            let rp = (y - 1) * w;
            let rc = y * w;
            let rn = (y + 1) * w;
            for x in 1..w.saturating_sub(1) {
                let (gxl, gyl) = sobel(&smooth, rp, rc, rn, x);
                let (gxn, gyn) = sobel(&norm_y, rp, rc, rn, x);
                let (gxr, gyr) = sobel(&sm_r, rp, rc, rn, x);
                let (gxg, gyg) = sobel(&sm_g, rp, rc, rn, x);
                let (gxb, gyb) = sobel(&sm_b, rp, rc, rn, x);

                // Weight illumination-leveled gradient (`norm_y`) alongside raw luma/RGB
                // so paper edges lying inside a cast shadow keep strong gradient support.
                let best_gx = [gxl, gxn * 0.92, gxr, gxg, gxb]
                    .into_iter()
                    .max_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap_or(std::cmp::Ordering::Equal))
                    .unwrap_or(gxl);
                let best_gy = [gyl, gyn * 0.92, gyr, gyg, gyb]
                    .into_iter()
                    .max_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap_or(std::cmp::Ordering::Equal))
                    .unwrap_or(gyl);

                let abs_gx = best_gx.abs();
                let abs_gy = best_gy.abs();

                let h_factor = abs_gy / (abs_gy.hypot(abs_gx * 0.65) + 1e-4);
                let h_grad = abs_gy * (0.35 + 0.65 * h_factor);
                let v_factor = abs_gx / (abs_gx.hypot(abs_gy * 0.65) + 1e-4);
                let v_grad = abs_gx * (0.35 + 0.65 * v_factor);

                let idx = rc + x;
                horiz_edge_grad[idx] = h_grad;
                vert_edge_grad[idx] = v_grad;
                grad_x[idx] = best_gx;
                grad_y[idx] = best_gy;

                if x > 8 && x + 8 < w && y > 8 && y + 8 < h {
                    h_sum += h_grad as f64;
                    v_sum += v_grad as f64;
                    m_sum += best_gx.hypot(best_gy) as f64;
                    cnt += 1;
                }
            }
        }

        let avg_h = if cnt > 0 { (h_sum / (cnt as f64)) as f32 } else { 20.0 };
        let avg_v = if cnt > 0 { (v_sum / (cnt as f64)) as f32 } else { 20.0 };
        let avg_m = if cnt > 0 { (m_sum / (cnt as f64)) as f32 } else { 24.0 };

        let mut b_luma = 0.0f64;
        let mut b_cnt = 0usize;
        for x in 0..w {
            b_luma += (gray[x] as f64) + (gray[(h - 1) * w + x] as f64);
            b_cnt += 2;
        }
        for y in 1..h.saturating_sub(1) {
            b_luma += (gray[y * w] as f64) + (gray[y * w + w - 1] as f64);
            b_cnt += 2;
        }

        Self {
            w,
            h,
            gray,
            horiz_edge_grad,
            vert_edge_grad,
            blur_bg,
            horiz_mag_ref: (avg_h * 2.1).clamp(20.0, 95.0),
            vert_mag_ref: (avg_v * 2.1).clamp(20.0, 95.0),
            border_luma: if b_cnt > 0 {
                (b_luma / (b_cnt as f64)) as f32
            } else {
                128.0
            },
            sm_r,
            sm_g,
            sm_b,
            norm_y,
            grad_x,
            grad_y,
            grad_mag_ref: (avg_m * 2.0).clamp(24.0, 110.0),
            paper_rgb,
            side_border_rgb,
            paper_border_dist,
        }
    }

    #[inline]
    fn sample_rgb_clamped(&self, fx: f32, fy: f32) -> ([f32; 3], f32) {
        let x = (fx.round() as isize).clamp(0, (self.w as isize) - 1) as usize;
        let y = (fy.round() as isize).clamp(0, (self.h as isize) - 1) as usize;
        let idx = y * self.w + x;
        ([self.sm_r[idx], self.sm_g[idx], self.sm_b[idx]], self.norm_y[idx])
    }

    #[inline]
    fn sample_macro_patch(&self, sx: f32, sy: f32, dx: f32, dy: f32) -> ([f32; 3], f32) {
        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut ny = 0.0f32;
        let offsets = [5.0f32, 9.0, 13.0];
        for &d in &offsets {
            let (rgb, l) = self.sample_rgb_clamped(sx + dx * d, sy + dy * d);
            r += rgb[0];
            g += rgb[1];
            b += rgb[2];
            ny += l;
        }
        let inv = 1.0 / (offsets.len() as f32);
        ([r * inv, g * inv, b * inv], ny * inv)
    }
}

fn morph_dilate_3x3(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = src.to_vec();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let mut on = 0u8;
            'outer: for dy in -1isize..=1 {
                let row = ((y as isize + dy) as usize) * w;
                for dx in -1isize..=1 {
                    if src[row + ((x as isize + dx) as usize)] != 0 {
                        on = 1;
                        break 'outer;
                    }
                }
            }
            dst[y * w + x] = on;
        }
    }
    dst
}

fn morph_erode_3x3(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = vec![0u8; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let mut all = 1u8;
            'outer: for dy in -1isize..=1 {
                let row = ((y as isize + dy) as usize) * w;
                for dx in -1isize..=1 {
                    if src[row + ((x as isize + dx) as usize)] == 0 {
                        all = 0;
                        break 'outer;
                    }
                }
            }
            dst[y * w + x] = all;
        }
    }
    dst
}

fn max_area_quad_from_hull(hull: &[Pt2]) -> Option<[Pt2; 4]> {
    if hull.len() < 4 {
        return None;
    }
    let step = (hull.len() / 28).max(1);
    let pts: Vec<Pt2> = hull.iter().copied().step_by(step).collect();
    let m = pts.len();
    if m < 4 {
        return None;
    }
    let mut best_area = 0.0f32;
    let mut best = [pts[0], pts[1], pts[2], pts[3]];
    for i in 0..m {
        for j in (i + 1)..m {
            for k in (j + 1)..m {
                for l in (k + 1)..m {
                    let cand = [pts[i], pts[j], pts[k], pts[l]];
                    let a = polygon_area(&cand);
                    if a > best_area {
                        best_area = a;
                        best = cand;
                    }
                }
            }
        }
    }
    if best_area <= 1.0 {
        return None;
    }
    Some(order_quad_corners(best))
}

fn refine_seed_quad_with_contour(
    seed: [Pt2; 4],
    contour: &[Pt2],
    rng: &mut Mulberry32,
) -> Option<[Pt2; 4]> {
    let mut fitted: [Option<Line2D>; 4] = [None; 4];
    for e in 0..4 {
        let a = seed[e];
        let b = seed[(e + 1) % 4];
        let chord = line_from_two_points(a, b)?;
        let seg_len = (b.x - a.x).hypot(b.y - a.y).max(1.0);
        let ux = (b.x - a.x) / seg_len;
        let uy = (b.y - a.y) / seg_len;
        let near: Vec<Pt2> = contour
            .iter()
            .copied()
            .filter(|p| {
                let dist = (chord.a * p.x + chord.b * p.y + chord.c).abs();
                let proj = (p.x - a.x) * ux + (p.y - a.y) * uy;
                dist <= 7.0 && proj >= -seg_len * 0.08 && proj <= seg_len * 1.08
            })
            .collect();
        fitted[e] = fit_line_ransac_impl(&near, None, 3.5, rng).or(Some(chord));
    }
    quad_from_4_lines(fitted[0]?, fitted[1]?, fitted[2]?, fitted[3]?)
}

fn collect_component_contours(
    cleaned: &[u8],
    cw: usize,
    ch: usize,
    scanner: bool,
    max_keep: usize,
) -> Vec<(Vec<Pt2>, [usize; 4])> {
    let mut labels = vec![0u32; cw * ch];
    let mut cur_label = 0u32;
    let mut ranked: Vec<(u32, f32, [usize; 4])> = Vec::new();
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

    let cx0 = if scanner { cw / 8 } else { cw / 4 };
    let cx1 = if scanner { (cw * 7) / 8 } else { (cw * 3) / 4 };
    let cy0 = if scanner { ch / 6 } else { ch / 4 };
    let cy1 = if scanner { (ch * 5) / 6 } else { (ch * 3) / 4 };
    let total_cells = (cw * ch) as f32;
    let min_area_frac = if scanner { 0.042 } else { 0.08 };

    for y in 0..ch {
        for x in 0..cw {
            let i = y * cw + x;
            if cleaned[i] == 0 || labels[i] != 0 {
                continue;
            }
            cur_label += 1;
            labels[i] = cur_label;
            queue.push_back((x, y));
            let mut area = 0usize;
            let mut central = 0usize;
            let mut bbox = [x, y, x, y];
            while let Some((px, py)) = queue.pop_front() {
                area += 1;
                bbox[0] = bbox[0].min(px);
                bbox[1] = bbox[1].min(py);
                bbox[2] = bbox[2].max(px);
                bbox[3] = bbox[3].max(py);
                if (cx0..cx1).contains(&px) && (cy0..cy1).contains(&py) {
                    central += 1;
                }
                for (nx, ny) in [
                    (px.wrapping_sub(1), py),
                    (px + 1, py),
                    (px, py.wrapping_sub(1)),
                    (px, py + 1),
                ] {
                    if nx < cw && ny < ch {
                        let ni = ny * cw + nx;
                        if cleaned[ni] != 0 && labels[ni] == 0 {
                            labels[ni] = cur_label;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }
            let area_frac = (area as f32) / total_cells;
            if !(min_area_frac..=0.985).contains(&area_frac) || central < 12 {
                continue;
            }
            let central_frac = (central as f32) / (((cx1 - cx0) * (cy1 - cy0)).max(1) as f32);
            let weight = (area as f32) * (0.35 + 0.65 * central_frac);
            ranked.push((cur_label, weight, bbox));
        }
    }

    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(max_keep);
    if ranked.is_empty() {
        return Vec::new();
    }

    let mut contours: Vec<(Vec<Pt2>, [usize; 4])> =
        ranked.iter().map(|&(_, _, bb)| (Vec::new(), bb)).collect();
    for y in 0..ch {
        for x in 0..cw {
            let i = y * cw + x;
            let label = labels[i];
            let Some(index) = ranked.iter().position(|&(id, _, _)| id == label) else {
                continue;
            };
            let is_boundary = x == 0
                || y == 0
                || x + 1 == cw
                || y + 1 == ch
                || labels[i - 1] != label
                || labels[i + 1] != label
                || labels[i - cw] != label
                || labels[i + cw] != label;
            if is_boundary {
                contours[index].0.push(Pt2 {
                    x: (x * 2 + 1) as f32,
                    y: (y * 2 + 1) as f32,
                });
            }
        }
    }
    contours
}

/// Candidate Generator A: Paper-substrate segmentation + ridge-split sheet separation
/// + convex-hull / contour RANSAC line fitting (handles rotated, perspective, shadowed, and overlapping sheets).
fn generate_segmentation_candidates(
    f: &EdgeField,
    rng: &mut Mulberry32,
    scanner: bool,
    spread_only: &mut Vec<[Pt2; 4]>,
) -> Vec<[Pt2; 4]> {
    let mut out = Vec::new();
    if f.paper_border_dist < 7.5 {
        return out;
    }
    let cw = f.w / 2;
    let ch = f.h / 2;
    if cw < 20 || ch < 20 {
        return out;
    }

    let non_paper_borders: Vec<[f32; 3]> = f
        .side_border_rgb
        .iter()
        .copied()
        .filter(|&b| color_dist(b, f.paper_rgb) >= 14.0)
        .collect();

    let mut mask = vec![0u8; cw * ch];
    let scale = if scanner { 0.78 } else { 0.72 };
    let min_d = if f.paper_border_dist < 14.0 {
        11.0
    } else if scanner {
        20.0
    } else {
        16.0
    };
    let max_paper_d = (f.paper_border_dist * scale).clamp(min_d, 58.0);
    let paper_y = (0.299 * f.paper_rgb[0] + 0.587 * f.paper_rgb[1] + 0.114 * f.paper_rgb[2]).max(24.0);
    for cy in 0..ch {
        let sy = (cy * 2 + 1).min(f.h - 1);
        for cx in 0..cw {
            let sx = (cx * 2 + 1).min(f.w - 1);
            let idx = sy * f.w + sx;
            let rgb = [f.sm_r[idx], f.sm_g[idx], f.sm_b[idx]];
            let ny = f.norm_y[idx];
            let dp = chroma_paper_dist(rgb, ny, f.paper_rgb);
            let bg_ok = if non_paper_borders.is_empty() {
                true
            } else {
                let dbg = non_paper_borders
                    .iter()
                    .map(|&b| color_dist(rgb, b))
                    .fold(f32::INFINITY, f32::min);
                if dp < dbg * 0.95 {
                    true
                } else {
                    let y = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
                    let paper_chroma = scaled_chroma_dist(rgb, f.paper_rgb);
                    let min_bg_chroma = non_paper_borders
                        .iter()
                        .map(|&b| scaled_chroma_dist(rgb, b))
                        .fold(f32::INFINITY, f32::min);
                    y >= paper_y * 0.34 && paper_chroma < 13.0 && min_bg_chroma >= 16.0
                }
            };
            if dp <= max_paper_d && bg_ok {
                mask[cy * cw + cx] = 1;
            }
        }
    }

    // Pass 1: Morphological close (fills dark ink/headers near page margins) + open
    let closed = morph_erode_3x3(
        &morph_erode_3x3(&morph_dilate_3x3(&morph_dilate_3x3(&mask, cw, ch), cw, ch), cw, ch),
        cw,
        ch,
    );
    let cleaned = morph_dilate_3x3(&morph_erode_3x3(&closed, cw, ch), cw, ch);
    let contours = collect_component_contours(&cleaned, cw, ch, scanner, if scanner { 4 } else { 1 });

    for (contour, _) in &contours {
        append_contour_candidates(contour, rng, &mut out);
    }
    if scanner {
        for (i, (left, lbb)) in contours.iter().enumerate() {
            for (right, rbb) in &contours[i + 1..] {
                let v_align = lbb[1].abs_diff(rbb[1]) <= ch / 5 && lbb[3].abs_diff(rbb[3]) <= ch / 5;
                if v_align {
                    let combined: Vec<_> = left.iter().chain(right).copied().collect();
                    append_contour_candidates(&combined, rng, spread_only);
                }
            }
        }

        // Pass 2: Seam-carved mask splits overlapping white sheets (cast-shadow steps) and book spines
        // without double-dilating across physical sheet edges.
        let mut seam_mask = mask.clone();
        let v_seam_min = (f.vert_mag_ref * 0.46).max(13.5);
        let h_seam_min = (f.horiz_mag_ref * 0.46).max(13.5);
        for cy in 2..ch.saturating_sub(2) {
            let sy = (cy * 2 + 1).min(f.h - 3);
            for cx in 2..cw.saturating_sub(2) {
                if seam_mask[cy * cw + cx] == 0 {
                    continue;
                }
                let sx = (cx * 2 + 1).min(f.w - 3);
                let mut v_sum = 0.0f32;
                let mut v_ortho = 0.0f32;
                let mut h_sum = 0.0f32;
                let mut h_ortho = 0.0f32;
                for off in [-4isize, -2, 0, 2, 4] {
                    let vy = (sy as isize + off).clamp(1, (f.h as isize) - 2) as usize;
                    let v_idx = vy * f.w + sx;
                    v_sum += f.vert_edge_grad[v_idx];
                    v_ortho += f.horiz_edge_grad[v_idx];

                    let hx = (sx as isize + off).clamp(1, (f.w as isize) - 2) as usize;
                    let h_idx = sy * f.w + hx;
                    h_sum += f.horiz_edge_grad[h_idx];
                    h_ortho += f.vert_edge_grad[h_idx];
                }
                let v_avg = v_sum * 0.2;
                let h_avg = h_sum * 0.2;
                let is_v_seam = v_avg >= v_seam_min && (v_ortho * 0.2) <= v_avg * 0.52;
                let is_h_seam = h_avg >= h_seam_min && (h_ortho * 0.2) <= h_avg * 0.52;
                if is_v_seam || is_h_seam {
                    seam_mask[cy * cw + cx] = 0;
                }
            }
        }
        let seam_opened = morph_dilate_3x3(&morph_erode_3x3(&seam_mask, cw, ch), cw, ch);
        let split_contours = collect_component_contours(&seam_opened, cw, ch, true, 4);
        for (contour, _) in &split_contours {
            append_contour_candidates(contour, rng, &mut out);
        }
        for (i, (left, lbb)) in split_contours.iter().enumerate() {
            for (right, rbb) in &split_contours[i + 1..] {
                let v_align = lbb[1].abs_diff(rbb[1]) <= ch / 5 && lbb[3].abs_diff(rbb[3]) <= ch / 5;
                if v_align {
                    let combined: Vec<_> = left.iter().chain(right).copied().collect();
                    append_contour_candidates(&combined, rng, spread_only);
                }
            }
        }
    }
    out
}

/// Candidate Generator C: Border-saliency foreground segmentation (handles dark/colored documents,
/// unevenly lit pages, and cluttered desks where a single white `paper_rgb` assumption breaks).
fn generate_border_saliency_candidates(
    f: &EdgeField,
    rng: &mut Mulberry32,
    scanner: bool,
) -> Vec<[Pt2; 4]> {
    let mut out = Vec::new();
    let cw = f.w / 2;
    let ch = f.h / 2;
    if cw < 20 || ch < 20 {
        return out;
    }

    // Collect distinct outer-border background references (exclude borders that already look like paper).
    let mut bg_refs: Vec<[f32; 3]> = f
        .side_border_rgb
        .iter()
        .copied()
        .filter(|&b| color_dist(b, f.paper_rgb) >= 10.0)
        .collect();
    if bg_refs.is_empty() {
        bg_refs.extend_from_slice(&f.side_border_rgb);
    }

    // Compute per-cell distance from the nearest border color.
    let mut dists = vec![0.0f32; cw * ch];
    let mut sample_d = Vec::with_capacity((cw * ch) / 4 + 1);
    for cy in 0..ch {
        let sy = (cy * 2 + 1).min(f.h - 1);
        for cx in 0..cw {
            let sx = (cx * 2 + 1).min(f.w - 1);
            let idx = sy * f.w + sx;
            let rgb = [f.sm_r[idx], f.sm_g[idx], f.sm_b[idx]];
            let min_bg = bg_refs
                .iter()
                .map(|&b| color_dist(rgb, b))
                .fold(f32::INFINITY, f32::min);
            dists[cy * cw + cx] = min_bg;
            if (cx & 1) == 0 && (cy & 1) == 0 {
                sample_d.push(min_bg);
            }
        }
    }
    if sample_d.len() < 16 {
        return out;
    }
    sample_d.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p25 = sample_d[sample_d.len() / 4];
    let p75 = sample_d[(sample_d.len() * 3) / 4];
    if p75 - p25 < 7.0 {
        return out;
    }
    let thresh_lo = (p25 + (p75 - p25) * 0.42).clamp(9.0, 42.0);
    let thresh_hi = (p25 + (p75 - p25) * 0.60).clamp(13.0, 54.0);
    let thresholds: &[f32] = if (thresh_hi - thresh_lo).abs() >= 3.0 {
        &[thresh_lo, thresh_hi]
    } else {
        &[thresh_lo]
    };

    let mut mask = vec![0u8; cw * ch];
    for &thresh in thresholds {
        for i in 0..(cw * ch) {
            mask[i] = u8::from(dists[i] >= thresh);
        }

        let closed = morph_erode_3x3(
            &morph_erode_3x3(
                &morph_dilate_3x3(&morph_dilate_3x3(&mask, cw, ch), cw, ch),
                cw,
                ch,
            ),
            cw,
            ch,
        );
        let cleaned = morph_dilate_3x3(&morph_erode_3x3(&closed, cw, ch), cw, ch);
        let contours = collect_component_contours(&cleaned, cw, ch, scanner, if scanner { 3 } else { 1 });
        for (contour, _) in &contours {
            append_contour_candidates(contour, rng, &mut out);
        }
    }
    out
}

fn append_contour_candidates(contour: &[Pt2], rng: &mut Mulberry32, out: &mut Vec<[Pt2; 4]>) {
    let hull = convex_hull(contour);
    if hull.len() < 4 {
        return;
    }

    if let Some(seed) = max_area_quad_from_hull(&hull) {
        if let Some(refined) = refine_seed_quad_with_contour(seed, contour, rng) {
            out.push(refined);
        }
        if is_convex_quad(&seed) && quad_angles_score(&seed) > 0.0 {
            out.push(seed);
        }
    }

    // Diagonal hull extremum seed
    let mut tl = hull[0];
    let mut tr = hull[0];
    let mut br = hull[0];
    let mut bl = hull[0];
    let mut min_s = f32::INFINITY;
    let mut max_s = f32::NEG_INFINITY;
    let mut max_d = f32::NEG_INFINITY;
    let mut min_d = f32::INFINITY;
    for &p in &hull {
        let s = p.x + p.y;
        let d = p.x - p.y;
        if s < min_s {
            min_s = s;
            tl = p;
        }
        if s > max_s {
            max_s = s;
            br = p;
        }
        if d > max_d {
            max_d = d;
            tr = p;
        }
        if d < min_d {
            min_d = d;
            bl = p;
        }
    }
    let diag_seed = order_quad_corners([tl, tr, br, bl]);
    if is_convex_quad(&diag_seed) && quad_angles_score(&diag_seed) > 0.0 {
        if let Some(refined) = refine_seed_quad_with_contour(diag_seed, contour, rng) {
            out.push(refined);
        }
    }
}

/// Scans inward from side (`0=Top, 1=Right, 2=Bottom, 3=Left`) with macro-step paper validation
/// and outward-first stopping so internal headers, tables, and text lines are never mistaken for sheet edges.
fn scan_side_boundary_points(f: &EdgeField, side: usize, min_grad_fraction: f32) -> Vec<Pt2> {
    let w = f.w;
    let h = f.h;
    let pad_x = (((w as f32) * 0.015).round() as usize).max(3);
    let pad_y = (((h as f32) * 0.015).round() as usize).max(3);
    let is_horiz = side == 0 || side == 2;
    let mag_ref = if is_horiz {
        f.horiz_mag_ref
    } else {
        f.vert_mag_ref
    };
    let min_mag = (mag_ref * min_grad_fraction * 0.45).max(11.0);
    let strong_mag = (mag_ref * min_grad_fraction).max(18.0);
    let min_macro_step = if f.paper_border_dist >= 22.0 {
        9.5
    } else {
        11.5
    };

    let (in_dx, in_dy) = match side {
        0 => (0.0f32, 1.0f32),
        1 => (-1.0f32, 0.0f32),
        2 => (0.0f32, -1.0f32),
        _ => (1.0f32, 0.0f32),
    };

    let mut pts = Vec::new();
    let outer_count = if is_horiz { w } else { h };
    let outer_pad = if is_horiz { pad_x } else { pad_y };
    let inner_dim = if is_horiz { h } else { w };
    let inner_pad = if is_horiz { pad_y } else { pad_x };
    let start_d = 3usize.min(inner_dim.saturating_sub(6));
    let max_depth = (((inner_dim as f32) * 0.46).round() as usize)
        .min(inner_dim.saturating_sub(inner_pad + 5));

    if outer_pad + 4 >= outer_count.saturating_sub(outer_pad) || start_d + 4 >= max_depth {
        return pts;
    }

    for u in (outer_pad..(outer_count - outer_pad)).step_by(2) {
        let mut best_pos: Option<(usize, usize)> = None;
        let mut best_score = 0.0f32;
        let mut stop_depth: Option<usize> = None;

        for d in start_d..max_depth {
            if let Some(limit) = stop_depth {
                if d > limit {
                    break;
                }
            }
            let (x, y) = match side {
                0 => (u, d),
                1 => (w - 1 - d, u),
                2 => (u, h - 1 - d),
                _ => (d, u),
            };
            let idx = y * w + x;
            let mag = if is_horiz {
                let m = f.horiz_edge_grad[idx];
                if m < f.horiz_edge_grad[(y - 1) * w + x] || m < f.horiz_edge_grad[(y + 1) * w + x]
                {
                    continue;
                }
                m
            } else {
                let m = f.vert_edge_grad[idx];
                if m < f.vert_edge_grad[y * w + x - 1] || m < f.vert_edge_grad[y * w + x + 1] {
                    continue;
                }
                m
            };
            if mag < min_mag {
                continue;
            }

            let sx = x as f32;
            let sy = y as f32;
            let (out_rgb, out_ny) = f.sample_macro_patch(sx, sy, -in_dx, -in_dy);
            let (in_rgb, in_ny) = f.sample_macro_patch(sx, sy, in_dx, in_dy);
            let macro_step = color_dist(in_rgb, out_rgb);
            if macro_step < min_macro_step {
                continue;
            }

            let out_paper = chroma_paper_dist(out_rgb, out_ny, f.paper_rgb);
            let in_paper = chroma_paper_dist(in_rgb, in_ny, f.paper_rgb);

            // Reject internal dark ink/lines sitting on uniform paper substrate
            if out_paper < 19.0 && in_paper < 19.0 && f.paper_border_dist >= 15.0 {
                continue;
            }
            // Require transition moving closer to paper substrate (unless background contrast is ambiguous)
            if f.paper_border_dist >= 15.0 && in_paper > out_paper + 4.5 {
                continue;
            }
            if macro_step < 14.0 && mag < strong_mag {
                continue;
            }

            let depth_frac = (d as f32) / (max_depth.max(1) as f32);
            let paper_gain = ((out_paper - in_paper).max(0.0) / 18.0).min(1.6);
            let outward_weight = 1.0 / (1.0 + 0.75 * depth_frac);
            let score =
                mag * (1.0 + (macro_step / 16.0).min(2.4) + 0.45 * paper_gain) * outward_weight;

            if score > best_score {
                best_score = score;
                best_pos = Some((x, y));
            }

            // Once we enter confirmed paper substrate across a crisp boundary, only allow a narrow
            // 12px window deeper (e.g. inner edge of a notebook bezel) and never scan into page text.
            if stop_depth.is_none() && macro_step >= 20.0 && mag >= strong_mag && in_paper <= 22.0 {
                stop_depth = Some(d + 12);
            }
        }

        if let Some((bx, by)) = best_pos {
            pts.push(Pt2 {
                x: bx as f32,
                y: by as f32,
            });
        }
    }

    pts
}

fn extract_side_lines(
    f: &EdgeField,
    pts: &[Pt2],
    side: usize,
    rng: &mut Mulberry32,
) -> Vec<Line2D> {
    let is_horiz = side == 0 || side == 2;
    let mut lines = Vec::new();
    if let Some(l1) = fit_line_ransac_impl(pts, Some(is_horiz), 4.0, rng) {
        lines.push(l1);
        let outliers: Vec<Pt2> = pts
            .iter()
            .copied()
            .filter(|p| (l1.a * p.x + l1.b * p.y + l1.c).abs() > 8.5)
            .collect();
        if outliers.len() >= 12 {
            if let Some(l2) = fit_line_ransac_impl(&outliers, Some(is_horiz), 4.0, rng) {
                lines.push(l2);
            }
        }
    }

    // Partial-capture support: if a sheet edge extends cleanly off one side of the camera frame,
    // allow that exact frame edge as a fallback candidate line when that border matches paper color.
    let side_matches_paper =
        color_dist(f.side_border_rgb[side], f.paper_rgb) < 28.0 && f.paper_border_dist >= 11.0;
    if (lines.is_empty() || pts.len() < 12) && side_matches_paper {
        let wf = (f.w - 1) as f32;
        let hf = (f.h - 1) as f32;
        let border_line = match side {
            0 => Line2D {
                a: 0.0,
                b: 1.0,
                c: -0.5,
            },
            1 => Line2D {
                a: 1.0,
                b: 0.0,
                c: -(wf - 0.5),
            },
            2 => Line2D {
                a: 0.0,
                b: 1.0,
                c: -(hf - 0.5),
            },
            _ => Line2D {
                a: 1.0,
                b: 0.0,
                c: -0.5,
            },
        };
        lines.push(border_line);
    }

    lines
}

/// Scans for inner sheet-over-sheet shadow ridges and deeper boundaries past outer desk clutter strips.
fn scan_sheet_step_points(f: &EdgeField, side: usize) -> Vec<Pt2> {
    let w = f.w;
    let h = f.h;
    let is_horiz = side == 0 || side == 2;
    let outer_count = if is_horiz { w } else { h };
    let inner_dim = if is_horiz { h } else { w };
    let pad = 6usize;
    let max_depth = (((inner_dim as f32) * 0.62).round() as usize).min(inner_dim.saturating_sub(8));
    if pad * 2 >= outer_count || pad + 4 >= max_depth {
        return Vec::new();
    }
    let mag_ref = if is_horiz { f.horiz_mag_ref } else { f.vert_mag_ref };
    let min_mag = (mag_ref * 0.42).max(12.5);
    let (in_dx, in_dy) = match side {
        0 => (0.0f32, 1.0f32),
        1 => (-1.0f32, 0.0f32),
        2 => (0.0f32, -1.0f32),
        _ => (1.0f32, 0.0f32),
    };

    let mut pts = Vec::new();
    for u in (pad..(outer_count - pad)).step_by(2) {
        let mut best_pos: Option<(usize, usize)> = None;
        let mut best_score = 0.0f32;
        for d in 4..max_depth {
            let (x, y) = match side {
                0 => (u, d),
                1 => (w - 1 - d, u),
                2 => (u, h - 1 - d),
                _ => (d, u),
            };
            let idx = y * w + x;
            let (mag, ortho) = if is_horiz {
                let m = f.horiz_edge_grad[idx];
                if m < f.horiz_edge_grad[(y - 1) * w + x] || m < f.horiz_edge_grad[(y + 1) * w + x] {
                    continue;
                }
                (m, f.vert_edge_grad[idx])
            } else {
                let m = f.vert_edge_grad[idx];
                if m < f.vert_edge_grad[y * w + x - 1] || m < f.vert_edge_grad[y * w + x + 1] {
                    continue;
                }
                (m, f.horiz_edge_grad[idx])
            };
            if mag < min_mag || ortho > mag * 0.48 {
                continue;
            }
            let sx = x as f32;
            let sy = y as f32;
            let (out_rgb, out_ny) = f.sample_macro_patch(sx, sy, -in_dx, -in_dy);
            let (in_rgb, in_ny) = f.sample_macro_patch(sx, sy, in_dx, in_dy);
            let in_p = chroma_paper_dist(in_rgb, in_ny, f.paper_rgb);
            if in_p > 24.0 {
                continue;
            }
            let out_p = chroma_paper_dist(out_rgb, out_ny, f.paper_rgb);
            let macro_step = color_dist(in_rgb, out_rgb);
            let (_, center_ny) = f.sample_rgb_clamped(sx, sy);
            let (_, in_near_ny) = f.sample_rgb_clamped(sx + in_dx * 3.0, sy + in_dy * 3.0);
            let (_, out_near_ny) = f.sample_rgb_clamped(sx - in_dx * 2.5, sy - in_dy * 2.5);
            let cast_shadow = in_near_ny - out_near_ny >= 5.0;
            let crease_dip = in_near_ny.min(out_near_ny) - center_ny >= 5.0;
            let is_outer_after_gap = out_p >= in_p + 7.0 && macro_step >= 11.0;
            let is_sheet_seam = out_p <= 26.0 && (cast_shadow || crease_dip);
            if !is_outer_after_gap && !is_sheet_seam {
                continue;
            }
            let score = mag * (1.0 + (macro_step / 20.0).min(1.8));
            if score > best_score {
                best_score = score;
                best_pos = Some((x, y));
            }
        }
        if let Some((bx, by)) = best_pos {
            pts.push(Pt2 {
                x: bx as f32,
                y: by as f32,
            });
        }
    }
    pts
}

/// Candidate Generator B: Multi-threshold macro-step inward ray scan + sheet-seam RANSAC peeling.
fn generate_inward_ransac_candidates(
    f: &EdgeField,
    rng: &mut Mulberry32,
    scanner: bool,
) -> Vec<[Pt2; 4]> {
    let mut out = Vec::new();
    let step_lines: Option<[Vec<Line2D>; 4]> = scanner.then(|| {
        [
            extract_side_lines(f, &scan_sheet_step_points(f, 0), 0, rng),
            extract_side_lines(f, &scan_sheet_step_points(f, 1), 1, rng),
            extract_side_lines(f, &scan_sheet_step_points(f, 2), 2, rng),
            extract_side_lines(f, &scan_sheet_step_points(f, 3), 3, rng),
        ]
    });
    for frac in [0.55f32, 0.34, 0.20] {
        let top_pts = scan_side_boundary_points(f, 0, frac);
        let right_pts = scan_side_boundary_points(f, 1, frac);
        let btm_pts = scan_side_boundary_points(f, 2, frac);
        let left_pts = scan_side_boundary_points(f, 3, frac);

        let mut top_lines = extract_side_lines(f, &top_pts, 0, rng);
        let mut right_lines = extract_side_lines(f, &right_pts, 1, rng);
        let mut btm_lines = extract_side_lines(f, &btm_pts, 2, rng);
        let mut left_lines = extract_side_lines(f, &left_pts, 3, rng);

        if let Some(ref extra) = step_lines {
            for (dst, src) in [
                (&mut top_lines, &extra[0]),
                (&mut right_lines, &extra[1]),
                (&mut btm_lines, &extra[2]),
                (&mut left_lines, &extra[3]),
            ] {
                for &line in src {
                    if dst.len() < 4 {
                        dst.push(line);
                    }
                }
            }
        }

        for &tl in &top_lines {
            for &rl in &right_lines {
                for &bl in &btm_lines {
                    for &ll in &left_lines {
                        if let Some(q) = quad_from_4_lines(tl, rl, bl, ll) {
                            out.push(q);
                        }
                    }
                }
            }
        }
    }
    out
}

fn edge_lies_on_frame_border(p1: Pt2, p2: Pt2, w: f32, h: f32) -> Option<usize> {
    let tx = w * 0.022;
    let ty = h * 0.022;
    if p1.y <= ty && p2.y <= ty {
        Some(0)
    } else if p1.x >= w - tx && p2.x >= w - tx {
        Some(1)
    } else if p1.y >= h - ty && p2.y >= h - ty {
        Some(2)
    } else if p1.x <= tx && p2.x <= tx {
        Some(3)
    } else {
        None
    }
}

/// Evaluates physical boundary support, macro outer-vs-inner step consistency, sheet-over-sheet
/// cast-shadow seams, clutter intrusion rejection, and strict geometric sanity.
fn evaluate_quad_candidate(
    q: &[Pt2; 4],
    f: &EdgeField,
    scanner: bool,
    relaxed: bool,
) -> Option<(ScanQuad, f32)> {
    let wf = f.w as f32;
    let hf = f.h as f32;
    for p in q {
        if !p.x.is_finite()
            || !p.y.is_finite()
            || p.x < -wf * 0.025
            || p.x > wf * 1.025
            || p.y < -hf * 0.025
            || p.y > hf * 1.025
        {
            return None;
        }
    }

    let norm_quad = ScanQuad {
        tl: Pt2 {
            x: (q[0].x / wf).clamp(0.0, 1.0),
            y: (q[0].y / hf).clamp(0.0, 1.0),
        },
        tr: Pt2 {
            x: (q[1].x / wf).clamp(0.0, 1.0),
            y: (q[1].y / hf).clamp(0.0, 1.0),
        },
        br: Pt2 {
            x: (q[2].x / wf).clamp(0.0, 1.0),
            y: (q[2].y / hf).clamp(0.0, 1.0),
        },
        bl: Pt2 {
            x: (q[3].x / wf).clamp(0.0, 1.0),
            y: (q[3].y / hf).clamp(0.0, 1.0),
        },
    };
    if !is_sane_auto_quad_for_dims(&norm_quad, f.w, f.h) {
        return None;
    }

    let clamped_px = [
        Pt2 {
            x: norm_quad.tl.x * wf,
            y: norm_quad.tl.y * hf,
        },
        Pt2 {
            x: norm_quad.tr.x * wf,
            y: norm_quad.tr.y * hf,
        },
        Pt2 {
            x: norm_quad.br.x * wf,
            y: norm_quad.br.y * hf,
        },
        Pt2 {
            x: norm_quad.bl.x * wf,
            y: norm_quad.bl.y * hf,
        },
    ];
    let cx = (clamped_px[0].x + clamped_px[1].x + clamped_px[2].x + clamped_px[3].x) * 0.25;
    let cy = (clamped_px[0].y + clamped_px[1].y + clamped_px[2].y + clamped_px[3].y) * 0.25;

    let mut interior_edges = 0usize;
    let mut weak_edges = 0usize;
    let mut cov_sum = 0.0f32;
    let mut strength_sum = 0.0f32;
    let mut clutter_sum = 0.0f32;
    let samples = 36usize;
    let min_grad = if relaxed {
        (f.grad_mag_ref * 0.20).max(8.0)
    } else {
        (f.grad_mag_ref * 0.28).max(12.0)
    };
    let strong_grad = if relaxed {
        (f.grad_mag_ref * 0.48).max(16.0)
    } else {
        (f.grad_mag_ref * 0.62).max(24.0)
    };
    let seam_min_grad = (f.grad_mag_ref * 0.24).max(10.0);
    let min_step_c = if relaxed { 5.5 } else { 9.0 };
    let strong_step_c = if relaxed { 4.0 } else { 6.5 };

    for e in 0..4 {
        let p1 = clamped_px[e];
        let p2 = clamped_px[(e + 1) % 4];
        if let Some(border_side) = edge_lies_on_frame_border(p1, p2, wf, hf) {
            let max_border_diff = if relaxed { 46.0 } else { 36.0 };
            if f.paper_border_dist >= 20.0
                && color_dist(f.side_border_rgb[border_side], f.paper_rgb) > max_border_diff
            {
                return None;
            }
            continue;
        }

        interior_edges += 1;
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let seg_len = dx.hypot(dy).max(1.0);
        let ux = dx / seg_len;
        let uy = dy / seg_len;
        let mut nx = -uy;
        let mut ny = ux;
        let mx = (p1.x + p2.x) * 0.5;
        let my = (p1.y + p2.y) * 0.5;
        if (mx - cx) * nx + (my - cy) * ny < 0.0 {
            nx = -nx;
            ny = -ny;
        }

        let k_max = if scanner && seg_len >= wf.min(hf) * 0.42 {
            4isize
        } else {
            2isize
        };

        let mut supported = 0usize;
        let mut seam_supported = 0usize;
        let mut seam_energy = 0.0f32;
        let mut slices_paper = 0usize;
        let mut clutter_in = 0usize;
        let mut edge_energy = 0.0f32;

        for s in 0..samples {
            let t = 0.07 + 0.86 * ((s as f32) / ((samples - 1) as f32));
            let sx = p1.x + dx * t;
            let sy = p1.y + dy * t;

            let mut peak_g = 0.0f32;
            let mut best_tan_g = 0.0f32;
            let mut best_center_ny = 255.0f32;
            for k in -k_max..=k_max {
                let px = ((sx + nx * (k as f32)).round() as isize).clamp(1, (f.w as isize) - 2)
                    as usize;
                let py = ((sy + ny * (k as f32)).round() as isize).clamp(1, (f.h as isize) - 2)
                    as usize;
                let idx = py * f.w + px;
                let g_norm = (f.grad_x[idx] * nx + f.grad_y[idx] * ny).abs();
                if g_norm > peak_g {
                    peak_g = g_norm;
                    best_tan_g = (f.grad_x[idx] * ux + f.grad_y[idx] * uy).abs();
                    best_center_ny = f.norm_y[idx];
                }
            }

            let (out_rgb, out_ny) = f.sample_macro_patch(sx, sy, nx, ny);
            let (in_rgb, in_ny) = f.sample_macro_patch(sx, sy, -nx, -ny);
            let (in_near_rgb, in_near_ny) = f.sample_rgb_clamped(sx - nx * 3.5, sy - ny * 3.5);
            let (_, out_near_ny) = f.sample_rgb_clamped(sx + nx * 2.5, sy + ny * 2.5);
            let step_c = color_dist(in_rgb, out_rgb);
            let out_p = chroma_paper_dist(out_rgb, out_ny, f.paper_rgb);
            let in_p = chroma_paper_dist(in_rgb, in_ny, f.paper_rgb);
            let in_near_p = chroma_paper_dist(in_near_rgb, in_near_ny, f.paper_rgb);
            let eff_in_p = if scanner { in_p.min(in_near_p) } else { in_p };

            if out_p < 18.0 && eff_in_p < 18.0 && step_c < (if relaxed { 7.5 } else { 11.0 }) {
                let cast_shadow = in_near_ny - out_near_ny >= 4.5;
                let crease_dip = in_near_ny.min(out_near_ny) - best_center_ny >= 4.5;
                if scanner
                    && peak_g >= seam_min_grad
                    && best_tan_g <= peak_g * 0.52
                    && (cast_shadow || crease_dip)
                {
                    seam_supported += 1;
                    let g_bonus = (peak_g / f.grad_mag_ref.max(18.0)).min(1.3);
                    seam_energy += 0.70 * g_bonus + 0.25;
                } else {
                    slices_paper += 1;
                }
                continue;
            }

            let dir_ok = relaxed || f.paper_border_dist < 14.0 || eff_in_p <= out_p + 6.0;
            if dir_ok
                && peak_g >= min_grad
                && (step_c >= min_step_c || (peak_g >= strong_grad && step_c >= strong_step_c))
            {
                supported += 1;
                let step_bonus = (step_c / 24.0).min(1.4);
                let g_bonus = (peak_g / f.grad_mag_ref.max(18.0)).min(1.4);
                edge_energy += 0.55 * g_bonus + 0.45 * step_bonus;
            } else if scanner && eff_in_p > 32.0 {
                clutter_in += 1;
            }
        }

        if seam_supported > 0 {
            if supported + seam_supported >= (samples * 56) / 100 {
                supported += seam_supported;
                edge_energy += seam_energy;
            } else {
                slices_paper += seam_supported;
            }
        }

        let cov = (supported as f32) / (samples as f32);
        let slice_ratio = (slices_paper as f32) / (samples as f32);
        let clutter_ratio = (clutter_in as f32) / (samples as f32);
        let min_cov = if relaxed {
            0.26
        } else if scanner {
            0.40
        } else {
            0.34
        };
        let soft_min_cov = if relaxed { 0.18 } else { 0.26 };
        let max_slice = if relaxed { 0.48 } else { 0.42 };
        let max_clutter = if relaxed { 0.36 } else { 0.28 };
        if slice_ratio > max_slice || (scanner && clutter_ratio > max_clutter) {
            return None;
        }
        if cov < min_cov {
            // Allow at most 1 partially occluded/shadowed edge (e.g. thumb or cast shadow)
            // as long as it still meets the soft floor and mean coverage across all edges is high.
            if cov >= soft_min_cov && weak_edges == 0 {
                weak_edges += 1;
            } else {
                return None;
            }
        }
        cov_sum += cov;
        clutter_sum += clutter_ratio;
        strength_sum += edge_energy / (samples as f32);
    }

    if interior_edges == 0 {
        return None;
    }

    if scanner && !relaxed {
        let mut empty_corners = 0usize;
        for &(cu, cv) in &[(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let mut corner_paper = 0usize;
            for &du in &[0.045f32, 0.095] {
                for &dv in &[0.045f32, 0.095] {
                    let u = if cu < 0.5 { du } else { 1.0 - du };
                    let v = if cv < 0.5 { dv } else { 1.0 - dv };
                    let p = quad_sample(&norm_quad, u, v);
                    let (rgb, y) = f.sample_rgb_clamped(p.x * wf, p.y * hf);
                    if chroma_paper_dist(rgb, y, f.paper_rgb) < 42.0 {
                        corner_paper += 1;
                    }
                }
            }
            if corner_paper == 0 {
                empty_corners += 1;
            }
        }
        if empty_corners >= 3 || (empty_corners == 2 && clutter_sum / (interior_edges as f32) > 0.14) {
            return None;
        }
    }

    let mean_cov = cov_sum / (interior_edges as f32);
    let mean_strength = strength_sum / (interior_edges as f32);
    let mean_clutter = clutter_sum / (interior_edges as f32);
    let min_mean_cov = if relaxed {
        0.38
    } else if scanner {
        0.54
    } else {
        0.50
    };
    if mean_cov < min_mean_cov {
        return None;
    }

    let area_ratio = polygon_area(&clamped_px) / (wf * hf).max(1.0);
    let ang_score = quad_angles_score(&clamped_px);
    let area_weight = if scanner { 0.06 } else { 0.10 };
    let total_score = mean_cov * 0.45
        + mean_strength * 0.35
        + ang_score * 0.14
        + area_ratio.sqrt() * area_weight
        - if scanner { mean_clutter * 0.30 } else { 0.0 };

    let min_total = if relaxed { 0.34 } else { 0.46 };
    if total_score < min_total {
        return None;
    }
    Some((norm_quad, total_score))
}

/// Snaps each interior edge of a validated quad within `±3 px` normal / `±1.5°` tilt onto the
/// sharpest paper-consistent gradient ridge so corners align tightly with the physical sheet edge
/// without drifting inward onto headers, table lines, or dark borders.
fn refine_quad_to_ridges(
    q: &ScanQuad,
    f: &EdgeField,
    scanner: bool,
    relaxed: bool,
    orig_score: f32,
) -> Option<ScanQuad> {
    let wf = f.w as f32;
    let hf = f.h as f32;
    let pts = [
        Pt2 {
            x: q.tl.x * wf,
            y: q.tl.y * hf,
        },
        Pt2 {
            x: q.tr.x * wf,
            y: q.tr.y * hf,
        },
        Pt2 {
            x: q.br.x * wf,
            y: q.br.y * hf,
        },
        Pt2 {
            x: q.bl.x * wf,
            y: q.bl.y * hf,
        },
    ];
    let cx = (pts[0].x + pts[1].x + pts[2].x + pts[3].x) * 0.25;
    let cy = (pts[0].y + pts[1].y + pts[2].y + pts[3].y) * 0.25;

    let mut refined_lines: [Line2D; 4] = [Line2D {
        a: 0.0,
        b: 1.0,
        c: 0.0,
    }; 4];

    for e in 0..4 {
        let p1 = pts[e];
        let p2 = pts[(e + 1) % 4];
        let base_line = line_from_two_points(p1, p2)?;
        if edge_lies_on_frame_border(p1, p2, wf, hf).is_some() {
            refined_lines[e] = base_line;
            continue;
        }
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let len = dx.hypot(dy).max(1.0);
        let mx = (p1.x + p2.x) * 0.5;
        let my = (p1.y + p2.y) * 0.5;

        let mut best_line = base_line;
        let mut best_resp = -1.0f32;

        for deg in [-1.5f32, -0.75, 0.0, 0.75, 1.5] {
            let rad = deg.to_radians();
            let ux = (dx * rad.cos() - dy * rad.sin()) / len;
            let uy = (dx * rad.sin() + dy * rad.cos()) / len;
            let mut nx = -uy;
            let mut ny = ux;
            if (mx - cx) * nx + (my - cy) * ny < 0.0 {
                nx = -nx;
                ny = -ny;
            }
    let max_off = if relaxed { 4i32 } else { 3i32 };
            for off_i in -max_off..=max_off {
                let off = off_i as f32;
                let cmx = mx + nx * off;
                let cmy = my + ny * off;
                let mut resp = 0.0f32;
                for s in 0..24 {
                    let u_pos = (-0.42 + 0.84 * ((s as f32) / 23.0)) * len;
                    let sx = cmx + ux * u_pos;
                    let sy = cmy + uy * u_pos;
                    let px = (sx.round() as isize).clamp(1, (f.w as isize) - 2) as usize;
                    let py = (sy.round() as isize).clamp(1, (f.h as isize) - 2) as usize;
                    let idx = py * f.w + px;
                    let g = (f.grad_x[idx] * nx + f.grad_y[idx] * ny).abs();
                    let (out_rgb, out_ny) = f.sample_macro_patch(sx, sy, nx, ny);
                    let (in_rgb, in_ny) = f.sample_macro_patch(sx, sy, -nx, -ny);
                    let (out_near, _) = f.sample_rgb_clamped(sx + nx * 2.5, sy + ny * 2.5);
                    let (in_near, _) = f.sample_rgb_clamped(sx - nx * 2.5, sy - ny * 2.5);
                    let step = color_dist(in_rgb, out_rgb).max(color_dist(in_near, out_near));
                    let dir_weight = if f.paper_border_dist >= 14.0 {
                        let out_p = chroma_paper_dist(out_rgb, out_ny, f.paper_rgb);
                        let in_p = chroma_paper_dist(in_rgb, in_ny, f.paper_rgb);
                        if in_p <= out_p + 8.0 {
                            1.0
                        } else {
                            0.20
                        }
                    } else {
                        1.0
                    };
                    resp += g.min(140.0) * (0.4 + 0.6 * (step / 20.0).min(1.5)) * dir_weight;
                }
                let penalty = 1.0 + 0.02 * off * off + 0.025 * deg * deg;
                let score = resp / penalty;
                if score > best_resp {
                    best_resp = score;
                    let la = -uy;
                    let lb = ux;
                    let lc = -(la * cmx + lb * cmy);
                    best_line = Line2D {
                        a: la,
                        b: lb,
                        c: lc,
                    };
                }
            }
        }
        refined_lines[e] = best_line;
    }

    let rq = quad_from_4_lines(
        refined_lines[0],
        refined_lines[1],
        refined_lines[2],
        refined_lines[3],
    )?;
    let (snapped, snapped_score) = evaluate_quad_candidate(&rq, f, scanner, relaxed)?;
    if orig_score > 0.0 && snapped_score < orig_score * 0.94 {
        return None;
    }
    Some(snapped)
}

/// Gently regularizes a quad when 3 edges are well-aligned but 1 edge has a lopsided tilt
/// relative to its opposite edge (common cause of uneven crops on low-contrast edges).
fn regularize_lopsided_quad(
    q: &ScanQuad,
    f: &EdgeField,
    scanner: bool,
    relaxed: bool,
) -> ScanQuad {
    let wf = f.w as f32;
    let hf = f.h as f32;
    let pts = [
        Pt2 { x: q.tl.x * wf, y: q.tl.y * hf },
        Pt2 { x: q.tr.x * wf, y: q.tr.y * hf },
        Pt2 { x: q.br.x * wf, y: q.br.y * hf },
        Pt2 { x: q.bl.x * wf, y: q.bl.y * hf },
    ];
    let Some((_, base_score)) = evaluate_quad_candidate(&pts, f, scanner, relaxed) else {
        return *q;
    };

    // Measure angular discrepancy between opposite edges: (top vs bottom) and (left vs right)
    let edge_angle = |a: Pt2, b: Pt2| (b.y - a.y).atan2(b.x - a.x);
    let ang_diff_deg = |a1: f32, a2: f32| {
        let mut d = (a1 - a2).abs().to_degrees();
        if d > 180.0 {
            d = 360.0 - d;
        }
        if d > 90.0 {
            d = 180.0 - d;
        }
        d
    };
    let h_diff = ang_diff_deg(edge_angle(pts[0], pts[1]), edge_angle(pts[3], pts[2]));
    let v_diff = ang_diff_deg(edge_angle(pts[0], pts[3]), edge_angle(pts[1], pts[2]));
    if h_diff < 3.5 && v_diff < 3.5 {
        return *q;
    }

    let edge_grad_support = |a: Pt2, b: Pt2| -> f32 {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy).max(1.0);
        let nx = -dy / len;
        let ny = dx / len;
        let mut acc = 0.0f32;
        for s in 0..16 {
            let t = 0.1 + 0.8 * (s as f32) / 15.0;
            let px = ((a.x + dx * t).round() as isize).clamp(1, (f.w as isize) - 2) as usize;
            let py = ((a.y + dy * t).round() as isize).clamp(1, (f.h as isize) - 2) as usize;
            let idx = py * f.w + px;
            acc += (f.grad_x[idx] * nx + f.grad_y[idx] * ny).abs();
        }
        acc / 16.0
    };

    let mut lines = [
        match line_from_two_points(pts[0], pts[1]) {
            Some(l) => l,
            None => return *q,
        },
        match line_from_two_points(pts[1], pts[2]) {
            Some(l) => l,
            None => return *q,
        },
        match line_from_two_points(pts[2], pts[3]) {
            Some(l) => l,
            None => return *q,
        },
        match line_from_two_points(pts[3], pts[0]) {
            Some(l) => l,
            None => return *q,
        },
    ];

    let mut modified = false;
    // If top/bottom diverge strongly and one is noticeably weaker, align the weaker edge's slope
    if (3.5..=14.0).contains(&h_diff) {
        let s_top = edge_grad_support(pts[0], pts[1]);
        let s_bot = edge_grad_support(pts[3], pts[2]);
        let (weak_idx, strong_line, mid) = if s_top * 1.20 < s_bot {
            (0usize, lines[2], Pt2 { x: (pts[0].x + pts[1].x) * 0.5, y: (pts[0].y + pts[1].y) * 0.5 })
        } else if s_bot * 1.20 < s_top {
            (2usize, lines[0], Pt2 { x: (pts[2].x + pts[3].x) * 0.5, y: (pts[2].y + pts[3].y) * 0.5 })
        } else {
            (99usize, lines[0], Pt2 { x: 0.0, y: 0.0 })
        };
        if weak_idx < 4 {
            lines[weak_idx] = Line2D {
                a: strong_line.a,
                b: strong_line.b,
                c: -(strong_line.a * mid.x + strong_line.b * mid.y),
            };
            modified = true;
        }
    }
    if (3.5..=14.0).contains(&v_diff) {
        let s_right = edge_grad_support(pts[1], pts[2]);
        let s_left = edge_grad_support(pts[3], pts[0]);
        let (weak_idx, strong_line, mid) = if s_right * 1.20 < s_left {
            (1usize, lines[3], Pt2 { x: (pts[1].x + pts[2].x) * 0.5, y: (pts[1].y + pts[2].y) * 0.5 })
        } else if s_left * 1.20 < s_right {
            (3usize, lines[1], Pt2 { x: (pts[3].x + pts[0].x) * 0.5, y: (pts[3].y + pts[0].y) * 0.5 })
        } else {
            (99usize, lines[1], Pt2 { x: 0.0, y: 0.0 })
        };
        if weak_idx < 4 {
            lines[weak_idx] = Line2D {
                a: strong_line.a,
                b: strong_line.b,
                c: -(strong_line.a * mid.x + strong_line.b * mid.y),
            };
            modified = true;
        }
    }
    if !modified {
        return *q;
    }
    if let Some(cand) = quad_from_4_lines(lines[0], lines[1], lines[2], lines[3]) {
        if let Some((reg_quad, reg_score)) = evaluate_quad_candidate(&cand, f, scanner, relaxed) {
            if reg_score >= base_score * 0.96 {
                return reg_quad;
            }
        }
    }
    *q
}

fn is_effectively_full_frame(q: &ScanQuad) -> bool {
    let corners_near = q.tl.x <= 0.025
        && q.tl.y <= 0.025
        && q.tr.x >= 0.975
        && q.tr.y <= 0.025
        && q.br.x >= 0.975
        && q.br.y >= 0.975
        && q.bl.x <= 0.025
        && q.bl.y >= 0.975;
    if corners_near {
        return true;
    }
    let area = polygon_area(&[q.tl, q.tr, q.br, q.bl]);
    area >= 0.968
}

fn quad_sample(q: &ScanQuad, u: f32, v: f32) -> Pt2 {
    let lx = q.tl.x + (q.bl.x - q.tl.x) * v;
    let ly = q.tl.y + (q.bl.y - q.tl.y) * v;
    let rx = q.tr.x + (q.br.x - q.tr.x) * v;
    let ry = q.tr.y + (q.br.y - q.tr.y) * v;
    Pt2 { x: lx + (rx - lx) * u, y: ly + (ry - ly) * u }
}

fn scanner_paper_support(q: &ScanQuad, field: &EdgeField) -> [f32; 4] {
    let mut hits = [0.0; 4];
    for row in 0..8 {
        for col in 0..8 {
            let u = (col as f32 * 0.103) + 0.1395;
            let v = (row as f32 * 0.103) + 0.1395;
            let p = quad_sample(q, u, v);
            let (rgb, y) = field.sample_rgb_clamped(p.x * field.w as f32, p.y * field.h as f32);
            if chroma_paper_dist(rgb, y, field.paper_rgb) < 38.0 {
                hits[(row / 4) * 2 + col / 4] += 1.0 / 16.0;
            }
        }
    }
    hits
}

fn gutter_fraction(q: &ScanQuad, field: &EdgeField) -> Option<f32> {
    if (q.tl.x <= 0.008 && q.bl.x <= 0.008) || (q.tr.x >= 0.992 && q.br.x >= 0.992) {
        return None;
    }
    let w = field.w as f32;
    let h = field.h as f32;
    let width = ((q.tr.x - q.tl.x) * w).hypot((q.tr.y - q.tl.y) * h)
        + ((q.br.x - q.bl.x) * w).hypot((q.br.y - q.bl.y) * h);
    let height = ((q.bl.x - q.tl.x) * w).hypot((q.bl.y - q.tl.y) * h)
        + ((q.br.x - q.tr.x) * w).hypot((q.br.y - q.tr.y) * h);
    if width < height * 1.12 {
        return None;
    }

    let mut best = None;
    let mut best_score = 0.0f32;
    for column in 30..=50 {
        let u = column as f32 / 80.0;
        let mut hits = [0usize; 4];
        let mut left_paper_rows = 0usize;
        let mut right_paper_rows = 0usize;
        let mut wide_desk_gap = 0usize;
        let mut score = 0.0f32;
        for row in 0..20 {
            let v = 0.08 + 0.84 * (row as f32) / 19.0;
            let sample = |x: f32| {
                let p = quad_sample(q, x, v);
                field.sample_rgb_clamped(p.x * w, p.y * h)
            };
            let p_mid = quad_sample(q, u, v);
            let px = (p_mid.x * w).round().clamp(2.0, w - 3.0) as usize;
            let py = (p_mid.y * h).round().clamp(1.0, h - 2.0) as usize;
            let mut v_crease = 0.0f32;
            for dx in -2isize..=2 {
                let idx = py * field.w + ((px as isize + dx) as usize);
                let gx = field.vert_edge_grad[idx];
                let gy = field.horiz_edge_grad[idx];
                if gy <= gx * 0.60 {
                    v_crease = v_crease.max(gx);
                }
            }

            let (center_rgb, center_y) = sample(u);
            let (ln_rgb, ln_y) = sample(u - 0.045);
            let (lm_rgb, lm_y) = sample(u - 0.085);
            let (rn_rgb, rn_y) = sample(u + 0.045);
            let (rm_rgb, rm_y) = sample(u + 0.085);

            let left_d = chroma_paper_dist(ln_rgb, ln_y, field.paper_rgb)
                .min(chroma_paper_dist(lm_rgb, lm_y, field.paper_rgb));
            let right_d = chroma_paper_dist(rn_rgb, rn_y, field.paper_rgb)
                .min(chroma_paper_dist(rm_rgb, rm_y, field.paper_rgb));
            let center_d = chroma_paper_dist(center_rgb, center_y, field.paper_rgb);

            if center_d > 34.0
                && chroma_paper_dist(ln_rgb, ln_y, field.paper_rgb) > 34.0
                && chroma_paper_dist(rn_rgb, rn_y, field.paper_rgb) > 34.0
            {
                wide_desk_gap += 1;
                continue;
            }

            let left_is_paper = left_d < 32.0;
            let right_is_paper = right_d < 32.0;
            if left_is_paper {
                left_paper_rows += 1;
            }
            if right_is_paper {
                right_paper_rows += 1;
            }

            let left_y = ln_y.max(lm_y);
            let right_y = rn_y.max(rm_y);
            let dip_both = left_y.min(right_y) - center_y;
            let dip_any = left_y.max(right_y) - center_y;

            let paper_gutter = left_is_paper && right_is_paper && (dip_both >= 7.5 || v_crease >= 11.0);
            let figure_spine =
                (left_is_paper || right_is_paper) && v_crease >= 13.5 && dip_any >= 6.0;
            if paper_gutter || figure_spine {
                hits[row / 5] += 1;
                score += dip_any.clamp(4.0, 32.0) + v_crease.min(28.0) * 0.35;
            }
        }

        let total_hits: usize = hits.iter().sum();
        if wide_desk_gap < 8
            && total_hits >= 13
            && hits.iter().all(|&n| n >= 2)
            && left_paper_rows >= 5
            && right_paper_rows >= 5
            && left_paper_rows + right_paper_rows >= 20
            && score > best_score
        {
            best = Some(u);
            best_score = score;
        }
    }
    best
}

/// Detects an off-center vertical notebook spine/gutter (e.g. a narrow 10%–35% sliver of the
/// adjacent page next to the main page) and trims the quad to keep only the dominant single page.
fn trim_partial_adjacent_page(q: &ScanQuad, field: &EdgeField) -> Option<ScanQuad> {
    trim_partial_adjacent_page_side(q, field, true, true)
}

fn trim_partial_adjacent_page_side(
    q: &ScanQuad,
    field: &EdgeField,
    allow_left: bool,
    allow_right: bool,
) -> Option<ScanQuad> {
    let w = field.w as f32;
    let h = field.h as f32;
    let mut best: Option<(f32, f32)> = None;

    for column in (8..=28).chain(52..=72) {
        if (column <= 28 && !allow_left) || (column >= 52 && !allow_right) {
            continue;
        }
        let u = column as f32 / 80.0;
        let mut hits = [0usize; 4];
        let mut left_paper_rows = 0usize;
        let mut right_paper_rows = 0usize;
        let mut wide_desk_gap = 0usize;
        let mut score = 0.0f32;

        for row in 0..20 {
            let v = 0.08 + 0.84 * (row as f32) / 19.0;
            let sample = |x: f32| {
                let p = quad_sample(q, x.clamp(0.0, 1.0), v);
                field.sample_rgb_clamped(p.x * w, p.y * h)
            };
            let p_mid = quad_sample(q, u, v);
            let px = (p_mid.x * w).round().clamp(2.0, w - 3.0) as usize;
            let py = (p_mid.y * h).round().clamp(1.0, h - 2.0) as usize;
            let mut v_crease = 0.0f32;
            for dx in -2isize..=2 {
                let idx = py * field.w + ((px as isize + dx) as usize);
                let gx = field.vert_edge_grad[idx];
                let gy = field.horiz_edge_grad[idx];
                if gy <= gx * 0.58 {
                    v_crease = v_crease.max(gx);
                }
            }

            let off_near = 0.038f32.min(u * 0.45).min((1.0 - u) * 0.45).max(0.015);
            let off_far = 0.075f32.min(u * 0.80).min((1.0 - u) * 0.80).max(off_near + 0.015);
            let (center_rgb, center_y) = sample(u);
            let (ln_rgb, ln_y) = sample(u - off_near);
            let (lm_rgb, lm_y) = sample(u - off_far);
            let (rn_rgb, rn_y) = sample(u + off_near);
            let (rm_rgb, rm_y) = sample(u + off_far);

            let left_d = chroma_paper_dist(ln_rgb, ln_y, field.paper_rgb)
                .min(chroma_paper_dist(lm_rgb, lm_y, field.paper_rgb));
            let right_d = chroma_paper_dist(rn_rgb, rn_y, field.paper_rgb)
                .min(chroma_paper_dist(rm_rgb, rm_y, field.paper_rgb));
            let center_d = chroma_paper_dist(center_rgb, center_y, field.paper_rgb);

            if center_d > 38.0
                && chroma_paper_dist(ln_rgb, ln_y, field.paper_rgb) > 38.0
                && chroma_paper_dist(rn_rgb, rn_y, field.paper_rgb) > 38.0
            {
                wide_desk_gap += 1;
                continue;
            }

            let left_is_paper = left_d < 34.0;
            let right_is_paper = right_d < 34.0;
            if left_is_paper {
                left_paper_rows += 1;
            }
            if right_is_paper {
                right_paper_rows += 1;
            }

            let left_y = ln_y.max(lm_y);
            let right_y = rn_y.max(rm_y);
            let dip_both = left_y.min(right_y) - center_y;
            let dip_any = left_y.max(right_y) - center_y;

            let strong_spine = left_is_paper
                && right_is_paper
                && (v_crease >= 13.0 || (dip_both >= 9.0 && v_crease >= 8.5));
            if strong_spine {
                hits[row / 5] += 1;
                score += dip_any.clamp(4.0, 32.0) + v_crease.min(30.0) * 0.45;
            }
        }

        let total_hits: usize = hits.iter().sum();
        let covered_quartiles = hits.iter().filter(|&&n| n >= 2).count();
        if wide_desk_gap < 6
            && total_hits >= 13
            && covered_quartiles >= 3
            && left_paper_rows >= 8
            && right_paper_rows >= 8
            && left_paper_rows + right_paper_rows >= 22
            && best.map(|(_, bs)| score > bs).unwrap_or(true)
        {
            best = Some((u, score));
        }
    }

    let (u, _) = best?;
    let trimmed = if u < 0.5 {
        let cut = (u + 0.006).min(0.42);
        let top = Pt2 {
            x: q.tl.x + (q.tr.x - q.tl.x) * cut,
            y: q.tl.y + (q.tr.y - q.tl.y) * cut,
        };
        let btm = Pt2 {
            x: q.bl.x + (q.br.x - q.bl.x) * cut,
            y: q.bl.y + (q.br.y - q.bl.y) * cut,
        };
        ScanQuad {
            tl: top,
            tr: q.tr,
            br: q.br,
            bl: btm,
        }
    } else {
        let cut = (u - 0.006).max(0.58);
        let top = Pt2 {
            x: q.tl.x + (q.tr.x - q.tl.x) * cut,
            y: q.tl.y + (q.tr.y - q.tl.y) * cut,
        };
        let btm = Pt2 {
            x: q.bl.x + (q.br.x - q.bl.x) * cut,
            y: q.bl.y + (q.br.y - q.bl.y) * cut,
        };
        ScanQuad {
            tl: q.tl,
            tr: top,
            br: btm,
            bl: q.bl,
        }
    };
    is_sane_auto_quad_for_dims(&trimmed, field.w, field.h).then_some(trimmed)
}

/// Conservative 1D border-margin projection fallback when Sobel/RANSAC corners are too soft
/// (e.g., low-contrast paper on light desk or blurred borders), while never cropping already-full-bleed pages.
fn detect_border_margin_fallback(f: &EdgeField) -> Option<ScanQuad> {
    if f.paper_border_dist < 10.0 || f.w < 32 || f.h < 32 {
        return None;
    }
    let wf = f.w as f32;
    let hf = f.h as f32;
    let max_x_in = ((wf * 0.32).round() as usize).min(f.w / 3);
    let max_y_in = ((hf * 0.32).round() as usize).min(f.h / 3);

    let row_paper_frac = |y: usize, border_rgb: [f32; 3]| -> f32 {
        let mut paper = 0usize;
        let mut total = 0usize;
        let x0 = f.w / 6;
        let x1 = (f.w * 5) / 6;
        for x in (x0..x1).step_by(3) {
            let idx = y * f.w + x;
            let rgb = [f.sm_r[idx], f.sm_g[idx], f.sm_b[idx]];
            let dp = chroma_paper_dist(rgb, f.norm_y[idx], f.paper_rgb);
            let db = color_dist(rgb, border_rgb);
            if dp + 3.0 < db {
                paper += 1;
            }
            total += 1;
        }
        (paper as f32) / (total.max(1) as f32)
    };
    let col_paper_frac = |x: usize, border_rgb: [f32; 3]| -> f32 {
        let mut paper = 0usize;
        let mut total = 0usize;
        let y0 = f.h / 6;
        let y1 = (f.h * 5) / 6;
        for y in (y0..y1).step_by(3) {
            let idx = y * f.w + x;
            let rgb = [f.sm_r[idx], f.sm_g[idx], f.sm_b[idx]];
            let dp = chroma_paper_dist(rgb, f.norm_y[idx], f.paper_rgb);
            let db = color_dist(rgb, border_rgb);
            if dp + 3.0 < db {
                paper += 1;
            }
            total += 1;
        }
        (paper as f32) / (total.max(1) as f32)
    };

    let mut top = 0usize;
    if color_dist(f.side_border_rgb[0], f.paper_rgb) >= 12.0 {
        for y in 0..max_y_in {
            if row_paper_frac(y, f.side_border_rgb[0]) >= 0.58 {
                top = y;
                break;
            }
        }
    }
    let mut bottom = f.h - 1;
    if color_dist(f.side_border_rgb[2], f.paper_rgb) >= 12.0 {
        for d in 0..max_y_in {
            let y = f.h - 1 - d;
            if row_paper_frac(y, f.side_border_rgb[2]) >= 0.58 {
                bottom = y;
                break;
            }
        }
    }
    let mut left = 0usize;
    if color_dist(f.side_border_rgb[3], f.paper_rgb) >= 12.0 {
        for x in 0..max_x_in {
            if col_paper_frac(x, f.side_border_rgb[3]) >= 0.58 {
                left = x;
                break;
            }
        }
    }
    let mut right = f.w - 1;
    if color_dist(f.side_border_rgb[1], f.paper_rgb) >= 12.0 {
        for d in 0..max_x_in {
            let x = f.w - 1 - d;
            if col_paper_frac(x, f.side_border_rgb[1]) >= 0.58 {
                right = x;
                break;
            }
        }
    }

    let insets = [
        (top as f32) / hf,
        ((f.w - 1 - right) as f32) / wf,
        ((f.h - 1 - bottom) as f32) / hf,
        (left as f32) / wf,
    ];
    let distinct_sides = insets.iter().filter(|&&m| (0.025..=0.31).contains(&m)).count();
    if distinct_sides < 2 {
        return None;
    }

    let max_x = (f.w.saturating_sub(1).max(1)) as f32;
    let max_y = (f.h.saturating_sub(1).max(1)) as f32;
    let q = ScanQuad {
        tl: Pt2 { x: (left as f32) / max_x, y: (top as f32) / max_y },
        tr: Pt2 { x: (right as f32) / max_x, y: (top as f32) / max_y },
        br: Pt2 { x: (right as f32) / max_x, y: (bottom as f32) / max_y },
        bl: Pt2 { x: (left as f32) / max_x, y: (bottom as f32) / max_y },
    };
    if !is_sane_auto_quad_for_dims(&q, f.w, f.h) || is_effectively_full_frame(&q) {
        return None;
    }
    let support = scanner_paper_support(&q, f);
    let mean = support.iter().sum::<f32>() * 0.25;
    if mean < 0.45 {
        return None;
    }
    Some(q)
}

pub fn detect_scanner_crop_rgba(rgba: &[u8], w: usize, h: usize) -> DetectedDocumentSpread {
    detect_document_quad(rgba, w, h, true, false)
}

pub fn detect_camera_crop_rgba(rgba: &[u8], w: usize, h: usize) -> DetectedDocumentSpread {
    detect_document_quad(rgba, w, h, true, true)
}

fn point_in_quad(q: &ScanQuad, x: f32, y: f32) -> bool {
    let pts = [q.tl, q.tr, q.br, q.bl];
    let mut pos = 0usize;
    let mut neg = 0usize;
    for i in 0..4 {
        let a = pts[i];
        let b = pts[(i + 1) % 4];
        let cross = (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
        if cross > 1e-6 {
            pos += 1;
        } else if cross < -1e-6 {
            neg += 1;
        }
    }
    pos == 0 || neg == 0
}

fn collect_interior_paper_ink_points(f: &EdgeField) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    if f.w < 24 || f.h < 24 {
        return pts;
    }
    let wf = f.w as f32;
    let hf = f.h as f32;
    let mx = ((wf * 0.04).round() as usize).max(6);
    let my = ((hf * 0.04).round() as usize).max(6);
    let step = ((f.w.min(f.h) / 140).max(2)).min(4);
    let off = 5usize;
    let y0 = my.max(off);
    let y1 = f.h.saturating_sub(my.max(off));
    let x0 = mx.max(off);
    let x1 = f.w.saturating_sub(mx.max(off));

    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let idx = y * f.w + x;
            let yc = 0.299 * f.sm_r[idx] + 0.587 * f.sm_g[idx] + 0.114 * f.sm_b[idx];
            let mut best_ny = 0.0f32;
            let mut best_n_idx = idx;
            for n_idx in [
                y * f.w + (x - off),
                y * f.w + (x + off),
                (y - off) * f.w + x,
                (y + off) * f.w + x,
            ] {
                let yn = 0.299 * f.sm_r[n_idx] + 0.587 * f.sm_g[n_idx] + 0.114 * f.sm_b[n_idx];
                if yn > best_ny {
                    best_ny = yn;
                    best_n_idx = n_idx;
                }
            }
            let min_drop = (best_ny * 0.11).clamp(9.0, 18.0);
            if best_ny - yc < min_drop {
                continue;
            }
            // A dark desk next to a bright sheet is not ink on the sheet.
            let opposite = 2 * idx - best_n_idx;
            let rgb = [f.sm_r[opposite], f.sm_g[opposite], f.sm_b[opposite]];
            let opposite_y = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
            if opposite_y - yc < min_drop
                || chroma_paper_dist(rgb, f.norm_y[opposite], f.paper_rgb) >= 52.0
            {
                continue;
            }
            let n_rgb = [f.sm_r[best_n_idx], f.sm_g[best_n_idx], f.sm_b[best_n_idx]];
            if chroma_paper_dist(n_rgb, f.norm_y[best_n_idx], f.paper_rgb) < 52.0 {
                pts.push(((x as f32) / wf, (y as f32) / hf));
            }
        }
    }
    pts
}

fn detect_document_quad(
    rgba: &[u8],
    w: usize,
    h: usize,
    require_gutter: bool,
    camera_capture: bool,
) -> DetectedDocumentSpread {
    let fallback_spread = DetectedDocumentSpread {
        full_quad: FULL_IMAGE_QUAD,
        is_two_page: false,
        side_a_quad: None,
        side_b_quad: None,
        single_quad: None,
        confident: false,
    };
    if w < 24 || h < 24 || rgba.len() < w * h * 4 {
        return fallback_spread;
    }

    let downsampled = downsample_rgba_max_edge(rgba, w, h, MAX_DETECT_DIM);
    let (work_rgba, ww, wh) = match &downsampled {
        Some((buf, nw, nh)) => (buf.as_slice(), *nw, *nh),
        None => (rgba, w, h),
    };

    let field = EdgeField::from_rgba(work_rgba, ww, wh);
    let ink_pts = if require_gutter {
        collect_interior_paper_ink_points(&field)
    } else {
        Vec::new()
    };
    let mut rng = Mulberry32::new();

    let mut spread_only = Vec::new();
    let mut candidates = generate_segmentation_candidates(&field, &mut rng, require_gutter, &mut spread_only);
    candidates.extend(generate_border_saliency_candidates(&field, &mut rng, require_gutter));
    candidates.extend(generate_inward_ransac_candidates(&field, &mut rng, require_gutter));

    let evaluate_pass = |relaxed: bool| {
        let mut best: Option<(ScanQuad, f32, f32)> = None;
        let mut best_spread: Option<(ScanQuad, f32, f32)> = None;
        for (cand, paired) in candidates.iter().map(|q| (q, false)).chain(spread_only.iter().map(|q| (q, true))) {
            let Some((quad, score)) = evaluate_quad_candidate(cand, &field, require_gutter, relaxed) else {
                continue;
            };
            let mut rank = score;
            if require_gutter {
                if is_effectively_full_frame(&quad) {
                    continue;
                }
                let support = scanner_paper_support(&quad, &field);
                let mean = support.iter().sum::<f32>() * 0.25;
                let strong_quads = support.iter().filter(|&&frac| frac >= 0.30).count();
                let min_mean = if relaxed { 0.34 } else { 0.42 };
                let min_quads = if relaxed { 2 } else { 3 };
                if mean < min_mean || strong_quads < min_quads {
                    continue;
                }
                let center = quad_sample(&quad, 0.5, 0.5);
                let distance = (center.x - 0.5).hypot(center.y - 0.5);
                let area = polygon_area(&[quad.tl, quad.tr, quad.br, quad.bl]);
                let q_w = ((quad.tr.x - quad.tl.x).hypot(quad.tr.y - quad.tl.y)
                    + (quad.br.x - quad.bl.x).hypot(quad.br.y - quad.bl.y))
                    * 0.5;
                let q_h = ((quad.bl.x - quad.tl.x).hypot(quad.bl.y - quad.tl.y)
                    + (quad.br.x - quad.tr.x).hypot(quad.br.y - quad.tr.y))
                    * 0.5;
                // Reject tiny flat bright sub-strips (e.g. a sunlit band at the top of a shadowed
                // page) that cut off the rest of the page.
                if area < 0.22 && (q_h < 0.32 || q_w < 0.32 || q_h < q_w * 0.45 || q_w < q_h * 0.35) {
                    continue;
                }
                // Universal content-preservation guard: never crop a document down to an almost
                // blank sunlit/margin sub-region while discarding the majority of its writing/ink.
                let ink_frac = if ink_pts.len() >= 25 {
                    let inside = ink_pts
                        .iter()
                        .filter(|&&(u, v)| point_in_quad(&quad, u, v))
                        .count();
                    let frac = (inside as f32) / (ink_pts.len() as f32);
                    if area < 0.72 && frac < 0.35 {
                        continue;
                    }
                    frac
                } else {
                    1.0
                };
                rank += 0.20 * mean + 0.16 * area.min(0.85) + 0.28 * ink_frac - 0.36 * distance;
                if !relaxed && score >= 0.56 && best_spread.map(|(_, bs, _)| rank > bs).unwrap_or(true) {
                    if let Some(gutter) = gutter_fraction(&quad, &field) {
                        best_spread = Some((quad, rank, gutter));
                    }
                }
                // Do not pick a multi-page spread as the single-page target when isolating 1 page
                if !paired && gutter_fraction(&quad, &field).is_none() && best.map(|(_, _, br)| rank > br).unwrap_or(true) {
                    best = Some((quad, score, rank));
                }
            } else if !paired && best.map(|(_, _, br)| rank > br).unwrap_or(true) {
                best = Some((quad, score, rank));
            }
        }
        (best, best_spread)
    };

    let (mut best, mut best_spread) = evaluate_pass(false);
    let mut used_relaxed = false;
    if best.is_none() && best_spread.is_none() {
        let (rb, rbs) = evaluate_pass(true);
        best = rb;
        best_spread = rbs;
        used_relaxed = true;
    }

    let refined_single = best.map(|(quad, score, _)| {
        let snapped = refine_quad_to_ridges(&quad, &field, require_gutter, used_relaxed, score)
            .filter(|rq| !require_gutter || !is_effectively_full_frame(rq))
            .unwrap_or(quad);
        regularize_lopsided_quad(&snapped, &field, require_gutter, used_relaxed)
    });

    let preserves_content = |q: &ScanQuad| -> bool {
        if !require_gutter || ink_pts.len() < 25 {
            return true;
        }
        let area = polygon_area(&[q.tl, q.tr, q.br, q.bl]);
        if area >= 0.72 {
            return true;
        }
        let inside = ink_pts
            .iter()
            .filter(|&&(u, v)| point_in_quad(q, u, v))
            .count();
        let frac = (inside as f32) / (ink_pts.len() as f32);
        frac >= 0.52
    };

    let general_fallback = || {
        // Recover valid 4-edge document quads (both camera captures and uploaded photos) that
        // narrowly missed spread/gutter heuristics while strictly enforcing non-border edges,
        // geometric sanity, paper support, and content/ink preservation.
        let min_quad_support = if camera_capture { 0.30 } else { 0.34 };
        let quad = candidates
            .iter()
            .filter(|cand| {
                (0..4).all(|i| {
                    edge_lies_on_frame_border(cand[i], cand[(i + 1) % 4], ww as f32, wh as f32)
                        .is_none()
                })
            })
            .filter_map(|cand| evaluate_quad_candidate(cand, &field, false, false))
            .filter(|(q, score)| {
                !is_effectively_full_frame(q)
                    && (camera_capture || *score >= 0.50)
                    && scanner_paper_support(q, &field)
                        .iter()
                        .filter(|&&support| support >= min_quad_support)
                        .count()
                        >= if camera_capture { 4 } else { 3 }
                    && preserves_content(q)
            })
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(q, score)| {
                let snapped = refine_quad_to_ridges(&q, &field, false, false, score)
                    .filter(|rq| !is_effectively_full_frame(rq) && preserves_content(rq))
                    .unwrap_or(q);
                regularize_lopsided_quad(&snapped, &field, false, false)
            })
            .filter(|q| {
                is_sane_auto_quad_for_dims(q, ww, wh)
                    && !is_effectively_full_frame(q)
                    && preserves_content(q)
            });
        match quad {
            Some(q) => DetectedDocumentSpread {
                full_quad: q,
                single_quad: Some(q),
                confident: true,
                ..fallback_spread.clone()
            },
            None => fallback_spread.clone(),
        }
    };

    let (selected, score, gutter) = match (best, best_spread) {
        (single, Some((quad, rank, gutter)))
            if single.map(|(_, _, br)| rank + 0.14 >= br).unwrap_or(true) =>
        {
            (quad, 0.0, Some(gutter))
        }
        (Some((quad, score, _)), _) => (quad, score, None),
        _ => {
            let base = detect_border_margin_fallback(&field)
                .filter(|q| preserves_content(q))
                .unwrap_or(FULL_IMAGE_QUAD);
            let trimmed = trim_partial_adjacent_page(&base, &field)
                .filter(|q| preserves_content(q));
            if let Some(t) = trimmed {
                return DetectedDocumentSpread {
                    full_quad: t,
                    is_two_page: false,
                    side_a_quad: None,
                    side_b_quad: None,
                    single_quad: Some(t),
                    confident: true,
                };
            }
            if !is_effectively_full_frame(&base) {
                return DetectedDocumentSpread {
                    full_quad: base,
                    is_two_page: false,
                    side_a_quad: None,
                    side_b_quad: None,
                    single_quad: Some(base),
                    confident: true,
                };
            }
            return general_fallback();
        }
    };
    let snapped = refine_quad_to_ridges(&selected, &field, require_gutter, used_relaxed, score)
        .filter(|quad| !require_gutter || !is_effectively_full_frame(quad))
        .unwrap_or(selected);
    let mut full_quad = regularize_lopsided_quad(&snapped, &field, require_gutter, used_relaxed);
    if !preserves_content(&full_quad) {
        return general_fallback();
    }
    let mut gutter = gutter;
    if gutter.is_none() {
        if let Some(trimmed) = trim_partial_adjacent_page(&full_quad, &field)
            .filter(|q| preserves_content(q))
        {
            full_quad = trimmed;
        }
    } else if let Some(g) = gutter {
        if let Some(trimmed) =
            trim_partial_adjacent_page_side(&full_quad, &field, g > 0.5, g < 0.5)
        {
            if let Some(trimmed_gutter) = gutter_fraction(&trimmed, &field) {
                full_quad = trimmed;
                gutter = Some(trimmed_gutter);
            }
        }
    }
    if is_effectively_full_frame(&full_quad) {
        if let Some(trimmed) = trim_partial_adjacent_page(&FULL_IMAGE_QUAD, &field) {
            return DetectedDocumentSpread {
                full_quad: trimmed,
                is_two_page: false,
                side_a_quad: None,
                side_b_quad: None,
                single_quad: Some(trimmed),
                confident: true,
            };
        }
        return general_fallback();
    }

    let wf = ww as f32;
    let hf = wh as f32;
    let qw = (((full_quad.tr.x - full_quad.tl.x) * wf)
        .hypot((full_quad.tr.y - full_quad.tl.y) * hf)
        + ((full_quad.br.x - full_quad.bl.x) * wf).hypot((full_quad.br.y - full_quad.bl.y) * hf))
        * 0.5;
    let qh = (((full_quad.bl.x - full_quad.tl.x) * wf)
        .hypot((full_quad.bl.y - full_quad.tl.y) * hf)
        + ((full_quad.br.x - full_quad.tr.x) * wf).hypot((full_quad.br.y - full_quad.tr.y) * hf))
        * 0.5;
    let gutter = if require_gutter {
        gutter
    } else {
        (score >= 0.68 && qw >= qh * 1.25).then_some(0.5)
    };
    let (side_a_quad, side_b_quad) = if let Some(u) = gutter {
        let mid_top = Pt2 {
            x: full_quad.tl.x + (full_quad.tr.x - full_quad.tl.x) * u,
            y: full_quad.tl.y + (full_quad.tr.y - full_quad.tl.y) * u,
        };
        let mid_btm = Pt2 {
            x: full_quad.bl.x + (full_quad.br.x - full_quad.bl.x) * u,
            y: full_quad.bl.y + (full_quad.br.y - full_quad.bl.y) * u,
        };
        (
            Some(ScanQuad {
                tl: full_quad.tl,
                tr: mid_top,
                br: mid_btm,
                bl: full_quad.bl,
            }),
            Some(ScanQuad {
                tl: mid_top,
                tr: full_quad.tr,
                br: full_quad.br,
                bl: mid_btm,
            }),
        )
    } else {
        (None, None)
    };

    let single_quad = if gutter.is_some() {
        let half_area = side_a_quad
            .map(|q| polygon_area(&[q.tl, q.tr, q.br, q.bl]))
            .unwrap_or(0.0)
            .max(
                side_b_quad
                    .map(|q| polygon_area(&[q.tl, q.tr, q.br, q.bl]))
                    .unwrap_or(0.0),
            );
        let full_min_x = full_quad.tl.x.min(full_quad.bl.x) - 0.03;
        let full_max_x = full_quad.tr.x.max(full_quad.br.x) + 0.03;
        let full_min_y = full_quad.tl.y.min(full_quad.tr.y) - 0.03;
        let full_max_y = full_quad.bl.y.max(full_quad.br.y) + 0.03;
        // Never allow a tiny sub-strip or an out-of-spread `refined_single` to override a full detected spread page.
        let valid_single = refined_single.filter(|q| {
            let a = polygon_area(&[q.tl, q.tr, q.br, q.bl]);
            let pts = [q.tl, q.tr, q.br, q.bl];
            let within_spread = pts.iter().all(|p| {
                p.x >= full_min_x && p.x <= full_max_x && p.y >= full_min_y && p.y <= full_max_y
            });
            a >= half_area * 0.55 && within_spread
        });
        valid_single.or(side_b_quad).or(side_a_quad)
    } else {
        Some(full_quad)
    };

    DetectedDocumentSpread {
        full_quad,
        is_two_page: gutter.is_some(),
        side_a_quad,
        side_b_quad,
        single_quad,
        confident: true,
    }
}
