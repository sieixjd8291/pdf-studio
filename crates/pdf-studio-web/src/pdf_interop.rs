//! Thin `wasm-bindgen` PDF.js rasterizer bridge + 100% Pure-Rust image cropping,
//! 90°/180°/270° page rotation, orientation auto-correction (`pdf-studio-orient`),
//! Book Chapter Mapping (`pdf-studio-core::book_pagination`), Question Detection
//! (`pdf-studio-core::question_detector`), and PDF/ZIP export (`pdf-studio-export`).

use crate::storage::{get_gemini_api_key, GEMINI_KEY_HEADER};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, GenericImageView, ImageEncoder};
use pdf_studio_core::book_pagination::{
    detect_chapter_opener_line, is_toc_header_line, parse_toc_entry_line,
    resolve_chapters_from_toc_hits, TocLineHit,
};
use pdf_studio_core::question_detector::{
    detect_questions_from_text_items, DetectedQuestionBox, PageDetectionResult, TextItemBounds,
};
use pdf_studio_core::types::{
    BookChapter, BookMappingResult, ChapterSource, ExportFormat, NamingScheme, QuestionDetection,
};
use pdf_studio_export::pdf_writer::{
    build_pdf_from_pages, jpeg_dimensions, IncrementalPdfWriter, PdfBookmark, PdfImagePage,
};
use pdf_studio_export::zip_writer::ZipBuilder;
use pdf_studio_orient::{
    analyze_and_correct_buffer_orientation, analyze_rgba_orientation, normalize_exif_buffer,
    OrientationEngineOptions,
};
use serde::Deserialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfOutlineEntry {
    pub title: String,
    pub page_number: u32,
    #[serde(default)]
    pub depth: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedPdfInfo {
    pub handle: u32,
    pub num_pages: u32,
    pub base_width: f64,
    pub base_height: f64,
    #[serde(default)]
    pub outlines: Vec<PdfOutlineEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedPageText {
    pub width: u32,
    pub height: u32,
    pub items: Vec<TextItemBounds>,
}

#[derive(Debug, Clone)]
pub struct CroppedQuestionAssets {
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
    pub jpg_bytes: Vec<u8>,
    pub pdf_bytes: Vec<u8>,
    pub png_data_url: String,
    pub jpg_data_url: String,
    pub pdf_data_url: String,
}

#[path = "browser/mod.rs"]
pub(crate) mod browser;

pub async fn open_pdf_document(bytes: &[u8]) -> Result<OpenedPdfInfo, String> {
    browser::pdf::open_document(bytes).await
}

pub(crate) async fn open_raster_pdf_document(data: js_sys::Uint8Array) -> Result<(u32, u32), String> {
    browser::pdf::open_raster_document(data).await
}

pub(crate) async fn open_raster_pdf_file_document(file: &web_sys::File) -> Result<(u32, u32), String> {
    browser::pdf::open_raster_file_document(file).await
}

pub(crate) async fn cleanup_pdf_document(handle: u32) {
    browser::pdf::cleanup_document(handle).await;
}

pub fn close_pdf_document(handle: u32) {
    browser::pdf::close_document(handle);
}

pub async fn extract_pdf_page_text(
    handle: u32,
    page_number: u32,
    scale: f64,
) -> Result<ExtractedPageText, String> {
    browser::pdf::extract_text(handle, page_number, scale).await
}

pub async fn render_pdf_page_to_canvas(
    handle: u32,
    page_number: u32,
    scale: f64,
    canvas: &web_sys::HtmlCanvasElement,
) -> Result<(), String> {
    browser::pdf::render_to_canvas(handle, page_number, scale, canvas).await
}

pub async fn render_pdf_page_jpeg_bytes(
    handle: u32,
    page_number: u32,
    scale: f64,
) -> Result<Vec<u8>, String> {
    render_pdf_page_jpeg_bytes_capped(handle, page_number, scale, 0, 0.95).await
}

pub async fn render_pdf_page_jpeg_bytes_capped(
    handle: u32,
    page_number: u32,
    scale: f64,
    max_edge: u32,
    quality: f64,
) -> Result<Vec<u8>, String> {
    browser::pdf::render_jpeg(handle, page_number, scale, max_edge, quality).await
}

pub async fn render_pdf_page_png_bytes_capped(
    handle: u32,
    page_number: u32,
    scale: f64,
    max_edge: u32,
) -> Result<Vec<u8>, String> {
    browser::pdf::render_png(handle, page_number, scale, max_edge).await
}

pub(crate) async fn render_pdf_page_for_import(
    handle: u32,
    page_number: u32,
    scale: f64,
    max_edge: u32,
    quality: f64,
) -> Result<(Vec<u8>, u32, u32, String), String> {
    browser::pdf::render_jpeg_for_import(handle, page_number, scale, max_edge, quality).await
}

/* --------------------------------------------------------------------------
   Browser Download, Blob URL & Clipboard Utilities
   -------------------------------------------------------------------------- */

pub fn create_blob_url(bytes: &[u8], mime: &str) -> Result<String, String> {
    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.buffer());
    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type(mime);
    let blob = web_sys::Blob::new_with_buffer_source_sequence_and_options(&parts, &bag)
        .map_err(|_| "Failed to construct Blob.")?;
    web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "Failed to create object URL.".to_string())
}

