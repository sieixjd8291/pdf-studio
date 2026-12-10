//! Pure-Rust Leptos 0.7 Question Extractor Gallery, `QuestionCard`, `BoundingBoxEditor`,
//! and `FullscreenModal` (`QuestionCard.tsx`, `BoundingBoxEditor.tsx`, `FullscreenModal.tsx` ports).

use crate::components::modal::{ConfirmDialog, Modal};
use crate::components::toast::use_toast;
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::{
    auto_orient_image_bytes_smart, build_questions_zip_bytes, crop_question_from_page_bytes,
    decode_data_url_bytes, download_bytes, download_data_url, format_question_filename,
    rotate_box_2d, rotate_data_url_90,
};
use crate::storage::next_uid;
use image::ImageEncoder;
use leptos::prelude::*;
use pdf_studio_core::types::{
    ExportFormat, ExtractionSettings, NamingScheme, PageData, QuestionDetection, QuestionValidation,
};
use pdf_studio_export::docx_writer::{build_docx_with_images_bytes, DocxImageBlock};
use pdf_studio_export::pdf_writer::{jpeg_dimensions, IncrementalPdfWriter, PdfImagePage};
use std::collections::HashSet;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

fn download_single_question(q: &QuestionDetection, fmt: ExportFormat, scheme: NamingScheme) -> Result<(), String> {
    let fname = format_question_filename(q, fmt, scheme);
    match fmt {
        ExportFormat::Png => {
            let url = q
                .png_data_url
                .as_deref()
                .or(q.jpg_data_url.as_deref())
                .ok_or_else(|| "Question image unavailable.".to_string())?;
            download_data_url(url, &fname)
        }
        ExportFormat::Jpg => {
            let url = q
                .jpg_data_url
                .as_deref()
                .or(q.png_data_url.as_deref())
                .ok_or_else(|| "Question image unavailable.".to_string())?;
            download_data_url(url, &fname)
        }
        ExportFormat::Pdf => {
            if let Some(ref pdf_url) = q.pdf_data_url {
                return download_data_url(pdf_url, &fname);
            }
            let zip_bytes = build_questions_zip_bytes(std::slice::from_ref(q), "pdf", scheme);
            download_bytes(&zip_bytes, "application/zip", &format!("{fname}.zip"))
        }
    }
}

#[component]
fn FullscreenModal(
    question: QuestionDetection,
    format: ExportFormat,
    naming_scheme: NamingScheme,
    on_close: Callback<()>,
) -> impl IntoView {
    let toast = use_toast();
    let preview = question
        .png_data_url
        .clone()
        .or_else(|| question.jpg_data_url.clone());
    let eyebrow = format!("PAGE {}", question.page_number);
    let title = if question.question_number_raw.is_empty() {
        format!("Question {}", question.question_index)
    } else {
        question.question_number_raw.clone()
    };
    let fmt_upper = match format {
        ExportFormat::Png => "PNG",
        ExportFormat::Jpg => "JPG",
        ExportFormat::Pdf => "PDF",
    };
    let q_dl = question.clone();
    let w_px = question.crop_width.unwrap_or(0);
    let h_px = question.crop_height.unwrap_or(0);
    let q_idx = question.question_index;

    view! {
        <Modal
            eyebrow=eyebrow
            title=title
            close_label="Close preview"
            on_close=on_close
            width="lg"
            body_class="preview-canvas"
            header_actions=Box::new(move || {
                let q_click = q_dl.clone();
                view! {
                    <button
                        type="button"
                        class="btn primary btn-sm"
                        on:click=move |_| {
                            if let Err(e) = download_single_question(&q_click, format, naming_scheme) {
                                toast.error(e);
                            }
                        }
                    >
                        <Icon kind=IconKind::Download size=15 />
                        {fmt_upper}
                    </button>
                }.into_any()
            })
            footer=Box::new(move || view! {
                <span>{format!("{w_px} × {h_px} pixels")}</span>
                <span>"Review the crop before exporting"</span>
            }.into_any())
        >
            {match preview {
                Some(src) => view! { <img src=src alt=format!("Question {q_idx}") /> }.into_any(),
                None => view! { <p>"Preview unavailable"</p> }.into_any(),
            }}
        </Modal>
    }
}

