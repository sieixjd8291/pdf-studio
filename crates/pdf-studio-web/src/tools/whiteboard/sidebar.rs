//! Whiteboard explorer: folders contain notebooks, notebooks contain pages.
use crate::components::auth_modal::AuthMode;
use crate::icons::{Icon, IconKind};
use crate::storage::{next_uid, now_ms};
use crate::supabase::use_auth;
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{NotebookFolder, NotebookWorkspace, WhiteboardNotebook, WhiteboardPage};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, PartialEq)]
enum Kind { Folder, Book, Page }

struct Row {
    kind: Kind,
    id: String,
    name: String,
    parent: Option<String>,
    depth: usize,
    collapsed: bool,
    count: usize,
}

fn visible_rows(nb: &NotebookWorkspace, query: &str, drafts_only: bool) -> Vec<Row> {
    if drafts_only {
        let mut drafts: Vec<_> = nb
            .pages
            .iter()
            .filter(|p| p.is_draft)
            .filter(|p| query.is_empty() || p.name.to_lowercase().contains(query))
            .collect();
        drafts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.name.cmp(&b.name)));
        return drafts
            .into_iter()
            .map(|p| Row {
                kind: Kind::Page,
                id: p.id.clone(),
                name: p.name.clone(),
                parent: p.notebook_id.clone(),
                depth: 0,
                collapsed: false,
                count: p.elements.len(),
            })
            .collect();
    }
    let mut rows = Vec::new();
    let mut folders: Vec<_> = nb.folders.iter().collect();
    folders.sort_by_key(|&f| (f.order, &f.name, &f.id));
    for folder in folders.into_iter().map(Some).chain([None]) {
        let parent = folder.map(|f| &f.id);
        let matches_folder = query.is_empty() || folder.is_some_and(|f| f.name.to_lowercase().contains(query));
        let mut books: Vec<_> = nb.notebooks.iter().filter(|b| b.folder_id.as_ref() == parent).collect();
        books.sort_by_key(|&b| (b.order, &b.name, &b.id));
        let mut children = Vec::new();
        let mut count = 0;
        for book in books {
            let matches_book = matches_folder || book.name.to_lowercase().contains(query);
            let mut pages: Vec<_> = nb.pages.iter()
                .filter(|p| !p.is_draft && p.notebook_id.as_ref() == Some(&book.id))
                .filter(|p| matches_book || p.name.to_lowercase().contains(query)).collect();
            if !matches_book && pages.is_empty() { continue; }
            count += 1;
            let depth = usize::from(folder.is_some());
            let collapsed = book.collapsed && query.is_empty();
            children.push(Row {
                kind: Kind::Book, id: book.id.clone(), name: book.name.clone(),
                parent: book.folder_id.clone(), depth, collapsed, count: pages.len(),
            });
            if !collapsed {
                pages.sort_by_key(|&p| (p.order, &p.name));
                children.extend(pages.into_iter().map(|p| Row {
                    kind: Kind::Page, id: p.id.clone(), name: p.name.clone(),
                    parent: p.notebook_id.clone(), depth: depth + 1, collapsed: false,
                    count: p.elements.len(),
                }));
            }
        }
        if let Some(f) = folder {
            if !matches_folder && children.is_empty() { continue; }
            let collapsed = f.collapsed && query.is_empty();
            rows.push(Row {
                kind: Kind::Folder, id: f.id.clone(), name: f.name.clone(), parent: None,
                depth: 0, collapsed, count,
            });
            if collapsed { continue; }
        }
        rows.extend(children);
    }
    rows
}

enum Action {
    Add(Kind, Option<String>),
    AddDraft,
    Open(Kind, String),
    Rename(Kind, String, String),
    Move(Kind, String, String),
    DropMove {
        src_kind: Kind,
        src_id: String,
        dst_kind: Kind,
        dst_id: String,
        position: &'static str,
    },
    DropToDrafts(String),
    Delete(Kind, String),
}

