//! Whiteboard explorer: folders -> notebooks -> pages, Recycle Bin, Quick Notes,
//! 10-second delete Undo banner, and unified ZIP / JSON / Excalidraw import & export.
use super::export::{
    export_folder_to_zip_bytes, export_notebook_to_json, export_notebook_to_zip_bytes,
    export_workspace_to_zip_bytes, import_whiteboard_json, import_workspace_from_zip_bytes,
    merge_imported_workspace, trigger_download_bytes,
};
use crate::components::auth_modal::AuthMode;
use crate::icons::{Icon, IconKind};
use crate::storage::{next_uid, now_ms};
use crate::supabase::use_auth;
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{
    export_page_to_excalidraw_json, DeletedPageRecord, FolderMovePosition, NotebookFolder,
    NotebookWorkspace, PageMode, WhiteboardNotebook, WhiteboardPage,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Notes,
    Bin,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    Book,
    Page,
}

struct Row {
    kind: Kind,
    id: String,
    name: String,
    depth: usize,
    collapsed: bool,
    count: usize,
}

#[derive(Clone)]
enum UndoPayload {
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
struct UndoBannerState {
    token: u64,
    label: String,
    payload: UndoPayload,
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

fn collect_folder_rows(
    nb: &NotebookWorkspace,
    parent_id: Option<&str>,
    depth: usize,
    query: &str,
    ancestor_matched: bool,
    visited: &mut HashSet<String>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    for f in nb.ordered_child_folders(parent_id) {
        if !visited.insert(f.id.clone()) {
            continue;
        }
        let matches_folder =
            query.is_empty() || ancestor_matched || f.name.to_lowercase().contains(query);
        let sub_folder_rows =
            collect_folder_rows(nb, Some(&f.id), depth + 1, query, matches_folder, visited);

        let mut books: Vec<_> = nb
            .notebooks
            .iter()
            .filter(|b| b.folder_id.as_deref() == Some(f.id.as_str()))
            .collect();
        books.sort_by_key(|&b| (b.order, &b.name, &b.id));

        let mut children = Vec::new();
        let direct_books = books.len();
        let direct_subfolders = nb.ordered_child_folders(Some(&f.id)).len();
        for book in books {
            let matches_book = matches_folder || book.name.to_lowercase().contains(query);
            let mut pages: Vec<_> = nb
                .pages
                .iter()
                .filter(|p| p.notebook_id.as_ref() == Some(&book.id))
                .filter(|p| matches_book || p.name.to_lowercase().contains(query))
                .collect();
            if !matches_book && pages.is_empty() {
                continue;
            }
            let b_depth = depth + 1;
            let collapsed = book.collapsed && query.is_empty();
            children.push(Row {
                kind: Kind::Book,
                id: book.id.clone(),
                name: book.name.clone(),
                depth: b_depth,
                collapsed,
                count: pages.len(),
            });
            if !collapsed {
                pages.sort_by_key(|&p| (p.order, &p.name));
                children.extend(pages.into_iter().map(|p| Row {
                    kind: Kind::Page,
                    id: p.id.clone(),
                    name: p.name.clone(),
                    depth: b_depth + 1,
                    collapsed: false,
                    count: p.elements.len(),
                }));
            }
        }

        if !matches_folder && sub_folder_rows.is_empty() && children.is_empty() {
            continue;
        }
        let collapsed = f.collapsed && query.is_empty();
        rows.push(Row {
            kind: Kind::Folder,
            id: f.id.clone(),
            name: f.name.clone(),
            depth,
            collapsed,
            count: direct_subfolders + direct_books,
        });
        if !collapsed {
            rows.extend(sub_folder_rows);
            rows.extend(children);
        }
    }
    rows
}

fn visible_rows(nb: &NotebookWorkspace, query: &str) -> Vec<Row> {
    let mut visited = HashSet::new();
    let mut rows = collect_folder_rows(nb, None, 0, query, false, &mut visited);

    // Root-level notebooks (no folder)
    let mut root_books: Vec<_> = nb
        .notebooks
        .iter()
        .filter(|b| b.folder_id.is_none())
        .collect();
    root_books.sort_by_key(|&b| (b.order, &b.name, &b.id));
    for book in root_books {
        let matches_book = query.is_empty() || book.name.to_lowercase().contains(query);
        let mut pages: Vec<_> = nb
            .pages
            .iter()
            .filter(|p| p.notebook_id.as_ref() == Some(&book.id))
            .filter(|p| matches_book || p.name.to_lowercase().contains(query))
            .collect();
        if !matches_book && pages.is_empty() {
            continue;
        }
        let collapsed = book.collapsed && query.is_empty();
        rows.push(Row {
            kind: Kind::Book,
            id: book.id.clone(),
            name: book.name.clone(),
            depth: 0,
            collapsed,
            count: pages.len(),
        });
        if !collapsed {
            pages.sort_by_key(|&p| (p.order, &p.name));
            rows.extend(pages.into_iter().map(|p| Row {
                kind: Kind::Page,
                id: p.id.clone(),
                name: p.name.clone(),
                depth: 1,
                collapsed: false,
                count: p.elements.len(),
            }));
        }
    }
    rows
}

enum Action {
    Add(Kind, Option<String>),
    AddPageWithMode(String, PageMode),
    Open(Kind, String),
    Rename(Kind, String, String),
    DropMove {
        src_kind: Kind,
        src_id: String,
        dst_kind: Kind,
        dst_id: String,
        position: &'static str,
    },
    MoveFolderToRoot(String),
    MoveBookToRoot(String),
    MoveFolderStep(String, isize),
    Delete(Kind, String),
    RestoreDeleted(String),
    PermanentDelete(String),
    EmptyBin,
    AddQuickNotePage,
    MoveQuickNoteToBook {
        page_id: String,
        notebook_id: String,
    },
    MoveQuickNoteToNewBook {
        page_id: String,
    },
}

fn expand_folder(nb: &mut NotebookWorkspace, parent: Option<&String>, ts: u64) {
    if let Some(f) = nb
        .folders
        .iter_mut()
        .find(|f| Some(&f.id) == parent && f.collapsed)
    {
        f.collapsed = false;
        f.updated_at = ts;
    }
}

fn place_page(nb: &mut NotebookWorkspace, pid: String, target: String, ts: u64) {
    let Some(book) = nb.notebooks.iter_mut().find(|b| b.id == target) else {
        return;
    };
    let folder = book.folder_id.clone();
    if book.collapsed {
        book.collapsed = false;
        book.updated_at = ts;
    }
    expand_folder(nb, folder.as_ref(), ts);
    let order = nb
        .pages
        .iter()
        .filter(|p| p.notebook_id.as_ref() == Some(&target))
        .map(|p| p.order)
        .max()
        .unwrap_or(-1)
        .saturating_add(1);
    if let Some(p) = nb.pages.iter_mut().find(|p| p.id == pid) {
        p.folder_id = folder;
        p.notebook_id = Some(target);
        p.is_quick_note = false;
        p.is_draft = false;
        p.order = order;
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

fn restore_record_into_workspace(
    nb: &mut NotebookWorkspace,
    rec: DeletedPageRecord,
    ts: u64,
    tombstones: &HashMap<String, u64>,
) {
    let mut page = rec.page;
    page.is_draft = false;
    page.updated_at = ts;
    if let Some(fid) = rec.original_folder_id.as_ref() {
        if !nb.folders.iter().any(|f| &f.id == fid) {
            if let Some(fname) = rec.original_folder_name.as_ref() {
                let order = nb
                    .folders
                    .iter()
                    .map(|f| f.order)
                    .max()
                    .unwrap_or(-1)
                    .saturating_add(1);
                nb.folders
                    .push(NotebookFolder::new(fid.clone(), fname.clone(), None, order, ts));
            }
        }
    }
    if let Some(bid) = rec.original_notebook_id.as_ref() {
        if !nb.notebooks.iter().any(|b| &b.id == bid) {
            let folder_id = rec
                .original_folder_id
                .as_ref()
                .filter(|fid| nb.folders.iter().any(|f| &f.id == *fid))
                .cloned();
            let order = nb
                .notebooks
                .iter()
                .map(|b| b.order)
                .max()
                .unwrap_or(-1)
                .saturating_add(1);
            nb.notebooks.push(WhiteboardNotebook {
                id: bid.clone(),
                name: rec
                    .original_notebook_name
                    .unwrap_or_else(|| "Notes".to_string()),
                folder_id,
                order,
                collapsed: false,
                updated_at: ts,
            });
        }
        page.notebook_id = Some(bid.clone());
    }
    let restored_id = page.id.clone();
    nb.deleted_pages.retain(|d| d.page.id != restored_id);
    if !nb.pages.iter().any(|p| p.id == restored_id) {
        nb.pages.push(page);
    }
    nb.active_page_id = Some(restored_id);
    nb.normalize_hierarchy(tombstones);
}

#[component]
pub fn NotebookSidebar(
    notebook: RwSignal<NotebookWorkspace>,
    selected_ids: RwSignal<HashSet<String>>,
    sidebar_open: RwSignal<bool>,
    active_tab: RwSignal<SidebarTab>,
    page_tombstones: StoredValue<HashMap<String, u64>>,
    persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>,
    cloud_status: RwSignal<&'static str>,
    on_sync_now: Arc<dyn Fn() + Send + Sync>,
    on_open_auth: Callback<AuthMode>,
) -> impl IntoView {
    let auth = use_auth();
    let search = RwSignal::new(String::new());
    let editing = RwSignal::new(None::<String>);
    let draft = RwSignal::new(String::new());
    let moving_note = RwSignal::new(None::<String>);
    let page_mode_picker = RwSignal::new(None::<String>);
    let drag_item = RwSignal::new(None::<(Kind, String)>);
    let drop_target = RwSignal::new(None::<(Kind, String, &'static str)>);
    let io_menu_open = RwSignal::new(false);
    let status_note = RwSignal::new(None::<String>);
    let import_input_ref = NodeRef::<leptos::html::Input>::new();

    // 10-second Undo delete banner state
    let undo_banner = RwSignal::new(None::<UndoBannerState>);
    let undo_seq = StoredValue::new(0u64);

    let show_undo_banner = move |label: String, payload: UndoPayload| {
        let mut token = 0u64;
        undo_seq.update_value(|seq| {
            *seq = seq.saturating_add(1);
            token = *seq;
        });
        undo_banner.set(Some(UndoBannerState {
            token,
            label,
            payload,
        }));
        if let Some(win) = web_sys::window() {
            let cb = Closure::once_into_js(move || {
                let _ = undo_banner.try_update(|slot| {
                    if slot.as_ref().is_some_and(|s| s.token == token) {
                        *slot = None;
                    }
                });
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                10_000,
            );
        }
    };

    let show_status = move |msg: String| {
        status_note.set(Some(msg.clone()));
        if let Some(win) = web_sys::window() {
            let expected = msg;
            let cb = Closure::once_into_js(move || {
                let _ = status_note.try_update(|slot| {
                    if slot.as_deref() == Some(expected.as_str()) {
                        *slot = None;
                    }
                });
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                3_200,
            );
        }
    };

    let start_rename = move |id: String, name: String| {
        draft.set(name);
        editing.set(Some(id));
    };

    let persist_for_undo = Arc::clone(&persist_notebook);
    let on_undo_delete = move |_| {
        let Some(state) = undo_banner.get_untracked() else {
            return;
        };
        undo_banner.set(None);
        let ts = now_ms();
        notebook.update(|nb| {
            match state.payload {
                UndoPayload::Page {
                    record,
                    prev_active_page_id,
                } => {
                    let restored_id = record.page.id.clone();
                    page_tombstones.with_value(|t| {
                        restore_record_into_workspace(nb, record, ts, t);
                    });
                    if let Some(prev) = prev_active_page_id {
                        if nb.pages.iter().any(|p| p.id == prev) {
                            nb.active_page_id = Some(prev);
                        } else {
                            nb.active_page_id = Some(restored_id);
                        }
                    }
                }
                UndoPayload::Notebook {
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
                            restore_record_into_workspace(nb, rec, ts, t);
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
        selected_ids.set(HashSet::new());
        notebook.with_untracked(|nb| persist_for_undo(nb));
    };

    let persist_for_dispatch = Arc::clone(&persist_notebook);
    let dispatch = Callback::new(move |action: Action| {
        let ts = now_ms();
        let mut pending_undo: Option<(String, UndoPayload)> = None;
        notebook.update(|nb| {
            let previous = nb.active_page_id.clone();
            match action {
                Action::Add(kind, parent) => {
                    search.set(String::new());
                    active_tab.set(SidebarTab::Explorer);
                    if kind == Kind::Folder {
                        let id = next_uid("fld");
                        let name = format!("Folder {}", nb.folders.len() + 1);
                        let order = nb
                            .folders
                            .iter()
                            .map(|f| f.order)
                            .max()
                            .unwrap_or(-1)
                            .saturating_add(1);
                        nb.folders
                            .push(NotebookFolder::new(id.clone(), name.clone(), None, order, ts));
                        start_rename(id, name);
                    } else {
                        let target = if kind == Kind::Book {
                            let id = next_uid("book");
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
                                id: id.clone(),
                                name: name.clone(),
                                folder_id: parent,
                                order,
                                collapsed: false,
                                updated_at: ts,
                            });
                            start_rename(id.clone(), name);
                            id
                        } else if let Some(id) = parent {
                            id
                        } else {
                            return;
                        };
                        let id = next_uid("page");
                        let num = nb
                            .pages
                            .iter()
                            .filter(|p| p.notebook_id.as_ref() == Some(&target))
                            .count()
                            + 1;
                        nb.pages
                            .push(WhiteboardPage::new(id.clone(), format!("Page {num}"), ts));
                        nb.active_page_id = Some(id.clone());
                        place_page(nb, id, target, ts);
                    }
                }
                Action::AddPageWithMode(target, mode) => {
                    search.set(String::new());
                    active_tab.set(SidebarTab::Explorer);
                    page_mode_picker.set(None);
                    let id = next_uid("page");
                    let num = nb
                        .pages
                        .iter()
                        .filter(|p| p.notebook_id.as_ref() == Some(&target))
                        .count()
                        + 1;
                    let mut page = WhiteboardPage::new_with_mode(
                        id.clone(),
                        format!("Page {num}"),
                        mode,
                        ts,
                    );
                    if mode == PageMode::Notebook {
                        // Frame sheet cleanly at 100% zoom on desktop/tablet, or fit-width on narrow mobile
                        let vw = web_sys::window()
                            .and_then(|w| w.inner_width().ok())
                            .and_then(|v| v.as_f64())
                            .unwrap_or(1280.0);
                        let stage_w = if vw > 900.0 { (vw - 260.0).max(640.0) } else { vw };
                        let sheet_w = pdf_studio_core::whiteboard::NOTEBOOK_SHEET_WIDTH;
                        let z = if stage_w >= 900.0 {
                            1.0
                        } else {
                            ((stage_w - 24.0) / sheet_w).clamp(0.35, 1.0)
                        };
                        page.camera.zoom = z;
                        page.camera.x = ((stage_w - sheet_w * z) * 0.5).max(12.0);
                        page.camera.y = 28.0;
                    }
                    nb.pages.push(page);
                    nb.active_page_id = Some(id.clone());
                    place_page(nb, id, target, ts);
                }
                Action::Open(Kind::Page, id) => nb.active_page_id = Some(id),
                Action::Open(Kind::Folder, id) => {
                    if let Some(f) = nb.folders.iter_mut().find(|f| f.id == id) {
                        f.collapsed = !f.collapsed;
                        f.updated_at = ts;
                    }
                }
                Action::Open(Kind::Book, id) => {
                    if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == id) {
                        b.collapsed = !b.collapsed;
                        b.updated_at = ts;
                    }
                }
                Action::Rename(kind, id, name) => {
                    let fields = match kind {
                        Kind::Folder => nb
                            .folders
                            .iter_mut()
                            .find(|f| f.id == id)
                            .map(|f| (&mut f.name, &mut f.updated_at)),
                        Kind::Book => nb
                            .notebooks
                            .iter_mut()
                            .find(|b| b.id == id)
                            .map(|b| (&mut b.name, &mut b.updated_at)),
                        Kind::Page => nb
                            .pages
                            .iter_mut()
                            .find(|p| p.id == id)
                            .map(|p| (&mut p.name, &mut p.updated_at)),
                    };
                    if let Some((label, modified)) = fields {
                        *label = name;
                        *modified = ts;
                    }
                }
                Action::DropMove {
                    src_kind,
                    src_id,
                    dst_kind,
                    dst_id,
                    position,
                } => {
                    if src_id == dst_id {
                        return;
                    }
                    match (src_kind, dst_kind) {
                        (Kind::Folder, Kind::Folder) => {
                            let pos = match position {
                                "before" => FolderMovePosition::Before,
                                "after" => FolderMovePosition::After,
                                _ => FolderMovePosition::Inside,
                            };
                            if !nb.move_folder(&src_id, Some(&dst_id), pos, ts) {
                                return;
                            }
                        }
                        (Kind::Page, Kind::Book) => {
                            place_page(nb, src_id, dst_id, ts);
                        }
                        (Kind::Page, Kind::Page) => {
                            let Some((target_book, target_folder)) = nb
                                .pages
                                .iter()
                                .find(|p| p.id == dst_id)
                                .map(|p| (p.notebook_id.clone(), p.folder_id.clone()))
                            else {
                                return;
                            };
                            if let Some(ref bid) = target_book {
                                if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == *bid) {
                                    b.collapsed = false;
                                }
                            }
                            expand_folder(nb, target_folder.as_ref(), ts);
                            if let Some(p) = nb.pages.iter_mut().find(|p| p.id == src_id) {
                                p.notebook_id = target_book.clone();
                                p.folder_id = target_folder;
                                p.is_draft = false;
                                p.updated_at = ts;
                            }
                            let order_map: HashMap<String, (i64, String)> = nb
                                .pages
                                .iter()
                                .map(|p| (p.id.clone(), (p.order, p.name.clone())))
                                .collect();
                            let mut siblings: Vec<String> = nb
                                .pages
                                .iter()
                                .filter(|p| p.notebook_id == target_book && p.id != src_id)
                                .map(|p| p.id.clone())
                                .collect();
                            siblings.sort_by(|a, b| order_map.get(a).cmp(&order_map.get(b)));
                            let insert_at = siblings
                                .iter()
                                .position(|id| id == &dst_id)
                                .map(|idx| if position == "after" { idx + 1 } else { idx })
                                .unwrap_or(siblings.len());
                            siblings.insert(insert_at, src_id);
                            for (i, sid) in siblings.into_iter().enumerate() {
                                if let Some(p) = nb.pages.iter_mut().find(|p| p.id == sid) {
                                    p.order = i as i64;
                                    p.updated_at = ts;
                                }
                            }
                        }
                        (Kind::Book, Kind::Folder) => {
                            let target_folder = Some(dst_id);
                            expand_folder(nb, target_folder.as_ref(), ts);
                            let next_order = nb
                                .notebooks
                                .iter()
                                .filter(|b| b.folder_id == target_folder && b.id != src_id)
                                .map(|b| b.order)
                                .max()
                                .unwrap_or(-1)
                                .saturating_add(1);
                            if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == src_id) {
                                b.folder_id = target_folder.clone();
                                b.order = next_order;
                                b.updated_at = ts;
                            }
                            for p in nb
                                .pages
                                .iter_mut()
                                .filter(|p| p.notebook_id.as_ref() == Some(&src_id))
                            {
                                p.folder_id.clone_from(&target_folder);
                            }
                        }
                        (Kind::Book, Kind::Book) => {
                            let Some(target_folder) = nb
                                .notebooks
                                .iter()
                                .find(|b| b.id == dst_id)
                                .map(|b| b.folder_id.clone())
                            else {
                                return;
                            };
                            expand_folder(nb, target_folder.as_ref(), ts);
                            if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == src_id) {
                                b.folder_id = target_folder.clone();
                                b.updated_at = ts;
                            }
                            for p in nb
                                .pages
                                .iter_mut()
                                .filter(|p| p.notebook_id.as_ref() == Some(&src_id))
                            {
                                p.folder_id.clone_from(&target_folder);
                            }
                            let order_map: HashMap<String, (i64, String)> = nb
                                .notebooks
                                .iter()
                                .map(|b| (b.id.clone(), (b.order, b.name.clone())))
                                .collect();
                            let mut siblings: Vec<String> = nb
                                .notebooks
                                .iter()
                                .filter(|b| b.folder_id == target_folder && b.id != src_id)
                                .map(|b| b.id.clone())
                                .collect();
                            siblings.sort_by(|a, b| order_map.get(a).cmp(&order_map.get(b)));
                            let insert_at = siblings
                                .iter()
                                .position(|id| id == &dst_id)
                                .map(|idx| if position == "after" { idx + 1 } else { idx })
                                .unwrap_or(siblings.len());
                            siblings.insert(insert_at, src_id);
                            for (i, bid) in siblings.into_iter().enumerate() {
                                if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == bid) {
                                    b.order = i as i64;
                                    b.updated_at = ts;
                                }
                            }
                        }
                        _ => return,
                    }
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::MoveFolderToRoot(id) => {
                    if !nb.move_folder(&id, None, FolderMovePosition::Inside, ts) {
                        return;
                    }
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::MoveBookToRoot(id) => {
                    let already_root = nb
                        .notebooks
                        .iter()
                        .find(|b| b.id == id)
                        .is_some_and(|b| b.folder_id.is_none());
                    if already_root {
                        return;
                    }
                    let next_order = nb
                        .notebooks
                        .iter()
                        .filter(|b| b.folder_id.is_none() && b.id != id)
                        .map(|b| b.order)
                        .max()
                        .unwrap_or(-1)
                        .saturating_add(1);
                    if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == id) {
                        b.folder_id = None;
                        b.order = next_order;
                        b.updated_at = ts;
                    }
                    for p in nb
                        .pages
                        .iter_mut()
                        .filter(|p| p.notebook_id.as_ref() == Some(&id))
                    {
                        p.folder_id = None;
                    }
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::MoveFolderStep(id, delta) => {
                    if !nb.move_folder_step(&id, delta, ts) {
                        return;
                    }
                }
                Action::Delete(Kind::Folder, id) => {
                    nb.folders.retain(|f| f.id != id);
                    for f in nb
                        .folders
                        .iter_mut()
                        .filter(|f| f.parent_id.as_ref() == Some(&id))
                    {
                        f.parent_id = None;
                        f.updated_at = ts;
                    }
                    for b in nb
                        .notebooks
                        .iter_mut()
                        .filter(|b| b.folder_id.as_ref() == Some(&id))
                    {
                        b.folder_id = None;
                        b.updated_at = ts;
                    }
                    page_tombstones.update_value(|t| {
                        t.insert(id, ts);
                        nb.normalize_hierarchy(t);
                    });
                }
                Action::Delete(Kind::Book, id) => {
                    let Some(book) = nb.notebooks.iter().find(|b| b.id == id).cloned() else {
                        return;
                    };
                    let book_pages: Vec<WhiteboardPage> = nb
                        .pages
                        .iter()
                        .filter(|p| p.notebook_id.as_ref() == Some(&id))
                        .cloned()
                        .collect();
                    let records: Vec<DeletedPageRecord> = book_pages
                        .into_iter()
                        .map(|p| build_deleted_record(nb, p, ts))
                        .collect();
                    nb.pages.retain(|p| p.notebook_id.as_ref() != Some(&id));
                    nb.notebooks.retain(|b| b.id != id);
                    for rec in &records {
                        nb.deleted_pages.retain(|d| d.page.id != rec.page.id);
                        nb.deleted_pages.insert(0, rec.clone());
                    }
                    if nb
                        .active_page_id
                        .as_deref()
                        .is_some_and(|aid| !nb.pages.iter().any(|p| p.id == aid))
                    {
                        nb.active_page_id = nb.pages.first().map(|p| p.id.clone());
                    }
                    let count = records.len();
                    let label = if count == 0 {
                        format!("Deleted \"{}\"", book.name)
                    } else if count == 1 {
                        format!("Moved \"{}\" (1 page) to Bin", book.name)
                    } else {
                        format!("Moved \"{}\" ({count} pages) to Bin", book.name)
                    };
                    pending_undo = Some((
                        label,
                        UndoPayload::Notebook {
                            book,
                            records,
                            prev_active_page_id: previous.clone(),
                        },
                    ));
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::Delete(Kind::Page, id) => {
                    let Some(pos) = nb.pages.iter().position(|p| p.id == id) else {
                        return;
                    };
                    let page = nb.pages.remove(pos);
                    let page_name = page.name.clone();
                    let record = build_deleted_record(nb, page, ts);
                    nb.deleted_pages.retain(|d| d.page.id != id);
                    nb.deleted_pages.insert(0, record.clone());
                    if nb.active_page_id.as_ref() == Some(&id) {
                        nb.active_page_id = nb.pages.first().map(|p| p.id.clone());
                    }
                    pending_undo = Some((
                        format!("Moved \"{page_name}\" to Bin"),
                        UndoPayload::Page {
                            record,
                            prev_active_page_id: previous.clone(),
                        },
                    ));
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::RestoreDeleted(page_id) => {
                    let Some(pos) = nb
                        .deleted_pages
                        .iter()
                        .position(|d| d.page.id == page_id)
                    else {
                        return;
                    };
                    let rec = nb.deleted_pages.remove(pos);
                    page_tombstones.with_value(|t| {
                        restore_record_into_workspace(nb, rec, ts, t);
                    });
                }
                Action::PermanentDelete(page_id) => {
                    nb.deleted_pages.retain(|d| d.page.id != page_id);
                    page_tombstones.update_value(|t| {
                        t.insert(page_id, ts);
                    });
                }
                Action::EmptyBin => {
                    let ids: Vec<String> = nb
                        .deleted_pages
                        .drain(..)
                        .map(|d| d.page.id)
                        .collect();
                    page_tombstones.update_value(|t| {
                        for id in ids {
                            t.insert(id, ts);
                        }
                    });
                }
                Action::AddQuickNotePage => {
                    let id = next_uid("qpage");
                    let num = nb
                        .pages
                        .iter()
                        .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                        .count()
                        + 1;
                    let page =
                        WhiteboardPage::new_quick_note(id.clone(), format!("Quick Note {num}"), ts);
                    nb.pages.push(page);
                    nb.active_page_id = Some(id);
                    moving_note.set(None);
                }
                Action::MoveQuickNoteToBook {
                    page_id,
                    notebook_id,
                } => {
                    place_page(nb, page_id.clone(), notebook_id, ts);
                    nb.active_page_id = Some(page_id);
                    moving_note.set(None);
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
                Action::MoveQuickNoteToNewBook { page_id } => {
                    let book_id = next_uid("book");
                    let name = format!("Notebook {}", nb.notebooks.len() + 1);
                    let order = nb
                        .notebooks
                        .iter()
                        .filter(|b| b.folder_id.is_none())
                        .map(|b| b.order)
                        .max()
                        .unwrap_or(-1)
                        .saturating_add(1);
                    nb.notebooks.push(WhiteboardNotebook {
                        id: book_id.clone(),
                        name,
                        folder_id: None,
                        order,
                        collapsed: false,
                        updated_at: ts,
                    });
                    place_page(nb, page_id.clone(), book_id, ts);
                    nb.active_page_id = Some(page_id);
                    moving_note.set(None);
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
                }
            }
            if previous != nb.active_page_id {
                selected_ids.set(HashSet::new());
            }
            nb.updated_at = ts;
        });
        if let Some((label, payload)) = pending_undo {
            show_undo_banner(label, payload);
        }
        notebook.with_untracked(|nb| persist_for_dispatch(nb));
    });

    let persist_for_import = Arc::clone(&persist_notebook);
    let on_import_file = move |ev: web_sys::Event| {
        let Some(input) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(files) = input.files() else { return };
        let mut picked: Vec<web_sys::File> = Vec::new();
        for i in 0..files.length() {
            if let Some(f) = files.get(i) {
                picked.push(f);
            }
        }
        input.set_value("");
        if picked.is_empty() {
            return;
        }
        let persist_inner = Arc::clone(&persist_for_import);
        wasm_bindgen_futures::spawn_local(async move {
            let mut total_pages = 0usize;
            let mut imported_files = 0usize;
            let mut last_name = String::new();
            let mut last_err: Option<String> = None;
            for file in picked {
                let filename = file.name();
                let lower = filename.to_lowercase();
                let ts = now_ms();
                let parsed = if lower.ends_with(".zip") {
                    match JsFuture::from(file.array_buffer()).await {
                        Ok(buf) => {
                            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                            let tombs = page_tombstones.get_value();
                            import_workspace_from_zip_bytes(&bytes, ts, &tombs).await
                        }
                        Err(_) => Err("Failed to read ZIP file".to_string()),
                    }
                } else {
                    match JsFuture::from(file.text()).await {
                        Ok(val) => {
                            let raw = val.as_string().unwrap_or_default();
                            page_tombstones.with_value(|t| import_whiteboard_json(&raw, ts, t))
                        }
                        Err(_) => Err("Failed to read JSON file".to_string()),
                    }
                };
                match parsed {
                    Ok(incoming) => {
                        let mut imported_pages = 0usize;
                        notebook.update(|nb| {
                            page_tombstones.with_value(|t| {
                                imported_pages = merge_imported_workspace(nb, incoming, ts, t);
                            });
                        });
                        total_pages += imported_pages;
                        imported_files += 1;
                        last_name = filename;
                    }
                    Err(err) => {
                        last_err = Some(err);
                    }
                }
            }
            if imported_files > 0 {
                selected_ids.set(HashSet::new());
                active_tab.set(SidebarTab::Explorer);
                notebook.with_untracked(|nb| persist_inner(nb));
                if imported_files == 1 {
                    show_status(format!(
                        "Imported {total_pages} page{} from {last_name}",
                        if total_pages == 1 { "" } else { "s" }
                    ));
                } else {
                    show_status(format!(
                        "Imported {total_pages} page{} from {imported_files} files",
                        if total_pages == 1 { "" } else { "s" }
                    ));
                }
            } else if let Some(err) = last_err {
                show_status(format!("Import error: {err}"));
            }
        });
    };

    view! {
        <aside class="wb-sidebar" aria-label="Notebook Explorer">
            <input
                type="file"
                accept=".zip,.json,.excalidraw,application/zip,application/json"
                multiple=true
                class="wb-hidden-input"
                node_ref=import_input_ref
                on:change=on_import_file
            />

            <div class="wb-sidebar-head">
                <div class="wb-sidebar-title">
                    <Icon kind=IconKind::BookOpen size=14 />
                    <span>"Notebooks"</span>
                </div>
                <div class="wb-sidebar-actions">
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="New notebook"
                        aria-label="New notebook"
                        on:click=move |_| {
                            io_menu_open.set(false);
                            dispatch.run(Action::Add(Kind::Book, None));
                        }
                    >
                        <Icon kind=IconKind::Plus size=14 />
                    </button>
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="New folder"
                        aria-label="New folder"
                        on:click=move |_| {
                            io_menu_open.set(false);
                            dispatch.run(Action::Add(Kind::Folder, None));
                        }
                    >
                        <Icon kind=IconKind::FolderPlus size=14 />
                    </button>
                    <div class="wb-sidebar-io-wrap">
                        <button
                            type="button"
                            class=move || if io_menu_open.get() { "wb-icon-btn active" } else { "wb-icon-btn" }
                            title="Import & Export (ZIP, JSON, Excalidraw)"
                            aria-label="Import and export"
                            aria-expanded=move || io_menu_open.get().to_string()
                            on:click=move |_| io_menu_open.update(|v| *v = !*v)
                        >
                            <Icon kind=IconKind::FolderArchive size=14 />
                        </button>
                        {move || io_menu_open.get().then(|| view! {
                            <div class="wb-menu wb-sidebar-io-menu" role="menu" aria-label="Import and export">
                                <div class="wb-menu-section-label">"Import"</div>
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
                                    <span>"Import ZIP / JSON / .excalidraw"</span>
                                </button>
                                <div class="wb-menu-sep" />
                                <div class="wb-menu-section-label">"Export Workspace"</div>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        let dark = is_dark_theme();
                                        let nb_clone = notebook.get_untracked();
                                        show_status("Packing workspace ZIP…".to_string());
                                        wasm_bindgen_futures::spawn_local(async move {
                                            match export_workspace_to_zip_bytes(&nb_clone, dark).await {
                                                Ok(bytes) => {
                                                    trigger_download_bytes(
                                                        &bytes,
                                                        "application/zip",
                                                        "whiteboard-workspace.zip",
                                                    );
                                                    show_status("Exported workspace ZIP.".to_string());
                                                }
                                                Err(e) => show_status(format!("Export error: {e}")),
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::FolderArchive size=13 />
                                    <span>"Export Workspace (.zip)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        notebook.with_untracked(|nb| {
                                            if let Ok(json) = serde_json::to_string_pretty(nb) {
                                                trigger_download_bytes(
                                                    json.as_bytes(),
                                                    "application/json",
                                                    "whiteboard-workspace.json",
                                                );
                                                show_status("Exported workspace JSON.".to_string());
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::Save size=13 />
                                    <span>"Export Workspace (.json)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="wb-menu-item"
                                    on:click=move |_| {
                                        io_menu_open.set(false);
                                        notebook.with_untracked(|nb| {
                                            if let Some(page) = nb.active_page() {
                                                let hydrated = hydrate_page_for_excalidraw(page);
                                                let json = export_page_to_excalidraw_json(&hydrated);
                                                let fname = format!(
                                                    "{}.excalidraw",
                                                    safe_filename(&page.name, "page")
                                                );
                                                trigger_download_bytes(
                                                    json.as_bytes(),
                                                    "application/json",
                                                    &fname,
                                                );
                                                show_status(format!("Exported {fname}"));
                                            }
                                        });
                                    }
                                >
                                    <Icon kind=IconKind::FileJson size=13 />
                                    <span>"Export Active Page (.excalidraw)"</span>
                                </button>
                            </div>
                        })}
                    </div>
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="Collapse sidebar (Ctrl+B)"
                        aria-label="Collapse sidebar"
                        on:click=move |_| sidebar_open.set(false)
                    >
                        <Icon kind=IconKind::PanelLeft size=14 />
                    </button>
                </div>
            </div>

            <div class="wb-sidebar-tabs" role="tablist" aria-label="Explorer sections">
                <button
                    type="button"
                    role="tab"
                    class=move || if active_tab.get() == SidebarTab::Explorer { "wb-sidebar-tab active" } else { "wb-sidebar-tab" }
                    aria-selected=move || (active_tab.get() == SidebarTab::Explorer).to_string()
                    on:click=move |_| active_tab.set(SidebarTab::Explorer)
                >
                    <Icon kind=IconKind::BookOpen size=12 />
                    <span>"Files"</span>
                </button>
                <button
                    type="button"
                    role="tab"
                    class=move || if active_tab.get() == SidebarTab::Notes { "wb-sidebar-tab active" } else { "wb-sidebar-tab" }
                    aria-selected=move || (active_tab.get() == SidebarTab::Notes).to_string()
                    on:click=move |_| active_tab.set(SidebarTab::Notes)
                >
                    <Icon kind=IconKind::StickyNote size=12 />
                    <span>"Notes"</span>
                    {move || {
                        let count = notebook.with(|nb| {
                            nb.pages
                                .iter()
                                .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                                .count()
                        });
                        (count > 0).then(|| view! { <span class="wb-tree-count">{count}</span> })
                    }}
                </button>
                <button
                    type="button"
                    role="tab"
                    class=move || if active_tab.get() == SidebarTab::Bin { "wb-sidebar-tab active" } else { "wb-sidebar-tab" }
                    aria-selected=move || (active_tab.get() == SidebarTab::Bin).to_string()
                    on:click=move |_| active_tab.set(SidebarTab::Bin)
                >
                    <Icon kind=IconKind::Trash2 size=12 />
                    <span>"Bin"</span>
                    {move || {
                        let count = notebook.with(|nb| nb.deleted_pages.len());
                        (count > 0).then(|| view! { <span class="wb-tree-count">{count}</span> })
                    }}
                </button>
            </div>

            {
                let on_undo_cb = Callback::new(on_undo_delete);
                move || undo_banner.get().map(move |banner| view! {
                    <div class="wb-undo-banner" role="status" aria-live="polite">
                        <span class="wb-undo-banner-text">{banner.label}</span>
                        <button
                            type="button"
                            class="wb-undo-banner-btn"
                            on:click=move |ev| on_undo_cb.run(ev)
                        >
                            <Icon kind=IconKind::Undo2 size=12 />
                            <span>"Undo"</span>
                        </button>
                        <button
                            type="button"
                            class="wb-tree-mini-btn"
                            title="Dismiss"
                            aria-label="Dismiss undo notice"
                            on:click=move |_| undo_banner.set(None)
                        >
                            <Icon kind=IconKind::X size=11 />
                        </button>
                    </div>
                })
            }

            {move || status_note.get().map(|msg| view! {
                <div class="wb-sidebar-status" role="status">{msg}</div>
            })}

            <div class="wb-sidebar-search">
                <div class="wb-search-wrap">
                    <span class="wb-search-icon">
                        <Icon kind=IconKind::Search size=12 />
                    </span>
                    <input
                        type="text"
                        placeholder=move || match active_tab.get() {
                            SidebarTab::Explorer => "Filter notebooks & pages...",
                            SidebarTab::Notes => "Filter quick notes...",
                            SidebarTab::Bin => "Filter deleted pages...",
                        }
                        aria-label="Filter items"
                        prop:value=move || search.get()
                        on:input=move |ev| search.set(event_target_value(&ev))
                    />
                    {move || (!search.get().is_empty()).then(|| view! {
                        <button
                            type="button"
                            class="wb-tree-mini-btn"
                            title="Clear filter"
                            aria-label="Clear filter"
                            on:click=move |_| search.set(String::new())
                        >
                            <Icon kind=IconKind::X size=11 />
                        </button>
                    })}
                </div>
            </div>

            <div class="wb-tree">
                {move || match active_tab.get() {
                    SidebarTab::Explorer => notebook.with(|nb| {
                        let q = search.get().trim().to_lowercase();
                        let rows = visible_rows(nb, &q);
                        if rows.is_empty() {
                            return view! {
                                <div class="wb-tree-empty">
                                    <span>{if q.is_empty() { "No notebooks yet." } else { "No matching items." }}</span>
                                    {q.is_empty().then(|| view! {
                                        <button
                                            type="button"
                                            class="wb-sidebar-cta"
                                            on:click=move |_| dispatch.run(Action::Add(Kind::Book, None))
                                        >
                                            <Icon kind=IconKind::Plus size=12 />
                                            <span>"New Notebook"</span>
                                        </button>
                                    })}
                                </div>
                            }.into_any();
                        }
                        rows.into_iter().map(|row| {
                            let Row { kind, id, name, depth, collapsed, count } = row;
                            let active = kind == Kind::Page && nb.active_page_id.as_ref() == Some(&id);
                            let renaming = editing.get().as_ref() == Some(&id);
                            let show_mode_picker = kind == Kind::Book
                                && page_mode_picker.get().as_deref() == Some(id.as_str());
                            let picker_target_inf = id.clone();
                            let picker_target_nb = id.clone();
                            let icon = match kind {
                                Kind::Folder if collapsed => IconKind::Folder,
                                Kind::Folder => IconKind::FolderOpen,
                                Kind::Book => IconKind::BookOpen,
                                Kind::Page => IconKind::FileText,
                            };
                            let open = { let id = id.clone(); move |_| dispatch.run(Action::Open(kind, id.clone())) };
                            let toggle = open.clone();
                            let rename = {
                                let id = id.clone();
                                let name = name.clone();
                                move |_| start_rename(id.clone(), name.clone())
                            };
                            let double_click = rename.clone();
                            let commit = move || {
                                let Some(key) = editing.get_untracked() else { return };
                                editing.set(None);
                                let value = draft.get_untracked().trim().to_owned();
                                if !value.is_empty() {
                                    dispatch.run(Action::Rename(kind, key, value));
                                }
                            };
                            let add_id = id.clone();
                            let export_id = id.clone();
                            let export_name = name.clone();
                            let export_json_id = id.clone();
                            let export_json_name = name.clone();
                            let drag_id = id.clone();
                            let over_id = id.clone();
                            let leave_id = id.clone();
                            let drop_id = id.clone();
                            let style_id = id.clone();
                            let opacity_id = id.clone();
                            let add_title = if kind == Kind::Folder { "New notebook" } else { "New page" };
                            let delete_title = match kind {
                                Kind::Folder => "Delete folder (keeps notebooks at root)",
                                Kind::Book => "Move notebook pages to Bin",
                                Kind::Page => "Move page to Bin",
                            };
                            let is_draggable = !renaming && q.is_empty();
                            let commit_save = commit;
                            let commit_key = commit;
                            view! {
                                <div
                                    class=if active { "wb-tree-row active" } else { "wb-tree-row" }
                                    draggable=if is_draggable { "true" } else { "false" }
                                    style:padding-left=format!("{}px", 6 + depth * 12)
                                    style:cursor=if is_draggable { "grab" } else { "default" }
                                    style:opacity=move || {
                                        if drag_item.get().as_ref().is_some_and(|(k, did)| *k == kind && *did == opacity_id) {
                                            "0.45"
                                        } else {
                                            "1"
                                        }
                                    }
                                    style:box-shadow=move || {
                                        match drop_target.get() {
                                            Some((dk, ref did, "before")) if dk == kind && *did == style_id => {
                                                "inset 0 2px 0 0 var(--accent, #6366f1)"
                                            }
                                            Some((dk, ref did, "after")) if dk == kind && *did == style_id => {
                                                "inset 0 -2px 0 0 var(--accent, #6366f1)"
                                            }
                                            Some((dk, ref did, "inside")) if dk == kind && *did == style_id => {
                                                "inset 0 0 0 1.5px var(--accent, #6366f1)"
                                            }
                                            _ => "none",
                                        }
                                    }
                                    on:dragstart=move |ev: web_sys::DragEvent| {
                                        if !is_draggable { return; }
                                        drag_item.set(Some((kind, drag_id.clone())));
                                        if let Some(dt) = ev.data_transfer() {
                                            let _ = dt.set_data("text/plain", &drag_id);
                                            dt.set_effect_allowed("move");
                                        }
                                    }
                                    on:dragend=move |_| {
                                        drag_item.set(None);
                                        drop_target.set(None);
                                    }
                                    on:dragover=move |ev: web_sys::DragEvent| {
                                        let Some((src_kind, src_id)) = drag_item.get_untracked() else { return };
                                        if src_id == over_id { return; }
                                        let valid = match (src_kind, kind) {
                                            (Kind::Page, Kind::Page)
                                            | (Kind::Page, Kind::Book)
                                            | (Kind::Book, Kind::Book)
                                            | (Kind::Book, Kind::Folder) => true,
                                            (Kind::Folder, Kind::Folder) => notebook
                                                .try_with_untracked(|nb_now| {
                                                    !nb_now.folder_is_descendant(&over_id, &src_id)
                                                })
                                                .unwrap_or(false),
                                            _ => false,
                                        };
                                        if !valid { return; }
                                        ev.prevent_default();
                                        let pos = if matches!(
                                            (src_kind, kind),
                                            (Kind::Page, Kind::Book) | (Kind::Book, Kind::Folder)
                                        ) {
                                            "inside"
                                        } else if src_kind == Kind::Folder && kind == Kind::Folder {
                                            if let Some(el) = ev
                                                .current_target()
                                                .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                            {
                                                let rect = el.get_bounding_client_rect();
                                                let rel = (ev.client_y() as f64 - rect.top())
                                                    / rect.height().max(1.0);
                                                if rel < 0.28 {
                                                    "before"
                                                } else if rel > 0.72 {
                                                    "after"
                                                } else {
                                                    "inside"
                                                }
                                            } else {
                                                "inside"
                                            }
                                        } else if let Some(el) = ev
                                            .current_target()
                                            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                                        {
                                            let rect = el.get_bounding_client_rect();
                                            if (ev.client_y() as f64) < rect.top() + rect.height() * 0.5 {
                                                "before"
                                            } else {
                                                "after"
                                            }
                                        } else {
                                            "after"
                                        };
                                        drop_target.set(Some((kind, over_id.clone(), pos)));
                                    }
                                    on:dragleave=move |_| {
                                        if drop_target
                                            .get_untracked()
                                            .as_ref()
                                            .is_some_and(|(dk, did, _)| *dk == kind && *did == leave_id)
                                        {
                                            drop_target.set(None);
                                        }
                                    }
                                    on:drop=move |ev: web_sys::DragEvent| {
                                        let dragged = drag_item.get_untracked();
                                        let Some((src_kind, src_id)) = dragged else { return };
                                        ev.prevent_default();
                                        let target = drop_target.get_untracked();
                                        drag_item.set(None);
                                        drop_target.set(None);
                                        let pos = target
                                            .filter(|(dk, did, _)| *dk == kind && *did == drop_id)
                                            .map(|(_, _, p)| p)
                                            .unwrap_or(if matches!(
                                                (src_kind, kind),
                                                (Kind::Page, Kind::Book)
                                                    | (Kind::Book, Kind::Folder)
                                                    | (Kind::Folder, Kind::Folder)
                                            ) {
                                                "inside"
                                            } else {
                                                "after"
                                            });
                                        dispatch.run(Action::DropMove {
                                            src_kind,
                                            src_id,
                                            dst_kind: kind,
                                            dst_id: drop_id.clone(),
                                            position: pos,
                                        });
                                    }
                                >
                                    {(kind != Kind::Page).then(|| view! {
                                        <button
                                            type="button"
                                            class="wb-tree-mini-btn"
                                            aria-label=if collapsed { "Expand" } else { "Collapse" }
                                            aria-expanded=(!collapsed).to_string()
                                            on:click=toggle
                                        >
                                            <Icon kind=if collapsed { IconKind::ChevronRight } else { IconKind::ChevronDown } size=11 />
                                        </button>
                                    })}
                                    <span class="wb-tree-icon">
                                        <Icon kind=icon size=13 />
                                    </span>
                                    {if renaming {
                                        view! {
                                            <div class="wb-tree-rename-wrap">
                                                <input
                                                    class="wb-tree-input"
                                                    aria-label="Rename item"
                                                    autofocus=true
                                                    prop:value=move || draft.get()
                                                    on:input=move |ev| draft.set(event_target_value(&ev))
                                                    on:blur=move |_| commit()
                                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                        if ev.is_composing() || ev.key_code() == 229 { return; }
                                                        match ev.key().as_str() {
                                                            "Escape" => editing.set(None),
                                                            "Enter" => commit_key(),
                                                            _ => return,
                                                        }
                                                        ev.prevent_default();
                                                        ev.stop_propagation();
                                                    }
                                                />
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Save"
                                                    aria-label="Save name"
                                                    on:mousedown=move |ev| ev.prevent_default()
                                                    on:click=move |_| commit_save()
                                                >
                                                    <Icon kind=IconKind::Check size=11 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Cancel"
                                                    aria-label="Cancel rename"
                                                    on:mousedown=move |ev| ev.prevent_default()
                                                    on:click=move |_| editing.set(None)
                                                >
                                                    <Icon kind=IconKind::X size=11 />
                                                </button>
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <button
                                                type="button"
                                                class="wb-tree-label"
                                                title=format!("{name} (double-click to rename)")
                                                on:click=open
                                                on:dblclick=double_click
                                            >
                                                {name.clone()}
                                            </button>
                                            {(kind != Kind::Page).then(|| view! {
                                                <span class="wb-tree-count">{count}</span>
                                            })}
                                            <div class="wb-tree-row-actions">
                                                {(kind != Kind::Page).then(|| {
                                                    let child = if kind == Kind::Folder { Kind::Book } else { Kind::Page };
                                                    let picker_book_id = add_id.clone();
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="wb-tree-mini-btn"
                                                            title=add_title
                                                            aria-label=add_title
                                                            on:click=move |_| {
                                                                if child == Kind::Page {
                                                                    let target_id = picker_book_id.clone();
                                                                    page_mode_picker.update(|cur| {
                                                                        if cur.as_deref() == Some(target_id.as_str()) {
                                                                            *cur = None;
                                                                        } else {
                                                                            *cur = Some(target_id);
                                                                        }
                                                                    });
                                                                } else {
                                                                    dispatch.run(Action::Add(child, Some(add_id.clone())));
                                                                }
                                                            }
                                                        >
                                                            <Icon kind=IconKind::Plus size=11 />
                                                        </button>
                                                    }
                                                })}
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title=match kind {
                                                        Kind::Folder => "Export folder (.zip)",
                                                        Kind::Book => "Export notebook (.zip)",
                                                        Kind::Page => "Export page (.excalidraw)",
                                                    }
                                                    aria-label="Export item"
                                                    on:click=move |_| {
                                                        let dark = is_dark_theme();
                                                        let stem = safe_filename(&export_name, "export");
                                                        match kind {
                                                            Kind::Folder => {
                                                                let nb_clone = notebook.get_untracked();
                                                                let id = export_id.clone();
                                                                show_status(format!("Packing {stem}.zip…"));
                                                                wasm_bindgen_futures::spawn_local(async move {
                                                                    match export_folder_to_zip_bytes(&nb_clone, &id, dark).await {
                                                                        Ok(bytes) => {
                                                                            trigger_download_bytes(&bytes, "application/zip", &format!("{stem}.zip"));
                                                                            show_status(format!("Exported {stem}.zip"));
                                                                        }
                                                                        Err(e) => show_status(format!("Export error: {e}")),
                                                                    }
                                                                });
                                                            }
                                                            Kind::Book => {
                                                                let nb_clone = notebook.get_untracked();
                                                                let id = export_id.clone();
                                                                show_status(format!("Packing {stem}.zip…"));
                                                                wasm_bindgen_futures::spawn_local(async move {
                                                                    match export_notebook_to_zip_bytes(&nb_clone, &id, dark).await {
                                                                        Ok(bytes) => {
                                                                            trigger_download_bytes(&bytes, "application/zip", &format!("{stem}.zip"));
                                                                            show_status(format!("Exported {stem}.zip"));
                                                                        }
                                                                        Err(e) => show_status(format!("Export error: {e}")),
                                                                    }
                                                                });
                                                            }
                                                            Kind::Page => {
                                                                notebook.with_untracked(|nb| {
                                                                    if let Some(p) = nb.pages.iter().find(|p| p.id == export_id) {
                                                                        let hydrated = hydrate_page_for_excalidraw(p);
                                                                        let json = export_page_to_excalidraw_json(&hydrated);
                                                                        trigger_download_bytes(json.as_bytes(), "application/json", &format!("{stem}.excalidraw"));
                                                                        show_status(format!("Exported {stem}.excalidraw"));
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    }
                                                >
                                                    <Icon kind=if kind == Kind::Page { IconKind::FileJson } else { IconKind::Download } size=11 />
                                                </button>
                                                {(kind == Kind::Book).then(|| view! {
                                                    <button
                                                        type="button"
                                                        class="wb-tree-mini-btn"
                                                        title="Export notebook (.json)"
                                                        aria-label="Export notebook as JSON"
                                                        on:click=move |_| {
                                                            let stem = safe_filename(&export_json_name, "notebook");
                                                            notebook.with_untracked(|nb| {
                                                                if let Ok(json) = export_notebook_to_json(nb, &export_json_id) {
                                                                    trigger_download_bytes(json.as_bytes(), "application/json", &format!("{stem}.json"));
                                                                    show_status(format!("Exported {stem}.json"));
                                                                }
                                                            });
                                                        }
                                                    >
                                                        <Icon kind=IconKind::FileJson size=11 />
                                                    </button>
                                                })}
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Rename"
                                                    aria-label="Rename"
                                                    on:click=rename
                                                >
                                                    <Icon kind=IconKind::Pencil size=11 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn danger"
                                                    title=delete_title
                                                    aria-label=delete_title
                                                    on:click=move |_| dispatch.run(Action::Delete(kind, id.clone()))
                                                >
                                                    <Icon kind=IconKind::Trash2 size=11 />
                                                </button>
                                            </div>
                                        }.into_any()
                                    }}
                                </div>
                                {show_mode_picker.then(|| view! {
                                    <div
                                        class="wb-mode-picker"
                                        style="display:flex;gap:4px;padding:4px 8px 6px 28px;align-items:center;"
                                    >
                                        <button
                                            type="button"
                                            class="wb-sidebar-cta"
                                            style="flex:1;justify-content:center;padding:4px 6px;font-size:11px;"
                                            title="Create an unbounded 2D Infinite Canvas page"
                                            on:click=move |_| dispatch.run(Action::AddPageWithMode(picker_target_inf.clone(), PageMode::Infinite))
                                        >
                                            <span>"Infinite Canvas"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="wb-sidebar-cta"
                                            style="flex:1;justify-content:center;padding:4px 6px;font-size:11px;"
                                            title="Create a vertically stacked paged Notebook document"
                                            on:click=move |_| dispatch.run(Action::AddPageWithMode(picker_target_nb.clone(), PageMode::Notebook))
                                        >
                                            <span>"Notebook"</span>
                                        </button>
                                    </div>
                                })}
                            }
                        }).collect_view().into_any()
                    }),

                    SidebarTab::Notes => notebook.with(|nb| {
                        let q = search.get().trim().to_lowercase();
                        let mut quick_pages: Vec<WhiteboardPage> = nb
                            .pages
                            .iter()
                            .filter(|p| p.is_quick_note && p.notebook_id.is_none())
                            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
                            .cloned()
                            .collect();
                        quick_pages.sort_by(|a, b| {
                            b.updated_at.cmp(&a.updated_at).then(a.name.cmp(&b.name))
                        });
                        let folder_names: HashMap<String, String> = nb
                            .folders
                            .iter()
                            .map(|f| (f.id.clone(), f.name.clone()))
                            .collect();
                        let mut book_targets: Vec<(String, String)> = nb
                            .notebooks
                            .iter()
                            .map(|b| {
                                let label = match b
                                    .folder_id
                                    .as_ref()
                                    .and_then(|fid| folder_names.get(fid))
                                {
                                    Some(fname) => format!("{fname} / {}", b.name),
                                    None => b.name.clone(),
                                };
                                (b.id.clone(), label)
                            })
                            .collect();
                        book_targets.sort_by(|a, b| a.1.cmp(&b.1));
                        let active_page_id = nb.active_page_id.clone();

                        view! {
                            <div class="wb-notes-panel">
                                <div class="wb-section-bar">
                                    <span>"Quick Notes"</span>
                                    <button
                                        type="button"
                                        class="wb-section-btn"
                                        title="Create a new unorganized quick-write board"
                                        on:click=move |_| dispatch.run(Action::AddQuickNotePage)
                                    >
                                        <Icon kind=IconKind::Plus size=11 />
                                        <span>"New"</span>
                                    </button>
                                </div>
                                {if quick_pages.is_empty() {
                                    view! {
                                        <div class="wb-tree-empty">
                                            <span>{if q.is_empty() { "Start a quick-write board and organize it later." } else { "No matching quick notes." }}</span>
                                            {q.is_empty().then(|| view! {
                                                <button
                                                    type="button"
                                                    class="wb-sidebar-cta"
                                                    on:click=move |_| dispatch.run(Action::AddQuickNotePage)
                                                >
                                                    <Icon kind=IconKind::Plus size=12 />
                                                    <span>"New Quick Note"</span>
                                                </button>
                                            })}
                                        </div>
                                    }.into_any()
                                } else {
                                    quick_pages.into_iter().map(|page| {
                                        let pid = page.id.clone();
                                        let pname = page.name.clone();
                                        let elem_count = page.elements.len();
                                        let active = active_page_id.as_ref() == Some(&pid);
                                        let renaming = editing.get().as_ref() == Some(&pid);
                                        let is_moving = moving_note.get().as_ref() == Some(&pid);
                                        let open_id = pid.clone();
                                        let rename_id = pid.clone();
                                        let rename_name = pname.clone();
                                        let dbl_id = pid.clone();
                                        let dbl_name = pname.clone();
                                        let move_toggle_id = pid.clone();
                                        let del_id = pid.clone();
                                        let new_book_pid = pid.clone();
                                        let targets = book_targets.clone();
                                        let commit = move || {
                                            let Some(key) = editing.get_untracked() else { return };
                                            editing.set(None);
                                            let value = draft.get_untracked().trim().to_owned();
                                            if !value.is_empty() {
                                                dispatch.run(Action::Rename(Kind::Page, key, value));
                                            }
                                        };
                                        let commit_save = commit;
                                        let commit_key = commit;
                                        view! {
                                            <div class="wb-qnote-item">
                                                <div class=if active { "wb-tree-row active" } else { "wb-tree-row" }>
                                                    <span class="wb-tree-icon">
                                                        <Icon kind=IconKind::StickyNote size=13 />
                                                    </span>
                                                    {if renaming {
                                                        view! {
                                                            <div class="wb-tree-rename-wrap">
                                                                <input
                                                                    type="text"
                                                                    class="wb-tree-rename"
                                                                    aria-label="Rename quick note"
                                                                    prop:value=move || draft.get()
                                                                    on:input=move |ev| draft.set(event_target_value(&ev))
                                                                    on:blur=move |_| commit_save()
                                                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                                        if ev.is_composing() || ev.key_code() == 229 {
                                                                            return;
                                                                        }
                                                                        match ev.key().as_str() {
                                                                            "Enter" => {
                                                                                ev.prevent_default();
                                                                                commit_key();
                                                                            }
                                                                            "Escape" => editing.set(None),
                                                                            _ => {}
                                                                        }
                                                                    }
                                                                />
                                                            </div>
                                                        }.into_any()
                                                    } else {
                                                        let pname_title = pname.clone();
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="wb-tree-label"
                                                                title=pname_title
                                                                on:click=move |_| dispatch.run(Action::Open(Kind::Page, open_id.clone()))
                                                                on:dblclick=move |_| start_rename(dbl_id.clone(), dbl_name.clone())
                                                            >
                                                                {pname}
                                                            </button>
                                                            {(elem_count > 0).then(|| view! {
                                                                <span class="wb-tree-count">{elem_count}</span>
                                                            })}
                                                            <div class="wb-tree-actions">
                                                                <button
                                                                    type="button"
                                                                    class=if is_moving { "wb-tree-mini-btn active" } else { "wb-tree-mini-btn" }
                                                                    title="Move to notebook"
                                                                    aria-label="Move quick note to notebook"
                                                                    on:click=move |_| {
                                                                        moving_note.update(|cur| {
                                                                            if cur.as_ref() == Some(&move_toggle_id) {
                                                                                *cur = None;
                                                                            } else {
                                                                                *cur = Some(move_toggle_id.clone());
                                                                            }
                                                                        });
                                                                    }
                                                                >
                                                                    <Icon kind=IconKind::FolderOpen size=11 />
                                                                </button>
                                                                <button
                                                                    type="button"
                                                                    class="wb-tree-mini-btn"
                                                                    title="Rename"
                                                                    aria-label="Rename quick note"
                                                                    on:click=move |_| start_rename(rename_id.clone(), rename_name.clone())
                                                                >
                                                                    <Icon kind=IconKind::Pencil size=11 />
                                                                </button>
                                                                <button
                                                                    type="button"
                                                                    class="wb-tree-mini-btn danger"
                                                                    title="Move to Bin"
                                                                    aria-label="Move quick note to Bin"
                                                                    on:click=move |_| dispatch.run(Action::Delete(Kind::Page, del_id.clone()))
                                                                >
                                                                    <Icon kind=IconKind::Trash2 size=11 />
                                                                </button>
                                                            </div>
                                                        }.into_any()
                                                    }}
                                                </div>
                                                {is_moving.then(|| {
                                                    let move_pid = pid.clone();
                                                    view! {
                                                        <div class="wb-qnote-move-box">
                                                            <div class="wb-qnote-move-head">
                                                                <span>"Move to notebook"</span>
                                                                <button
                                                                    type="button"
                                                                    class="wb-tree-mini-btn"
                                                                    title="Cancel"
                                                                    aria-label="Cancel move"
                                                                    on:click=move |_| moving_note.set(None)
                                                                >
                                                                    <Icon kind=IconKind::X size=11 />
                                                                </button>
                                                            </div>
                                                            {targets.into_iter().map(|(bid, label)| {
                                                                let p_target = move_pid.clone();
                                                                view! {
                                                                    <button
                                                                        type="button"
                                                                        class="wb-qnote-move-item"
                                                                        on:click=move |_| {
                                                                            dispatch.run(Action::MoveQuickNoteToBook {
                                                                                page_id: p_target.clone(),
                                                                                notebook_id: bid.clone(),
                                                                            });
                                                                            show_status("Moved to notebook".to_string());
                                                                        }
                                                                    >
                                                                        <Icon kind=IconKind::BookOpen size=11 />
                                                                        <span>{label}</span>
                                                                    </button>
                                                                }
                                                            }).collect_view()}
                                                            <button
                                                                type="button"
                                                                class="wb-qnote-move-item create"
                                                                on:click=move |_| {
                                                                    dispatch.run(Action::MoveQuickNoteToNewBook {
                                                                        page_id: new_book_pid.clone(),
                                                                    });
                                                                    show_status("Moved into new notebook".to_string());
                                                                }
                                                            >
                                                                <Icon kind=IconKind::Plus size=11 />
                                                                <span>"New Notebook"</span>
                                                            </button>
                                                        </div>
                                                    }
                                                })}
                                            </div>
                                        }
                                    }).collect_view().into_any()
                                }}
                            </div>
                        }.into_any()
                    }),

                    SidebarTab::Bin => notebook.with(|nb| {
                        let q = search.get().trim().to_lowercase();
                        let items: Vec<DeletedPageRecord> = nb
                            .deleted_pages
                            .iter()
                            .filter(|d| {
                                q.is_empty()
                                    || d.page.name.to_lowercase().contains(&q)
                                    || d.original_notebook_name
                                        .as_deref()
                                        .is_some_and(|n| n.to_lowercase().contains(&q))
                            })
                            .cloned()
                            .collect();
                        let has_any = !nb.deleted_pages.is_empty();
                        view! {
                            <div class="wb-bin-panel">
                                <div class="wb-section-bar">
                                    <span>"Recycle Bin"</span>
                                    {has_any.then(|| view! {
                                        <button
                                            type="button"
                                            class="wb-section-btn danger"
                                            title="Permanently delete all pages in Bin"
                                            on:click=move |_| dispatch.run(Action::EmptyBin)
                                        >
                                            <Icon kind=IconKind::Trash2 size=11 />
                                            <span>"Empty"</span>
                                        </button>
                                    })}
                                </div>
                                {if items.is_empty() {
                                    view! {
                                        <div class="wb-tree-empty">
                                            <span>{if q.is_empty() { "Recycle Bin is empty." } else { "No matching deleted pages." }}</span>
                                        </div>
                                    }.into_any()
                                } else {
                                    items.into_iter().map(|rec| {
                                        let pid_restore = rec.page.id.clone();
                                        let pid_purge = rec.page.id.clone();
                                        let origin = match (
                                            rec.original_folder_name.as_deref(),
                                            rec.original_notebook_name.as_deref(),
                                        ) {
                                            (Some(f), Some(b)) => format!("{f} / {b}"),
                                            (None, Some(b)) => b.to_string(),
                                            (Some(f), None) => f.to_string(),
                                            (None, None) => "Notes".to_string(),
                                        };
                                        view! {
                                            <div class="wb-bin-row">
                                                <div class="wb-bin-info">
                                                    <span class="wb-bin-name">{rec.page.name}</span>
                                                    <span class="wb-bin-origin">{origin}</span>
                                                </div>
                                                <div class="wb-bin-actions">
                                                    <button
                                                        type="button"
                                                        class="wb-tree-mini-btn"
                                                        title="Restore page"
                                                        aria-label="Restore page"
                                                        on:click=move |_| dispatch.run(Action::RestoreDeleted(pid_restore.clone()))
                                                    >
                                                        <Icon kind=IconKind::RotateCcw size=12 />
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="wb-tree-mini-btn danger"
                                                        title="Delete permanently"
                                                        aria-label="Delete permanently"
                                                        on:click=move |_| dispatch.run(Action::PermanentDelete(pid_purge.clone()))
                                                    >
                                                        <Icon kind=IconKind::Trash2 size=12 />
                                                    </button>
                                                </div>
                                            </div>
                                        }
                                    }).collect_view().into_any()
                                }}
                            </div>
                        }.into_any()
                    }),
                }}
            </div>

            <div class="wb-sidebar-foot">
                {move || if auth.user.get().is_some() {
                    let status = cloud_status.get();
                    let label = match status {
                        "syncing" => "Syncing…",
                        "synced" => "Saved to Cloud",
                        "error" => "Sync error · Retry",
                        _ => "Sync Now",
                    };
                    let sync_fn = Arc::clone(&on_sync_now);
                    view! {
                        <button
                            type="button"
                            class="btn quiet btn-sm wb-foot-btn"
                            title="Sync whiteboard with Cloud now"
                            on:click=move |_| sync_fn()
                        >
                            <Icon kind=IconKind::Cloud size=12 />
                            <span>{label}</span>
                        </button>
                    }.into_any()
                } else {
                    view! {
                        <span>"Local Storage"</span>
                        <button
                            type="button"
                            class="btn quiet btn-sm wb-foot-btn"
                            title="Sign in to sync notebooks to Cloud"
                            on:click=move |_| on_open_auth.run(AuthMode::SignIn)
                        >
                            <Icon kind=IconKind::LogIn size=11 />
                            <span>"Sign in"</span>
                        </button>
                    }.into_any()
                }}
            </div>
        </aside>
    }
}

fn hydrate_page_for_excalidraw(page: &WhiteboardPage) -> WhiteboardPage {
    let mut out = page.clone();
    for el in &mut out.elements {
        match &mut el.kind {
            pdf_studio_core::whiteboard::ElementKind::Image { data_url, asset_id, .. } => {
                if data_url.is_empty() {
                    if let Some(url) = asset_id
                        .as_deref()
                        .and_then(crate::storage::get_wb_asset_data_url_sync)
                    {
                        *data_url = url;
                    }
                }
            }
            pdf_studio_core::whiteboard::ElementKind::PdfDocument {
                pages,
                cover_asset_id,
                ..
            } => {
                let first_missing = pages.first().is_none_or(|s| s.is_empty());
                if first_missing {
                    if let Some(url) = super::renderer::get_cached_pdf_page_url(&el.id, 0).or_else(|| {
                        cover_asset_id
                            .as_deref()
                            .and_then(crate::storage::get_wb_asset_data_url_sync)
                    }) {
                        if pages.is_empty() {
                            pages.push(url);
                        } else {
                            pages[0] = url;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}
