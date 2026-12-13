//! Pure-Rust SVG, PNG, PDF, and JSON export/download helpers for the Whiteboard.

use super::geometry::rotated_aabb;
use super::renderer::{
    freehand_to_svg_element, render_elements_for_export, render_page_for_export,
    resolve_theme_stroke,
};
use pdf_studio_core::whiteboard::{
    ArrowRouting, Arrowhead, ElementKind, NotebookWorkspace, StrokeStyle, TextAlign,
    WhiteboardElement, WhiteboardPage,
};
use pdf_studio_export::pdf_writer::{build_pdf_from_pages, PdfBookmark, PdfImagePage};
use pdf_studio_export::zip_writer::ZipBuilder;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::JsCast;
use web_sys::{
    Blob, BlobPropertyBag, CanvasRenderingContext2d, HtmlAnchorElement, HtmlCanvasElement, Url,
};

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn export_page_to_svg(page: &WhiteboardPage, is_dark: bool) -> String {
    export_elements_to_svg(page, None, is_dark)
}

pub fn export_selection_to_svg(
    page: &WhiteboardPage,
    selected_ids: &HashSet<String>,
    is_dark: bool,
) -> String {
    if selected_ids.is_empty() {
        export_elements_to_svg(page, None, is_dark)
    } else {
        export_elements_to_svg(page, Some(selected_ids), is_dark)
    }
}

