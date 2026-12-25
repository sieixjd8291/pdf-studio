//! Signed-in User Profile dialog with Cloud Sync status, Sign Out, and Delete Account (`UserProfile.tsx` port).

use crate::cloud_storage::{
    disconnect_provider, is_provider_configured, is_provider_connected, start_pkce_connect,
    try_complete_oauth_redirect, CloudProvider,
};
use crate::components::modal::ConfirmDialog;
use crate::icons::{Icon, IconKind};
use crate::supabase::{
    format_sync_ago, use_auth, use_notebook_sync_status, NotebookSyncState,
};
use leptos::prelude::*;
use pdf_studio_core::email_validation::validate_official_email;
use wasm_bindgen::{closure::Closure, JsCast};

#[component]
pub fn UserProfile(is_open: RwSignal<bool>, on_close: Callback<()>) -> impl IntoView {
    let auth = use_auth();
    let sync_status = use_notebook_sync_status();
    let now_tick = RwSignal::new(0u64);
    let show_delete_confirm = RwSignal::new(false);
    let is_deleting = RwSignal::new(false);
    let gdrive_connected = RwSignal::new(is_provider_connected(CloudProvider::GoogleDrive));
    let onedrive_connected = RwSignal::new(is_provider_connected(CloudProvider::OneDrive));
    let cloud_msg = RwSignal::new(Option::<String>::None);

    // Complete any pending OAuth2 PKCE redirect callback once.
    Effect::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(res) = try_complete_oauth_redirect().await {
                match res {
                    Ok(prov) => {
                        match prov {
                            CloudProvider::GoogleDrive => gdrive_connected.set(true),
                            CloudProvider::OneDrive => onedrive_connected.set(true),
                        }
                        cloud_msg.set(Some(format!("Connected {} successfully.", prov.display_name())));
                    }
                    Err(err) => cloud_msg.set(Some(err)),
                }
            }
        });
    });

    // Refresh the relative "Synced X ago" timestamp every 5s while the modal is open.
    Effect::new(move |_| {
        if !is_open.get() {
            return;
        }
        let Some(win) = web_sys::window() else {
            return;
        };
        let tick = Closure::<dyn FnMut()>::new(move || {
            let ms = js_sys::Date::now().max(0.0) as u64;
            let _ = now_tick.try_set(ms);
        });
        if let Ok(id) = win.set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            5_000,
        ) {
            tick.forget();
            on_cleanup(move || {
                if let Some(w) = web_sys::window() {
                    w.clear_interval_with_handle(id);
                }
            });
        }
    });

    let on_sign_out = move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            auth.sign_out().await;
            on_close.run(());
        });
    };

    let on_delete_account = Callback::new(move |_| {
        is_deleting.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            auth.delete_account().await;
            is_deleting.set(false);
            show_delete_confirm.set(false);
            on_close.run(());
        });
    });

    view! {
        {move || {
            if !is_open.get() {
                return None;
            }
            let user = auth.user.get()?;
            let email = user.email.unwrap_or_else(|| "user@official.domain".to_string());
            let initial = email.chars().next().unwrap_or('U').to_ascii_uppercase().to_string();
            let validation = validate_official_email(&email);
            let provider_label = match user.provider_id.as_deref() {
                Some("google.com") => "Google Account".to_string(),
                Some("microsoft.com") => "Microsoft / Outlook".to_string(),
                Some("github.com") => "GitHub".to_string(),
                _ if email.contains("proton") => "Proton Mail (Encrypted)".to_string(),
                _ => validation
                    .provider_name
                    .clone()
                    .unwrap_or_else(|| "Official Domain".to_string()),
            };
            let email_for_confirm = email.clone();
            let email_for_title = email.clone();

            Some(view! {
                <div
                    class="modal-backdrop"
                    style="background: rgba(0, 0, 0, 0.35); backdrop-filter: blur(2px); z-index: 100;"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="user-profile-title"
                    on:click=move |ev| {
                        if ev.target() == ev.current_target() && !show_delete_confirm.get() {
                            on_close.run(());
                        }
                    }
                >
                    <div
                        class="modal-panel sm user-profile-panel"
                        style="max-width: 380px; width: 92%;"
                        on:click=move |ev| ev.stop_propagation()
                    >
                        <div
                            class="modal-header"
                            style="padding: 16px 18px; border-bottom: 1px solid var(--line); display: flex; align-items: center; justify-content: space-between;"
                        >
                            <div style="display: flex; align-items: center; gap: 8px;">
                                <Icon kind=IconKind::User size=17 />
                                <h3 id="user-profile-title" style="margin: 0; font-size: 15px; font-weight: 600;">
                                    "User Profile"
                                </h3>
                            </div>
                            <button
                                type="button"
                                class="icon-button"
                                aria-label="Close user profile"
                                on:click=move |_| on_close.run(())
                            >
                                <Icon kind=IconKind::X size=15 />
                            </button>
                        </div>

                        <div class="modal-body" style="padding: 20px;">
                            <div style="display:flex;align-items:center;gap:14px;padding:12px 14px;border-radius:var(--r-md);background:var(--surface-sunken);border:1px solid var(--line);margin-bottom:16px;">
                                <div style="width:44px;height:44px;border-radius:50%;background:linear-gradient(135deg, var(--accent) 0%, #6366f1 100%);color:#fff;display:grid;place-items:center;font-size:18px;font-weight:700;flex-shrink:0;">
                                    {initial}
                                </div>
                                <div style="min-width:0;flex:1;">
                                    <div
                                        style="font-size:13.5px;font-weight:600;color:var(--primary);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;"
                                        title=email_for_title
                                    >
                                        {email}
                                    </div>
                                    <div style="font-size:11.5px;color:var(--secondary);display:flex;align-items:center;gap:4px;margin-top:2px;">
                                        <Icon kind=IconKind::ShieldCheck size=13 />
                                        <span>{provider_label}</span>
                                    </div>
                                </div>
                            </div>

                            <div style="display:flex;flex-direction:column;gap:8px;font-size:12px;color:var(--secondary);margin-bottom:20px;">
                                <div class="wb-profile-sync-row">
                                    <div class="wb-profile-sync-left">
                                        <span class=move || {
                                            let st = sync_status.get().state;
                                            match st {
                                                NotebookSyncState::Syncing => "wb-profile-sync-dot is-syncing",
                                                NotebookSyncState::Synced => "wb-profile-sync-dot is-synced",
                                                NotebookSyncState::Error => "wb-profile-sync-dot is-error",
                                                NotebookSyncState::Offline => "wb-profile-sync-dot is-offline",
                                                NotebookSyncState::Idle => "wb-profile-sync-dot is-idle",
                                            }
                                        } />
                                        <div class="wb-profile-sync-text">
                                            <span class="wb-profile-sync-title">"Notebook Cloud Sync"</span>
                                            <span class="wb-profile-sync-sub">
                                                {move || {
                                                    let snap = sync_status.get();
                                                    let now_ms = now_tick.get().max(js_sys::Date::now().max(0.0) as u64);
                                                    match snap.state {
                                                        NotebookSyncState::Syncing => "Syncing changes in real time…".to_string(),
                                                        NotebookSyncState::Synced => {
                                                            if snap.last_synced_ms > 0 {
                                                                format!("Synced {}", format_sync_ago(snap.last_synced_ms, now_ms))
                                                            } else {
                                                                "All notebook changes synced".to_string()
                                                            }
                                                        }
                                                        NotebookSyncState::Error => snap
                                                            .detail
                                                            .unwrap_or_else(|| "Sync error — will retry automatically".to_string()),
                                                        NotebookSyncState::Offline => "Offline — saved locally on device".to_string(),
                                                        NotebookSyncState::Idle => "Connected — real-time sync ready".to_string(),
                                                    }
                                                }}
                                            </span>
                                        </div>
                                    </div>
                                    <span class=move || {
                                        let st = sync_status.get().state;
                                        match st {
                                            NotebookSyncState::Syncing => "wb-profile-sync-badge is-syncing",
                                            NotebookSyncState::Synced => "wb-profile-sync-badge is-synced",
                                            NotebookSyncState::Error => "wb-profile-sync-badge is-error",
                                            NotebookSyncState::Offline => "wb-profile-sync-badge is-offline",
                                            NotebookSyncState::Idle => "wb-profile-sync-badge is-idle",
                                        }
                                    }>
                                        {move || {
                                            match sync_status.get().state {
                                                NotebookSyncState::Syncing => "Syncing…",
                                                NotebookSyncState::Synced => "Synced",
                                                NotebookSyncState::Error => "Error",
                                                NotebookSyncState::Offline => "Offline",
                                                NotebookSyncState::Idle => "Active",
                                            }
                                        }}
                                    </span>
                                </div>
                                <div style="display:flex;align-items:center;justify-content:space-between;padding:7px 10px;border-radius:var(--r-sm);background:var(--surface);border:1px solid var(--line);">
                                    <span style="display:flex;align-items:center;gap:6px;">
                                        <Icon kind=IconKind::Mail size=13 />
                                        "Domain Status"
                                    </span>
                                    <span style="font-weight:500;color:var(--primary);">
                                        {if validation.valid { "Approved Official" } else { "Registered" }}
                                    </span>
                                </div>
                                <div style="display:flex;flex-direction:column;gap:6px;padding:9px 10px;border-radius:var(--r-sm);background:var(--surface);border:1px solid var(--line);">
                                    <span style="font-weight:600;color:var(--primary);display:flex;align-items:center;gap:6px;">
                                        <Icon kind=IconKind::Cloud size=13 />
                                        "Cloud Backup Storage"
                                    </span>
                                    <div style="display:flex;gap:6px;flex-wrap:wrap;">
                                        <button
                                            type="button"
                                            class="btn secondary"
                                            style="flex:1;justify-content:center;font-size:11.5px;padding:5px 8px;"
                                            disabled=move || !gdrive_connected.get() && !is_provider_configured(CloudProvider::GoogleDrive)
                                            on:click=move |_| {
                                                if gdrive_connected.get_untracked() {
                                                    disconnect_provider(CloudProvider::GoogleDrive);
                                                    gdrive_connected.set(false);
                                                    cloud_msg.set(Some("Disconnected Google Drive.".to_string()));
                                                } else if !is_provider_configured(CloudProvider::GoogleDrive) {
                                                    cloud_msg.set(Some("Google Drive is not configured.".to_string()));
                                                } else {
                                                    cloud_msg.set(Some("Redirecting to Google Drive sign-in…".to_string()));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match start_pkce_connect(CloudProvider::GoogleDrive).await {
                                                            Ok(msg) | Err(msg) => cloud_msg.set(Some(msg)),
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            {move || {
                                                if gdrive_connected.get() {
                                                    "Disconnect Drive"
                                                } else if is_provider_configured(CloudProvider::GoogleDrive) {
                                                    "Connect Google Drive"
                                                } else {
                                                    "Drive (Not configured)"
                                                }
                                            }}
                                        </button>
                                        <button
                                            type="button"
                                            class="btn secondary"
                                            style="flex:1;justify-content:center;font-size:11.5px;padding:5px 8px;"
                                            disabled=move || !onedrive_connected.get() && !is_provider_configured(CloudProvider::OneDrive)
                                            on:click=move |_| {
                                                if onedrive_connected.get_untracked() {
                                                    disconnect_provider(CloudProvider::OneDrive);
                                                    onedrive_connected.set(false);
                                                    cloud_msg.set(Some("Disconnected OneDrive.".to_string()));
                                                } else if !is_provider_configured(CloudProvider::OneDrive) {
                                                    cloud_msg.set(Some("OneDrive is not configured.".to_string()));
                                                } else {
                                                    cloud_msg.set(Some("Redirecting to OneDrive sign-in…".to_string()));
                                                    wasm_bindgen_futures::spawn_local(async move {
                                                        match start_pkce_connect(CloudProvider::OneDrive).await {
                                                            Ok(msg) | Err(msg) => cloud_msg.set(Some(msg)),
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            {move || {
                                                if onedrive_connected.get() {
                                                    "Disconnect OneDrive"
                                                } else if is_provider_configured(CloudProvider::OneDrive) {
                                                    "Connect OneDrive"
                                                } else {
                                                    "OneDrive (Not configured)"
                                                }
                                            }}
                                        </button>
                                    </div>
                                    {move || cloud_msg.get().map(|msg| view! {
                                        <div style="font-size:11px;color:var(--secondary);">{msg}</div>
                                    })}
                                </div>
                            </div>

                            <div style="display:flex;flex-direction:column;gap:8px;">
                                <button
                                    type="button"
                                    id="btn-profile-signout"
                                    class="btn secondary"
                                    style="width:100%;justify-content:center;"
                                    on:click=on_sign_out
                                >
                                    <Icon kind=IconKind::LogOut size=15 />
                                    <span>"Sign Out"</span>
                                </button>
                                <button
                                    type="button"
                                    id="btn-profile-delete-account"
                                    class="btn quiet"
                                    style="width:100%;justify-content:center;color:var(--danger, #ef4444);margin-top:4px;border:1px solid rgba(239,68,68,0.2);background:rgba(239,68,68,0.04);"
                                    disabled=move || is_deleting.get()
                                    on:click=move |_| show_delete_confirm.set(true)
                                >
                                    <Icon kind=IconKind::Trash2 size=14 />
                                    <span>{move || if is_deleting.get() { "Deleting Account…" } else { "Delete Account & Cloud Data" }}</span>
                                </button>
                            </div>
                        </div>

                        {move || show_delete_confirm.get().then(|| view! {
                            <ConfirmDialog
                                title="Permanently Delete Account?"
                                message=format!("Are you sure you want to delete your account ({email_for_confirm})? All stored projects, LaTeX documents, and cloud synchronization files will be permanently deleted immediately. This action cannot be undone.")
                                confirm_label="Yes, Delete Everything"
                                danger=true
                                on_confirm=on_delete_account
                                on_close=Callback::new(move |_| {
                                    if !is_deleting.get() {
                                        show_delete_confirm.set(false);
                                    }
                                })
                            />
                        })}
                    </div>
                </div>
            })
        }}
    }
}
