//! Pure-Rust Excalidraw-first + tldraw-ergonomic Infinite Whiteboard & Notebook UI.

pub mod export;
pub mod geometry;
pub mod history;
pub mod renderer;

use crate::components::toast::use_toast;
use crate::icons::{Icon, IconKind};
use crate::storage::{
    load_local_notebook, next_uid, now_ms, save_local_notebook,
};
use crate::supabase::{
    enqueue_cloud_notebook_save, load_cloud_notebook, use_auth,
};
use crate::theme::{get_stored_theme, resolve_theme, THEME_EVENT};
use export::{
    export_notebook_to_pdf_bytes, export_page_png_data_url, export_page_to_svg,
    trigger_download_bytes, trigger_download_data_url,
};
use geometry::{
    apply_resize_to_element, elements_in_marquee, fit_camera_to_page, hit_test_handle,
    hit_test_page, normalize_element_bounds, screen_to_world, selection_bounds, snap_coord,
    world_to_screen, ResizeHandle,
};
use history::HistoryStack;
use leptos::prelude::*;
use pdf_studio_core::whiteboard::{
    export_page_to_excalidraw_json, import_notebook_or_excalidraw_json, merge_notebooks,
    ArrowRouting, Arrowhead, ElementKind, ElementStyle, FillStyle, FontFamily, NotebookWorkspace,
    StrokeStyle, TextAlign, WhiteboardElement, WhiteboardPage, WhiteboardTool,
};
use renderer::{preload_whiteboard_image, render_page_to_canvas, RenderOverlay};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, HtmlElement, HtmlInputElement};

#[derive(Clone)]
enum DragAction {
    None,
    Pan {
        start_sx: f64,
        start_sy: f64,
        orig_cx: f64,
        orig_cy: f64,
    },
    Create {
        element_id: String,
        start_wx: f64,
        start_wy: f64,
    },
    Move {
        start_wx: f64,
        start_wy: f64,
        originals: Vec<(String, f64, f64)>,
    },
    Resize {
        handle: ResizeHandle,
        start_wx: f64,
        start_wy: f64,
        originals: Vec<WhiteboardElement>,
    },
    Rotate {
        cx: f64,
        cy: f64,
        start_angle: f64,
        originals: Vec<(String, f64)>,
    },
    Marquee {
        start_wx: f64,
        start_wy: f64,
        curr_wx: f64,
        curr_wy: f64,
    },
    Erase,
}

#[derive(Clone)]
struct TextEditState {
    element_id: String,
    text: String,
    screen_x: f64,
    screen_y: f64,
    width: f64,
    height: f64,
    font_size: f64,
    font_family: FontFamily,
    align: TextAlign,
    color: String,
}

const STROKE_SWATCHES: [&str; 7] = [
    "#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00", "#7048e8", "#0c8599",
];

const FILL_SWATCHES: [&str; 7] = [
    "transparent",
    "#ffc9c9",
    "#b2f2bb",
    "#a5d8ff",
    "#ffec99",
    "#d0bfff",
    "#e9ecef",
];

fn is_input_focused() -> bool {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(active) = doc.active_element() else {
        return false;
    };
    let tag = active.tag_name().to_ascii_uppercase();
    if matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
        return true;
    }
    active
        .dyn_ref::<HtmlElement>()
        .map(|el| el.is_content_editable())
        .unwrap_or(false)
}

fn expand_group_selection(page: &WhiteboardPage, ids: &mut HashSet<String>) {
    let mut group_set: HashSet<String> = HashSet::new();
    for el in &page.elements {
        if ids.contains(&el.id) {
            for g in &el.group_ids {
                group_set.insert(g.clone());
            }
        }
    }
    if group_set.is_empty() {
        return;
    }
    for el in &page.elements {
        if el.group_ids.iter().any(|g| group_set.contains(g)) {
            ids.insert(el.id.clone());
        }
    }
}