fn export_elements_to_svg(
    page: &WhiteboardPage,
    selected_ids: Option<&HashSet<String>>,
    is_dark: bool,
) -> String {
    let subset: Vec<&WhiteboardElement> = match selected_ids {
        Some(sel) if !sel.is_empty() => page
            .elements
            .iter()
            .filter(|el| sel.contains(&el.id))
            .collect(),
        _ => page.elements.iter().collect(),
    };
    let is_selection = selected_ids.is_some_and(|s| !s.is_empty()) && !subset.is_empty();
    let pad = if is_selection { 24.0 } else { 40.0 };
    let (min_x, min_y, max_x, max_y) = if subset.is_empty() {
        (0.0, 0.0, 800.0, 600.0)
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
        (x1 - pad, y1 - pad, x2 + pad, y2 + pad)
    };
    let min_dim = if is_selection { 16.0 } else { 200.0 };
    let w = (max_x - min_x).max(min_dim);
    let h = (max_y - min_y).max(min_dim);
    let bg = match (page.background_color.as_deref(), is_dark) {
        (Some(c), false) if !c.is_empty() => c,
        (Some("#ffffff" | "#FFFFFF" | "#f8f9fa" | "#fafaf9"), true) => "#000000",
        (Some(c), true) if !c.is_empty() => c,
        (_, true) => "#000000",
        (_, false) => "#ffffff",
    };

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{min_x:.1} {min_y:.1} {w:.1} {h:.1}\" width=\"{w:.0}\" height=\"{h:.0}\">\n<rect x=\"{min_x:.1}\" y=\"{min_y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"{bg}\"/>\n"
    );

    let mut ordered = subset;
    ordered.sort_by_key(|e| e.z_index);

    for el in ordered {
        let stroke = resolve_theme_stroke(&el.style.stroke_color, is_dark);
        let fill = if el.style.fill_color == "transparent" {
            "none".to_string()
        } else {
            el.style.fill_color.clone()
        };
        let sw = el.style.stroke_width.max(1.0);
        let dash = match el.style.stroke_style {
            StrokeStyle::Solid => String::new(),
            StrokeStyle::Dashed => format!(
                " stroke-dasharray=\"{:.1} {:.1}\"",
                (sw * 4.0).max(8.0),
                (sw * 3.0).max(6.0)
            ),
            StrokeStyle::Dotted => format!(
                " stroke-dasharray=\"{:.1} {:.1}\"",
                (sw * 0.15).max(0.5),
                (sw * 2.2).max(6.0)
            ),
        };
        let (cx, cy) = el.center();
        let rot = if el.angle.abs() > 1e-4 {
            format!(
                " transform=\"rotate({:.2} {cx:.1} {cy:.1})\"",
                el.angle.to_degrees()
            )
        } else {
            String::new()
        };
        let opacity = el.style.opacity.clamp(0.05, 1.0);
        let (x1, y1, x2, y2) = el.bounds();
        let ew = (x2 - x1).max(1.0);
        let eh = (y2 - y1).max(1.0);

        match &el.kind {
            ElementKind::Rectangle => {
                let r = el.style.roundness.min(ew * 0.5).min(eh * 0.5).max(0.0);
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"{r:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw:.1}\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
                ));
            }
            ElementKind::Diamond => {
                let mx = (x1 + x2) * 0.5;
                let my = (y1 + y2) * 0.5;
                out.push_str(&format!(
                    "<polygon points=\"{mx:.1},{y1:.1} {x2:.1},{my:.1} {mx:.1},{y2:.1} {x1:.1},{my:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw:.1}\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
                ));
            }
            ElementKind::Ellipse => {
                let rx = ew * 0.5;
                let ry = eh * 0.5;
                out.push_str(&format!(
                    "<ellipse cx=\"{cx:.1}\" cy=\"{cy:.1}\" rx=\"{rx:.1}\" ry=\"{ry:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw:.1}\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
                ));
            }
            ElementKind::Line { points } => {
                let pts: String = points
                    .iter()
                    .map(|p| format!("{:.2},{:.2}", el.x + p[0], el.y + p[1]))
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push_str(&format!(
                    "<polyline points=\"{pts}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
                ));
            }
            ElementKind::Freehand { points, pressures } => {
                out.push_str(&freehand_to_svg_element(
                    el, points, pressures, &stroke, opacity, &dash, &rot,
                ));
            }
            ElementKind::Arrow {
                points,
                routing,
                start_head,
                end_head,
                ..
            } => {
                if points.len() >= 2 {
                    let p0 = (el.x + points[0][0], el.y + points[0][1]);
                    let pl = (
                        el.x + points[points.len() - 1][0],
                        el.y + points[points.len() - 1][1],
                    );
                    let (d, start_angle, end_angle) = match routing {
                        ArrowRouting::Straight => {
                            let d = points
                                .iter()
                                .enumerate()
                                .map(|(i, p)| {
                                    format!(
                                        "{}{:.2} {:.2}",
                                        if i == 0 { "M" } else { " L" },
                                        el.x + p[0],
                                        el.y + p[1]
                                    )
                                })
                                .collect::<String>();
                            let p1 = (el.x + points[1][0], el.y + points[1][1]);
                            let prev = (
                                el.x + points[points.len() - 2][0],
                                el.y + points[points.len() - 2][1],
                            );
                            (
                                d,
                                (p1.1 - p0.1).atan2(p1.0 - p0.0),
                                (pl.1 - prev.1).atan2(pl.0 - prev.0),
                            )
                        }
                        ArrowRouting::Curved => {
                            let (mx, my) = if points.len() >= 3 {
                                let pm = (el.x + points[1][0], el.y + points[1][1]);
                                (
                                    2.0 * pm.0 - 0.5 * (p0.0 + pl.0),
                                    2.0 * pm.1 - 0.5 * (p0.1 + pl.1),
                                )
                            } else {
                                (
                                    (p0.0 + pl.0) * 0.5 - (pl.1 - p0.1) * 0.22,
                                    (p0.1 + pl.1) * 0.5 + (pl.0 - p0.0) * 0.22,
                                )
                            };
                            (
                                format!("M{:.2} {:.2} Q{:.2} {:.2} {:.2} {:.2}", p0.0, p0.1, mx, my, pl.0, pl.1),
                                (my - p0.1).atan2(mx - p0.0),
                                (pl.1 - my).atan2(pl.0 - mx),
                            )
                        }
                        ArrowRouting::Elbow => {
                            let mid_x = (p0.0 + pl.0) * 0.5;
                            (
                                format!(
                                    "M{:.2} {:.2} L{:.2} {:.2} L{:.2} {:.2} L{:.2} {:.2}",
                                    p0.0, p0.1, mid_x, p0.1, mid_x, pl.1, pl.0, pl.1
                                ),
                                (0.0_f64).atan2(mid_x - p0.0),
                                (0.0_f64).atan2(pl.0 - mid_x),
                            )
                        }
                    };
                    out.push_str(&format!(
                        "<path d=\"{d}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{opacity:.2}\"{dash}{rot}/>\n"
                    ));
                    let head_size = (12.0 + sw * 2.0).max(12.0);
                    for (head, hx, hy, ang) in [
                        (*start_head, p0.0, p0.1, start_angle + std::f64::consts::PI),
                        (*end_head, pl.0, pl.1, end_angle),
                    ] {
                        match head {
                            Arrowhead::None => {}
                            Arrowhead::Arrow => {
                                let sp = 0.48;
                                let ax = hx - head_size * (ang - sp).cos();
                                let ay = hy - head_size * (ang - sp).sin();
                                let bx = hx - head_size * (ang + sp).cos();
                                let by = hy - head_size * (ang + sp).sin();
                                out.push_str(&format!(
                                    "<path d=\"M{ax:.2} {ay:.2} L{hx:.2} {hy:.2} L{bx:.2} {by:.2}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"{opacity:.2}\"{rot}/>\n"
                                ));
                            }
                            Arrowhead::Triangle => {
                                let sp = 0.44;
                                let ax = hx - head_size * (ang - sp).cos();
                                let ay = hy - head_size * (ang - sp).sin();
                                let bx = hx - head_size * (ang + sp).cos();
                                let by = hy - head_size * (ang + sp).sin();
                                out.push_str(&format!(
                                    "<polygon points=\"{hx:.2},{hy:.2} {ax:.2},{ay:.2} {bx:.2},{by:.2}\" fill=\"{stroke}\" opacity=\"{opacity:.2}\"{rot}/>\n"
                                ));
                            }
                            Arrowhead::Dot => {
                                let r = (sw * 1.8).max(4.0);
                                out.push_str(&format!(
                                    "<circle cx=\"{hx:.2}\" cy=\"{hy:.2}\" r=\"{r:.2}\" fill=\"{stroke}\" opacity=\"{opacity:.2}\"{rot}/>\n"
                                ));
                            }
                            Arrowhead::Bar => {
                                let perp = ang + std::f64::consts::FRAC_PI_2;
                                let half = head_size * 0.55;
                                let ax = hx - half * perp.cos();
                                let ay = hy - half * perp.sin();
                                let bx = hx + half * perp.cos();
                                let by = hy + half * perp.sin();
                                out.push_str(&format!(
                                    "<line x1=\"{ax:.2}\" y1=\"{ay:.2}\" x2=\"{bx:.2}\" y2=\"{by:.2}\" stroke=\"{stroke}\" stroke-width=\"{sw:.2}\" stroke-linecap=\"round\" opacity=\"{opacity:.2}\"{rot}/>\n"
                                ));
                            }
                        }
                    }
                }
            }
            ElementKind::Text {
                text,
                font_size,
                font_family,
                align,
                wrap_width,
            } => {
                let anchor = match align {
                    TextAlign::Left => "start",
                    TextAlign::Center => "middle",
                    TextAlign::Right => "end",
                };
                let tx = match align {
                    TextAlign::Left => el.x,
                    TextAlign::Center => el.x + el.width * 0.5,
                    TextAlign::Right => el.x + el.width,
                };
                let line_h = font_size * 1.32;
                let lines: Vec<String> = if let Some(w) = wrap_width {
                    super::geometry::wrap_text_lines(text, w.max(el.width).max(40.0), *font_size)
                } else {
                    text.split('\n').map(|s| s.to_string()).collect()
                };
                for (i, line) in lines.iter().enumerate() {
                    let ty = el.y + font_size + (i as f64) * line_h;
                    out.push_str(&format!(
                        "<text x=\"{tx:.1}\" y=\"{ty:.1}\" fill=\"{stroke}\" font-size=\"{font_size:.1}\" font-family=\"{}\" text-anchor=\"{anchor}\" opacity=\"{opacity:.2}\"{rot}>{}</text>\n",
                        escape_xml(font_family.css_stack()),
                        escape_xml(line)
                    ));
                }
            }
            ElementKind::StickyNote {
                text,
                font_size,
                font_family,
                align,
            } => {
                let sn_fill = if el.style.fill_color == "transparent" {
                    "#fff3bf"
                } else {
                    el.style.fill_color.as_str()
                };
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"4\" fill=\"{sn_fill}\" stroke=\"rgba(15,23,42,0.16)\" stroke-width=\"1\" opacity=\"{opacity:.2}\"{rot}/>\n"
                ));
                let anchor = match align {
                    TextAlign::Left => "start",
                    TextAlign::Center => "middle",
                    TextAlign::Right => "end",
                };
                let tx = match align {
                    TextAlign::Left => x1 + 16.0,
                    TextAlign::Center => x1 + ew * 0.5,
                    TextAlign::Right => x2 - 16.0,
                };
                let lines = super::geometry::wrap_text_lines(text, (ew - 32.0).max(40.0), *font_size);
                let line_h = font_size * 1.35;
                for (i, line) in lines.iter().enumerate() {
                    let ty = y1 + 16.0 + font_size + (i as f64) * line_h;
                    out.push_str(&format!(
                        "<text x=\"{tx:.1}\" y=\"{ty:.1}\" fill=\"#1e1e1e\" font-size=\"{font_size:.1}\" font-family=\"{}\" text-anchor=\"{anchor}\" opacity=\"{opacity:.2}\"{rot}>{}</text>\n",
                        escape_xml(font_family.css_stack()),
                        escape_xml(line)
                    ));
                }
            }
            ElementKind::Image { data_url, crop, .. } => {
                if let Some(c) = crop {
                    let cw = c.width.clamp(0.01, 1.0);
                    let ch = c.height.clamp(0.01, 1.0);
                    let full_w = ew / cw;
                    let full_h = eh / ch;
                    let full_x = x1 - c.x.clamp(0.0, 1.0) * full_w;
                    let full_y = y1 - c.y.clamp(0.0, 1.0) * full_h;
                    let clip_id = format!("crop-{}", escape_xml(&el.id));
                    out.push_str(&format!(
                        "<defs><clipPath id=\"{clip_id}\"><rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\"/></clipPath></defs>\n<g opacity=\"{opacity:.2}\"{rot} clip-path=\"url(#{clip_id})\"><image x=\"{full_x:.1}\" y=\"{full_y:.1}\" width=\"{full_w:.1}\" height=\"{full_h:.1}\" href=\"{}\" preserveAspectRatio=\"none\"/></g>\n",
                        escape_xml(data_url)
                    ));
                } else {
                    out.push_str(&format!(
                        "<image x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" href=\"{}\" opacity=\"{opacity:.2}\"{rot}/>\n",
                        escape_xml(data_url)
                    ));
                }
            }
            ElementKind::PdfDocument {
                filename,
                pages,
                current_page,
                ..
            } => {
                let header_h = 30.0_f64.min(eh * 0.2);
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"8\" fill=\"#ffffff\" stroke=\"#cbd5e1\" stroke-width=\"1.2\" opacity=\"{opacity:.2}\"{rot}/>\n<text x=\"{:.1}\" y=\"{:.1}\" fill=\"#0f172a\" font-size=\"11\" font-family=\"Inter, system-ui, sans-serif\">{}</text>\n",
                    x1 + 10.0,
                    y1 + 18.0,
                    escape_xml(filename)
                ));
                if let Some(url) = pages.get((*current_page).min(pages.len().saturating_sub(1))) {
                    out.push_str(&format!(
                        "<image x=\"{x1:.1}\" y=\"{:.1}\" width=\"{ew:.1}\" height=\"{:.1}\" href=\"{}\" opacity=\"{opacity:.2}\"{rot}/>\n",
                        y1 + header_h,
                        (eh - header_h).max(1.0),
                        escape_xml(url)
                    ));
                }
            }
            ElementKind::Frame { label, .. } => {
                let lbl = if label.is_empty() { "Frame" } else { label.as_str() };
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"6\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\" stroke-dasharray=\"6 4\" opacity=\"{opacity:.2}\"{rot}/>\n<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{stroke}\" font-size=\"12\" font-family=\"Inter, system-ui, sans-serif\">{}</text>\n",
                    x1 + 4.0,
                    y1 - 6.0,
                    escape_xml(lbl)
                ));
            }
            ElementKind::FileCard { filename, .. } => {
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"10\" fill=\"rgba(148,163,184,0.12)\" stroke=\"{stroke}\" stroke-width=\"1.5\" opacity=\"{opacity:.2}\"{rot}/>\n<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{stroke}\" font-size=\"13\" font-family=\"Inter, system-ui, sans-serif\">{}</text>\n",
                    x1 + 14.0,
                    y1 + 26.0,
                    escape_xml(filename)
                ));
            }
            ElementKind::Custom(payload) => {
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"8\" fill=\"rgba(99,102,241,0.08)\" stroke=\"#6366f1\" stroke-dasharray=\"6 4\" opacity=\"{opacity:.2}\"{rot}/>\n<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{stroke}\" font-size=\"13\">[{}] {}</text>\n",
                    x1 + 10.0,
                    y1 + 24.0,
                    escape_xml(&payload.plugin_id),
                    escape_xml(&payload.kind)
                ));
            }
        }
    }

    out.push_str("</svg>\n");
    out
}

