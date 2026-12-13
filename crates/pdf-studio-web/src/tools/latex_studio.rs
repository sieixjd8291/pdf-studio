//! Pure-Rust Leptos 0.7 `LaTeXStudio`, `LaTeXPdfViewer`, and `LaTeXRepairAssistant`
//! (`LaTeXStudio.tsx`, `LaTeXPdfViewer.tsx`, `LaTeXRepairAssistant.tsx`, `latexCompiler.ts` 1:1 ports).

use crate::components::auth_modal::{AuthModal, AuthMode};
use crate::components::import_modal::{read_browser_files, ImportWorkspaceModal};
use crate::components::latex_projects_hub::LatexProjectsHub;
use crate::components::modal::ConfirmDialog;
use crate::components::offline_banner::use_online_status;
use crate::components::toast::use_toast;
use crate::components::user_profile::UserProfile;
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::{
    close_pdf_document, create_blob_url, download_bytes, open_pdf_document,
    post_json_api_with_signal, render_pdf_page_to_canvas, revoke_blob_url, sanitize_export_stem,
};
use crate::storage::{
    get_latex_autocompile, get_latex_sync_mode, is_online, next_uid, now_ms, save_local_workspace,
    set_latex_sync_mode, storage_get, storage_set, LATEX_AUTOCOMPILE_EVENT,
};
use crate::supabase::{
    bump_workspace_revision, enqueue_cloud_save, record_and_sync_activity, use_auth,
    write_cloud_cache,
};
use crate::workspace_actions::{
    duplicate_file_in_project, export_project_zip, find_project_with_folder,
};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use leptos::prelude::*;
use pdf_studio_core::archive_import::{
    integrate_imported_files, ExtractedCodeFile, IntegrationOptions,
};
use pdf_studio_core::email_validation::validate_official_email;
use pdf_studio_core::latex_repair::{
    has_fatal_tex_error, has_no_tex_pages, is_compiler_timeout, LatexAutoRepairResult,
    LatexContextFile, LatexRepairRequest, LATEX_MAX_AUTO_REPAIRS,
};
use pdf_studio_core::types::{ActivityEntry, ActivityStatus, ToolMode};
use pdf_studio_core::workspace::{
    add_file, find_file_location, find_project, first_file_id, move_file, remove_tree_node,
    rename_tree_node, resolve_main_file_id, sanitize_file_name, sanitize_folder_name,
    set_project_main_file, unique_name, update_file_content, LatexFileNode, LatexProjectNode,
    LatexRootNode, LatexWorkspaceState, DEFAULT_BLANK_LATEX,
};
use pdf_studio_export::zip_writer::ZipBuilder;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

const SPLIT_KEY: &str = "pdf-studio-latex-split";
const SIDE_W_KEY: &str = "pdf-studio-latex-side-w";
const CLIENT_COMPILE_TIMEOUT_MS: i32 = 95_000;

fn compute_compile_signature(file_id: &str, tex: &str, context_files: &[LatexContextFile]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    file_id.hash(&mut h);
    tex.hash(&mut h);
    for f in context_files {
        f.name.hash(&mut h);
        f.content.hash(&mut h);
    }
    format!("{:016x}:{}", h.finish(), tex.len())
}