#[component]
fn BoundingBoxEditor(
    initial_question: QuestionDetection,
    pages: RwSignal<Vec<PageData>>,
    questions: RwSignal<Vec<QuestionDetection>>,
    on_close: Callback<()>,
) -> impl IntoView {
    let toast = use_toast();
    let current_page_idx = RwSignal::new(initial_question.page_index);
    let selected_q_id = RwSignal::new(Some(initial_question.id.clone()));
    let box_2d = RwSignal::new(initial_question.box_2d);
    let is_drawing_new = RwSignal::new(false);
    let draw_start = RwSignal::new(Option::<(f64, f64)>::None);
    let drag_origin = RwSignal::new(Option::<(f64, f64, [i32; 4])>::None);
    let preview_crop = RwSignal::new(
        initial_question
            .png_data_url
            .clone()
            .or(initial_question.jpg_data_url.clone()),
    );
    let confirm_delete = RwSignal::new(false);
    let is_analyzing_orient = RwSignal::new(false);
    let img_ref = NodeRef::<leptos::html::Img>::new();

    // Recompute live crop whenever box_2d or active page changes
    Effect::new(move |_| {
        let b = box_2d.get();
        let pidx = current_page_idx.get();
        let page_opt = pages.get().get(pidx).cloned();
        if let Some(p) = page_opt {
            if let Ok(bytes) = decode_data_url_bytes(&p.canvas_data_url) {
                if let Ok(cropped) = crop_question_from_page_bytes(&bytes, b) {
                    preview_crop.set(Some(cropped.png_data_url));
                }
            }
        }
    });

    let pointer_to_coords = move |client_x: f64, client_y: f64| -> Option<(f64, f64)> {
        let img = img_ref.get()?;
        let el: &web_sys::Element = &img;
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 1.0 || rect.height() <= 1.0 {
            return None;
        }
        let x = (((client_x - rect.left()) / rect.width()) * 1000.0).clamp(0.0, 1000.0);
        let y = (((client_y - rect.top()) / rect.height()) * 1000.0).clamp(0.0, 1000.0);
        Some((x, y))
    };

    let rotate_current_page = move |cw_deg: u16| {
        let pidx = current_page_idx.get_untracked();
        let Some(page) = pages.get_untracked().get(pidx).cloned() else {
            return;
        };
        let Ok((new_url, nw, nh)) = rotate_data_url_90(&page.canvas_data_url, cw_deg) else {
            toast.error("Could not rotate page image.");
            return;
        };
        let Ok(new_bytes) = decode_data_url_bytes(&new_url) else {
            return;
        };
        let next_active_box = rotate_box_2d(box_2d.get_untracked(), cw_deg);
        box_2d.set(next_active_box);

        let mut updated_ids: Vec<(String, QuestionDetection)> = Vec::new();
        let next_page_qs: Vec<QuestionDetection> = page
            .questions
            .iter()
            .map(|q| {
                let nb = rotate_box_2d(q.box_2d, cw_deg);
                let mut nq = q.clone();
                nq.box_2d = nb;
                if let Ok(c) = crop_question_from_page_bytes(&new_bytes, nb) {
                    nq.png_data_url = Some(c.png_data_url);
                    nq.jpg_data_url = Some(c.jpg_data_url);
                    nq.pdf_data_url = Some(c.pdf_data_url);
                    nq.crop_width = Some(c.width);
                    nq.crop_height = Some(c.height);
                }
                updated_ids.push((nq.id.clone(), nq.clone()));
                nq
            })
            .collect();

        pages.update(|list| {
            if let Some(slot) = list.get_mut(pidx) {
                slot.canvas_data_url = new_url;
                slot.width = nw;
                slot.height = nh;
                slot.questions = next_page_qs;
            }
        });
        questions.update(|all| {
            for q in all.iter_mut() {
                if let Some((_, replacement)) = updated_ids.iter().find(|(id, _)| id == &q.id) {
                    *q = replacement.clone();
                }
            }
        });
    };

    let handle_auto_orient = move |_| {
        if is_analyzing_orient.get_untracked() {
            return;
        }
        let pidx = current_page_idx.get_untracked();
        let Some(page) = pages.get_untracked().get(pidx).cloned() else {
            return;
        };
        is_analyzing_orient.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(bytes) = decode_data_url_bytes(&page.canvas_data_url) {
                let (_corrected, _w, _h, angle, reason) =
                    auto_orient_image_bytes_smart(&bytes).await;
                if angle != 0 {
                    rotate_current_page(angle);
                }
                toast.success(reason);
            }
            is_analyzing_orient.set(false);
        });
    };

    let handle_save = move |_| {
        let Some(qid) = selected_q_id.get_untracked() else {
            return;
        };
        let pidx = current_page_idx.get_untracked();
        let b = box_2d.get_untracked();
        let Some(page) = pages.get_untracked().get(pidx).cloned() else {
            return;
        };
        let Ok(page_bytes) = decode_data_url_bytes(&page.canvas_data_url) else {
            return;
        };
        let Ok(cropped) = crop_question_from_page_bytes(&page_bytes, b) else {
            toast.error("Failed to crop updated selection.");
            return;
        };

        questions.update(|all| {
            if let Some(q) = all.iter_mut().find(|q| q.id == qid) {
                q.box_2d = b;
                q.png_data_url = Some(cropped.png_data_url.clone());
                q.jpg_data_url = Some(cropped.jpg_data_url.clone());
                q.pdf_data_url = Some(cropped.pdf_data_url.clone());
                q.crop_width = Some(cropped.width);
                q.crop_height = Some(cropped.height);
            }
        });
        pages.update(|list| {
            if let Some(p) = list.get_mut(pidx) {
                if let Some(q) = p.questions.iter_mut().find(|q| q.id == qid) {
                    q.box_2d = b;
                    q.png_data_url = Some(cropped.png_data_url);
                    q.jpg_data_url = Some(cropped.jpg_data_url);
                    q.pdf_data_url = Some(cropped.pdf_data_url);
                    q.crop_width = Some(cropped.width);
                    q.crop_height = Some(cropped.height);
                }
            }
        });
        on_close.run(());
    };

    let update_slider = move |coord_idx: usize, val: i32| {
        box_2d.update(|b| {
            b[coord_idx] = val.clamp(0, 1000);
            if coord_idx == 0 && b[0] >= b[2] {
                b[0] = (b[2] - 10).max(0);
            }
            if coord_idx == 1 && b[1] >= b[3] {
                b[1] = (b[3] - 10).max(0);
            }
            if coord_idx == 2 && b[2] <= b[0] {
                b[2] = (b[0] + 10).min(1000);
            }
            if coord_idx == 3 && b[3] <= b[1] {
                b[3] = (b[1] + 10).min(1000);
            }
        });
    };

    let show_crop_controls = RwSignal::new(false);

    view! {
        <>
            <Modal
                title="Adjust crop"
                eyebrow="BOUNDING BOX EDITOR"
                close_label="Close crop editor"
                on_close=on_close
                width="full"
                class_name="bounding-box-editor"
                body_class="editor-body"
                mobile_panes=("Page canvas", "Crop controls", show_crop_controls)
                header_actions=Box::new(move || view! {
                    <div class="flex items-center gap-1.5 flex-wrap">
                        <button
                            type="button"
                            class="btn quiet btn-sm"
                            title="Rotate 90° counter-clockwise"
                            aria-label="Rotate counter-clockwise"
                            on:click=move |_| rotate_current_page(270)
                        >
                            <Icon kind=IconKind::RotateCcw size=14 />
                        </button>
                        <button
                            type="button"
                            class="btn quiet btn-sm"
                            title="Rotate 90° clockwise"
                            aria-label="Rotate clockwise"
                            on:click=move |_| rotate_current_page(90)
                        >
                            <Icon kind=IconKind::RotateCw size=14 />
                        </button>
                        <button
                            type="button"
                            class="btn primary btn-sm font-semibold auto-orient-btn-prominent shadow-sm"
                            disabled=move || is_analyzing_orient.get()
                            on:click=handle_auto_orient
                        >
                            <Icon
                                kind=if is_analyzing_orient.get() { IconKind::Loader2 } else { IconKind::Compass }
                                size=13
                                class=if is_analyzing_orient.get() { "spinner" } else { "" }
                            />
                            <span>"Auto-Correct Orientation"</span>
                        </button>
                        <button
                            type="button"
                            class="icon-button bordered"
                            aria-label="Previous page"
                            disabled=move || current_page_idx.get() == 0
                            on:click=move |_| current_page_idx.update(|i| *i = i.saturating_sub(1))
                        >
                            <Icon kind=IconKind::ChevronLeft size=15 />
                        </button>
                        <span class="chip">
                            {move || format!("{} / {}", current_page_idx.get() + 1, pages.get().len().max(1))}
                        </span>
                        <button
                            type="button"
                            class="icon-button bordered"
                            aria-label="Next page"
                            disabled={move || current_page_idx.get() + 1 >= pages.get().len()}
                            on:click=move |_| {
                                let max_i = pages.get_untracked().len().saturating_sub(1);
                                current_page_idx.update(|i| *i = (*i + 1).min(max_i));
                            }
                        >
                            <Icon kind=IconKind::ChevronRight size=15 />
                        </button>
                    </div>
                }.into_any())
                footer=Box::new(move || view! {
                    <span class="editor-footer-hint">
                        {move || if is_drawing_new.get() {
                            "Drag on the page to draw the new box…"
                        } else if drag_origin.get().is_some() {
                            "Release to drop the box in place…"
                        } else {
                            "Tap a box to edit or drag it, or draw a new one."
                        }}
                    </span>
                    <div class="flex items-center gap-1.5 flex-wrap">
                        <button
                            type="button"
                            class=move || if is_drawing_new.get() { "btn danger" } else { "btn bordered" }
                            on:click=move |_| {
                                is_drawing_new.update(|v| *v = !*v);
                                if is_drawing_new.get_untracked() {
                                    show_crop_controls.set(false);
                                }
                                draw_start.set(None);
                            }
                        >
                            <Icon
                                kind=if is_drawing_new.get() { IconKind::X } else { IconKind::SquareDashed }
                                size=14
                            />
                            {move || if is_drawing_new.get() { "Cancel draw" } else { "Draw new box" }}
                        </button>
                        {move || selected_q_id.get().is_some().then(|| view! {
                            <button type="button" class="btn danger" on:click=move |_| confirm_delete.set(true)>
                                <Icon kind=IconKind::Trash2 size=14 />
                                <span class="hide-sm">"Delete box"</span>
                            </button>
                        })}
                        <button
                            type="button"
                            class="btn primary"
                            disabled=move || selected_q_id.get().is_none()
                            on:click=handle_save
                        >
                            <Icon kind=IconKind::Save size=14 />
                            <span class="hide-sm">"Save & apply crop"</span>
                            <span class="show-sm">"Save"</span>
                        </button>
                    </div>
                }.into_any())
            >
                <div
                    class=move || if is_drawing_new.get() { "editor-canvas select-none drawing" } else { "editor-canvas select-none" }
                    on:pointerdown=move |ev: web_sys::PointerEvent| {
                        if !is_drawing_new.get_untracked() {
                            return;
                        }
                        if let Some((x, y)) = pointer_to_coords(ev.client_x() as f64, ev.client_y() as f64) {
                            draw_start.set(Some((x, y)));
                            let rx = x.round() as i32;
                            let ry = y.round() as i32;
                            box_2d.set([ry, rx, ry, rx]);
                        }
                    }
                    on:pointermove=move |ev: web_sys::PointerEvent| {
                        if is_drawing_new.get_untracked() {
                            if let (Some((sx, sy)), Some((cx, cy))) =
                                (draw_start.get_untracked(), pointer_to_coords(ev.client_x() as f64, ev.client_y() as f64))
                            {
                                box_2d.set([
                                    sy.min(cy).round() as i32,
                                    sx.min(cx).round() as i32,
                                    sy.max(cy).round() as i32,
                                    sx.max(cx).round() as i32,
                                ]);
                            }
                        } else if let Some((ox, oy, ob)) = drag_origin.get_untracked() {
                            if let Some((cx, cy)) = pointer_to_coords(ev.client_x() as f64, ev.client_y() as f64) {
                                let dx = (cx - ox).round() as i32;
                                let dy = (cy - oy).round() as i32;
                                let w = ob[3] - ob[1];
                                let h = ob[2] - ob[0];
                                let nxmin = (ob[1] + dx).clamp(0, 1000 - w);
                                let nymin = (ob[0] + dy).clamp(0, 1000 - h);
                                box_2d.set([nymin, nxmin, nymin + h, nxmin + w]);
                            }
                        }
                    }
                    on:pointerup=move |_| {
                        if is_drawing_new.get_untracked() && draw_start.get_untracked().is_some() {
                            is_drawing_new.set(false);
                            draw_start.set(None);
                            let b = box_2d.get_untracked();
                            if b[2] - b[0] > 8 && b[3] - b[1] > 8 {
                                let pidx = current_page_idx.get_untracked();
                                if let Some(page) = pages.get_untracked().get(pidx).cloned() {
                                    if let Ok(bytes) = decode_data_url_bytes(&page.canvas_data_url) {
                                        if let Ok(cropped) = crop_question_from_page_bytes(&bytes, b) {
                                            let next_idx = (questions.get_untracked().len() as u32) + 1;
                                            let new_id = next_uid("q_custom");
                                            let new_q = QuestionDetection {
                                                id: new_id.clone(),
                                                page_index: pidx,
                                                page_number: (pidx as u32) + 1,
                                                question_index: next_idx,
                                                question_number_raw: format!("Q{next_idx}"),
                                                title_summary: format!("Manual Question {next_idx}"),
                                                box_2d: b,
                                                has_diagram: false,
                                                diagram_types: None,
                                                confidence: 1.0,
                                                sub_parts: None,
                                                is_continuation_from_prev_page: None,
                                                continues_to_next_page: None,
                                                warnings: None,
                                                png_data_url: Some(cropped.png_data_url),
                                                jpg_data_url: Some(cropped.jpg_data_url),
                                                pdf_data_url: Some(cropped.pdf_data_url),
                                                crop_width: Some(cropped.width),
                                                crop_height: Some(cropped.height),
                                                validation: None,
                                            };
                                            questions.update(|all| all.push(new_q.clone()));
                                            pages.update(|list| {
                                                if let Some(slot) = list.get_mut(pidx) {
                                                    slot.questions.push(new_q);
                                                }
                                            });
                                            selected_q_id.set(Some(new_id));
                                        }
                                    }
                                }
                            }
                        }
                        drag_origin.set(None);
                    }
                >
                    <div class="page-frame">
                        <img
                            node_ref=img_ref
                            src=move || pages.get().get(current_page_idx.get()).map(|p| p.canvas_data_url.clone()).unwrap_or_default()
                            alt=move || format!("Page {}", current_page_idx.get() + 1)
                            class="pointer-events-none"
                        />
                        {move || {
                            let pidx = current_page_idx.get();
                            let pqs = pages.get().get(pidx).map(|p| p.questions.clone()).unwrap_or_default();
                            pqs.into_iter().map(|q| {
                                let qid = q.id.clone();
                                let qid_click = q.id.clone();
                                let q_box = q.box_2d;
                                let is_sel = selected_q_id.get().as_deref() == Some(qid.as_str());
                                let [ymin, xmin, ymax, xmax] = if is_sel { box_2d.get() } else { q_box };
                                let label = if q.question_number_raw.is_empty() {
                                    format!("Q{}", q.question_index)
                                } else {
                                    q.question_number_raw.clone()
                                };
                                view! {
                                    <div
                                        style=format!(
                                            "top: {:.2}%; left: {:.2}%; height: {:.2}%; width: {:.2}%;",
                                            (ymin as f64) / 10.0,
                                            (xmin as f64) / 10.0,
                                            ((ymax - ymin).max(1) as f64) / 10.0,
                                            ((xmax - xmin).max(1) as f64) / 10.0,
                                        )
                                        class=if is_sel {
                                            "q-box absolute cursor-pointer transition-all duration-150 border-2 border-accent bg-accent-soft z-20"
                                        } else {
                                            "q-box absolute cursor-pointer transition-all duration-150 border-2 border-positive bg-positive/10 hover:bg-positive/20 z-10"
                                        }
                                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                                            if is_drawing_new.get_untracked() {
                                                return;
                                            }
                                            ev.stop_propagation();
                                            selected_q_id.set(Some(qid.clone()));
                                            box_2d.set(q_box);
                                            if let Some((px, py)) = pointer_to_coords(ev.client_x() as f64, ev.client_y() as f64) {
                                                drag_origin.set(Some((px, py, q_box)));
                                            }
                                        }
                                        on:click=move |ev| {
                                            ev.stop_propagation();
                                            selected_q_id.set(Some(qid_click.clone()));
                                            box_2d.set(q_box);
                                        }
                                    >
                                        <span
                                            class="box-label"
                                            style=if is_sel {
                                                "background: var(--accent-solid); color: #fff;"
                                            } else {
                                                "background: var(--surface); color: var(--positive); border: 1px solid var(--positive-soft);"
                                            }
                                        >
                                            {label}
                                        </span>
                                    </div>
                                }
                            }).collect_view()
                        }}
                    </div>
                </div>

                <aside class="editor-rail">
                    <div class="space-y-2">
                        <div class="rail-block-heading">
                            <span>"Live cropped preview"</span>
                            <span class="chip">
                                {move || {
                                    let b = box_2d.get();
                                    format!("{} × {}", b[3] - b[1], b[2] - b[0])
                                }}
                            </span>
                        </div>
                        <div class="crop-preview">
                            {move || match preview_crop.get() {
                                Some(src) => view! { <img src=src alt="Live crop preview" /> }.into_any(),
                                None => view! { <span class="text-[12.5px] text-secondary">"Generating crop…"</span> }.into_any(),
                            }}
                        </div>
                    </div>

                    <div class="space-y-3">
                        <div class="rail-block-heading">
                            <Icon kind=IconKind::Sliders size=13 />
                            <span>"Boundaries (0–1000)"</span>
                        </div>
                        {[
                            (0usize, "Top (Y-min)"),
                            (2usize, "Bottom (Y-max)"),
                            (1usize, "Left (X-min)"),
                            (3usize, "Right (X-max)"),
                        ]
                        .into_iter()
                        .map(|(idx, label)| {
                            view! {
                                <div class="range-row">
                                    <div class="range-values">
                                        <span>{move || format!("{label}: {}", box_2d.get()[idx])}</span>
                                        <span>{move || format!("{:.1}%", (box_2d.get()[idx] as f64) / 10.0)}</span>
                                    </div>
                                    <input
                                        type="range"
                                        min="0"
                                        max="1000"
                                        aria-label=label
                                        prop:value=move || box_2d.get()[idx].to_string()
                                        on:input=move |ev| {
                                            if let Ok(v) = event_target_value(&ev).parse::<i32>() {
                                                update_slider(idx, v);
                                            }
                                        }
                                    />
                                </div>
                            }
                        })
                        .collect_view()}
                    </div>
                </aside>
            </Modal>

            {move || confirm_delete.get().then(|| view! {
                <ConfirmDialog
                    title="Delete this question block?"
                    message="The crop and its exports will be removed from your results."
                    confirm_label="Delete box"
                    danger=true
                    on_confirm=Callback::new(move |_| {
                        if let Some(qid) = selected_q_id.get_untracked() {
                            questions.update(|all| {
                                all.retain(|q| q.id != qid);
                                for (i, q) in all.iter_mut().enumerate() {
                                    q.question_index = (i as u32) + 1;
                                }
                            });
                            pages.update(|list| {
                                for p in list.iter_mut() {
                                    p.questions.retain(|q| q.id != qid);
                                }
                            });
                            on_close.run(());
                        }
                    })
                    on_close=Callback::new(move |_| confirm_delete.set(false))
                />
            })}
        </>
    }
}