pub fn export_page_png_data_url(page: &WhiteboardPage, is_dark: bool) -> Result<String, String> {
    export_selection_png_data_url(page, None, is_dark)
}

pub fn export_selection_png_data_url(
    page: &WhiteboardPage,
    selected_ids: Option<&HashSet<String>>,
    is_dark: bool,
) -> Result<String, String> {
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| "No document available".to_string())?;
    let canvas: HtmlCanvasElement = doc
        .create_element("canvas")
        .map_err(|_| "Failed to create export canvas".to_string())?
        .dyn_into()
        .map_err(|_| "Invalid canvas element".to_string())?;
    let pad = if selected_ids.is_some_and(|s| !s.is_empty()) {
        24.0
    } else {
        48.0
    };
    render_elements_for_export(&canvas, page, selected_ids, is_dark, 2.0, pad);
    canvas
        .to_data_url_with_type("image/png")
        .map_err(|_| "Failed to encode PNG".to_string())
}

pub fn export_notebook_to_pdf_bytes(
    workspace: &NotebookWorkspace,
    is_dark: bool,
) -> Result<Vec<u8>, String> {
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| "No document available".to_string())?;
    let canvas: HtmlCanvasElement = doc
        .create_element("canvas")
        .map_err(|_| "Failed to create PDF export canvas".to_string())?
        .dyn_into()
        .map_err(|_| "Invalid canvas element".to_string())?;

    let mut pdf_pages = Vec::new();
    let mut bookmarks = Vec::new();

    let mut pages: Vec<_> = workspace.pages.iter().map(|page| {
        let book = workspace.notebooks.iter().find(|b| Some(&b.id) == page.notebook_id.as_ref());
        let folder = workspace.folders.iter().find(|f| Some(&f.id) == page.folder_id.as_ref());
        (folder, book, page)
    }).collect();
    pages.sort_by_key(|&(folder, book, page)| (
        folder.is_none(), folder.map(|f| (f.order, &f.name, &f.id)),
        book.map(|b| (b.order, &b.name, &b.id)), page.order, &page.name,
    ));
    for (idx, (folder, book, page)) in pages.into_iter().enumerate() {
        let export_scale = 3.0_f64;
        let (w, h) = render_page_for_export(&canvas, page, is_dark, export_scale, 48.0);
        let ctx: CanvasRenderingContext2d = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into().ok())
            .ok_or_else(|| "Failed to get 2d context".to_string())?;
        let img_data = ctx
            .get_image_data(0.0, 0.0, w as f64, h as f64)
            .map_err(|_| "Failed to read canvas pixels".to_string())?;
        let rgba = img_data.data().0;
        let pt_w = (w as f32) * (0.75 / export_scale as f32);
        let pt_h = (h as f32) * (0.75 / export_scale as f32);
        let pdf_page = PdfImagePage::from_rgba(&rgba, w, h, pt_w, pt_h, 98)
            .map_err(|e| format!("PDF page encode failed: {e}"))?;
        pdf_pages.push(pdf_page);
        bookmarks.push(PdfBookmark {
            title: [folder.map(|f| f.name.as_str()), book.map(|b| b.name.as_str()), Some(page.name.as_str())]
                .into_iter().flatten().collect::<Vec<_>>().join(" / "),
            page_index: idx,
        });
    }

    if pdf_pages.is_empty() {
        return Err("No pages to export".to_string());
    }
    Ok(build_pdf_from_pages(&pdf_pages, &bookmarks))
}