fn collect_project_context_files(
    proj: &LatexProjectNode,
    exclude_file_id: &str,
) -> Vec<LatexContextFile> {
    let mut seen = HashSet::new();
    proj.files
        .iter()
        .filter(|f| f.id != exclude_file_id)
        .filter_map(|f| {
            let normalized = f.name.trim().replace('\\', "/");
            if normalized.is_empty() || normalized.chars().any(char::is_control) {
                return None;
            }
            let mut segments = Vec::new();
            for seg in normalized.split('/') {
                if seg.is_empty() || seg == "." {
                    continue;
                }
                if seg == ".." {
                    return None;
                }
                segments.push(seg);
            }
            if segments.is_empty() {
                return None;
            }
            let clean_name = segments.join("/");
            if !seen.insert(clean_name.clone()) {
                return None;
            }
            Some(LatexContextFile {
                name: clean_name,
                content: f.content.clone(),
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
struct CompiledPdfData {
    bytes: Vec<u8>,
    url: String,
    engine: String,
    via: &'static str, // "server" | "web"
    duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompileDiagnosticKind {
    NoPages,
    Syntax,
    Other,
}

#[derive(Debug, Clone)]
struct CompileDiagnostic {
    message: String,
    log: String,
    kind: CompileDiagnosticKind,
}

impl CompileDiagnostic {
    fn no_pages() -> Self {
        Self {
            message: "Add content between \\begin{document} and \\end{document}, then compile to preview it.".to_string(),
            log: String::new(),
            kind: CompileDiagnosticKind::NoPages,
        }
    }

    fn repairable(&self) -> bool {
        self.kind == CompileDiagnosticKind::Syntax
    }
}

fn is_displayable_compiler_log(log: &str) -> bool {
    let trimmed = log.trim();
    !trimmed.is_empty()
        && !is_compiler_timeout(trimmed)
        && !(trimmed.starts_with('{') && trimmed.ends_with('}'))
}

async fn compile_latex_source(
    tex: &str,
    context_files: &[LatexContextFile],
    signal: Option<&web_sys::AbortSignal>,
) -> Result<CompiledPdfData, CompileDiagnostic> {
    if tex.trim().is_empty() {
        return Err(CompileDiagnostic::no_pages());
    }
    let started = now_ms();
    let Some(win) = web_sys::window() else {
        return Err(CompileDiagnostic {
            message: "Browser window is unavailable for compilation.".to_string(),
            log: String::new(),
            kind: CompileDiagnosticKind::Other,
        });
    };

    let body = serde_json::json!({
        "tex": tex,
        "files": context_files,
    })
    .to_string();

    // Failover belongs to the API. Reposting here starts a second compilation job.
    {
        if signal.map(|s| s.aborted()).unwrap_or(false) {
            return Err(CompileDiagnostic {
                message: "LaTeX compilation timed out. Please try again.".to_string(),
                log: "COMPILATION_TIMEOUT".to_string(),
                kind: CompileDiagnosticKind::Other,
            });
        }

        let opts = web_sys::RequestInit::new();
        opts.set_method("POST");
        if let Some(sig) = signal {
            opts.set_signal(Some(sig));
        }
        if let Ok(headers) = web_sys::Headers::new() {
            let _ = headers.set("Content-Type", "application/json");
            opts.set_headers(&headers);
        }
        opts.set_body(&wasm_bindgen::JsValue::from_str(&body));

        let Ok(req) = web_sys::Request::new_with_str_and_init("/api/latex-compile", &opts) else {
            return Err(CompileDiagnostic {
                message: "Failed to build compilation request. Your source was not changed."
                    .to_string(),
                log: String::new(),
                kind: CompileDiagnosticKind::Other,
            });
        };

        match JsFuture::from(win.fetch_with_request(&req)).await {
            Ok(resp_val) => {
                let Ok(resp) = resp_val.dyn_into::<web_sys::Response>() else {
                    return Err(CompileDiagnostic {
                        message: "LaTeX compiler returned an invalid response. Your source was not changed.".to_string(),
                        log: String::new(),
                        kind: CompileDiagnosticKind::Other,
                    });
                };

                if resp.status() == 204 {
                    return Err(CompileDiagnostic::no_pages());
                }
                if resp.ok() {
                    if let Ok(ab_prom) = resp.array_buffer() {
                        if let Ok(ab) = JsFuture::from(ab_prom).await {
                            let bytes = js_sys::Uint8Array::new(&ab).to_vec();
                            if bytes.starts_with(b"%PDF-") {
                                let url =
                                    create_blob_url(&bytes, "application/pdf").unwrap_or_default();
                                let engine = resp
                                    .headers()
                                    .get("X-LaTeX-Engine")
                                    .ok()
                                    .flatten()
                                    .unwrap_or_else(|| "pdflatex".to_string());
                                let via_hdr = resp
                                    .headers()
                                    .get("X-LaTeX-Via")
                                    .ok()
                                    .flatten()
                                    .unwrap_or_default();
                                return Ok(CompiledPdfData {
                                    bytes,
                                    url,
                                    engine,
                                    via: if via_hdr == "remote" { "web" } else { "server" },
                                    duration_ms: now_ms().saturating_sub(started),
                                });
                            }
                        }
                    }
                    return Err(CompileDiagnostic {
                        message: "LaTeX compiler returned an invalid PDF response. Your source was not changed.".to_string(),
                        log: String::new(),
                        kind: CompileDiagnosticKind::Other,
                    });
                }

                let status = resp.status();
                let raw = if let Ok(tp) = resp.text() {
                    JsFuture::from(tp)
                        .await
                        .ok()
                        .and_then(|v| v.as_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };

                #[derive(Deserialize)]
                struct ErrJson {
                    error: Option<String>,
                    log: Option<String>,
                }

                let parsed = serde_json::from_str::<ErrJson>(&raw).ok();
                let default_msg = if status == 504 {
                    "LaTeX compilation timed out. Your source was not changed. Please try again."
                        .to_string()
                } else if matches!(status, 502 | 503) {
                    "The online LaTeX compiler is temporarily unavailable. Your source was not changed. Please try again."
                        .to_string()
                } else if matches!(status, 404 | 405) {
                    "The LaTeX compilation API endpoint is unavailable in this environment. Your source was not changed."
                        .to_string()
                } else if status == 413 {
                    "LaTeX source exceeds the maximum size limit. Your source was not changed."
                        .to_string()
                } else {
                    "LaTeX compilation failed.".to_string()
                };

                let msg = parsed
                    .as_ref()
                    .and_then(|p| p.error.clone())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(default_msg);

                let log = match parsed.and_then(|p| p.log) {
                    Some(l) => l,
                    None if status == 504 => "COMPILATION_TIMEOUT".to_string(),
                    None if status == 422 && !raw.trim_start().starts_with('{') => raw,
                    None => String::new(),
                };

                if status == 422 && has_no_tex_pages(&log) {
                    return Err(CompileDiagnostic::no_pages());
                }
                let kind = if status == 422 && has_fatal_tex_error(&log) {
                    CompileDiagnosticKind::Syntax
                } else {
                    CompileDiagnosticKind::Other
                };
                Err(CompileDiagnostic { message: msg, log, kind })
            }
            Err(_) => {
                if signal.map(|s| s.aborted()).unwrap_or(false) {
                    return Err(CompileDiagnostic {
                        message: "LaTeX compilation timed out. Your source was not changed. Please try again."
                            .to_string(),
                        log: "COMPILATION_TIMEOUT".to_string(),
                        kind: CompileDiagnosticKind::Other,
                    });
                }
                Err(CompileDiagnostic {
                    message: "Could not reach the LaTeX compilation service. Check your connection and try again. Your source was not changed.".to_string(),
                    log: String::new(),
                    kind: CompileDiagnosticKind::Other,
                })
            }
        }
    }
}

/* --------------------------------------------------------------------------
   In-App PDF.js Viewer (`LaTeXPdfViewer.tsx` port)
   -------------------------------------------------------------------------- */

#[component]
fn LaTeXPdfPageCard(handle: u32, page_number: u32, scale: Signal<f64>) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let rendered = RwSignal::new(false);

    Effect::new(move |_| {
        let s = scale.get();
        let Some(canvas) = canvas_ref.get() else {
            return;
        };
        rendered.set(false);
        wasm_bindgen_futures::spawn_local(async move {
            let web_canvas: &web_sys::HtmlCanvasElement = &canvas;
            if render_pdf_page_to_canvas(handle, page_number, s, web_canvas)
                .await
                .is_ok()
            {
                rendered.set(true);
            }
        });
    });

    view! {
        <div
            id=format!("latex-pdf-page-{page_number}")
            class="latex-pdf-page-card"
            style="width: max-content; margin: 0 auto 20px auto; position: relative;"
        >
            <div
                class="latex-pdf-page-inner"
                style="box-shadow: 0 4px 18px rgba(0,0,0,0.2), 0 1px 4px rgba(0,0,0,0.12); border-radius: 2px; background: #ffffff; overflow: hidden; display: flex; justify-content: center; align-items: center; min-width: 100px; min-height: 140px;"
            >
                <canvas node_ref=canvas_ref style="display: block; max-width: 100%;" />
                {move || (!rendered.get()).then(|| view! {
                    <div style="position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; background: #fafafa; color: #888; font-size: 12px;">
                        <Icon kind=IconKind::Loader2 size=16 class="spinner" />
                        <span style="margin-left: 6px;">{format!("Page {page_number}…")}</span>
                    </div>
                })}
            </div>
            <div style="text-align: center; margin-top: 6px; font-size: 11px; font-weight: 500; color: var(--secondary);">
                {page_number}
            </div>
        </div>
    }
}

#[component]
fn LaTeXPdfViewer(
    pdf_bytes: Signal<Option<Vec<u8>>>,
    sync_mode: RwSignal<bool>,
    sync_scroll_lock: RwSignal<bool>,
    editor_ref: NodeRef<leptos::html::Textarea>,
    gutter_ref: NodeRef<leptos::html::Div>,
    num_pages: RwSignal<u32>,
    current_page: RwSignal<u32>,
    loading: RwSignal<bool>,
    zoom_scale: RwSignal<f64>,
) -> impl IntoView {
    let doc_handle = RwSignal::new(Option::<u32>::None);
    let error = RwSignal::new(Option::<String>::None);
    let scroll_area_ref = NodeRef::<leptos::html::Div>::new();

    Effect::new(move |_| {
        let Some(bytes) = pdf_bytes.get() else {
            return;
        };
        if let Some(old) = doc_handle.get_untracked() {
            close_pdf_document(old);
        }
        loading.set(true);
        error.set(None);
        wasm_bindgen_futures::spawn_local(async move {
            match open_pdf_document(&bytes).await {
                Ok(info) => {
                    doc_handle.set(Some(info.handle));
                    num_pages.set(info.num_pages.max(1));
                    current_page.set(1);
                    loading.set(false);
                }
                Err(e) => {
                    error.set(Some(e));
                    loading.set(false);
                }
            }
        });
    });

    on_cleanup(move || {
        if let Some(h) = doc_handle.try_get_untracked().flatten() {
            close_pdf_document(h);
        }
    });

    let scale_sig = Signal::derive(move || zoom_scale.get());

    view! {
        <div
            id="latex-in-app-pdf-viewer"
            class="latex-in-app-pdf-viewer"
            style="position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--muted); overflow: hidden;"
        >
            <div
                id="latex-pdf-scroll-area"
                node_ref=scroll_area_ref
                class="latex-pdf-scroll-area"
                style="flex: 1; overflow-y: auto; overflow-x: auto; padding: 24px 16px 40px 16px; display: flex; flex-direction: column; align-items: center;"
                on:scroll=move |_| {
                    let Some(area) = scroll_area_ref.get() else { return };
                    let el: &web_sys::Element = &area;
                    let scroll_top = el.scroll_top() as f64;
                    let max_scroll = (el.scroll_height() - el.client_height()).max(1) as f64;
                    let ratio = (scroll_top / max_scroll).clamp(0.0, 1.0);
                    let total = num_pages.get_untracked().max(1);
                    let est_page = ((ratio * ((total - 1) as f64)).round() as u32 + 1).clamp(1, total);
                    if current_page.get_untracked() != est_page {
                        current_page.set(est_page);
                    }
                    if sync_mode.get_untracked() && !sync_scroll_lock.get_untracked() {
                        if let Some(ed) = editor_ref.get() {
                            sync_scroll_lock.set(true);
                            let ed_el: &web_sys::Element = &ed;
                            let ed_max = (ed_el.scroll_height() - ed_el.client_height()).max(0) as f64;
                            let target_top = (ratio * ed_max).round() as i32;
                            ed_el.set_scroll_top(target_top);
                            if let Some(gut) = gutter_ref.get() {
                                let gut_el: &web_sys::Element = &gut;
                                gut_el.set_scroll_top(target_top);
                            }
                            sync_scroll_lock.set(false);
                        }
                    }
                }
            >
                {move || if loading.get() {
                    view! {
                        <div style="margin: auto; display: flex; flex-direction: column; align-items: center; gap: 10px; color: var(--secondary); padding: 32px;">
                            <Icon kind=IconKind::Loader2 size=26 class="spinner" />
                            <span style="font-size: 13px; font-weight: 500;">"Rendering PDF preview…"</span>
                        </div>
                    }.into_any()
                } else if let Some(err) = error.get() {
                    view! {
                        <div style="margin: auto; display: flex; flex-direction: column; align-items: center; gap: 10px; color: var(--danger); padding: 32px; text-align: center; max-width: 360px;">
                            <Icon kind=IconKind::AlertCircle size=30 />
                            <p style="margin: 0; font-size: 13px; font-weight: 600;">{err}</p>
                        </div>
                    }.into_any()
                } else if let Some(handle) = doc_handle.get() {
                    let count = num_pages.get();
                    view! {
                        <div style="display: flex; flex-direction: column; align-items: center; width: 100%;">
                            {(1..=count).map(|p| view! {
                                <LaTeXPdfPageCard handle=handle page_number=p scale=scale_sig />
                            }).collect_view()}
                        </div>
                    }.into_any()
                } else {
                    view! { <div /> }.into_any()
                }}
            </div>
        </div>
    }
}

/* --------------------------------------------------------------------------
   LaTeX Repair Assistant (`LaTeXRepairAssistant.tsx` port)
   -------------------------------------------------------------------------- */

#[component]
fn LaTeXRepairAssistant(
    active_file_id: Memo<Option<String>>,
    file_name: Signal<String>,
    source: Signal<String>,
    context_files: Signal<Vec<LatexContextFile>>,
    diagnostic: RwSignal<Option<CompileDiagnostic>>,
    compiling: RwSignal<bool>,
    repairing: RwSignal<bool>,
    auto_repair: Signal<bool>,
    auto_run_id: RwSignal<u64>,
    on_apply_repair: Callback<LatexAutoRepairResult>,
    on_close: Callback<()>,
) -> impl IntoView {
    let status_msg = RwSignal::new(String::new());
    let error_msg = RwSignal::new(String::new());
    let repair_rounds = RwSignal::new(0usize);
    let automatic_session = RwSignal::new(false);
    let consumed_run_id = RwSignal::new(0u64);
    let abort_ctrl = StoredValue::new_local(Option::<web_sys::AbortController>::None);

    let can_analyze = Signal::derive(move || {
        !repairing.try_get().unwrap_or(false)
            && !compiling.try_get().unwrap_or(false)
            && diagnostic
                .try_get()
                .flatten()
                .map(|d| d.repairable() && is_displayable_compiler_log(&d.log))
                .unwrap_or(false)
    });

    let stop_repair = move || {
        let _ = abort_ctrl.try_update_value(|slot| {
            if let Some(ctrl) = slot.take() {
                ctrl.abort();
            }
        });
        let _ = repairing.try_set(false);
        let _ = status_msg.try_set("Automatic repair stopped. Your source is unchanged.".to_string());
    };

    // Clear stale assistant status/error messages once compilation succeeds
    Effect::new(move |_| {
        if diagnostic.try_get().flatten().is_none() && !repairing.try_get_untracked().unwrap_or(false) {
            let _ = error_msg.try_set(String::new());
        }
    });

    // Abort in-flight automatic repair if auto_repair setting is turned off
    Effect::new(move |_| {
        if !auto_repair.try_get().unwrap_or(false)
            && automatic_session.try_get_untracked().unwrap_or(false)
            && repairing.try_get_untracked().unwrap_or(false)
        {
            stop_repair();
        }
    });

    on_cleanup(move || {
        let _ = abort_ctrl.try_update_value(|slot| {
            if let Some(ctrl) = slot.take() {
                ctrl.abort();
            }
        });
        let _ = repairing.try_set(false);
    });

    let start_repair = move |automatic: bool| {
        let Some(diag) = diagnostic.try_get_untracked().flatten() else {
            return;
        };
        if !can_analyze.try_get_untracked().unwrap_or(false) {
            return;
        }
        let Some(file_id) = active_file_id.try_get_untracked().flatten() else {
            return;
        };
        let Some(mut expected_source) = source.try_get_untracked() else {
            return;
        };
        let Ok(ctrl) = web_sys::AbortController::new() else {
            return;
        };
        let signal = ctrl.signal();
        let _ = abort_ctrl.try_set_value(Some(ctrl));
        let _ = automatic_session.try_set(automatic);
        let mut curr_source = expected_source.clone();
        let fname = file_name.try_get_untracked().unwrap_or_else(|| "main.tex".to_string());
        let ctx_files = context_files.try_get_untracked().unwrap_or_default();
        let mut curr_msg: String = {
            let trimmed = diag.message.trim();
            if trimmed.is_empty() {
                "Compilation failed".to_string()
            } else {
                trimmed.chars().take(2000).collect()
            }
        };
        let mut curr_log: String = {
            let chars: Vec<char> = diag.log.chars().collect();
            let skip = chars.len().saturating_sub(16_000);
            chars[skip..].iter().collect()
        };

        let _ = repairing.try_set(true);
        let _ = repair_rounds.try_set(0);
        let _ = error_msg.try_set(String::new());
        let _ = status_msg.try_set(String::new());

        wasm_bindgen_futures::spawn_local(async move {
            let mut remaining = LATEX_MAX_AUTO_REPAIRS;
            let mut model_offset = 0usize;
            let mut total_applied = 0usize;
            let mut http_rounds = 0usize;
            const MAX_HTTP_ROUNDS: usize = 6;

            loop {
                if signal.aborted() {
                    return;
                }
                let Some(live_source) = source.try_get_untracked() else {
                    break;
                };
                if live_source != expected_source {
                    let _ = error_msg.try_set(
                        "Your project changed during repair. Compile the latest source and try again."
                            .to_string(),
                    );
                    break;
                }
                if !is_online() {
                    let _ = error_msg.try_set(
                        "You're offline. AI repair needs an internet connection — try again once you reconnect."
                            .to_string(),
                    );
                    break;
                }
                http_rounds += 1;
                let req = LatexRepairRequest {
                    source: curr_source.clone(),
                    file_name: fname.clone(),
                    message: curr_msg.clone(),
                    log: curr_log.clone(),
                    files: ctx_files.clone(),
                    remaining_repairs: Some(remaining),
                    model_offset: Some(model_offset),
                };
                if let Err(v_err) = req.validate() {
                    let _ = error_msg.try_set(v_err.to_string());
                    break;
                }
                let Ok(payload) = serde_json::to_string(&req) else {
                    let _ = error_msg.try_set("Could not serialize repair payload.".to_string());
                    break;
                };
                let response = post_json_api_with_signal("/api/latex-repair", &payload, Some(&signal)).await;
                if signal.aborted() {
                    return;
                }
                if active_file_id.try_get_untracked().flatten().as_deref() != Some(file_id.as_str())
                    || source.try_get_untracked().as_deref() != Some(expected_source.as_str())
                {
                    let _ = error_msg.try_set("Your project changed during repair. Compile the latest source and try again.".to_string());
                    break;
                }
                match response {
                    Ok(resp_text) => {
                        match serde_json::from_str::<LatexAutoRepairResult>(&resp_text) {
                            Ok(mut res) => {
                                let made_progress = res.repairs > 0 || res.source != curr_source;
                                total_applied += res.repairs;
                                let _ = repair_rounds.try_set(total_applied);
                                curr_source = res.source.clone();

                                let should_stop = res.success
                                    || res.continue_repair != Some(true)
                                    || remaining <= 1
                                    || http_rounds >= MAX_HTTP_ROUNDS
                                    || !made_progress;

                                // Always sync updated source/diagnostics into the editor so partial fixes are never lost
                                expected_source = res.source.clone();

                                if should_stop {
                                    res.repairs = total_applied;
                                    if res.success {
                                        let _ = status_msg.try_set(res.message.clone());
                                    } else {
                                        let _ = error_msg.try_set(res.message.clone());
                                    }
                                    on_apply_repair.run(res);
                                    break;
                                }

                                // Apply intermediate progress before continuing
                                on_apply_repair.run(res.clone());

                                remaining = remaining.saturating_sub(res.repairs.max(1));
                                model_offset = res.model_offset.unwrap_or(0);
                                let next_msg = res.message.trim();
                                if !next_msg.is_empty() {
                                    curr_msg = next_msg.chars().take(2000).collect();
                                }
                                if !res.log.trim().is_empty() {
                                    let chars: Vec<char> = res.log.chars().collect();
                                    let skip = chars.len().saturating_sub(16_000);
                                    curr_log = chars[skip..].iter().collect();
                                }
                            }
                            Err(_) => {
                                let _ = error_msg.try_set(
                                    "Unexpected response from /api/latex-repair.".to_string(),
                                );
                                break;
                            }
                        }
                    }
                    Err(err) => {
                        if err == "__ABORTED__" || signal.aborted() {
                            let _ = status_msg.try_set(
                                "Automatic repair stopped. Your source is unchanged.".to_string(),
                            );
                        } else {
                            let _ = error_msg.try_set(err);
                        }
                        break;
                    }
                }
            }
            let _ = abort_ctrl.try_set_value(None);
            let _ = repairing.try_set(false);
        });
    };

    // Auto-trigger repair when `auto_run_id` advances and `auto_repair` is enabled
    Effect::new(move |_| {
        let run_id = auto_run_id.try_get().unwrap_or(0);
        if run_id > 0
            && run_id != consumed_run_id.try_get_untracked().unwrap_or(0)
            && auto_repair.try_get().unwrap_or(false)
            && can_analyze.try_get().unwrap_or(false)
        {
            let _ = consumed_run_id.try_set(run_id);
            start_repair(true);
        }
    });

    view! {
        <aside class="latex-repair" aria-labelledby="latex-assistant-title" aria-describedby="latex-assistant-description">
            <header class="latex-repair-head">
                <div>
                    <Icon kind=IconKind::Sparkles size=16 />
                    <strong id="latex-assistant-title">"LaTeX assistant"</strong>
                </div>
                <button
                    type="button"
                    class="icon-button"
                    aria-label="Close LaTeX assistant"
                    on:click=move |_| on_close.run(())
                >
                    <Icon kind=IconKind::X size=15 />
                </button>
            </header>
            <div class="latex-repair-body">
                <p id="latex-assistant-description">
                    {move || {
                        let diag = diagnostic.try_get().flatten();
                        let timed_out = diag.as_ref().map(|d| is_compiler_timeout(&d.log)).unwrap_or(false);
                        if repairing.try_get().unwrap_or(false) {
                            "The assistant is fixing errors and recompiling in the background."
                        } else if compiling.try_get().unwrap_or(false) {
                            "Waiting for compiler output…"
                        } else if timed_out {
                            "The compiler timed out before producing a TeX error log. Retry Compile first."
                        } else if diag
                            .as_ref()
                            .map(|d| d.repairable() && is_displayable_compiler_log(&d.log))
                            .unwrap_or(false)
                        {
                            "The assistant applies all safe fixes together, recompiles, and automatically handles newly revealed errors in the same session."
                        } else if diag.is_some() {
                            "No repairable syntax error was reported. Check the compiler details in Preview before retrying; your source has not been changed."
                        } else {
                            "No compilation errors to fix. Compile your document first if you have made changes."
                        }
                    }}
                </p>
                <div aria-live="polite" aria-busy=move || repairing.try_get().unwrap_or(false).to_string()>
                    {move || repairing.try_get().unwrap_or(false).then(|| view! {
                        <p class="latex-repair-progress">
                            <Icon kind=IconKind::RefreshCcw size=14 class="spinner" />
                            " "
                            {move || {
                                let n = repair_rounds.try_get().unwrap_or(0);
                                if n > 0 {
                                    format!("{n} repair rounds applied. Checking remaining errors…")
                                } else {
                                    "Analyzing and fixing all reported errors…".to_string()
                                }
                            }}
                        </p>
                    })}
                    {move || {
                        let e = error_msg.try_get().unwrap_or_default();
                        (!e.is_empty()).then(|| view! {
                            <div role="status">
                                <p>"Automatic repair paused. Your source is preserved."</p>
                                <details><summary>"Repair details"</summary><p>{e}</p></details>
                            </div>
                        })
                    }}
                    {move || {
                        let s = status_msg.try_get().unwrap_or_default();
                        (!s.is_empty()).then(|| view! { <p>{s}</p> })
                    }}
                </div>
                <footer class="latex-repair-actions">
                    {move || if repairing.try_get().unwrap_or(false) {
                        view! {
                            <button
                                type="button"
                                class="btn btn-sm"
                                on:click=move |_| stop_repair()
                            >
                                <Icon kind=IconKind::X size=14 />
                                "Stop repair"
                            </button>
                        }.into_any()
                    } else {
                        view! {
                            <button
                                type="button"
                                class="btn primary btn-sm"
                                disabled=move || !can_analyze.try_get().unwrap_or(false)
                                on:click=move |_| start_repair(false)
                            >
                                <Icon kind=IconKind::Sparkles size=14 />
                                "Analyze and fix errors"
                            </button>
                        }.into_any()
                    }}
                </footer>
            </div>
        </aside>
    }
}

/* --------------------------------------------------------------------------
   Virtual Subfolder Tree Builder for Scoped Single-Project Explorer
   -------------------------------------------------------------------------- */

#[derive(Debug, Clone)]
struct VirtualDir {
    name: String,
    path: String,
    dirs: Vec<VirtualDir>,
    files: Vec<LatexFileNode>,
}

fn build_virtual_tree(files: &[LatexFileNode]) -> VirtualDir {
    #[derive(Default)]
    struct Builder {
        dirs: BTreeMap<String, Builder>,
        files: Vec<LatexFileNode>,
    }

    impl Builder {
        fn insert(&mut self, parts: &[&str], file: LatexFileNode) {
            if parts.len() <= 1 {
                self.files.push(file);
            } else {
                self.dirs
                    .entry(parts[0].to_string())
                    .or_default()
                    .insert(&parts[1..], file);
            }
        }

        fn into_dir(self, name: String, path: String) -> VirtualDir {
            let dirs = self
                .dirs
                .into_iter()
                .map(|(seg, sub)| {
                    let sub_path = if path.is_empty() {
                        seg.clone()
                    } else {
                        format!("{path}/{seg}")
                    };
                    sub.into_dir(seg, sub_path)
                })
                .collect();
            let mut files = self.files;
            files.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            VirtualDir {
                name,
                path,
                dirs,
                files,
            }
        }
    }

    let mut root = Builder::default();
    for file in files {
        let trimmed = file.name.trim_matches('/');
        let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        root.insert(&parts, file.clone());
    }
    root.into_dir(String::new(), String::new())
}

fn collect_virtual_dir_paths(dir: &VirtualDir, out: &mut Vec<String>) {
    if !dir.path.is_empty() {
        out.push(dir.path.clone());
    }
    for sub in &dir.dirs {
        collect_virtual_dir_paths(sub, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_virtual_dir(
    dir: VirtualDir,
    depth: usize,
    main_file_id: Memo<Option<String>>,
    collapsed_dirs: RwSignal<HashSet<String>>,
    selected_file_ids: RwSignal<HashSet<String>>,
    on_open_file: Callback<String>,
    on_new_file_in_dir: Callback<String>,
    on_duplicate: Callback<String>,
    on_move_file: Callback<String>,
    on_rename_file: Callback<(String, String)>,
    on_delete_file: Callback<(String, String)>,
) -> AnyView {
    let dir_views: Vec<AnyView> = dir
        .dirs
        .into_iter()
        .map(|sub| {
            let sub_path = sub.path.clone();
            let sub_path_cls = sub.path.clone();
            let sub_path_toggle = sub.path.clone();
            let sub_path_toggle_key = sub.path.clone();
            let sub_path_new = sub.path.clone();
            let sub_path_body = sub.path.clone();
            let sub_name = sub.name.clone();
            let sub_for_children = sub.clone();
            view! {
                <div>
                    <div
                        class=move || {
                            if !collapsed_dirs.get().contains(&sub_path_cls) {
                                "latex-tree-row vdir open"
                            } else {
                                "latex-tree-row vdir"
                            }
                        }
                        style=format!("padding-left: {}px;", 8 + depth * 14)
                        role="button"
                        tabindex="0"
                        title=sub_path
                        on:click=move |_| {
                            collapsed_dirs.update(|set| {
                                if !set.remove(&sub_path_toggle) {
                                    set.insert(sub_path_toggle.clone());
                                }
                            });
                        }
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            if ev.is_composing() || ev.key_code() == 229 { return; }
                            if ev.key() == "Enter" || ev.key() == " " {
                                ev.prevent_default();
                                collapsed_dirs.update(|set| {
                                    if !set.remove(&sub_path_toggle_key) {
                                        set.insert(sub_path_toggle_key.clone());
                                    }
                                });
                            }
                        }
                    >
                        <Icon kind=IconKind::ChevronRight size=13 class="latex-chevron" />
                        <Icon kind=IconKind::Folder size=14 class="latex-tree-icon" />
                        <span class="latex-tree-name">{sub_name}</span>
                        <span class="latex-tree-actions">
                            <button
                                type="button"
                                class="latex-tree-action"
                                title="New file in this subfolder"
                                on:click=move |ev| {
                                    ev.stop_propagation();
                                    on_new_file_in_dir.run(format!("{sub_path_new}/untitled.tex"));
                                }
                            >
                                <Icon kind=IconKind::Plus size=12 />
                            </button>
                        </span>
                    </div>
                    {move || {
                        (!collapsed_dirs.get().contains(&sub_path_body)).then(|| {
                            render_virtual_dir(
                                sub_for_children.clone(),
                                depth + 1,
                                main_file_id,
                                collapsed_dirs,
                                selected_file_ids,
                                on_open_file,
                                on_new_file_in_dir,
                                on_duplicate,
                                on_move_file,
                                on_rename_file,
                                on_delete_file,
                            )
                        })
                    }}
                </div>
            }
            .into_any()
        })
        .collect();

    let file_views: Vec<AnyView> = dir
        .files
        .into_iter()
        .map(|file| {
            let fid = file.id.clone();
            let fid_open = file.id.clone();
            let fid_open_key = file.id.clone();
            let fid_check = file.id.clone();
            let fid_check_toggle = file.id.clone();
            let fid_main = file.id.clone();
            let fid_dup = file.id.clone();
            let fid_move = file.id.clone();
            let fid_ren = file.id.clone();
            let fid_del = file.id.clone();
            let full_name = file.name.clone();
            let fname_ren = file.name.clone();
            let fname_del = file.name.clone();
            let display_name = file
                .name
                .rsplit('/')
                .next()
                .unwrap_or(&file.name)
                .to_string();

            view! {
                <div
                    class=move || {
                        if main_file_id.get().as_deref() == Some(fid.as_str()) {
                            "latex-tree-row file active"
                        } else {
                            "latex-tree-row file"
                        }
                    }
                    style=format!("padding-left: {}px;", 8 + depth * 14)
                    role="button"
                    tabindex="0"
                    title=full_name
                    on:click=move |_| on_open_file.run(fid_open.clone())
                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                        if ev.is_composing() || ev.key_code() == 229 { return; }
                        if ev.key() == "Enter" || ev.key() == " " {
                            ev.prevent_default();
                            on_open_file.run(fid_open_key.clone());
                        }
                    }
                >
                    <input
                        type="checkbox"
                        class="latex-tree-check"
                        checked=move || selected_file_ids.get().contains(&fid_check)
                        on:click=move |ev| ev.stop_propagation()
                        on:change=move |_| {
                            selected_file_ids.update(|set| {
                                if !set.remove(&fid_check_toggle) {
                                    set.insert(fid_check_toggle.clone());
                                }
                            });
                        }
                    />
                    <Icon kind=IconKind::FileCode2 size=14 class="latex-tree-icon" />
                    <span class="latex-tree-name">{display_name}</span>
                    {move || {
                        (main_file_id.get().as_deref() == Some(fid_main.as_str())).then(|| view! {
                            <span class="latex-main-badge" title="Compile entry file">"Main"</span>
                        })
                    }}
                    <span class="latex-tree-actions">
                        <button
                            type="button"
                            class="latex-tree-action"
                            title="Duplicate file"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                on_duplicate.run(fid_dup.clone());
                            }
                        >
                            <Icon kind=IconKind::Copy size=12 />
                        </button>
                        <button
                            type="button"
                            class="latex-tree-action"
                            title="Move file to another project"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                on_move_file.run(fid_move.clone());
                            }
                        >
                            <Icon kind=IconKind::FolderInput size=12 />
                        </button>
                        <button
                            type="button"
                            class="latex-tree-action"
                            title="Rename file"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                on_rename_file.run((fid_ren.clone(), fname_ren.clone()));
                            }
                        >
                            <Icon kind=IconKind::Pencil size=12 />
                        </button>
                        <button
                            type="button"
                            class="latex-tree-action"
                            title="Delete file"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                on_delete_file.run((fid_del.clone(), fname_del.clone()));
                            }
                        >
                            <Icon kind=IconKind::Trash2 size=12 />
                        </button>
                    </span>
                </div>
            }
            .into_any()
        })
        .collect();

    view! {
        <>
            {dir_views}
            {file_views}
        </>
    }
    .into_any()
}

/* --------------------------------------------------------------------------
   Main 2-Mode `LaTeXStudio` Component (Projects Hub <-> Scoped Project IDE)
   -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameMode {
    NewFile,
    NewSubfolder,
    RenameNode,
    RenameToolbar,
}

fn focus_left_control(ev: &web_sys::FocusEvent) -> bool {
    let control = ev.current_target().and_then(|el| el.dyn_into::<web_sys::Node>().ok());
    let next = ev.related_target().and_then(|el| el.dyn_into::<web_sys::Node>().ok());
    matches!((control, next), (Some(control), Some(next)) if !control.contains(Some(&next)))
}

#[derive(Debug, Clone)]
struct NamePrompt {
    mode: NameMode,
    target_id: Option<String>,
}

#[derive(Debug, Clone)]
struct DeletePrompt {
    kind: &'static str, // "file" | "selection"
    id: String,
    label: String,
    extra: String,
}

#[component]
pub fn LaTeXStudio(
    workspace: RwSignal<LatexWorkspaceState>,
    opened_project_id: RwSignal<Option<String>>,
    auto_repair: Signal<bool>,
) -> impl IntoView {
    let active_project_exists = Memo::new(move |_| {
        opened_project_id
            .get()
            .is_some_and(|pid| find_project(&workspace.get().tree, &pid).is_some())
    });

    Effect::new(move |_| {
        if opened_project_id.get().is_some() && !active_project_exists.get() {
            opened_project_id.set(None);
        }
    });

    view! {
        {move || if active_project_exists.get() {
            view! {
                <LaTeXProjectEditor
                    workspace=workspace
                    opened_project_id=opened_project_id
                    auto_repair=auto_repair
                />
            }.into_any()
        } else {
            view! {
                <LatexProjectsHub
                    workspace=workspace
                    on_open_project=Callback::new(move |pid| opened_project_id.set(Some(pid)))
                />
            }.into_any()
        }}
    }
}

#[component]
fn LaTeXProjectEditor(
    workspace: RwSignal<LatexWorkspaceState>,
    opened_project_id: RwSignal<Option<String>>,
    auto_repair: Signal<bool>,
) -> impl IntoView {
    let toast = use_toast();
    let auth = use_auth();
    let online = use_online_status();

    let side_open = RwSignal::new(true);
    let mobile_pane = RwSignal::new("editor"); // "files" | "editor" | "preview"
    let collapsed_dirs = RwSignal::new(HashSet::<String>::new());
    let selected_file_ids = RwSignal::new(HashSet::<String>::new());
    let project_switcher_open = RwSignal::new(false);

    let auto_compile = RwSignal::new(get_latex_autocompile());
    let auto_compile_gen = RwSignal::new(0u64);
    let auto_compile_timer = RwSignal::new(Option::<i32>::None);
    let cloud_save_timer = RwSignal::new(Option::<i32>::None);
    let pending_auto_compile = RwSignal::new(false);
    let compile_seq = RwSignal::new(0u64);
    let last_compiled_sig = RwSignal::new(Option::<String>::None);
    let compile_abort_ctrl = StoredValue::new_local(Option::<web_sys::AbortController>::None);
    let auto_run_id = RwSignal::new(0u64);
    let last_auto_repair_sig = RwSignal::new(String::new());

    // Live sync `auto_compile` when SettingsModal dispatches `LATEX_AUTOCOMPILE_EVENT`
    if let Some(win) = web_sys::window() {
        use wasm_bindgen::JsCast;
        let win_rm = win.clone();
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            let enabled = get_latex_autocompile();
            auto_compile.set(enabled);
            if !enabled {
                if let Some(id) = auto_compile_timer.get_untracked() {
                    if let Some(w) = web_sys::window() {
                        w.clear_timeout_with_handle(id);
                    }
                    auto_compile_timer.set(None);
                }
                auto_compile_gen.update(|g| *g = g.wrapping_add(1));
                pending_auto_compile.set(false);
            }
        });
        let _ = win.add_event_listener_with_callback(
            LATEX_AUTOCOMPILE_EVENT,
            cb.as_ref().unchecked_ref(),
        );
        let cb_stored = StoredValue::new_local(Some(cb));
        on_cleanup(move || {
            let _ = cb_stored.try_update_value(|slot| {
                if let Some(c) = slot.take() {
                    let _ = win_rm.remove_event_listener_with_callback(
                        LATEX_AUTOCOMPILE_EVENT,
                        c.as_ref().unchecked_ref(),
                    );
                }
            });
            let _ = compile_abort_ctrl.try_update_value(|slot| {
                if let Some(ctrl) = slot.take() {
                    ctrl.abort();
                }
            });
            if let Some(id) = auto_compile_timer.try_get_untracked().flatten() {
                if let Some(w) = web_sys::window() {
                    w.clear_timeout_with_handle(id);
                }
            }
            if let Some(id) = cloud_save_timer.try_get_untracked().flatten() {
                if let Some(w) = web_sys::window() {
                    w.clear_timeout_with_handle(id);
                }
                if let (Some(u), Some(ws)) = (
                    auth.user.try_get_untracked().flatten(),
                    workspace.try_get_untracked(),
                ) {
                    enqueue_cloud_save(u.uid, u.email, ws, HashSet::new(), |_| {});
                }
            }
        });
    }
    let sync_mode = RwSignal::new(get_latex_sync_mode());
    let sync_scroll_lock = RwSignal::new(false);
    let split_ratio = RwSignal::new(
        storage_get(SPLIT_KEY)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|&v| (0.15..=0.85).contains(&v))
            .unwrap_or(0.5),
    );
    let side_width = RwSignal::new(
        storage_get(SIDE_W_KEY)
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|&v| (180..=420).contains(&v))
            .unwrap_or(248),
    );
    let drag_divider = RwSignal::new(Option::<&'static str>::None); // "side" | "main"
    let split_ref = NodeRef::<leptos::html::Div>::new();
    let editor_ref = NodeRef::<leptos::html::Textarea>::new();
    let gutter_ref = NodeRef::<leptos::html::Div>::new();

    let compiling = RwSignal::new(false);
    let repairing = RwSignal::new(false);
    let compiled_pdf = RwSignal::new(Option::<CompiledPdfData>::None);
    let compile_error = RwSignal::new(Option::<CompileDiagnostic>::None);
    let pdf_num_pages = RwSignal::new(0u32);
    let pdf_current_page = RwSignal::new(1u32);
    let pdf_loading = RwSignal::new(true);
    let pdf_zoom_scale = RwSignal::new(1.0f64);
    let scroll_pdf_to = move |target: u32| {
        let p = target.clamp(1, pdf_num_pages.get_untracked().max(1));
        pdf_current_page.set(p);
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.get_element_by_id(&format!("latex-pdf-page-{p}")) {
                el.scroll_into_view();
            }
        }
    };
    let show_log = RwSignal::new(false);
    let assistant_open = RwSignal::new(false);
    let cloud_status = RwSignal::new("local"); // "synced" | "syncing" | "error" | "local"

    let account_menu_open = RwSignal::new(false);
    let import_modal_open = RwSignal::new(false);
    let dropped_import_payload = RwSignal::new(Option::<(Vec<ExtractedCodeFile>, String)>::None);
    let studio_drag_over = RwSignal::new(false);
    let batch_pdf_busy = RwSignal::new(Option::<String>::None);
    let auth_modal_open = RwSignal::new(false);
    let auth_modal_mode = RwSignal::new(AuthMode::SignIn);

    let cancel_cloud_save_timer = move || {
        if let Some(id) = cloud_save_timer.get_untracked() {
            if let Some(w) = web_sys::window() {
                w.clear_timeout_with_handle(id);
            }
            cloud_save_timer.set(None);
        }
    };

    // Keep account popover and cloud status clean on login/logout transitions
    Effect::new(move |_| {
        let signed_in = auth.user.get().is_some();
        cancel_cloud_save_timer();
        account_menu_open.set(false);
        if signed_in {
            auth_modal_open.set(false);
            if cloud_status.get_untracked() == "local" {
                cloud_status.set("synced");
            }
        } else {
            cloud_status.set("local");
        }
    });
    let profile_open = RwSignal::new(false);
    let confirm_clear = RwSignal::new(false);
    let name_prompt = RwSignal::new(Option::<NamePrompt>::None);
    let name_input = RwSignal::new(String::new());
    let move_dialog = RwSignal::new(Option::<String>::None); // file_id
    let move_target_sel = RwSignal::new(String::new());
    let delete_prompt = RwSignal::new(Option::<DeletePrompt>::None);

    // Ensure opened project has an active file and reset project-local state on project switch
    Effect::new(move |prev_pid: Option<Option<String>>| {
        let pid_opt = opened_project_id.get();
        let switched = prev_pid.as_ref() != Some(&pid_opt);
        if let Some(ref pid) = pid_opt {
            if switched {
                project_switcher_open.set(false);
                selected_file_ids.set(HashSet::new());
                collapsed_dirs.set(HashSet::new());
                compile_error.set(None);
                last_compiled_sig.set(None);
                if let Some(old) = compiled_pdf.get_untracked() {
                    revoke_blob_url(&old.url);
                }
                compiled_pdf.set(None);
            }
            let mut created_ws = None;
            workspace.update(|ws| {
                if let Some(proj) = find_project(&ws.tree, pid) {
                    let active_in_proj = ws
                        .active_file_id
                        .as_deref()
                        .is_some_and(|fid| proj.files.iter().any(|f| f.id == fid));
                    if !active_in_proj {
                        if let Some(entry_id) = resolve_main_file_id(proj) {
                            ws.active_file_id = Some(entry_id);
                        } else {
                            let (next_tree, file) = add_file(
                                &ws.tree,
                                pid,
                                next_uid("file"),
                                "main.tex".to_string(),
                                Some(DEFAULT_BLANK_LATEX.to_string()),
                                now_ms(),
                            );
                            ws.tree = next_tree;
                            ws.active_file_id = Some(file.id);
                            created_ws = Some(ws.clone());
                        }
                    }
                }
            });
            if let Some(ws_snap) = created_ws {
                if let Some(u) = auth.user.get_untracked() {
                    enqueue_cloud_save(u.uid, u.email, ws_snap, HashSet::new(), |_| {});
                } else {
                    save_local_workspace(&ws_snap);
                }
            }
        }
        pid_opt
    });

    let save_ws_cache_only = move |ws: &LatexWorkspaceState| {
        if let Some(u) = auth.user.get_untracked() {
            write_cloud_cache(&u.uid, ws);
            bump_workspace_revision();
        } else {
            save_local_workspace(ws);
        }
    };

    let persist_ws = move |mut next_ws: LatexWorkspaceState, deleted: HashSet<String>| {
        cancel_cloud_save_timer();
        let scoped_pid = opened_project_id.get_untracked();
        next_ws.active_file_id = next_ws
            .active_file_id
            .filter(|id| {
                find_file_location(&next_ws.tree, id)
                    .is_some_and(|(p, _)| scoped_pid.as_deref().map_or(true, |sp| p.id == sp))
            })
            .or_else(|| {
                scoped_pid
                    .as_deref()
                    .and_then(|sp| find_project(&next_ws.tree, sp))
                    .and_then(resolve_main_file_id)
            })
            .or_else(|| first_file_id(&next_ws.tree));
        workspace.set(next_ws.clone());
        if let Some(u) = auth.user.get_untracked() {
            cloud_status.set("syncing");
            enqueue_cloud_save(u.uid, u.email, next_ws, deleted, move |st| {
                let _ = cloud_status.try_set(st);
            });
        } else {
            save_local_workspace(&next_ws);
            cloud_status.set("local");
        }
    };

    let schedule_cloud_save = move || {
        let Some(u) = auth.user.get_untracked() else {
            cloud_status.set("local");
            return;
        };
        cancel_cloud_save_timer();
        cloud_status.set("syncing");
        let uid = u.uid;
        let email = u.email;
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once(move || {
                cloud_save_timer.set(None);
                let Some(curr_u) = auth.user.get_untracked() else {
                    let _ = cloud_status.try_set("local");
                    return;
                };
                if curr_u.uid != uid {
                    return;
                }
                let ws = workspace.get_untracked();
                enqueue_cloud_save(uid, email, ws, HashSet::new(), move |st| {
                    let _ = cloud_status.try_set(st);
                });
            });
            if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                650,
            ) {
                cloud_save_timer.set(Some(id));
                cb.forget();
            }
        }
    };

    let active_project = Signal::derive(move || {
        let pid = opened_project_id.get()?;
        find_project(&workspace.get().tree, &pid).cloned()
    });

    let active_location = Signal::derive(move || {
        let ws = workspace.get();
        let pid = opened_project_id.get()?;
        let proj = find_project(&ws.tree, &pid)?;
        let file = ws
            .active_file_id
            .as_deref()
            .and_then(|fid| proj.files.iter().find(|f| f.id == fid))
            .or_else(|| {
                resolve_main_file_id(proj)
                    .and_then(|mid| proj.files.iter().find(|f| f.id == mid))
            })
            .or_else(|| proj.files.first())?;
        Some((proj.clone(), file.clone()))
    });

    let compile_target_location = Signal::derive(move || active_location.get());

    let compile_target_file_id =
        Memo::new(move |_| compile_target_location.get().map(|(_, file)| file.id));

    let flat_sidebar_files = Signal::derive(move || {
        let Some(proj) = active_project.get() else {
            return Vec::new();
        };
        proj.files
            .into_iter()
            .map(|f| (f.id, f.name, f.content))
            .collect::<Vec<(String, String, String)>>()
    });

    // Automatically trigger repair session when a fatal TeX error arrives and `auto_repair` is enabled
    Effect::new(move |_| {
        let Some(diag) = compile_error.get() else {
            return;
        };
        if !diag.repairable() || diag.log.trim().is_empty() || is_compiler_timeout(&diag.log) {
            return;
        }
        if !auto_repair.get() || repairing.get_untracked() || compiling.get_untracked() {
            return;
        }
        let src_now = compile_target_location
            .get_untracked()
            .map(|(_, f)| f.content)
            .unwrap_or_default();
        let log_tail: String = {
            let chars: Vec<char> = diag.log.chars().collect();
            let skip = chars.len().saturating_sub(512);
            chars[skip..].iter().collect()
        };
        let sig = format!("{}::{}", src_now.len(), log_tail);
        if last_auto_repair_sig.get_untracked() == sig {
            return;
        }
        last_auto_repair_sig.set(sig);
        assistant_open.set(true);
        auto_run_id.update(|n| *n = n.wrapping_add(1));
    });

    fn run_compile_impl(
        compiling: RwSignal<bool>,
        repairing: RwSignal<bool>,
        pending_auto_compile: RwSignal<bool>,
        auto_compile: RwSignal<bool>,
        compile_seq: RwSignal<u64>,
        last_compiled_sig: RwSignal<Option<String>>,
        compile_abort_ctrl: StoredValue<Option<web_sys::AbortController>, LocalStorage>,
        compile_target_location: Signal<Option<(LatexProjectNode, LatexFileNode)>>,
        compiled_pdf: RwSignal<Option<CompiledPdfData>>,
        compile_error: RwSignal<Option<CompileDiagnostic>>,
        show_log: RwSignal<bool>,
        assistant_open: RwSignal<bool>,
        auth_user_uid: Option<String>,
        toast: crate::components::toast::ToastContext,
        quiet: bool,
    ) {
        if repairing.get_untracked() {
            if quiet {
                pending_auto_compile.set(true);
            }
            return;
        }
        if compiling.get_untracked() {
            if quiet { pending_auto_compile.set(true); }
            return;
        }
        let Some((proj, file)) = compile_target_location.get_untracked() else {
            if !quiet {
                toast.error("Create or select a .tex file first.");
            }
            return;
        };
        let tex = file.content.clone();
        let fname = file.name.clone();
        let fid = file.id.clone();
        let ctx_files = collect_project_context_files(&proj, &fid);

        let sig = compute_compile_signature(&fid, &tex, &ctx_files);
        if quiet
            && last_compiled_sig.get_untracked().as_deref() == Some(sig.as_str())
            && (compiled_pdf.get_untracked().is_some()
                || compile_error.with_untracked(|diag| {
                    diag.as_ref().is_some_and(|d| d.kind == CompileDiagnosticKind::NoPages)
                }))
        {
            return;
        }

        let my_seq = compile_seq.get_untracked().wrapping_add(1);
        compile_seq.set(my_seq);

        let abort_ctrl = web_sys::AbortController::new().ok();
        let abort_signal = abort_ctrl.as_ref().map(|c| c.signal());
        let timeout_handle = if let (Some(win), Some(ctrl)) = (web_sys::window(), abort_ctrl.as_ref()) {
            let ctrl_clone = ctrl.clone();
            let cb = wasm_bindgen::closure::Closure::once(move || {
                ctrl_clone.abort();
            });
            let handle = win
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    CLIENT_COMPILE_TIMEOUT_MS,
                )
                .ok();
            handle.map(|id| (id, cb))
        } else {
            None
        };
        compile_abort_ctrl.set_value(abort_ctrl);

        compiling.set(true);
        show_log.set(false);
        let auth_uid_for_retry = auth_user_uid.clone();

        wasm_bindgen_futures::spawn_local(async move {
            let outcome = compile_latex_source(&tex, &ctx_files, abort_signal.as_ref()).await;
            if let (Some(win), Some((id, _callback))) = (web_sys::window(), timeout_handle) {
                win.clear_timeout_with_handle(id);
            }
            if compile_seq.try_get_untracked() != Some(my_seq) {
                if let Ok(unused) = outcome { revoke_blob_url(&unused.url); }
                return;
            }
            compile_abort_ctrl.set_value(None);
            let current_input = compile_target_location.with_untracked(|loc| {
                loc.as_ref().is_some_and(|(proj, file)| {
                    file.id == fid && file.content == tex && collect_project_context_files(proj, &fid) == ctx_files
                })
            });
            let outcome = if current_input {
                Some(outcome)
            } else {
                if let Ok(unused) = outcome { revoke_blob_url(&unused.url); }
                None
            };

            let can_run_queued = match outcome {
                None => true,
                Some(Ok(res)) => {
                    if let Some(old) = compiled_pdf.get_untracked() {
                        revoke_blob_url(&old.url);
                    }
                    let dur = res.duration_ms;
                    compiled_pdf.set(Some(res));
                    compile_error.set(None);
                    last_compiled_sig.set(Some(sig.clone()));
                    record_and_sync_activity(
                        ActivityEntry {
                            id: next_uid("act"),
                            mode: ToolMode::LatexStudio,
                            file_name: fname,
                            timestamp: now_ms(),
                            page_count: None,
                            item_count: None,
                            duration_ms: Some(dur),
                            status: ActivityStatus::Success,
                        },
                        auth_user_uid,
                    );
                    true
                }
                Some(Err(diag)) if diag.kind == CompileDiagnosticKind::NoPages => {
                    if let Some(old) = compiled_pdf.get_untracked() {
                        revoke_blob_url(&old.url);
                        compiled_pdf.set(None);
                    }
                    compile_error.set(Some(diag));
                    last_compiled_sig.set(Some(sig));
                    true
                }
                Some(Err(diag)) => {
                    let is_rep = diag.repairable();
                    compile_error.set(Some(diag.clone()));
                    if is_rep {
                        assistant_open.set(true);
                    } else if !is_online() {
                        if !quiet {
                            toast.info("You're offline — compile again once you reconnect.");
                        }
                    } else if !quiet {
                        toast.error(diag.message);
                    }
                    false
                }
            };
            compiling.set(false);
            if pending_auto_compile.get_untracked() {
                pending_auto_compile.set(false);
                // Run queued work after a success or a superseded result, never retry the same failure.
                if can_run_queued && auto_compile.get_untracked() {
                    run_compile_impl(
                        compiling,
                        repairing,
                        pending_auto_compile,
                        auto_compile,
                        compile_seq,
                        last_compiled_sig,
                        compile_abort_ctrl,
                        compile_target_location,
                        compiled_pdf,
                        compile_error,
                        show_log,
                        assistant_open,
                        auth_uid_for_retry,
                        toast,
                        true,
                    );
                }
            }
        });
    }

    let run_compile = move || {
        pending_auto_compile.set(false);
        run_compile_impl(
            compiling,
            repairing,
            pending_auto_compile,
            auto_compile,
            compile_seq,
            last_compiled_sig,
            compile_abort_ctrl,
            compile_target_location,
            compiled_pdf,
            compile_error,
            show_log,
            assistant_open,
            auth.user.get_untracked().map(|u| u.uid),
            toast,
            false,
        );
    };

    let run_compile_quiet = move || {
        run_compile_impl(
            compiling,
            repairing,
            pending_auto_compile,
            auto_compile,
            compile_seq,
            last_compiled_sig,
            compile_abort_ctrl,
            compile_target_location,
            compiled_pdf,
            compile_error,
            show_log,
            assistant_open,
            auth.user.get_untracked().map(|u| u.uid),
            toast,
            true,
        );
    };

    let cancel_auto_compile_timer = move || {
        if let Some(id) = auto_compile_timer.get_untracked() {
            if let Some(win) = web_sys::window() {
                win.clear_timeout_with_handle(id);
            }
            auto_compile_timer.set(None);
        }
        auto_compile_gen.update(|g| *g = g.wrapping_add(1));
    };

    let debounce_callback = StoredValue::new_local(None::<wasm_bindgen::closure::Closure<dyn FnMut()>>);
    let schedule_auto_compile = move || {
        if !auto_compile.get_untracked() {
            return;
        }
        cancel_auto_compile_timer();
        let gen = auto_compile_gen.get_untracked();
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once(move || {
                auto_compile_timer.set(None);
                if auto_compile.get_untracked() && auto_compile_gen.get_untracked() == gen {
                    run_compile_quiet();
                }
            });
            if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                1200,
            ) {
                auto_compile_timer.set(Some(id));
                debounce_callback.set_value(Some(cb));
            }
        }
    };

    // Auto-compile whenever a project is opened, the active/target file changes,
    // or Auto mode is enabled while no PDF has been generated yet.
    Effect::new(
        move |prev: Option<(Option<String>, Option<String>, Option<String>, bool)>| {
            let pid = opened_project_id.get();
            let active_fid = workspace.with(|ws| ws.active_file_id.clone());
            let target_fid = compile_target_file_id.get();
            let auto_on = auto_compile.get();

            let next = (pid.clone(), active_fid, target_fid.clone(), auto_on);
            let target_changed = prev
                .as_ref()
                .map(|(p_pid, _, p_target, _)| p_pid != &pid || p_target != &target_fid)
                .unwrap_or(true);
            let selection_changed = prev.as_ref() != Some(&next);

            if target_changed {
                cancel_auto_compile_timer();
                if compiling.get_untracked() {
                    compile_seq.update(|s| *s = s.wrapping_add(1));
                    let _ = compile_abort_ctrl.try_update_value(|slot| {
                        if let Some(c) = slot.take() {
                            c.abort();
                        }
                    });
                    compiling.set(false);
                }
                last_compiled_sig.set(None);
                compile_error.set(None);
                if pid.is_some() && target_fid.is_some() && auto_on {
                    run_compile_quiet();
                }
            } else if pid.is_some()
                && target_fid.is_some()
                && auto_on
                && selection_changed
                && compiled_pdf.get_untracked().is_none()
            {
                cancel_auto_compile_timer();
                run_compile_quiet();
            }
            next
        },
    );

    let download_source = move || {
        if let Some((_, file)) = active_location.get_untracked() {
            let _ = download_bytes(file.content.as_bytes(), "text/x-tex", &file.name);
        }
    };
    let no_active_file = move || active_location.with(Option::is_none);
    let cannot_clear_source = move || {
        active_location.with(|location| location.as_ref().is_none_or(|(_, file)| file.content.is_empty()))
    };

    let rename_trigger_ref = NodeRef::<leptos::html::Button>::new();
    let rename_input_ref = NodeRef::<leptos::html::Input>::new();
    let rename_toolbar_open = move || name_prompt.with(|prompt| {
        prompt.as_ref().is_some_and(|prompt| prompt.mode == NameMode::RenameToolbar)
    });
    let focus_rename_trigger = move || {
        if let Some(trigger) = rename_trigger_ref.get_untracked() {
            let _ = trigger.focus();
        }
    };
    Effect::new(move |_| {
        if rename_toolbar_open() {
            if let Some(input) = rename_input_ref.get() {
                let _ = input.focus();
                input.select();
            }
        }
    });
    let rename_label = move || {
        active_location.with(|location| match location {
            Some((_, file)) => format!("Rename file: {}", file.name),
            None => "Rename file".to_string(),
        })
    };
    let rename_valid = move || name_input.with(|name| !name.trim().is_empty() && !sanitize_file_name(name).is_empty());

    let open_name_prompt = move |mode: NameMode, target_id: Option<String>, initial: &str| {
        name_input.set(initial.to_string());
        name_prompt.set(Some(NamePrompt { mode, target_id }));
    };

    let submit_name_prompt = move || {
        let Some(prompt) = name_prompt.get_untracked() else {
            return;
        };
        let raw = name_input.get_untracked();
        if raw.trim().is_empty() {
            return;
        }
        let ws = workspace.get_untracked();
        let now = now_ms();

        match prompt.mode {
            NameMode::NewFile | NameMode::NewSubfolder => {
                let target_pid = prompt.target_id.or_else(|| opened_project_id.get_untracked());
                if let Some(pid) = target_pid {
                    if let Some(proj) = find_project(&ws.tree, &pid) {
                        let existing: Vec<&str> =
                            proj.files.iter().map(|f| f.name.as_str()).collect();
                        let clean = sanitize_file_name(&raw);
                        let desired = unique_name(
                            &existing,
                            if clean.is_empty() { "untitled.tex" } else { &clean },
                        );
                        let (next_tree, file) = add_file(
                            &ws.tree,
                            &pid,
                            next_uid("file"),
                            desired.clone(),
                            None,
                            now,
                        );
                        let next_tree = set_project_main_file(&next_tree, &pid, &file.id, now);
                        persist_ws(
                            LatexWorkspaceState {
                                tree: next_tree,
                                active_file_id: Some(file.id),
                            },
                            HashSet::new(),
                        );
                        toast.success(format!("{desired} created."));
                    }
                }
            }
            NameMode::RenameNode | NameMode::RenameToolbar => {
                if let Some(tid) = prompt.target_id {
                    let is_file = find_file_location(&ws.tree, &tid).is_some();
                    let clean = if is_file {
                        sanitize_file_name(&raw)
                    } else {
                        sanitize_folder_name(&raw)
                    };
                    if !clean.is_empty() {
                        let next_tree = rename_tree_node(&ws.tree, &tid, &clean, now);
                        persist_ws(
                            LatexWorkspaceState {
                                tree: next_tree,
                                active_file_id: ws.active_file_id,
                            },
                            HashSet::new(),
                        );
                        toast.success(format!("Renamed to “{clean}”."));
                    }
                }
            }
        }
        name_prompt.set(None);
    };

    let open_file = move |file_id: String| {
        // Updating the workspace can rebuild the row and drop its active DOM listener.
        wasm_bindgen_futures::spawn_local(async move {
            let Some(mut next_ws) = workspace.try_get_untracked() else { return };
            let Some(proj_id) =
                find_file_location(&next_ws.tree, &file_id).map(|(proj, _)| proj.id.clone())
            else {
                return;
            };
            mobile_pane.set("editor");
            let already_active = active_location
                .get_untracked()
                .is_some_and(|(_, f)| f.id == file_id);
            let already_main =
                compile_target_file_id.get_untracked().as_deref() == Some(file_id.as_str());
            if already_active && already_main {
                return;
            }
            next_ws.tree = set_project_main_file(&next_ws.tree, &proj_id, &file_id, now_ms());
            next_ws.active_file_id = Some(file_id);
            if cloud_save_timer.get_untracked().is_some() {
                persist_ws(next_ws, HashSet::new());
            } else {
                save_ws_cache_only(&next_ws);
                workspace.set(next_ws);
            }
        });
    };

    let on_open_file = Callback::new(move |fid: String| open_file(fid));
    let on_new_file_in_dir = Callback::new(move |initial: String| {
        if let Some(pid) = opened_project_id.get_untracked() {
            open_name_prompt(NameMode::NewFile, Some(pid), &initial);
        }
    });
    let on_duplicate = Callback::new(move |fid: String| {
        if let Some(pid) = opened_project_id.get_untracked() {
            if let Some(f) = duplicate_file_in_project(workspace, auth.user.get_untracked(), &pid, &fid) {
                toast.success(format!("Duplicated as {}.", f.name));
            }
        }
    });
    let on_move_file = Callback::new(move |fid: String| {
        move_target_sel.set(String::new());
        move_dialog.set(Some(fid));
    });
    let on_rename_file = Callback::new(move |(fid, fname): (String, String)| {
        open_name_prompt(NameMode::RenameNode, Some(fid), &fname);
    });
    let on_delete_file = Callback::new(move |(fid, fname): (String, String)| {
        delete_prompt.set(Some(DeletePrompt {
            kind: "file",
            id: fid,
            label: fname,
            extra: "This cannot be undone.".to_string(),
        }));
    });

    let pdf_bytes_sig = Signal::derive(move || compiled_pdf.get().map(|c| c.bytes));
    let active_source_sig = Signal::derive(move || {
        active_location
            .get()
            .map(|(_, f)| f.content)
            .unwrap_or_default()
    });
    let compile_target_fname_sig = Signal::derive(move || {
        compile_target_location
            .get()
            .map(|(_, f)| f.name)
            .unwrap_or_else(|| "main.tex".to_string())
    });
    let compile_target_source_sig = Signal::derive(move || {
        compile_target_location
            .get()
            .map(|(_, f)| f.content)
            .unwrap_or_default()
    });
    let compile_target_ctx_files_sig = Signal::derive(move || {
        compile_target_location
            .get()
            .map(|(p, f)| collect_project_context_files(&p, &f.id))
            .unwrap_or_default()
    });

    let export_all_sources_zip = move |_| {
        let Some(proj) = active_project.get_untracked() else {
            toast.info("No project open to export.");
            return;
        };
        if proj.files.is_empty() {
            toast.info("This project has no files to export yet.");
            return;
        }
        match export_project_zip(&proj) {
            Ok(fname) => toast.success(format!("Exported {fname}.")),
            Err(e) => toast.error(e),
        }
    };

    let export_selected_pdfs_zip = move |_| {
        let sel_ids = selected_file_ids.get_untracked();
        if sel_ids.is_empty() || batch_pdf_busy.get_untracked().is_some() {
            return;
        }
        let ws_snapshot = workspace.get_untracked();
        let mut tasks: Vec<(String, String, Vec<LatexContextFile>)> = Vec::new();
        for (fid, rel_path, content) in flat_sidebar_files.get_untracked() {
            if !sel_ids.contains(&fid) {
                continue;
            }
            let ctx_files = find_file_location(&ws_snapshot.tree, &fid)
                .map(|(proj, cur_f)| {
                    proj.files
                        .iter()
                        .filter(|x| x.id != cur_f.id)
                        .map(|x| LatexContextFile {
                            name: x.name.clone(),
                            content: x.content.clone(),
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            tasks.push((rel_path, content, ctx_files));
        }
        if tasks.is_empty() {
            return;
        }
        let stem = active_location
            .get_untracked()
            .map(|(p, _)| sanitize_export_stem(&p.name))
            .unwrap_or_else(|| "latex-workspace".to_string());

        wasm_bindgen_futures::spawn_local(async move {
            let total = tasks.len();
            let mut zip = ZipBuilder::new();
            let mut ok_count = 0usize;
            let mut skipped_empty = 0usize;
            let mut failed_count = 0usize;

            for (idx, (rel_path, tex_src, ctx_files)) in tasks.into_iter().enumerate() {
                batch_pdf_busy.set(Some(format!("Compiling {}/{total}…", idx + 1)));
                match compile_latex_source(&tex_src, &ctx_files, None).await {
                    Ok(compiled) => {
                        revoke_blob_url(&compiled.url);
                        let pdf_path = if rel_path.to_ascii_lowercase().ends_with(".tex") {
                            format!("{}.pdf", &rel_path[..rel_path.len() - 4])
                        } else {
                            format!("{rel_path}.pdf")
                        };
                        zip.add_file(&pdf_path, compiled.bytes);
                        ok_count += 1;
                    }
                    Err(diag) if diag.kind == CompileDiagnosticKind::NoPages => skipped_empty += 1,
                    Err(_) => failed_count += 1,
                }
            }
            batch_pdf_busy.set(None);
            if ok_count > 0 {
                let bytes = zip.finish();
                let _ = download_bytes(&bytes, "application/zip", &format!("{stem}-pdfs.zip"));
                if failed_count == 0 && skipped_empty == 0 {
                    toast.success(format!("Compiled & exported {ok_count} PDF(s) as ZIP."));
                } else {
                    toast.info(format!("Exported {ok_count} PDF(s); {skipped_empty} had no pages, {failed_count} failed to compile."));
                }
            } else if failed_count == 0 {
                toast.info("The selected files had no pages to export.");
            } else {
                toast.error("None of the selected files compiled into a PDF.");
            }
        });
    };

    view! {
        <div
            class=move || {
                if studio_drag_over.get() {
                    "latex-studio animate-fadeIn drag-over"
                } else {
                    "latex-studio animate-fadeIn"
                }
            }
            on:dragover=move |ev: web_sys::DragEvent| {
                if let Some(dt) = ev.data_transfer() {
                    let types = dt.types();
                    let has_files = (0..types.length()).any(|i| {
                        types.get(i).as_string().as_deref() == Some("Files")
                    });
                    if has_files {
                        ev.prevent_default();
                        studio_drag_over.set(true);
                    }
                }
            }
            on:dragleave=move |_| studio_drag_over.set(false)
            on:drop=move |ev: web_sys::DragEvent| {
                studio_drag_over.set(false);
                let Some(dt) = ev.data_transfer() else { return };
                let Some(files) = dt.files() else { return };
                if files.length() == 0 {
                    return;
                }
                ev.prevent_default();
                wasm_bindgen_futures::spawn_local(async move {
                    match read_browser_files(files).await {
                        Ok((extracted, src)) if !extracted.is_empty() => {
                            dropped_import_payload.set(Some((extracted, src)));
                            import_modal_open.set(true);
                        }
                        Ok(_) => toast.info("No LaTeX or code files found in dropped items."),
                        Err(e) => toast.error(e),
                    }
                });
            }
            on:pointermove=move |ev: web_sys::PointerEvent| {
                let Some(which) = drag_divider.get_untracked() else { return; };
                let Some(split_el) = split_ref.get() else { return; };
                let web_el: &web_sys::Element = &split_el;
                let rect = web_el.get_bounding_client_rect();
                if rect.width() <= 10.0 { return; }
                if which == "side" {
                    let nw = ((ev.client_x() as f64 - rect.left()) as i32).clamp(180, 420);
                    side_width.set(nw);
                    let _ = storage_set(SIDE_W_KEY, &nw.to_string());
                } else {
                    let sw = if side_open.get_untracked() { side_width.get_untracked() as f64 + 8.0 } else { 0.0 };
                    let avail = (rect.width() - sw).max(120.0);
                    let ratio = ((ev.client_x() as f64 - rect.left() - sw) / avail).clamp(0.15, 0.85);
                    split_ratio.set(ratio);
                    let _ = storage_set(SPLIT_KEY, &format!("{ratio:.3}"));
                }
            }
            on:pointerup=move |_| drag_divider.set(None)
        >
            {/* Top Studio Toolbar */}
            <div class="latex-toolbar" role="group" aria-label="Workspace controls">
                <div class="latex-toolbar-context">
                    <button
                        type="button"
                        class="icon-button latex-toolbar-icon latex-sidebar-toggle"
                        aria-pressed=move || side_open.get().to_string()
                        aria-label="Toggle project sidebar"
                        title="Toggle project sidebar"
                        on:click=move |_| {
                            if mobile_pane.get_untracked() == "files" {
                                mobile_pane.set("editor");
                            }
                            side_open.update(|open| *open = !*open);
                        }
                    >
                        <Icon kind=IconKind::PanelLeft size=15 />
                    </button>
                    <button
                        type="button"
                        class="icon-button latex-toolbar-icon latex-mobile-files-toggle"
                        aria-pressed=move || (mobile_pane.get() == "files").to_string()
                        aria-label="Toggle Files pane"
                        title="Toggle Files pane"
                        on:click=move |_| mobile_pane.update(|pane| *pane = if *pane == "files" { "editor" } else { "files" })
                    >
                        <Icon kind=IconKind::PanelLeft size=15 />
                    </button>

                    {/* Projects Breadcrumb & Switcher */}
                    <nav class="latex-breadcrumb" aria-label="Project navigation">
                        <button
                            type="button"
                            class="btn quiet btn-sm latex-breadcrumb-back"
                            title="Back to Projects Hub"
                            aria-label="Back to Projects Hub"
                            on:click=move |_| {
                                project_switcher_open.set(false);
                                opened_project_id.set(None);
                            }
                        >
                            <Icon kind=IconKind::ArrowLeft size=13 />
                            <span class="latex-toolbar-label">"Projects"</span>
                        </button>
                        {move || {
                            let ws = workspace.get();
                            let pid = opened_project_id.get();
                            let folder_name = pid
                                .as_deref()
                                .and_then(|id| find_project_with_folder(&ws.tree, id))
                                .and_then(|(f, _)| f.map(|fld| fld.name.clone()));
                            folder_name.map(|fname| {
                                let fname_title = fname.clone();
                                view! {
                                    <span class="latex-breadcrumb-parent">
                                        <span class="latex-breadcrumb-sep" aria-hidden="true">"/"</span>
                                        <span class="latex-breadcrumb-folder" title=fname_title>{fname}</span>
                                    </span>
                                }
                            })
                        }}
                        <span class="latex-breadcrumb-sep" aria-hidden="true">"/"</span>
                        <div class="latex-switcher-wrap">
                            <button
                                type="button"
                                class="latex-switcher-btn"
                                aria-expanded=move || project_switcher_open.get().to_string()
                                title=move || active_project.with(|project| {
                                    project.as_ref().map_or_else(|| "Switch project".to_string(), |p| format!("Switch project: {}", p.name))
                                })
                                aria-label=move || active_project.with(|project| {
                                    project.as_ref().map_or_else(|| "Switch project".to_string(), |p| format!("Switch project: {}", p.name))
                                })
                                on:click=move |_| project_switcher_open.update(|v| *v = !*v)
                            >
                                <span class="latex-switcher-label">
                                    {move || active_project.get().map(|p| p.name).unwrap_or_else(|| "Project".to_string())}
                                </span>
                                <Icon kind=IconKind::ChevronDown size=12 />
                            </button>
                            {move || project_switcher_open.get().then(|| {
                                let tree = workspace.get().tree;
                                let current_pid = opened_project_id.get();
                                let mut unfiled: Vec<(String, String)> = Vec::new();
                                let mut folders: Vec<(String, Vec<(String, String)>)> = Vec::new();
                                for node in &tree {
                                    match node {
                                        LatexRootNode::Project(p) => unfiled.push((p.id.clone(), p.name.clone())),
                                        LatexRootNode::Folder(f) => {
                                            let items = f.projects.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                                            folders.push((f.name.clone(), items));
                                        }
                                    }
                                }
                                view! {
                                    <div class="latex-switcher-menu" role="menu">
                                        {(!unfiled.is_empty()).then(|| view! {
                                            <div class="latex-switcher-group">
                                                <div class="latex-switcher-group-title">"Unfiled"</div>
                                                {unfiled.into_iter().map(|(pid, pname)| {
                                                    let is_curr = current_pid.as_deref() == Some(pid.as_str());
                                                    view! {
                                                        <button
                                                            type="button"
                                                            role="menuitem"
                                                            class=if is_curr { "latex-switcher-item active" } else { "latex-switcher-item" }
                                                            on:click=move |_| {
                                                                project_switcher_open.set(false);
                                                                opened_project_id.set(Some(pid.clone()));
                                                            }
                                                        >
                                                            <Icon kind=IconKind::BookOpen size=13 />
                                                            <span>{pname}</span>
                                                        </button>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        })}
                                        {folders.into_iter().filter(|(_, items)| !items.is_empty()).map(|(fname, items)| {
                                            let curr_p = current_pid.clone();
                                            view! {
                                                <div class="latex-switcher-group">
                                                    <div class="latex-switcher-group-title">{fname}</div>
                                                    {items.into_iter().map(|(pid, pname)| {
                                                        let is_curr = curr_p.as_deref() == Some(pid.as_str());
                                                        view! {
                                                            <button
                                                                type="button"
                                                                role="menuitem"
                                                                class=if is_curr { "latex-switcher-item active" } else { "latex-switcher-item" }
                                                                on:click=move |_| {
                                                                    project_switcher_open.set(false);
                                                                    opened_project_id.set(Some(pid.clone()));
                                                                }
                                                            >
                                                                <Icon kind=IconKind::BookOpen size=13 />
                                                                <span>{pname}</span>
                                                            </button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            }
                                        }).collect_view()}
                                    </div>
                                }
                            })}
                            <div
                                class="latex-toolbar-rename"
                                on:focusout=move |ev| {
                                    if rename_toolbar_open() && focus_left_control(&ev) {
                                        name_prompt.set(None);
                                    }
                                }
                                on:keydown=move |ev| {
                                    if ev.is_composing() || ev.key_code() == 229 { return; }
                                    if ev.key() == "Escape" && rename_toolbar_open() {
                                        ev.stop_propagation();
                                        focus_rename_trigger();
                                        name_prompt.set(None);
                                    }
                                }
                            >
                                <button
                                    node_ref=rename_trigger_ref
                                    type="button"
                                    class="icon-button latex-toolbar-icon"
                                    title=rename_label
                                    aria-label=rename_label
                                    aria-expanded=move || rename_toolbar_open().to_string()
                                    disabled=move || active_location.get().is_none()
                                    on:click=move |_| {
                                        if rename_toolbar_open() {
                                            focus_rename_trigger();
                                            name_prompt.set(None);
                                        } else if let Some((_, f)) = active_location.get_untracked() {
                                            project_switcher_open.set(false);
                                            open_name_prompt(NameMode::RenameToolbar, Some(f.id), &f.name);
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::Pencil size=14 />
                                </button>
                                <Show when=rename_toolbar_open>
                                    <div class="latex-rename-popover" role="group" aria-label="Rename file">
                                        <label for="latex-rename-path">"File name or relative path"</label>
                                        <div class="latex-rename-field">
                                            <input
                                                node_ref=rename_input_ref
                                                id="latex-rename-path"
                                                type="text"
                                                prop:value=move || name_input.get()
                                                on:input=move |ev| name_input.set(event_target_value(&ev))
                                                on:keydown=move |ev| {
                                                    if ev.is_composing() || ev.key_code() == 229 { return; }
                                                    if ev.key() == "Enter" {
                                                        ev.prevent_default();
                                                        if rename_valid() {
                                                            focus_rename_trigger();
                                                            submit_name_prompt();
                                                        }
                                                    }
                                                }
                                            />
                                            <button
                                                type="button"
                                                class="btn primary btn-sm"
                                                disabled=move || !rename_valid()
                                                on:click=move |_| {
                                                    focus_rename_trigger();
                                                    submit_name_prompt();
                                                }
                                            >"Rename"</button>
                                            <button
                                                type="button"
                                                class="icon-button latex-toolbar-icon"
                                                aria-label="Cancel rename"
                                                title="Cancel rename"
                                                on:click=move |_| {
                                                    focus_rename_trigger();
                                                    name_prompt.set(None);
                                                }
                                            ><Icon kind=IconKind::X size=14 /></button>
                                        </div>
                                    </div>
                                </Show>
                            </div>
                        </div>
                    </nav>
                </div>

                <div class="latex-toolbar-tools" role="group" aria-label="Workspace tools">
                    <button
                        id="btn-import-workspace"
                        type="button"
                        class="btn secondary btn-sm latex-toolbar-import"
                        aria-label="Import files"
                        title="Import .zip, .tar, .tgz, folders, or code files"
                        on:click=move |_| import_modal_open.set(true)
                    >
                        <Icon kind=IconKind::FolderArchive size=14 />
                        <span class="latex-toolbar-label">"Import"</span>
                    </button>
                    {move || match auth.user.get() {
                        Some(user) => {
                            let initial = user
                                .email
                                .as_deref()
                                .and_then(|e| e.chars().next())
                                .unwrap_or('U')
                                .to_ascii_uppercase();
                            let email_txt = user.email.clone().unwrap_or_default();
                            let provider_label = user
                                .email
                                .as_deref()
                                .and_then(|e| validate_official_email(e).provider_name)
                                .unwrap_or_else(|| "Official Account".to_string());
                            view! {
                                <div class="latex-toolbar-account">
                                    <button
                                        id="btn-account-profile"
                                        type="button"
                                        class="icon-button latex-toolbar-icon latex-account-profile"
                                        aria-label="Workspace account and sync settings"
                                        title="Workspace account and sync settings"
                                        aria-expanded=move || account_menu_open.get().to_string()
                                        on:click=move |_| account_menu_open.update(|v| *v = !*v)
                                    >
                                        <span aria-hidden="true">{initial.to_string()}</span>
                                    </button>
                                    {move || account_menu_open.get().then(|| view! {
                                        <div class="account-menu-popover" role="menu">
                                            <div class="account-profile-row">
                                                <div class="account-avatar">{initial.to_string()}</div>
                                                <div class="account-info">
                                                    <span class="account-email">{email_txt.clone()}</span>
                                                    <span class="account-provider-tag">
                                                        <Icon kind=IconKind::ShieldCheck size=12 />
                                                        <span>{provider_label.clone()}</span>
                                                    </span>
                                                </div>
                                            </div>
                                            <div class="account-menu-actions">
                                                <button
                                                    id="btn-latex-sync"
                                                    type="button"
                                                    class=move || if sync_mode.get() { "btn secondary btn-sm on" } else { "btn quiet btn-sm" }
                                                    aria-pressed=move || sync_mode.get().to_string()
                                                    title="Sync Mode: synchronize scroll & cursor between Source and PDF Preview"
                                                    on:click=move |_| {
                                                        let next = !sync_mode.get_untracked();
                                                        sync_mode.set(next);
                                                        set_latex_sync_mode(next);
                                                    }
                                                >
                                                    <Icon kind=IconKind::RefreshCcw size=13 />
                                                    <span>{move || if sync_mode.get() { "Sync Mode: On" } else { "Sync Mode: Off" }}</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn secondary btn-sm"
                                                    on:click=move |_| {
                                                        account_menu_open.set(false);
                                                        profile_open.set(true);
                                                    }
                                                >
                                                    <Icon kind=IconKind::User size=13 />
                                                    <span>"Account details"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm account-signout"
                                                    on:click=move |_| {
                                                        account_menu_open.set(false);
                                                        wasm_bindgen_futures::spawn_local(async move {
                                                            auth.sign_out().await;
                                                        });
                                                    }
                                                >
                                                    <Icon kind=IconKind::LogOut size=13 />
                                                    <span>"Sign Out"</span>
                                                </button>
                                            </div>
                                        </div>
                                    })}
                                </div>
                            }.into_any()
                        }
                        None => view! {
                            <div class="auth-header-toggle" role="group" aria-label="LaTeX Studio account">
                                <button
                                    type="button"
                                    id="btn-signin-latex"
                                    class="btn quiet btn-sm"
                                    aria-label="Log in"
                                    title="Log in"
                                    on:click=move |_| {
                                        auth_modal_mode.set(AuthMode::SignIn);
                                        auth_modal_open.set(true);
                                    }
                                >
                                    <Icon kind=IconKind::LogIn size=13 />
                                    <span class="latex-toolbar-label">"Log In"</span>
                                </button>
                                <button
                                    type="button"
                                    id="btn-signup-latex"
                                    class="btn secondary btn-sm"
                                    aria-label="Sign up"
                                    title="Sign up"
                                    on:click=move |_| {
                                        auth_modal_mode.set(AuthMode::SignUp);
                                        auth_modal_open.set(true);
                                    }
                                >
                                    <Icon kind=IconKind::UserPlus size=13 />
                                    <span class="latex-toolbar-label">"Sign Up"</span>
                                </button>
                            </div>
                        }.into_any(),
                    }}
                    <span class="latex-toolbar-status" role="status">
                        {move || if compiling.get() { "Compiling PDF…" } else if repairing.get() { "Repairing source…" } else { "" }}
                    </span>
                    <button
                        id="btn-compile"
                        type="button"
                        class="btn primary btn-sm"
                        disabled=move || compiling.get() || repairing.get() || no_active_file()
                        aria-label=move || if compiling.get() { "Compiling PDF" } else if repairing.get() { "Repairing source" } else { "Compile to PDF" }
                        title=move || if compiling.get() { "Compiling PDF…" } else if repairing.get() { "Repairing source…" } else { "Compile to PDF (Ctrl+Enter)" }
                        on:click=move |_| run_compile()
                    >
                        {move || if compiling.get() || repairing.get() {
                            view! { <Icon kind=IconKind::RefreshCcw size=14 class="spinner" /> }.into_any()
                        } else {
                            view! { <Icon kind=IconKind::Play size=14 /> }.into_any()
                        }}
                        <span class="latex-toolbar-label">{move || if compiling.get() { "Compiling…" } else if repairing.get() { "Repairing…" } else { "Compile" }}</span>
                    </button>
                </div>
            </div>

            {/* Mobile Pane Switcher */}
            <div class="latex-mobile-tabs" role="tablist" aria-label="Studio panes">
                <button
                    type="button"
                    role="tab"
                    aria-selected=move || (mobile_pane.get() == "files").to_string()
                    class=move || if mobile_pane.get() == "files" { "active" } else { "" }
                    on:click=move |_| mobile_pane.set("files")
                >
                    <Icon kind=IconKind::FolderOpen size=13 />
                    "Files"
                </button>
                <button
                    type="button"
                    role="tab"
                    aria-selected=move || (mobile_pane.get() == "editor").to_string()
                    class=move || if mobile_pane.get() == "editor" { "active" } else { "" }
                    on:click=move |_| mobile_pane.set("editor")
                >
                    <Icon kind=IconKind::FileCode2 size=13 />
                    "Source"
                </button>
                <button
                    type="button"
                    role="tab"
                    aria-selected=move || (mobile_pane.get() == "preview").to_string()
                    class=move || if mobile_pane.get() == "preview" { "active" } else { "" }
                    on:click=move |_| mobile_pane.set("preview")
                >
                    <Icon kind=IconKind::Eye size=13 />
                    "Preview"
                </button>
            </div>

            {/* Main Split Workspace */}
            <div
                node_ref=split_ref
                class=move || {
                    let mut cls = String::from("latex-split");
                    if !side_open.get() && mobile_pane.get() != "files" {
                        cls.push_str(" no-side");
                    }
                    if drag_divider.get().is_some() {
                        cls.push_str(" dragging");
                    }
                    cls.push_str(&format!(" mobile-pane-{}", mobile_pane.get()));
                    cls
                }
                style=move || {
                    let r = split_ratio.get();
                    let sw = side_width.get();
                    format!(
                        "--split-a: {:.2}fr; --split-b: {:.2}fr; --side-w: {}px;",
                        r * 100.0,
                        (1.0 - r) * 100.0,
                        sw
                    )
                }
            >
                {move || (side_open.get() || mobile_pane.get() == "files").then(|| view! {
                    <aside class="latex-side" aria-label="Project files">
                        <div class="latex-side-head">
                            <h2 class="latex-section-title">"Files"</h2>
                            <button
                                type="button"
                                class="latex-tree-action"
                                title="New file in this project"
                                on:click=move |_| {
                                    if let Some(pid) = opened_project_id.get_untracked() {
                                        open_name_prompt(NameMode::NewFile, Some(pid), "untitled.tex");
                                    }
                                }
                            >
                                <Icon kind=IconKind::Plus size=14 />
                            </button>
                            <button
                                type="button"
                                class="latex-tree-action"
                                title="New subfolder (e.g. sections/intro.tex)"
                                on:click=move |_| {
                                    if let Some(pid) = opened_project_id.get_untracked() {
                                        open_name_prompt(NameMode::NewSubfolder, Some(pid), "sections/intro.tex");
                                    }
                                }
                            >
                                <Icon kind=IconKind::FolderPlus size=14 />
                            </button>
                            <button
                                type="button"
                                class="latex-tree-action"
                                title="Import files or archive into project"
                                on:click=move |_| {
                                    dropped_import_payload.set(None);
                                    import_modal_open.set(true);
                                }
                            >
                                <Icon kind=IconKind::Upload size=14 />
                            </button>
                            <button
                                type="button"
                                class="latex-tree-action"
                                title="Export project as .zip"
                                on:click=export_all_sources_zip
                            >
                                <Icon kind=IconKind::Download size=14 />
                            </button>
                        </div>

                        <div class="latex-side-tools" style="display: flex; align-items: center; justify-content: space-between; gap: 6px;">
                            <div style="display: flex; align-items: center; gap: 4px; min-width: 0;">
                                {move || {
                                    let proj = active_project.get();
                                    let vtree = proj
                                        .as_ref()
                                        .map(|p| build_virtual_tree(&p.files))
                                        .unwrap_or(VirtualDir {
                                            name: String::new(),
                                            path: String::new(),
                                            dirs: Vec::new(),
                                            files: Vec::new(),
                                        });
                                    let mut all_dirs = Vec::new();
                                    collect_virtual_dir_paths(&vtree, &mut all_dirs);
                                    let has_dirs = !all_dirs.is_empty();
                                    let any_expanded = collapsed_dirs
                                        .with(|set| all_dirs.iter().any(|d| !set.contains(d)));
                                    let label = if any_expanded {
                                        "Collapse all subfolders"
                                    } else {
                                        "Expand all subfolders"
                                    };
                                    let all_dirs_click = all_dirs.clone();
                                    has_dirs.then(|| view! {
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm"
                                            style="padding: 2px 4px; height: 22px; min-width: 22px; display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0;"
                                            title=label
                                            aria-label=label
                                            aria-expanded=move || any_expanded.to_string()
                                            on:click=move |_| {
                                                if any_expanded {
                                                    collapsed_dirs.set(all_dirs_click.iter().cloned().collect());
                                                } else {
                                                    collapsed_dirs.set(HashSet::new());
                                                }
                                            }
                                        >
                                            <Icon
                                                kind=IconKind::ChevronRight
                                                size=13
                                                class=if any_expanded { "latex-chevron open" } else { "latex-chevron" }
                                            />
                                        </button>
                                    })
                                }}
                                <span class="latex-file-count">
                                    {move || {
                                        let fc = active_project.get().map(|p| p.files.len()).unwrap_or(0);
                                        format!("{fc} file{}", if fc == 1 { "" } else { "s" })
                                    }}
                                </span>
                            </div>
                            <span style="font-size: 11px; display: flex; align-items: center; gap: 4px; color: var(--secondary);">
                                {move || if auth.user.get().is_some() {
                                    let status = cloud_status.get();
                                    let label = match status {
                                        "syncing" => "Syncing…",
                                        "synced" => "Saved to Cloud",
                                        "error" => "Sync error · Retry",
                                        _ => "Sync Now",
                                    };
                                    view! {
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm"
                                            style="padding: 2px 6px; font-size: 11px; height: auto;"
                                            title="Sync workspace with Cloud now"
                                            on:click=move |_| {
                                                persist_ws(workspace.get_untracked(), HashSet::new());
                                                toast.info("Syncing LaTeX workspace to Cloud…");
                                            }
                                        >
                                            <Icon kind=IconKind::Cloud size=12 />
                                            <span>{label}</span>
                                        </button>
                                    }.into_any()
                                } else {
                                    view! { <span>"Local Storage"</span> }.into_any()
                                }}
                            </span>
                        </div>

                        <div class="latex-tree" role="tree" aria-label="Project files">
                            {move || {
                                let Some(proj) = active_project.get() else {
                                    return view! {
                                        <div class="latex-tree-empty" style="padding: 16px 10px; text-align: center;">
                                            <p>"Select a project to view its files."</p>
                                        </div>
                                    }.into_any();
                                };
                                if proj.files.is_empty() {
                                    view! {
                                        <div class="latex-tree-empty" style="padding: 16px 10px; text-align: center;">
                                            <p>"No files yet — click + above to create main.tex."</p>
                                        </div>
                                    }.into_any()
                                } else {
                                    let vtree = build_virtual_tree(&proj.files);
                                    render_virtual_dir(
                                        vtree,
                                        0,
                                        compile_target_file_id,
                                        collapsed_dirs,
                                        selected_file_ids,
                                        on_open_file,
                                        on_new_file_in_dir,
                                        on_duplicate,
                                        on_move_file,
                                        on_rename_file,
                                        on_delete_file,
                                    )
                                }
                            }}
                        </div>

                        <div class="latex-side-foot">
                            {move || {
                                let sel = selected_file_ids.get();
                                let all_f = flat_sidebar_files.get();
                                if !sel.is_empty() {
                                    view! {
                                        <>
                                            <span class="chip accent">{format!("{} selected", sel.len())}</span>
                                            <div class="field-group">
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm latex-deselect"
                                                    on:click=move |_| selected_file_ids.set(HashSet::new())
                                                >
                                                    "Deselect all"
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn secondary btn-sm"
                                                    title="Download the selected sources as a ZIP"
                                                    on:click=move |_| {
                                                        let ids = selected_file_ids.get_untracked();
                                                        let mut zip = ZipBuilder::new();
                                                        let mut count = 0usize;
                                                        for (id, path, content) in flat_sidebar_files.get_untracked() {
                                                            if ids.contains(&id) {
                                                                zip.add_file(&path, content.into_bytes());
                                                                count += 1;
                                                            }
                                                        }
                                                        if count > 0 {
                                                            let bytes = zip.finish();
                                                            let stem = active_location
                                                                .get_untracked()
                                                                .map(|(p, _)| sanitize_export_stem(&p.name))
                                                                .unwrap_or_else(|| "latex-workspace".to_string());
                                                            let _ = download_bytes(&bytes, "application/zip", &format!("{stem}-sources.zip"));
                                                            toast.success(format!("{count} source file(s) exported."));
                                                        }
                                                    }
                                                >
                                                    <Icon kind=IconKind::Code2 size=13 />
                                                    <span>".tex ZIP"</span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn primary btn-sm"
                                                    disabled=move || batch_pdf_busy.get().is_some()
                                                    title="Compile every selected file and download the PDFs as a ZIP"
                                                    on:click=export_selected_pdfs_zip
                                                >
                                                    <Icon kind=IconKind::Package size=13 />
                                                    <span>
                                                        {move || batch_pdf_busy.get().unwrap_or_else(|| "PDFs ZIP".to_string())}
                                                    </span>
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn quiet btn-sm danger-text"
                                                    title="Delete every selected file"
                                                    on:click=move |_| {
                                                        let n = selected_file_ids.get_untracked().len();
                                                        if n > 0 {
                                                            delete_prompt.set(Some(DeletePrompt {
                                                                kind: "selection",
                                                                id: String::new(),
                                                                label: format!("{n} selected file(s)"),
                                                                extra: format!("All {n} selected file(s) will be permanently removed."),
                                                            }));
                                                        }
                                                    }
                                                >
                                                    <Icon kind=IconKind::Trash2 size=13 />
                                                </button>
                                            </div>
                                        </>
                                    }.into_any()
                                } else {
                                    let disabled = all_f.is_empty();
                                    view! {
                                        <>
                                            <span class="latex-foot-info">"Select files to batch-export"</span>
                                            <button
                                                type="button"
                                                class="btn quiet btn-sm"
                                                disabled=disabled
                                                on:click=move |_| {
                                                    let ids: HashSet<String> = flat_sidebar_files.get_untracked().into_iter().map(|(id, _, _)| id).collect();
                                                    selected_file_ids.set(ids);
                                                }
                                            >
                                                "Select all"
                                            </button>
                                        </>
                                    }.into_any()
                                }
                            }}
                        </div>
                    </aside>
                })}

                {move || side_open.get().then(|| view! {
                    <div
                        class="latex-divider"
                        role="separator"
                        aria-orientation="vertical"
                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                            ev.prevent_default();
                            drag_divider.set(Some("side"));
                        }
                    />
                })}

                {/* Source Editor Pane */}
                <section class="latex-pane latex-editor-pane" aria-label="LaTeX source editor">
                    <div class="latex-pane-head latex-source-head">
                        <div class="latex-source-title">
                            <h2 class="latex-section-title">"Source"</h2>
                            {move || {
                                compile_target_location.get().map(|(_, file)| {
                                    let tname = file.name;
                                    view! {
                                        <span class="latex-entry-pill" title=format!("Compile target (Main file): {tname}")>
                                            {format!("Compiles {tname}")}
                                        </span>
                                    }
                                })
                            }}
                        </div>
                        <span class="latex-source-meta">
                            {move || if active_location.get().is_some() {
                                let lines = active_source_sig.get().split('\n').count();
                                format!("{lines} lines")
                            } else {
                                "no file open".to_string()
                            }}
                            <span class="latex-source-cloud-meta">
                                {move || active_location.get().is_some().then(|| {
                                    let sync_lbl = if auth.user.get().is_some() {
                                        match cloud_status.get() {
                                            "synced" => "synced with cloud",
                                            "syncing" => "syncing…",
                                            _ => "saved locally",
                                        }
                                    } else {
                                        "saved locally"
                                    };
                                    format!(" · {sync_lbl}")
                                })}
                            </span>
                        </span>
                        <div class="latex-source-actions" role="group" aria-label="Source file actions">
                            <button
                                type="button"
                                class="btn secondary btn-sm latex-source-action"
                                disabled=no_active_file
                                aria-label="Download source file (.tex)"
                                title="Download the open source file"
                                on:click=move |_| download_source()
                            >
                                <Icon kind=IconKind::Download size=14 />
                                <span>".tex"</span>
                            </button>
                            <button
                                type="button"
                                class="btn secondary btn-sm latex-source-action latex-source-clear"
                                disabled=cannot_clear_source
                                aria-label="Clear the open file"
                                title="Clear the open file"
                                on:click=move |_| confirm_clear.set(true)
                            >
                                <Icon kind=IconKind::Eraser size=14 />
                                <span>"Clear"</span>
                            </button>
                        </div>
                    </div>

                    <div class="latex-editor-wrap">
                        <div class="latex-gutter" node_ref=gutter_ref aria-hidden="true">
                            {move || {
                                let lines = active_source_sig.get().split('\n').count().max(1);
                                (1..=lines).map(|n| view! { <span>{n}</span> }).collect_view()
                            }}
                        </div>
                        <textarea
                            node_ref=editor_ref
                            class="latex-editor"
                            spellcheck="false"
                            autocapitalize="off"
                            autocomplete="off"
                            wrap="off"
                            aria-label="LaTeX source code"
                            disabled=move || active_location.get().is_none()
                            placeholder=move || if active_location.get().is_some() {
                                ""
                            } else {
                                "Create or select a .tex file in the sidebar to start writing…"
                            }
                            prop:value=move || active_source_sig.get()
                            on:input=move |ev| {
                                let val = event_target_value(&ev);
                                workspace.update(|ws| {
                                    if let Some(ref fid) = ws.active_file_id.clone() {
                                        ws.tree = update_file_content(&ws.tree, fid, val, now_ms());
                                        save_ws_cache_only(ws);
                                    }
                                });
                                schedule_cloud_save();
                                schedule_auto_compile();
                            }
                            on:blur=move |_| {
                                if cloud_save_timer.get_untracked().is_some() {
                                    let ws = workspace.get_untracked();
                                    persist_ws(ws, HashSet::new());
                                }
                            }
                            on:scroll=move |_| {
                                if let (Some(ed), Some(gut)) = (editor_ref.get(), gutter_ref.get()) {
                                    let ed_el: &web_sys::Element = &ed;
                                    let gut_el: &web_sys::Element = &gut;
                                    let ed_top = ed_el.scroll_top();
                                    gut_el.set_scroll_top(ed_top);

                                    if sync_mode.get_untracked() && !sync_scroll_lock.get_untracked() {
                                        if let Some(area) = web_sys::window()
                                            .and_then(|w| w.document())
                                            .and_then(|d| d.get_element_by_id("latex-pdf-scroll-area"))
                                        {
                                            let ed_max = (ed_el.scroll_height() - ed_el.client_height()).max(1) as f64;
                                            let ratio = ((ed_top as f64) / ed_max).clamp(0.0, 1.0);
                                            let pdf_max = (area.scroll_height() - area.client_height()).max(0) as f64;
                                            sync_scroll_lock.set(true);
                                            area.set_scroll_top((ratio * pdf_max).round() as i32);
                                            sync_scroll_lock.set(false);
                                        }
                                    }
                                }
                            }
                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                if ev.is_composing() || ev.key_code() == 229 { return; }
                                if (ev.ctrl_key() || ev.meta_key()) && ev.key() == "Enter" {
                                    ev.prevent_default();
                                    run_compile();
                                } else if ev.key() == "Tab" {
                                    ev.prevent_default();
                                    if let Some(ed) = editor_ref.get() {
                                        let ta: &web_sys::HtmlTextAreaElement = &ed;
                                        let start = ta.selection_start().ok().flatten().unwrap_or(0) as usize;
                                        let end = ta.selection_end().ok().flatten().unwrap_or(start as u32) as usize;
                                        let curr = active_source_sig.get_untracked();
                                        let s_byte = curr.char_indices().nth(start).map(|(i, _)| i).unwrap_or(curr.len());
                                        let e_byte = curr.char_indices().nth(end).map(|(i, _)| i).unwrap_or(curr.len());
                                        let next = format!("{}  {}", &curr[..s_byte], &curr[e_byte..]);
                                        workspace.update(|ws| {
                                            if let Some(ref fid) = ws.active_file_id.clone() {
                                                ws.tree = update_file_content(&ws.tree, fid, next, now_ms());
                                                save_ws_cache_only(ws);
                                            }
                                        });
                                        let next_pos = (start + 2) as u32;
                                        let _ = ta.set_selection_range(next_pos, next_pos);
                                        schedule_cloud_save();
                                        schedule_auto_compile();
                                    }
                                }
                            }
                        />
                    </div>

                    {move || (assistant_open.get() && compile_target_file_id.get().is_some()).then(|| view! {
                        <LaTeXRepairAssistant
                            active_file_id=compile_target_file_id
                            file_name=compile_target_fname_sig
                            source=compile_target_source_sig
                            context_files=compile_target_ctx_files_sig
                            diagnostic=compile_error
                            compiling=compiling
                            repairing=repairing
                            auto_repair=auto_repair
                            auto_run_id=auto_run_id
                            on_apply_repair=Callback::new(move |res: LatexAutoRepairResult| {
                                let ws_curr = workspace.get_untracked();
                                let target_fid = compile_target_file_id
                                    .get_untracked()
                                    .or_else(|| ws_curr.active_file_id.clone());
                                if let Some(ref fid) = target_fid {
                                    let next_tree = update_file_content(&ws_curr.tree, fid, res.source.clone(), now_ms());
                                    persist_ws(
                                        LatexWorkspaceState {
                                            tree: next_tree,
                                            active_file_id: ws_curr.active_file_id.clone(),
                                        },
                                        HashSet::new(),
                                    );
                                }
                                if res.success {
                                    if let Some(ref b64) = res.pdf_base64 {
                                        if let Ok(bytes) = BASE64.decode(b64.trim()) {
                                            if bytes.starts_with(b"%PDF-") {
                                                if let Some(old) = compiled_pdf.get_untracked() {
                                                    revoke_blob_url(&old.url);
                                                }
                                                let url = create_blob_url(&bytes, "application/pdf").unwrap_or_default();
                                                compiled_pdf.set(Some(CompiledPdfData {
                                                    bytes,
                                                    url,
                                                    engine: res.engine.unwrap_or_else(|| "pdflatex".to_string()),
                                                    via: "server",
                                                    duration_ms: res.duration_ms,
                                                }));
                                                compile_error.set(None);
                                                pending_auto_compile.set(false);
                                                if let Some((proj, file)) = compile_target_location.get_untracked() {
                                                    let ctx = collect_project_context_files(&proj, &file.id);
                                                    last_compiled_sig.set(Some(compute_compile_signature(
                                                        &file.id,
                                                        &res.source,
                                                        &ctx,
                                                    )));
                                                }
                                                toast.success(res.message);
                                            }
                                        }
                                    }
                                } else {
                                    let prev_log = compile_error
                                        .get_untracked()
                                        .map(|d| d.log)
                                        .filter(|l| is_displayable_compiler_log(l))
                                        .unwrap_or_default();
                                    let effective_log = if is_displayable_compiler_log(&res.log)
                                        || is_compiler_timeout(&res.log)
                                    {
                                        res.log.clone()
                                    } else {
                                        prev_log
                                    };
                                    let kind = if has_fatal_tex_error(&effective_log) {
                                        CompileDiagnosticKind::Syntax
                                    } else {
                                        CompileDiagnosticKind::Other
                                    };
                                    compile_error.set(Some(CompileDiagnostic {
                                        message: res.message,
                                        log: effective_log,
                                        kind,
                                    }));
                                }
                            })
                            on_close=Callback::new(move |_| assistant_open.set(false))
                        />
                    })}
                </section>

                <div
                    class="latex-divider"
                    role="separator"
                    aria-orientation="vertical"
                    on:pointerdown=move |ev: web_sys::PointerEvent| {
                        ev.prevent_default();
                        drag_divider.set(Some("main"));
                    }
                />

                {/* Compiled PDF Preview Pane */}
                <section class="latex-pane latex-preview-pane" aria-label="Compiled PDF preview">
                    <div class="latex-pane-head latex-preview-head">
                        <div class="latex-preview-title">
                            <h2 class="latex-section-title">"Preview"</h2>
                            {move || {
                                if compile_error.get().is_none() {
                                    compiled_pdf.get().map(|cp| {
                                        let kb = (cp.bytes.len() / 1024).max(1);
                                        let via = cp.via;
                                        let eng = cp.engine.clone();
                                        view! {
                                            <span
                                                class="latex-preview-meta"
                                                title=format!("Compiled with {eng} via {via}")
                                            >
                                                {format!("{} · {} ms · {kb} KB", cp.engine, cp.duration_ms)}
                                            </span>
                                        }
                                    })
                                } else {
                                    None
                                }
                            }}
                        </div>

                        {move || {
                            let has_pdf = compiled_pdf.get().is_some() && active_location.get().is_some();
                            let show_controls = has_pdf && match compile_error.get() {
                                None => true,
                                Some(diag) => {
                                    let has_log = is_displayable_compiler_log(&diag.log);
                                    let show_repair_ui = diag.repairable() && has_log;
                                    diag.kind != CompileDiagnosticKind::NoPages && !show_repair_ui && !has_log && !repairing.get()
                                }
                            };
                            show_controls.then(|| view! {
                                <div id="latex-pdf-controls-bar" class="latex-preview-controls" role="group" aria-label="PDF preview controls">
                                    <div class="latex-preview-ctrl-group">
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm latex-preview-icon"
                                            disabled={move || pdf_current_page.get() <= 1 || pdf_loading.get()}
                                            title="Previous page"
                                            aria-label="Previous Page"
                                            on:click=move |_| scroll_pdf_to(pdf_current_page.get().saturating_sub(1))
                                        >
                                            <Icon kind=IconKind::ChevronUp size=13 />
                                        </button>
                                        <span class="latex-preview-page" aria-live="polite">
                                            {move || format!("{} / {}", pdf_current_page.get(), pdf_num_pages.get().max(1))}
                                        </span>
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm latex-preview-icon"
                                            disabled={move || pdf_current_page.get() >= pdf_num_pages.get() || pdf_loading.get()}
                                            title="Next page"
                                            aria-label="Next Page"
                                            on:click=move |_| scroll_pdf_to(pdf_current_page.get() + 1)
                                        >
                                            <Icon kind=IconKind::ChevronDown size=13 />
                                        </button>
                                    </div>

                                    <span class="latex-preview-sep" aria-hidden="true"></span>

                                    <div class="latex-preview-ctrl-group">
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm latex-preview-icon"
                                            title="Zoom out"
                                            aria-label="Zoom out"
                                            on:click=move |_| pdf_zoom_scale.update(|s| *s = (*s / 1.2).max(0.4))
                                        >
                                            <Icon kind=IconKind::ZoomOut size=13 />
                                        </button>
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm latex-preview-zoom"
                                            title="Reset zoom to 100%"
                                            on:click=move |_| pdf_zoom_scale.set(1.0)
                                        >
                                            {move || format!("{}%", (pdf_zoom_scale.get() * 100.0).round() as i32)}
                                        </button>
                                        <button
                                            type="button"
                                            class="btn quiet btn-sm latex-preview-icon"
                                            title="Zoom in"
                                            aria-label="Zoom in"
                                            on:click=move |_| pdf_zoom_scale.update(|s| *s = (*s * 1.2).min(2.8))
                                        >
                                            <Icon kind=IconKind::ZoomIn size=13 />
                                        </button>
                                    </div>
                                </div>
                            })
                        }}

                        <div class="latex-preview-actions">
                            {move || {
                                let has_pdf = compiled_pdf.get().is_some() && active_location.get().is_some();
                                let show_fit = has_pdf && match compile_error.get() {
                                    None => true,
                                    Some(diag) => {
                                        let has_log = is_displayable_compiler_log(&diag.log);
                                        let show_repair_ui = diag.repairable() && has_log;
                                        diag.kind != CompileDiagnosticKind::NoPages && !show_repair_ui && !has_log && !repairing.get()
                                    }
                                };
                                show_fit.then(|| view! {
                                    <button
                                        type="button"
                                        class="btn quiet btn-sm latex-preview-icon latex-preview-fit"
                                        title="Fit width"
                                        aria-label="Fit to pane width"
                                        on:click=move |_| pdf_zoom_scale.set(0.95)
                                    >
                                        <Icon kind=IconKind::Maximize2 size=12 />
                                    </button>
                                    <button
                                        type="button"
                                        class="btn quiet btn-sm latex-preview-icon latex-preview-fit"
                                        title="Fit page"
                                        aria-label="Fit whole page"
                                        on:click=move |_| pdf_zoom_scale.set(0.75)
                                    >
                                        <Icon kind=IconKind::Minimize2 size=12 />
                                    </button>
                                    <span class="latex-preview-sep latex-preview-fit" aria-hidden="true"></span>
                                })
                            }}
                            <button
                                type="button"
                                class="btn quiet btn-sm latex-preview-icon latex-preview-ext"
                                disabled=move || compiled_pdf.get().is_none() || compiling.get()
                                title="Open the PDF in a new browser tab"
                                aria-label="Open the compiled PDF in a new browser tab"
                                on:click=move |_| {
                                    if let (Some(cp), Some(win)) = (compiled_pdf.get_untracked(), web_sys::window()) {
                                        let _ = win.open_with_url_and_target(&cp.url, "_blank");
                                    }
                                }
                            >
                                <Icon kind=IconKind::ExternalLink size=13 />
                            </button>
                            <button
                                type="button"
                                class="btn primary btn-sm latex-preview-download"
                                disabled=move || compiled_pdf.get().is_none() || compiling.get()
                                on:click=move |_| {
                                    if let Some(cp) = compiled_pdf.get_untracked() {
                                        let base = compile_target_fname_sig.get_untracked();
                                        let fname = base
                                            .rsplit('/')
                                            .next()
                                            .unwrap_or(&base)
                                            .trim_end_matches(".tex")
                                            .to_string()
                                            + ".pdf";
                                        let _ = download_bytes(&cp.bytes, "application/pdf", &fname);
                                        toast.success("PDF downloaded.");
                                    }
                                }
                            >
                                <Icon kind=IconKind::Download size=13 />
                                <span>"PDF"</span>
                            </button>
                        </div>
                    </div>

                    <div class="latex-preview-body">
                        {move || {
                            if active_location.get().is_none() {
                                view! {
                                    <div class="latex-preview-empty">
                                        <Icon kind=IconKind::FileCode2 size=30 />
                                        <p>"No files are selected."</p>
                                        <small>"Select a .tex file in the sidebar to see its preview."</small>
                                    </div>
                                }.into_any()
                            } else if let Some(diag) = compile_error.get() {
                                let has_prev_pdf = compiled_pdf.get().is_some();
                                let has_log = is_displayable_compiler_log(&diag.log);
                                let timed_out = is_compiler_timeout(&diag.log);
                                let show_repair_ui = diag.repairable() && has_log;
                                let is_transient = !show_repair_ui && !has_log && !repairing.get();

                                if diag.kind == CompileDiagnosticKind::NoPages && !compiling.get() {
                                    view! {
                                        <div class="latex-preview-empty" role="status">
                                            <Icon kind=IconKind::FileCode2 size=30 />
                                            <p>"No pages to preview yet."</p>
                                            <small>{diag.message}</small>
                                        </div>
                                    }.into_any()
                                } else if diag.kind == CompileDiagnosticKind::NoPages {
                                    view! {
                                        <div class="latex-preview-empty" role="status">
                                            <Icon kind=IconKind::RefreshCcw size=26 class="spinner" />
                                            <p>"Compiling your document…"</p>
                                        </div>
                                    }.into_any()
                                } else if is_transient && has_prev_pdf {
                                    let banner_title = if !online.get() {
                                        "Offline — showing last compiled PDF"
                                    } else if timed_out {
                                        "Compilation timed out — showing last compiled PDF"
                                    } else {
                                        "Compilation did not finish — showing last compiled PDF"
                                    };
                                    let banner_msg = if !online.get() {
                                        "Your edits are saved on this device. Press Retry once you reconnect."
                                            .to_string()
                                    } else {
                                        diag.message.clone()
                                    };
                                    view! {
                                        <div style="display: flex; flex-direction: column; height: 100%; min-height: 0;">
                                            <div class="latex-error" role="status" style="margin: 12px 12px 0 12px; flex-shrink: 0;">
                                                <div class="latex-error-head">
                                                    {if !online.get() {
                                                        view! { <Icon kind=IconKind::WifiOff size=16 /> }.into_any()
                                                    } else {
                                                        view! { <Icon kind=IconKind::AlertCircle size=16 /> }.into_any()
                                                    }}
                                                    <strong>{banner_title}</strong>
                                                    <button
                                                        type="button"
                                                        class="btn secondary btn-sm"
                                                        disabled=move || compiling.try_get().unwrap_or(false)
                                                        on:click=move |_| run_compile()
                                                    >
                                                        <Icon kind=IconKind::RefreshCcw size=13 />
                                                        {move || if compiling.try_get().unwrap_or(false) { "Compiling…" } else { "Retry" }}
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm"
                                                        aria-label="Dismiss status banner"
                                                        on:click=move |_| compile_error.set(None)
                                                    >
                                                        <Icon kind=IconKind::X size=13 />
                                                    </button>
                                                </div>
                                                <p>{banner_msg}</p>
                                            </div>
                                            <div style="flex: 1; min-height: 0; position: relative;">
                                                <LaTeXPdfViewer
                                                    pdf_bytes=pdf_bytes_sig
                                                    sync_mode=sync_mode
                                                    sync_scroll_lock=sync_scroll_lock
                                                    editor_ref=editor_ref
                                                    gutter_ref=gutter_ref
                                                    num_pages=pdf_num_pages
                                                    current_page=pdf_current_page
                                                    loading=pdf_loading
                                                    zoom_scale=pdf_zoom_scale
                                                />
                                            </div>
                                        </div>
                                    }.into_any()
                                } else if !online.get() && !repairing.get() {
                                    view! {
                                        <div class="latex-error">
                                            <div class="latex-error-head">
                                                <Icon kind=IconKind::WifiOff size=16 />
                                                <strong>"Compiling is paused while offline"</strong>
                                            </div>
                                            <p>"Your edits are saved on this device. Press Compile again once you reconnect."</p>
                                        </div>
                                    }.into_any()
                                } else {
                                    let log_tail: String = if has_log {
                                        let chars: Vec<char> = diag.log.chars().collect();
                                        let skip = chars.len().saturating_sub(6000);
                                        chars[skip..].iter().collect()
                                    } else {
                                        String::new()
                                    };
                                    let diag_msg = diag.message.clone();
                                    view! {
                                        <div class="latex-error">
                                            <div class="latex-error-head">
                                                <Icon kind=IconKind::AlertCircle size=16 />
                                                <strong>
                                                    {move || if repairing.get() {
                                                        "Repairing your document"
                                                    } else if show_repair_ui {
                                                        "LaTeX syntax error"
                                                    } else if timed_out {
                                                        "Compilation timed out"
                                                    } else if has_log {
                                                        "Compiler requirements not met"
                                                    } else {
                                                        "Compilation did not finish"
                                                    }}
                                                </strong>
                                                {move || (repairing.get() || show_repair_ui).then(|| view! {
                                                    <button
                                                        type="button"
                                                        class="btn secondary btn-sm"
                                                        on:click=move |_| {
                                                            assistant_open.set(true);
                                                            mobile_pane.set("editor");
                                                        }
                                                    >
                                                        <Icon kind=IconKind::Sparkles size=13 />
                                                        "Repair status"
                                                    </button>
                                                })}
                                                {move || (!repairing.try_get().unwrap_or(false) && !show_repair_ui).then(|| view! {
                                                    <button
                                                        type="button"
                                                        class="btn secondary btn-sm"
                                                        disabled=move || compiling.try_get().unwrap_or(false)
                                                        on:click=move |_| run_compile()
                                                    >
                                                        <Icon kind=IconKind::RefreshCcw size=13 />
                                                        {move || if compiling.try_get().unwrap_or(false) { "Compiling…" } else { "Retry compile" }}
                                                    </button>
                                                })}
                                                {has_log.then(|| view! {
                                                    <button
                                                        type="button"
                                                        class="btn quiet btn-sm"
                                                        on:click=move |_| show_log.update(|v| *v = !*v)
                                                    >
                                                        {move || if show_log.get() { "Hide log" } else { "Show log" }}
                                                    </button>
                                                })}
                                            </div>
                                            <p>
                                                {move || if repairing.get() {
                                                    "The assistant is fixing errors and recompiling automatically.".to_string()
                                                } else if show_repair_ui {
                                                    "LaTeX compilation failed with syntax errors. Open Repair status to fix them or inspect the compiler log.".to_string()
                                                } else {
                                                    diag_msg.clone()
                                                }}
                                            </p>
                                            {move || (show_log.get() && has_log).then(|| view! {
                                                <pre class="latex-log" aria-label="Compiler output">{log_tail.clone()}</pre>
                                            })}
                                        </div>
                                    }.into_any()
                                }
                            } else if compiling.get() && compiled_pdf.get().is_none() {
                                view! {
                                    <div class="latex-preview-empty">
                                        <Icon kind=IconKind::RefreshCcw size=26 class="spinner" />
                                        <p>"Compiling your document…"</p>
                                    </div>
                                }.into_any()
                            } else if compiled_pdf.get().is_some() {
                                view! {
                                    <LaTeXPdfViewer
                                        pdf_bytes=pdf_bytes_sig
                                        sync_mode=sync_mode
                                        sync_scroll_lock=sync_scroll_lock
                                        editor_ref=editor_ref
                                        gutter_ref=gutter_ref
                                        num_pages=pdf_num_pages
                                        current_page=pdf_current_page
                                        loading=pdf_loading
                                        zoom_scale=pdf_zoom_scale
                                    />
                                }.into_any()
                            } else {
                                view! {
                                    <div class="latex-preview-empty">
                                        <Icon kind=IconKind::FileCode2 size=30 />
                                        <p>"No PDF yet."</p>
                                        <small>"Press " <strong>"Compile"</strong> " (or Ctrl+Enter) to build the preview."</small>
                                    </div>
                                }.into_any()
                            }
                        }}
                    </div>
                </section>
            </div>

            {/* Name Prompt Dialog */}
            {move || name_prompt.get().and_then(|np| {
                let (title, label, confirm_lbl) = match np.mode {
                    NameMode::NewFile => (
                        "New file",
                        "File path (.tex default; .bib, .sty, .cls, .bst, .txt supported)",
                        "Create",
                    ),
                    NameMode::NewSubfolder => (
                        "New subfolder",
                        "Folder & initial file path (e.g. sections/intro.tex)",
                        "Create",
                    ),
                    NameMode::RenameNode => ("Rename", "New name or relative path", "Rename"),
                    NameMode::RenameToolbar => return None,
                };
                Some(view! {
                    <div
                        class="modal-backdrop"
                        style="z-index: 70;"
                        on:click=move |ev| {
                            if ev.target() == ev.current_target() {
                                name_prompt.set(None);
                            }
                        }
                    >
                        <div class="modal-panel sm latex-name-dialog" role="dialog" aria-modal="true">
                            <h2>{title}</h2>
                            <label>
                                {label}
                                <input
                                    type="text"
                                    prop:value=move || name_input.get()
                                    on:input=move |ev| name_input.set(event_target_value(&ev))
                                    on:keydown=move |ev| {
                                        if ev.is_composing() || ev.key_code() == 229 { return; }
                                        if ev.key() == "Enter" {
                                            ev.prevent_default();
                                            submit_name_prompt();
                                        }
                                    }
                                />
                            </label>
                            <footer>
                                <button type="button" class="btn quiet" on:click=move |_| name_prompt.set(None)>
                                    "Cancel"
                                </button>
                                <button
                                    type="button"
                                    class="btn primary"
                                    disabled=move || name_input.get().trim().is_empty()
                                    on:click=move |_| submit_name_prompt()
                                >
                                    {confirm_lbl}
                                </button>
                            </footer>
                        </div>
                    </div>
                })
            })}

            {/* Move File Dialog */}
            {move || move_dialog.get().map(|item_id| {
                let ws = workspace.get();
                let mut targets: Vec<(String, String)> = Vec::new();
                for node in &ws.tree {
                    match node {
                        LatexRootNode::Folder(f) => {
                            for p in &f.projects {
                                if !p.files.iter().any(|x| x.id == item_id) {
                                    targets.push((p.id.clone(), format!("{} / {}", f.name, p.name)));
                                }
                            }
                        }
                        LatexRootNode::Project(p) => {
                            if !p.files.iter().any(|x| x.id == item_id) {
                                targets.push((p.id.clone(), p.name.clone()));
                            }
                        }
                    }
                }
                if move_target_sel.get_untracked().is_empty() {
                    if let Some((first_id, _)) = targets.first() {
                        move_target_sel.set(first_id.clone());
                    }
                }
                let empty = targets.is_empty();
                let item_id_apply = item_id.clone();

                view! {
                    <div
                        class="modal-backdrop"
                        style="z-index: 70;"
                        on:click=move |ev| {
                            if ev.target() == ev.current_target() {
                                move_dialog.set(None);
                            }
                        }
                    >
                        <div class="modal-panel sm latex-name-dialog" role="dialog" aria-modal="true">
                            <h2>"Move file"</h2>
                            {if empty {
                                view! { <p style="margin: 0; font-size: 13.5px; color: var(--secondary);">"No other project available yet."</p> }.into_any()
                            } else {
                                view! {
                                    <label>
                                        "Move to project"
                                        <select
                                            prop:value=move || move_target_sel.get()
                                            on:change=move |ev| move_target_sel.set(event_target_value(&ev))
                                        >
                                            {targets.into_iter().map(|(tid, lbl)| view! {
                                                <option value=tid>{lbl}</option>
                                            }).collect_view()}
                                        </select>
                                    </label>
                                }.into_any()
                            }}
                            <footer>
                                <button type="button" class="btn quiet" on:click=move |_| move_dialog.set(None)>
                                    "Cancel"
                                </button>
                                <button
                                    type="button"
                                    class="btn primary"
                                    disabled=empty
                                    on:click=move |_| {
                                        let dst = move_target_sel.get_untracked();
                                        let ws_curr = workspace.get_untracked();
                                        let next_tree = move_file(&ws_curr.tree, &item_id_apply, &dst, now_ms());
                                        persist_ws(
                                            LatexWorkspaceState {
                                                tree: next_tree,
                                                active_file_id: ws_curr.active_file_id,
                                            },
                                            HashSet::new(),
                                        );
                                        move_dialog.set(None);
                                        toast.success("Moved file.");
                                    }
                                >
                                    "Move"
                                </button>
                            </footer>
                        </div>
                    </div>
                }
            })}

            {move || delete_prompt.get().map(|dp| view! {
                <ConfirmDialog
                    title=format!("Delete “{}”?", dp.label)
                    message=dp.extra.clone()
                    confirm_label="Delete"
                    danger=true
                    on_confirm=Callback::new(move |_| {
                        cancel_auto_compile_timer();
                        let ws_curr = workspace.get_untracked();
                        let prev_active = ws_curr.active_file_id.clone();
                        let now = now_ms();
                        let opened_pid = opened_project_id.get_untracked();
                        let (mut next_tree, next_active, removed_ids) = if dp.kind == "selection" {
                            let mut tree = ws_curr.tree;
                            let mut removed_all = HashSet::new();
                            for fid in selected_file_ids.get_untracked() {
                                let (nt, rem) = remove_tree_node(&tree, &fid, now);
                                tree = nt;
                                removed_all.extend(rem);
                            }
                            let next_active = ws_curr
                                .active_file_id
                                .filter(|a| !removed_all.contains(a))
                                .or_else(|| {
                                    opened_pid
                                        .as_deref()
                                        .and_then(|pid| find_project(&tree, pid))
                                        .and_then(|p| p.files.first().map(|f| f.id.clone()))
                                })
                                .or_else(|| first_file_id(&tree));
                            selected_file_ids.set(HashSet::new());
                            (tree, next_active, removed_all)
                        } else {
                            let (tree, rem) = remove_tree_node(&ws_curr.tree, &dp.id, now);
                            let next_active = ws_curr
                                .active_file_id
                                .filter(|a| !rem.contains(a))
                                .or_else(|| {
                                    opened_pid
                                        .as_deref()
                                        .and_then(|pid| find_project(&tree, pid))
                                        .and_then(|p| p.files.first().map(|f| f.id.clone()))
                                })
                                .or_else(|| first_file_id(&tree));
                            (tree, next_active, rem)
                        };
                        let opened_proj_active = opened_pid
                            .as_deref()
                            .and_then(|pid| find_project(&next_tree, pid))
                            .and_then(|p| {
                                next_active
                                    .as_deref()
                                    .and_then(|fid| p.files.iter().find(|f| f.id == fid))
                                    .or_else(|| p.files.first())
                                    .map(|f| (p.id.clone(), f.id.clone()))
                            });
                        if let Some((pid, fid)) = opened_proj_active.as_ref() {
                            next_tree = set_project_main_file(&next_tree, pid, fid, now);
                        }
                        if prev_active != next_active || opened_proj_active.is_none() {
                            compile_error.set(None);
                            last_compiled_sig.set(None);
                            if next_active.is_none() || opened_proj_active.is_none() {
                                if let Some(old) = compiled_pdf.get_untracked() {
                                    revoke_blob_url(&old.url);
                                }
                                compiled_pdf.set(None);
                            }
                        }
                        persist_ws(
                            LatexWorkspaceState {
                                tree: next_tree,
                                active_file_id: next_active,
                            },
                            removed_ids,
                        );
                        toast.success("Deleted.");
                    })
                    on_close=Callback::new(move |_| delete_prompt.set(None))
                />
            })}

            {move || confirm_clear.get().then(|| view! {
                <ConfirmDialog
                    title="Clear this file?"
                    message="All contents of the active file will be removed. This cannot be undone."
                    confirm_label="Clear file"
                    danger=true
                    on_confirm=Callback::new(move |_| {
                        let ws_curr = workspace.get_untracked();
                        if let Some(ref fid) = ws_curr.active_file_id {
                            let next_tree = update_file_content(&ws_curr.tree, fid, String::new(), now_ms());
                            persist_ws(
                                LatexWorkspaceState {
                                    tree: next_tree,
                                    active_file_id: ws_curr.active_file_id.clone(),
                                },
                                HashSet::new(),
                            );
                        }
                    })
                    on_close=Callback::new(move |_| confirm_clear.set(false))
                />
            })}

            <ImportWorkspaceModal
                is_open=import_modal_open
                active_project=Signal::derive(move || active_location.get().map(|(p, _)| p))
                initial_files=Signal::derive(move || dropped_import_payload.get())
                on_import=Callback::new(move |(files, opts): (Vec<ExtractedCodeFile>, IntegrationOptions)| {
                    let ws_curr = workspace.get_untracked();
                    let imported_count = files.iter().filter(|f| f.selected).count();
                    let (next_tree, first_file_id, target_proj_id) = integrate_imported_files(
                        &ws_curr.tree,
                        &files,
                        &opts,
                        now_ms(),
                        next_uid,
                    );
                    if imported_count > 0 {
                        if let Some(pid) = target_proj_id {
                            opened_project_id.set(Some(pid));
                        }
                        persist_ws(
                            LatexWorkspaceState {
                                tree: next_tree,
                                active_file_id: first_file_id.or(ws_curr.active_file_id),
                            },
                            HashSet::new(),
                        );
                        toast.success(format!(
                            "Imported {imported_count} file(s) into project."
                        ));
                    }
                })
                on_close=Callback::new(move |_| import_modal_open.set(false))
            />

            <AuthModal
                is_open=auth_modal_open
                initial_mode=auth_modal_mode.get()
                on_close=Callback::new(move |_| auth_modal_open.set(false))
            />

            <UserProfile
                is_open=profile_open
                on_close=Callback::new(move |_| profile_open.set(false))
            />
        </div>
    }
}