pub fn revoke_blob_url(url: &str) {
    let _ = web_sys::Url::revoke_object_url(url);
}

pub fn revoke_blob_url_delayed(url: String, delay_ms: i32) {
    if let Some(win) = web_sys::window() {
        let cb = wasm_bindgen::closure::Closure::once(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            delay_ms.max(0),
        );
        cb.forget();
    } else {
        revoke_blob_url(&url);
    }
}

pub fn download_bytes(bytes: &[u8], mime: &str, filename: &str) -> Result<(), String> {
    let url = create_blob_url(bytes, mime)?;
    let win = web_sys::window().ok_or_else(|| "Window unavailable".to_string())?;
    let doc = win
        .document()
        .ok_or_else(|| "Document unavailable".to_string())?;
    let el = doc
        .create_element("a")
        .map_err(|_| "Failed to create anchor")?;
    let anchor: web_sys::HtmlAnchorElement =
        el.dyn_into().map_err(|_| "Anchor cast failed")?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    if let Some(body) = doc.body() {
        let _ = body.append_child(&anchor);
        anchor.click();
        let _ = body.remove_child(&anchor);
    } else {
        anchor.click();
    }
    revoke_blob_url_delayed(url, 4000);
    Ok(())
}

pub fn download_data_url(data_url: &str, filename: &str) -> Result<(), String> {
    let bytes = decode_data_url_bytes(data_url)?;
    let mime = if data_url.starts_with("data:image/png") {
        "image/png"
    } else if data_url.starts_with("data:application/pdf") {
        "application/pdf"
    } else {
        "image/jpeg"
    };
    download_bytes(&bytes, mime, filename)
}

pub async fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let win = web_sys::window().ok_or_else(|| "Window unavailable".to_string())?;
    let promise = win.navigator().clipboard().write_text(text);
    if JsFuture::from(promise).await.is_ok() {
        return Ok(());
    }
    // Fallback for restricted iframe/clipboard permissions
    if let Some(doc) = win.document() {
        if let Ok(el) = doc.create_element("textarea") {
            if let Ok(ta) = el.dyn_into::<web_sys::HtmlTextAreaElement>() {
                ta.set_value(text);
                let _ = ta.set_attribute(
                    "style",
                    "position:fixed;left:-9999px;top:-9999px;opacity:0;",
                );
                if let Some(body) = doc.body() {
                    let _ = body.append_child(&ta);
                    ta.select();
                    let ok = js_sys::Reflect::get(&doc, &JsValue::from_str("execCommand"))
                        .ok()
                        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                        .and_then(|f| f.call1(&doc, &JsValue::from_str("copy")).ok())
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let _ = body.remove_child(&ta);
                    if ok {
                        return Ok(());
                    }
                }
            }
        }
    }
    Err("Could not write to clipboard.".to_string())
}

pub async fn copy_image_data_url_to_clipboard(data_url: &str) -> Result<(), String> {
    let raw = decode_data_url_bytes(data_url)?;
    let png_bytes = if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        raw
    } else {
        let img = image::load_from_memory(&raw)
            .map_err(|e| format!("Failed to decode image for clipboard: {e}"))?;
        let (w, h) = img.dimensions();
        let rgba = img.to_rgba8();
        let mut buf = Vec::new();
        PngEncoder::new(&mut buf)
            .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
            .map_err(|e| format!("PNG encode failed: {e}"))?;
        buf
    };

    let win = web_sys::window().ok_or_else(|| "Window unavailable".to_string())?;
    let u8_arr = js_sys::Uint8Array::from(png_bytes.as_slice());
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.buffer());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("image/png");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts)
        .map_err(|_| "Failed to create clipboard image blob.".to_string())?;

    let item_ctor = js_sys::Reflect::get(&win, &JsValue::from_str("ClipboardItem"))
        .map_err(|_| "ClipboardItem unsupported in this browser.".to_string())?;
    let item_fn: js_sys::Function = item_ctor
        .dyn_into()
        .map_err(|_| "ClipboardItem constructor unavailable.".to_string())?;
    let record = js_sys::Object::new();
    js_sys::Reflect::set(&record, &JsValue::from_str("image/png"), &blob)
        .map_err(|_| "Failed to prepare clipboard payload.".to_string())?;
    let item_args = js_sys::Array::of1(&record);
    let item = js_sys::Reflect::construct(&item_fn, &item_args)
        .map_err(|_| "Failed to construct ClipboardItem.".to_string())?;
    let items = js_sys::Array::of1(&item);

    let clipboard = win.navigator().clipboard();
    let write_fn = js_sys::Reflect::get(&clipboard, &JsValue::from_str("write"))
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        .ok_or_else(|| "Clipboard image write unsupported in this browser.".to_string())?;
    let promise = write_fn
        .call1(&clipboard, &items)
        .map_err(|_| "Clipboard image write failed.".to_string())?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "Clipboard write did not return a Promise.".to_string())?;
    JsFuture::from(promise)
        .await
        .map_err(|_| "Browser denied clipboard image write — use Download instead.".to_string())?;
    Ok(())
}

