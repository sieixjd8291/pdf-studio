//! Reactive online/offline status indicator and mode-aware `OfflineBanner` (`OfflineBanner.tsx` port).

use crate::components::toast::use_toast;
use crate::icons::{Icon, IconKind};
use crate::storage::is_online;
use leptos::prelude::*;
use pdf_studio_core::types::AppMode;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy)]
pub struct OnlineStatus(pub RwSignal<bool>);

pub fn provide_online_status() -> OnlineStatus {
    let online = RwSignal::new(is_online());
    if let Some(win) = web_sys::window() {
        let on_cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            online.set(true);
        });
        let off_cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            online.set(false);
        });
        let _ = win.add_event_listener_with_callback("online", on_cb.as_ref().unchecked_ref());
        let _ = win.add_event_listener_with_callback("offline", off_cb.as_ref().unchecked_ref());
        on_cb.forget();
        off_cb.forget();
    }
    let ctx = OnlineStatus(online);
    provide_context(ctx);
    ctx
}

pub fn use_online_status() -> RwSignal<bool> {
    expect_context::<OnlineStatus>().0
}

fn mode_offline_hint(mode: AppMode) -> &'static str {
    match mode {
        AppMode::LatexStudio => {
            "Editing and saving keep working on this device. Compiling to PDF, AI repair, and cloud sync resume automatically when you reconnect."
        }
        AppMode::BookMapper => {
            "Chapter mapping uses on-device detection (PDF outline, headings, and table of contents). Gemini AI title detection resumes when you reconnect."
        }
        AppMode::CamScanner => {
            "Scanning, cropping, filters, and PDF export all run on this device."
        }
        AppMode::AssignmentMaker => {
            "Writing, styling, and exporting assignments all run on this device."
        }
        AppMode::Dashboard => {
            "Question Extractor, Cam Scanner, and Assignment Maker work fully offline. LaTeX Studio and Chapter Mapper work with limited features."
        }
        AppMode::QuestionExtractor => {
            "Question extraction runs entirely on this device, so you can keep working."
        }
        AppMode::Whiteboard => {
            "Drawing, multi-page notebooks, and PNG/SVG/PDF export all run on this device. Cloud sync resumes when you reconnect."
        }
    }
}

#[component]
pub fn OfflineBanner(app_mode: RwSignal<AppMode>) -> impl IntoView {
    let online = use_online_status();
    let toast = use_toast();
    let dismissed = RwSignal::new(false);
    let was_offline = RwSignal::new(!online.get_untracked());

    Effect::new(move |_| {
        let now_online = online.get();
        if !now_online {
            was_offline.set(true);
            dismissed.set(false);
        } else if was_offline.get_untracked() {
            was_offline.set(false);
            toast.success("Back online. Cloud sync and AI features are available again.");
        }
    });

    view! {
        {move || {
            if online.get() || dismissed.get() {
                None
            } else {
                let hint = mode_offline_hint(app_mode.get());
                Some(view! {
                    <div class="notice app-notice offline-notice" role="status" aria-live="polite">
                        <Icon kind=IconKind::WifiOff size=17 />
                        <span>
                            <strong>"You're offline."</strong>" "{hint}
                        </span>
                        <button
                            type="button"
                            aria-label="Dismiss offline message"
                            on:click=move |_| dismissed.set(true)
                        >
                            "×"
                        </button>
                    </div>
                })
            }
        }}
    }
}

#[component]
pub fn OfflineIndicator() -> impl IntoView {
    let online = use_online_status();
    view! {
        {move || {
            if online.get() {
                None
            } else {
                Some(view! {
                    <span
                        class="offline-pill"
                        role="status"
                        title="No internet connection. On-device features keep working."
                    >
                        <Icon kind=IconKind::WifiOff size=13 />
                        <span>"Offline"</span>
                    </span>
                })
            }
        }}
    }
}
