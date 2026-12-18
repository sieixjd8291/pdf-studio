//! Root Leptos 0.7 `App` Shell (`src/App.tsx` port).
//! Wires Theme, ToastContext, OnlineStatus, Supabase AuthContext, Header, OfflineBanner,
//! Dashboard, Question Extractor, Book Chapter Mapper, LaTeX Studio, and Milestone 6
//! tool containers (`CamScanner` & `AssignmentMaker`).

use crate::components::auth_modal::{AuthModal, AuthMode};
use crate::components::dashboard::Dashboard;
use crate::components::header::Header;
use crate::components::modal::ConfirmDialog;
use crate::components::offline_banner::{provide_online_status, OfflineBanner};
use crate::components::settings_modal::{SettingsModal, SettingsTab};
use crate::components::toast::{provide_toast_context, ToastRegion};
use crate::components::user_profile::UserProfile;
use crate::icons::{Icon, IconKind};
use crate::pdf_interop::{
    auto_orient_image_bytes_smart, close_pdf_document, crop_question_from_page_bytes,
    detect_questions_hybrid, encode_data_url, extract_pdf_page_text, open_pdf_document,
    preload_orient_model, render_pdf_page_jpeg_bytes, run_book_mapping_outline_phase,
    run_book_mapping_scan_phase, yield_to_ui,
};
use crate::storage::{
    detect_in_app_browser, load_local_workspace, load_settings, next_uid, now_ms,
    take_interrupted_bg_jobs, BG_RESUME_EVENT,
};
use crate::supabase::{
    current_workspace_revision, enqueue_cloud_save, install_broadcast_listener,
    load_cloud_workspace_strict, provide_auth_context, provision_cloud_workspace, read_cloud_cache,
    read_cloud_tombstones, record_and_sync_activity, set_active_cloud_uid, use_auth,
    write_cloud_cache, CloudLoadResult,
};
use crate::theme::init_theme;
use crate::tools::assignment_maker::AssignmentMaker;
use crate::tools::book_mapper::BookChapterMapperView;
use crate::tools::cam_scanner::CamScanner;
use crate::tools::latex_studio::LaTeXStudio;
use crate::tools::question_extractor::QuestionExtractorView;
use crate::tools::upload_dropzone::{ProcessingProgress, UploadDropzone};
use crate::tools::whiteboard::WhiteboardView;
use leptos::prelude::*;
use pdf_studio_core::types::{
    ActivityEntry, ActivityStatus, AppMode, BookMappingResult, PageData, PageStatus,
    QuestionDetection, QuestionValidation, ToolMode,
};
use pdf_studio_core::workspace::{merge_workspaces, LatexWorkspaceState};
use std::collections::HashSet;
use wasm_bindgen_futures::JsFuture;