pub fn encode_data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", BASE64.encode(bytes))
}

pub fn decode_data_url_bytes(data_url: &str) -> Result<Vec<u8>, String> {
    let b64 = data_url
        .split_once(";base64,")
        .map(|(_, r)| r)
        .unwrap_or(data_url);
    BASE64
        .decode(b64.trim())
        .map_err(|e| format!("Invalid base64 data URL: {e}"))
}

/* --------------------------------------------------------------------------
   Pure-Rust Image Orientation, Rotation & Question Cropping
   -------------------------------------------------------------------------- */

#[allow(dead_code)]
pub fn auto_orient_image_bytes(bytes: &[u8]) -> (Vec<u8>, u32, u32, u16, String) {
    let opts = OrientationEngineOptions::default();
    if let Ok(res) = analyze_and_correct_buffer_orientation(bytes, &opts) {
        let angle = res.detected_rotation.as_u16();
        let reason = res.reason;
        if angle == 0 && !res.exif_applied {
            if let Ok(img) = image::load_from_memory(bytes) {
                let (w, h) = img.dimensions();
                return (bytes.to_vec(), w, h, 0, reason);
            }
        }
        if let Some(out_bytes) = res.corrected_buffer {
            if let Ok(img) = image::load_from_memory(&out_bytes) {
                let (w, h) = img.dimensions();
                return (out_bytes, w, h, angle, reason);
            }
        }
    }
    if let Ok(img) = image::load_from_memory(bytes) {
        let (w, h) = img.dimensions();
        return (bytes.to_vec(), w, h, 0, "Upright".to_string());
    }
    (bytes.to_vec(), 800, 1000, 0, "Raw".to_string())
}

pub fn normalize_exif_image_bytes(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    normalize_exif_buffer(bytes)
        .ok()
        .map(|(out_bytes, w, h, _, _)| (out_bytes, w, h))
}

pub fn preload_orient_model() {
    browser::orientation::preload();
}

/// Yields control back to the browser event loop / paint cycle so heavy synchronous
/// Rust WASM loops (CV, handwriting rendering, PDF/ZIP export) keep the UI responsive.
pub async fn yield_to_ui() {
    browser::yield_to_main().await;
}

pub(crate) async fn try_neural_orientation(rgba: &[u8], width: u32, height: u32) -> Option<(u16, f64)> {
    browser::orientation::detect(rgba, width, height).await
}