fn sanitize_zip_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn unique_zip_stem(used: &mut HashSet<String>, base: &str) -> String {
    let key = base.to_lowercase();
    if used.insert(key) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}-{n}");
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

/// Package the entire Whiteboard workspace into a single `.zip` archive organized into
/// `<Folder>/<Notebook>/<Page>.{svg,json}` (plus `Drafts/<Page>.{svg,json}` and root `workspace.json`).
pub fn export_workspace_to_zip_bytes(
    workspace: &NotebookWorkspace,
    is_dark: bool,
) -> Result<Vec<u8>, String> {
    let mut zip = ZipBuilder::new();
    let manifest_bytes = serde_json::to_vec_pretty(workspace)
        .map_err(|e| format!("Failed to serialize workspace: {e}"))?;
    zip.add_file("workspace.json", manifest_bytes);

    let folder_map: HashMap<&str, (i64, String)> = workspace
        .folders
        .iter()
        .map(|f| {
            (
                f.id.as_str(),
                (f.order, sanitize_zip_segment(&f.name, "Folder")),
            )
        })
        .collect();
    let book_map: HashMap<&str, (Option<&str>, i64, String)> = workspace
        .notebooks
        .iter()
        .map(|b| {
            (
                b.id.as_str(),
                (
                    b.folder_id.as_deref(),
                    b.order,
                    sanitize_zip_segment(&b.name, "Notebook"),
                ),
            )
        })
        .collect();

    let mut pages: Vec<&WhiteboardPage> = workspace.pages.iter().collect();
    pages.sort_by(|a, b| {
        let key = |p: &WhiteboardPage| {
            if p.is_draft {
                return (2u8, i64::MAX, String::new(), i64::MAX, String::new(), p.order, p.name.clone());
            }
            let book = p.notebook_id.as_deref().and_then(|id| book_map.get(id));
            let folder = book
                .and_then(|(fid, _, _)| *fid)
                .or(p.folder_id.as_deref())
                .and_then(|id| folder_map.get(id));
            let group = if folder.is_some() { 0u8 } else { 1u8 };
            (
                group,
                folder.map(|(o, _)| *o).unwrap_or(i64::MAX),
                folder.map(|(_, n)| n.clone()).unwrap_or_default(),
                book.map(|(_, o, _)| *o).unwrap_or(i64::MAX),
                book.map(|(_, _, n)| n.clone()).unwrap_or_default(),
                p.order,
                p.name.clone(),
            )
        };
        key(a).cmp(&key(b))
    });

    let mut used_stems: HashSet<String> = HashSet::new();
    for page in pages {
        let page_name = sanitize_zip_segment(&page.name, "Page");
        let dir = if page.is_draft {
            "Drafts".to_string()
        } else if let Some((fid, _, book_name)) =
            page.notebook_id.as_deref().and_then(|id| book_map.get(id))
        {
            if let Some((_, folder_name)) = fid.and_then(|id| folder_map.get(id)) {
                format!("{folder_name}/{book_name}")
            } else {
                book_name.clone()
            }
        } else {
            "Unfiled".to_string()
        };

        let stem = unique_zip_stem(&mut used_stems, &format!("{dir}/{page_name}"));
        let svg = export_page_to_svg(page, is_dark);
        zip.add_file(format!("{stem}.svg"), svg.into_bytes());
        if let Ok(json_bytes) = serde_json::to_vec_pretty(page) {
            zip.add_file(format!("{stem}.json"), json_bytes);
        }
    }

    Ok(zip.into_bytes())
}

pub fn trigger_download_bytes(bytes: &[u8], mime: &str, filename: &str) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.buffer());
    let opts = BlobPropertyBag::new();
    opts.set_type(mime);
    let Ok(blob) = Blob::new_with_buffer_source_sequence_and_options(&parts, &opts) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Ok(el) = doc.create_element("a") {
        if let Ok(a) = el.dyn_into::<HtmlAnchorElement>() {
            a.set_href(&url);
            a.set_download(filename);
            a.click();
        }
    }
    let _ = Url::revoke_object_url(&url);
}

pub fn trigger_download_data_url(data_url: &str, filename: &str) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Ok(el) = doc.create_element("a") {
        if let Ok(a) = el.dyn_into::<HtmlAnchorElement>() {
            a.set_href(data_url);
            a.set_download(filename);
            a.click();
        }
    }
}
