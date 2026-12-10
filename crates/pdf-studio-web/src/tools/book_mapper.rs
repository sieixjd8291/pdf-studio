//! Pure-Rust Leptos 0.7 `BookChapterMapperView` (`src/components/BookChapterMapperView.tsx` +
//! `src/lib/chapterPdfSplitter.ts` 1:1 port).

use crate::components::modal::Modal;
use crate::components::toast::use_toast;
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::{
    copy_text_to_clipboard, detect_chapter_title_on_pdf_page, download_bytes,
    export_chapter_pdf_bytes, format_book_mapping_to_json, render_pdf_page_to_canvas,
    sanitize_export_stem,
};
use leptos::prelude::*;
use pdf_studio_core::book_pagination::parse_imported_book_mapping_json;
use pdf_studio_core::types::{AppMode, BookChapter, BookMappingResult, ChapterSource};
use pdf_studio_export::zip_writer::StoredZipWriter;
use std::collections::HashMap;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Clone, Copy)]
struct ChapterColorInfo {
    chapter_index: i32,
    color_slot: usize, // 1..=8
    is_start: bool,
}

#[component]
fn PdfPageThumbCanvas(
    pdf_handle: Signal<Option<u32>>,
    page_number: u32,
    scale: Signal<f64>,
) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let is_rendered = RwSignal::new(false);

    Effect::new(move |_| {
        let Some(handle) = pdf_handle.get() else {
            return;
        };
        let s = scale.get();
        let Some(canvas) = canvas_ref.get() else {
            return;
        };
        is_rendered.set(false);
        wasm_bindgen_futures::spawn_local(async move {
            let web_canvas: &web_sys::HtmlCanvasElement = &canvas;
            if render_pdf_page_to_canvas(handle, page_number, s, web_canvas)
                .await
                .is_ok()
            {
                is_rendered.set(true);
            }
        });
    });

    view! {
        <div class="w-full aspect-[1/1.3] relative bg-surface flex items-center justify-center overflow-hidden rounded">
            <canvas
                node_ref=canvas_ref
                class=move || {
                    if is_rendered.get() {
                        "w-full h-full object-contain opacity-100 transition-opacity duration-150"
                    } else {
                        "w-full h-full object-contain opacity-0 transition-opacity duration-150"
                    }
                }
            />
            {move || (!is_rendered.get()).then(|| view! {
                <div class="thumb-skeleton absolute inset-0 flex items-center justify-center text-secondary text-[12px]">
                    {format!("p.{page_number}")}
                </div>
            })}
        </div>
    }
}