/// Hybrid document orientation detector: runs the cached on-device `PP-LCNet_x1_0_doc_ori`
/// ONNX neural classifier first (99%+ accuracy across 0°/90°/180°/270° on handwritten notes,
/// diagrams, and 2-page spreads), with automatic fallback to the pure-Rust CV engine when
/// offline before initial cache or on low-confidence blank frames.
pub async fn detect_rgba_orientation_smart(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> (u16, String, bool) {
    if let Some((angle, conf)) = try_neural_orientation(rgba, width, height).await {
        if conf >= 0.45 {
            return (
                angle,
                format!("Neural doc-ori ({:.0}%)", conf * 100.0),
                true,
            );
        }
    }
    let (angle, reason) = detect_rgba_orientation_angle(rgba, width, height);
    (angle, reason, false)
}

/// Async neural-first image auto-orientation using `PP-LCNet_x1_0_doc_ori` ONNX model
/// (with automatic fallback to pure-Rust CV). Applies EXIF normalization first, runs
/// orientation detection on a <=768px RGBA copy, and rotates the full-resolution image
/// clockwise when correction is needed.
pub async fn auto_orient_image_bytes_smart(bytes: &[u8]) -> (Vec<u8>, u32, u32, u16, String) {
    yield_to_ui().await;
    let working_bytes = match normalize_exif_image_bytes(bytes) {
        Some((out, _, _)) => out,
        None => bytes.to_vec(),
    };

    let Ok(img) = image::load_from_memory(&working_bytes) else {
        return (working_bytes, 800, 1000, 0, "Raw".to_string());
    };
    let (orig_w, orig_h) = img.dimensions();

    let (angle, reason) = {
        let max_dim = orig_w.max(orig_h);
        let analysis_img = if max_dim > 768 {
            img.resize(768, 768, image::imageops::FilterType::Triangle)
        } else {
            img.clone()
        };
        let rgba = analysis_img.to_rgba8();
        drop(analysis_img);
        let (aw, ah) = rgba.dimensions();
        yield_to_ui().await;
        let (angle, reason, _used_neural) =
            detect_rgba_orientation_smart(rgba.as_raw(), aw, ah).await;
        (angle % 360, reason)
    };
    if angle == 0 {
        return (working_bytes, orig_w, orig_h, 0, reason);
    }

    yield_to_ui().await;
    let rotated = match angle {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    let (rw, rh) = rotated.dimensions();
    let rgb = rotated.to_rgb8();
    drop(rotated);
    let mut jpg = Vec::with_capacity(((rw as usize) * (rh as usize) / 6).max(4096));
    if JpegEncoder::new_with_quality(&mut jpg, 96)
        .write_image(&rgb, rw, rh, image::ExtendedColorType::Rgb8)
        .is_ok()
    {
        return (jpg, rw, rh, angle, reason);
    }

    (working_bytes, orig_w, orig_h, 0, reason)
}

pub fn detect_rgba_orientation_angle(rgba: &[u8], width: u32, height: u32) -> (u16, String) {
    let opts = OrientationEngineOptions {
        return_rotated_buffer: false,
        ..OrientationEngineOptions::default()
    };
    let res = analyze_rgba_orientation(rgba, width, height, &opts);
    (res.detected_rotation.as_u16(), res.reason)
}

pub fn rotate_data_url_90(data_url: &str, cw_deg: u16) -> Result<(String, u32, u32), String> {
    let bytes = decode_data_url_bytes(data_url)?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("Image decode error: {e}"))?;
    let rotated: DynamicImage = match cw_deg % 360 {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    let (w, h) = rotated.dimensions();
    let rgb = rotated.to_rgb8();
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, 96)
        .write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok((encode_data_url("image/jpeg", &jpg), w, h))
}

pub fn rotate_box_2d(box_2d: [i32; 4], cw_deg: u16) -> [i32; 4] {
    let [ymin, xmin, ymax, xmax] = box_2d;
    match cw_deg % 360 {
        90 => [xmin, 1000 - ymax, xmax, 1000 - ymin],
        180 => [1000 - ymax, 1000 - xmax, 1000 - ymin, 1000 - xmin],
        270 => [1000 - xmax, ymin, 1000 - xmin, ymax],
        _ => box_2d,
    }
}

pub fn crop_question_from_page_bytes(
    page_bytes: &[u8],
    box_2d: [i32; 4],
) -> Result<CroppedQuestionAssets, String> {
    let img =
        image::load_from_memory(page_bytes).map_err(|e| format!("Page image decode failed: {e}"))?;
    crop_question_from_dynamic_image(&img, box_2d)
}

pub fn crop_question_from_dynamic_image(
    img: &DynamicImage,
    box_2d: [i32; 4],
) -> Result<CroppedQuestionAssets, String> {
    let (iw, ih) = img.dimensions();
    let ymin = box_2d[0].clamp(0, 995) as f64;
    let xmin = box_2d[1].clamp(0, 995) as f64;
    let ymax = box_2d[2].clamp((ymin as i32) + 5, 1000) as f64;
    let xmax = box_2d[3].clamp((xmin as i32) + 5, 1000) as f64;

    let x = ((xmin / 1000.0) * (iw as f64)).floor().max(0.0) as u32;
    let y = ((ymin / 1000.0) * (ih as f64)).floor().max(0.0) as u32;
    let w = (((xmax - xmin) / 1000.0) * (iw as f64))
        .ceil()
        .max(1.0)
        .min((iw.saturating_sub(x)) as f64) as u32;
    let h = (((ymax - ymin) / 1000.0) * (ih as f64))
        .ceil()
        .max(1.0)
        .min((ih.saturating_sub(y)) as f64) as u32;

    let sub = img.crop_imm(x, y, w.max(1), h.max(1));
    let rgba = sub.to_rgba8();
    let rgb = sub.to_rgb8();

    let mut png_bytes = Vec::new();
    PngEncoder::new(&mut png_bytes)
        .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;

    let mut jpg_bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg_bytes, 96)
        .write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;

    // Build standalone 1-page PDF-1.4 with pure-Rust `pdf_studio_export`
    let pt_w = ((w as f32) * 0.75).clamp(144.0, 595.28);
    let pt_h = ((h as f32) * (pt_w / (w.max(1) as f32))).max(72.0);
    let pdf_page = PdfImagePage {
        jpeg_bytes: jpg_bytes.clone(),
        pixel_width: w,
        pixel_height: h,
        width_pt: pt_w,
        height_pt: pt_h,
        draw_rect: None,
    };
    let pdf_bytes = build_pdf_from_pages(&[pdf_page], &[]);

    Ok(CroppedQuestionAssets {
        width: w,
        height: h,
        png_data_url: encode_data_url("image/png", &png_bytes),
        jpg_data_url: encode_data_url("image/jpeg", &jpg_bytes),
        pdf_data_url: encode_data_url("application/pdf", &pdf_bytes),
        png_bytes,
        jpg_bytes,
        pdf_bytes,
    })
}

