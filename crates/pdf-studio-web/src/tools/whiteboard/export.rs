//! Pure-Rust SVG, PNG, PDF, and JSON export/download helpers for the Whiteboard.

use super::geometry::rotated_aabb;
use super::renderer::{
    compute_page_export_bounds, freehand_to_svg_element, render_elements_for_export,
    render_page_for_export, render_world_region_for_export, resolve_theme_stroke,
};
use pdf_studio_core::archive_import::list_zip_raw_entries;
use pdf_studio_core::whiteboard::{
    import_notebook_or_excalidraw_json, ArrowRouting, Arrowhead, DeletedPageRecord, ElementKind,
    NotebookFolder, NotebookWorkspace, QuickNoteRecord, StrokeStyle, TextAlign, WhiteboardElement,
    WhiteboardNotebook, WhiteboardPage,
};
use pdf_studio_core::whiteboard_codec::{
    compute_content_hash, decode_page_chunk, encode_page_chunk_v3, extract_inline_assets,
};
use pdf_studio_export::pdf_writer::{build_pdf_from_pages, PdfBookmark, PdfImagePage};
use pdf_studio_export::zip_writer::StoredZipWriter;
use serde::{Deserialize, Serialize};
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
            ElementKind::Image {
                data_url,
                crop,
                asset_id,
                ..
            } => {
                let eff_url = if !data_url.is_empty() {
                    data_url.clone()
                } else {
                    asset_id
                        .as_deref()
                        .and_then(crate::storage::get_wb_asset_data_url_sync)
                        .unwrap_or_default()
                };
                if !eff_url.is_empty() {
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
                            escape_xml(&eff_url)
                        ));
                    } else {
                        out.push_str(&format!(
                            "<image x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" href=\"{}\" opacity=\"{opacity:.2}\"{rot}/>\n",
                            escape_xml(&eff_url)
                        ));
                    }
                }
            }
            ElementKind::PdfDocument {
                filename,
                pages,
                current_page,
                total_pages,
                cover_asset_id,
                ..
            } => {
                let header_h = 30.0_f64.min(eh * 0.2);
                out.push_str(&format!(
                    "<rect x=\"{x1:.1}\" y=\"{y1:.1}\" width=\"{ew:.1}\" height=\"{eh:.1}\" rx=\"8\" fill=\"#ffffff\" stroke=\"#cbd5e1\" stroke-width=\"1.2\" opacity=\"{opacity:.2}\"{rot}/>\n<text x=\"{:.1}\" y=\"{:.1}\" fill=\"#0f172a\" font-size=\"11\" font-family=\"Inter, system-ui, sans-serif\">{}</text>\n",
                    x1 + 10.0,
                    y1 + 18.0,
                    escape_xml(filename)
                ));
                let total = (*total_pages).max(pages.len()).max(1);
                let cur = (*current_page).min(total.saturating_sub(1));
                let url = super::renderer::get_cached_pdf_page_url(&el.id, cur)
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
                if let Some(url) = url {
                    out.push_str(&format!(
                        "<image x=\"{x1:.1}\" y=\"{:.1}\" width=\"{ew:.1}\" height=\"{:.1}\" href=\"{}\" opacity=\"{opacity:.2}\"{rot}/>\n",
                        y1 + header_h,
                        (eh - header_h).max(1.0),
                        escape_xml(&url)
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

fn decode_base64_payload(b64: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((b64.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in b64.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("Invalid base64 in canvas export".to_string()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

fn encode_canvas_jpeg_bytes(canvas: &HtmlCanvasElement, quality: f64) -> Result<Vec<u8>, String> {
    let data_url = canvas
        .to_data_url_with_type_and_encoder_options(
            "image/jpeg",
            &wasm_bindgen::JsValue::from_f64(quality.clamp(0.5, 1.0)),
        )
        .map_err(|_| "Failed to encode high-res JPEG from canvas".to_string())?;
    let payload = data_url
        .split_once(',')
        .map(|(_, p)| p)
        .ok_or_else(|| "Malformed JPEG data URL".to_string())?;
    decode_base64_payload(payload)
}

fn release_temp_canvas(canvas: &HtmlCanvasElement) {
    canvas.set_width(0);
    canvas.set_height(0);
}

pub fn export_page_png_data_url(page: &WhiteboardPage, is_dark: bool) -> Result<String, String> {
    export_selection_png_data_url(page, None, is_dark)
}

pub async fn export_page_png_data_url_async(
    page: &WhiteboardPage,
    is_dark: bool,
) -> Result<String, String> {
    crate::pdf_interop::yield_to_ui().await;
    let res = export_selection_png_data_url(page, None, is_dark);
    crate::pdf_interop::yield_to_ui().await;
    res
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
    let out = canvas
        .to_data_url_with_type("image/png")
        .map_err(|_| "Failed to encode PNG".to_string());
    release_temp_canvas(&canvas);
    out
}

/// High-resolution, non-blocking Canvas-to-PDF exporter.
/// Uses hardware-accelerated browser JPEG encoding (no massive WASM RGBA copies),
/// yields to the UI thread between tiles, automatically slices oversized infinite canvases
/// to preserve crisp ~288 DPI detail without OOM/crashes, and releases canvas memory promptly.
pub async fn export_canvas_to_pdf_bytes_async(
    page: &WhiteboardPage,
    is_dark: bool,
    on_progress: impl Fn(&str),
) -> Result<Vec<u8>, String> {
    on_progress("Preparing high-res PDF export...");
    crate::pdf_interop::yield_to_ui().await;

    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| "No document available".to_string())?;
    let canvas: HtmlCanvasElement = doc
        .create_element("canvas")
        .map_err(|_| "Failed to create PDF export canvas".to_string())?
        .dyn_into()
        .map_err(|_| "Invalid canvas element".to_string())?;

    let (min_x, min_y, max_x, max_y) = compute_page_export_bounds(page, 48.0);
    let total_w = (max_x - min_x).max(200.0);
    let total_h = (max_y - min_y).max(200.0);

    // Target crisp 3.0x (~288 DPI) scale. Slice into tiles only if single-page would exceed safe GPU limits.
    let target_scale = 3.0_f64;
    let max_tile_world = 1360.0_f64; // 1360 * 3.0 = 4080 px (safely under 4096px GPU limit)
    let single_page_ok = total_w * target_scale <= 4096.0
        && total_h * target_scale <= 4096.0
        && (total_w * target_scale) * (total_h * target_scale) <= 16_000_000.0;

    let mut regions: Vec<(f64, f64, f64, f64)> = Vec::new();
    if single_page_ok {
        regions.push((min_x, min_y, max_x, max_y));
    } else {
        let cols = (total_w / max_tile_world).ceil().clamp(1.0, 8.0) as usize;
        let rows = (total_h / max_tile_world).ceil().clamp(1.0, 16.0) as usize;
        let tile_w = total_w / (cols as f64);
        let tile_h = total_h / (rows as f64);
        for r in 0..rows {
            for c in 0..cols {
                let rx1 = min_x + (c as f64) * tile_w;
                let ry1 = min_y + (r as f64) * tile_h;
                let rx2 = if c + 1 == cols { max_x } else { rx1 + tile_w };
                let ry2 = if r + 1 == rows { max_y } else { ry1 + tile_h };
                regions.push((rx1, ry1, rx2, ry2));
            }
        }
    }

    let total_tiles = regions.len();
    let mut pdf_pages: Vec<PdfImagePage> = Vec::with_capacity(total_tiles);
    let mut bookmarks: Vec<PdfBookmark> = Vec::with_capacity(total_tiles);

    for (idx, region) in regions.into_iter().enumerate() {
        if total_tiles > 1 {
            on_progress(&format!("Rendering PDF page {}/{total_tiles}...", idx + 1));
        } else {
            on_progress("Rendering high-res PDF...");
        }
        crate::pdf_interop::yield_to_ui().await;

        let (w, h, eff_scale) =
            render_world_region_for_export(&canvas, page, region, is_dark, target_scale);
        let jpeg_bytes = encode_canvas_jpeg_bytes(&canvas, 0.95)?;
        release_temp_canvas(&canvas);

        let pt_w = ((w as f64) * (0.75 / eff_scale)).max(72.0) as f32;
        let pt_h = ((h as f64) * (0.75 / eff_scale)).max(72.0) as f32;
        pdf_pages.push(PdfImagePage {
            width_pt: pt_w,
            height_pt: pt_h,
            pixel_width: w,
            pixel_height: h,
            jpeg_bytes,
            draw_rect: None,
        });
        let title = if total_tiles > 1 {
            format!("{} (Part {})", page.name, idx + 1)
        } else {
            page.name.clone()
        };
        bookmarks.push(PdfBookmark {
            title,
            page_index: idx,
        });
    }

    on_progress("Finalizing PDF file...");
    crate::pdf_interop::yield_to_ui().await;

    if pdf_pages.is_empty() {
        return Err("No canvas content to export".to_string());
    }
    Ok(build_pdf_from_pages(&pdf_pages, &bookmarks))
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

fn zip_mime_to_ext(mime: &str) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/png" => "png",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "application/json" => "json",
        "application/zip" => "zip",
        "audio/mpeg" => "mp3",
        "video/mp4" => "mp4",
        _ => "bin",
    }
}

fn zip_ext_to_mime(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupManifestV2 {
    schema_version: u8,
    updated_at: u64,
    #[serde(default)]
    active_page_id: Option<String>,
    #[serde(default)]
    folders: Vec<NotebookFolder>,
    #[serde(default)]
    notebooks: Vec<WhiteboardNotebook>,
    #[serde(default)]
    quick_notes: Vec<QuickNoteRecord>,
    #[serde(default)]
    deleted_pages: Vec<DeletedPageRecord>,
    #[serde(default)]
    page_ids: Vec<String>,
    #[serde(default)]
    assets: HashMap<String, String>,
}

async fn yield_to_ui() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(win) = web_sys::window() {
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0);
        } else {
            let _ = resolve.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// Package a Whiteboard workspace (or subset) into a compact, zero-duplication `.zip` backup (`WBBackup v2`):
/// - `manifest.json` (DEFLATE fast): hierarchy, metadata, page list & asset index
/// - `pages/<page_id>.wbpg` (DEFLATE fast): binary `WBPG\x03` style-dedup delta-varint strokes
/// - `assets/<sha256>.<ext>` (STORE method 0): 100% untouched original PNG/JPEG/WebP/PDF/file binaries
pub async fn export_workspace_to_zip_bytes(
    workspace: &NotebookWorkspace,
    _is_dark: bool,
) -> Result<Vec<u8>, String> {
    let mut export_ws = workspace.clone();
    let mut zip = StoredZipWriter::with_capacity(64 * 1024, export_ws.pages.len() + 16);
    let mut written_assets: HashMap<String, String> = HashMap::new();
    let mut id_remap: HashMap<String, String> = HashMap::new();

    for (idx, page) in export_ws.pages.iter_mut().enumerate() {
        // 1. Extract any remaining inline `data:` URLs (Image / PdfDocument cover & pages) by SHA-256.
        for (hash, raw_bytes, mime) in extract_inline_assets(page) {
            if !written_assets.contains_key(&hash) {
                let ext = zip_mime_to_ext(&mime).to_string();
                zip.add_file(&format!("assets/{hash}.{ext}"), &raw_bytes);
                written_assets.insert(hash, ext);
            }
        }

        // 2. Collect all asset IDs referenced by Image, PdfDocument, and FileCard on this page.
        let mut referenced_ids: Vec<String> = Vec::new();
        for el in &page.elements {
            match &el.kind {
                ElementKind::Image { asset_id, .. } | ElementKind::FileCard { asset_id, .. } => {
                    if let Some(aid) = asset_id.as_deref().filter(|s| !s.is_empty()) {
                        referenced_ids.push(aid.to_string());
                    }
                }
                ElementKind::PdfDocument {
                    asset_id,
                    cover_asset_id,
                    pages,
                    ..
                } => {
                    if let Some(aid) = asset_id.as_deref().filter(|s| !s.is_empty()) {
                        referenced_ids.push(aid.to_string());
                    }
                    if let Some(cid) = cover_asset_id.as_deref().filter(|s| !s.is_empty()) {
                        referenced_ids.push(cid.to_string());
                    }
                    for url in pages {
                        if let Some(pid) = url.strip_prefix("wb:").filter(|s| !s.is_empty()) {
                            referenced_ids.push(pid.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        // 3. Fetch raw binary bytes directly from RAM/IndexedDB (zero base64 round-trip)
        //    and globally deduplicate by SHA-256 content hash.
        for aid in referenced_ids {
            if written_assets.contains_key(&aid) || id_remap.contains_key(&aid) {
                continue;
            }
            if let Some((mime, raw_bytes)) = crate::storage::get_wb_asset_bytes(&aid).await {
                if raw_bytes.is_empty() {
                    continue;
                }
                let hash = compute_content_hash(&raw_bytes);
                if !written_assets.contains_key(&hash) {
                    let ext = zip_mime_to_ext(&mime).to_string();
                    zip.add_file(&format!("assets/{hash}.{ext}"), &raw_bytes);
                    written_assets.insert(hash.clone(), ext);
                }
                if hash != aid {
                    id_remap.insert(aid, hash);
                }
            }
        }

        // 4. Rewrite remapped legacy asset IDs to their deduplicated SHA-256 hash.
        if !id_remap.is_empty() {
            let remap_opt = |slot: &mut Option<String>| {
                if let Some(new_id) = slot.as_deref().and_then(|id| id_remap.get(id)) {
                    *slot = Some(new_id.clone());
                }
            };
            for el in &mut page.elements {
                match &mut el.kind {
                    ElementKind::Image { asset_id, .. }
                    | ElementKind::FileCard { asset_id, .. } => remap_opt(asset_id),
                    ElementKind::PdfDocument {
                        asset_id,
                        cover_asset_id,
                        pages,
                        ..
                    } => {
                        remap_opt(asset_id);
                        remap_opt(cover_asset_id);
                        for url in pages {
                            if let Some(new_id) =
                                url.strip_prefix("wb:").and_then(|id| id_remap.get(id))
                            {
                                *url = format!("wb:{new_id}");
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // 5. Encode page ONCE as binary WBPG v3 and write with fast DEFLATE.
        let encoded_page = encode_page_chunk_v3(page);
        zip.add_file_deflated_fast(&format!("pages/{}.wbpg", page.id), &encoded_page);

        if idx % 4 == 3 {
            yield_to_ui().await;
        }
    }

    let manifest = BackupManifestV2 {
        schema_version: 2,
        updated_at: export_ws.updated_at,
        active_page_id: export_ws.active_page_id.clone(),
        folders: export_ws.folders,
        notebooks: export_ws.notebooks,
        quick_notes: export_ws.quick_notes,
        deleted_pages: export_ws.deleted_pages,
        page_ids: export_ws.pages.iter().map(|p| p.id.clone()).collect(),
        assets: written_assets,
    };
    let manifest_bytes = serde_json::to_vec(&manifest)
        .map_err(|e| format!("Failed to serialize backup manifest: {e}"))?;
    zip.add_file_deflated_fast("manifest.json", &manifest_bytes);

    Ok(zip.finish())
}

/// Export a single folder (its notebooks and pages) as a compact `.zip` backup.
pub async fn export_folder_to_zip_bytes(
    workspace: &NotebookWorkspace,
    folder_id: &str,
    is_dark: bool,
) -> Result<Vec<u8>, String> {
    let folders: Vec<NotebookFolder> = workspace
        .folders
        .iter()
        .filter(|f| f.id == folder_id)
        .cloned()
        .collect();
    if folders.is_empty() {
        return Err("Folder not found".to_string());
    }
    let notebooks: Vec<WhiteboardNotebook> = workspace
        .notebooks
        .iter()
        .filter(|b| b.folder_id.as_deref() == Some(folder_id))
        .cloned()
        .collect();
    let book_ids: HashSet<&str> = notebooks.iter().map(|b| b.id.as_str()).collect();
    let pages: Vec<WhiteboardPage> = workspace
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_deref().is_some_and(|id| book_ids.contains(id)))
        .cloned()
        .collect();
    let mut sub = NotebookWorkspace::fresh(workspace.updated_at);
    sub.folders = folders;
    sub.notebooks = notebooks;
    sub.active_page_id = pages.first().map(|p| p.id.clone());
    sub.pages = pages;
    export_workspace_to_zip_bytes(&sub, is_dark).await
}

/// Export a single notebook (and its pages) as a compact `.zip` backup.
pub async fn export_notebook_to_zip_bytes(
    workspace: &NotebookWorkspace,
    notebook_id: &str,
    is_dark: bool,
) -> Result<Vec<u8>, String> {
    let Some(book) = workspace.notebooks.iter().find(|b| b.id == notebook_id).cloned() else {
        return Err("Notebook not found".to_string());
    };
    let folders: Vec<NotebookFolder> = book
        .folder_id
        .as_deref()
        .and_then(|fid| workspace.folders.iter().find(|f| f.id == fid).cloned())
        .into_iter()
        .collect();
    let pages: Vec<WhiteboardPage> = workspace
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_deref() == Some(notebook_id))
        .cloned()
        .collect();
    let mut sub = NotebookWorkspace::fresh(workspace.updated_at);
    sub.folders = folders;
    sub.notebooks = vec![book];
    sub.active_page_id = pages.first().map(|p| p.id.clone());
    sub.pages = pages;
    export_workspace_to_zip_bytes(&sub, is_dark).await
}

/// Export a single notebook (and its pages) as a portable JSON backup.
pub fn export_notebook_to_json(
    workspace: &NotebookWorkspace,
    notebook_id: &str,
) -> Result<String, String> {
    let Some(book) = workspace.notebooks.iter().find(|b| b.id == notebook_id).cloned() else {
        return Err("Notebook not found".to_string());
    };
    let folders: Vec<NotebookFolder> = book
        .folder_id
        .as_deref()
        .and_then(|fid| workspace.folders.iter().find(|f| f.id == fid).cloned())
        .into_iter()
        .collect();
    let pages: Vec<WhiteboardPage> = workspace
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_deref() == Some(notebook_id))
        .cloned()
        .collect();
    let mut sub = NotebookWorkspace::fresh(workspace.updated_at);
    sub.folders = folders;
    sub.notebooks = vec![book];
    sub.active_page_id = pages.first().map(|p| p.id.clone());
    sub.pages = pages;
    serde_json::to_string_pretty(&sub).map_err(|e| format!("Failed to serialize notebook: {e}"))
}

/// Parse a `.json` or `.excalidraw` payload (workspace, single page, or Excalidraw scene)
/// and validate its hierarchy.
pub fn import_whiteboard_json(
    raw: &str,
    now: u64,
    tombstones: &HashMap<String, u64>,
) -> Result<NotebookWorkspace, String> {
    if let Ok(mut ws) = import_notebook_or_excalidraw_json(raw, now) {
        ws.normalize_hierarchy(tombstones);
        return Ok(ws);
    }
    if let Ok(mut page) = serde_json::from_str::<WhiteboardPage>(raw) {
        if page.id.is_empty() {
            page.id = format!("page_imp_{now}");
        }
        page.is_draft = false;
        let mut ws = NotebookWorkspace::fresh(now);
        ws.active_page_id = Some(page.id.clone());
        ws.pages.push(page);
        ws.normalize_hierarchy(tombstones);
        return Ok(ws);
    }
    Err("Unrecognized whiteboard or Excalidraw JSON file".to_string())
}

async fn rehydrate_zip_assets(
    entries: &[pdf_studio_core::archive_import::RawZipEntry<'_>],
) {
    let mut count = 0usize;
    for entry in entries {
        if let Some(rest) = entry.name.strip_prefix("assets/") {
            if let Some((aid, ext)) = rest.rsplit_once('.') {
                if !aid.is_empty() {
                    if let Some(data) = entry.read() {
                        if !data.is_empty() {
                            let mime = zip_ext_to_mime(ext);
                            let _ = crate::storage::chunks::idb_save_asset(aid, mime, &data).await;
                            crate::storage::cache_wb_asset_bytes(aid, mime, data);
                            count += 1;
                            if count % 8 == 0 {
                                yield_to_ui().await;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Import a Whiteboard workspace from a `.zip` backup:
/// - Fast path (v2): reads `manifest.json` + `pages/<id>.wbpg` + `assets/<sha256>.<ext>` lazily
/// - Legacy v1 fallback: reads only `workspace.json` + `assets/*` (skips duplicate page JSONs)
/// - Generic fallback: scans `.json` / `.excalidraw` entries lazily
pub async fn import_workspace_from_zip_bytes(
    bytes: &[u8],
    now: u64,
    tombstones: &HashMap<String, u64>,
) -> Result<NotebookWorkspace, String> {
    let entries = list_zip_raw_entries(bytes)?;
    rehydrate_zip_assets(&entries).await;

    // Fast path: WBBackup v2 (`manifest.json` + `pages/<id>.wbpg`)
    if let Some(manifest_entry) = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case("manifest.json"))
    {
        let manifest_bytes = manifest_entry
            .read()
            .ok_or_else(|| "Failed to decompress manifest.json".to_string())?;
        if let Ok(manifest) = serde_json::from_slice::<BackupManifestV2>(&manifest_bytes) {
            if manifest.schema_version == 2 {
                let mut page_entries: HashMap<&str, &pdf_studio_core::archive_import::RawZipEntry<'_>> =
                    HashMap::new();
                for entry in &entries {
                    if let Some(rest) = entry.name.strip_prefix("pages/") {
                        if let Some(pid) = rest.strip_suffix(".wbpg") {
                            page_entries.insert(pid, entry);
                        }
                    }
                }
                let mut pages = Vec::with_capacity(manifest.page_ids.len());
                for (idx, pid) in manifest.page_ids.iter().enumerate() {
                    if let Some(pe) = page_entries.get(pid.as_str()) {
                        let raw_chunk = pe
                            .read()
                            .ok_or_else(|| format!("Failed to decompress page '{pid}'"))?;
                        let page = decode_page_chunk(&raw_chunk)?;
                        pages.push(page);
                        if idx % 4 == 3 {
                            yield_to_ui().await;
                        }
                    }
                }
                let mut ws = NotebookWorkspace::fresh(manifest.updated_at.max(now));
                ws.active_page_id = manifest.active_page_id;
                ws.folders = manifest.folders;
                ws.notebooks = manifest.notebooks;
                ws.quick_notes = manifest.quick_notes;
                ws.deleted_pages = manifest.deleted_pages;
                ws.pages = pages;
                if ws.pages.is_empty() {
                    return Err("No whiteboard pages found inside v2 ZIP backup".to_string());
                }
                ws.normalize_hierarchy(tombstones);
                return Ok(ws);
            }
        }
    }

    // Legacy v1 fallback: inflate ONLY `workspace.json` (skipping redundant `<Folder>/<Notebook>/<Page>.json`)
    if let Some(ws_entry) = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case("workspace.json"))
    {
        let manifest = ws_entry
            .read()
            .ok_or_else(|| "Failed to decompress workspace.json".to_string())?;
        let raw = std::str::from_utf8(&manifest)
            .map_err(|_| "workspace.json is not valid UTF-8".to_string())?;
        return import_whiteboard_json(raw, now, tombstones);
    }

    let mut ws = NotebookWorkspace::fresh(now);
    let mut folder_by_name: HashMap<String, String> = HashMap::new();
    let mut book_by_key: HashMap<(Option<String>, String), String> = HashMap::new();
    let mut seq = 0u64;

    for entry in &entries {
        let path = &entry.name;
        let lower = path.to_lowercase();
        if !lower.ends_with(".json") && !lower.ends_with(".excalidraw") {
            continue;
        }
        let Some(data) = entry.read() else {
            continue;
        };
        let Ok(raw) = std::str::from_utf8(&data) else {
            continue;
        };
        let Ok(parsed) = import_whiteboard_json(raw, now.saturating_add(seq), tombstones) else {
            continue;
        };

        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let (folder_name, book_name, file_stem) = match parts.as_slice() {
            [file] => (None, "Imported".to_string(), *file),
            [book, file] => (None, (*book).to_string(), *file),
            [folder, book, .., file] => (Some((*folder).to_string()), (*book).to_string(), *file),
            _ => continue,
        };
        let fallback_title = file_stem
            .strip_suffix(".excalidraw")
            .or_else(|| file_stem.strip_suffix(".json"))
            .unwrap_or(file_stem);

        let folder_id = folder_name.map(|fname| {
            folder_by_name
                .entry(fname.clone())
                .or_insert_with(|| {
                    seq += 1;
                    let id = format!("fld_zip_{now}_{seq}");
                    let order = ws.folders.len() as i64;
                    ws.folders
                        .push(NotebookFolder::new(id.clone(), fname, None, order, now));
                    id
                })
                .clone()
        });
        let book_id = book_by_key
            .entry((folder_id.clone(), book_name.clone()))
            .or_insert_with(|| {
                seq += 1;
                let id = format!("book_zip_{now}_{seq}");
                let order = ws.notebooks.len() as i64;
                ws.notebooks.push(WhiteboardNotebook {
                    id: id.clone(),
                    name: book_name,
                    folder_id: folder_id.clone(),
                    order,
                    collapsed: false,
                    updated_at: now,
                });
                id
            })
            .clone();

        for mut page in parsed.pages {
            seq += 1;
            if page.name.trim().is_empty() || page.name == "Imported Sketch" {
                page.name = fallback_title.to_string();
            }
            page.notebook_id = Some(book_id.clone());
            page.folder_id.clone_from(&folder_id);
            page.is_draft = false;
            page.order = ws.pages.len() as i64;
            page.updated_at = now;
            if ws.active_page_id.is_none() {
                ws.active_page_id = Some(page.id.clone());
            }
            ws.pages.push(page);
        }
    }

    if ws.pages.is_empty() {
        return Err("No whiteboard pages found inside ZIP archive".to_string());
    }
    ws.normalize_hierarchy(tombstones);
    Ok(ws)
}

/// Merge an imported workspace (from `.zip`, `.json`, or `.excalidraw`) into an existing workspace
/// without clobbering unrelated user notebooks or pages. Returns the number of pages imported.
pub fn merge_imported_workspace(
    target: &mut NotebookWorkspace,
    incoming: NotebookWorkspace,
    now: u64,
    tombstones: &HashMap<String, u64>,
) -> usize {
    let mut folder_remap: HashMap<String, String> = HashMap::new();
    for mut folder in incoming.folders {
        if let Some(existing) = target
            .folders
            .iter()
            .find(|f| f.id == folder.id || f.name.eq_ignore_ascii_case(&folder.name))
        {
            folder_remap.insert(folder.id, existing.id.clone());
        } else {
            folder.order = target
                .folders
                .iter()
                .map(|f| f.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            folder.updated_at = now;
            folder_remap.insert(folder.id.clone(), folder.id.clone());
            target.folders.push(folder);
        }
    }

    let mut book_remap: HashMap<String, String> = HashMap::new();
    for mut book in incoming.notebooks {
        let mapped_folder = book
            .folder_id
            .as_ref()
            .and_then(|fid| folder_remap.get(fid).cloned())
            .or(book.folder_id);
        if let Some(existing) = target.notebooks.iter().find(|b| {
            b.id == book.id
                || (b.folder_id == mapped_folder && b.name.eq_ignore_ascii_case(&book.name))
        }) {
            book_remap.insert(book.id, existing.id.clone());
        } else {
            book.folder_id = mapped_folder;
            book.order = target
                .notebooks
                .iter()
                .map(|b| b.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            book.updated_at = now;
            book_remap.insert(book.id.clone(), book.id.clone());
            target.notebooks.push(book);
        }
    }

    let mut first_imported: Option<String> = None;
    let mut count = 0usize;
    for (idx, mut page) in incoming.pages.into_iter().enumerate() {
        let mapped_book = page
            .notebook_id
            .as_ref()
            .and_then(|bid| book_remap.get(bid).cloned())
            .or(page.notebook_id);
        let mapped_folder = mapped_book
            .as_ref()
            .and_then(|bid| target.notebooks.iter().find(|b| &b.id == bid))
            .and_then(|b| b.folder_id.clone());
        if target.pages.iter().any(|p| p.id == page.id) {
            page.id = format!("{}_imp_{now}_{idx}", page.id);
        }
        page.notebook_id = mapped_book;
        page.folder_id = mapped_folder;
        page.is_draft = false;
        page.order = target
            .pages
            .iter()
            .filter(|p| p.notebook_id == page.notebook_id)
            .map(|p| p.order)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        page.updated_at = now;
        if first_imported.is_none() {
            first_imported = Some(page.id.clone());
        }
        target.pages.push(page);
        count += 1;
    }

    for mut note in incoming.quick_notes {
        if !target.quick_notes.iter().any(|n| n.id == note.id) {
            note.updated_at = now;
            target.quick_notes.push(note);
        }
    }

    if let Some(pid) = first_imported {
        target.active_page_id = Some(pid);
    }
    target.updated_at = now;
    target.normalize_hierarchy(tombstones);
    count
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