#[component]
fn QuestionCard(
    question: QuestionDetection,
    is_selected: bool,
    naming_scheme: NamingScheme,
    default_format: ExportFormat,
    on_toggle_select: Callback<String>,
    on_edit_box: Callback<QuestionDetection>,
    on_view_fullscreen: Callback<(QuestionDetection, ExportFormat)>,
) -> impl IntoView {
    let toast = use_toast();
    let fmt_sig = RwSignal::new(default_format);
    let copied_msg = RwSignal::new(String::new());

    let q_id = question.id.clone();
    let q_for_preview = question.clone();
    let q_for_edit = question.clone();
    let q_for_dl = question.clone();
    let q_for_title = question.clone();
    let preview_src = question
        .jpg_data_url
        .clone()
        .or_else(|| question.png_data_url.clone());
    let copy_url = question
        .png_data_url
        .clone()
        .or_else(|| question.jpg_data_url.clone());
    let q_idx = question.question_index;
    let q_label = if question.question_number_raw.is_empty() {
        format!("Question {q_idx}")
    } else {
        question.question_number_raw.clone()
    };
    let summary = if question.title_summary.is_empty() {
        "Extracted question".to_string()
    } else {
        question.title_summary.clone()
    };
    let dims_text = format!(
        "{} × {} px{}",
        question.crop_width.unwrap_or(0),
        question.crop_height.unwrap_or(0),
        if question.has_diagram { " · Diagram detected" } else { "" }
    );
    let warnings = question.warnings.clone().unwrap_or_default();

    view! {
        <article
            class=if is_selected { "question-card selected" } else { "question-card" }
            id=format!("question-card-{q_idx}")
        >
            <header>
                <label>
                    <input
                        type="checkbox"
                        checked=is_selected
                        aria-label=format!("Select question {q_idx}")
                        on:change=move |_| on_toggle_select.run(q_id.clone())
                    />
                    <strong>{q_label}</strong>
                </label>
                <span class="chip">{format!("Page {}", question.page_number)}</span>
            </header>

            <button
                type="button"
                class="question-preview"
                aria-label=format!("Preview question {q_idx}")
                on:click=move |_| on_view_fullscreen.run((q_for_preview.clone(), fmt_sig.get()))
            >
                {match preview_src {
                    Some(src) => view! {
                        <img
                            src=src
                            alt=format!("Extracted question {q_idx}")
                            loading="lazy"
                            decoding="async"
                        />
                    }.into_any(),
                    None => view! { <Icon kind=IconKind::Image size=28 /> }.into_any(),
                }}
                <span><Icon kind=IconKind::Maximize2 size=13 />"Preview"</span>
            </button>

            <div class="question-details">
                <p>{summary}</p>
                <small>{dims_text}</small>
            </div>

            <div class="question-actions">
                <button
                    type="button"
                    class="btn quiet btn-sm"
                    on:click=move |_| on_edit_box.run(q_for_edit.clone())
                >
                    <Icon kind=IconKind::Scissors size=14 />
                    "Adjust crop"
                </button>
                <button
                    type="button"
                    class="icon-button"
                    aria-label="Copy question image"
                    on:click=move |_| {
                        if let Some(ref url) = copy_url {
                            let url = url.clone();
                            wasm_bindgen_futures::spawn_local(async move {
                                match crate::pdf_interop::copy_image_data_url_to_clipboard(&url).await {
                                    Ok(()) => copied_msg.set("Copied image to clipboard.".to_string()),
                                    Err(_) => copied_msg.set("Use Download for crisp lossless image.".to_string()),
                                }
                                if let Some(win) = web_sys::window() {
                                    let cb = Closure::once(move || copied_msg.set(String::new()));
                                    let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                                        cb.as_ref().unchecked_ref(),
                                        2600,
                                    );
                                    cb.forget();
                                }
                            });
                        } else {
                            copied_msg.set("Copy unavailable.".to_string());
                            if let Some(win) = web_sys::window() {
                                let cb = Closure::once(move || copied_msg.set(String::new()));
                                let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                                    cb.as_ref().unchecked_ref(),
                                    2600,
                                );
                                cb.forget();
                            }
                        }
                    }
                >
                    <Icon
                        kind=if !copied_msg.get().is_empty() { IconKind::Check } else { IconKind::Copy }
                        size=16
                    />
                </button>
            </div>

            {move || {
                let m = copied_msg.get();
                (!m.is_empty()).then(|| view! { <p class="copy-status" role="status">{m}</p> })
            }}

            {(!warnings.is_empty()).then(|| view! {
                <details class="question-warnings">
                    <summary>{format!("Review notes ({})", warnings.len())}</summary>
                    <ul>
                        {warnings.into_iter().map(|w| view! { <li>{w}</li> }).collect_view()}
                    </ul>
                </details>
            })}

            <footer>
                <select
                    aria-label=format!("Export format for question {q_idx}")
                    prop:value=move || match fmt_sig.get() {
                        ExportFormat::Png => "png",
                        ExportFormat::Pdf => "pdf",
                        ExportFormat::Jpg => "jpg",
                    }
                    on:change=move |ev| {
                        let f = match event_target_value(&ev).as_str() {
                            "png" => ExportFormat::Png,
                            "pdf" => ExportFormat::Pdf,
                            _ => ExportFormat::Jpg,
                        };
                        fmt_sig.set(f);
                    }
                >
                    <option value="jpg">"JPG"</option>
                    <option value="png">"PNG"</option>
                    <option value="pdf">"PDF"</option>
                </select>
                <button
                    type="button"
                    class="btn primary btn-sm"
                    title=move || format_question_filename(&q_for_title, fmt_sig.get(), naming_scheme)
                    on:click=move |_| {
                        if let Err(e) = download_single_question(&q_for_dl, fmt_sig.get(), naming_scheme) {
                            toast.error(e);
                        }
                    }
                >
                    <Icon kind=IconKind::Download size=14 />
                    "Download"
                </button>
            </footer>
        </article>
    }
}