pub fn format_question_filename(
    q: &QuestionDetection,
    fmt: ExportFormat,
    scheme: NamingScheme,
) -> String {
    let ext = match fmt {
        ExportFormat::Png => "png",
        ExportFormat::Jpg => "jpg",
        ExportFormat::Pdf => "pdf",
    };
    let clean_label: String = q
        .question_number_raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let stem = match scheme {
        NamingScheme::Index => format!("question_{:02}", q.question_index),
        NamingScheme::Label => {
            if clean_label.is_empty() {
                format!("question_{:02}", q.question_index)
            } else {
                format!("{:02}_{clean_label}", q.question_index)
            }
        }
        NamingScheme::PageIndex => {
            format!("p{:02}_q{:02}", q.page_number, q.question_index)
        }
    };
    format!("{stem}.{ext}")
}

pub fn build_questions_zip_bytes(
    questions: &[QuestionDetection],
    format_mode: &str, // "jpg" | "png" | "pdf" | "all"
    scheme: NamingScheme,
) -> Vec<u8> {
    let mut zip = ZipBuilder::new();
    for q in questions {
        let write_fmt = |zip: &mut ZipBuilder, fmt: ExportFormat, prefix: &str| {
            let data_url = match fmt {
                ExportFormat::Png => q.png_data_url.as_deref(),
                ExportFormat::Jpg => q.jpg_data_url.as_deref().or(q.png_data_url.as_deref()),
                ExportFormat::Pdf => q.pdf_data_url.as_deref(),
            };
            if let Some(url) = data_url {
                if let Ok(bytes) = decode_data_url_bytes(url) {
                    let fname = format_question_filename(q, fmt, scheme);
                    let path = if prefix.is_empty() {
                        fname
                    } else {
                        format!("{prefix}/{fname}")
                    };
                    zip.add_file(&path, bytes);
                }
            } else if fmt == ExportFormat::Pdf {
                // Generate PDF on the fly from JPG/PNG crop if pdf_data_url wasn't pre-populated
                if let Some(img_url) = q.jpg_data_url.as_deref().or(q.png_data_url.as_deref()) {
                    if let Ok(img_bytes) = decode_data_url_bytes(img_url) {
                        if let Ok(img) = image::load_from_memory(&img_bytes) {
                            let (w, h) = img.dimensions();
                            let mut jpg = Vec::new();
                            let rgb = img.to_rgb8();
                            if JpegEncoder::new_with_quality(&mut jpg, 96)
                                .write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
                                .is_ok()
                            {
                                let pt_w = ((w as f32) * 0.75).clamp(144.0, 595.28);
                                let pt_h = ((h as f32) * (pt_w / (w.max(1) as f32))).max(72.0);
                                let pdf_bytes = build_pdf_from_pages(
                                    &[PdfImagePage {
                                        jpeg_bytes: jpg,
                                        pixel_width: w,
                                        pixel_height: h,
                                        width_pt: pt_w,
                                        height_pt: pt_h,
                                        draw_rect: None,
                                    }],
                                    &[],
                                );
                                let fname = format_question_filename(q, ExportFormat::Pdf, scheme);
                                let path = if prefix.is_empty() {
                                    fname
                                } else {
                                    format!("{prefix}/{fname}")
                                };
                                zip.add_file(&path, pdf_bytes);
                            }
                        }
                    }
                }
            }
        };

        match format_mode {
            "png" => write_fmt(&mut zip, ExportFormat::Png, ""),
            "pdf" => write_fmt(&mut zip, ExportFormat::Pdf, ""),
            "all" => {
                write_fmt(&mut zip, ExportFormat::Jpg, "jpg");
                write_fmt(&mut zip, ExportFormat::Png, "png");
                write_fmt(&mut zip, ExportFormat::Pdf, "pdf");
            }
            _ => write_fmt(&mut zip, ExportFormat::Jpg, ""),
        }
    }
    zip.finish()
}