#[component]
pub fn BookChapterMapperView(
    mapping_result: RwSignal<Option<BookMappingResult>>,
    pdf_handle: RwSignal<Option<u32>>,
    on_change_mode: Callback<AppMode>,
) -> impl IntoView {
    let toast = use_toast();
    let copied_json = RwSignal::new(false);
    let is_exporting_zip = RwSignal::new(false);
    let export_progress = RwSignal::new(Option::<(usize, usize)>::None);
    let inspected_page = RwSignal::new(Option::<u32>::None);
    let highlighted_chapter_idx = RwSignal::new(Option::<i32>::None);
    let jump_page_input = RwSignal::new(String::new());
    let is_auto_detecting_all = RwSignal::new(false);
    let detecting_row_idx = RwSignal::new(Option::<usize>::None);
    let column_count = RwSignal::new(10u8);
    let sidebar_width = RwSignal::new(460i32);
    let is_table_collapsed = RwSignal::new(false);
    let is_dragging_divider = RwSignal::new(false);
    let mobile_pane = RwSignal::new("pages"); // "pages" | "chapters"
    let inspector_controls = RwSignal::new(false);

    let total_pages = Signal::derive(move || {
        mapping_result
            .get()
            .and_then(|m| {
                m.total_pages
                    .or_else(|| m.chapters.last().map(|c| c.end_page))
            })
            .unwrap_or(1)
            .max(1)
    });

    let page_map = Signal::derive(move || {
        let mut map: HashMap<u32, (ChapterColorInfo, String)> = HashMap::new();
        if let Some(m) = mapping_result.get() {
            for (idx, ch) in m.chapters.iter().enumerate() {
                if ch.start_page > 0 && ch.end_page >= ch.start_page {
                    let slot = (idx % 8) + 1;
                    for p in ch.start_page..=ch.end_page {
                        map.insert(
                            p,
                            (
                                ChapterColorInfo {
                                    chapter_index: ch.chapter_index,
                                    color_slot: slot,
                                    is_start: p == ch.start_page,
                                },
                                ch.chapter_title.clone(),
                            ),
                        );
                    }
                }
            }
        }
        map
    });

    let update_chapter = move |row_idx: usize,
                               new_title: Option<String>,
                               new_start: Option<u32>,
                               new_end: Option<u32>| {
        mapping_result.update(|opt| {
            let Some(ref mut m) = opt else {
                return;
            };
            if let Some(ch) = m.chapters.get_mut(row_idx) {
                if let Some(t) = new_title {
                    ch.chapter_title = t;
                }
                if let Some(s) = new_start {
                    ch.start_page = s;
                }
                if let Some(e) = new_end {
                    ch.end_page = e;
                }
                ch.page_count = if ch.start_page > 0 && ch.end_page >= ch.start_page {
                    Some(ch.end_page - ch.start_page + 1)
                } else {
                    Some(0)
                };
            }
            m.total_discovered_chapters = m.chapters.len();
        });
    };

    let handle_add_chapter = move |_| {
        mapping_result.update(|opt| {
            let Some(ref mut m) = opt else {
                return;
            };
            let next_idx = m
                .chapters
                .iter()
                .map(|c| c.chapter_index)
                .max()
                .unwrap_or(0)
                + 1;
            m.chapters.push(BookChapter {
                chapter_index: next_idx,
                chapter_title: format!("Chapter {next_idx}"),
                start_page: 0,
                end_page: 0,
                page_count: Some(0),
                first_page_preview: None,
                last_page_preview: None,
                source: Some(ChapterSource::Manual),
            });
            m.total_discovered_chapters = m.chapters.len();
        });
    };

    let handle_auto_balance = move |_| {
        let Some(mut curr) = mapping_result.get_untracked() else {
            return;
        };
        if !curr.chapters.iter().any(|c| c.start_page > 0) {
            toast.error("Set at least one start page first.");
            return;
        }
        let tot = total_pages.get_untracked();
        curr.chapters.sort_by_key(|c| c.start_page);
        let len = curr.chapters.len();
        for i in 0..len.saturating_sub(1) {
            let next_s = curr.chapters[i + 1].start_page;
            let curr_s = curr.chapters[i].start_page;
            if next_s > 0 && curr_s > 0 {
                let end = next_s.saturating_sub(1).max(curr_s);
                curr.chapters[i].end_page = end;
                curr.chapters[i].page_count = Some(end - curr_s + 1);
            }
        }
        if let Some(last) = curr.chapters.last_mut() {
            if last.start_page > 0 {
                last.end_page = tot.max(last.start_page);
                last.page_count = Some(last.end_page - last.start_page + 1);
            }
        }
        curr.total_discovered_chapters = curr.chapters.len();
        mapping_result.set(Some(curr));
        toast.success("Chapter ranges balanced with zero gaps.");
    };

    let handle_copy_json = move |_| {
        let Some(m) = mapping_result.get_untracked() else {
            return;
        };
        let raw = format_book_mapping_to_json(&m);
        wasm_bindgen_futures::spawn_local(async move {
            match copy_text_to_clipboard(&raw).await {
                Ok(()) => {
                    copied_json.set(true);
                    if let Some(win) = web_sys::window() {
                        let cb = Closure::once(move || copied_json.set(false));
                        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                            cb.as_ref().unchecked_ref(),
                            2500,
                        );
                        cb.forget();
                    }
                }
                Err(_) => toast.error("Could not copy JSON to the clipboard."),
            }
        });
    };

    let handle_save_json = move |_| {
        let Some(m) = mapping_result.get_untracked() else {
            return;
        };
        let raw = format_book_mapping_to_json(&m);
        let fname = format!("{}_chapter_map.json", sanitize_export_stem(&m.book_title));
        if let Err(e) = download_bytes(raw.as_bytes(), "application/json", &fname) {
            toast.error(e);
        }
    };

    let handle_import_json = move |ev: web_sys::Event| {
        let Some(input) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(file) = input.files().and_then(|fl| fl.get(0)) else {
            return;
        };
        let tot = total_pages.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(buf) = JsFuture::from(file.array_buffer()).await else {
                toast.error("Failed to read JSON file.");
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
            let raw = String::from_utf8_lossy(&bytes);
            match parse_imported_book_mapping_json(&raw, tot) {
                Ok(parsed) => {
                    let imported_chapters: Vec<BookChapter> = parsed
                        .chapters
                        .into_iter()
                        .map(|c| {
                            let s = c.start_page.unwrap_or(0);
                            let e = c.end_page.unwrap_or(s);
                            let count = if s > 0 && e >= s { e - s + 1 } else { 0 };
                            BookChapter {
                                chapter_index: c.chapter_index as i32,
                                chapter_title: c.chapter_title,
                                start_page: s,
                                end_page: e,
                                page_count: Some(count),
                                first_page_preview: None,
                                last_page_preview: None,
                                source: Some(ChapterSource::Manual),
                            }
                        })
                        .collect();
                    let n = imported_chapters.len();
                    mapping_result.update(|opt| {
                        if let Some(ref mut m) = opt {
                            if !parsed.book_title.trim().is_empty() {
                                m.book_title = parsed.book_title;
                            }
                            m.total_discovered_chapters = n;
                            m.chapters = imported_chapters;
                        }
                    });
                    toast.success(format!("Imported {n} chapter(s) from JSON."));
                }
                Err(e) => toast.error(e),
            }
            input.set_value("");
        });
    };

    let handle_download_zip = move |_| {
        let Some(m) = mapping_result.get_untracked() else {
            return;
        };
        let Some(handle) = pdf_handle.get_untracked() else {
            toast.error("PDF document handle unavailable.");
            return;
        };
        let valid: Vec<BookChapter> = m
            .chapters
            .iter()
            .filter(|c| c.start_page > 0 && c.end_page >= c.start_page)
            .cloned()
            .collect();
        if valid.is_empty() {
            toast.error(
                "Add at least one valid chapter range with start and end pages before exporting.",
            );
            return;
        }
        let tot = total_pages.get_untracked();
        is_exporting_zip.set(true);
        export_progress.set(Some((0, valid.len())));

        wasm_bindgen_futures::spawn_local(async move {
            let job_id = crate::storage::next_uid("bm_zip");
            let job_label = format!("{} chapters ZIP", valid.len());
            crate::storage::upsert_bg_job_checkpoint(
                &job_id,
                crate::storage::BackgroundJobKind::Export,
                "Book Mapper",
                &job_label,
                0,
                valid.len(),
            );
            let folder = format!("{}_chapters", sanitize_export_stem(&m.book_title));
            let mut zip = StoredZipWriter::with_capacity(valid.len() * 512_000, valid.len() + 2);

            let mut clean_map = m.clone();
            clean_map.chapters = valid.clone();
            clean_map.total_discovered_chapters = valid.len();
            let raw_json = format_book_mapping_to_json(&clean_map);
            zip.add_file(&format!("{folder}/book_chapters_map.json"), raw_json.as_bytes());

            let mut summary = String::new();
            summary.push_str("BOOK CHAPTER PAGINATION & STRUCTURAL MAP\n");
            summary.push_str("==========================================\n");
            summary.push_str(&format!("Book Title: {}\n", m.book_title));
            summary.push_str(&format!("Total Discovered Chapters: {}\n", valid.len()));
            summary.push_str(&format!("Total Document Pages: {tot}\n\n"));
            summary.push_str("CHAPTER BOUNDARIES & EXACT PAGE RANGES:\n");
            summary.push_str("------------------------------------------\n");
            for ch in &valid {
                let span = ch.end_page - ch.start_page + 1;
                summary.push_str(&format!(
                    "[Chapter {}] \"{}\"\n  • Physical Pages: {} to {} ({} pages)\n",
                    ch.chapter_index, ch.chapter_title, ch.start_page, ch.end_page, span
                ));
            }
            zip.add_file(&format!("{folder}/SUMMARY_RANGES.txt"), summary.as_bytes());

            for (i, ch) in valid.iter().enumerate() {
                export_progress.set(Some((i + 1, valid.len())));
                crate::storage::upsert_bg_job_checkpoint(
                    &job_id,
                    crate::storage::BackgroundJobKind::Export,
                    "Book Mapper",
                    &job_label,
                    i + 1,
                    valid.len(),
                );
                if let Ok(pdf_bytes) = export_chapter_pdf_bytes(handle, ch, tot).await {
                    let pdf_name = format!(
                        "{folder}/{:02}_{}_p{}-p{}.pdf",
                        ch.chapter_index.max(1),
                        sanitize_export_stem(&ch.chapter_title),
                        ch.start_page,
                        ch.end_page
                    );
                    zip.add_file(&pdf_name, &pdf_bytes);
                }
                crate::pdf_interop::yield_to_ui().await;
            }

            let zip_bytes = zip.finish();
            crate::storage::complete_bg_job_checkpoint(&job_id);
            let zip_name = format!(
                "{}_chapters_split.zip",
                sanitize_export_stem(&m.book_title)
            );
            match download_bytes(&zip_bytes, "application/zip", &zip_name) {
                Ok(()) => toast.success(format!("{} chapter PDFs exported as ZIP.", valid.len())),
                Err(e) => toast.error(format!("Could not export ZIP: {e}")),
            }
            is_exporting_zip.set(false);
            export_progress.set(None);
        });
    };

    let handle_detect_all_titles = move |_| {
        let Some(handle) = pdf_handle.get_untracked() else {
            return;
        };
        let Some(m) = mapping_result.get_untracked() else {
            return;
        };
        let targets: Vec<(usize, u32)> = m
            .chapters
            .iter()
            .enumerate()
            .filter(|(_, c)| c.start_page >= 1)
            .map(|(i, c)| (i, c.start_page))
            .collect();
        if targets.is_empty() {
            toast.error("Fill in the start pages before detecting titles.");
            return;
        }
        is_auto_detecting_all.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            for (idx, start_p) in targets {
                if let Some(title) = detect_chapter_title_on_pdf_page(handle, start_p).await {
                    update_chapter(idx, Some(title), None, None);
                }
            }
            is_auto_detecting_all.set(false);
            toast.success("Finished detecting chapter titles.");
        });
    };

    let thumb_scale = Signal::derive(move || {
        if column_count.get() == 8 {
            0.42
        } else {
            0.32
        }
    });
    let pdf_handle_sig = Signal::derive(move || pdf_handle.get());

    view! {
        <div
            class="chapter-workspace"
            on:pointermove=move |ev: web_sys::PointerEvent| {
                if !is_dragging_divider.get_untracked() {
                    return;
                }
                if let Some(win) = web_sys::window() {
                    let ww = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1280.0) as i32;
                    let new_w = ww - ev.client_x();
                    let max_w = 800.min(((ww as f64) * 0.7) as i32);
                    if new_w < 180 {
                        is_table_collapsed.set(true);
                    } else {
                        is_table_collapsed.set(false);
                        sidebar_width.set(new_w.clamp(280, max_w.max(280)));
                    }
                }
            }
            on:pointerup=move |_| is_dragging_divider.set(false)
        >
            <header class="ws-toolbar">
                <div class="ws-title">
                    <span class="ws-title-icon"><Icon kind=IconKind::BookOpen size=17 /></span>
                    <div class="min-w-0">
                        <div class="ws-title-meta">
                            <h1
                                class="ws-book-title"
                                title=move || mapping_result.get().map(|m| m.book_title).unwrap_or_default()
                            >
                                {move || mapping_result.get().map(|m| m.book_title).unwrap_or_default()}
                            </h1>
                            <span class="chip accent">
                                {move || format!(
                                    "{} chapters",
                                    mapping_result.get().map(|m| m.chapters.len()).unwrap_or(0)
                                )}
                            </span>
                            <span class="chip">{move || format!("{} pages", total_pages.get())}</span>
                        </div>
                        <p class="ws-subtitle">"Review pages, adjust chapter ranges, and export."</p>
                    </div>
                </div>

                <div class="ws-actions">
                    <form
                        class="jump-form"
                        on:submit=move |ev| {
                            ev.prevent_default();
                            let tot = total_pages.get_untracked();
                            match jump_page_input.get_untracked().trim().parse::<u32>() {
                                Ok(p) if p >= 1 && p <= tot => {
                                    inspected_page.set(Some(p));
                                    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                                        if let Some(el) = doc.get_element_by_id(&format!("page-thumb-{p}")) {
                                            el.scroll_into_view();
                                        }
                                    }
                                }
                                _ => {
                                    toast.info(format!("Enter a page number between 1 and {tot}."));
                                }
                            }
                        }
                    >
                        <input
                            type="number"
                            min="1"
                            max=move || total_pages.get().to_string()
                            aria-label="Jump to page number"
                            placeholder="Page #"
                            prop:value=move || jump_page_input.get()
                            on:input=move |ev| jump_page_input.set(event_target_value(&ev))
                        />
                        <button type="submit" class="btn secondary btn-sm">"Go"</button>
                    </form>

                    <button
                        type="button"
                        class="btn secondary btn-sm ws-panel-toggle"
                        title=move || if is_table_collapsed.get() {
                            "Open the chapter ranges panel"
                        } else {
                            "Collapse the chapter ranges panel"
                        }
                        on:click=move |_| is_table_collapsed.update(|v| *v = !*v)
                    >
                        <Icon
                            kind=if is_table_collapsed.get() { IconKind::PanelRightOpen } else { IconKind::PanelRightClose }
                            size=14
                        />
                        <span>
                            {move || format!(
                                "Chapter ranges ({})",
                                mapping_result.get().map(|m| m.chapters.len()).unwrap_or(0)
                            )}
                        </span>
                    </button>

                    <button
                        id="copy-json-btn"
                        type="button"
                        class="btn secondary btn-sm"
                        title="Copy the raw chapter JSON to the clipboard"
                        on:click=handle_copy_json
                    >
                        {move || if copied_json.get() {
                            view! { <><Icon kind=IconKind::Check size=14 class="text-positive" />"Copied"</> }.into_any()
                        } else {
                            view! { <><Icon kind=IconKind::Copy size=14 />"Copy JSON"</> }.into_any()
                        }}
                    </button>

                    <button
                        type="button"
                        class="btn secondary btn-sm"
                        title="Download the chapter JSON as a file"
                        on:click=handle_save_json
                    >
                        <Icon kind=IconKind::FileJson size=14 />
                        "Save JSON"
                    </button>

                    <label
                        class="btn secondary btn-sm ws-import-json"
                        style="cursor: pointer;"
                        title="Import a saved chapter mapping JSON file"
                    >
                        <Icon kind=IconKind::Upload size=14 />
                        "Import JSON"
                        <input
                            type="file"
                            accept=".json,application/json"
                            class="sr-only"
                            aria-label="Import chapter mapping JSON"
                            on:change=handle_import_json
                        />
                    </label>

                    <button
                        id="export-zip-btn"
                        type="button"
                        class="btn primary btn-sm"
                        disabled=move || is_exporting_zip.get()
                        title="Split the book into one PDF per chapter and download as ZIP"
                        on:click=handle_download_zip
                    >
                        {move || if is_exporting_zip.get() {
                            let label = match export_progress.get() {
                                Some((c, t)) => format!("Splitting {c}/{t}…"),
                                None => "Extracting…".to_string(),
                            };
                            view! { <><Icon kind=IconKind::RefreshCcw size=14 class="spinner" />{label}</> }.into_any()
                        } else {
                            view! { <><Icon kind=IconKind::Download size=14 />"Export chapters"</> }.into_any()
                        }}
                    </button>
                </div>
            </header>

            <div class="flex-1 min-h-0 flex flex-col lg:flex-row overflow-hidden relative">
                <div class="ws-mobile-tabs" role="tablist" aria-label="Workspace panes">
                    <button
                        type="button"
                        class="ws-mobile-back-btn"
                        title="Back"
                        on:click=move |_| {
                            if inspected_page.get().is_some() {
                                inspected_page.set(None);
                            } else if mobile_pane.get() == "chapters" {
                                mobile_pane.set("pages");
                            } else {
                                on_change_mode.run(AppMode::Dashboard);
                            }
                        }
                    >
                        <Icon kind=IconKind::ArrowLeft size=16 />
                        <span>"Back"</span>
                    </button>
                    <button
                        type="button"
                        role="tab"
                        aria-selected=move || (mobile_pane.get() == "pages").to_string()
                        class=move || if mobile_pane.get() == "pages" { "active" } else { "" }
                        on:click=move |_| mobile_pane.set("pages")
                    >
                        <Icon kind=IconKind::Grid size=14 />
                        "Pages"
                    </button>
                    <button
                        type="button"
                        role="tab"
                        aria-selected=move || (mobile_pane.get() == "chapters").to_string()
                        class=move || if mobile_pane.get() == "chapters" { "active" } else { "" }
                        on:click=move |_| mobile_pane.set("chapters")
                    >
                        <Icon kind=IconKind::Table size=14 />
                        "Chapters"
                    </button>
                </div>

                {/* Left Section: Page Grid Viewer */}
                <div class=move || {
                    if mobile_pane.get() == "pages" {
                        "ws-pane-pages flex-1 flex flex-col min-w-0 min-h-0 pane-active"
                    } else {
                        "ws-pane-pages flex-1 flex flex-col min-w-0 min-h-0"
                    }
                }>
                    <div class="grid-toolbar">
                        <div class="grid-toolbar-label">
                            <Icon kind=IconKind::Grid size=15 />
                            <span>"Page previews"</span>
                            <small>{move || format!("({} pages)", total_pages.get())}</small>
                        </div>

                        <div class="grid-toolbar-tools">
                            <div class="segmented" role="group" aria-label="Thumbnail size">
                                <button
                                    type="button"
                                    aria-pressed=move || (column_count.get() == 8).to_string()
                                    title="8 columns — larger, clearer thumbnails"
                                    on:click=move |_| column_count.set(8)
                                >
                                    "8 cols"
                                </button>
                                <button
                                    type="button"
                                    aria-pressed=move || (column_count.get() == 10).to_string()
                                    title="10 columns — compact overview"
                                    on:click=move |_| column_count.set(10)
                                >
                                    "10 cols"
                                </button>
                            </div>
                            <div class="legend-hint">
                                <span />
                                <span>"Click a page to inspect"</span>
                            </div>
                        </div>
                    </div>

                    <div class="flex-1 min-h-0 overflow-y-auto p-3 sm:p-4">
                        <div class=move || {
                            if column_count.get() == 8 {
                                "grid grid-cols-2 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-8 gap-3"
                            } else {
                                "grid grid-cols-2 sm:grid-cols-5 md:grid-cols-8 lg:grid-cols-10 gap-2"
                            }
                        }>
                            <For
                                each=move || 1..=total_pages.get()
                                key=|p| *p
                                children=move |page_num: u32| {
                                    view! {
                                        <div
                                            id=format!("page-thumb-{page_num}")
                                            class=move || {
                                                let selected = inspected_page.get() == Some(page_num);
                                                let filtered = highlighted_chapter_idx.get().is_some()
                                                    && page_map.get().get(&page_num).map(|(ci, _)| ci.chapter_index) == highlighted_chapter_idx.get();
                                                let mut cls = String::from("page-thumb");
                                                if selected {
                                                    cls.push_str(" selected");
                                                }
                                                if filtered {
                                                    cls.push_str(" filtered");
                                                }
                                                cls
                                            }
                                            style=move || {
                                                let selected = inspected_page.get() == Some(page_num);
                                                let filtered = highlighted_chapter_idx.get().is_some()
                                                    && page_map.get().get(&page_num).map(|(ci, _)| ci.chapter_index) == highlighted_chapter_idx.get();
                                                if !selected && !filtered {
                                                    if let Some((ci, _)) = page_map.get().get(&page_num) {
                                                        return format!(
                                                            "background: var(--ch-{}-bg); border-color: var(--ch-{}-border);",
                                                            ci.color_slot, ci.color_slot
                                                        );
                                                    }
                                                }
                                                String::new()
                                            }
                                            on:click=move |_| inspected_page.set(Some(page_num))
                                        >
                                            <PdfPageThumbCanvas
                                                pdf_handle=pdf_handle_sig
                                                page_number=page_num
                                                scale=thumb_scale
                                            />
                                            <div class="page-thumb-meta">
                                                <span class="page-num">{format!("p.{page_num}")}</span>
                                                {move || {
                                                    page_map.get().get(&page_num).cloned().map(|(ci, ctitle)| {
                                                        let style = if ci.is_start {
                                                            "background: var(--accent-solid); border-color: transparent; color: #fff;".to_string()
                                                        } else {
                                                            format!(
                                                                "background: transparent; border: 1px solid var(--ch-{}-border); color: var(--ch-{}-ink);",
                                                                ci.color_slot, ci.color_slot
                                                            )
                                                        };
                                                        let tag = if ci.is_start {
                                                            format!("Ch.{} ▸", ci.chapter_index)
                                                        } else {
                                                            format!("Ch.{}", ci.chapter_index)
                                                        };
                                                        view! {
                                                            <span
                                                                class="page-thumb-tag"
                                                                style=style
                                                                title=format!("Ch.{}: {}", ci.chapter_index, ctitle)
                                                            >
                                                                {tag}
                                                            </span>
                                                        }
                                                    })
                                                }}
                                            </div>
                                            <div class="page-thumb-overlay">
                                                <span><Icon kind=IconKind::Eye size=14 /></span>
                                            </div>
                                        </div>
                                    }
                                }
                            />
                        </div>
                    </div>
                </div>

                {/* Draggable Resizer Divider */}
                {move || (!is_table_collapsed.get()).then(|| view! {
                    <div
                        role="separator"
                        aria-orientation="vertical"
                        aria-label="Resize chapter panel"
                        class=move || if is_dragging_divider.get() { "ws-divider dragging" } else { "ws-divider" }
                        title="Drag to resize the chapter panel · Double-click to collapse"
                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                            ev.prevent_default();
                            is_dragging_divider.set(true);
                        }
                        on:dblclick=move |_| is_table_collapsed.set(true)
                    >
                        <Icon kind=IconKind::GripVertical size=13 />
                        <button
                            type="button"
                            class="divider-collapse"
                            aria-label="Collapse chapter panel"
                            title="Collapse chapter panel"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                is_table_collapsed.set(true);
                            }
                        >
                            <Icon kind=IconKind::ChevronRight size=12 />
                        </button>
                    </div>
                })}

                {/* Right Section: Chapter Ranges Panel */}
                <div
                    style=move || {
                        if is_table_collapsed.get() {
                            "width: 0px;".to_string()
                        } else {
                            format!("width: {}px;", sidebar_width.get())
                        }
                    }
                    class=move || {
                        let mut cls = String::from("chapter-sidebar ws-pane-chapters");
                        if is_table_collapsed.get() {
                            cls.push_str(" collapsed");
                        }
                        if mobile_pane.get() == "chapters" {
                            cls.push_str(" pane-active");
                        }
                        cls
                    }
                >
                    <div class="sidebar-head">
                        <div class="sidebar-head-label">
                            <Icon kind=IconKind::Table size=15 />
                            <span>"Chapters"</span>
                        </div>
                        <div class="sidebar-head-actions">
                            <button
                                type="button"
                                class="btn secondary btn-sm"
                                disabled=move || is_auto_detecting_all.get()
                                title="Analyze each chapter's start page to auto-detect chapter names"
                                on:click=handle_detect_all_titles
                            >
                                <Icon
                                    kind=IconKind::Sparkles
                                    size=13
                                    class=if is_auto_detecting_all.get() { "spinner" } else { "" }
                                />
                                {move || if is_auto_detecting_all.get() { "Detecting…" } else { "Detect titles" }}
                            </button>
                            <button
                                type="button"
                                class="btn secondary btn-sm"
                                title="Ensure zero gaps between all chapters"
                                on:click=handle_auto_balance
                            >
                                <Icon kind=IconKind::Sliders size=13 />
                                "Zero gaps"
                            </button>
                            <button type="button" class="btn primary btn-sm" on:click=handle_add_chapter>
                                <Icon kind=IconKind::Plus size=13 />
                                "Add chapter"
                            </button>
                            <button
                                type="button"
                                class="icon-btn-sm ws-panel-toggle"
                                aria-label="Collapse chapter panel"
                                title="Collapse chapter panel"
                                on:click=move |_| is_table_collapsed.set(true)
                            >
                                <Icon kind=IconKind::PanelRightClose size=15 />
                            </button>
                        </div>
                    </div>

                    <div class="chapter-rows">
                        {move || {
                            let chapters = mapping_result.get().map(|m| m.chapters).unwrap_or_default();
                            if chapters.is_empty() {
                                view! {
                                    <div class="sidebar-empty">
                                        <div class="icon"><Icon kind=IconKind::Plus size=18 /></div>
                                        <h4>"No chapter ranges"</h4>
                                        <p>"Add a chapter with custom start and end pages."</p>
                                        <button type="button" class="btn primary btn-sm" on:click=handle_add_chapter>
                                            <Icon kind=IconKind::Plus size=13 />
                                            "Add chapter"
                                        </button>
                                    </div>
                                }.into_any()
                            } else {
                                chapters.into_iter().enumerate().map(|(idx, ch)| {
                                    let slot = (idx % 8) + 1;
                                    let ch_idx = ch.chapter_index;
                                    let is_filtered = highlighted_chapter_idx.get() == Some(ch_idx);
                                    let start_str = if ch.start_page > 0 { ch.start_page.to_string() } else { String::new() };
                                    let end_str = if ch.end_page > 0 { ch.end_page.to_string() } else { String::new() };
                                    let count_label = if ch.start_page > 0 && ch.end_page >= ch.start_page {
                                        format!("{} pages", ch.end_page - ch.start_page + 1)
                                    } else {
                                        "— pages".to_string()
                                    };
                                    let ch_for_dl = ch.clone();

                                    view! {
                                        <div class=if is_filtered { "chapter-row filtered" } else { "chapter-row" }>
                                            <div class="chapter-row-top">
                                                <span
                                                    class="chapter-badge"
                                                    style=format!("background: var(--ch-{slot}-bg); color: var(--ch-{slot}-ink);")
                                                >
                                                    {format!("#{ch_idx}")}
                                                </span>
                                                <input
                                                    type="text"
                                                    class="chapter-title-input"
                                                    aria-label=format!("Title of chapter {ch_idx}")
                                                    placeholder="Chapter title…"
                                                    prop:value=ch.chapter_title.clone()
                                                    on:input=move |ev| update_chapter(idx, Some(event_target_value(&ev)), None, None)
                                                />
                                                <button
                                                    type="button"
                                                    class="icon-btn-sm warning"
                                                    disabled=move || detecting_row_idx.get() == Some(idx) || is_auto_detecting_all.get()
                                                    aria-label=format!("Auto-detect title for chapter {ch_idx}")
                                                    title="Auto-detect the title from opening page"
                                                    on:click=move |_| {
                                                        let Some(handle) = pdf_handle.get_untracked() else { return; };
                                                        let s = mapping_result
                                                            .get_untracked()
                                                            .and_then(|m| m.chapters.get(idx).map(|c| c.start_page))
                                                            .unwrap_or(0);
                                                        if s == 0 {
                                                            toast.error("Enter a start page first so the title can be detected.");
                                                            return;
                                                        }
                                                        detecting_row_idx.set(Some(idx));
                                                        wasm_bindgen_futures::spawn_local(async move {
                                                            match detect_chapter_title_on_pdf_page(handle, s).await {
                                                                Some(t) => update_chapter(idx, Some(t), None, None),
                                                                None => toast.error("No title could be detected on that page."),
                                                            }
                                                            detecting_row_idx.set(None);
                                                        });
                                                    }
                                                >
                                                    <Icon
                                                        kind=IconKind::Sparkles
                                                        size=14
                                                        class=if detecting_row_idx.get() == Some(idx) { "spinner" } else { "" }
                                                    />
                                                </button>
                                                <button
                                                    type="button"
                                                    class=if is_filtered { "icon-btn-sm active" } else { "icon-btn-sm" }
                                                    aria-label=format!("Highlight chapter {ch_idx} in the page grid")
                                                    title="Highlight this chapter in the page grid"
                                                    on:click=move |_| {
                                                        highlighted_chapter_idx.update(|curr| {
                                                            *curr = if *curr == Some(ch_idx) { None } else { Some(ch_idx) };
                                                        });
                                                    }
                                                >
                                                    <Icon kind=IconKind::Eye size=14 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="icon-btn-sm accent"
                                                    aria-label=format!("Download chapter {ch_idx} as PDF")
                                                    title="Download this chapter as a PDF"
                                                    on:click=move |_| {
                                                        let Some(handle) = pdf_handle.get_untracked() else { return; };
                                                        if ch_for_dl.start_page == 0 || ch_for_dl.end_page < ch_for_dl.start_page {
                                                            toast.error("Enter valid start and end pages before downloading this chapter.");
                                                            return;
                                                        }
                                                        let tot = total_pages.get_untracked();
                                                        let ch_clone = ch_for_dl.clone();
                                                        wasm_bindgen_futures::spawn_local(async move {
                                                            match export_chapter_pdf_bytes(handle, &ch_clone, tot).await {
                                                                Ok(bytes) => {
                                                                    let fname = format!(
                                                                        "{:02}_{}_pages_{}-{}.pdf",
                                                                        ch_clone.chapter_index.max(1),
                                                                        sanitize_export_stem(&ch_clone.chapter_title),
                                                                        ch_clone.start_page,
                                                                        ch_clone.end_page
                                                                    );
                                                                    let _ = download_bytes(&bytes, "application/pdf", &fname);
                                                                }
                                                                Err(e) => toast.error(format!("Could not extract chapter PDF: {e}")),
                                                            }
                                                        });
                                                    }
                                                >
                                                    <Icon kind=IconKind::Download size=14 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="icon-btn-sm danger"
                                                    aria-label=format!("Delete chapter {ch_idx}")
                                                    title="Delete this chapter row"
                                                    on:click=move |_| {
                                                        mapping_result.update(|opt| {
                                                            if let Some(ref mut m) = opt {
                                                                if idx < m.chapters.len() {
                                                                    m.chapters.remove(idx);
                                                                    m.total_discovered_chapters = m.chapters.len();
                                                                }
                                                            }
                                                        });
                                                    }
                                                >
                                                    <Icon kind=IconKind::Trash2 size=14 />
                                                </button>
                                            </div>

                                            <div class="chapter-row-bottom">
                                                <label>
                                                    <span>"Start"</span>
                                                    <input
                                                        type="number"
                                                        min="1"
                                                        max=total_pages.get().to_string()
                                                        prop:value=start_str
                                                        aria-label=format!("Start page of chapter {ch_idx}")
                                                        placeholder="—"
                                                        class="page-field"
                                                        on:input=move |ev| {
                                                            let v = event_target_value(&ev).trim().parse::<u32>().unwrap_or(0);
                                                            update_chapter(idx, None, Some(v), None);
                                                        }
                                                    />
                                                </label>
                                                <Icon kind=IconKind::ArrowRight size=12 />
                                                <label>
                                                    <span>"End"</span>
                                                    <input
                                                        type="number"
                                                        min="1"
                                                        max=total_pages.get().to_string()
                                                        prop:value=end_str
                                                        aria-label=format!("End page of chapter {ch_idx}")
                                                        placeholder="—"
                                                        class="page-field"
                                                        on:input=move |ev| {
                                                            let v = event_target_value(&ev).trim().parse::<u32>().unwrap_or(0);
                                                            update_chapter(idx, None, None, Some(v));
                                                        }
                                                    />
                                                </label>
                                                <span class="page-count-pill">{count_label}</span>
                                            </div>
                                        </div>
                                    }
                                }).collect_view().into_any()
                            }
                        }}
                    </div>
                </div>

                {move || is_table_collapsed.get().then(|| view! {
                    <button
                        type="button"
                        class="sidebar-tab"
                        title="Open the chapter ranges panel"
                        on:click=move |_| is_table_collapsed.set(false)
                    >
                        <Icon kind=IconKind::PanelRightOpen size=15 />
                        <span>
                            {move || format!(
                                "Chapters ({})",
                                mapping_result.get().map(|m| m.chapters.len()).unwrap_or(0)
                            )}
                        </span>
                    </button>
                })}
            </div>

            {/* High-Resolution Page Inspector Modal */}
            {move || inspected_page.get().map(|pnum| {
                let tot = total_pages.get();
                let ch_info = page_map.get().get(&pnum).cloned();
                let open_ch_idx = mapping_result.get().and_then(|m| {
                    m.chapters
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.start_page > 0 && (c.end_page == 0 || c.end_page < c.start_page))
                        .max_by_key(|(_, c)| c.start_page)
                        .map(|(i, c)| (i, c.chapter_index, c.chapter_title.clone(), c.start_page))
                });
                let can_end = open_ch_idx.as_ref().map(|(_, _, _, sp)| pnum >= *sp).unwrap_or(false);
                let inspector_scale = Signal::derive(|| 1.2);

                view! {
                    <Modal
                        eyebrow=format!("Page {pnum} of {tot}")
                        title="Page inspector"
                        close_label="Close page inspector"
                        on_close=Callback::new(move |_| {
                            inspected_page.set(None);
                            inspector_controls.set(false);
                        })
                        width="lg"
                        body_class="inspector-body"
                        mobile_panes=("Page preview", "Chapter mapping", inspector_controls)
                        header_actions=Box::new(move || view! {
                            <button
                                type="button"
                                class="icon-button bordered"
                                aria-label="Previous page"
                                disabled=pnum <= 1
                                on:click=move |_| inspected_page.set(Some(pnum.saturating_sub(1).max(1)))
                            >
                                <Icon kind=IconKind::ChevronLeft size=16 />
                            </button>
                            <button
                                type="button"
                                class="icon-button bordered"
                                aria-label="Next page"
                                disabled=pnum >= tot
                                on:click=move |_| inspected_page.set(Some((pnum + 1).min(tot)))
                            >
                                <Icon kind=IconKind::ChevronRight size=16 />
                            </button>
                        }.into_any())
                    >
                        <div class="inspector-canvas">
                            <div class="page-frame">
                                <PdfPageThumbCanvas
                                    pdf_handle=pdf_handle_sig
                                    page_number=pnum
                                    scale=inspector_scale
                                />
                            </div>
                        </div>

                        <aside class="inspector-rail">
                            <h3 class="rail-heading">"Chapter mapping"</h3>
                            {if let Some((ci, title)) = ch_info {
                                view! {
                                    <p class="chapter-ref">
                                        "Belongs to "
                                        <strong>{format!("Ch.{}: {}", ci.chapter_index, title)}</strong>
                                    </p>
                                }.into_any()
                            } else {
                                view! {
                                    <p class="chapter-ref">"This page is not part of any chapter range yet."</p>
                                }.into_any()
                            }}
                            <button
                                type="button"
                                class="btn primary"
                                on:click=move |_| {
                                    mapping_result.update(|opt| {
                                        let Some(ref mut m) = opt else { return; };
                                        let next_i = m.chapters.iter().map(|c| c.chapter_index).max().unwrap_or(0) + 1;
                                        m.chapters.push(BookChapter {
                                            chapter_index: next_i,
                                            chapter_title: format!("Chapter {next_i}"),
                                            start_page: pnum,
                                            end_page: 0,
                                            page_count: Some(0),
                                            first_page_preview: None,
                                            last_page_preview: None,
                                            source: Some(ChapterSource::Manual),
                                        });
                                        m.chapters.sort_by_key(|c| c.start_page);
                                        m.total_discovered_chapters = m.chapters.len();
                                    });
                                    toast.success(format!("Chapter started on page {pnum}."));
                                }
                            >
                                <Icon kind=IconKind::Plus size=15 />
                                {format!("Start chapter on page {pnum}")}
                            </button>
                            <button
                                type="button"
                                class="btn secondary"
                                disabled=!can_end
                                on:click=move |_| {
                                    if let Some((row_i, ch_num, ch_title, _)) = open_ch_idx.clone() {
                                        update_chapter(row_i, None, None, Some(pnum));
                                        toast.success(format!("Ended Ch.{ch_num}: {ch_title} on page {pnum}."));
                                    }
                                }
                            >
                                <Icon kind=IconKind::Check size=15 />
                                {format!("End open chapter on page {pnum}")}
                            </button>
                        </aside>
                    </Modal>
                }
            })}
        </div>
    }
}
