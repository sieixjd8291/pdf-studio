//! Dedicated Notebook Library entry screen (LaTeX Studio-style) and compact Editor Pages switcher.

use super::export::{
    export_folder_to_zip_bytes, export_notebook_to_json, export_notebook_to_zip_bytes,
    export_workspace_to_zip_bytes_with_options, import_wbpg_bytes, import_whiteboard_json,
    import_workspace_from_zip_bytes, merge_restored_backup, save_backup_bytes,
    trigger_download_bytes, BackupOptions, SaveBackupOutcome,
};
use super::sidebar::SidebarTab;
use crate::cloud_storage::{
    active_provider, download_backup, is_provider_configured, start_pkce_connect, upload_backup,
    CloudProvider,
};
use crate::icons::{Icon, IconKind};
use crate::storage::{next_uid, now_ms};
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{
    DeletedPageRecord, FolderMovePosition, NotebookFolder, NotebookWorkspace, PageMode,
    WhiteboardNotebook, WhiteboardPage,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteboardViewMode {
    Library,
    Editor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LibDragKind {
    Folder,
    Book,
}

const RECENT_NOTEBOOKS_STORAGE_KEY: &str = "pdf_studio_recent_notebooks_v1";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct RecentNotebookEntry {
    notebook_id: String,
    #[serde(default)]
    last_page_id: Option<String>,
    open_count: u32,
    last_opened_ms: u64,
}

fn load_recent_notebooks() -> Vec<RecentNotebookEntry> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|st| st.get_item(RECENT_NOTEBOOKS_STORAGE_KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str::<Vec<RecentNotebookEntry>>(&raw).ok())
        .unwrap_or_default()
}

fn save_recent_notebooks(entries: &[RecentNotebookEntry]) {
    if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        if entries.is_empty() {
            let _ = st.remove_item(RECENT_NOTEBOOKS_STORAGE_KEY);
        } else if let Ok(json) = serde_json::to_string(entries) {
            let _ = st.set_item(RECENT_NOTEBOOKS_STORAGE_KEY, &json);
        }
    }
}

#[derive(Clone)]
enum LibUndoPayload {
    Page {
        record: DeletedPageRecord,
        prev_active_page_id: Option<String>,
    },
    Notebook {
        book: WhiteboardNotebook,
        records: Vec<DeletedPageRecord>,
        prev_active_page_id: Option<String>,
    },
}

#[derive(Clone)]
struct LibUndoBanner {
    label: String,
    payload: LibUndoPayload,
}

fn is_dark_theme() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
        .map(|el| {
            el.get_attribute("data-theme").as_deref() == Some("dark")
                || el.class_list().contains("dark")
        })
        .unwrap_or(false)
}

fn safe_filename(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | ' ' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn make_notebook_page(nb: &NotebookWorkspace, book_id: &str, mode: PageMode, ts: u64) -> WhiteboardPage {
    let num = nb
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_deref() == Some(book_id))
        .count()
        + 1;
    let id = next_uid("page");
    let mut page = WhiteboardPage::new_with_mode(id, format!("Page {num}"), mode, ts);
    if mode == PageMode::Notebook {
        let vw = web_sys::window()
            .and_then(|w| w.inner_width().ok())
            .and_then(|v| v.as_f64())
            .unwrap_or(1280.0);
        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
        let z = if vw >= 900.0 {
            1.0
        } else {
            ((vw - 24.0) / sheet_w).clamp(0.35, 1.0)
        };
        page.camera.zoom = z;
        page.camera.x = ((vw - sheet_w * z) * 0.5).max(12.0);
        page.camera.y = 28.0;
    }
    page
}

fn place_page_in_book(nb: &mut NotebookWorkspace, page_id: &str, book_id: &str, ts: u64) {
    let folder = nb
        .notebooks
        .iter()
        .find(|b| b.id == book_id)
        .and_then(|b| b.folder_id.clone());
    let next_order = nb
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_deref() == Some(book_id) && p.id != page_id)
        .map(|p| p.order)
        .max()
        .unwrap_or(-1)
        .saturating_add(1);
    if let Some(p) = nb.pages.iter_mut().find(|p| p.id == page_id) {
        p.notebook_id = Some(book_id.to_string());
        p.folder_id = folder;
        p.is_draft = false;
        p.is_quick_note = false;
        p.order = next_order;
        p.updated_at = ts;
    }
}

fn build_deleted_record(nb: &NotebookWorkspace, page: WhiteboardPage, ts: u64) -> DeletedPageRecord {
    let orig_book = page
        .notebook_id
        .as_ref()
        .and_then(|bid| nb.notebooks.iter().find(|b| &b.id == bid));
    let orig_folder_id = orig_book
        .and_then(|b| b.folder_id.clone())
        .or_else(|| page.folder_id.clone());
    let orig_folder_name = orig_folder_id
        .as_ref()
        .and_then(|fid| nb.folders.iter().find(|f| &f.id == fid))
        .map(|f| f.name.clone());
    let orig_book_name = orig_book
        .map(|b| b.name.clone())
        .or_else(|| page.is_quick_note.then(|| "Quick Notes".to_string()));
    DeletedPageRecord {
        original_notebook_id: page.notebook_id.clone(),
        original_notebook_name: orig_book_name,
        original_folder_id: orig_folder_id,
        original_folder_name: orig_folder_name,
        deleted_at: ts,
        page,
    }
}