/* --------------------------------------------------------------------------
   Pure-Rust Book Chapter Discovery & PDF Range Exporter
   -------------------------------------------------------------------------- */

pub fn sanitize_export_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .take(60)
        .collect();
    if cleaned.is_empty() {
        "book".to_string()
    } else {
        cleaned
    }
}

pub fn format_book_mapping_to_json(mapping: &BookMappingResult) -> String {
    serde_json::to_string_pretty(mapping).unwrap_or_else(|_| "{}".to_string())
}

/// Phase 1 (instant): build the mapping from built-in PDF outline bookmarks only,
/// so the mapper UI opens without any page-by-page scanning. Returns an empty
/// chapter list (never a full-document range) when no outline exists.
pub fn run_book_mapping_outline_phase(book_title: &str, info: &OpenedPdfInfo) -> BookMappingResult {
    let total_pages = info.num_pages.max(1);

    if info.outlines.len() >= 2 {
        let mut sorted = info.outlines.clone();
        sorted.sort_by_key(|o| o.page_number);
        sorted.dedup_by_key(|o| o.page_number);
        let mut chapters = Vec::new();
        for (i, entry) in sorted.iter().enumerate() {
            let start = entry.page_number.clamp(1, total_pages);
            let end = sorted
                .get(i + 1)
                .map(|next| next.page_number.saturating_sub(1).max(start))
                .unwrap_or(total_pages)
                .min(total_pages);
            chapters.push(BookChapter {
                chapter_index: (i + 1) as i32,
                chapter_title: entry.title.clone(),
                start_page: start,
                end_page: end,
                page_count: Some(end.saturating_sub(start) + 1),
                first_page_preview: None,
                last_page_preview: None,
                source: Some(ChapterSource::Outline),
            });
        }
        return BookMappingResult {
            book_title: book_title.to_string(),
            total_discovered_chapters: chapters.len(),
            chapters,
            total_pages: Some(total_pages),
            detection_method: Some("outline".to_string()),
            execution_time_ms: None,
        };
    }

    BookMappingResult {
        book_title: book_title.to_string(),
        total_discovered_chapters: 0,
        chapters: Vec::new(),
        total_pages: Some(total_pages),
        detection_method: Some("none".to_string()),
        execution_time_ms: None,
    }
}