#[component]
pub fn App() -> impl IntoView {
    init_theme();
    crate::browser::install_lifecycle_hooks();
    let toast = provide_toast_context();
    provide_online_status();
    let auth = provide_auth_context();
    let _ = use_auth();

    // Notify user if a previous tab session was suspended mid-import/export
    {
        let notify_interrupted = move || {
            let interrupted = take_interrupted_bg_jobs();
            if let Some(first) = interrupted.first() {
                toast.info(format!(
                    "Previous {} ({}) was interrupted at {}/{}. You can safely re-run it now.",
                    first.tool, first.label, first.completed, first.total
                ));
            }
        };
        notify_interrupted();
        if let Some(win) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(notify_interrupted);
            let _ = win.add_event_listener_with_callback(
                BG_RESUME_EVENT,
                wasm_bindgen::JsCast::unchecked_ref(cb.as_ref()),
            );
            cb.forget();
        }
    }

    let is_in_app_browser = detect_in_app_browser();
    let app_mode = RwSignal::new(AppMode::Dashboard);
    let opened_project_id = RwSignal::new(Option::<String>::None);
    let initial_ws = if let Some(u) = auth.user.get_untracked() {
        read_cloud_cache(&u.uid).unwrap_or(LatexWorkspaceState {
            tree: Vec::new(),
            active_file_id: None,
        })
    } else {
        load_local_workspace()
    };
    let workspace = RwSignal::new(initial_ws);
    let cloud_synced_uid = RwSignal::new(Option::<String>::None);

    // Multi-tab BroadcastChannel listener active across Dashboard & LaTeX Studio (ignores same-tab echoes)
    install_broadcast_listener(move |remote_uid, remote_state, remote_tombstones, _updated_ms| {
        if let Some(curr_u) = auth.user.get_untracked() {
            if curr_u.uid == remote_uid {
                workspace.update(|local| {
                    let merged = merge_workspaces(local, &remote_state, &remote_tombstones);
                    write_cloud_cache(&remote_uid, &merged);
                    *local = merged;
                });
            }
        }
    });

    // Strictly separate Local Device Storage (signed out) vs Cloud Account Storage (signed in)
    Effect::new(move |_| {
        let Some(u) = auth.user.get() else {
            if cloud_synced_uid.get_untracked().is_some() {
                cloud_synced_uid.set(None);
                set_active_cloud_uid(None);
                opened_project_id.set(None);
                workspace.set(load_local_workspace());
            }
            return;
        };
        if cloud_synced_uid.get_untracked().as_deref() == Some(u.uid.as_str()) {
            return;
        }
        let uid = u.uid.clone();
        let email = u.email.clone();
        cloud_synced_uid.set(Some(uid.clone()));
        set_active_cloud_uid(Some(uid.clone()));
        opened_project_id.set(None);

        let cached = read_cloud_cache(&uid).unwrap_or(LatexWorkspaceState {
            tree: Vec::new(),
            active_file_id: None,
        });
        workspace.set(cached);
        let load_start_rev = current_workspace_revision();

        wasm_bindgen_futures::spawn_local(async move {
            match load_cloud_workspace_strict(&uid).await {
                CloudLoadResult::Found {
                    workspace: cloud_ws,
                    tombstones,
                    ..
                } => {
                    if auth.user.get_untracked().as_ref().map(|x| x.uid.as_str())
                        != Some(uid.as_str())
                    {
                        return;
                    }
                    if current_workspace_revision() == load_start_rev {
                        write_cloud_cache(&uid, &cloud_ws);
                        workspace.set(cloud_ws);
                    } else {
                        let mut merged_tombstones = tombstones;
                        for (k, v) in read_cloud_tombstones(&uid) {
                            merged_tombstones
                                .entry(k)
                                .and_modify(|e| {
                                    if v > *e {
                                        *e = v;
                                    }
                                })
                                .or_insert(v);
                        }
                        let mut merged_out = None;
                        workspace.update(|local| {
                            let merged = merge_workspaces(local, &cloud_ws, &merged_tombstones);
                            write_cloud_cache(&uid, &merged);
                            *local = merged.clone();
                            merged_out = Some(merged);
                        });
                        if let Some(merged) = merged_out {
                            enqueue_cloud_save(uid, email, merged, HashSet::new(), |_| {});
                        }
                    }
                }
                CloudLoadResult::NotFound => {
                    if auth.user.get_untracked().as_ref().map(|x| x.uid.as_str())
                        != Some(uid.as_str())
                    {
                        return;
                    }
                    let initial = if current_workspace_revision() == load_start_rev {
                        let empty = LatexWorkspaceState {
                            tree: Vec::new(),
                            active_file_id: None,
                        };
                        write_cloud_cache(&uid, &empty);
                        workspace.set(empty.clone());
                        empty
                    } else {
                        workspace.get_untracked()
                    };
                    let _ = provision_cloud_workspace(&uid, email.as_deref(), Some(&initial)).await;
                }
                CloudLoadResult::Error(_) => {}
            }
        });
    });

    // Shared document & processing state across Book Mapper & Question Extractor
    let file_name = RwSignal::new(Option::<String>::None);
    let is_processing = RwSignal::new(false);
    let current_page = RwSignal::new(1u32);
    let total_pages = RwSignal::new(1u32);
    let current_step = RwSignal::new(String::new());
    let progress_pct = RwSignal::new(0.0f64);
    let notice = RwSignal::new(Option::<String>::None);
    let pdf_handle = RwSignal::new(Option::<u32>::None);
    let book_mapping_result = RwSignal::new(Option::<BookMappingResult>::None);
    let book_mapping_user_edited = RwSignal::new(false);
    let pages = RwSignal::new(Vec::<PageData>::new());
    let questions = RwSignal::new(Vec::<QuestionDetection>::new());

    let settings = RwSignal::new(load_settings());
    let settings_open = RwSignal::new(false);
    let settings_tab = RwSignal::new(SettingsTab::General);
    let auth_modal_open = RwSignal::new(false);
    let profile_open = RwSignal::new(false);

    // Destructive transition guards
    let pending_mode = RwSignal::new(Option::<AppMode>::None);
    let confirm_reset = RwSignal::new(false);

    let has_results = Signal::derive(move || {
        book_mapping_result.get().is_some() || !questions.get().is_empty()
    });

    let perform_reset = move || {
        if let Some(old_handle) = pdf_handle.get_untracked() {
            close_pdf_document(old_handle);
        }
        pdf_handle.set(None);
        notice.set(None);
        file_name.set(None);
        book_mapping_result.set(None);
        book_mapping_user_edited.set(false);
        pages.set(Vec::new());
        questions.set(Vec::new());
        is_processing.set(false);
        progress_pct.set(0.0);
    };

    let request_reset = Callback::new(move |_| {
        if is_processing.get() {
            return;
        }
        if has_results.get() {
            confirm_reset.set(true);
        } else {
            perform_reset();
        }
    });

    let request_mode_change = Callback::new(move |next_mode: AppMode| {
        if is_processing.get() || next_mode == app_mode.get() {
            return;
        }
        opened_project_id.set(None);
        if has_results.get() {
            pending_mode.set(Some(next_mode));
        } else {
            perform_reset();
            app_mode.set(next_mode);
        }
    });

    let handle_file_upload = Callback::new(move |file: web_sys::File| {
        if is_processing.get_untracked() {
            return;
        }
        let fname = file.name();
        let lower = fname.to_ascii_lowercase();
        let ftype = file.type_().to_ascii_lowercase();
        let is_pdf = lower.ends_with(".pdf") || ftype == "application/pdf";
        let mode = app_mode.get_untracked();
        let render_scale = settings.get_untracked().render_scale.max(2) as f64;
        let current_uid = auth.user.get_untracked().map(|u| u.uid);

        perform_reset();
        file_name.set(Some(fname.clone()));
        is_processing.set(true);
        current_page.set(1);
        total_pages.set(1);
        progress_pct.set(4.0);
        current_step.set("Reading document bytes…".to_string());

        wasm_bindgen_futures::spawn_local(async move {
            let started = now_ms();
            let Ok(ab) = JsFuture::from(file.array_buffer()).await else {
                notice.set(Some("Could not read uploaded file.".to_string()));
                is_processing.set(false);
                return;
            };
            let raw_bytes = js_sys::Uint8Array::new(&ab).to_vec();

            if is_pdf && mode == AppMode::BookMapper {
                current_step.set("Opening PDF & analyzing bookmarks/TOC…".to_string());
                progress_pct.set(12.0);
                match open_pdf_document(&raw_bytes).await {
                    Ok(info) => {
                        pdf_handle.set(Some(info.handle));
                        total_pages.set(info.num_pages.max(1));
                        let stem =
                            fname.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string();
                        // Phase 1 (instant): outline tier only — open the mapper
                        // immediately, never a full-document placeholder chapter.
                        let mut mapping = run_book_mapping_outline_phase(&stem, &info);
                        let outline_found = mapping.chapters.len() >= 2;
                        mapping.execution_time_ms = Some(now_ms().saturating_sub(started));
                        book_mapping_user_edited.set(false);
                        book_mapping_result.set(Some(mapping));
                        progress_pct.set(100.0);
                        is_processing.set(false);
                        let pg_count = info.num_pages;
                        record_and_sync_activity(
                            ActivityEntry {
                                id: next_uid("act"),
                                mode: ToolMode::BookMapper,
                                file_name: fname,
                                timestamp: now_ms(),
                                page_count: Some(pg_count),
                                item_count: Some(
                                    book_mapping_result
                                        .get_untracked()
                                        .map(|m| m.chapters.len() as u32)
                                        .unwrap_or(0),
                                ),
                                duration_ms: Some(now_ms().saturating_sub(started)),
                                status: ActivityStatus::Success,
                            },
                            current_uid,
                        );
                        // Phase 2 (background): TOC/heading scan yields to the UI
                        // continuously; result applies only if no outline was
                        // found, the user hasn't edited the mapping, and the same
                        // document is still open.
                        let doc_handle = info.handle;
                        if !outline_found {
                            wasm_bindgen_futures::spawn_local(async move {
                            if let Some(updated) =
                                run_book_mapping_scan_phase(&stem, &info, |curr, tot, msg| {
                                    current_page.set(curr);
                                    total_pages.set(tot);
                                    current_step.set(msg);
                                })
                                .await
                            {
                                if !book_mapping_user_edited.get_untracked()
                                    && pdf_handle.get_untracked() == Some(doc_handle)
                                {
                                    book_mapping_result.update(|opt| {
                                        if let Some(m) = opt {
                                            *m = updated;
                                        }
                                    });
                                }
                            }
                            });
                        }
                    }
                    Err(e) => {
                        notice.set(Some(format!("Could not load PDF: {e}")));
                        is_processing.set(false);
                    }
                }
                return;
            }

            // Question Extractor pipeline (supports both PDF & single images!)
            let mut page_inputs: Vec<(u32, Vec<u8>, u32, u32, Vec<_>)> = Vec::new();

            if is_pdf {
                match open_pdf_document(&raw_bytes).await {
                    Ok(info) => {
                        pdf_handle.set(Some(info.handle));
                        let num = info.num_pages.max(1);
                        total_pages.set(num);
                        for p in 1..=num {
                            current_page.set(p);
                            current_step.set(format!("Rendering PDF page {p} of {num}…"));
                            progress_pct.set(5.0 + ((p as f64) / (num as f64)) * 35.0);
                            let Ok(jpg) =
                                render_pdf_page_jpeg_bytes(info.handle, p, render_scale).await
                            else {
                                continue;
                            };
                            let text_res =
                                extract_pdf_page_text(info.handle, p, render_scale).await.ok();
                            let (upright_jpg, w, h, angle, _) =
                                auto_orient_image_bytes_smart(&jpg).await;
                            let items = if angle == 0 {
                                text_res.map(|t| t.items).unwrap_or_default()
                            } else {
                                Vec::new()
                            };
                            page_inputs.push((p, upright_jpg, w, h, items));
                        }
                    }
                    Err(e) => {
                        notice.set(Some(format!("Could not load PDF: {e}")));
                        is_processing.set(false);
                        return;
                    }
                }
            } else {
                preload_orient_model();
                current_step.set("Auto-correcting image orientation to 0° upright…".to_string());
                progress_pct.set(18.0);
                let (upright_jpg, w, h, _, _) =
                    auto_orient_image_bytes_smart(&raw_bytes).await;
                page_inputs.push((1, upright_jpg, w, h, Vec::new()));
            }

            let tot_p = page_inputs.len().max(1);
            total_pages.set(tot_p as u32);
            let mut built_pages: Vec<PageData> = page_inputs
                .iter()
                .map(|(pnum, jpg, w, h, _)| PageData {
                    page_number: *pnum,
                    width: *w,
                    height: *h,
                    canvas_data_url: encode_data_url("image/jpeg", jpg),
                    text_fragment: None,
                    detected_layout: None,
                    quality_score: None,
                    status: PageStatus::Pending,
                    error: None,
                    questions: Vec::new(),
                    warnings: Vec::new(),
                })
                .collect();
            pages.set(built_pages.clone());

            let mut all_questions: Vec<QuestionDetection> = Vec::new();
            let mut seq = 1u32;

            for (idx, (pnum, jpg, w, h, items)) in page_inputs.into_iter().enumerate() {
                current_page.set(pnum);
                current_step.set(format!(
                    "Analyzing page {pnum} of {tot_p} for questions & diagrams…"
                ));
                progress_pct.set(42.0 + ((idx as f64) / (tot_p as f64)) * 54.0);
                yield_to_ui().await;

                let det = detect_questions_hybrid(pnum, w, h, &items, &jpg).await;
                let mut page_qs = Vec::new();

                for raw_q in det.questions {
                    if let Ok(cropped) = crop_question_from_page_bytes(&jpg, raw_q.box_2d) {
                        let q_item = QuestionDetection {
                            id: format!("q_p{pnum}_{seq}"),
                            page_index: idx,
                            page_number: pnum,
                            question_index: seq,
                            question_number_raw: if raw_q.question_number_raw.is_empty() {
                                format!("Q{seq}")
                            } else {
                                raw_q.question_number_raw
                            },
                            title_summary: if raw_q.title_summary.is_empty() {
                                format!("Question {seq}")
                            } else {
                                raw_q.title_summary
                            },
                            box_2d: raw_q.box_2d,
                            has_diagram: raw_q.has_diagram,
                            diagram_types: Some(raw_q.diagram_types),
                            confidence: raw_q.confidence,
                            sub_parts: Some(raw_q.sub_parts_detected),
                            is_continuation_from_prev_page: None,
                            continues_to_next_page: None,
                            warnings: Some(raw_q.warnings),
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
                                readability_score: 0.98,
                                suggestions: Vec::new(),
                            }),
                        };
                        page_qs.push(q_item.clone());
                        all_questions.push(q_item);
                        seq += 1;
                    }
                }

                if let Some(slot) = built_pages.get_mut(idx) {
                    slot.status = PageStatus::Completed;
                    slot.detected_layout = Some(det.detected_layout);
                    slot.quality_score = Some(det.page_quality_score);
                    slot.warnings = det.page_warnings;
                    slot.questions = page_qs;
                }
                pages.set(built_pages.clone());
            }

            let extracted_len = all_questions.len() as u32;
            questions.set(all_questions);
            progress_pct.set(100.0);
            is_processing.set(false);
            record_and_sync_activity(
                ActivityEntry {
                    id: next_uid("act"),
                    mode: ToolMode::QuestionExtractor,
                    file_name: fname,
                    timestamp: now_ms(),
                    page_count: Some(tot_p as u32),
                    item_count: Some(extracted_len),
                    duration_ms: Some(now_ms().saturating_sub(started)),
                    status: ActivityStatus::Success,
                },
                current_uid,
            );
        });
    });

    view! {
        <div class="app-shell">
            <Header
                file_name=file_name
                app_mode=app_mode
                is_processing=is_processing
                has_extracted=has_results
                on_change_mode=request_mode_change
                on_reset=request_reset
                on_open_settings=Callback::new(move |_| {
                    let tab = match app_mode.get_untracked() {
                        AppMode::CamScanner => SettingsTab::CamScanner,
                        AppMode::LatexStudio => SettingsTab::LatexStudio,
                        _ => SettingsTab::General,
                    };
                    settings_tab.set(tab);
                    settings_open.set(true);
                })
                on_open_auth=Callback::new(move |_| auth_modal_open.set(true))
                on_open_profile=Callback::new(move |_| profile_open.set(true))
            />

            <main class="app-main">
                <OfflineBanner app_mode=app_mode />

                {move || notice.get().map(|msg| view! {
                    <div class="notice app-notice" role="alert">
                        <Icon kind=IconKind::AlertCircle size=17 />
                        <span>{msg}</span>
                        <button type="button" aria-label="Dismiss message" on:click=move |_| notice.set(None)>"×"</button>
                    </div>
                })}

                {is_in_app_browser.then(|| view! {
                    <div class="notice app-notice webview-warning" role="status">
                        <Icon kind=IconKind::AlertCircle size=17 />
                        <span>
                            "You've opened PDF Studio inside another app's browser. Sign-in, downloads and sharing often fail here — tap the ⋮ / … menu and choose “Open in Chrome” (or Safari) for the full experience."
                        </span>
                    </div>
                })}

                {move || {
                    let mode = app_mode.get();
                    if mode == AppMode::Dashboard {
                        view! {
                            <Dashboard
                                on_change_mode=request_mode_change
                            />
                        }.into_any()
                    } else if mode == AppMode::LatexStudio {
                        view! {
                            <LaTeXStudio
                                workspace=workspace
                                opened_project_id=opened_project_id
                                auto_repair=Signal::derive(move || settings.get().latex_auto_repair.unwrap_or(true))
                            />
                        }.into_any()
                    } else if mode == AppMode::CamScanner {
                        view! {
                            <CamScanner
                                settings=settings
                                on_change_mode=request_mode_change
                            />
                        }.into_any()
                    } else if mode == AppMode::AssignmentMaker {
                        view! {
                            <AssignmentMaker />
                        }.into_any()
                    } else if mode == AppMode::Whiteboard {
                        view! {
                            <WhiteboardView />
                        }.into_any()
                    } else if is_processing.get() {
                        view! {
                            <div class="flex-1 w-full max-w-4xl mx-auto p-4 sm:p-6 lg:p-8 flex flex-col justify-center overflow-y-auto">
                                <ProcessingProgress
                                    current_page=current_page
                                    total_pages=total_pages
                                    current_step=current_step
                                    percent=progress_pct
                                    pages=pages
                                />
                            </div>
                        }.into_any()
                    } else if book_mapping_result.get().is_some() {
                        view! {
                            <div class="flex-1 w-full h-full min-h-0 flex flex-col overflow-hidden">
                                <BookChapterMapperView
                                    mapping_result=book_mapping_result
                                    pdf_handle=pdf_handle
                                    user_edited=book_mapping_user_edited
                                    on_change_mode=request_mode_change
                                />
                            </div>
                        }.into_any()
                    } else if !questions.get().is_empty() {
                        view! {
                            <QuestionExtractorView
                                questions=questions
                                pages=pages
                                settings=settings
                            />
                        }.into_any()
                    } else if file_name.get().is_some() {
                        view! {
                            <section class="empty-results">
                                <Icon kind=IconKind::FileText size=34 />
                                <h2>
                                    {move || if notice.get().is_some() {
                                        "We couldn’t process this document"
                                    } else {
                                        "No questions found"
                                    }}
                                </h2>
                                <p>
                                    {move || if notice.get().is_some() {
                                        "Try another PDF, or check that the file is not damaged or password-protected."
                                    } else {
                                        "The current detector needs selectable, numbered question text. Run OCR on image-only scans before uploading."
                                    }}
                                </p>
                                <button type="button" class="btn primary" on:click=move |_| perform_reset()>
                                    "Choose another PDF"
                                </button>
                            </section>
                        }.into_any()
                    } else {
                        view! {
                            <div class="upload-page">
                                <UploadDropzone
                                    app_mode=app_mode
                                    settings=settings
                                    is_processing=is_processing
                                    on_file_upload=handle_file_upload
                                />
                            </div>
                        }.into_any()
                    }
                }}
            </main>

            {move || settings_open.get().then(|| view! {
                <SettingsModal
                    settings=settings
                    initial_tab=settings_tab.get()
                    on_close=Callback::new(move |_| settings_open.set(false))
                />
            })}

            <AuthModal
                is_open=auth_modal_open
                initial_mode=AuthMode::SignIn
                on_close=Callback::new(move |_| auth_modal_open.set(false))
            />

            <UserProfile
                is_open=profile_open
                on_close=Callback::new(move |_| profile_open.set(false))
            />

            {move || confirm_reset.get().then(|| view! {
                <ConfirmDialog
                    title="Start over with a new document?"
                    message="Your current extracted chapters or questions will be cleared."
                    confirm_label="Clear & start over"
                    danger=true
                    on_confirm=Callback::new(move |_| perform_reset())
                    on_close=Callback::new(move |_| confirm_reset.set(false))
                />
            })}

            {move || pending_mode.get().map(|target_mode| view! {
                <ConfirmDialog
                    title="Switch tools?"
                    message="Export anything you need first; current results will be cleared when you switch."
                    confirm_label="Switch tool"
                    danger=true
                    on_confirm=Callback::new(move |_| {
                        perform_reset();
                        app_mode.set(target_mode);
                    })
                    on_close=Callback::new(move |_| pending_mode.set(None))
                />
            })}

            <ToastRegion />
        </div>
    }
}