#[component]
pub fn WhiteboardView() -> impl IntoView {
    let toast = use_toast();
    let auth = use_auth();

    let initial_nb = load_local_notebook();
    let notebook = RwSignal::new(initial_nb);
    let active_tool = RwSignal::new(WhiteboardTool::Select);
    let selected_ids = RwSignal::new(HashSet::<String>::new());
    let default_style = RwSignal::new(ElementStyle::default());
    let default_routing = RwSignal::new(ArrowRouting::Straight);
    let default_end_head = RwSignal::new(Arrowhead::Arrow);
    let default_font_size = RwSignal::new(22.0f64);
    let default_font_family = RwSignal::new(FontFamily::Hand);
    let default_text_align = RwSignal::new(TextAlign::Left);
    let is_dark = RwSignal::new(resolve_theme(get_stored_theme()) == "dark");
    let space_down = RwSignal::new(false);
    let show_export_menu = RwSignal::new(false);
    let editing_text = RwSignal::new(Option::<TextEditState>::None);
    let renaming_page_id = RwSignal::new(Option::<String>::None);
    let rename_draft = RwSignal::new(String::new());
    let render_tick = RwSignal::new(0u64);
    let history_version = RwSignal::new(0u64);

    let history_map: Rc<RefCell<HashMap<String, HistoryStack>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let clipboard: Rc<RefCell<Vec<WhiteboardElement>>> = Rc::new(RefCell::new(Vec::new()));
    let drag_state: Rc<RefCell<DragAction>> = Rc::new(RefCell::new(DragAction::None));
    let raf_pending: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
    let page_tombstones: Rc<RefCell<HashMap<String, u64>>> = Rc::new(RefCell::new(HashMap::new()));

    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let container_ref = NodeRef::<leptos::html::Div>::new();
    let image_input_ref = NodeRef::<leptos::html::Input>::new();
    let json_input_ref = NodeRef::<leptos::html::Input>::new();
    let text_editor_ref = NodeRef::<leptos::html::Textarea>::new();

    // Persist locally and enqueue cloud sync when signed in
    let persist_notebook = {
        let tombstones_rc = page_tombstones.clone();
        move |nb: &NotebookWorkspace| {
            save_local_notebook(nb);
            if let Some(u) = auth.user.try_get_untracked().flatten() {
                let tombs = tombstones_rc.borrow().clone();
                enqueue_cloud_notebook_save(u.uid, nb.clone(), tombs);
            }
        }
    };

    // Cloud notebook load when authenticated
    {
        let tombstones_rc = page_tombstones.clone();
        Effect::new(move |_| {
            let Some(u) = auth.user.get() else {
                return;
            };
            let uid = u.uid.clone();
            let tombs = tombstones_rc.borrow().clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Some((cloud_nb, mut cloud_tombs)) = load_cloud_notebook(&uid).await {
                    for (k, v) in tombs {
                        cloud_tombs
                            .entry(k)
                            .and_modify(|e| {
                                if v > *e {
                                    *e = v;
                                }
                            })
                            .or_insert(v);
                    }
                    let _ = notebook.try_update(|local| {
                        let merged = merge_notebooks(local, &cloud_nb, &cloud_tombs);
                        save_local_notebook(&merged);
                        *local = merged;
                    });
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                }
            });
        });
    }

    // Schedule dirty-redraw on requestAnimationFrame (interactive canvas only)
    let schedule_redraw = {
        let raf_flag = raf_pending.clone();
        let drag_rc = drag_state.clone();
        move || {
            if *raf_flag.borrow() {
                return;
            }
            *raf_flag.borrow_mut() = true;
            let flag_inner = raf_flag.clone();
            let drag_inner = drag_rc.clone();
            if let Some(win) = web_sys::window() {
                let cb = Closure::once(move || {
                    *flag_inner.borrow_mut() = false;
                    let Some(canvas) = canvas_ref.get_untracked() else {
                        return;
                    };
                    let Some(container) = container_ref.get_untracked() else {
                        return;
                    };
                    let rect = container.get_bounding_client_rect();
                    let css_w = rect.width().max(1.0);
                    let css_h = rect.height().max(1.0);
                    let dpr = web_sys::window()
                        .map(|w| w.device_pixel_ratio().clamp(1.0, 2.5))
                        .unwrap_or(1.0);

                    let Some(nb) = notebook.try_get_untracked() else {
                        return;
                    };
                    let Some(page) = nb.active_page() else {
                        return;
                    };
                    let sel = selected_ids.try_get_untracked().unwrap_or_default();
                    let dark = is_dark.try_get_untracked().unwrap_or(false);
                    let edit_id = editing_text
                        .try_get_untracked()
                        .flatten()
                        .map(|e| e.element_id);
                    let marquee = match &*drag_inner.borrow() {
                        DragAction::Marquee {
                            start_wx,
                            start_wy,
                            curr_wx,
                            curr_wy,
                        } => Some((*start_wx, *start_wy, *curr_wx, *curr_wy)),
                        _ => None,
                    };

                    let canvas_el: &HtmlCanvasElement = &canvas;
                    let overlay = RenderOverlay {
                        selected_ids: &sel,
                        marquee,
                        editing_text_id: edit_id.as_deref(),
                        is_dark: dark,
                        on_image_loaded: None,
                    };
                    render_page_to_canvas(canvas_el, page, css_w, css_h, dpr, &overlay);
                });
                let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
                cb.forget();
            }
        }
    };

    // Reactive redraw trigger whenever signals change
    {
        let redraw = schedule_redraw.clone();
        Effect::new(move |_| {
            let _ = notebook.get();
            let _ = selected_ids.get();
            let _ = is_dark.get();
            let _ = editing_text.get();
            let _ = render_tick.get();
            redraw();
        });
    }

    // Push undo snapshot for the active page
    let push_history = {
        let hist_rc = history_map.clone();
        move || {
            if let Some(nb) = notebook.try_get_untracked() {
                if let Some(page) = nb.active_page() {
                    let mut map = hist_rc.borrow_mut();
                    map.entry(page.id.clone())
                        .or_default()
                        .push(page.elements.clone());
                    let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                }
            }
        }
    };

    let do_undo = {
        let hist_rc = history_map.clone();
        let persist = persist_notebook.clone();
        move || {
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let mut map = hist_rc.borrow_mut();
                    if let Some(prev) = map
                        .entry(page.id.clone())
                        .or_default()
                        .undo(page.elements.clone())
                    {
                        page.elements = prev;
                        page.updated_at = now_ms();
                        nb.updated_at = page.updated_at;
                        updated_nb = Some(nb.clone());
                    }
                }
            });
            if let Some(nb) = updated_nb {
                let _ = selected_ids.try_set(HashSet::new());
                let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                persist(&nb);
            }
        }
    };

    let do_redo = {
        let hist_rc = history_map.clone();
        let persist = persist_notebook.clone();
        move || {
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let mut map = hist_rc.borrow_mut();
                    if let Some(next) = map
                        .entry(page.id.clone())
                        .or_default()
                        .redo(page.elements.clone())
                    {
                        page.elements = next;
                        page.updated_at = now_ms();
                        nb.updated_at = page.updated_at;
                        updated_nb = Some(nb.clone());
                    }
                }
            });
            if let Some(nb) = updated_nb {
                let _ = selected_ids.try_set(HashSet::new());
                let _ = history_version.try_update(|v| *v = v.wrapping_add(1));
                persist(&nb);
            }
        }
    };

    let delete_selected = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    page.elements.retain(|el| el.locked || !sel.contains(&el.id));
                    page.updated_at = now_ms();
                    nb.updated_at = page.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let duplicate_selected = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move || {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut new_sel = HashSet::new();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let mut max_z = page
                        .elements
                        .iter()
                        .map(|e| e.z_index)
                        .max()
                        .unwrap_or(0);
                    let mut clones = Vec::new();
                    let ts = now_ms();
                    for el in &page.elements {
                        if sel.contains(&el.id) {
                            max_z += 1;
                            let mut c = el.clone();
                            c.id = next_uid("el");
                            c.x += 20.0;
                            c.y += 20.0;
                            c.z_index = max_z;
                            c.locked = false;
                            c.updated_at = ts;
                            new_sel.insert(c.id.clone());
                            clones.push(c);
                        }
                    }
                    page.elements.extend(clones);
                    page.updated_at = ts;
                    nb.updated_at = ts;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = selected_ids.try_set(new_sel);
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    // Commit inline text editor
    let commit_text_edit = {
        let persist = persist_notebook.clone();
        move || {
            let Some(ed) = editing_text.try_get_untracked().flatten() else {
                return;
            };
            let trimmed = ed.text.trim_end().to_string();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    if trimmed.is_empty() {
                        page.elements.retain(|e| e.id != ed.element_id);
                    } else if let Some(el) =
                        page.elements.iter_mut().find(|e| e.id == ed.element_id)
                    {
                        let lines: Vec<&str> = trimmed.split('\n').collect();
                        let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
                        el.width = ((max_chars as f64) * ed.font_size * 0.62).max(60.0);
                        el.height = ((lines.len() as f64) * ed.font_size * 1.35).max(28.0);
                        if let ElementKind::Text { text, .. } = &mut el.kind {
                            *text = trimmed;
                        }
                        el.updated_at = now_ms();
                    }
                    page.updated_at = now_ms();
                    nb.updated_at = page.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            let _ = editing_text.try_set(None);
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    // Window listeners: theme sync, resize redraw, keyboard shortcuts (with cleanup!)
    {
        let redraw_res = schedule_redraw.clone();
        let undo_kb = do_undo.clone();
        let redo_kb = do_redo.clone();
        let del_kb = delete_selected.clone();
        let dup_kb = duplicate_selected.clone();
        let push_kb = push_history.clone();
        let persist_kb = persist_notebook.clone();
        let clip_kb = clipboard.clone();

        if let Some(win) = web_sys::window() {
            let on_theme = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                let _ = is_dark.try_set(resolve_theme(get_stored_theme()) == "dark");
            });
            let _ = win.add_event_listener_with_callback(
                THEME_EVENT,
                on_theme.as_ref().unchecked_ref(),
            );

            let on_resize = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                redraw_res();
            });
            let _ = win.add_event_listener_with_callback(
                "resize",
                on_resize.as_ref().unchecked_ref(),
            );

            let on_keydown = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if is_input_focused() {
                        return;
                    }
                    let key = ev.key();
                    let lower = key.to_ascii_lowercase();
                    let ctrl = ev.ctrl_key() || ev.meta_key();
                    let shift = ev.shift_key();

                    if key == " " {
                        ev.prevent_default();
                        let _ = space_down.try_set(true);
                        return;
                    }
                    if key == "Escape" {
                        let _ = selected_ids.try_set(HashSet::new());
                        let _ = active_tool.try_set(WhiteboardTool::Select);
                        let _ = show_export_menu.try_set(false);
                        return;
                    }

                    if ctrl {
                        match lower.as_str() {
                            "z" if shift => {
                                ev.prevent_default();
                                redo_kb();
                            }
                            "z" => {
                                ev.prevent_default();
                                undo_kb();
                            }
                            "y" => {
                                ev.prevent_default();
                                redo_kb();
                            }
                            "d" => {
                                ev.prevent_default();
                                dup_kb();
                            }
                            "c" => {
                                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                                if !sel.is_empty() {
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(page) = nb.active_page() {
                                            let copied: Vec<WhiteboardElement> = page
                                                .elements
                                                .iter()
                                                .filter(|e| sel.contains(&e.id))
                                                .cloned()
                                                .collect();
                                            *clip_kb.borrow_mut() = copied;
                                        }
                                    }
                                }
                            }
                            "v" => {
                                let items = clip_kb.borrow().clone();
                                if !items.is_empty() {
                                    ev.prevent_default();
                                    push_kb();
                                    let mut new_sel = HashSet::new();
                                    let mut updated_nb = None;
                                    let _ = notebook.try_update(|nb| {
                                        if let Some(page) = nb.active_page_mut() {
                                            let mut max_z = page
                                                .elements
                                                .iter()
                                                .map(|e| e.z_index)
                                                .max()
                                                .unwrap_or(0);
                                            let ts = now_ms();
                                            for mut item in items {
                                                max_z += 1;
                                                item.id = next_uid("el");
                                                item.x += 24.0;
                                                item.y += 24.0;
                                                item.z_index = max_z;
                                                item.locked = false;
                                                item.updated_at = ts;
                                                new_sel.insert(item.id.clone());
                                                page.elements.push(item);
                                            }
                                            page.updated_at = ts;
                                            nb.updated_at = ts;
                                            updated_nb = Some(nb.clone());
                                        }
                                    });
                                    let _ = selected_ids.try_set(new_sel);
                                    if let Some(nb) = updated_nb {
                                        persist_kb(&nb);
                                    }
                                }
                            }
                            "a" => {
                                ev.prevent_default();
                                if let Some(nb) = notebook.try_get_untracked() {
                                    if let Some(page) = nb.active_page() {
                                        let all: HashSet<String> =
                                            page.elements.iter().map(|e| e.id.clone()).collect();
                                        let _ = selected_ids.try_set(all);
                                    }
                                }
                            }
                            "0" => {
                                ev.prevent_default();
                                let _ = notebook.try_update(|nb| {
                                    if let Some(page) = nb.active_page_mut() {
                                        page.camera.zoom = 1.0;
                                        page.camera.x = 0.0;
                                        page.camera.y = 0.0;
                                    }
                                });
                            }
                            _ => {}
                        }
                        return;
                    }

                    match lower.as_str() {
                        "v" => {
                            let _ = active_tool.try_set(WhiteboardTool::Select);
                        }
                        "h" => {
                            let _ = active_tool.try_set(WhiteboardTool::Hand);
                        }
                        "r" => {
                            let _ = active_tool.try_set(WhiteboardTool::Rectangle);
                        }
                        "d" => {
                            let _ = active_tool.try_set(WhiteboardTool::Diamond);
                        }
                        "o" => {
                            let _ = active_tool.try_set(WhiteboardTool::Ellipse);
                        }
                        "a" => {
                            let _ = active_tool.try_set(WhiteboardTool::Arrow);
                        }
                        "l" => {
                            let _ = active_tool.try_set(WhiteboardTool::Line);
                        }
                        "p" => {
                            let _ = active_tool.try_set(WhiteboardTool::Pencil);
                        }
                        "t" => {
                            let _ = active_tool.try_set(WhiteboardTool::Text);
                        }
                        "e" => {
                            let _ = active_tool.try_set(WhiteboardTool::Eraser);
                        }
                        "backspace" | "delete" => {
                            ev.prevent_default();
                            del_kb();
                        }
                        "arrowup" | "arrowdown" | "arrowleft" | "arrowright" => {
                            let sel = selected_ids.try_get_untracked().unwrap_or_default();
                            if !sel.is_empty() {
                                ev.prevent_default();
                                let step = if shift { 10.0 } else { 1.0 };
                                let (dx, dy) = match lower.as_str() {
                                    "arrowup" => (0.0, -step),
                                    "arrowdown" => (0.0, step),
                                    "arrowleft" => (-step, 0.0),
                                    _ => (step, 0.0),
                                };
                                push_kb();
                                let mut updated_nb = None;
                                let _ = notebook.try_update(|nb| {
                                    if let Some(page) = nb.active_page_mut() {
                                        let ts = now_ms();
                                        for el in &mut page.elements {
                                            if sel.contains(&el.id) && !el.locked {
                                                el.x += dx;
                                                el.y += dy;
                                                el.updated_at = ts;
                                            }
                                        }
                                        page.updated_at = ts;
                                        nb.updated_at = ts;
                                        updated_nb = Some(nb.clone());
                                    }
                                });
                                if let Some(nb) = updated_nb {
                                    persist_kb(&nb);
                                }
                            }
                        }
                        _ => {}
                    }
                },
            );
            let _ = win.add_event_listener_with_callback(
                "keydown",
                on_keydown.as_ref().unchecked_ref(),
            );

            let on_keyup = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if ev.key() == " " {
                        let _ = space_down.try_set(false);
                    }
                },
            );
            let _ = win.add_event_listener_with_callback(
                "keyup",
                on_keyup.as_ref().unchecked_ref(),
            );

            on_cleanup(move || {
                if let Some(w) = web_sys::window() {
                    let _ = w.remove_event_listener_with_callback(
                        THEME_EVENT,
                        on_theme.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "resize",
                        on_resize.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "keydown",
                        on_keydown.as_ref().unchecked_ref(),
                    );
                    let _ = w.remove_event_listener_with_callback(
                        "keyup",
                        on_keyup.as_ref().unchecked_ref(),
                    );
                }
            });
        }
    }

    // Helper: mutate selected elements' style or properties
    let update_selected_elements = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move |mutator: Rc<dyn Fn(&mut WhiteboardElement)>| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(page) = nb.active_page_mut() {
                    let ts = now_ms();
                    for el in &mut page.elements {
                        if sel.contains(&el.id) && !el.locked {
                            mutator(el);
                            el.updated_at = ts;
                        }
                    }
                    page.updated_at = ts;
                    nb.updated_at = ts;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    // Canvas pointer down
    let on_pointer_down = {
        let drag_rc = drag_state.clone();
        let push = push_history.clone();
        let commit_txt = commit_text_edit.clone();
        move |ev: web_sys::PointerEvent| {
            let _ = show_export_menu.try_set(false);
            if editing_text.try_get_untracked().flatten().is_some() {
                commit_txt();
            }
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let _ = canvas.set_pointer_capture(ev.pointer_id());
            let rect = canvas.get_bounding_client_rect();
            let sx = ev.client_x() as f64 - rect.left();
            let sy = ev.client_y() as f64 - rect.top();

            let Some(nb) = notebook.try_get_untracked() else {
                return;
            };
            let Some(page) = nb.active_page() else {
                return;
            };
            let (raw_wx, raw_wy) = screen_to_world(&page.camera, sx, sy);
            let wx = snap_coord(raw_wx, page.snap_to_grid, page.grid_size);
            let wy = snap_coord(raw_wy, page.snap_to_grid, page.grid_size);

            let tool = active_tool.try_get_untracked().unwrap_or_default();
            let is_pan = tool == WhiteboardTool::Hand
                || ev.button() == 1
                || space_down.try_get_untracked().unwrap_or(false);

            if is_pan {
                *drag_rc.borrow_mut() = DragAction::Pan {
                    start_sx: sx,
                    start_sy: sy,
                    orig_cx: page.camera.x,
                    orig_cy: page.camera.y,
                };
                return;
            }

            if tool == WhiteboardTool::Eraser {
                push();
                *drag_rc.borrow_mut() = DragAction::Erase;
                if let Some(hit) = hit_test_page(page, raw_wx, raw_wy) {
                    if !hit.locked {
                        let hid = hit.id.clone();
                        let _ = notebook.try_update(|nb_mut| {
                            if let Some(p) = nb_mut.active_page_mut() {
                                p.elements.retain(|e| e.id != hid);
                            }
                        });
                    }
                }
                return;
            }

            if tool == WhiteboardTool::Text {
                push();
                let id = next_uid("txt");
                let fs = default_font_size.try_get_untracked().unwrap_or(22.0);
                let ff = default_font_family.try_get_untracked().unwrap_or_default();
                let align = default_text_align.try_get_untracked().unwrap_or_default();
                let style = default_style.try_get_untracked().unwrap_or_default();
                let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                let ts = now_ms();
                let el = WhiteboardElement {
                    id: id.clone(),
                    x: wx,
                    y: wy,
                    width: 180.0,
                    height: fs * 1.4,
                    angle: 0.0,
                    seed: (ts as u32) ^ 0x5A17,
                    style: style.clone(),
                    kind: ElementKind::Text {
                        text: String::new(),
                        font_size: fs,
                        font_family: ff,
                        align,
                    },
                    group_ids: Vec::new(),
                    locked: false,
                    z_index: max_z + 1,
                    updated_at: ts,
                };
                let _ = notebook.try_update(|nb_mut| {
                    if let Some(p) = nb_mut.active_page_mut() {
                        p.elements.push(el);
                    }
                });
                let (esx, esy) = world_to_screen(&page.camera, wx, wy);
                let _ = editing_text.try_set(Some(TextEditState {
                    element_id: id,
                    text: String::new(),
                    screen_x: esx,
                    screen_y: esy,
                    width: 220.0,
                    height: fs * 1.8 * page.camera.zoom,
                    font_size: fs * page.camera.zoom,
                    font_family: ff,
                    align,
                    color: renderer::resolve_theme_stroke(
                        &style.stroke_color,
                        is_dark.try_get_untracked().unwrap_or(false),
                    ),
                }));
                let _ = active_tool.try_set(WhiteboardTool::Select);
                return;
            }

            if tool == WhiteboardTool::Select {
                let sel = selected_ids.try_get_untracked().unwrap_or_default();
                if !sel.is_empty() {
                    if let Some(b) = selection_bounds(&page.elements, &sel) {
                        let inv = 1.0 / page.camera.zoom.max(0.2);
                        let pad = 6.0 * inv;
                        let padded = (b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad);
                        let single_angle = if sel.len() == 1 {
                            page.elements
                                .iter()
                                .find(|e| sel.contains(&e.id))
                                .map(|e| e.angle)
                                .unwrap_or(0.0)
                        } else {
                            0.0
                        };
                        if let Some(handle) =
                            hit_test_handle(padded, single_angle, raw_wx, raw_wy, page.camera.zoom)
                        {
                            let originals: Vec<WhiteboardElement> = page
                                .elements
                                .iter()
                                .filter(|e| sel.contains(&e.id) && !e.locked)
                                .cloned()
                                .collect();
                            if !originals.is_empty() {
                                push();
                                if handle == ResizeHandle::Rotate {
                                    let cx = (b.0 + b.2) * 0.5;
                                    let cy = (b.1 + b.3) * 0.5;
                                    let start_angle = (raw_wy - cy).atan2(raw_wx - cx);
                                    *drag_rc.borrow_mut() = DragAction::Rotate {
                                        cx,
                                        cy,
                                        start_angle,
                                        originals: originals
                                            .into_iter()
                                            .map(|e| (e.id, e.angle))
                                            .collect(),
                                    };
                                } else {
                                    *drag_rc.borrow_mut() = DragAction::Resize {
                                        handle,
                                        start_wx: raw_wx,
                                        start_wy: raw_wy,
                                        originals,
                                    };
                                }
                                return;
                            }
                        }
                    }
                }

                if let Some(hit) = hit_test_page(page, raw_wx, raw_wy) {
                    let mut next_sel = if ev.shift_key() {
                        sel
                    } else if sel.contains(&hit.id) {
                        sel
                    } else {
                        HashSet::new()
                    };
                    if ev.shift_key() && next_sel.contains(&hit.id) {
                        next_sel.remove(&hit.id);
                    } else {
                        next_sel.insert(hit.id.clone());
                        expand_group_selection(page, &mut next_sel);
                    }
                    let _ = selected_ids.try_set(next_sel.clone());

                    let originals: Vec<(String, f64, f64)> = page
                        .elements
                        .iter()
                        .filter(|e| next_sel.contains(&e.id) && !e.locked)
                        .map(|e| (e.id.clone(), e.x, e.y))
                        .collect();
                    if !originals.is_empty() {
                        push();
                        *drag_rc.borrow_mut() = DragAction::Move {
                            start_wx: raw_wx,
                            start_wy: raw_wy,
                            originals,
                        };
                    }
                } else {
                    if !ev.shift_key() {
                        let _ = selected_ids.try_set(HashSet::new());
                    }
                    *drag_rc.borrow_mut() = DragAction::Marquee {
                        start_wx: raw_wx,
                        start_wy: raw_wy,
                        curr_wx: raw_wx,
                        curr_wy: raw_wy,
                    };
                }
                return;
            }

            // Drawing tools: Rectangle, Diamond, Ellipse, Arrow, Line, Pencil
            push();
            let id = next_uid("el");
            let ts = now_ms();
            let max_z = page.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
            let style = default_style.try_get_untracked().unwrap_or_default();
            let kind = match tool {
                WhiteboardTool::Rectangle => ElementKind::Rectangle,
                WhiteboardTool::Diamond => ElementKind::Diamond,
                WhiteboardTool::Ellipse => ElementKind::Ellipse,
                WhiteboardTool::Line => ElementKind::Line {
                    points: vec![[0.0, 0.0], [1.0, 1.0]],
                },
                WhiteboardTool::Arrow => ElementKind::Arrow {
                    points: vec![[0.0, 0.0], [1.0, 1.0]],
                    routing: default_routing.try_get_untracked().unwrap_or_default(),
                    start_head: Arrowhead::None,
                    end_head: default_end_head.try_get_untracked().unwrap_or_default(),
                },
                WhiteboardTool::Pencil => ElementKind::Freehand {
                    points: vec![[0.0, 0.0]],
                    pressures: vec![ev.pressure() as f64],
                },
                _ => return,
            };

            let el = WhiteboardElement {
                id: id.clone(),
                x: wx,
                y: wy,
                width: 1.0,
                height: 1.0,
                angle: 0.0,
                seed: ((ts & 0xFFFF_FFFF) as u32).wrapping_mul(2654435761).max(1),
                style,
                kind,
                group_ids: Vec::new(),
                locked: false,
                z_index: max_z + 1,
                updated_at: ts,
            };

            let _ = notebook.try_update(|nb_mut| {
                if let Some(p) = nb_mut.active_page_mut() {
                    p.elements.push(el);
                }
            });
            let mut sel = HashSet::new();
            sel.insert(id.clone());
            let _ = selected_ids.try_set(sel);
            *drag_rc.borrow_mut() = DragAction::Create {
                element_id: id,
                start_wx: wx,
                start_wy: wy,
            };
        }
    };

    // Canvas pointer move
    let on_pointer_move = {
        let drag_rc = drag_state.clone();
        let redraw = schedule_redraw.clone();
        move |ev: web_sys::PointerEvent| {
            let action = drag_rc.borrow().clone();
            if matches!(action, DragAction::None) {
                return;
            }
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let rect = canvas.get_bounding_client_rect();
            let sx = ev.client_x() as f64 - rect.left();
            let sy = ev.client_y() as f64 - rect.top();

            match action {
                DragAction::Pan {
                    start_sx,
                    start_sy,
                    orig_cx,
                    orig_cy,
                } => {
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            p.camera.x = orig_cx + (sx - start_sx);
                            p.camera.y = orig_cy + (sy - start_sy);
                        }
                    });
                }
                DragAction::Create {
                    element_id,
                    start_wx,
                    start_wy,
                } => {
                    let shift = ev.shift_key();
                    let pressure = ev.pressure() as f64;
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let wx = snap_coord(raw_wx, p.snap_to_grid, p.grid_size);
                            let wy = snap_coord(raw_wy, p.snap_to_grid, p.grid_size);
                            if let Some(el) = p.elements.iter_mut().find(|e| e.id == element_id) {
                                let mut dx = wx - start_wx;
                                let mut dy = wy - start_wy;
                                if shift {
                                    let m = dx.abs().max(dy.abs());
                                    dx = m * dx.signum();
                                    dy = m * dy.signum();
                                }
                                match &mut el.kind {
                                    ElementKind::Freehand { points, pressures } => {
                                        let rx = raw_wx - el.x;
                                        let ry = raw_wy - el.y;
                                        if let Some(last) = points.last() {
                                            if (rx - last[0]).hypot(ry - last[1]) >= 2.0 {
                                                points.push([rx, ry]);
                                                pressures.push(pressure);
                                                let mut min_x = 0.0f64;
                                                let mut min_y = 0.0f64;
                                                let mut max_x = 0.0f64;
                                                let mut max_y = 0.0f64;
                                                for pt in points.iter() {
                                                    min_x = min_x.min(pt[0]);
                                                    min_y = min_y.min(pt[1]);
                                                    max_x = max_x.max(pt[0]);
                                                    max_y = max_y.max(pt[1]);
                                                }
                                                el.width = (max_x - min_x).max(2.0);
                                                el.height = (max_y - min_y).max(2.0);
                                            }
                                        }
                                    }
                                    ElementKind::Line { points }
                                    | ElementKind::Arrow { points, .. } => {
                                        if points.len() >= 2 {
                                            points[1] = [dx, dy];
                                        }
                                        el.width = dx;
                                        el.height = dy;
                                    }
                                    _ => {
                                        el.width = dx;
                                        el.height = dy;
                                    }
                                }
                            }
                        }
                    });
                }
                DragAction::Move {
                    start_wx,
                    start_wy,
                    originals,
                } => {
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let dx = raw_wx - start_wx;
                            let dy = raw_wy - start_wy;
                            for (id, ox, oy) in &originals {
                                if let Some(el) = p.elements.iter_mut().find(|e| &e.id == id) {
                                    el.x = snap_coord(ox + dx, p.snap_to_grid, p.grid_size);
                                    el.y = snap_coord(oy + dy, p.snap_to_grid, p.grid_size);
                                }
                            }
                        }
                    });
                }
                DragAction::Resize {
                    handle,
                    start_wx,
                    start_wy,
                    originals,
                } => {
                    let keep_aspect = ev.shift_key();
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let dx = raw_wx - start_wx;
                            let dy = raw_wy - start_wy;
                            for orig in &originals {
                                if let Some(el) = p.elements.iter_mut().find(|e| e.id == orig.id) {
                                    *el = apply_resize_to_element(orig, handle, dx, dy, keep_aspect);
                                }
                            }
                        }
                    });
                }
                DragAction::Rotate {
                    cx,
                    cy,
                    start_angle,
                    originals,
                } => {
                    let snap_15 = ev.shift_key();
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let mut delta = (raw_wy - cy).atan2(raw_wx - cx) - start_angle;
                            if snap_15 {
                                let step = std::f64::consts::PI / 12.0;
                                delta = (delta / step).round() * step;
                            }
                            for (id, orig_a) in &originals {
                                if let Some(el) = p.elements.iter_mut().find(|e| &e.id == id) {
                                    el.angle = orig_a + delta;
                                }
                            }
                        }
                    });
                }
                DragAction::Marquee {
                    start_wx, start_wy, ..
                } => {
                    if let Some(nb) = notebook.try_get_untracked() {
                        if let Some(p) = nb.active_page() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            *drag_rc.borrow_mut() = DragAction::Marquee {
                                start_wx,
                                start_wy,
                                curr_wx: raw_wx,
                                curr_wy: raw_wy,
                            };
                            let ids = elements_in_marquee(p, start_wx, start_wy, raw_wx, raw_wy);
                            let _ = selected_ids.try_set(ids);
                            redraw();
                        }
                    }
                }
                DragAction::Erase => {
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            let (raw_wx, raw_wy) = screen_to_world(&p.camera, sx, sy);
                            let hit_id = hit_test_page(p, raw_wx, raw_wy)
                                .filter(|e| !e.locked)
                                .map(|e| e.id.clone());
                            if let Some(hid) = hit_id {
                                p.elements.retain(|e| e.id != hid);
                            }
                        }
                    });
                }
                DragAction::None => {}
            }
        }
    };

    // Canvas pointer up
    let on_pointer_up = {
        let drag_rc = drag_state.clone();
        let persist = persist_notebook.clone();
        let redraw = schedule_redraw.clone();
        move |ev: web_sys::PointerEvent| {
            let action = drag_rc.borrow().clone();
            *drag_rc.borrow_mut() = DragAction::None;
            if let Some(canvas) = canvas_ref.get_untracked() {
                let _ = canvas.release_pointer_capture(ev.pointer_id());
            }
            match action {
                DragAction::Create { element_id, .. } => {
                    let mut updated_nb = None;
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            if let Some(el) = p.elements.iter_mut().find(|e| e.id == element_id) {
                                normalize_element_bounds(el);
                                // Drop accidental tiny 1-click shapes
                                if el.width.abs() < 4.0 && el.height.abs() < 4.0 {
                                    if !matches!(el.kind, ElementKind::Freehand { .. }) {
                                        el.width = 120.0;
                                        el.height = 80.0;
                                    }
                                }
                                el.updated_at = now_ms();
                            }
                            p.updated_at = now_ms();
                            nb.updated_at = p.updated_at;
                            updated_nb = Some(nb.clone());
                        }
                    });
                    if let Some(nb) = updated_nb {
                        persist(&nb);
                    }
                    // Stay in Pencil for continuous sketching; return to Select for single shapes
                    let curr_tool = active_tool.try_get_untracked().unwrap_or_default();
                    if curr_tool != WhiteboardTool::Pencil {
                        let _ = active_tool.try_set(WhiteboardTool::Select);
                    }
                }
                DragAction::Move { .. }
                | DragAction::Resize { .. }
                | DragAction::Rotate { .. }
                | DragAction::Erase => {
                    let mut updated_nb = None;
                    let _ = notebook.try_update(|nb| {
                        if let Some(p) = nb.active_page_mut() {
                            p.updated_at = now_ms();
                            nb.updated_at = p.updated_at;
                            updated_nb = Some(nb.clone());
                        }
                    });
                    if let Some(nb) = updated_nb {
                        persist(&nb);
                    }
                }
                DragAction::Marquee { .. } => {
                    redraw();
                }
                _ => {}
            }
        }
    };

    // Double-click to edit existing text element
    let on_dblclick = move |ev: web_sys::MouseEvent| {
        let Some(canvas) = canvas_ref.get_untracked() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let sx = ev.client_x() as f64 - rect.left();
        let sy = ev.client_y() as f64 - rect.top();
        let Some(nb) = notebook.try_get_untracked() else {
            return;
        };
        let Some(page) = nb.active_page() else {
            return;
        };
        let (wx, wy) = screen_to_world(&page.camera, sx, sy);
        if let Some(hit) = hit_test_page(page, wx, wy) {
            if !hit.locked {
                if let ElementKind::Text {
                    text,
                    font_size,
                    font_family,
                    align,
                } = &hit.kind
                {
                    let (esx, esy) = world_to_screen(&page.camera, hit.x, hit.y);
                    let _ = editing_text.try_set(Some(TextEditState {
                        element_id: hit.id.clone(),
                        text: text.clone(),
                        screen_x: esx,
                        screen_y: esy,
                        width: (hit.width * page.camera.zoom).max(200.0),
                        height: (hit.height * page.camera.zoom).max(40.0),
                        font_size: font_size * page.camera.zoom,
                        font_family: *font_family,
                        align: *align,
                        color: renderer::resolve_theme_stroke(
                            &hit.style.stroke_color,
                            is_dark.try_get_untracked().unwrap_or(false),
                        ),
                    }));
                }
            }
        }
    };

    // Cursor-centered zoom on wheel + trackpad pan
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let Some(canvas) = canvas_ref.get_untracked() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let sx = ev.client_x() as f64 - rect.left();
        let sy = ev.client_y() as f64 - rect.top();
        let dx = ev.delta_x();
        let dy = ev.delta_y();
        let zoom_gesture = ev.ctrl_key() || ev.meta_key() || dx.abs() < 0.01;

        let _ = notebook.try_update(|nb| {
            if let Some(page) = nb.active_page_mut() {
                if zoom_gesture {
                    let factor = if dy < 0.0 { 1.1 } else { 1.0 / 1.1 };
                    let old_z = page.camera.zoom;
                    let new_z = (old_z * factor).clamp(0.1, 6.0);
                    let ratio = new_z / old_z;
                    page.camera.x = sx - (sx - page.camera.x) * ratio;
                    page.camera.y = sy - (sy - page.camera.y) * ratio;
                    page.camera.zoom = new_z;
                } else {
                    page.camera.x -= dx;
                    page.camera.y -= dy;
                }
            }
        });
    };

    // Image file insertion
    let on_image_selected = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move |ev: web_sys::Event| {
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            let Some(files) = input.files() else {
                return;
            };
            let Some(file) = files.get(0) else {
                return;
            };
            input.set_value("");
            let push_inner = push.clone();
            let persist_inner = persist.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                    return;
                };
                let bytes = js_sys::Uint8Array::new(&ab).to_vec();
                let mime = {
                    let t = file.type_();
                    if t.is_empty() {
                        "image/png".to_string()
                    } else {
                        t
                    }
                };
                let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
                let data_url = format!("data:{mime};base64,{b64}");

                push_inner();
                let id = next_uid("img");
                let ts = now_ms();
                let mut updated_nb = None;
                let _ = notebook.try_update(|nb| {
                    if let Some(p) = nb.active_page_mut() {
                        let (wx, wy) = screen_to_world(&p.camera, 280.0, 180.0);
                        let max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                        p.elements.push(WhiteboardElement {
                            id: id.clone(),
                            x: wx,
                            y: wy,
                            width: 320.0,
                            height: 220.0,
                            angle: 0.0,
                            seed: (ts as u32).max(1),
                            style: ElementStyle::default(),
                            kind: ElementKind::Image {
                                data_url: data_url.clone(),
                                natural_width: 320,
                                natural_height: 220,
                            },
                            group_ids: Vec::new(),
                            locked: false,
                            z_index: max_z + 1,
                            updated_at: ts,
                        });
                        p.updated_at = ts;
                        nb.updated_at = ts;
                        updated_nb = Some(nb.clone());
                    }
                });
                preload_whiteboard_image(&data_url, move || {
                    let _ = render_tick.try_update(|t| *t = t.wrapping_add(1));
                });
                let mut sel = HashSet::new();
                sel.insert(id);
                let _ = selected_ids.try_set(sel);
                let _ = active_tool.try_set(WhiteboardTool::Select);
                if let Some(nb) = updated_nb {
                    persist_inner(&nb);
                }
            });
        }
    };

    // Scene JSON (.excalidraw or native notebook) import
    let on_json_import = {
        let persist = persist_notebook.clone();
        move |ev: web_sys::Event| {
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            let Some(files) = input.files() else {
                return;
            };
            let Some(file) = files.get(0) else {
                return;
            };
            input.set_value("");
            let persist_inner = persist.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Ok(txt_val) = JsFuture::from(file.text()).await else {
                    return;
                };
                let Some(raw) = txt_val.as_string() else {
                    return;
                };
                match import_notebook_or_excalidraw_json(&raw, now_ms()) {
                    Ok(imported) => {
                        let _ = notebook.try_set(imported.clone());
                        let _ = selected_ids.try_set(HashSet::new());
                        persist_inner(&imported);
                        toast.success("Imported whiteboard scene.");
                    }
                    Err(e) => {
                        toast.error(format!("Import failed: {e}"));
                    }
                }
            });
        }
    };

    // Derived UI helpers
    let zoom_pct = Signal::derive(move || {
        notebook
            .get()
            .active_page()
            .map(|p| (p.camera.zoom * 100.0).round() as i32)
            .unwrap_or(100)
    });

    let can_undo = Signal::derive({
        let hist_rc = history_map.clone();
        move || {
            let _ = history_version.get();
            let nb = notebook.get();
            nb.active_page()
                .and_then(|p| hist_rc.borrow().get(&p.id).map(|h| h.can_undo()))
                .unwrap_or(false)
        }
    });

    let can_redo = Signal::derive({
        let hist_rc = history_map.clone();
        move || {
            let _ = history_version.get();
            let nb = notebook.get();
            nb.active_page()
                .and_then(|p| hist_rc.borrow().get(&p.id).map(|h| h.can_redo()))
                .unwrap_or(false)
        }
    });

    let cursor_style = Signal::derive(move || {
        if space_down.get() || active_tool.get() == WhiteboardTool::Hand {
            "grab"
        } else if active_tool.get() == WhiteboardTool::Select {
            "default"
        } else if active_tool.get() == WhiteboardTool::Text {
            "text"
        } else {
            "crosshair"
        }
    });

    // Z-order, group/ungroup, lock/unlock helpers
    let adjust_z_order = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move |mode: &'static str| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let min_z = p.elements.iter().map(|e| e.z_index).min().unwrap_or(0);
                    let max_z = p.elements.iter().map(|e| e.z_index).max().unwrap_or(0);
                    for el in &mut p.elements {
                        if sel.contains(&el.id) {
                            match mode {
                                "front" => el.z_index = max_z + 1,
                                "forward" => el.z_index += 1,
                                "backward" => el.z_index -= 1,
                                "back" => el.z_index = min_z - 1,
                                _ => {}
                            }
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let toggle_group = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move |_| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.len() < 2 {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let all_grouped = p
                        .elements
                        .iter()
                        .filter(|e| sel.contains(&e.id))
                        .all(|e| !e.group_ids.is_empty());
                    if all_grouped {
                        for el in &mut p.elements {
                            if sel.contains(&el.id) {
                                el.group_ids.pop();
                            }
                        }
                    } else {
                        let gid = next_uid("grp");
                        for el in &mut p.elements {
                            if sel.contains(&el.id) {
                                el.group_ids.push(gid.clone());
                            }
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let toggle_lock = {
        let push = push_history.clone();
        let persist = persist_notebook.clone();
        move |_| {
            let sel = selected_ids.try_get_untracked().unwrap_or_default();
            if sel.is_empty() {
                return;
            }
            push();
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if let Some(p) = nb.active_page_mut() {
                    let any_unlocked = p
                        .elements
                        .iter()
                        .filter(|e| sel.contains(&e.id))
                        .any(|e| !e.locked);
                    for el in &mut p.elements {
                        if sel.contains(&el.id) {
                            el.locked = any_unlocked;
                        }
                    }
                    p.updated_at = now_ms();
                    nb.updated_at = p.updated_at;
                    updated_nb = Some(nb.clone());
                }
            });
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    // Page switcher actions (tldraw-style snappy multi-page notebook)
    let add_page = {
        let persist = persist_notebook.clone();
        move |_| {
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                let ts = now_ms();
                let next_num = nb.pages.len() + 1;
                let id = next_uid("page");
                let page = WhiteboardPage::new(id.clone(), format!("Page {next_num}"), ts);
                nb.pages.push(page);
                nb.active_page_id = Some(id);
                nb.updated_at = ts;
                updated_nb = Some(nb.clone());
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let delete_page = {
        let persist = persist_notebook.clone();
        let tombs_rc = page_tombstones.clone();
        move |pid: String| {
            let mut updated_nb = None;
            let _ = notebook.try_update(|nb| {
                if nb.pages.len() <= 1 {
                    return;
                }
                let ts = now_ms();
                tombs_rc.borrow_mut().insert(pid.clone(), ts);
                nb.pages.retain(|p| p.id != pid);
                if nb.active_page_id.as_deref() == Some(pid.as_str()) {
                    nb.active_page_id = nb.pages.first().map(|p| p.id.clone());
                }
                nb.updated_at = ts;
                updated_nb = Some(nb.clone());
            });
            let _ = selected_ids.try_set(HashSet::new());
            if let Some(nb) = updated_nb {
                persist(&nb);
            }
        }
    };

    let tool_buttons: Vec<(WhiteboardTool, &'static str, &'static str, IconKind)> = vec![
        (WhiteboardTool::Select, "Select", "V", IconKind::Compass),
        (WhiteboardTool::Hand, "Hand (Pan)", "H", IconKind::GripVertical),
        (WhiteboardTool::Rectangle, "Rectangle", "R", IconKind::SquareDashed),
        (WhiteboardTool::Diamond, "Diamond", "D", IconKind::Layers),
        (WhiteboardTool::Ellipse, "Ellipse", "O", IconKind::CheckCircle2),
        (WhiteboardTool::Arrow, "Arrow", "A", IconKind::ArrowRight),
        (WhiteboardTool::Line, "Line", "L", IconKind::Minus),
        (WhiteboardTool::Pencil, "Pencil", "P", IconKind::Pencil),
        (WhiteboardTool::Text, "Text", "T", IconKind::FileText),
        (WhiteboardTool::Image, "Insert Image", "I", IconKind::ImagePlus),
        (WhiteboardTool::Eraser, "Eraser", "E", IconKind::Eraser),
    ];

    let show_properties = Signal::derive(move || {
        !selected_ids.get().is_empty()
            || !matches!(
                active_tool.get(),
                WhiteboardTool::Select | WhiteboardTool::Hand | WhiteboardTool::Eraser
            )
    });

    view! {
        <div
            class="relative flex-1 w-full h-full min-h-[calc(100vh-4rem)] overflow-hidden select-none"
            node_ref=container_ref
        >
            // Hidden file inputs for Image insertion & Scene JSON import
            <input
                type="file"
                accept="image/*"
                class="hidden"
                node_ref=image_input_ref
                on:change=on_image_selected
            />
            <input
                type="file"
                accept=".json,.excalidraw,application/json"
                class="hidden"
                node_ref=json_input_ref
                on:change=on_json_import
            />

            // Full-bleed Infinite Canvas 2D
            <canvas
                node_ref=canvas_ref
                class="block w-full h-full touch-none"
                style:cursor=move || cursor_style.get()
                on:pointerdown=on_pointer_down
                on:pointermove=on_pointer_move
                on:pointerup=on_pointer_up
                on:dblclick=on_dblclick
                on:wheel=on_wheel
            />

            // Inline Canvas Text Editor Overlay
            {move || {
                let ed = editing_text.get()?;
                let commit_blur = commit_text_edit.clone();
                let commit_key = commit_text_edit.clone();
                Some(view! {
                    <textarea
                        node_ref=text_editor_ref
                        autofocus=true
                        class="absolute z-30 bg-transparent border border-indigo-500 rounded px-1 outline-none resize-none overflow-hidden"
                        style:left=format!("{}px", ed.screen_x)
                        style:top=format!("{}px", ed.screen_y)
                        style:min-width=format!("{}px", ed.width)
                        style:min-height=format!("{}px", ed.height)
                        style:font-size=format!("{}px", ed.font_size)
                        style:font-family=ed.font_family.css_stack()
                        style:color=ed.color
                        style:text-align=match ed.align {
                            TextAlign::Left => "left",
                            TextAlign::Center => "center",
                            TextAlign::Right => "right",
                        }
                        prop:value=ed.text
                        on:input=move |ev| {
                            let val = event_target_value(&ev);
                            let _ = editing_text.try_update(|slot| {
                                if let Some(s) = slot {
                                    s.text = val;
                                }
                            });
                        }
                        on:blur=move |_| commit_blur()
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            if ev.key() == "Escape" || (ev.key() == "Enter" && (ev.ctrl_key() || ev.meta_key())) {
                                ev.prevent_default();
                                commit_key();
                            }
                        }
                    />
                })
            }}

            // Top Floating Excalidraw-Style Tool Dock
            <div class="absolute top-3 left-1/2 -translate-x-1/2 z-20 flex items-center gap-1 px-2 py-1.5 rounded-xl border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 shadow-lg backdrop-blur">
                {tool_buttons.into_iter().map(|(tool, label, shortcut, icon)| {
                    let t_check = tool.clone();
                    let t_click = tool.clone();
                    view! {
                        <button
                            type="button"
                            class=move || {
                                if active_tool.get() == t_check {
                                    "relative flex items-center justify-center w-9 h-9 rounded-lg bg-indigo-600 text-white shadow-sm transition-colors"
                                } else {
                                    "relative flex items-center justify-center w-9 h-9 rounded-lg text-zinc-700 dark:text-zinc-200 hover:bg-zinc-100 dark:hover:bg-zinc-800 transition-colors"
                                }
                            }
                            title=format!("{label} ({shortcut})")
                            aria-label=format!("{label} ({shortcut})")
                            on:click=move |_| {
                                if t_click == WhiteboardTool::Image {
                                    if let Some(inp) = image_input_ref.get_untracked() {
                                        inp.click();
                                    }
                                } else {
                                    let _ = active_tool.try_set(t_click.clone());
                                }
                            }
                        >
                            <Icon kind=icon size=16 />
                            <span class="absolute bottom-0.5 right-1 text-[9px] font-mono opacity-60">{shortcut}</span>
                        </button>
                    }
                }).collect_view()}
            </div>

            // Top-Right Quick Actions (Grid, Snap, Import/Export)
            <div class="absolute top-3 right-3 z-20 flex items-center gap-1.5">
                <button
                    type="button"
                    class=move || {
                        let on = notebook.get().active_page().map(|p| p.grid_enabled).unwrap_or(true);
                        if on {
                            "flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-medium border border-indigo-500/40 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-200 shadow-sm"
                        } else {
                            "flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-medium border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 text-zinc-700 dark:text-zinc-200 shadow-sm"
                        }
                    }
                    title="Toggle grid"
                    on:click={
                        let persist = persist_notebook.clone();
                        move |_| {
                            let mut out = None;
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.grid_enabled = !p.grid_enabled;
                                    out = Some(nb.clone());
                                }
                            });
                            if let Some(nb) = out {
                                persist(&nb);
                            }
                        }
                    }
                >
                    <Icon kind=IconKind::Grid size=14 />
                    <span class="hidden sm:inline">"Grid"</span>
                </button>

                <button
                    type="button"
                    class=move || {
                        let on = notebook.get().active_page().map(|p| p.snap_to_grid).unwrap_or(false);
                        if on {
                            "flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-medium border border-indigo-500/40 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-200 shadow-sm"
                        } else {
                            "flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-medium border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 text-zinc-700 dark:text-zinc-200 shadow-sm"
                        }
                    }
                    title="Snap to grid"
                    on:click={
                        let persist = persist_notebook.clone();
                        move |_| {
                            let mut out = None;
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.snap_to_grid = !p.snap_to_grid;
                                    out = Some(nb.clone());
                                }
                            });
                            if let Some(nb) = out {
                                persist(&nb);
                            }
                        }
                    }
                >
                    <Icon kind=IconKind::Magnet size=14 />
                    <span class="hidden sm:inline">"Snap"</span>
                </button>

                <div class="relative">
                    <button
                        type="button"
                        class="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium bg-indigo-600 hover:bg-indigo-700 text-white shadow-sm"
                        on:click=move |_| {
                            let _ = show_export_menu.try_update(|v| *v = !*v);
                        }
                    >
                        <Icon kind=IconKind::Download size=14 />
                        <span>"Export / Load"</span>
                    </button>

                    {move || show_export_menu.get().then(|| view! {
                        <div class="absolute right-0 mt-1.5 w-52 rounded-xl border border-black/10 dark:border-white/15 bg-white dark:bg-zinc-900 shadow-xl p-1.5 flex flex-col gap-0.5 z-30 text-xs">
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            match export_page_png_data_url(p, is_dark.try_get_untracked().unwrap_or(false)) {
                                                Ok(url) => {
                                                    trigger_download_data_url(&url, &format!("{}.png", p.name.replace(' ', "_")));
                                                    toast.success("Exported PNG.");
                                                }
                                                Err(e) => toast.error(e),
                                            }
                                        }
                                    }
                                }
                            >
                                <Icon kind=IconKind::Image size=14 />
                                <span>"Export Page as PNG"</span>
                            </button>
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let svg = export_page_to_svg(p, is_dark.try_get_untracked().unwrap_or(false));
                                            trigger_download_bytes(svg.as_bytes(), "image/svg+xml", &format!("{}.svg", p.name.replace(' ', "_")));
                                            toast.success("Exported SVG.");
                                        }
                                    }
                                }
                            >
                                <Icon kind=IconKind::Code2 size=14 />
                                <span>"Export Page as SVG"</span>
                            </button>
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        match export_notebook_to_pdf_bytes(&nb, is_dark.try_get_untracked().unwrap_or(false)) {
                                            Ok(bytes) => {
                                                trigger_download_bytes(&bytes, "application/pdf", "whiteboard-notebook.pdf");
                                                toast.success("Exported multi-page PDF.");
                                            }
                                            Err(e) => toast.error(e),
                                        }
                                    }
                                }
                            >
                                <Icon kind=IconKind::FileText size=14 />
                                <span>"Export Notebook as PDF"</span>
                            </button>
                            <div class="my-1 border-t border-black/10 dark:border-white/10" />
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Some(p) = nb.active_page() {
                                            let json = export_page_to_excalidraw_json(p);
                                            trigger_download_bytes(json.as_bytes(), "application/json", &format!("{}.excalidraw", p.name.replace(' ', "_")));
                                            toast.success("Saved .excalidraw scene.");
                                        }
                                    }
                                }
                            >
                                <Icon kind=IconKind::FileJson size=14 />
                                <span>"Save .excalidraw Scene"</span>
                            </button>
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(nb) = notebook.try_get_untracked() {
                                        if let Ok(json) = serde_json::to_string_pretty(&nb) {
                                            trigger_download_bytes(json.as_bytes(), "application/json", "notebook.pdfstudio.json");
                                            toast.success("Saved multi-page notebook JSON.");
                                        }
                                    }
                                }
                            >
                                <Icon kind=IconKind::Save size=14 />
                                <span>"Save Notebook JSON"</span>
                            </button>
                            <button
                                type="button"
                                class="flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-left text-zinc-800 dark:text-zinc-100"
                                on:click=move |_| {
                                    let _ = show_export_menu.try_set(false);
                                    if let Some(inp) = json_input_ref.get_untracked() {
                                        inp.click();
                                    }
                                }
                            >
                                <Icon kind=IconKind::Upload size=14 />
                                <span>"Load .excalidraw / JSON"</span>
                            </button>
                        </div>
                    })}
                </div>
            </div>

            // Left Floating Excalidraw-Style Properties Panel
            {move || show_properties.get().then(|| {
                let upd_stroke = update_selected_elements.clone();
                let upd_fill = update_selected_elements.clone();
                let upd_fill_style = update_selected_elements.clone();
                let upd_sw = update_selected_elements.clone();
                let upd_ss = update_selected_elements.clone();
                let upd_rough = update_selected_elements.clone();
                let upd_round = update_selected_elements.clone();
                let upd_op = update_selected_elements.clone();
                let upd_route = update_selected_elements.clone();
                let upd_fs = update_selected_elements.clone();
                let upd_ff = update_selected_elements.clone();
                let upd_align = update_selected_elements.clone();
                let z_ord = adjust_z_order.clone();
                let grp = toggle_group.clone();
                let lck = toggle_lock.clone();
                let dup = duplicate_selected.clone();
                let del = delete_selected.clone();

                view! {
                    <aside class="absolute top-16 left-3 z-20 w-56 max-h-[calc(100%-8.5rem)] overflow-y-auto rounded-xl border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 shadow-lg backdrop-blur p-3 flex flex-col gap-3 text-xs text-zinc-800 dark:text-zinc-100">
                        // Stroke Color
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Stroke"</span>
                            <div class="flex items-center gap-1.5 flex-wrap">
                                {STROKE_SWATCHES.into_iter().map(|c| {
                                    let u = upd_stroke.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_style.get().stroke_color == c {
                                                "w-5 h-5 rounded-md ring-2 ring-indigo-500 ring-offset-1"
                                            } else {
                                                "w-5 h-5 rounded-md border border-black/15"
                                            }
                                            style:background-color=c
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.stroke_color = c.to_string());
                                                u(Rc::new(move |el| el.style.stroke_color = c.to_string()));
                                            }
                                        />
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Fill Color + Fill Style
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Fill"</span>
                            <div class="flex items-center gap-1.5 flex-wrap">
                                {FILL_SWATCHES.into_iter().map(|c| {
                                    let u = upd_fill.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_style.get().fill_color == c {
                                                "w-5 h-5 rounded-md ring-2 ring-indigo-500 ring-offset-1 border border-black/15"
                                            } else {
                                                "w-5 h-5 rounded-md border border-black/15"
                                            }
                                            style:background-color=if c == "transparent" { "#ffffff" } else { c }
                                            title=c
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.fill_color = c.to_string());
                                                u(Rc::new(move |el| el.style.fill_color = c.to_string()));
                                            }
                                        />
                                    }
                                }).collect_view()}
                            </div>
                            <div class="grid grid-cols-3 gap-1 mt-1">
                                {[(FillStyle::Solid, "Solid"), (FillStyle::Hachure, "Hachure"), (FillStyle::CrossHatch, "Cross")].into_iter().map(|(fs, lbl)| {
                                    let u = upd_fill_style.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_style.get().fill_style == fs {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.fill_style = fs);
                                                u(Rc::new(move |el| el.style.fill_style = fs));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Stroke Width & Style
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Stroke width & style"</span>
                            <div class="grid grid-cols-3 gap-1">
                                {[(1.5, "Thin"), (2.5, "Bold"), (4.5, "Extra")].into_iter().map(|(w, lbl)| {
                                    let u = upd_sw.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if (default_style.get().stroke_width - w).abs() < 0.3 {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.stroke_width = w);
                                                u(Rc::new(move |el| el.style.stroke_width = w));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                            <div class="grid grid-cols-3 gap-1">
                                {[(StrokeStyle::Solid, "Solid"), (StrokeStyle::Dashed, "Dash"), (StrokeStyle::Dotted, "Dot")].into_iter().map(|(ss, lbl)| {
                                    let u = upd_ss.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_style.get().stroke_style == ss {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.stroke_style = ss);
                                                u(Rc::new(move |el| el.style.stroke_style = ss));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Roughness & Roundness
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Sloppiness & Edges"</span>
                            <div class="grid grid-cols-3 gap-1">
                                {[(0u8, "Clean"), (1u8, "Artist"), (2u8, "Rough")].into_iter().map(|(r, lbl)| {
                                    let u = upd_rough.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_style.get().roughness == r {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.roughness = r);
                                                u(Rc::new(move |el| el.style.roughness = r));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                            <div class="grid grid-cols-2 gap-1">
                                {[(0.0, "Sharp"), (10.0, "Rounded")].into_iter().map(|(rd, lbl)| {
                                    let u = upd_round.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if (default_style.get().roundness - rd).abs() < 0.5 {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_style.try_update(|s| s.roundness = rd);
                                                u(Rc::new(move |el| el.style.roundness = rd));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Arrow Routing
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Arrow style"</span>
                            <div class="grid grid-cols-3 gap-1">
                                {[(ArrowRouting::Straight, "Line"), (ArrowRouting::Curved, "Curve"), (ArrowRouting::Elbow, "Elbow")].into_iter().map(|(rt, lbl)| {
                                    let u = upd_route.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_routing.get() == rt {
                                                "px-1.5 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1.5 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_routing.try_set(rt);
                                                u(Rc::new(move |el| {
                                                    if let ElementKind::Arrow { routing, .. } = &mut el.kind {
                                                        *routing = rt;
                                                    }
                                                }));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Text options
                        <div class="flex flex-col gap-1.5">
                            <span class="font-medium text-[11px] opacity-70">"Typography"</span>
                            <div class="grid grid-cols-4 gap-1">
                                {[(16.0, "S"), (22.0, "M"), (30.0, "L"), (42.0, "XL")].into_iter().map(|(fs, lbl)| {
                                    let u = upd_fs.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if (default_font_size.get() - fs).abs() < 1.0 {
                                                "px-1 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_font_size.try_set(fs);
                                                u(Rc::new(move |el| {
                                                    if let ElementKind::Text { font_size, .. } = &mut el.kind {
                                                        *font_size = fs;
                                                    }
                                                }));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                            <div class="grid grid-cols-3 gap-1">
                                {[(FontFamily::Hand, "Hand"), (FontFamily::Sans, "Sans"), (FontFamily::Mono, "Mono")].into_iter().map(|(ff, lbl)| {
                                    let u = upd_ff.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_font_family.get() == ff {
                                                "px-1 py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "px-1 py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_font_family.try_set(ff);
                                                u(Rc::new(move |el| {
                                                    if let ElementKind::Text { font_family, .. } = &mut el.kind {
                                                        *font_family = ff;
                                                    }
                                                }));
                                            }
                                        >{lbl}</button>
                                    }
                                }).collect_view()}
                            </div>
                            <div class="grid grid-cols-3 gap-1">
                                {[(TextAlign::Left, IconKind::AlignLeft), (TextAlign::Center, IconKind::AlignCenter), (TextAlign::Right, IconKind::AlignRight)].into_iter().map(|(al, ic)| {
                                    let u = upd_align.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if default_text_align.get() == al {
                                                "flex items-center justify-center py-1 rounded bg-indigo-600 text-white"
                                            } else {
                                                "flex items-center justify-center py-1 rounded bg-zinc-100 dark:bg-zinc-800"
                                            }
                                            on:click=move |_| {
                                                let _ = default_text_align.try_set(al);
                                                u(Rc::new(move |el| {
                                                    if let ElementKind::Text { align, .. } = &mut el.kind {
                                                        *align = al;
                                                    }
                                                }));
                                            }
                                        ><Icon kind=ic size=13 /></button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        // Opacity Slider
                        <div class="flex flex-col gap-1">
                            <div class="flex justify-between text-[11px] opacity-70">
                                <span>"Opacity"</span>
                                <span>{move || format!("{}%", (default_style.get().opacity * 100.0).round() as i32)}</span>
                            </div>
                            <input
                                type="range"
                                min="10"
                                max="100"
                                prop:value=move || format!("{}", (default_style.get().opacity * 100.0).round() as i32)
                                on:input=move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<f64>() {
                                        let op = (v / 100.0).clamp(0.1, 1.0);
                                        let _ = default_style.try_update(|s| s.opacity = op);
                                        upd_op(Rc::new(move |el| el.style.opacity = op));
                                    }
                                }
                            />
                        </div>

                        // Selection Actions (Layers, Group, Lock, Duplicate, Delete)
                        {move || (!selected_ids.get().is_empty()).then(|| {
                            let z1 = z_ord.clone();
                            let z2 = z_ord.clone();
                            let z3 = z_ord.clone();
                            let z4 = z_ord.clone();
                            let g = grp.clone();
                            let l = lck.clone();
                            let d1 = dup.clone();
                            let d2 = del.clone();
                            view! {
                                <div class="flex flex-col gap-1.5 pt-2 border-t border-black/10 dark:border-white/10">
                                    <span class="font-medium text-[11px] opacity-70">"Layers & Actions"</span>
                                    <div class="grid grid-cols-4 gap-1">
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" title="Send to back" on:click=move |_| z1("back")>"Back"</button>
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" title="Send backward" on:click=move |_| z2("backward")>"-1"</button>
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" title="Bring forward" on:click=move |_| z3("forward")>"+1"</button>
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" title="Bring to front" on:click=move |_| z4("front")>"Front"</button>
                                    </div>
                                    <div class="grid grid-cols-2 gap-1">
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" on:click=g>"Group/Ungroup"</button>
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" on:click=l>"Lock/Unlock"</button>
                                        <button type="button" class="py-1 rounded bg-zinc-100 dark:bg-zinc-800" on:click=move |_| d1()>"Duplicate"</button>
                                        <button type="button" class="py-1 rounded bg-red-500/15 text-red-600 dark:text-red-400" on:click=move |_| d2()>"Delete"</button>
                                    </div>
                                </div>
                            }
                        })}
                    </aside>
                }
            })}

            // Bottom-Left Zoom & Undo/Redo Controls
            <div class="absolute bottom-3 left-3 z-20 flex items-center gap-2">
                <div class="flex items-center gap-0.5 p-1 rounded-xl border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 shadow-md text-xs text-zinc-700 dark:text-zinc-200">
                    <button
                        type="button"
                        class="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800"
                        title="Zoom out"
                        on:click=move |_| {
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.camera.zoom = (p.camera.zoom / 1.2).clamp(0.1, 6.0);
                                }
                            });
                        }
                    ><Icon kind=IconKind::ZoomOut size=14 /></button>
                    <button
                        type="button"
                        class="px-2 py-1 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 font-mono min-w-[3.2rem]"
                        title="Reset zoom (Ctrl+0)"
                        on:click=move |_| {
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.camera.zoom = 1.0;
                                    p.camera.x = 0.0;
                                    p.camera.y = 0.0;
                                }
                            });
                        }
                    >{move || format!("{}%", zoom_pct.get())}</button>
                    <button
                        type="button"
                        class="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800"
                        title="Zoom in"
                        on:click=move |_| {
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.camera.zoom = (p.camera.zoom * 1.2).clamp(0.1, 6.0);
                                }
                            });
                        }
                    ><Icon kind=IconKind::ZoomIn size=14 /></button>
                    <button
                        type="button"
                        class="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800"
                        title="Fit to content"
                        on:click=move |_| {
                            let Some(container) = container_ref.get_untracked() else {
                                return;
                            };
                            let r = container.get_bounding_client_rect();
                            let _ = notebook.try_update(|nb| {
                                if let Some(p) = nb.active_page_mut() {
                                    p.camera = fit_camera_to_page(p, r.width(), r.height());
                                }
                            });
                        }
                    ><Icon kind=IconKind::Maximize2 size=14 /></button>
                </div>

                <div class="flex items-center gap-0.5 p-1 rounded-xl border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 shadow-md text-zinc-700 dark:text-zinc-200">
                    <button
                        type="button"
                        class="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35"
                        title="Undo (Ctrl+Z)"
                        disabled=move || !can_undo.get()
                        on:click={
                            let u = do_undo.clone();
                            move |_| u()
                        }
                    ><Icon kind=IconKind::Undo2 size=14 /></button>
                    <button
                        type="button"
                        class="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35"
                        title="Redo (Ctrl+Y)"
                        disabled=move || !can_redo.get()
                        on:click={
                            let r = do_redo.clone();
                            move |_| r()
                        }
                    ><Icon kind=IconKind::Redo2 size=14 /></button>
                </div>
            </div>

            // Bottom-Center tldraw-Style Snappy Multi-Page Notebook Switcher
            <div class="absolute bottom-3 left-1/2 -translate-x-1/2 z-20 flex items-center gap-1 p-1 rounded-xl border border-black/10 dark:border-white/15 bg-white/95 dark:bg-zinc-900/95 shadow-md max-w-[50vw] overflow-x-auto text-xs">
                {move || {
                    let nb = notebook.get();
                    let active_id = nb.active_page_id.clone();
                    let page_count = nb.pages.len();
                    let persist_ren = persist_notebook.clone();
                    let del_pg = delete_page.clone();

                    nb.pages.into_iter().map(move |p| {
                        let pid = p.id.clone();
                        let pid_click = p.id.clone();
                        let pid_dbl = p.id.clone();
                        let pid_del = p.id.clone();
                        let pname = p.name.clone();
                        let pname_dbl = p.name.clone();
                        let is_active = active_id.as_deref() == Some(pid.as_str());
                        let is_renaming = renaming_page_id.get().as_deref() == Some(pid.as_str());
                        let pr = persist_ren.clone();
                        let dp = del_pg.clone();

                        if is_renaming {
                            let pid_save = pid.clone();
                            view! {
                                <input
                                    type="text"
                                    class="px-2 py-1 w-24 rounded-lg border border-indigo-500 bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-100 outline-none"
                                    prop:value=move || rename_draft.get()
                                    on:input=move |ev| {
                                        let _ = rename_draft.try_set(event_target_value(&ev));
                                    }
                                    on:blur=move |_| {
                                        let next_name = rename_draft.try_get_untracked().unwrap_or_default().trim().to_string();
                                        let mut out = None;
                                        if !next_name.is_empty() {
                                            let _ = notebook.try_update(|nb_m| {
                                                if let Some(pg) = nb_m.pages.iter_mut().find(|x| x.id == pid_save) {
                                                    pg.name = next_name;
                                                    pg.updated_at = now_ms();
                                                    nb_m.updated_at = pg.updated_at;
                                                    out = Some(nb_m.clone());
                                                }
                                            });
                                        }
                                        let _ = renaming_page_id.try_set(None);
                                        if let Some(saved) = out {
                                            pr(&saved);
                                        }
                                    }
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
                            view! {
                                <div class=if is_active {
                                    "flex items-center gap-1 px-2.5 py-1 rounded-lg bg-indigo-600 text-white font-medium shrink-0"
                                } else {
                                    "flex items-center gap-1 px-2.5 py-1 rounded-lg text-zinc-700 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 shrink-0"
                                }>
                                    <button
                                        type="button"
                                        on:click=move |_| {
                                            let _ = notebook.try_update(|nb_m| {
                                                nb_m.active_page_id = Some(pid_click.clone());
                                            });
                                            let _ = selected_ids.try_set(HashSet::new());
                                        }
                                        on:dblclick=move |_| {
                                            let _ = rename_draft.try_set(pname_dbl.clone());
                                            let _ = renaming_page_id.try_set(Some(pid_dbl.clone()));
                                        }
                                    >{pname}</button>
                                    {(page_count > 1).then(|| view! {
                                        <button
                                            type="button"
                                            class="opacity-70 hover:opacity-100"
                                            title="Delete page"
                                            on:click=move |_| dp(pid_del.clone())
                                        ><Icon kind=IconKind::X size=11 /></button>
                                    })}
                                </div>
                            }.into_any()
                        }
                    }).collect_view()
                }}
                <button
                    type="button"
                    class="flex items-center justify-center w-7 h-7 rounded-lg text-zinc-700 dark:text-zinc-200 hover:bg-zinc-100 dark:hover:bg-zinc-800 shrink-0"
                    title="Add page"
                    on:click=add_page
                ><Icon kind=IconKind::Plus size=14 /></button>
            </div>
        </div>
    }
}