/// Phase 2 (background): scan front-matter TOC + full-book heading openers in
/// pure Rust, yielding to the UI between pages so a 1,500-page document never
/// blocks interaction. Returns `None` when nothing could be detected (the user
/// then adds chapters manually). Never creates a full-document fallback range.
pub async fn run_book_mapping_scan_phase(
    book_title: &str,
    info: &OpenedPdfInfo,
    mut on_progress: impl FnMut(u32, u32, String),
) -> Option<BookMappingResult> {
    let total_pages = info.num_pages.max(1);

    let mut toc_hits: Vec<TocLineHit> = Vec::new();
    let mut opener_pages: Vec<(u32, String)> = Vec::new();
    let mut in_toc_window = 0u32;

    let scan_limit = total_pages.min(450);
    for p in 1..=scan_limit {
        if p == 1 || p % 8 == 0 || p == scan_limit {
            on_progress(
                p,
                scan_limit,
                format!("Scanning page {p} of {scan_limit} for TOC & chapter headings…"),
            );
        }
        if p % 4 == 0 {
            yield_to_ui().await;
        }
        let Ok(page_text) = extract_pdf_page_text(info.handle, p, 1.0).await else {
            continue;
        };
        // Group raw items roughly by Y into lines
        let mut items = page_text.items;
        items.sort_by(|a, b| {
            let dy = a.pixel_ymin - b.pixel_ymin;
            if dy.abs() > 5.0 {
                dy.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                a.pixel_xmin
                    .partial_cmp(&b.pixel_xmin)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        });
        let mut lines: Vec<(f64, String)> = Vec::new();
        for it in items {
            if let Some(last) = lines.last_mut().filter(|(ly, _)| (*ly - it.pixel_ymin).abs() < 8.0) {
                last.1.push(' ');
                last.1.push_str(it.text.trim());
            } else {
                lines.push((it.pixel_ymin, it.text.trim().to_string()));
            }
        }

        if p <= 30 {
            for (_, ln) in &lines {
                if is_toc_header_line(ln) {
                    in_toc_window = 6;
                } else if in_toc_window > 0 {
                    if let Some(hit) = parse_toc_entry_line(ln) {
                        toc_hits.push(hit);
                    }
                }
            }
            in_toc_window = in_toc_window.saturating_sub(1);
        }

        // Top 38% of page for chapter opener headings
        let top_cutoff = (page_text.height.max(1) as f64) * 0.38;
        for (ly, ln) in lines.iter().take(8) {
            if *ly <= top_cutoff {
                if let Some((title, _conf)) = detect_chapter_opener_line(ln) {
                    opener_pages.push((p, title));
                    break;
                }
            }
        }
    }

    if toc_hits.len() >= 2 {
        let mut offsets = Vec::new();
        for hit in &toc_hits {
            if let Some((phys, _)) = opener_pages.iter().find(|(_, t)| {
                t.to_ascii_lowercase()
                    .contains(&hit.title.to_ascii_lowercase())
            }) {
                offsets.push((hit.printed_page, *phys));
            }
        }
        let resolved = resolve_chapters_from_toc_hits(book_title, &toc_hits, &offsets, total_pages);
        let chapters: Vec<BookChapter> = resolved
            .chapters
            .into_iter()
            .filter_map(|c| {
                let s = c.start_page?;
                let e = c.end_page.unwrap_or(total_pages).max(s);
                Some(BookChapter {
                    chapter_index: c.chapter_index as i32,
                    chapter_title: c.chapter_title,
                    start_page: s,
                    end_page: e,
                    page_count: Some(e.saturating_sub(s) + 1),
                    first_page_preview: None,
                    last_page_preview: None,
                    source: Some(ChapterSource::Toc),
                })
            })
            .collect();
        if !chapters.is_empty() {
            return Some(BookMappingResult {
                book_title: book_title.to_string(),
                total_discovered_chapters: chapters.len(),
                chapters,
                total_pages: Some(total_pages),
                detection_method: Some("toc".to_string()),
                execution_time_ms: None,
            });
        }
    }

    if !opener_pages.is_empty() {
        let mut chapters = Vec::new();
        for (i, (start, title)) in opener_pages.iter().enumerate() {
            let end = opener_pages
                .get(i + 1)
                .map(|(ns, _)| ns.saturating_sub(1).max(*start))
                .unwrap_or(total_pages)
                .min(total_pages);
            chapters.push(BookChapter {
                chapter_index: (i + 1) as i32,
                chapter_title: title.clone(),
                start_page: *start,
                end_page: end,
                page_count: Some(end.saturating_sub(*start) + 1),
                first_page_preview: None,
                last_page_preview: None,
                source: Some(ChapterSource::Heading),
            });
        }
        return Some(BookMappingResult {
            book_title: book_title.to_string(),
            total_discovered_chapters: chapters.len(),
            chapters,
            total_pages: Some(total_pages),
            detection_method: Some("heading".to_string()),
            execution_time_ms: None,
        });
    }

    // No fallback chapter range: detection found nothing, so the mapper opens
    // with an empty chapter list and the user adds ranges manually.
    None
}

pub async fn detect_chapter_title_on_pdf_page(handle: u32, page_number: u32) -> Option<String> {
    if let Ok(page_text) = extract_pdf_page_text(handle, page_number, 1.0).await {
        let mut items = page_text.items;
        items.sort_by(|a, b| {
            a.pixel_ymin
                .partial_cmp(&b.pixel_ymin)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for it in items.iter().take(12) {
            if let Some((title, _)) = detect_chapter_opener_line(&it.text) {
                return Some(title);
            }
        }
        if let Some(first) = items.into_iter().find(|i| i.text.trim().len() >= 4) {
            return Some(first.text.trim().chars().take(90).collect());
        }
    }

    // Scanned page fallback -> POST `/api/detect-chapter-title`
    let jpeg = render_pdf_page_jpeg_bytes(handle, page_number, 1.35).await.ok()?;
    let b64 = BASE64.encode(&jpeg);
    let body = serde_json::json!({
        "pageImageBase64": b64,
        "mimeType": "image/jpeg",
        "pageNumber": page_number,
    })
    .to_string();
    let resp_text = post_json_api("/api/detect-chapter-title", &body).await.ok()?;
    #[derive(Deserialize)]
    struct TitleRes {
        title: Option<String>,
    }
    serde_json::from_str::<TitleRes>(&resp_text)
        .ok()
        .and_then(|r| r.title)
        .filter(|t| !t.trim().is_empty())
}

pub async fn export_chapter_pdf_bytes(
    handle: u32,
    chapter: &BookChapter,
    total_pages: u32,
) -> Result<Vec<u8>, String> {
    let start = chapter.start_page.clamp(1, total_pages.max(1));
    let end = chapter.end_page.clamp(start, total_pages.max(start));
    let page_count = (end - start + 1) as usize;
    let render_scale = crate::storage::load_settings().render_scale.clamp(2, 3) as f64;
    let mut writer = IncrementalPdfWriter::with_capacity(page_count, page_count * 160_000);
    for p in start..=end {
        let jpeg = render_pdf_page_jpeg_bytes(handle, p, render_scale).await?;
        let (pw, ph) = jpeg_dimensions(&jpeg).unwrap_or((1000, 1400));
        let width_pt = 595.28f32;
        let height_pt = if pw > 0 {
            (width_pt * ((ph as f32) / (pw as f32))).max(72.0)
        } else {
            841.89
        };
        let page = PdfImagePage {
            jpeg_bytes: jpeg.as_slice(),
            pixel_width: pw,
            pixel_height: ph,
            width_pt,
            height_pt,
            draw_rect: None,
        };
        writer.push_page(&page);
        drop(jpeg);
        yield_to_ui().await;
    }
    Ok(writer.finish(&[PdfBookmark {
        title: chapter.chapter_title.clone(),
        page_index: 0,
    }]))
}

/* --------------------------------------------------------------------------
   API Helper & Scanned Question Detection Fallback
   -------------------------------------------------------------------------- */

pub async fn post_json_api(path: &str, body: &str) -> Result<String, String> {
    post_json_api_with_signal(path, body, None).await
}

pub async fn post_json_api_with_signal(
    path: &str,
    body: &str,
    signal: Option<&web_sys::AbortSignal>,
) -> Result<String, String> {
    let win = web_sys::window().ok_or_else(|| "Window unavailable".to_string())?;
    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    if let Some(sig) = signal {
        opts.set_signal(Some(sig));
    }
    let headers = web_sys::Headers::new().map_err(|_| "Headers init failed")?;
    let _ = headers.set("Content-Type", "application/json");
    let key = get_gemini_api_key();
    if !key.is_empty() {
        let _ = headers.set(GEMINI_KEY_HEADER, &key);
    }
    opts.set_headers(&headers);
    opts.set_body(&JsValue::from_str(body));

    let req = web_sys::Request::new_with_str_and_init(path, &opts)
        .map_err(|_| "Request creation failed")?;
    let resp_val = JsFuture::from(win.fetch_with_request(&req))
        .await
        .map_err(|_| {
            if signal.map(|s| s.aborted()).unwrap_or(false) {
                "__ABORTED__".to_string()
            } else {
                "Network request failed".to_string()
            }
        })?;
    let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| "Invalid Response")?;
    let text_val = JsFuture::from(resp.text().map_err(|_| "Body read error")?)
        .await
        .map_err(|_| "Body stream error")?;
    let text = text_val.as_string().unwrap_or_default();
    if !resp.ok() {
        return Err(if text.is_empty() {
            format!("HTTP {}", resp.status())
        } else {
            text
        });
    }
    Ok(text)
}

pub async fn detect_questions_hybrid(
    page_number: u32,
    width: u32,
    height: u32,
    text_items: &[TextItemBounds],
    jpeg_bytes: &[u8],
) -> PageDetectionResult {
    let local = detect_questions_from_text_items(page_number, width, height, text_items);
    if !local.questions.is_empty() {
        return local;
    }

    // Fallback to Rust backend `/api/detect-questions` for scanned image-only pages
    let payload = serde_json::json!({
        "pageNumber": page_number,
        "pageImageBase64": BASE64.encode(jpeg_bytes),
        "mimeType": "image/jpeg",
    })
    .to_string();
    if let Ok(resp_json) = post_json_api("/api/detect-questions", &payload).await {
        if let Ok(api_res) = serde_json::from_str::<PageDetectionResult>(&resp_json) {
            if !api_res.questions.is_empty() {
                return api_res;
            }
        }
    }

    // Ensure scanned image still yields an editable full-page crop when offline/no API key
    if text_items.is_empty() {
        return PageDetectionResult {
            page_number,
            detected_layout: "scanned-image".to_string(),
            page_quality_score: 0.9,
            questions: vec![DetectedQuestionBox {
                question_number_raw: format!("Page {page_number}"),
                normalized_index: 1,
                title_summary: format!("Scanned page {page_number} — adjust crop or draw boxes"),
                box_2d: [40, 40, 960, 960],
                has_diagram: false,
                diagram_types: Vec::new(),
                confidence: 0.85,
                sub_parts_detected: Vec::new(),
                warnings: vec![
                    "Image-only scan detected. Use Adjust crop to split individual questions."
                        .to_string(),
                ],
            }],
            page_warnings: Vec::new(),
        };
    }

    local
}