#[component]
pub fn QuestionExtractorView(
    questions: RwSignal<Vec<QuestionDetection>>,
    pages: RwSignal<Vec<PageData>>,
    settings: RwSignal<ExtractionSettings>,
) -> impl IntoView {
    let toast = use_toast();
    let search_query = RwSignal::new(String::new());
    let filter_page = RwSignal::new(0u32); // 0 = all
    let filter_only_diagrams = RwSignal::new(false);
    let selected_ids = RwSignal::new(HashSet::<String>::new());
    let zip_format = RwSignal::new("jpg"); // "jpg" | "png" | "pdf" | "all"
    let editing_question = RwSignal::new(Option::<QuestionDetection>::None);
    let fullscreen_state = RwSignal::new(Option::<(QuestionDetection, ExportFormat)>::None);

    let total_pages = Signal::derive(move || pages.get().len() as u32);

    let filtered_questions = Signal::derive(move || {
        let q_str = search_query.get().trim().to_ascii_lowercase();
        let fp = filter_page.get();
        let diag_only = filter_only_diagrams.get();
        questions
            .get()
            .into_iter()
            .filter(|q| {
                if fp != 0 && q.page_number != fp {
                    return false;
                }
                if diag_only && !q.has_diagram {
                    return false;
                }
                if !q_str.is_empty()
                    && !q.title_summary.to_ascii_lowercase().contains(&q_str)
                    && !q.question_number_raw.to_ascii_lowercase().contains(&q_str)
                {
                    return false;
                }
                true
            })
            .collect::<Vec<_>>()
    });

    let export_zip = move |subset: Option<Vec<QuestionDetection>>, fmt_override: Option<&str>| {
        let list = subset.clone().unwrap_or_else(|| questions.get_untracked());
        if list.is_empty() {
            return;
        }
        let fmt = fmt_override.unwrap_or_else(|| zip_format.get_untracked());
        let scheme = settings
            .get_untracked()
            .naming_scheme
            .unwrap_or(NamingScheme::Index);
        let zip_bytes = build_questions_zip_bytes(&list, fmt, scheme);
        let suffix = if fmt == "all" { "all_formats" } else { fmt };
        let fname = if subset.is_some() {
            format!("questions_selected_{}_{}.zip", list.len(), suffix)
        } else {
            format!("questions_extracted_{suffix}.zip")
        };
        match download_bytes(&zip_bytes, "application/zip", &fname) {
            Ok(()) => toast.success(format!(
                "{} questions exported as {} ZIP.",
                list.len(),
                suffix.to_uppercase()
            )),
            Err(e) => toast.error(format!("Failed to generate ZIP archive: {e}")),
        }
    };

    let export_combined_pdf = move |subset: Option<Vec<QuestionDetection>>| {
        let is_sub = subset.is_some();
        let list = subset.unwrap_or_else(|| questions.get_untracked());
        if list.is_empty() {
            return;
        }
        let mut writer =
            IncrementalPdfWriter::with_capacity(list.len(), list.len().saturating_mul(120_000));
        for q in &list {
            let Some(url) = q.jpg_data_url.as_deref().or(q.png_data_url.as_deref()) else {
                continue;
            };
            let Ok(raw_bytes) = decode_data_url_bytes(url) else {
                continue;
            };
            let margin = 28.0f32;
            let page_w = 595.28f32;
            let avail_w = page_w - margin * 2.0;
            if url.starts_with("data:image/jpeg") {
                if let Some((w, h)) = jpeg_dimensions(&raw_bytes).or_else(|| {
                    q.crop_width
                        .zip(q.crop_height)
                        .filter(|(cw, ch)| *cw > 0 && *ch > 0)
                }) {
                    let scale = avail_w / (w.max(1) as f32);
                    let draw_h = (h.max(1) as f32) * scale;
                    let page_h = (draw_h + margin * 2.0).max(220.0);
                    let page = PdfImagePage {
                        width_pt: page_w,
                        height_pt: page_h,
                        pixel_width: w,
                        pixel_height: h,
                        jpeg_bytes: raw_bytes.as_slice(),
                        draw_rect: None,
                    };
                    writer.push_page(&page);
                    continue;
                }
            }
            let Ok(img) = image::load_from_memory(&raw_bytes) else {
                continue;
            };
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let scale = avail_w / (w.max(1) as f32);
            let draw_h = (h.max(1) as f32) * scale;
            let page_h = (draw_h + margin * 2.0).max(220.0);
            if let Ok(p) = PdfImagePage::from_rgba(rgba.as_raw(), w, h, page_w, page_h, 90) {
                writer.push_page(&p);
            }
        }
        let exported_count = writer.page_count();
        if exported_count == 0 {
            toast.error("No question crops available to build PDF.");
            return;
        }
        let pdf_bytes = writer.finish(&[]);
        let fname = if is_sub {
            format!("questions_selected_{exported_count}_combined.pdf")
        } else {
            "questions_extracted_combined.pdf".to_string()
        };
        match download_bytes(&pdf_bytes, "application/pdf", &fname) {
            Ok(()) => toast.success(format!(
                "Exported {exported_count} question(s) as a combined PDF."
            )),
            Err(e) => toast.error(format!("PDF export failed: {e}")),
        }
    };

    let export_docx = move |subset: Option<Vec<QuestionDetection>>| {
        let is_sub = subset.is_some();
        let list = subset.unwrap_or_else(|| questions.get_untracked());
        if list.is_empty() {
            return;
        }
        let mut blocks = Vec::with_capacity(list.len());
        let total = list.len();
        for (idx, q) in list.iter().enumerate() {
            let Some(url) = q.jpg_data_url.as_deref().or(q.png_data_url.as_deref()) else {
                continue;
            };
            let Ok(raw_bytes) = decode_data_url_bytes(url) else {
                continue;
            };
            let (jpg_bytes, w, h) = if url.starts_with("data:image/jpeg") {
                (
                    raw_bytes,
                    q.crop_width.unwrap_or(800),
                    q.crop_height.unwrap_or(400),
                )
            } else if let Ok(img) = image::load_from_memory(&raw_bytes) {
                let mut out = Vec::new();
                let rgb = img.to_rgb8();
                let (iw, ih) = rgb.dimensions();
                if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                    .write_image(rgb.as_raw(), iw, ih, image::ColorType::Rgb8.into())
                    .is_ok()
                {
                    (out, iw, ih)
                } else {
                    continue;
                }
            } else {
                continue;
            };
            let heading = if q.question_number_raw.trim().is_empty() {
                format!("Question {}", q.question_index)
            } else {
                format!("{} — {}", q.question_number_raw, q.title_summary)
            };
            blocks.push(DocxImageBlock {
                heading: Some(heading),
                caption: Some(format!("Source: Page {}", q.page_number)),
                jpeg_bytes: jpg_bytes,
                width_px: w,
                height_px: h,
                page_break_after: idx + 1 < total && (idx + 1) % 2 == 0,
            });
        }
        if blocks.is_empty() {
            toast.error("No question crops available to export DOCX.");
            return;
        }
        let docx_bytes = build_docx_with_images_bytes("Extracted Questions", &blocks);
        let fname = if is_sub {
            format!("questions_selected_{}.docx", blocks.len())
        } else {
            "questions_extracted.docx".to_string()
        };
        match download_bytes(
            &docx_bytes,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            &fname,
        ) {
            Ok(()) => toast.success(format!("Exported {} question(s) as DOCX.", blocks.len())),
            Err(e) => toast.error(format!("DOCX export failed: {e}")),
        }
    };

    let download_individual_batch = move |subset: Vec<QuestionDetection>| {
        if subset.is_empty() {
            return;
        }
        let s = settings.get_untracked();
        let scheme = s.naming_scheme.unwrap_or(NamingScheme::Index);
        let fmt = match zip_format.get_untracked() {
            "png" => ExportFormat::Png,
            "pdf" => ExportFormat::Pdf,
            _ => s.default_export_format.unwrap_or(ExportFormat::Jpg),
        };
        let mut ok_count = 0usize;
        for q in &subset {
            if download_single_question(q, fmt, scheme).is_ok() {
                ok_count += 1;
            }
        }
        if ok_count > 0 {
            toast.success(format!("Downloaded {ok_count} individual file(s)."));
        }
    };

    let handle_add_manual_question = move |_| {
        let page_list = pages.get_untracked();
        if page_list.is_empty() {
            return;
        }
        let fp = filter_page.get_untracked();
        let target_pidx = if fp >= 1 && (fp as usize) <= page_list.len() {
            (fp as usize) - 1
        } else {
            0
        };
        let page = &page_list[target_pidx];
        let Ok(page_bytes) = decode_data_url_bytes(&page.canvas_data_url) else {
            toast.error("Page image unavailable.");
            return;
        };
        let default_box = [140, 70, 420, 930];
        let Ok(cropped) = crop_question_from_page_bytes(&page_bytes, default_box) else {
            toast.error("Could not create question crop.");
            return;
        };
        let next_num = (questions.get_untracked().len() + 1) as u32;
        let new_q = QuestionDetection {
            id: next_uid("q_manual"),
            page_index: target_pidx,
            page_number: page.page_number,
            question_index: next_num,
            question_number_raw: format!("Q{next_num}"),
            title_summary: format!("Manual Question {next_num}"),
            box_2d: default_box,
            has_diagram: false,
            diagram_types: None,
            confidence: 1.0,
            sub_parts: None,
            is_continuation_from_prev_page: Some(false),
            continues_to_next_page: Some(false),
            warnings: None,
            png_data_url: Some(cropped.png_data_url),
            jpg_data_url: Some(cropped.jpg_data_url),
            pdf_data_url: Some(cropped.pdf_data_url),
            crop_width: Some(cropped.width),
            crop_height: Some(cropped.height),
            validation: Some(QuestionValidation {
                is_valid: true,
                is_text_truncated: false,
                is_question_number_visible: true,
                is_diagram_intact: true,
                is_single_question_only: true,
                readability_score: 1.0,
                suggestions: Vec::new(),
            }),
        };
        pages.update(|plist| {
            if let Some(slot) = plist.get_mut(target_pidx) {
                slot.questions.push(new_q.clone());
            }
        });
        questions.update(|qlist| qlist.push(new_q.clone()));
        editing_question.set(Some(new_q));
        toast.info("Adjust the crop box and click Save.");
    };

    let gallery_options_open = RwSignal::new(false);

    view! {
        <div class="question-results animate-fadeIn">
            <div class="gallery-toolbar" class:gallery-options-open=move || gallery_options_open.get()>
                <div class="field-group">
                    <div class="search-field">
                        <Icon kind=IconKind::Search size=15 />
                        <input
                            type="text"
                            aria-label="Search questions"
                            placeholder="Search questions…"
                            prop:value=move || search_query.get()
                            on:input=move |ev| search_query.set(event_target_value(&ev))
                        />
                    </div>

                    {move || (total_pages.get() > 1).then(|| view! {
                        <select
                            aria-label="Filter questions by page"
                            prop:value=move || filter_page.get().to_string()
                            on:change=move |ev| {
                                filter_page.set(event_target_value(&ev).parse::<u32>().unwrap_or(0));
                            }
                        >
                            <option value="0">{move || format!("All pages ({})", total_pages.get())}</option>
                            {(1..=total_pages.get()).map(|p| view! {
                                <option value=p.to_string()>{format!("Page {p}")}</option>
                            }).collect_view()}
                        </select>
                    })}

                    <button
                        type="button"
                        aria-pressed=move || filter_only_diagrams.get().to_string()
                        class=move || if filter_only_diagrams.get() { "chip chip-btn on" } else { "chip chip-btn" }
                        on:click=move |_| filter_only_diagrams.update(|v| *v = !*v)
                    >
                        <Icon kind=IconKind::Sparkles size=13 />
                        <span>
                            {move || format!(
                                "Diagrams ({})",
                                questions.get().iter().filter(|q| q.has_diagram).count()
                            )}
                        </span>
                    </button>
                </div>

                <div class="field-group">
                    <button
                        type="button"
                        class="btn secondary btn-sm gallery-add-question"
                        title="Draw and extract an additional question manually"
                        on:click=handle_add_manual_question
                    >
                        <Icon kind=IconKind::Plus size=14 />
                        <span>"Add question"</span>
                    </button>
                    <button
                        type="button"
                        class="btn secondary btn-sm gallery-options-toggle"
                        aria-expanded=move || gallery_options_open.get().to_string()
                        on:click=move |_| gallery_options_open.update(|open| *open = !*open)
                    >
                        <Icon kind=IconKind::Sliders size=14 />
                        <span>"Filters & export"</span>
                    </button>

                    {move || {
                        let total_q = questions.get().len();
                        let sel_len = selected_ids.get().len();
                        if sel_len == total_q && total_q > 0 {
                            view! {
                                <button
                                    type="button"
                                    class="btn quiet btn-sm"
                                    on:click=move |_| selected_ids.set(HashSet::new())
                                >
                                    "Deselect all"
                                </button>
                            }.into_any()
                        } else {
                            view! {
                                <button
                                    type="button"
                                    class="btn quiet btn-sm"
                                    on:click=move |_| {
                                        let all: HashSet<String> = questions.get_untracked().into_iter().map(|q| q.id).collect();
                                        selected_ids.set(all);
                                    }
                                >
                                    {format!("Select all ({total_q})")}
                                </button>
                            }.into_any()
                        }
                    }}

                    <div class="segmented" role="group" aria-label="ZIP export format">
                        {["jpg", "png", "pdf", "all"].into_iter().map(|fmt| view! {
                            <button
                                type="button"
                                aria-pressed=move || (zip_format.get() == fmt).to_string()
                                on:click=move |_| zip_format.set(fmt)
                            >
                                {fmt.to_uppercase()}
                            </button>
                        }).collect_view()}
                    </div>

                    <button
                        type="button"
                        class="btn secondary btn-sm"
                        title="Export all questions into one combined multi-page PDF"
                        on:click=move |_| export_combined_pdf(None)
                    >
                        <Icon kind=IconKind::FileText size=15 />
                        <span>"Combined PDF"</span>
                    </button>

                    <button
                        type="button"
                        class="btn secondary btn-sm"
                        title="Export all questions into an editable Microsoft Word (.docx) document"
                        on:click=move |_| export_docx(None)
                    >
                        <Icon kind=IconKind::FileText size=15 />
                        <span>"DOCX"</span>
                    </button>

                    <button
                        id="btn-download-zip-toolbar"
                        type="button"
                        class="btn primary"
                        on:click=move |_| export_zip(None, None)
                    >
                        <Icon kind=IconKind::Package size=16 />
                        <span>"Download ZIP"</span>
                    </button>
                </div>
            </div>

            {move || {
                let sel = selected_ids.get();
                (!sel.is_empty()).then(|| {
                    let total_q = questions.get().len();
                    view! {
                        <div class="selection-bar">
                            <span class="chip accent">{format!("{} of {} selected", sel.len(), total_q)}</span>
                            <div class="spacer" />
                            <span class="text-[12.5px] text-secondary hidden sm:inline">"Export selected as"</span>
                            {["pdf", "png", "jpg"].into_iter().map(|fmt| view! {
                                <button
                                    type="button"
                                    class="btn secondary btn-sm"
                                    on:click=move |_| {
                                        let ids = selected_ids.get_untracked();
                                        let subset: Vec<QuestionDetection> = questions
                                            .get_untracked()
                                            .into_iter()
                                            .filter(|q| ids.contains(&q.id))
                                            .collect();
                                        export_zip(Some(subset), Some(fmt));
                                    }
                                >
                                    {fmt.to_uppercase()}
                                </button>
                            }).collect_view()}
                            <button
                                type="button"
                                class="btn secondary btn-sm"
                                title="Combine selected questions into one PDF"
                                on:click=move |_| {
                                    let ids = selected_ids.get_untracked();
                                    let subset: Vec<QuestionDetection> = questions
                                        .get_untracked()
                                        .into_iter()
                                        .filter(|q| ids.contains(&q.id))
                                        .collect();
                                    export_combined_pdf(Some(subset));
                                }
                            >
                                "Combined PDF"
                            </button>
                            <button
                                type="button"
                                class="btn secondary btn-sm"
                                title="Export selected questions as Word DOCX"
                                on:click=move |_| {
                                    let ids = selected_ids.get_untracked();
                                    let subset: Vec<QuestionDetection> = questions
                                        .get_untracked()
                                        .into_iter()
                                        .filter(|q| ids.contains(&q.id))
                                        .collect();
                                    export_docx(Some(subset));
                                }
                            >
                                "DOCX"
                            </button>
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                title="Download selected questions as individual files"
                                on:click=move |_| {
                                    let ids = selected_ids.get_untracked();
                                    let subset: Vec<QuestionDetection> = questions
                                        .get_untracked()
                                        .into_iter()
                                        .filter(|q| ids.contains(&q.id))
                                        .collect();
                                    download_individual_batch(subset);
                                }
                            >
                                "Individual files"
                            </button>
                        </div>
                    }
                })
            }}

            {move || {
                let list = filtered_questions.get();
                if list.is_empty() {
                    view! {
                        <div class="empty-results" style="margin: 20px auto;">
                            <Icon kind=IconKind::AlertCircle size=30 />
                            <h2>"No matches"</h2>
                            <p>"No questions match your current search or filter criteria."</p>
                            <button
                                type="button"
                                class="btn secondary"
                                on:click=move |_| {
                                    search_query.set(String::new());
                                    filter_page.set(0);
                                    filter_only_diagrams.set(false);
                                }
                            >
                                "Reset all filters"
                            </button>
                        </div>
                    }.into_any()
                } else {
                    let sel = selected_ids.get();
                    let s = settings.get();
                    let scheme = s.naming_scheme.unwrap_or(NamingScheme::Index);
                    let def_fmt = s.default_export_format.unwrap_or(ExportFormat::Jpg);

                    view! {
                        <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                            {list.into_iter().map(|q| {
                                let is_sel = sel.contains(&q.id);
                                view! {
                                    <QuestionCard
                                        question=q
                                        is_selected=is_sel
                                        naming_scheme=scheme
                                        default_format=def_fmt
                                        on_toggle_select=Callback::new(move |id: String| {
                                            selected_ids.update(|set| {
                                                if !set.remove(&id) {
                                                    set.insert(id);
                                                }
                                            });
                                        })
                                        on_edit_box=Callback::new(move |target: QuestionDetection| {
                                            editing_question.set(Some(target));
                                        })
                                        on_view_fullscreen=Callback::new(move |pair: (QuestionDetection, ExportFormat)| {
                                            fullscreen_state.set(Some(pair));
                                        })
                                    />
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }
            }}

            {move || editing_question.get().map(|q| view! {
                <BoundingBoxEditor
                    initial_question=q
                    pages=pages
                    questions=questions
                    on_close=Callback::new(move |_| editing_question.set(None))
                />
            })}

            {move || fullscreen_state.get().map(|(q, fmt)| {
                let scheme = settings.get().naming_scheme.unwrap_or(NamingScheme::Index);
                view! {
                    <FullscreenModal
                        question=q
                        format=fmt
                        naming_scheme=scheme
                        on_close=Callback::new(move |_| fullscreen_state.set(None))
                    />
                }
            })}
        </div>
    }
}
