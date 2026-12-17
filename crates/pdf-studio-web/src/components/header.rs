//! Top studio header with brand, Dashboard nav, OfflineIndicator, Auth button, Theme switcher,
//! Settings trigger, and active document bar (`Header.tsx` port).

use crate::components::offline_banner::OfflineIndicator;
use crate::icons::{Icon, IconKind};
use crate::supabase::use_auth;
use crate::theme::{get_stored_theme, set_theme_preference, ThemePreference, THEME_EVENT};
use leptos::prelude::*;
use pdf_studio_core::types::AppMode;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

#[component]
pub fn Header(
    file_name: RwSignal<Option<String>>,
    app_mode: RwSignal<AppMode>,
    is_processing: RwSignal<bool>,
    has_extracted: Signal<bool>,
    on_change_mode: Callback<AppMode>,
    on_reset: Callback<()>,
    on_open_settings: Callback<()>,
    on_open_auth: Callback<()>,
    on_open_profile: Callback<()>,
) -> impl IntoView {
    let auth = use_auth();
    let theme = RwSignal::new(get_stored_theme());
    let is_fullscreen = RwSignal::new(
        web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.fullscreen_element().is_some()),
    );

    // Keep header icon synced when SettingsModal changes theme or fullscreen state changes
    if let Some(win) = web_sys::window() {
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            theme.set(get_stored_theme());
        });
        let _ = win.add_event_listener_with_callback(THEME_EVENT, cb.as_ref().unchecked_ref());
        cb.forget();

        if let Some(doc) = win.document() {
            let fs_cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
                let active = web_sys::window()
                    .and_then(|w| w.document())
                    .is_some_and(|d| d.fullscreen_element().is_some());
                let _ = is_fullscreen.try_set(active);
            });
            let _ = doc.add_event_listener_with_callback(
                "fullscreenchange",
                fs_cb.as_ref().unchecked_ref(),
            );
            let fs_cleanup = StoredValue::new_local((doc, fs_cb));
            on_cleanup(move || {
                fs_cleanup.with_value(|(doc_clean, cb)| {
                    let _ = doc_clean.remove_event_listener_with_callback(
                        "fullscreenchange",
                        cb.as_ref().unchecked_ref(),
                    );
                });
            });
        }
    }

    let toggle_fullscreen = move |_| {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if doc.fullscreen_element().is_some() {
                doc.exit_fullscreen();
                let _ = is_fullscreen.try_set(false);
            } else if let Some(root) = doc.document_element() {
                let _ = root.request_fullscreen();
                let _ = is_fullscreen.try_set(true);
            }
        }
    };

    let cycle_theme = move |_| {
        let next = theme.get().next_in_cycle();
        set_theme_preference(next);
        theme.set(next);
    };

    let theme_icon = move || match theme.get() {
        ThemePreference::Light => IconKind::Sun,
        ThemePreference::Dark => IconKind::Moon,
        ThemePreference::System => IconKind::Monitor,
    };

    view! {
        <header class="studio-header">
            <div class="header-inner">
                <div class="brand">
                    <span class="brand-icon">
                        <Icon kind=IconKind::FileText size=16 />
                    </span>
                    <div class="brand-copy">
                        <span>"PDF "<strong>"Studio"</strong></span>
                        <small>"Chapter mapper & question extractor"</small>
                    </div>
                </div>
                <nav class="segmented mode-nav" aria-label="Navigation">
                    <button
                        type="button"
                        disabled=move || is_processing.get()
                        aria-current=move || if app_mode.get() == AppMode::Dashboard { Some("page") } else { None }
                        aria-label="Dashboard"
                        title="Dashboard"
                        on:click=move |_| on_change_mode.run(AppMode::Dashboard)
                    >
                        <Icon kind=IconKind::LayoutDashboard size=15 />
                        <span class="header-nav-label">"Dashboard"</span>
                    </button>
                </nav>
                <div class="header-actions">
                    <OfflineIndicator />
                    {move || {
                        let mode = app_mode.get();
                        if mode != AppMode::LatexStudio && mode != AppMode::Whiteboard {
                            return None;
                        }
                        if let Some(user) = auth.user.get() {
                            let initial = user
                                .email
                                .as_deref()
                                .and_then(|e| e.chars().next())
                                .unwrap_or('U')
                                .to_ascii_uppercase()
                                .to_string();
                            let email_title = user
                                .email
                                .clone()
                                .unwrap_or_else(|| "Signed in · Cloud sync active".to_string());
                            return Some(view! {
                                <button
                                    type="button"
                                    class="btn quiet btn-sm"
                                    disabled=move || is_processing.get()
                                    on:click=move |_| on_open_profile.run(())
                                    title=format!("Account & cloud sync ({email_title})")
                                    aria-label="Account and cloud sync"
                                >
                                    <span
                                        class="inline-flex items-center justify-center w-5 h-5 rounded-full bg-primary text-primary-foreground text-[11px] font-semibold"
                                        aria-hidden="true"
                                    >{initial}</span>
                                    <Icon kind=IconKind::Cloud size=13 class="header-sync-cloud-icon" />
                                    <span class="hide-sm">"Synced"</span>
                                </button>
                            }.into_any());
                        }
                        Some(view! {
                            <button
                                type="button"
                                class="btn quiet btn-sm"
                                disabled=move || is_processing.get()
                                on:click=move |_| on_open_auth.run(())
                                aria-label="Sign in or sign up to sync projects"
                                title="Sign in / Sign up"
                            >
                                <Icon kind=IconKind::LogIn size=14 />
                                <span class="hide-sm">"Sign in"</span>
                            </button>
                        }.into_any())
                    }}
                    {move || (app_mode.get() == AppMode::Whiteboard).then(|| view! {
                        <button
                            type="button"
                            class="icon-button"
                            on:click=toggle_fullscreen
                            title=move || if is_fullscreen.get() { "Exit fullscreen" } else { "Enter fullscreen" }
                            aria-label=move || if is_fullscreen.get() { "Exit fullscreen" } else { "Enter fullscreen" }
                        >
                            {move || view! {
                                <Icon
                                    kind=if is_fullscreen.get() { IconKind::Minimize2 } else { IconKind::Maximize2 }
                                    size=16
                                />
                            }}
                        </button>
                    })}
                    <button
                        type="button"
                        class="icon-button"
                        on:click=cycle_theme
                        title=move || format!("{} — click to change", theme.get().label())
                        aria-label=move || format!("{}. Click to switch theme.", theme.get().label())
                    >
                        {move || view! { <Icon kind=theme_icon() size=16 /> }}
                    </button>
                    <button
                        type="button"
                        id="btn-settings"
                        class="icon-button"
                        disabled=move || is_processing.get()
                        on:click=move |_| on_open_settings.run(())
                        aria-label="Open settings"
                        title="Open settings"
                    >
                        <Icon kind=IconKind::Settings2 size=16 />
                    </button>
                </div>
            </div>

            {move || {
                let fname = file_name.get();
                if let Some(name) = fname {
                    if app_mode.get() != AppMode::Dashboard {
                        let chip_text = if is_processing.get() {
                            "Processing"
                        } else if has_extracted.get() {
                            "Ready to review"
                        } else {
                            "Review document"
                        };
                        let title_name = name.clone();
                        return Some(view! {
                            <div class="document-bar">
                                <div class="document-name">
                                    <Icon kind=IconKind::FileText size=15 />
                                    <span title=title_name>{name}</span>
                                    <span class="chip">{chip_text}</span>
                                </div>
                                <div class="document-actions">
                                    <button
                                        type="button"
                                        class="btn quiet btn-sm"
                                        disabled=move || is_processing.get()
                                        on:click=move |_| on_reset.run(())
                                    >
                                        <Icon kind=IconKind::RotateCcw size=14 />
                                        "New document"
                                    </button>
                                </div>
                            </div>
                        });
                    }
                }
                None
            }}
        </header>
    }
}
