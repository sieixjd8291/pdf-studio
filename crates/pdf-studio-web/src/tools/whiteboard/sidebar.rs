//! Notebook-first Explorer Sidebar (LaTeX Studio-style folder & file tree).
//! Each file in the tree is an independent infinite whiteboard canvas.

use crate::icons::{Icon, IconKind};
use crate::storage::{next_uid, now_ms};
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{NotebookFolder, NotebookWorkspace, WhiteboardPage};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

#[component]
pub fn NotebookSidebar(
    notebook: RwSignal<NotebookWorkspace>,
    selected_ids: RwSignal<HashSet<String>>,
    sidebar_open: RwSignal<bool>,
    page_tombstones: StoredValue<HashMap<String, u64>>,
    persist_notebook: Arc<dyn Fn(&NotebookWorkspace) + Send + Sync>,
) -> impl IntoView {
    let search_query = RwSignal::new(String::new());
    let renaming_id = RwSignal::new(Option::<String>::None);
    let rename_is_folder = RwSignal::new(false);
    let rename_draft = RwSignal::new(String::new());

    let add_file_in_folder = {
        let persist = persist_notebook.clone();
        move |folder_id: Option<String>| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                let next_order = nb
                    .pages
                    .iter()
                    .filter(|p| p.folder_id == folder_id)
                    .map(|p| p.order)
                    .max()
                    .unwrap_or(-1)
                    + 1;
                let num = nb.pages.len() + 1;
                let id = next_uid("page");
                let mut page = WhiteboardPage::new(id.clone(), format!("Canvas {num}"), ts);
                page.folder_id = folder_id.clone();
                page.order = next_order;
                nb.pages.push(page);
                if let Some(fid) = &folder_id {
                    if let Some(f) = nb.folders.iter_mut().find(|x| &x.id == fid) {
                        f.collapsed = false;
                    }
                }
                nb.active_page_id = Some(id);
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let add_folder = {
        let persist = persist_notebook.clone();
        move |parent_id: Option<String>| {
            let mut updated = None;
            let mut new_id = String::new();
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                let next_order = nb
                    .folders
                    .iter()
                    .filter(|f| f.parent_id == parent_id)
                    .map(|f| f.order)
                    .max()
                    .unwrap_or(-1)
                    + 1;
                let num = nb.folders.len() + 1;
                let id = next_uid("fld");
                new_id = id.clone();
                nb.folders.push(NotebookFolder::new(
                    id,
                    format!("Folder {num}"),
                    parent_id,
                    next_order,
                    ts,
                ));
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            if let Some(nb) = updated {
                persist(&nb);
                let _ = rename_is_folder.try_set(true);
                let _ = rename_draft.try_set(
                    nb.folders
                        .iter()
                        .find(|f| f.id == new_id)
                        .map(|f| f.name.clone())
                        .unwrap_or_default(),
                );
                let _ = renaming_id.try_set(Some(new_id));
            }
        }
    };

    let commit_rename = {
        let persist = persist_notebook.clone();
        move || {
            let Some(id) = renaming_id.try_get_untracked().flatten() else {
                return;
            };
            let is_folder = rename_is_folder.try_get_untracked().unwrap_or(false);
            let next_name = rename_draft
                .try_get_untracked()
                .unwrap_or_default()
                .trim()
                .to_string();
            let _ = renaming_id.try_set(None);
            if next_name.is_empty() {
                return;
            }
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                if is_folder {
                    if let Some(f) = nb.folders.iter_mut().find(|x| x.id == id) {
                        f.name = next_name;
                        f.updated_at = ts;
                        nb.updated_at = ts;
                        updated = Some(nb.clone());
                    }
                } else if let Some(p) = nb.pages.iter_mut().find(|x| x.id == id) {
                    p.name = next_name;
                    p.updated_at = ts;
                    nb.updated_at = ts;
                    updated = Some(nb.clone());
                }
            });
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let delete_page = {
        let persist = persist_notebook.clone();
        move |pid: String| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                if nb.pages.len() <= 1 {
                    return;
                }
                let ts = now_ms();
                page_tombstones.update_value(|t| {
                    t.insert(pid.clone(), ts);
                });
                nb.pages.retain(|p| p.id != pid);
                if nb.active_page_id.as_deref() == Some(pid.as_str()) {
                    nb.active_page_id = nb.pages.first().map(|p| p.id.clone());
                }
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let delete_folder = {
        let persist = persist_notebook.clone();
        move |fid: String| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                page_tombstones.update_value(|t| {
                    t.insert(fid.clone(), ts);
                });
                // Move any child files/subfolders up to root so no notes are lost
                for p in &mut nb.pages {
                    if p.folder_id.as_deref() == Some(fid.as_str()) {
                        p.folder_id = None;
                        p.updated_at = ts;
                    }
                }
                for f in &mut nb.folders {
                    if f.parent_id.as_deref() == Some(fid.as_str()) {
                        f.parent_id = None;
                        f.updated_at = ts;
                    }
                }
                nb.folders.retain(|f| f.id != fid);
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let reorder_page = {
        let persist = persist_notebook.clone();
        move |pid: String, delta: i64| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                let Some(folder_id) = nb
                    .pages
                    .iter()
                    .find(|p| p.id == pid)
                    .map(|p| p.folder_id.clone())
                else {
                    return;
                };
                let mut sibling_ids: Vec<(String, i64)> = nb
                    .pages
                    .iter()
                    .filter(|p| p.folder_id == folder_id)
                    .map(|p| (p.id.clone(), p.order))
                    .collect();
                sibling_ids.sort_by_key(|(_, ord)| *ord);
                let Some(pos) = sibling_ids.iter().position(|(id, _)| id == &pid) else {
                    return;
                };
                let target = if delta < 0 {
                    if pos == 0 {
                        return;
                    }
                    pos - 1
                } else {
                    if pos + 1 >= sibling_ids.len() {
                        return;
                    }
                    pos + 1
                };
                sibling_ids.swap(pos, target);
                let ts = now_ms();
                for (idx, (sid, _)) in sibling_ids.into_iter().enumerate() {
                    if let Some(p) = nb.pages.iter_mut().find(|x| x.id == sid) {
                        p.order = idx as i64;
                        p.updated_at = ts;
                    }
                }
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let move_page_to_folder = {
        let persist = persist_notebook.clone();
        move |pid: String, target_folder: Option<String>| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                let next_order = nb
                    .pages
                    .iter()
                    .filter(|p| p.folder_id == target_folder)
                    .map(|p| p.order)
                    .max()
                    .unwrap_or(-1)
                    + 1;
                if let Some(p) = nb.pages.iter_mut().find(|x| x.id == pid) {
                    p.folder_id = target_folder.clone();
                    p.order = next_order;
                    p.updated_at = ts;
                }
                if let Some(fid) = &target_folder {
                    if let Some(f) = nb.folders.iter_mut().find(|x| &x.id == fid) {
                        f.collapsed = false;
                    }
                }
                nb.updated_at = ts;
                updated = Some(nb.clone());
            });
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let toggle_folder_collapsed = {
        let persist = persist_notebook.clone();
        move |fid: String| {
            let mut updated = None;
            let _ = notebook.try_update(|nb| {
                if let Some(f) = nb.folders.iter_mut().find(|x| x.id == fid) {
                    f.collapsed = !f.collapsed;
                    f.updated_at = now_ms();
                    updated = Some(nb.clone());
                }
            });
            if let Some(nb) = updated {
                persist(&nb);
            }
        }
    };

    let add_root_file = add_file_in_folder.clone();
    let add_root_folder = add_folder.clone();

    view! {
        <aside class="wb-sidebar" aria-label="Notebook Explorer">
            <div class="wb-sidebar-head">
                <div class="wb-sidebar-title">
                    <Icon kind=IconKind::BookOpen size=15 />
                    <span>"Notebook"</span>
                </div>
                <div class="wb-sidebar-actions">
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="New Whiteboard File"
                        aria-label="New Whiteboard File"
                        on:click=move |_| add_root_file(None)
                    >
                        <Icon kind=IconKind::Plus size=14 />
                    </button>
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="New Folder"
                        aria-label="New Folder"
                        on:click=move |_| add_root_folder(None)
                    >
                        <Icon kind=IconKind::FolderPlus size=14 />
                    </button>
                    <button
                        type="button"
                        class="wb-icon-btn"
                        title="Collapse Notebook Sidebar (Ctrl+B)"
                        aria-label="Collapse Notebook Sidebar"
                        on:click=move |_| {
                            let _ = sidebar_open.try_set(false);
                        }
                    >
                        <Icon kind=IconKind::PanelLeft size=14 />
                    </button>
                </div>
            </div>

            <div class="wb-sidebar-search">
                <div class="wb-search-wrap">
                    <Icon kind=IconKind::Search size=13 />
                    <input
                        type="text"
                        placeholder="Search files & folders..."
                        prop:value=move || search_query.get()
                        on:input=move |ev| {
                            let _ = search_query.try_set(event_target_value(&ev));
                        }
                    />
                </div>
            </div>

            <div class="wb-tree">
                {move || {
                    let nb = notebook.get();
                    let query = search_query.get().trim().to_ascii_lowercase();
                    let active_id = nb.active_page_id.clone();
                    let page_count = nb.pages.len();
                    let all_folders = nb.folders.clone();
                    let mut sorted_folders = nb.folders.clone();
                    sorted_folders.sort_by(|a, b| a.order.cmp(&b.order).then(a.name.cmp(&b.name)));

                    let mut sorted_pages = nb.pages.clone();
                    sorted_pages.sort_by(|a, b| a.order.cmp(&b.order).then(a.name.cmp(&b.name)));

                    let render_file_row = {
                        let commit_ren = commit_rename.clone();
                        let del_pg = delete_page.clone();
                        let reord = reorder_page.clone();
                        let move_pg = move_page_to_folder.clone();
                        let folders_opts = all_folders.clone();
                        let active_id = active_id.clone();
                        move |p: WhiteboardPage, indent_px: u32| {
                            let pid = p.id.clone();
                            let pid_sel = p.id.clone();
                            let pid_ren = p.id.clone();
                            let pid_up = p.id.clone();
                            let pid_dn = p.id.clone();
                            let pid_mv = p.id.clone();
                            let pid_del = p.id.clone();
                            let pname = p.name.clone();
                            let pname_ren = p.name.clone();
                            let curr_folder = p.folder_id.clone().unwrap_or_default();
                            let el_count = p.elements.len();
                            let is_active = active_id.as_deref() == Some(pid.as_str());
                            let is_renaming = renaming_id.get().as_deref() == Some(pid.as_str())
                                && !rename_is_folder.get();

                            let commit_blur = commit_ren.clone();
                            let reord_up = reord.clone();
                            let reord_dn = reord.clone();
                            let mv_fn = move_pg.clone();
                            let del_fn = del_pg.clone();
                            let f_opts = folders_opts.clone();

                            view! {
                                <div
                                    class=if is_active { "wb-tree-row active" } else { "wb-tree-row" }
                                    style:padding-left=format!("{}px", 6 + indent_px)
                                >
                                    <Icon kind=IconKind::FileText size=13 />
                                    {if is_renaming {
                                        view! {
                                            <input
                                                type="text"
                                                class="wb-tree-input"
                                                autofocus=true
                                                prop:value=move || rename_draft.get()
                                                on:input=move |ev| {
                                                    let _ = rename_draft.try_set(event_target_value(&ev));
                                                }
                                                on:blur=move |_| commit_blur()
                                                on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                    if ev.key() == "Enter" || ev.key() == "Escape" {
                                                        if let Some(el) = ev.target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                                                            let _ = el.blur();
                                                        }
                                                    }
                                                }
                                            />
                                        }.into_any()
                                    } else {
                                        let pid_dbl = pid_ren.clone();
                                        let pname_dbl = pname_ren.clone();
                                        view! {
                                            <button
                                                type="button"
                                                class="wb-tree-label"
                                                title=pname.clone()
                                                on:click=move |_| {
                                                    let _ = notebook.try_update(|nb_m| {
                                                        nb_m.active_page_id = Some(pid_sel.clone());
                                                    });
                                                    let _ = selected_ids.try_set(HashSet::new());
                                                }
                                                on:dblclick=move |_| {
                                                    let _ = rename_is_folder.try_set(false);
                                                    let _ = rename_draft.try_set(pname_dbl.clone());
                                                    let _ = renaming_id.try_set(Some(pid_dbl.clone()));
                                                }
                                            >
                                                {pname.clone()}
                                            </button>
                                            {(el_count > 0).then(|| view! {
                                                <span class="wb-tree-count">{el_count}</span>
                                            })}
                                            <div class="wb-tree-row-actions">
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Move up"
                                                    on:click=move |_| reord_up(pid_up.clone(), -1)
                                                ><Icon kind=IconKind::ChevronUp size=11 /></button>
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Move down"
                                                    on:click=move |_| reord_dn(pid_dn.clone(), 1)
                                                ><Icon kind=IconKind::ChevronDown size=11 /></button>
                                                {(!f_opts.is_empty()).then(|| {
                                                    let curr_f = curr_folder.clone();
                                                    let mv = mv_fn.clone();
                                                    view! {
                                                        <select
                                                            class="wb-tree-select"
                                                            title="Move to folder"
                                                            prop:value=curr_f
                                                            on:change=move |ev| {
                                                                let val = event_target_value(&ev);
                                                                let target = if val.is_empty() { None } else { Some(val) };
                                                                mv(pid_mv.clone(), target);
                                                            }
                                                        >
                                                            <option value="">"Root"</option>
                                                            {f_opts.into_iter().map(|fo| {
                                                                let id_val = fo.id.clone();
                                                                view! { <option value=id_val>{fo.name}</option> }
                                                            }).collect_view()}
                                                        </select>
                                                    }
                                                })}
                                                <button
                                                    type="button"
                                                    class="wb-tree-mini-btn"
                                                    title="Rename file"
                                                    on:click=move |_| {
                                                        let _ = rename_is_folder.try_set(false);
                                                        let _ = rename_draft.try_set(pname_ren.clone());
                                                        let _ = renaming_id.try_set(Some(pid_ren.clone()));
                                                    }
                                                ><Icon kind=IconKind::Pencil size=11 /></button>
                                                {(page_count > 1).then(|| view! {
                                                    <button
                                                        type="button"
                                                        class="wb-tree-mini-btn danger"
                                                        title="Delete file"
                                                        on:click=move |_| del_fn(pid_del.clone())
                                                    ><Icon kind=IconKind::Trash2 size=11 /></button>
                                                })}
                                            </div>
                                        }.into_any()
                                    }}
                                </div>
                            }
                        }
                    };

                    let mut items = Vec::new();

                    // Folders and their files
                    for folder in sorted_folders {
                        let fid = folder.id.clone();
                        let fname = folder.name.clone();
                        let child_pages: Vec<WhiteboardPage> = sorted_pages
                            .iter()
                            .filter(|p| p.folder_id.as_deref() == Some(fid.as_str()))
                            .filter(|p| {
                                query.is_empty()
                                    || p.name.to_ascii_lowercase().contains(&query)
                                    || fname.to_ascii_lowercase().contains(&query)
                            })
                            .cloned()
                            .collect();

                        if !query.is_empty()
                            && !fname.to_ascii_lowercase().contains(&query)
                            && child_pages.is_empty()
                        {
                            continue;
                        }

                        let fid_tog = fid.clone();
                        let fid_add = fid.clone();
                        let fid_ren = fid.clone();
                        let fid_del = fid.clone();
                        let fname_ren = fname.clone();
                        let is_collapsed = folder.collapsed && query.is_empty();
                        let is_renaming = renaming_id.get().as_deref() == Some(fid.as_str())
                            && rename_is_folder.get();
                        let tog_fn = toggle_folder_collapsed.clone();
                        let add_in_f = add_file_in_folder.clone();
                        let del_f = delete_folder.clone();
                        let commit_blur = commit_rename.clone();

                        items.push(view! {
                            <div class="wb-tree-row">
                                <button
                                    type="button"
                                    class="wb-tree-mini-btn"
                                    title=if is_collapsed { "Expand folder" } else { "Collapse folder" }
                                    on:click=move |_| tog_fn(fid_tog.clone())
                                >
                                    <Icon
                                        kind=if is_collapsed { IconKind::ChevronRight } else { IconKind::ChevronDown }
                                        size=12
                                    />
                                </button>
                                <Icon
                                    kind=if is_collapsed { IconKind::Folder } else { IconKind::FolderOpen }
                                    size=14
                                />
                                {if is_renaming {
                                    view! {
                                        <input
                                            type="text"
                                            class="wb-tree-input"
                                            autofocus=true
                                            prop:value=move || rename_draft.get()
                                            on:input=move |ev| {
                                                let _ = rename_draft.try_set(event_target_value(&ev));
                                            }
                                            on:blur=move |_| commit_blur()
                                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                if ev.key() == "Enter" || ev.key() == "Escape" {
                                                    if let Some(el) = ev.target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                                                        let _ = el.blur();
                                                    }
                                                }
                                            }
                                        />
                                    }.into_any()
                                } else {
                                    let fid_dbl = fid_ren.clone();
                                    let fname_dbl = fname_ren.clone();
                                    let tog2 = toggle_folder_collapsed.clone();
                                    let fid_click = fid.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class="wb-tree-label"
                                            title=fname.clone()
                                            on:click=move |_| tog2(fid_click.clone())
                                            on:dblclick=move |_| {
                                                let _ = rename_is_folder.try_set(true);
                                                let _ = rename_draft.try_set(fname_dbl.clone());
                                                let _ = renaming_id.try_set(Some(fid_dbl.clone()));
                                            }
                                        >{fname.clone()}</button>
                                        <span class="wb-tree-count">{child_pages.len()}</span>
                                        <div class="wb-tree-row-actions">
                                            <button
                                                type="button"
                                                class="wb-tree-mini-btn"
                                                title="New canvas in folder"
                                                on:click=move |_| add_in_f(Some(fid_add.clone()))
                                            ><Icon kind=IconKind::Plus size=11 /></button>
                                            <button
                                                type="button"
                                                class="wb-tree-mini-btn"
                                                title="Rename folder"
                                                on:click=move |_| {
                                                    let _ = rename_is_folder.try_set(true);
                                                    let _ = rename_draft.try_set(fname_ren.clone());
                                                    let _ = renaming_id.try_set(Some(fid_ren.clone()));
                                                }
                                            ><Icon kind=IconKind::Pencil size=11 /></button>
                                            <button
                                                type="button"
                                                class="wb-tree-mini-btn danger"
                                                title="Delete folder (keeps files at root)"
                                                on:click=move |_| del_f(fid_del.clone())
                                            ><Icon kind=IconKind::Trash2 size=11 /></button>
                                        </div>
                                    }.into_any()
                                }}
                            </div>
                        }.into_any());

                        if !is_collapsed {
                            for p in child_pages {
                                items.push(render_file_row(p, 16).into_any());
                            }
                        }
                    }

                    // Root-level whiteboard files
                    for p in sorted_pages
                        .into_iter()
                        .filter(|p| p.folder_id.is_none())
                        .filter(|p| query.is_empty() || p.name.to_ascii_lowercase().contains(&query))
                    {
                        items.push(render_file_row(p, 0).into_any());
                    }

                    if items.is_empty() {
                        view! {
                            <div class="wb-tree-empty">"No matching files or folders."</div>
                        }.into_any()
                    } else {
                        items.into_view().into_any()
                    }
                }}
            </div>
        </aside>
    }
}