fn restore_record(
    nb: &mut NotebookWorkspace,
    mut rec: DeletedPageRecord,
    ts: u64,
    tombstones: &HashMap<String, u64>,
) {
    rec.page.updated_at = ts;
    if rec.page.is_quick_note && rec.page.notebook_id.is_none() {
        rec.page.folder_id = None;
    } else if let Some(ref bid) = rec.page.notebook_id {
        if !nb.notebooks.iter().any(|b| &b.id == bid) {
            let folder_id = rec
                .page
                .folder_id
                .clone()
                .filter(|fid| nb.folders.iter().any(|f| &f.id == fid));
            let next_order = nb
                .notebooks
                .iter()
                .filter(|b| b.folder_id == folder_id)
                .map(|b| b.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            nb.notebooks.push(WhiteboardNotebook {
                id: bid.clone(),
                name: rec
                    .original_notebook_name
                    .clone()
                    .unwrap_or_else(|| "Restored Notebook".to_string()),
                folder_id,
                order: next_order,
                collapsed: false,
                updated_at: ts,
            });
        }
    }
    let page_id = rec.page.id.clone();
    nb.deleted_pages.retain(|d| d.page.id != page_id);
    if !nb.pages.iter().any(|p| p.id == page_id) {
        nb.pages.push(rec.page);
    }
    nb.normalize_hierarchy(tombstones);
}

#[component]
pub fn NotebookLibrary(
    notebook: RwSignal<NotebookWorkspace>,
    selected_ids: RwSignal<HashSet<String>>,
    view_mode: RwSignal<WhiteboardViewMode>,
    page_tombstones: StoredValue<HashMap<String, u64>>,
    persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>,
    on_sync_now: Arc<dyn Fn() + Send + Sync>,
) -> impl IntoView {
    let active_tab = RwSignal::new(SidebarTab::Explorer);
    let current_folder_id = RwSignal::new(Option::<String>::None);
    let search = RwSignal::new(String::new());
    let recent_books = RwSignal::new(load_recent_notebooks());
    let editing = RwSignal::new(Option::<(LibDragKind, String)>::None);
    let draft = RwSignal::new(String::new());
    let empty_book_prompt = RwSignal::new(Option::<String>::None);
    let io_menu_open = RwSignal::new(false);
    let search_open = RwSignal::new(false);
    let create_menu_open = RwSignal::new(false);
    let status_msg = RwSignal::new(Option::<String>::None);
    let status_seq = StoredValue::new(0u64);
    let undo_banner = RwSignal::new(Option::<LibUndoBanner>::None);
    let undo_seq = StoredValue::new(0u64);
    let drag_item = RwSignal::new(Option::<(LibDragKind, String)>::None);
    let drop_target = RwSignal::new(Option::<(LibDragKind, String, &'static str)>::None);
    let import_input_ref = NodeRef::<leptos::html::Input>::new();
    let create_wrap_ref = NodeRef::<leptos::html::Div>::new();

    // If background sync removes the currently viewed folder, bounce back to root cleanly.
    Effect::new(move |_| {
        let cur = current_folder_id.get();
        if let Some(fid) = cur {
            let exists = notebook.with(|nb| nb.folders.iter().any(|f| f.id == fid));
            if !exists {
                current_folder_id.set(None);
            }
        }
    });

    // Close the Create-new dropdown on any click outside it.
    Effect::new(move |_| {
        if !create_menu_open.get() {
            return;
        }
        let Some(win) = web_sys::window() else { return };
        let wrap = create_wrap_ref.get_untracked();
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
            move |ev: web_sys::Event| {
                let inside = wrap
                    .as_ref()
                    .and_then(|w| {
                        ev.target()
                            .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                            .map(|n| w.contains(Some(&n)))
                    })
                    .unwrap_or(false);
                if !inside {
                    create_menu_open.set(false);
                }
            },
        );
        let _ = win.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
        let cb = StoredValue::new_local(cb);
        on_cleanup(move || {
            cb.with_value(|cb| {
                let _ = win.remove_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
            });
        });
    });

    let show_status = move |msg: String| {
        let mut token = 0u64;
        status_seq.update_value(|s| {
            *s = s.saturating_add(1);
            token = *s;
        });
        status_msg.set(Some(msg));
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                let is_curr = status_seq.try_with_value(|s| *s == token).unwrap_or(false);
                if is_curr {
                    let _ = status_msg.try_set(None);
                }
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                4000,
            );
        }
    };

    let push_undo = move |label: String, payload: LibUndoPayload| {
        let mut token = 0u64;
        undo_seq.update_value(|s| {
            *s = s.saturating_add(1);
            token = *s;
        });
        undo_banner.set(Some(LibUndoBanner {
            label,
            payload,
        }));
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                let is_curr = undo_seq.try_with_value(|s| *s == token).unwrap_or(false);
                if is_curr {
                    let _ = undo_banner.try_set(None);
                }
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                10_000,
            );
        }
    };

    let persist_undo = Arc::clone(&persist_notebook);
    let do_undo = Callback::new(move |_: ()| {
        let Some(state) = undo_banner.get_untracked() else {
            return;
        };
        undo_banner.set(None);
        let ts = now_ms();
        notebook.update(|nb| {
            match state.payload {
                LibUndoPayload::Page {
                    record,
                    prev_active_page_id,
                } => {
                    page_tombstones.with_value(|t| restore_record(nb, record, ts, t));
                    if let Some(prev) = prev_active_page_id {
                        if nb.pages.iter().any(|p| p.id == prev) {
                            nb.active_page_id = Some(prev);
                        }
                    }
                }
                LibUndoPayload::Notebook {
                    mut book,
                    records,
                    prev_active_page_id,
                } => {
                    book.updated_at = ts;
                    if !nb.notebooks.iter().any(|b| b.id == book.id) {
                        nb.notebooks.push(book);
                    }
                    page_tombstones.with_value(|t| {
                        for rec in records {
                            restore_record(nb, rec, ts, t);
                        }
                    });
                    if let Some(prev) = prev_active_page_id {
                        if nb.pages.iter().any(|p| p.id == prev) {
                            nb.active_page_id = Some(prev);
                        }
                    }
                }
            }
            nb.updated_at = ts;
        });
        notebook.with_untracked(|nb| persist_undo(nb));
    });

    let open_page_in_editor = {
        let persist = Arc::clone(&persist_notebook);
        move |page_id: String| {
            // Enter the editor FIRST and clear transient library UI state so the
            // navigation can never be swallowed by downstream notebook updates.
            selected_ids.set(HashSet::new());
            empty_book_prompt.set(None);
            editing.set(None);
            search.set(String::new());
            view_mode.set(WhiteboardViewMode::Editor);
            let mut changed = false;
            let mut opened_book_id: Option<String> = None;
            notebook.update(|nb| {
                if let Some(pg) = nb.pages.iter().find(|p| p.id == page_id) {
                    opened_book_id = pg.notebook_id.clone();
                    if nb.active_page_id.as_deref() != Some(page_id.as_str()) {
                        nb.active_page_id = Some(page_id.clone());
                        nb.updated_at = now_ms();
                        changed = true;
                    }
                }
            });
            if let Some(bid) = opened_book_id {
                let ts = now_ms();
                recent_books.update(|list| {
                    if let Some(existing) = list.iter_mut().find(|e| e.notebook_id == bid) {
                        existing.open_count = existing.open_count.saturating_add(1);
                        existing.last_opened_ms = ts;
                        existing.last_page_id = Some(page_id.clone());
                    } else {
                        list.push(RecentNotebookEntry {
                            notebook_id: bid,
                            last_page_id: Some(page_id.clone()),
                            open_count: 1,
                            last_opened_ms: ts,
                        });
                    }
                    list.sort_by(|a, b| {
                        b.open_count
                            .cmp(&a.open_count)
                            .then_with(|| b.last_opened_ms.cmp(&a.last_opened_ms))
                    });
                    list.truncate(24);
                    save_recent_notebooks(list);
                });
            }
            if changed {
                notebook.with_untracked(|nb| persist(nb));
            }
        }
    };

    let persist_import = Arc::clone(&persist_notebook);
    let on_import_file = move |ev: web_sys::Event| {
        let Some(input) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(files) = input.files() else { return };
        let count = files.length();
        if count == 0 {
            return;
        }
        let mut collected = Vec::new();
        for i in 0..count {
            if let Some(f) = files.get(i) {
                collected.push(f);
            }
        }
        input.set_value("");
        let persist = Arc::clone(&persist_import);
        wasm_bindgen_futures::spawn_local(async move {
            let mut total_pages = 0usize;
            let mut total_books = 0usize;
            let mut total_skipped = 0usize;
            let mut errors = Vec::new();
            for file in collected {
                let name = file.name();
                let lower = name.to_lowercase();
                let Ok(buf) = JsFuture::from(file.array_buffer()).await else {
                    errors.push(format!("Could not read {name}"));
                    continue;
                };
                let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                let ts = now_ms();
                let parsed = if lower.ends_with(".zip") {
                    let tombs = page_tombstones.get_value();
                    import_workspace_from_zip_bytes(&bytes, ts, &tombs).await
                } else if lower.ends_with(".wbpg") {
                    page_tombstones.with_value(|t| import_wbpg_bytes(&bytes, ts, &name, t))
                } else {
                    match String::from_utf8(bytes) {
                        Ok(txt) => page_tombstones.with_value(|t| import_whiteboard_json(&txt, ts, t)),
                        Err(_) => Err("Unsupported backup file (expected .pdfstudio.zip, .zip, .wbpg, or .json).".to_string()),
                    }
                };
                match parsed {
                    Ok(ws) => {
                        let mut summary = Default::default();
                        notebook.update(|nb| {
                            page_tombstones.with_value(|t| {
                                summary = merge_restored_backup(nb, ws, ts, t);
                            });
                        });
                        if summary.pages_added > 0 || summary.notebooks_added > 0 {
                            notebook.with_untracked(|nb| persist(nb));
                        }
                        total_books += summary.notebooks_added;
                        total_pages += summary.pages_added;
                        total_skipped += summary.pages_skipped;
                    }
                    Err(e) => errors.push(format!("{name}: {e}")),
                }
            }
            if total_pages > 0 {
                let msg = if total_books > 0 && total_skipped > 0 {
                    format!("Restored {total_books} notebook(s), {total_pages} page(s) ({total_skipped} already up to date).")
                } else if total_books > 0 {
                    format!("Restored {total_books} notebook(s), {total_pages} page(s).")
                } else if total_skipped > 0 {
                    format!("Restored {total_pages} page(s) ({total_skipped} already up to date).")
                } else {
                    format!("Restored {total_pages} page(s).")
                };
                show_status(msg);
            } else if total_skipped > 0 && errors.is_empty() {
                show_status(format!("Backup already up to date ({total_skipped} page(s) unchanged)."));
            } else if let Some(err) = errors.first() {
                show_status(format!("Restore failed: {err}"));
            }
        });
    };

    let persist_new_folder = Arc::clone(&persist_notebook);
    let create_folder = Arc::new(move || {
        let ts = now_ms();
        let parent = current_folder_id.get_untracked();
        let id = next_uid("fld");
        let mut created_name = String::new();
        notebook.update(|nb| {
            let name = format!("Folder {}", nb.folders.len() + 1);
            let order = nb
                .ordered_child_folders(parent.as_deref())
                .into_iter()
                .map(|f| f.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            nb.folders
                .push(NotebookFolder::new(id.clone(), name.clone(), parent.clone(), order, ts));
            nb.updated_at = ts;
            created_name = name;
        });
        notebook.with_untracked(|nb| persist_new_folder(nb));
        active_tab.set(SidebarTab::Explorer);
        search.set(String::new());
        editing.set(Some((LibDragKind::Folder, id)));
        draft.set(created_name);
    });

    let persist_new_book = Arc::clone(&persist_notebook);
    let create_notebook = Arc::new(move || {
        let ts = now_ms();
        let parent = current_folder_id.get_untracked();
        let book_id = next_uid("book");
        let mut created_name = String::new();
        notebook.update(|nb| {
            let name = format!("Notebook {}", nb.notebooks.len() + 1);
            let order = nb
                .notebooks
                .iter()
                .filter(|b| b.folder_id == parent)
                .map(|b| b.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            nb.notebooks.push(WhiteboardNotebook {
                id: book_id.clone(),
                name: name.clone(),
                folder_id: parent.clone(),
                order,
                collapsed: false,
                updated_at: ts,
            });
            let first_page = make_notebook_page(nb, &book_id, PageMode::Infinite, ts);
            let first_pid = first_page.id.clone();
            nb.pages.push(first_page);
            place_page_in_book(nb, &first_pid, &book_id, ts);
            nb.updated_at = ts;
            created_name = name;
        });
        notebook.with_untracked(|nb| persist_new_book(nb));
        active_tab.set(SidebarTab::Explorer);
        search.set(String::new());
        editing.set(Some((LibDragKind::Book, book_id)));
        draft.set(created_name);
    });

    let persist_new_qnote = Arc::clone(&persist_notebook);
    let open_new_qnote = open_page_in_editor.clone();
    let create_quick_note = Arc::new(move || {
        let ts = now_ms();
        let id = next_uid("qpage");
        notebook.update(|nb| {
            let num = nb
                .pages
                .iter()
                .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                .count()
                + 1;
            nb.pages
                .push(WhiteboardPage::new_quick_note(id.clone(), format!("Quick Note {num}"), ts));
            nb.active_page_id = Some(id.clone());
            nb.updated_at = ts;
        });
        notebook.with_untracked(|nb| persist_new_qnote(nb));
        open_new_qnote(id);
    });

    let persist_for_body = Arc::clone(&persist_notebook);
    let persist_for_sub = Arc::clone(&persist_notebook);
    let _ = &on_sync_now;

    view! {
        <div class="wb-lib-shell" role="region" aria-label="Notebook Library">
            <input
                type="file"
                accept=".zip,.pdfstudio.zip,.wbpg,.json,.excalidraw,application/zip,application/json,application/octet-stream"
                multiple=true
                class="wb-hidden-input"
                node_ref=import_input_ref
                on:change=on_import_file
            />

            <header class="wb-lib-header">
                <div class="wb-lib-brand">
                    <Icon kind=IconKind::BookOpen size=18 />
                    <h1>"Notebook Library"</h1>
                </div>
                <div class="wb-lib-tabs" role="tablist" aria-label="Library views">
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || (active_tab.get() == SidebarTab::Explorer).to_string()
                            class=move || if active_tab.get() == SidebarTab::Explorer { "wb-lib-tab active" } else { "wb-lib-tab" }
                            on:click=move |_| active_tab.set(SidebarTab::Explorer)
                        >
                            <span>"Notebooks"</span>
                        </button>
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || (active_tab.get() == SidebarTab::Notes).to_string()
                            class=move || if active_tab.get() == SidebarTab::Notes { "wb-lib-tab active" } else { "wb-lib-tab" }
                            on:click=move |_| active_tab.set(SidebarTab::Notes)
                        >
                            <span>"Quick Notes"</span>
                            {move || {
                                let n = notebook.with(|nb| nb.pages.iter().filter(|p| p.is_quick_note && p.notebook_id.is_none()).count());
                                (n > 0).then(|| view! { <span class="wb-lib-badge">{n}</span> })
                            }}
                        </button>
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || (active_tab.get() == SidebarTab::Bin).to_string()
                            class=move || if active_tab.get() == SidebarTab::Bin { "wb-lib-tab active" } else { "wb-lib-tab" }
                            on:click=move |_| active_tab.set(SidebarTab::Bin)
                        >
                            <span>"Bin"</span>
                            {move || {
                                let n = notebook.with(|nb| nb.deleted_pages.len());
                                (n > 0).then(|| view! { <span class="wb-lib-badge">{n}</span> })
                            }}
                        </button>
                </div>

                <div class="wb-lib-search-wrap">
                    <button
                        type="button"
                        class=move || if search_open.get() || !search.get().is_empty() { "wb-lib-btn active" } else { "wb-lib-btn" }
                        title="Search folders, notebooks, pages"
                        aria-label="Search library"
                        aria-expanded=move || search_open.get().to_string()
                        on:click=move |_| {
                            io_menu_open.set(false);
                            create_menu_open.set(false);
                            search_open.update(|v| *v = !*v);
                        }
                    >
                        <Icon kind=IconKind::Search size=14 />
                    </button>
                    {move || search_open.get().then(|| view! {
                        <div class="wb-lib-search wb-lib-search-popover">
                            <Icon kind=IconKind::Search size=14 />
                            <input
                                type="text"
                                placeholder="Search folders, notebooks, pages…"
                                aria-label="Search library"
                                autofocus=true
                                prop:value=move || search.get()
                                on:input=move |ev| search.set(event_target_value(&ev))
                                on:keydown=move |ev| {
                                    if ev.key() == "Escape" {
                                        search_open.set(false);
                                    }
                                }
                            />
                            {move || (!search.get().is_empty()).then(|| view! {
                                <button
                                    type="button"
                                    class="wb-tree-mini-btn"
                                    aria-label="Clear search"
                                    on:click=move |_| search.set(String::new())
                                >
                                    <Icon kind=IconKind::X size=12 />
                                </button>
                            })}
                        </div>
                    })}
                </div>

                <div class="wb-sidebar-io-wrap">
                        <button
                            type="button"
                            class="wb-lib-btn"
                            title="Cloud Backup & Restore (Drive / OneDrive / Files)"
                            aria-label="Cloud backup and restore"
                            on:click=move |_| io_menu_open.update(|v| *v = !*v)
                        >
                            <Icon kind=IconKind::FolderArchive size=14 />
                        </button>
                        {move || io_menu_open.get().then(|| view! {
                            <div class="wb-menu wb-sidebar-io-menu" role="menu">
                                {match active_provider() {
                                    Some(prov) => {
                                        let persist_restore = Arc::clone(&persist_notebook);
                                        let pname = prov.display_name();
                                        view! {
                                            <button
                                                type="button"
                                                class="wb-menu-item"
                                                on:click=move |_| {
                                                    io_menu_open.set(false);
                                                    let dark = is_dark_theme();
                                                    let nb_clone = notebook.get_untracked();
                                                    show_status(format!("Syncing notes-only backup to {pname}…"));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match export_workspace_to_zip_bytes_with_options(&nb_clone, dark, BackupOptions::notes_only()).await {
                                                            Ok(bytes) => {
                                                                let mb = bytes.len() as f64 / (1024.0 * 1024.0);
                                                                match upload_backup(prov, &bytes).await {
                                                                    Ok(()) => show_status(format!("Synced notes-only backup ({mb:.1} MB) to {pname}.")),
                                                                    Err(e) => show_status(e),
                                                                }
                                                            }
                                                            Err(e) => show_status(format!("Backup error: {e}")),
                                                        }
                                                    });
                                                }
                                            >
                                                <Icon kind=IconKind::Cloud size=13 />
                                                <span>{format!("Sync Notes-only Backup ({pname})")}</span>
                                            </button>
                                            <button
                                                type="button"
                                                class="wb-menu-item"
                                                on:click=move |_| {
                                                    io_menu_open.set(false);
                                                    let dark = is_dark_theme();
                                                    let nb_clone = notebook.get_untracked();
                                                    show_status(format!("Syncing full backup to {pname}…"));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match export_workspace_to_zip_bytes_with_options(&nb_clone, dark, BackupOptions::full()).await {
                                                            Ok(bytes) => {
                                                                let mb = bytes.len() as f64 / (1024.0 * 1024.0);
                                                                match upload_backup(prov, &bytes).await {
                                                                    Ok(()) => show_status(format!("Synced full backup ({mb:.1} MB) to {pname}.")),
                                                                    Err(e) => show_status(e),
                                                                }
                                                            }
                                                            Err(e) => show_status(format!("Backup error: {e}")),
                                                        }
                                                    });
                                                }
                                            >
                                                <Icon kind=IconKind::Cloud size=13 />
                                                <span>{format!("Sync Full Backup with PDFs ({pname})")}</span>
                                            </button>
                                            <button
                                                type="button"
                                                class="wb-menu-item"
                                                on:click=move |_| {
                                                    io_menu_open.set(false);
                                                    let persist_cb = Arc::clone(&persist_restore);
                                                    show_status(format!("Restoring from {pname}…"));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match download_backup(prov).await {
                                                            Ok(bytes) => {
                                                                let ts = now_ms();
                                                                let tombstones = page_tombstones.get_value();
                                                                match import_workspace_from_zip_bytes(&bytes, ts, &tombstones).await {
                                                                    Ok(restored) => {
                                                                        notebook.update(|nb| {
                                                                            merge_restored_backup(nb, restored, ts, &tombstones);
                                                                        });
                                                                        notebook.with_untracked(|nb| persist_cb(nb));
                                                                        show_status(format!("Restored backup from {pname}."));
                                                                    }
                                                                    Err(e) => show_status(format!("Restore error: {e}")),
                                                                }
                                                            }
                                                            Err(e) => show_status(e),
                                                        }
                                                    });
                                                }
                                            >
                                                <Icon kind=IconKind::Upload size=13 />
                                                <span>{format!("Restore from Connected Cloud ({pname})")}</span>
                                            </button>
                                        }.into_any()
                                    }
                                    None => {
                                        let gdrive_ready = is_provider_configured(CloudProvider::GoogleDrive);
                                        let onedrive_ready = is_provider_configured(CloudProvider::OneDrive);
                                        view! {
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            disabled=!gdrive_ready
                                            on:click=move |_| {
                                                io_menu_open.set(false);
                                                if !is_provider_configured(CloudProvider::GoogleDrive) {
                                                    show_status("Google Drive is not configured.".to_string());
                                                } else {
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match start_pkce_connect(CloudProvider::GoogleDrive).await {
                                                            Ok(msg) | Err(msg) => show_status(msg),
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Cloud size=13 />
                                            <span>{if gdrive_ready { "Connect Google Drive" } else { "Google Drive (Not configured)" }}</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-menu-item"
                                            disabled=!onedrive_ready
                                            on:click=move |_| {
                                                io_menu_open.set(false);
                                                if !is_provider_configured(CloudProvider::OneDrive) {
                                                    show_status("OneDrive is not configured.".to_string());
                                                } else {
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match start_pkce_connect(CloudProvider::OneDrive).await {
                                                            Ok(msg) | Err(msg) => show_status(msg),
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            <Icon kind=IconKind::Cloud size=13 />
                                            <span>{if onedrive_ready { "Connect OneDrive" } else { "OneDrive (Not configured)" }}</span>
                                        </button>
                                    }.into_any()
                                    }
                                }}
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        if let Some(inp) = import_input_ref.get_untracked() {
                                            inp.click();
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::Upload size=13 />
                                    <span>"Restore from Backup (.pdfstudio.zip / .wbpg / .json)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        let dark = is_dark_theme();
                                        let nb_clone = notebook.get_untracked();
                                        show_status("Preparing notes-only backup…".to_string());
                                        wasm_bindgen_futures::spawn_local(async move {
                                            match export_workspace_to_zip_bytes_with_options(&nb_clone, dark, BackupOptions::notes_only()).await {
                                                Ok(bytes) => {
                                                    let mb = bytes.len() as f64 / (1024.0 * 1024.0);
                                                    match save_backup_bytes(&bytes, "application/zip", "pdf-studio-notes.pdfstudio.zip").await {
                                                        SaveBackupOutcome::SavedToPicker => show_status(format!("Saved notes-only backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Shared => show_status(format!("Shared notes-only backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Downloaded => show_status(format!("Downloaded notes-only backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Cancelled => status_msg.set(None),
                                                    }
                                                }
                                                Err(e) => show_status(format!("Backup error: {e}")),
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::FolderArchive size=13 />
                                    <span>"Save Notes-only Backup (fast, small)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        let dark = is_dark_theme();
                                        let nb_clone = notebook.get_untracked();
                                        show_status("Preparing full library backup…".to_string());
                                        wasm_bindgen_futures::spawn_local(async move {
                                            match export_workspace_to_zip_bytes_with_options(&nb_clone, dark, BackupOptions::full()).await {
                                                Ok(bytes) => {
                                                    let mb = bytes.len() as f64 / (1024.0 * 1024.0);
                                                    match save_backup_bytes(&bytes, "application/zip", "pdf-studio-library.pdfstudio.zip").await {
                                                        SaveBackupOutcome::SavedToPicker => show_status(format!("Saved full backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Shared => show_status(format!("Shared full backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Downloaded => show_status(format!("Downloaded full backup ({mb:.1} MB).")),
                                                        SaveBackupOutcome::Cancelled => status_msg.set(None),
                                                    }
                                                }
                                                Err(e) => show_status(format!("Backup error: {e}")),
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::FolderArchive size=13 />
                                    <span>"Save Full Backup (with PDFs)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        notebook.with_untracked(|nb| {
                                            if let Ok(json) = serde_json::to_string_pretty(nb) {
                                                trigger_download_bytes(json.as_bytes(), "application/json", "whiteboard-workspace.json");
                                                show_status("Exported workspace JSON.".to_string());
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::Save size=13 />
                                    <span>"Export Workspace (.json)"</span>
                                </button>
                            </div>
                        })}
                    </div>

                {move || {
                    let persist_sub = Arc::clone(&persist_for_sub);
                    match active_tab.get() {
                        SidebarTab::Explorer if search.get().trim().is_empty() => {
                            let cur_fid = current_folder_id.get();
                            let breadcrumbs: Vec<(String, String)> = notebook.with(|nb| {
                                cur_fid
                                    .as_deref()
                                    .map(|fid| {
                                        nb.folder_breadcrumbs(fid)
                                            .into_iter()
                                            .map(|f| (f.id.clone(), f.name.clone()))
                                            .collect()
                                    })
                                    .unwrap_or_default()
                            });
                            let p_root = Arc::clone(&persist_sub);
                            view! {
                                <nav class="wb-lib-breadcrumbs" aria-label="Folder path">
                                    <button
                                        type="button"
                                        class=if cur_fid.is_none() { "wb-lib-crumb current" } else { "wb-lib-crumb" }
                                        on:click=move |_| current_folder_id.set(None)
                                        on:dragover=move |ev: web_sys::DragEvent| {
                                            if drag_item.get_untracked().is_some() {
                                                ev.prevent_default();
                                            }
                                        }
                                        on:drop=move |ev: web_sys::DragEvent| {
                                            let Some((sk, sid)) = drag_item.get_untracked() else { return };
                                            ev.prevent_default();
                                            drag_item.set(None);
                                            drop_target.set(None);
                                            let ts = now_ms();
                                            let mut changed = false;
                                            notebook.update(|nb_m| {
                                                match sk {
                                                    LibDragKind::Folder => {
                                                        changed = nb_m.move_folder(&sid, None, FolderMovePosition::Inside, ts);
                                                    }
                                                    LibDragKind::Book => {
                                                        if let Some(b) = nb_m.notebooks.iter_mut().find(|b| b.id == sid) {
                                                            if b.folder_id.is_some() {
                                                                b.folder_id = None;
                                                                b.updated_at = ts;
                                                                changed = true;
                                                            }
                                                        }
                                                        if changed {
                                                            for p in nb_m.pages.iter_mut().filter(|p| p.notebook_id.as_deref() == Some(sid.as_str())) {
                                                                p.folder_id = None;
                                                            }
                                                            nb_m.updated_at = ts;
                                                        }
                                                    }
                                                }
                                            });
                                            if changed {
                                                notebook.with_untracked(|nb_m| p_root(nb_m));
                                            }
                                        }
                                    >
                                        <Icon kind=IconKind::BookOpen size=13 />
                                        <span>"Library"</span>
                                    </button>
                                    {breadcrumbs.into_iter().map(|(fid, fname)| {
                                        let is_last = cur_fid.as_deref() == Some(fid.as_str());
                                        let fid_click = fid.clone();
                                        let fid_over = fid.clone();
                                        let fid_drop = fid.clone();
                                        let p_crumb = Arc::clone(&persist_sub);
                                        view! {
                                            <span class="wb-lib-crumb-sep">"/"</span>
                                            <button
                                                type="button"
                                                class=if is_last { "wb-lib-crumb current" } else { "wb-lib-crumb" }
                                                on:click=move |_| current_folder_id.set(Some(fid_click.clone()))
                                                on:dragover=move |ev: web_sys::DragEvent| {
                                                    if let Some((sk, sid)) = drag_item.get_untracked() {
                                                        if sk == LibDragKind::Folder && sid == fid_over { return; }
                                                        ev.prevent_default();
                                                    }
                                                }
                                                on:drop=move |ev: web_sys::DragEvent| {
                                                    let Some((sk, sid)) = drag_item.get_untracked() else { return };
                                                    ev.prevent_default();
                                                    drag_item.set(None);
                                                    drop_target.set(None);
                                                    let ts = now_ms();
                                                    let mut changed = false;
                                                    notebook.update(|nb_m| match sk {
                                                        LibDragKind::Folder => {
                                                            changed = nb_m.move_folder(&sid, Some(&fid_drop), FolderMovePosition::Inside, ts);
                                                        }
                                                        LibDragKind::Book => {
                                                            if let Some(b) = nb_m.notebooks.iter_mut().find(|b| b.id == sid) {
                                                                if b.folder_id.as_deref() != Some(fid_drop.as_str()) {
                                                                    b.folder_id = Some(fid_drop.clone());
                                                                    b.updated_at = ts;
                                                                    changed = true;
                                                                }
                                                            }
                                                            if changed {
                                                                for p in nb_m.pages.iter_mut().filter(|p| p.notebook_id.as_deref() == Some(sid.as_str())) {
                                                                    p.folder_id = Some(fid_drop.clone());
                                                                }
                                                                nb_m.updated_at = ts;
                                                            }
                                                        }
                                                    });
                                                    if changed {
                                                        notebook.with_untracked(|nb_m| p_crumb(nb_m));
                                                    }
                                                }
                                            >
                                                <span>{fname}</span>
                                            </button>
                                        }
                                    }).collect_view()}
                                </nav>
                            }.into_any()
                        }
                        SidebarTab::Explorer => {
                            view! { <span class="wb-lib-subbar-note">"Search results"</span> }.into_any()
                        }
                        SidebarTab::Notes => {
                            let n = notebook.with(|nb| {
                                nb.pages
                                    .iter()
                                    .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                                    .count()
                            });
                            view! { <span class="wb-lib-subbar-note">{format!("{n} quick note(s)")}</span> }.into_any()
                        }
                        SidebarTab::Bin => {
                            let n = notebook.with(|nb| nb.deleted_pages.len());
                            view! { <span class="wb-lib-subbar-note">{format!("{n} deleted item(s)")}</span> }.into_any()
                        }
                    }
                }}
                <div class="wb-lib-header-actions">
                    <div class="wb-lib-create-wrap" node_ref=create_wrap_ref>
                        <button
                            type="button"
                            class="wb-lib-btn primary"
                            title="Create new folder, notebook, or quick note"
                            aria-label="Create new"
                            aria-haspopup="menu"
                            aria-expanded=move || create_menu_open.get().to_string()
                            on:click=move |_| create_menu_open.update(|v| *v = !*v)
                        >
                            <Icon kind=IconKind::Plus size=14 />
                            <span>"Create New"</span>
                            <Icon kind=IconKind::ChevronDown size=12 />
                        </button>
                        {move || create_menu_open.get().then(|| {
                            let create_folder = Arc::clone(&create_folder);
                            let create_notebook = Arc::clone(&create_notebook);
                            let create_quick_note = Arc::clone(&create_quick_note);
                            view! {
                            <div class="wb-menu wb-lib-create-menu" role="menu" aria-label="Create new">
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        create_menu_open.set(false);
                                        create_folder();
                                    }
                                >
                                    <Icon kind=IconKind::FolderPlus size=13 />
                                    <span>"New Folder"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        create_menu_open.set(false);
                                        create_notebook();
                                    }
                                >
                                    <Icon kind=IconKind::BookOpen size=13 />
                                    <span>"New Notebook"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        create_menu_open.set(false);
                                        create_quick_note();
                                    }
                                >
                                    <Icon kind=IconKind::FileText size=13 />
                                    <span>"Quick Note"</span>
                                </button>
                            </div>
                            }
                        })}
                    </div>
                </div>
            </header>

            {move || status_msg.get().map(|m| view! {
                <div class="wb-lib-banner" role="status">{m}</div>
            })}

            {move || undo_banner.get().map(|b| view! {
                <div class="wb-lib-banner undo" role="status">
                    <span>{b.label}</span>
                    <button type="button" class="wb-lib-btn" on:click=move |_| do_undo.run(())>"Undo"</button>
                </div>
            })}

            <div class="wb-lib-main">
                {move || {
                    let tab = active_tab.get();
                    let q = search.get().trim().to_lowercase();
                    let persist_body = Arc::clone(&persist_for_body);
                    let open_pg = open_page_in_editor.clone();

                    match tab {
                        SidebarTab::Explorer => notebook.with(|nb| {
                            if !q.is_empty() {
                                // Workspace-wide search results with path breadcrumbs
                                let matching_folders: Vec<_> = nb
                                    .folders
                                    .iter()
                                    .filter(|f| f.name.to_lowercase().contains(&q))
                                    .cloned()
                                    .collect();
                                let matching_books: Vec<_> = nb
                                    .notebooks
                                    .iter()
                                    .filter(|b| b.name.to_lowercase().contains(&q))
                                    .cloned()
                                    .collect();
                                let matching_pages: Vec<_> = nb
                                    .pages
                                    .iter()
                                    .filter(|p| p.name.to_lowercase().contains(&q))
                                    .cloned()
                                    .collect();
                                if matching_folders.is_empty() && matching_books.is_empty() && matching_pages.is_empty() {
                                    return view! {
                                        <div class="wb-lib-empty">
                                            <Icon kind=IconKind::Search size=28 />
                                            <h3>"No matching folders, notebooks, or pages"</h3>
                                            <p>"Try a different search term or clear the filter."</p>
                                            <button type="button" class="wb-lib-btn" on:click=move |_| search.set(String::new())>"Clear search"</button>
                                        </div>
                                    }.into_any();
                                }
                                return view! {
                                    <div class="wb-lib-search-results">
                                        {(!matching_folders.is_empty()).then(|| view! {
                                            <section class="wb-lib-section">
                                                <h2 class="wb-lib-section-title">"Folders"</h2>
                                                <div class="wb-lib-grid">
                                                    {matching_folders.into_iter().map(|f| {
                                                        let path = nb.folder_breadcrumbs(&f.id).into_iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(" / ");
                                                        let fid = f.id.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="wb-lib-card"
                                                                on:click=move |_| {
                                                                    search.set(String::new());
                                                                    current_folder_id.set(Some(fid.clone()));
                                                                }
                                                            >
                                                                <div class="wb-lib-card-head">
                                                                    <Icon kind=IconKind::Folder size=18 />
                                                                    <span class="wb-lib-card-name">{f.name}</span>
                                                                </div>
                                                                <span class="wb-lib-card-meta">{path}</span>
                                                            </button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            </section>
                                        })}
                                        {(!matching_books.is_empty()).then(|| view! {
                                            <section class="wb-lib-section">
                                                <h2 class="wb-lib-section-title">"Notebooks"</h2>
                                                <div class="wb-lib-grid">
                                                    {matching_books.into_iter().map(|b| {
                                                        // Open notebook on its last-edited page (highest updated_at),
                                                        // falling back to earliest order if untouched.
                                                        let first_pid = nb.pages.iter().filter(|p| p.notebook_id.as_ref() == Some(&b.id)).max_by_key(|p| (p.updated_at, std::cmp::Reverse(p.order))).map(|p| p.id.clone());
                                                        let path = b.folder_id.as_deref().map(|fid| nb.folder_breadcrumbs(fid).into_iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(" / ")).unwrap_or_else(|| "Library".to_string());
                                                        let open_fn = open_pg.clone();
                                                        let bid = b.id.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="wb-lib-card"
                                                                on:click=move |_| {
                                                                    if let Some(pid) = first_pid.clone() {
                                                                        open_fn(pid);
                                                                    } else {
                                                                        // Empty notebook: jump to its folder and
                                                                        // surface the create-first-page prompt there.
                                                                        search.set(String::new());
                                                                        current_folder_id.set(b.folder_id.clone());
                                                                        empty_book_prompt.set(Some(bid.clone()));
                                                                    }
                                                                }
                                                            >
                                                                <div class="wb-lib-card-head">
                                                                    <Icon kind=IconKind::BookOpen size=18 />
                                                                    <span class="wb-lib-card-name">{b.name}</span>
                                                                </div>
                                                                <span class="wb-lib-card-meta">{path}</span>
                                                            </button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            </section>
                                        })}
                                        {(!matching_pages.is_empty()).then(|| view! {
                                            <section class="wb-lib-section">
                                                <h2 class="wb-lib-section-title">"Pages"</h2>
                                                <div class="wb-lib-grid">
                                                    {matching_pages.into_iter().map(|p| {
                                                        let bname = p.notebook_id.as_ref().and_then(|bid| nb.notebooks.iter().find(|b| &b.id == bid).map(|b| b.name.clone())).unwrap_or_else(|| if p.is_quick_note { "Quick Notes".to_string() } else { "Loose Page".to_string() });
                                                        let pid = p.id.clone();
                                                        let open_fn = open_pg.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="wb-lib-card"
                                                                on:click=move |_| open_fn(pid.clone())
                                                            >
                                                                <div class="wb-lib-card-head">
                                                                    <Icon kind=IconKind::FileText size=16 />
                                                                    <span class="wb-lib-card-name">{p.name}</span>
                                                                </div>
                                                                <span class="wb-lib-card-meta">{bname}</span>
                                                            </button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            </section>
                                        })}
                                    </div>
                                }.into_any();
                            }

                            let cur_fid = current_folder_id.get();

                            let folders: Vec<NotebookFolder> = nb
                                .ordered_child_folders(cur_fid.as_deref())
                                .into_iter()
                                .cloned()
                                .collect();
                            let mut books: Vec<WhiteboardNotebook> = nb
                                .notebooks
                                .iter()
                                .filter(|b| b.folder_id == cur_fid)
                                .cloned()
                                .collect();
                            books.sort_by(|a, b| (a.order, &a.name, &a.id).cmp(&(b.order, &b.name, &b.id)));

                            let loose_pages: Vec<WhiteboardPage> = if cur_fid.is_none() {
                                nb.pages
                                    .iter()
                                    .filter(|p| !p.is_quick_note && p.notebook_id.as_ref().is_none_or(|bid| !nb.notebooks.iter().any(|b| &b.id == bid)))
                                    .cloned()
                                    .collect()
                            } else {
                                Vec::new()
                            };

                            let recent_items: Vec<(WhiteboardNotebook, u32, Option<String>, usize)> = if cur_fid.is_none() {
                                let mut entries = recent_books.get();
                                entries.sort_by(|a, b| {
                                    b.open_count
                                        .cmp(&a.open_count)
                                        .then_with(|| b.last_opened_ms.cmp(&a.last_opened_ms))
                                });
                                entries
                                    .into_iter()
                                    .filter_map(|e| {
                                        let book = nb.notebooks.iter().find(|b| b.id == e.notebook_id)?.clone();
                                        let page_count = nb
                                            .pages
                                            .iter()
                                            .filter(|p| p.notebook_id.as_deref() == Some(book.id.as_str()))
                                            .count();
                                        let target_page = e
                                            .last_page_id
                                            .filter(|pid| {
                                                nb.pages.iter().any(|p| {
                                                    p.id == *pid
                                                        && p.notebook_id.as_deref() == Some(book.id.as_str())
                                                })
                                            })
                                            .or_else(|| {
                                                nb.pages
                                                    .iter()
                                                    .find(|p| p.notebook_id.as_deref() == Some(book.id.as_str()))
                                                    .map(|p| p.id.clone())
                                            });
                                        Some((book, e.open_count, target_page, page_count))
                                    })
                                    .take(6)
                                    .collect()
                            } else {
                                Vec::new()
                            };

                            view! {
                                <div class="wb-lib-browser">
                                    {if folders.is_empty() && books.is_empty() && loose_pages.is_empty() {
                                        view! {
                                            <div class="wb-lib-empty">
                                                <Icon kind=IconKind::BookOpen size=30 />
                                                <h3>{if cur_fid.is_some() { "This folder is empty" } else { "No notebooks yet" }}</h3>
                                                <p>"Create a folder or notebook to start taking notes."</p>
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <div class="wb-lib-sections">
                                                {(!recent_items.is_empty()).then(|| {
                                                    let open_recent = open_pg.clone();
                                                    view! {
                                                        <section class="wb-lib-section">
                                                            <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 8px;">
                                                                <h2 class="wb-lib-section-title" style="margin: 0;">"Recent"</h2>
                                                                <button
                                                                    type="button"
                                                                    class="wb-lib-btn"
                                                                    style="padding: 3px 9px; font-size: 11px;"
                                                                    title="Clear recent notebooks"
                                                                    on:click=move |_| {
                                                                        recent_books.set(Vec::new());
                                                                        save_recent_notebooks(&[]);
                                                                    }
                                                                >
                                                                    <span>"Clear"</span>
                                                                </button>
                                                            </div>
                                                            <div class="wb-lib-grid">
                                                                {recent_items.into_iter().map(|(book, count, target_pid, page_count)| {
                                                                    let open_fn = open_recent.clone();
                                                                    let bid = book.id.clone();
                                                                    let meta = format!(
                                                                        "{page_count} page{} · Opened {count}×",
                                                                        if page_count == 1 { "" } else { "s" }
                                                                    );
                                                                    view! {
                                                                        <button
                                                                            type="button"
                                                                            class="wb-lib-card"
                                                                            on:click=move |_| {
                                                                                if let Some(pid) = target_pid.clone() {
                                                                                    open_fn(pid);
                                                                                } else {
                                                                                    empty_book_prompt.set(Some(bid.clone()));
                                                                                }
                                                                            }
                                                                        >
                                                                            <div class="wb-lib-card-head">
                                                                                <Icon kind=IconKind::BookOpen size=18 />
                                                                                <span class="wb-lib-card-name">{book.name}</span>
                                                                            </div>
                                                                            <span class="wb-lib-card-meta">{meta}</span>
                                                                        </button>
                                                                    }
                                                                }).collect_view()}
                                                            </div>
                                                        </section>
                                                    }
                                                })}
                                                {(!folders.is_empty()).then(|| view! {
                                                    <section class="wb-lib-section">
                                                        <h2 class="wb-lib-section-title">"Folders"</h2>
                                                        <div class="wb-lib-grid">
                                                            {folders.into_iter().map(|f| {
                                                                let fid = f.id.clone();
                                                                let fname = f.name.clone();
                                                                let child_count = nb.ordered_child_folders(Some(&fid)).len()
                                                                    + nb.notebooks.iter().filter(|b| b.folder_id.as_deref() == Some(fid.as_str())).count();
                                                                let is_renaming = editing.get().as_ref().is_some_and(|(k, id)| *k == LibDragKind::Folder && id == &fid);
                                                                let fid_open = fid.clone();
                                                                let fid_ren = fid.clone();
                                                                let fname_ren = fname.clone();
                                                                let fid_commit = fid.clone();
                                                                let fid_up = fid.clone();
                                                                let fid_dn = fid.clone();
                                                                let fid_del = fid.clone();
                                                                let fid_exp = fid.clone();
                                                                let fname_exp = fname.clone();
                                                                let fid_drag = fid.clone();
                                                                let fid_over = fid.clone();
                                                                let fid_drop = fid.clone();
                                                                let fid_style = fid.clone();
                                                                let p_commit = Arc::clone(&persist_body);
                                                                let p_up = Arc::clone(&persist_body);
                                                                let p_dn = Arc::clone(&persist_body);
                                                                let p_del = Arc::clone(&persist_body);
                                                                let p_drop = Arc::clone(&persist_body);
                                                                view! {
                                                                    <div
                                                                        class="wb-lib-card folder"
                                                                        draggable=if is_renaming { "false" } else { "true" }
                                                                        style:box-shadow=move || match drop_target.get() {
                                                                            Some((LibDragKind::Folder, ref did, "before")) if did == &fid_style => "inset 3px 0 0 0 var(--accent, #2563eb)",
                                                                            Some((LibDragKind::Folder, ref did, "after")) if did == &fid_style => "inset -3px 0 0 0 var(--accent, #2563eb)",
                                                                            Some((LibDragKind::Folder, ref did, "inside")) if did == &fid_style => "inset 0 0 0 2px var(--accent, #2563eb)",
                                                                            _ => "none",
                                                                        }
                                                                        on:dragstart=move |ev: web_sys::DragEvent| {
                                                                            drag_item.set(Some((LibDragKind::Folder, fid_drag.clone())));
                                                                            if let Some(dt) = ev.data_transfer() {
                                                                                let _ = dt.set_data("text/plain", &fid_drag);
                                                                                dt.set_effect_allowed("move");
                                                                            }
                                                                        }
                                                                        on:dragend=move |_| {
                                                                            drag_item.set(None);
                                                                            drop_target.set(None);
                                                                        }
                                                                        on:dragover=move |ev: web_sys::DragEvent| {
                                                                            let Some((sk, sid)) = drag_item.get_untracked() else { return };
                                                                            if sk == LibDragKind::Folder {
                                                                                if sid == fid_over { return; }
                                                                                let ok = notebook.try_with_untracked(|nb_m| !nb_m.folder_is_descendant(&fid_over, &sid)).unwrap_or(false);
                                                                                if !ok { return; }
                                                                            }
                                                                            ev.prevent_default();
                                                                            let pos = if sk == LibDragKind::Book {
                                                                                "inside"
                                                                            } else if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
                                                                                let rect = el.get_bounding_client_rect();
                                                                                let rel = (ev.client_x() as f64 - rect.left()) / rect.width().max(1.0);
                                                                                if rel < 0.25 { "before" } else if rel > 0.75 { "after" } else { "inside" }
                                                                            } else {
                                                                                "inside"
                                                                            };
                                                                            drop_target.set(Some((LibDragKind::Folder, fid_over.clone(), pos)));
                                                                        }
                                                                        on:drop=move |ev: web_sys::DragEvent| {
                                                                            let Some((sk, sid)) = drag_item.get_untracked() else { return };
                                                                            ev.prevent_default();
                                                                            let pos = drop_target.get_untracked().filter(|(_, did, _)| did == &fid_drop).map(|(_, _, p)| p).unwrap_or("inside");
                                                                            drag_item.set(None);
                                                                            drop_target.set(None);
                                                                            let ts = now_ms();
                                                                            let mut changed = false;
                                                                            notebook.update(|nb_m| match sk {
                                                                                LibDragKind::Folder => {
                                                                                    let mp = match pos {
                                                                                        "before" => FolderMovePosition::Before,
                                                                                        "after" => FolderMovePosition::After,
                                                                                        _ => FolderMovePosition::Inside,
                                                                                    };
                                                                                    changed = nb_m.move_folder(&sid, Some(&fid_drop), mp, ts);
                                                                                }
                                                                                LibDragKind::Book => {
                                                                                    if let Some(b) = nb_m.notebooks.iter_mut().find(|b| b.id == sid) {
                                                                                        if b.folder_id.as_deref() != Some(fid_drop.as_str()) {
                                                                                            b.folder_id = Some(fid_drop.clone());
                                                                                            b.updated_at = ts;
                                                                                            changed = true;
                                                                                        }
                                                                                    }
                                                                                    if changed {
                                                                                        for p in nb_m.pages.iter_mut().filter(|p| p.notebook_id.as_deref() == Some(sid.as_str())) {
                                                                                            p.folder_id = Some(fid_drop.clone());
                                                                                        }
                                                                                        nb_m.updated_at = ts;
                                                                                    }
                                                                                }
                                                                            });
                                                                            if changed {
                                                                                notebook.with_untracked(|nb_m| p_drop(nb_m));
                                                                            }
                                                                        }
                                                                    >
                                                                        <div class="wb-lib-card-main" on:click=move |_| {
                                                                            if !is_renaming {
                                                                                current_folder_id.set(Some(fid_open.clone()));
                                                                            }
                                                                        }>
                                                                            <div class="wb-lib-card-head">
                                                                                <Icon kind=IconKind::Folder size=18 />
                                                                                {if is_renaming {
                                                                                    let commit = move || {
                                                                                        let val = draft.get_untracked().trim().to_string();
                                                                                        editing.set(None);
                                                                                        if !val.is_empty() {
                                                                                            let ts = now_ms();
                                                                                            notebook.update(|nb_m| {
                                                                                                if let Some(fm) = nb_m.folders.iter_mut().find(|x| x.id == fid_commit) {
                                                                                                    fm.name = val;
                                                                                                    fm.updated_at = ts;
                                                                                                    nb_m.updated_at = ts;
                                                                                                }
                                                                                            });
                                                                                            notebook.with_untracked(|nb_m| p_commit(nb_m));
                                                                                        }
                                                                                    };
                                                                                    let commit_blur = commit.clone();
                                                                                    view! {
                                                                                        <input
                                                                                            class="wb-tree-input"
                                                                                            autofocus=true
                                                                                            prop:value=move || draft.get()
                                                                                            on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                                                                                            on:input=move |ev| draft.set(event_target_value(&ev))
                                                                                            on:blur=move |_| commit_blur()
                                                                                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                                                                if ev.is_composing() || ev.key_code() == 229 { return; }
                                                                                                if ev.key() == "Escape" { editing.set(None); }
                                                                                                else if ev.key() == "Enter" { commit(); }
                                                                                            }
                                                                                        />
                                                                                    }.into_any()
                                                                                } else {
                                                                                    view! { <span class="wb-lib-card-name">{fname}</span> }.into_any()
                                                                                }}
                                                                            </div>
                                                                            <span class="wb-lib-card-meta">{format!("{child_count} item(s)")}</span>
                                                                        </div>
                                                                        <div class="wb-lib-card-actions">
                                                                            <button type="button" class="wb-tree-mini-btn" title="Move earlier" aria-label="Move folder earlier" on:click=move |_| {
                                                                                let ts = now_ms();
                                                                                let mut changed = false;
                                                                                notebook.update(|nb_m| { changed = nb_m.move_folder_step(&fid_up, -1, ts); });
                                                                                if changed { notebook.with_untracked(|nb_m| p_up(nb_m)); }
                                                                            }>
                                                                                <span>"↑"</span>
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn" title="Move later" aria-label="Move folder later" on:click=move |_| {
                                                                                let ts = now_ms();
                                                                                let mut changed = false;
                                                                                notebook.update(|nb_m| { changed = nb_m.move_folder_step(&fid_dn, 1, ts); });
                                                                                if changed { notebook.with_untracked(|nb_m| p_dn(nb_m)); }
                                                                            }>
                                                                                <span>"↓"</span>
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn" title="Rename folder" aria-label="Rename folder" on:click=move |_| {
                                                                                editing.set(Some((LibDragKind::Folder, fid_ren.clone())));
                                                                                draft.set(fname_ren.clone());
                                                                            }>
                                                                                <Icon kind=IconKind::Pencil size=12 />
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn" title="Save folder backup (Drive / OneDrive / Files)" aria-label="Backup folder" on:click=move |_| {
                                                                                let dark = is_dark_theme();
                                                                                let nb_clone = notebook.get_untracked();
                                                                                let id_c = fid_exp.clone();
                                                                                let nm_c = fname_exp.clone();
                                                                                show_status(format!("Preparing backup for {nm_c}…"));
                                                                                wasm_bindgen_futures::spawn_local(async move {
                                                                                    match export_folder_to_zip_bytes(&nb_clone, &id_c, dark).await {
                                                                                        Ok(bytes) => {
                                                                                            let fname = format!("{}.pdfstudio.zip", safe_filename(&nm_c, "folder"));
                                                                                            match save_backup_bytes(&bytes, "application/zip", &fname).await {
                                                                                                SaveBackupOutcome::SavedToPicker => show_status("Saved folder backup.".to_string()),
                                                                                                SaveBackupOutcome::Shared => show_status("Shared folder backup.".to_string()),
                                                                                                SaveBackupOutcome::Downloaded => show_status("Downloaded folder backup (.pdfstudio.zip).".to_string()),
                                                                                                SaveBackupOutcome::Cancelled => status_msg.set(None),
                                                                                            }
                                                                                        }
                                                                                        Err(e) => show_status(format!("Backup error: {e}")),
                                                                                    }
                                                                                });
                                                                            }>
                                                                                <Icon kind=IconKind::Download size=12 />
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn danger" title="Delete folder (keeps notebooks at root)" aria-label="Delete folder" on:click=move |_| {
                                                                                let ts = now_ms();
                                                                                notebook.update(|nb_m| {
                                                                                    nb_m.folders.retain(|x| x.id != fid_del);
                                                                                    for child in nb_m.folders.iter_mut().filter(|x| x.parent_id.as_deref() == Some(fid_del.as_str())) {
                                                                                        child.parent_id = None;
                                                                                        child.updated_at = ts;
                                                                                    }
                                                                                    for b in nb_m.notebooks.iter_mut().filter(|x| x.folder_id.as_deref() == Some(fid_del.as_str())) {
                                                                                        b.folder_id = None;
                                                                                        b.updated_at = ts;
                                                                                    }
                                                                                    page_tombstones.update_value(|t| {
                                                                                        t.insert(fid_del.clone(), ts);
                                                                                        nb_m.normalize_hierarchy(t);
                                                                                    });
                                                                                    nb_m.updated_at = ts;
                                                                                });
                                                                                notebook.with_untracked(|nb_m| p_del(nb_m));
                                                                            }>
                                                                                <Icon kind=IconKind::Trash2 size=12 />
                                                                            </button>
                                                                        </div>
                                                                    </div>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                    </section>
                                                })}

                                                {(!books.is_empty()).then(|| view! {
                                                    <section class="wb-lib-section">
                                                        <h2 class="wb-lib-section-title">"Notebooks"</h2>
                                                        <div class="wb-lib-grid">
                                                            {books.into_iter().map(|b| {
                                                                let bid = b.id.clone();
                                                                let bname = b.name.clone();
                                                                let mut bpages: Vec<_> = nb.pages.iter().filter(|p| p.notebook_id.as_deref() == Some(bid.as_str())).collect();
                                                                bpages.sort_by_key(|p| (p.order, &p.name));
                                                                let page_count = bpages.len();
                                                                let open_pid = bpages
                                                            .iter()
                                                            .max_by_key(|p| (p.updated_at, std::cmp::Reverse(p.order)))
                                                            .map(|p| p.id.clone());
                                                                let is_renaming = editing.get().as_ref().is_some_and(|(k, id)| *k == LibDragKind::Book && id == &bid);
                                                                let show_empty_prompt = empty_book_prompt.get().as_deref() == Some(bid.as_str());
                                                                let open_fn = open_pg.clone();
                                                                let bid_prompt = bid.clone();
                                                                let bid_inf = bid.clone();
                                                                let bid_nb = bid.clone();
                                                                let bid_ren = bid.clone();
                                                                let bname_ren = bname.clone();
                                                                let bid_commit = bid.clone();
                                                                let bid_exp = bid.clone();
                                                                let bname_exp = bname.clone();
                                                                let bid_json = bid.clone();
                                                                let bname_json = bname.clone();
                                                                let bid_del = bid.clone();
                                                                let bid_drag = bid.clone();
                                                                let p_commit = Arc::clone(&persist_body);
                                                                let p_inf = Arc::clone(&persist_body);
                                                                let p_nb = Arc::clone(&persist_body);
                                                                let p_del = Arc::clone(&persist_body);
                                                                let open_inf = open_pg.clone();
                                                                let open_nb = open_pg.clone();

                                                                view! {
                                                                    <div
                                                                        class="wb-lib-card book"
                                                                        draggable=if is_renaming { "false" } else { "true" }
                                                                        on:dragstart=move |ev: web_sys::DragEvent| {
                                                                            drag_item.set(Some((LibDragKind::Book, bid_drag.clone())));
                                                                            if let Some(dt) = ev.data_transfer() {
                                                                                let _ = dt.set_data("text/plain", &bid_drag);
                                                                                dt.set_effect_allowed("move");
                                                                            }
                                                                        }
                                                                        on:dragend=move |_| {
                                                                            drag_item.set(None);
                                                                            drop_target.set(None);
                                                                        }
                                                                    >
                                                                        <div class="wb-lib-card-main" on:click=move |_| {
                                                                            if is_renaming { return; }
                                                                            if let Some(pid) = open_pid.clone() {
                                                                                open_fn(pid);
                                                                            } else {
                                                                                empty_book_prompt.set(Some(bid_prompt.clone()));
                                                                            }
                                                                        }>
                                                                            <div class="wb-lib-card-head">
                                                                                <Icon kind=IconKind::BookOpen size=18 />
                                                                                {if is_renaming {
                                                                                    let commit = move || {
                                                                                        let val = draft.get_untracked().trim().to_string();
                                                                                        editing.set(None);
                                                                                        if !val.is_empty() {
                                                                                            let ts = now_ms();
                                                                                            notebook.update(|nb_m| {
                                                                                                if let Some(bm) = nb_m.notebooks.iter_mut().find(|x| x.id == bid_commit) {
                                                                                                    bm.name = val;
                                                                                                    bm.updated_at = ts;
                                                                                                    nb_m.updated_at = ts;
                                                                                                }
                                                                                            });
                                                                                            notebook.with_untracked(|nb_m| p_commit(nb_m));
                                                                                        }
                                                                                    };
                                                                                    let commit_blur = commit.clone();
                                                                                    view! {
                                                                                        <input
                                                                                            class="wb-tree-input"
                                                                                            autofocus=true
                                                                                            prop:value=move || draft.get()
                                                                                            on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                                                                                            on:input=move |ev| draft.set(event_target_value(&ev))
                                                                                            on:blur=move |_| commit_blur()
                                                                                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                                                                if ev.is_composing() || ev.key_code() == 229 { return; }
                                                                                                if ev.key() == "Escape" { editing.set(None); }
                                                                                                else if ev.key() == "Enter" { commit(); }
                                                                                            }
                                                                                        />
                                                                                    }.into_any()
                                                                                } else {
                                                                                    view! { <span class="wb-lib-card-name">{bname}</span> }.into_any()
                                                                                }}
                                                                            </div>
                                                                            <span class="wb-lib-card-meta">{format!("{page_count} page(s)")}</span>
                                                                        </div>

                                                                        {show_empty_prompt.then(|| view! {
                                                                            <div class="wb-lib-empty-prompt">
                                                                                <span>"Create first page:"</span>
                                                                                <div class="wb-lib-empty-prompt-btns">
                                                                                    <button type="button" class="wb-lib-btn" on:click=move |_| {
                                                                                        let ts = now_ms();
                                                                                        let mut new_pid = String::new();
                                                                                        notebook.update(|nb_m| {
                                                                                            let page = make_notebook_page(nb_m, &bid_inf, PageMode::Infinite, ts);
                                                                                            new_pid = page.id.clone();
                                                                                            nb_m.pages.push(page);
                                                                                            place_page_in_book(nb_m, &new_pid, &bid_inf, ts);
                                                                                            nb_m.updated_at = ts;
                                                                                        });
                                                                                        notebook.with_untracked(|nb_m| p_inf(nb_m));
                                                                                        open_inf(new_pid);
                                                                                    }>"Infinite Canvas"</button>
                                                                                    <button type="button" class="wb-lib-btn" on:click=move |_| {
                                                                                        let ts = now_ms();
                                                                                        let mut new_pid = String::new();
                                                                                        notebook.update(|nb_m| {
                                                                                            let page = make_notebook_page(nb_m, &bid_nb, PageMode::Notebook, ts);
                                                                                            new_pid = page.id.clone();
                                                                                            nb_m.pages.push(page);
                                                                                            place_page_in_book(nb_m, &new_pid, &bid_nb, ts);
                                                                                            nb_m.updated_at = ts;
                                                                                        });
                                                                                        notebook.with_untracked(|nb_m| p_nb(nb_m));
                                                                                        open_nb(new_pid);
                                                                                    }>"Notebook Sheet"</button>
                                                                                </div>
                                                                            </div>
                                                                        })}

                                                                        <div class="wb-lib-card-actions">
                                                                            <button type="button" class="wb-tree-mini-btn" title="Rename notebook" aria-label="Rename notebook" on:click=move |_| {
                                                                                editing.set(Some((LibDragKind::Book, bid_ren.clone())));
                                                                                draft.set(bname_ren.clone());
                                                                            }>
                                                                                <Icon kind=IconKind::Pencil size=12 />
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn" title="Save notebook backup (Drive / OneDrive / Files)" aria-label="Backup notebook" on:click=move |_| {
                                                                                let dark = is_dark_theme();
                                                                                let nb_clone = notebook.get_untracked();
                                                                                let id_c = bid_exp.clone();
                                                                                let nm_c = bname_exp.clone();
                                                                                show_status(format!("Preparing backup for {nm_c}…"));
                                                                                wasm_bindgen_futures::spawn_local(async move {
                                                                                    match export_notebook_to_zip_bytes(&nb_clone, &id_c, dark).await {
                                                                                        Ok(bytes) => {
                                                                                            let fname = format!("{}.pdfstudio.zip", safe_filename(&nm_c, "notebook"));
                                                                                            match save_backup_bytes(&bytes, "application/zip", &fname).await {
                                                                                                SaveBackupOutcome::SavedToPicker => show_status("Saved notebook backup.".to_string()),
                                                                                                SaveBackupOutcome::Shared => show_status("Shared notebook backup.".to_string()),
                                                                                                SaveBackupOutcome::Downloaded => show_status("Downloaded notebook backup (.pdfstudio.zip).".to_string()),
                                                                                                SaveBackupOutcome::Cancelled => status_msg.set(None),
                                                                                            }
                                                                                        }
                                                                                        Err(e) => show_status(format!("Backup error: {e}")),
                                                                                    }
                                                                                });
                                                                            }>
                                                                                <Icon kind=IconKind::Download size=12 />
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn" title="Export notebook (.json)" aria-label="Export notebook JSON" on:click=move |_| {
                                                                                notebook.with_untracked(|nb_m| {
                                                                                    if let Ok(json) = export_notebook_to_json(nb_m, &bid_json) {
                                                                                        trigger_download_bytes(json.as_bytes(), "application/json", &format!("{}.json", safe_filename(&bname_json, "notebook")));
                                                                                        show_status("Exported notebook JSON.".to_string());
                                                                                    }
                                                                                });
                                                                            }>
                                                                                <Icon kind=IconKind::FileJson size=12 />
                                                                            </button>
                                                                            <button type="button" class="wb-tree-mini-btn danger" title="Move notebook to Bin" aria-label="Delete notebook" on:click=move |_| {
                                                                                let ts = now_ms();
                                                                                let mut undo_info = None;
                                                                                notebook.update(|nb_m| {
                                                                                    let Some(book) = nb_m.notebooks.iter().find(|x| x.id == bid_del).cloned() else { return };
                                                                                    let prev = nb_m.active_page_id.clone();
                                                                                    let b_pages: Vec<_> = nb_m.pages.iter().filter(|p| p.notebook_id.as_deref() == Some(bid_del.as_str())).cloned().collect();
                                                                                    let records: Vec<_> = b_pages.into_iter().map(|p| build_deleted_record(nb_m, p, ts)).collect();
                                                                                    nb_m.pages.retain(|p| p.notebook_id.as_deref() != Some(bid_del.as_str()));
                                                                                    nb_m.notebooks.retain(|x| x.id != bid_del);
                                                                                    nb_m.deleted_pages.extend(records.clone());
                                                                                    page_tombstones.update_value(|t| {
                                                                                        t.insert(bid_del.clone(), ts);
                                                                                        nb_m.normalize_hierarchy(t);
                                                                                    });
                                                                                    nb_m.updated_at = ts;
                                                                                    undo_info = Some((format!("Moved \"{}\" to Bin.", book.name), LibUndoPayload::Notebook { book, records, prev_active_page_id: prev }));
                                                                                });
                                                                                if let Some((lbl, payload)) = undo_info {
                                                                                    push_undo(lbl, payload);
                                                                                    notebook.with_untracked(|nb_m| p_del(nb_m));
                                                                                }
                                                                            }>
                                                                                <Icon kind=IconKind::Trash2 size=12 />
                                                                            </button>
                                                                        </div>
                                                                    </div>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                    </section>
                                                })}

                                                {(!loose_pages.is_empty()).then(|| view! {
                                                    <section class="wb-lib-section">
                                                        <h2 class="wb-lib-section-title">"Loose Pages"</h2>
                                                        <div class="wb-lib-grid">
                                                            {loose_pages.into_iter().map(|p| {
                                                                let pid = p.id.clone();
                                                                let open_fn = open_pg.clone();
                                                                view! {
                                                                    <button type="button" class="wb-lib-card" on:click=move |_| open_fn(pid.clone())>
                                                                        <div class="wb-lib-card-head">
                                                                            <Icon kind=IconKind::FileText size=16 />
                                                                            <span class="wb-lib-card-name">{p.name}</span>
                                                                        </div>
                                                                        <span class="wb-lib-card-meta">"Standalone page"</span>
                                                                    </button>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                    </section>
                                                })}
                                            </div>
                                        }.into_any()
                                    }}
                                </div>
                            }.into_any()
                        }),
                        SidebarTab::Notes => notebook.with(|nb| {
                            let notes: Vec<_> = nb
                                .pages
                                .iter()
                                .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                                .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
                                .cloned()
                                .collect();
                            if notes.is_empty() {
                                return view! {
                                    <div class="wb-lib-empty">
                                        <Icon kind=IconKind::FileText size=28 />
                                        <h3>"No quick notes yet"</h3>
                                        <p>"Click Quick Note above to jot something down fast."</p>
                                    </div>
                                }.into_any();
                            }
                            view! {
                                <div class="wb-lib-sections">
                                <div class="wb-lib-grid">
                                    {notes.into_iter().map(|p| {
                                        let pid = p.id.clone();
                                        let pid_del = p.id.clone();
                                        let open_fn = open_pg.clone();
                                        let p_del = Arc::clone(&persist_body);
                                        view! {
                                            <div class="wb-lib-card">
                                                <div class="wb-lib-card-main" on:click=move |_| open_fn(pid.clone())>
                                                    <div class="wb-lib-card-head">
                                                        <Icon kind=IconKind::FileText size=16 />
                                                        <span class="wb-lib-card-name">{p.name}</span>
                                                    </div>
                                                </div>
                                                <div class="wb-lib-card-actions">
                                                    <button type="button" class="wb-tree-mini-btn danger" title="Move to Bin" aria-label="Delete quick note" on:click=move |_| {
                                                        let ts = now_ms();
                                                        let mut undo_info = None;
                                                        notebook.update(|nb_m| {
                                                            let Some(idx) = nb_m.pages.iter().position(|x| x.id == pid_del) else { return };
                                                            let prev = nb_m.active_page_id.clone();
                                                            let removed = nb_m.pages.remove(idx);
                                                            let label = format!("Moved \"{}\" to Bin.", removed.name);
                                                            let rec = build_deleted_record(nb_m, removed, ts);
                                                            nb_m.deleted_pages.push(rec.clone());
                                                            nb_m.updated_at = ts;
                                                            undo_info = Some((label, LibUndoPayload::Page { record: rec, prev_active_page_id: prev }));
                                                        });
                                                        if let Some((lbl, payload)) = undo_info {
                                                            push_undo(lbl, payload);
                                                            notebook.with_untracked(|nb_m| p_del(nb_m));
                                                        }
                                                    }>
                                                        <Icon kind=IconKind::Trash2 size=12 />
                                                    </button>
                                                </div>
                                            </div>
                                        }
                                    }).collect_view()}
                                    </div>
                                </div>
                            }.into_any()
                        }),
                        SidebarTab::Bin => notebook.with(|nb| {
                            let items: Vec<_> = nb
                                .deleted_pages
                                .iter()
                                .filter(|d| q.is_empty() || d.page.name.to_lowercase().contains(&q))
                                .cloned()
                                .collect();
                            if items.is_empty() {
                                return view! {
                                    <div class="wb-lib-empty">
                                        <Icon kind=IconKind::Trash2 size=28 />
                                        <h3>"Recycle Bin is empty"</h3>
                                        <p>"Deleted pages and notebooks appear here so you can restore them."</p>
                                    </div>
                                }.into_any();
                            }
                            let p_empty = Arc::clone(&persist_body);
                            view! {
                                <div class="wb-lib-sections">
                                    <div class="wb-lib-bin-bar">
                                        <span>{format!("{} deleted page(s)", items.len())}</span>
                                        <button type="button" class="wb-lib-btn danger" on:click=move |_| {
                                            let ts = now_ms();
                                            notebook.update(|nb_m| {
                                                let ids: Vec<_> = nb_m.deleted_pages.drain(..).map(|d| d.page.id).collect();
                                                page_tombstones.update_value(|t| {
                                                    for id in ids { t.insert(id, ts); }
                                                });
                                                nb_m.updated_at = ts;
                                            });
                                            notebook.with_untracked(|nb_m| p_empty(nb_m));
                                        }>"Empty Bin"</button>
                                    </div>
                                    <div class="wb-lib-grid">
                                        {items.into_iter().map(|d| {
                                            let pid_r = d.page.id.clone();
                                            let pid_d = d.page.id.clone();
                                            let origin = d.original_notebook_name.clone().unwrap_or_else(|| "Quick Notes".to_string());
                                            let p_res = Arc::clone(&persist_body);
                                            let p_perm = Arc::clone(&persist_body);
                                            view! {
                                                <div class="wb-lib-card">
                                                    <div class="wb-lib-card-main">
                                                        <div class="wb-lib-card-head">
                                                            <Icon kind=IconKind::FileText size=16 />
                                                            <span class="wb-lib-card-name">{d.page.name}</span>
                                                        </div>
                                                        <span class="wb-lib-card-meta">{format!("From {origin}")}</span>
                                                    </div>
                                                    <div class="wb-lib-card-actions">
                                                        <button type="button" class="wb-lib-btn" on:click=move |_| {
                                                            let ts = now_ms();
                                                            notebook.update(|nb_m| {
                                                                if let Some(pos) = nb_m.deleted_pages.iter().position(|x| x.page.id == pid_r) {
                                                                    let rec = nb_m.deleted_pages.remove(pos);
                                                                    page_tombstones.with_value(|t| restore_record(nb_m, rec, ts, t));
                                                                    nb_m.updated_at = ts;
                                                                }
                                                            });
                                                            notebook.with_untracked(|nb_m| p_res(nb_m));
                                                        }>"Restore"</button>
                                                        <button type="button" class="wb-tree-mini-btn danger" title="Delete permanently" aria-label="Delete permanently" on:click=move |_| {
                                                            let ts = now_ms();
                                                            notebook.update(|nb_m| {
                                                                nb_m.deleted_pages.retain(|x| x.page.id != pid_d);
                                                                page_tombstones.update_value(|t| { t.insert(pid_d.clone(), ts); });
                                                                nb_m.updated_at = ts;
                                                            });
                                                            notebook.with_untracked(|nb_m| p_perm(nb_m));
                                                        }>
                                                            <Icon kind=IconKind::Trash2 size=12 />
                                                        </button>
                                                    </div>
                                                </div>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>
                            }.into_any()
                        }),
                    }
                }}
            </div>
        </div>
    }
}

/// Compact Pages switcher popover/drawer inside the Editor (scoped strictly to the active notebook or Quick Notes).
#[component]
pub fn EditorPagesPopover(
    notebook: RwSignal<NotebookWorkspace>,
    selected_ids: RwSignal<HashSet<String>>,
    pages_open: RwSignal<bool>,
    view_mode: RwSignal<WhiteboardViewMode>,
    persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>,
) -> impl IntoView {
    let editing_id = RwSignal::new(Option::<String>::None);
    let draft_name = RwSignal::new(String::new());
    let persist_add_inf = Arc::clone(&persist_notebook);
    let persist_add_nb = Arc::clone(&persist_notebook);
    let persist_list = Arc::clone(&persist_notebook);

    let add_page = move |mode: PageMode, persist: &Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>| {
        let ts = now_ms();
        notebook.update(|nb| {
            let active_book = nb.active_page().and_then(|p| p.notebook_id.clone());
            if let Some(book_id) = active_book {
                let page = make_notebook_page(nb, &book_id, mode, ts);
                let pid = page.id.clone();
                nb.pages.push(page);
                place_page_in_book(nb, &pid, &book_id, ts);
                nb.active_page_id = Some(pid);
            } else {
                let id = next_uid("qpage");
                let num = nb
                    .pages
                    .iter()
                    .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                    .count()
                    + 1;
                nb.pages.push(WhiteboardPage::new_quick_note(
                    id.clone(),
                    format!("Quick Note {num}"),
                    ts,
                ));
                nb.active_page_id = Some(id);
            }
            nb.updated_at = ts;
        });
        selected_ids.set(HashSet::new());
        notebook.with_untracked(|nb| persist(nb));
    };

    view! {
        <aside class="wb-pages-popover" aria-label="Notebook pages" on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()>
            <div class="wb-pages-popover-head">
                <span class="wb-pages-popover-title">
                    {move || notebook.with(|nb| {
                        if let Some(bid) = nb.active_page().and_then(|p| p.notebook_id.as_deref()) {
                            nb.notebooks.iter().find(|b| b.id == bid).map(|b| b.name.clone()).unwrap_or_else(|| "Pages".to_string())
                        } else {
                            "Quick Notes".to_string()
                        }
                    })}
                </span>
                <button
                    type="button"
                    class="wb-tree-mini-btn"
                    aria-label="Close pages drawer"
                    on:click=move |_| pages_open.set(false)
                >
                    <Icon kind=IconKind::X size=13 />
                </button>
            </div>

            <div class="wb-pages-popover-add">
                <button
                    type="button"
                    class="wb-lib-btn"
                    on:click=move |_| add_page(PageMode::Infinite, &persist_add_inf)
                >
                    <Icon kind=IconKind::Plus size=12 />
                    <span>"Infinite Page"</span>
                </button>
                <button
                    type="button"
                    class="wb-lib-btn"
                    on:click=move |_| add_page(PageMode::Notebook, &persist_add_nb)
                >
                    <Icon kind=IconKind::FileText size=12 />
                    <span>"Notebook Page"</span>
                </button>
            </div>

            <div class="wb-pages-popover-list">
                {move || {
                    let p_item = Arc::clone(&persist_list);
                    notebook.with(|nb| {
                        let active_pid = nb.active_page().map(|p| p.id.clone());
                        let active_book = nb.active_page().and_then(|p| p.notebook_id.clone());
                        let mut pages: Vec<WhiteboardPage> = if let Some(ref bid) = active_book {
                            nb.pages.iter().filter(|p| p.notebook_id.as_ref() == Some(bid)).cloned().collect()
                        } else {
                            nb.pages.iter().filter(|p| p.is_quick_note && p.notebook_id.is_none()).cloned().collect()
                        };
                        pages.sort_by(|a, b| (a.order, &a.name, &a.id).cmp(&(b.order, &b.name, &b.id)));

                        pages.into_iter().map(|p| {
                            let is_active = active_pid.as_deref() == Some(p.id.as_str());
                            let is_ren = editing_id.get().as_deref() == Some(p.id.as_str());
                            let pid_sel = p.id.clone();
                            let pid_ren = p.id.clone();
                            let pname_ren = p.name.clone();
                            let pid_commit = p.id.clone();
                            let pid_del = p.id.clone();
                            let p_commit = Arc::clone(&p_item);
                            let p_del = Arc::clone(&p_item);
                            let p_sel = Arc::clone(&p_item);
                            view! {
                                <div class=if is_active { "wb-pages-row active" } else { "wb-pages-row" }>
                                    {if is_ren {
                                        let commit = move || {
                                            let val = draft_name.get_untracked().trim().to_string();
                                            editing_id.set(None);
                                            if !val.is_empty() {
                                                let ts = now_ms();
                                                notebook.update(|nb_m| {
                                                    if let Some(pm) = nb_m.pages.iter_mut().find(|x| x.id == pid_commit) {
                                                        pm.name = val;
                                                        pm.updated_at = ts;
                                                        nb_m.updated_at = ts;
                                                    }
                                                });
                                                notebook.with_untracked(|nb_m| p_commit(nb_m));
                                            }
                                        };
                                        let commit_blur = commit.clone();
                                        view! {
                                            <input
                                                class="wb-tree-input"
                                                autofocus=true
                                                prop:value=move || draft_name.get()
                                                on:input=move |ev| draft_name.set(event_target_value(&ev))
                                                on:blur=move |_| commit_blur()
                                                on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                    if ev.is_composing() || ev.key_code() == 229 { return; }
                                                    if ev.key() == "Escape" { editing_id.set(None); }
                                                    else if ev.key() == "Enter" { commit(); }
                                                }
                                            />
                                        }.into_any()
                                    } else {
                                        view! {
                                            <button
                                                type="button"
                                                class="wb-pages-row-btn"
                                                on:click=move |_| {
                                                    notebook.update(|nb_m| {
                                                        nb_m.active_page_id = Some(pid_sel.clone());
                                                        nb_m.updated_at = now_ms();
                                                    });
                                                    selected_ids.set(HashSet::new());
                                                    notebook.with_untracked(|nb_m| p_sel(nb_m));
                                                }
                                            >
                                                <Icon kind=IconKind::FileText size=13 />
                                                <span>{p.name}</span>
                                            </button>
                                        }.into_any()
                                    }}
                                    <button
                                        type="button"
                                        class="wb-tree-mini-btn"
                                        title="Rename page"
                                        aria-label="Rename page"
                                        on:click=move |_| {
                                            editing_id.set(Some(pid_ren.clone()));
                                            draft_name.set(pname_ren.clone());
                                        }
                                    >
                                        <Icon kind=IconKind::Pencil size=11 />
                                    </button>
                                    <button
                                        type="button"
                                        class="wb-tree-mini-btn danger"
                                        title="Move page to Bin"
                                        aria-label="Delete page"
                                        on:click=move |_| {
                                            let ts = now_ms();
                                            let mut go_library = false;
                                            notebook.update(|nb_m| {
                                                let Some(idx) = nb_m.pages.iter().position(|x| x.id == pid_del) else { return };
                                                let removed = nb_m.pages.remove(idx);
                                                let bid = removed.notebook_id.clone();
                                                let rec = build_deleted_record(nb_m, removed, ts);
                                                nb_m.deleted_pages.push(rec);
                                                if nb_m.active_page_id.as_deref() == Some(pid_del.as_str()) {
                                                    let next_same = nb_m.pages.iter().find(|x| x.notebook_id == bid).map(|x| x.id.clone());
                                                    if let Some(nid) = next_same {
                                                        nb_m.active_page_id = Some(nid);
                                                    } else {
                                                        nb_m.active_page_id = nb_m.pages.first().map(|x| x.id.clone());
                                                        go_library = true;
                                                    }
                                                }
                                                nb_m.updated_at = ts;
                                            });
                                            selected_ids.set(HashSet::new());
                                            notebook.with_untracked(|nb_m| p_del(nb_m));
                                            if go_library {
                                                pages_open.set(false);
                                                view_mode.set(WhiteboardViewMode::Library);
                                            }
                                        }
                                    >
                                        <Icon kind=IconKind::Trash2 size=11 />
                                    </button>
                                </div>
                            }
                        }).collect_view()
                    })
                }}
            </div>
        </aside>
    }
}