fn expand_folder(nb: &mut NotebookWorkspace, parent: Option<&String>, ts: u64) {
    if let Some(f) = nb.folders.iter_mut().find(|f| Some(&f.id) == parent && f.collapsed) {
        f.collapsed = false;
        f.updated_at = ts;
    }
}

fn place_page(nb: &mut NotebookWorkspace, pid: String, target: String, ts: u64) {
    let Some(book) = nb.notebooks.iter_mut().find(|b| b.id == target) else { return };
    let folder = book.folder_id.clone();
    if book.collapsed {
        book.collapsed = false;
        book.updated_at = ts;
    }
    expand_folder(nb, folder.as_ref(), ts);
    let order = nb.pages.iter().filter(|p| p.notebook_id.as_ref() == Some(&target))
        .map(|p| p.order).max().unwrap_or(-1).saturating_add(1);
    if let Some(p) = nb.pages.iter_mut().find(|p| p.id == pid) {
        p.folder_id = folder;
        p.notebook_id = Some(target);
        p.is_draft = false;
        p.order = order;
        p.updated_at = ts;
    }
}

#[component]
pub fn NotebookSidebar(
    notebook: RwSignal<NotebookWorkspace>,
    selected_ids: RwSignal<HashSet<String>>,
    sidebar_open: RwSignal<bool>,
    page_tombstones: StoredValue<HashMap<String, u64>>,
    persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>,
    cloud_status: RwSignal<&'static str>,
    on_sync_now: Arc<dyn Fn() + Send + Sync>,
    on_open_auth: Callback<AuthMode>,
) -> impl IntoView {
    let auth = use_auth();
    let search = RwSignal::new(String::new());
    let show_drafts = RwSignal::new(false);
    let editing = RwSignal::new(None::<String>);
    let draft = RwSignal::new(String::new());
    let drag_item = RwSignal::new(None::<(Kind, String)>);
    let drop_target = RwSignal::new(None::<(Kind, String, &'static str)>);
    let drafts_drop_hover = RwSignal::new(false);
    let start_rename = move |id: String, name: String| {
        draft.set(name);
        editing.set(Some(id));
    };
    let dispatch = Callback::new(move |action: Action| {
        let ts = now_ms();
        notebook.update(|nb| {
            let previous = nb.active_page_id.clone();
            match action {
                Action::Add(kind, parent) => {
                    search.set(String::new());
                    if kind == Kind::Folder {
                        let id = next_uid("fld");
                        let name = format!("Folder {}", nb.folders.len() + 1);
                        let order = nb.folders.iter().map(|f| f.order).max().unwrap_or(-1).saturating_add(1);
                        nb.folders.push(NotebookFolder::new(id.clone(), name.clone(), None, order, ts));
                        start_rename(id, name);
                    } else {
                        let target = if kind == Kind::Book {
                            let id = next_uid("book");
                            let name = format!("Notebook {}", nb.notebooks.len() + 1);
                            let order = nb.notebooks.iter().filter(|b| b.folder_id == parent)
                                .map(|b| b.order).max().unwrap_or(-1).saturating_add(1);
                            nb.notebooks.push(WhiteboardNotebook {
                                id: id.clone(), name: name.clone(), folder_id: parent,
                                order, collapsed: false, updated_at: ts,
                            });
                            start_rename(id.clone(), name);
                            id
                        } else if let Some(id) = parent { id } else { return };
                        let id = next_uid("page");
                        let num = nb.pages.iter().filter(|p| p.notebook_id.as_ref() == Some(&target)).count() + 1;
                        nb.pages.push(WhiteboardPage::new(id.clone(), format!("Page {num}"), ts));
                        nb.active_page_id = Some(id.clone());
                        place_page(nb, id, target, ts);
                    }
                }
                Action::AddDraft => {
                    search.set(String::new());
                    show_drafts.set(true);
                    let id = next_uid("draft");
                    let num = nb.pages.iter().filter(|p| p.is_draft).count() + 1;
                    let mut page = WhiteboardPage::new(id.clone(), format!("Draft {num}"), ts);
                    page.is_draft = true;
                    page.notebook_id = None;
                    nb.pages.push(page);
                    nb.active_page_id = Some(id);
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
                        Kind::Folder => nb.folders.iter_mut().find(|f| f.id == id).map(|f| (&mut f.name, &mut f.updated_at)),
                        Kind::Book => nb.notebooks.iter_mut().find(|b| b.id == id).map(|b| (&mut b.name, &mut b.updated_at)),
                        Kind::Page => nb.pages.iter_mut().find(|p| p.id == id).map(|p| (&mut p.name, &mut p.updated_at)),
                    };
                    if let Some((label, modified)) = fields {
                        *label = name;
                        *modified = ts;
                    }
                }
                Action::Move(Kind::Page, id, target) => place_page(nb, id, target, ts),
                Action::Move(Kind::Book, id, target) => {
                    let parent = (!target.is_empty()).then_some(target);
                    expand_folder(nb, parent.as_ref(), ts);
                    if let Some(b) = nb.notebooks.iter_mut().find(|b| b.id == id) {
                        b.folder_id = parent.clone();
                        b.updated_at = ts;
                        for p in nb.pages.iter_mut().filter(|p| p.notebook_id.as_ref() == Some(&id)) {
                            p.folder_id.clone_from(&parent);
                        }
                    }
                }
                Action::Move(Kind::Folder, ..) => return,
                Action::DropToDrafts(pid) => {
                    if let Some(p) = nb.pages.iter_mut().find(|p| p.id == pid) {
                        p.is_draft = true;
                        p.notebook_id = None;
                        p.folder_id = None;
                        p.updated_at = ts;
                    }
                    page_tombstones.with_value(|t| nb.normalize_hierarchy(t));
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
                        (Kind::Page, Kind::Book) => {
                            place_page(nb, src_id, dst_id, ts);
                        }
                        (Kind::Page, Kind::Page) => {
                            let Some((target_book, target_folder, target_draft)) = nb
                                .pages
                                .iter()
                                .find(|p| p.id == dst_id)
                                .map(|p| (p.notebook_id.clone(), p.folder_id.clone(), p.is_draft))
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
                                p.is_draft = target_draft;
                                p.updated_at = ts;
                            }
                            let mut siblings: Vec<String> = nb
                                .pages
                                .iter()
                                .filter(|p| {
                                    p.is_draft == target_draft
                                        && p.notebook_id == target_book
                                        && p.id != src_id
                                })
                                .map(|p| (p.order, p.name.clone(), p.id.clone()))
                                .collect::<Vec<_>>()
                                .into_iter()
                                .map(|x| x)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .map(|(_, _, id)| id)
                                .collect();
                            // Sort siblings by current order then name before inserting
                            let order_map: HashMap<String, (i64, String)> = nb
                                .pages
                                .iter()
                                .map(|p| (p.id.clone(), (p.order, p.name.clone())))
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
                Action::Delete(kind, id) => {
                    match kind {
                        Kind::Folder => {
                            nb.folders.retain(|f| f.id != id);
                            for f in nb.folders.iter_mut().filter(|f| f.parent_id.as_ref() == Some(&id)) {
                                f.parent_id = None;
                                f.updated_at = ts;
                            }
                            for b in nb.notebooks.iter_mut().filter(|b| b.folder_id.as_ref() == Some(&id)) {
                                b.folder_id = None;
                                b.updated_at = ts;
                            }
                        }
                        Kind::Book => {
                            nb.notebooks.retain(|b| b.id != id);
                            for p in nb.pages.iter_mut().filter(|p| p.notebook_id.as_ref() == Some(&id)) {
                                p.notebook_id = None;
                                p.updated_at = ts;
                            }
                        }
                        Kind::Page => {
                            nb.pages.retain(|p| p.id != id);
                            if nb.active_page_id.as_ref() == Some(&id) {
                                nb.active_page_id = nb.pages.first().map(|p| p.id.clone());
                            }
                        }
                    }
                    page_tombstones.update_value(|t| {
                        t.insert(id, ts);
                        nb.normalize_hierarchy(t);
                    });
                }
            }
            if previous != nb.active_page_id { selected_ids.set(HashSet::new()); }
            nb.updated_at = ts;
        });
        notebook.with_untracked(|nb| persist_notebook(nb));
    });

    view! {
        <aside class="wb-sidebar" aria-label="Notebook Explorer">
            <div class="wb-sidebar-head">
                <div class="wb-sidebar-title"><Icon kind=IconKind::BookOpen size=15 /><span>"Notebooks"</span></div>
                <div class="wb-sidebar-actions">
                    <button type="button" class="wb-icon-btn" title="New quick draft" aria-label="New quick draft"
                        on:click=move |_| dispatch.run(Action::AddDraft)><Icon kind=IconKind::StickyNote size=14 /></button>
                    <button type="button" class="wb-icon-btn" title="New notebook" aria-label="New notebook"
                        on:click=move |_| dispatch.run(Action::Add(Kind::Book, None))><Icon kind=IconKind::Plus size=14 /></button>
                    <button type="button" class="wb-icon-btn" title="New folder" aria-label="New folder"
                        on:click=move |_| dispatch.run(Action::Add(Kind::Folder, None))><Icon kind=IconKind::FolderPlus size=14 /></button>
                    <button type="button" class="wb-icon-btn" title="Export workspace as ZIP" aria-label="Export workspace as ZIP"
                        on:click=move |_| {
                            let is_dark = web_sys::window()
                                .and_then(|w| w.document())
                                .and_then(|d| d.document_element())
                                .map(|el| {
                                    el.get_attribute("data-theme").as_deref() == Some("dark")
                                        || el.class_list().contains("dark")
                                })
                                .unwrap_or(false);
                            notebook.with_untracked(|nb| {
                                if let Ok(bytes) = super::export::export_workspace_to_zip_bytes(nb, is_dark) {
                                    super::export::trigger_download_bytes(
                                        &bytes,
                                        "application/zip",
                                        "whiteboard-workspace.zip",
                                    );
                                }
                            });
                        }><Icon kind=IconKind::FolderArchive size=14 /></button>
                    <button type="button" class="wb-icon-btn" title="Collapse sidebar (Ctrl+B)" aria-label="Collapse sidebar"
                        on:click=move |_| sidebar_open.set(false)><Icon kind=IconKind::PanelLeft size=14 /></button>
                </div>
            </div>
            <div class="wb-sidebar-tabs" role="tablist" aria-label="Explorer view">
                <button
                    type="button"
                    role="tab"
                    class=move || if !show_drafts.get() { "wb-sidebar-tab active" } else { "wb-sidebar-tab" }
                    aria-selected=move || (!show_drafts.get()).to_string()
                    on:click=move |_| show_drafts.set(false)
                >
                    <Icon kind=IconKind::BookOpen size=12 />
                    <span>"Notebooks"</span>
                </button>
                <button
                    type="button"
                    role="tab"
                    class=move || if show_drafts.get() { "wb-sidebar-tab active" } else { "wb-sidebar-tab" }
                    aria-selected=move || show_drafts.get().to_string()
                    style:box-shadow=move || if drafts_drop_hover.get() { "inset 0 0 0 1.5px var(--accent, #6366f1)" } else { "none" }
                    on:click=move |_| show_drafts.set(true)
                    on:dragover=move |ev: web_sys::DragEvent| {
                        if matches!(drag_item.get_untracked(), Some((Kind::Page, _))) {
                            ev.prevent_default();
                            drafts_drop_hover.set(true);
                        }
                    }
                    on:dragleave=move |_| drafts_drop_hover.set(false)
                    on:drop=move |ev: web_sys::DragEvent| {
                        ev.prevent_default();
                        drafts_drop_hover.set(false);
                        if let Some((Kind::Page, pid)) = drag_item.get_untracked() {
                            drag_item.set(None);
                            drop_target.set(None);
                            dispatch.run(Action::DropToDrafts(pid));
                        }
                    }
                >
                    <Icon kind=IconKind::StickyNote size=12 />
                    <span>"Quick Drafts"</span>
                    {move || {
                        let count = notebook.with(|nb| nb.pages.iter().filter(|p| p.is_draft).count());
                        (count > 0).then(|| view! { <span class="wb-tree-count">{count}</span> })
                    }}
                </button>
            </div>
            <div
                class="wb-sidebar-search"
                style="padding: 8px 10px; border-bottom: 1px solid var(--border);"
            >
                <div
                    class="wb-search-wrap"
                    style="display: flex; align-items: center; gap: 6px; width: 100%; box-sizing: border-box; height: 32px; padding: 0 8px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg-subtle, var(--surface-alt, transparent));"
                >
                    <span style="display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; color: var(--text-muted); pointer-events: none;">
                        <Icon kind=IconKind::Search size=13 />
                    </span>
                    <input
                        type="text"
                        placeholder="Search notebooks & pages..."
                        aria-label="Search folders, notebooks and pages"
                        style="flex: 1 1 auto; min-width: 0; width: 100%; height: 100%; border: none; outline: none; box-shadow: none; background: transparent; padding: 0; margin: 0; font-size: 12.5px; color: var(--text);"
                        prop:value=move || search.get()
                        on:input=move |ev| search.set(event_target_value(&ev))
                    />
                    {move || (!search.get().is_empty()).then(|| view! {
                        <button
                            type="button"
                            class="wb-tree-mini-btn"
                            title="Clear search"
                            aria-label="Clear search"
                            style="display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; width: 18px; height: 18px; padding: 0; border-radius: 4px;"
                            on:click=move |_| search.set(String::new())
                        >
                            <Icon kind=IconKind::X size=12 />
                        </button>
                    })}
                </div>
            </div>
            <div class="wb-tree">
                {move || notebook.with(|nb| {
                    let drafts_mode = show_drafts.get();
                    let rows = visible_rows(nb, &search.get().trim().to_lowercase(), drafts_mode);
                    if rows.is_empty() {
                        if drafts_mode {
                            return view! {
                                <div class="wb-tree-empty">
                                    <span>"No quick drafts yet."</span>
                                    <button type="button" class="wb-draft-cta" on:click=move |_| dispatch.run(Action::AddDraft)>
                                        <Icon kind=IconKind::Plus size=12 />
                                        <span>"New Quick Draft"</span>
                                    </button>
                                </div>
                            }.into_any();
                        }
                        return view! { <div class="wb-tree-empty">"No matching items."</div> }.into_any();
                    }
                    rows.into_iter().map(|row| {
                        let Row { kind, id, name, parent, depth, collapsed, count } = row;
                        let active = kind == Kind::Page && nb.active_page_id.as_ref() == Some(&id);
                        let renaming = editing.get().as_ref() == Some(&id);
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
                            if !value.is_empty() { dispatch.run(Action::Rename(kind, key, value)); }
                        };
                        let add_id = id.clone();
                        let move_id = id.clone();
                        let drag_id = id.clone();
                        let over_id = id.clone();
                        let leave_id = id.clone();
                        let drop_id = id.clone();
                        let style_id = id.clone();
                        let opacity_id = id.clone();
                        let options: Vec<(String, String)> = match kind {
                            Kind::Folder => Vec::new(),
                            Kind::Book => std::iter::once((String::new(), "Root".to_owned()))
                                .chain(nb.folders.iter().map(|f| (f.id.clone(), f.name.clone()))).collect(),
                            Kind::Page => nb.notebooks.iter().map(|b| {
                                let path = nb.folders.iter().find(|f| Some(&f.id) == b.folder_id.as_ref())
                                    .map_or_else(|| b.name.clone(), |f| format!("{} / {}", f.name, b.name));
                                (b.id.clone(), path)
                            }).collect(),
                        };
                        let add_title = if kind == Kind::Folder { "New notebook" } else { "New page" };
                        let move_title = if kind == Kind::Book { "Move to folder" } else { "Move to notebook" };
                        let delete_title = match kind {
                            Kind::Folder => "Delete folder and keep notebooks at root",
                            Kind::Book => "Delete notebook and keep pages in Notes",
                            Kind::Page => "Delete page",
                        };
                        let show_secondary_bar = active && !renaming && options.len() > 1;
                        let is_draggable = kind != Kind::Folder && !renaming;
                        let commit_save = commit;
                        let commit_key = commit;
                        view! {
                            <div
                                class=if active { "wb-tree-row active" } else { "wb-tree-row" }
                                draggable=if is_draggable { "true" } else { "false" }
                                style="display: flex; flex-direction: column; align-items: stretch; gap: 4px; height: auto; padding-top: 5px; padding-bottom: 5px;"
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
                                    if !is_draggable {
                                        return;
                                    }
                                    drag_item.set(Some((kind, drag_id.clone())));
                                    if let Some(dt) = ev.data_transfer() {
                                        let _ = dt.set_data("text/plain", &drag_id);
                                        dt.set_effect_allowed("move");
                                    }
                                }
                                on:dragend=move |_| {
                                    drag_item.set(None);
                                    drop_target.set(None);
                                    drafts_drop_hover.set(false);
                                }
                                on:dragover=move |ev: web_sys::DragEvent| {
                                    let Some((src_kind, src_id)) = drag_item.get_untracked() else {
                                        return;
                                    };
                                    if src_id == over_id {
                                        return;
                                    }
                                    let valid = matches!(
                                        (src_kind, kind),
                                        (Kind::Page, Kind::Page)
                                            | (Kind::Page, Kind::Book)
                                            | (Kind::Book, Kind::Book)
                                            | (Kind::Book, Kind::Folder)
                                    );
                                    if !valid {
                                        return;
                                    }
                                    ev.prevent_default();
                                    let pos = if matches!(
                                        (src_kind, kind),
                                        (Kind::Page, Kind::Book) | (Kind::Book, Kind::Folder)
                                    ) {
                                        "inside"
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
                                    ev.prevent_default();
                                    let dragged = drag_item.get_untracked();
                                    let target = drop_target.get_untracked();
                                    drag_item.set(None);
                                    drop_target.set(None);
                                    drafts_drop_hover.set(false);
                                    let Some((src_kind, src_id)) = dragged else {
                                        return;
                                    };
                                    let pos = target
                                        .filter(|(dk, did, _)| *dk == kind && *did == drop_id)
                                        .map(|(_, _, p)| p)
                                        .unwrap_or(if matches!(
                                            (src_kind, kind),
                                            (Kind::Page, Kind::Book) | (Kind::Book, Kind::Folder)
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
                                <div style="display: flex; align-items: center; gap: 6px; min-width: 0; width: 100%;">
                                    {(kind != Kind::Page).then(|| view! {
                                        <button type="button" class="wb-tree-mini-btn" style="flex-shrink: 0;" aria-label=if collapsed { "Expand" } else { "Collapse" }
                                            aria-expanded=(!collapsed).to_string() on:click=toggle>
                                            <Icon kind=if collapsed { IconKind::ChevronRight } else { IconKind::ChevronDown } size=12 />
                                        </button>
                                    })}
                                    <span style="display: inline-flex; flex-shrink: 0;">
                                        <Icon kind=icon size=13 />
                                    </span>
                                    {if renaming {
                                        view! {
                                            <div style="display: flex; align-items: center; gap: 4px; flex: 1 1 auto; min-width: 0;">
                                                <input
                                                    class="wb-tree-input"
                                                    aria-label="Rename item"
                                                    autofocus=true
                                                    style="flex: 1 1 auto; min-width: 0; height: 24px; padding: 0 6px; font-size: 12.5px; border-radius: 5px;"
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
                                                    style="flex-shrink: 0;"
                                                    title="Save name (Enter)"
                                                    aria-label="Save name"
                                                    on:mousedown=move |ev| ev.prevent_default()
                                                    on:click=move |_| commit_save()
                                                >
                                                    <Icon kind=IconKind::Check size=12 />
                                                </button>
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    style="flex-shrink: 0;"
                                                    title="Cancel rename (Esc)"
                                                    aria-label="Cancel rename"
                                                    on:mousedown=move |ev| ev.prevent_default()
                                                    on:click=move |_| editing.set(None)
                                                >
                                                    <Icon kind=IconKind::X size=12 />
                                                </button>
                                            </div>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <button
                                                type="button"
                                                class="wb-tree-label"
                                                style="flex: 1 1 auto; min-width: 0; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;"
                                                title=format!("{} (double-click to rename)", name)
                                                on:click=open
                                                on:dblclick=double_click
                                            >
                                                {name.clone()}
                                            </button>
                                            {(kind != Kind::Page).then(|| view! {
                                                <span class="wb-tree-count" style="flex-shrink: 0;">{count}</span>
                                            })}
                                            <div class="wb-tree-row-actions" style="flex-shrink: 0;">
                                                {(kind != Kind::Page).then(|| {
                                                    let child = if kind == Kind::Folder { Kind::Book } else { Kind::Page };
                                                    view! {
                                                        <button type="button" class="wb-tree-mini-btn" title=add_title aria-label=add_title
                                                            on:click=move |_| dispatch.run(Action::Add(child, Some(add_id.clone())))><Icon kind=IconKind::Plus size=11 /></button>
                                                    }
                                                })}
                                                <button type="button" class="wb-tree-mini-btn" title="Rename" aria-label="Rename" on:click=rename><Icon kind=IconKind::Pencil size=11 /></button>
                                                <button type="button" class="wb-tree-mini-btn danger" title=delete_title aria-label=delete_title
                                                    on:click=move |_| dispatch.run(Action::Delete(kind, id.clone()))><Icon kind=IconKind::Trash2 size=11 /></button>
                                            </div>
                                        }.into_any()
                                    }}
                                </div>
                                {show_secondary_bar.then(|| view! {
                                    <div style="display: flex; align-items: center; gap: 4px; padding-left: 19px; padding-right: 4px;">
                                        {(options.len() > 1).then(|| view! {
                                            <select
                                                class="wb-tree-select"
                                                style="flex: 1 1 auto; min-width: 0; max-width: 100%; height: 22px; font-size: 11px;"
                                                title=move_title
                                                aria-label=move_title
                                                on:change=move |ev| dispatch.run(Action::Move(kind, move_id.clone(), event_target_value(&ev)))
                                            >
                                                {options.into_iter().map(|(value, label)| {
                                                    let current = parent.as_deref().unwrap_or_default() == value;
                                                    view! { <option value=value selected=current>{label}</option> }
                                                }).collect_view()}
                                            </select>
                                        })}
                                    </div>
                                })}
                            </div>
                        }
                    }).collect_view().into_any()
                })}
            </div>
            <div
                class="wb-sidebar-foot"
                style="display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 8px 10px; border-top: 1px solid var(--border); font-size: 11px; color: var(--text-muted, var(--secondary)); flex-shrink: 0;"
            >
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
                            class="btn quiet btn-sm"
                            style="padding: 2px 6px; font-size: 11px; height: auto; display: inline-flex; align-items: center; gap: 5px;"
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
                            class="btn quiet btn-sm"
                            style="padding: 2px 6px; font-size: 11px; height: auto; display: inline-flex; align-items: center; gap: 4px;"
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
