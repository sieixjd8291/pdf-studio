pub mod app;
pub mod components;
pub mod icons;
pub mod pdf_interop;
pub(crate) use pdf_interop::browser;
pub mod storage;
pub mod supabase;
pub mod theme;
pub mod tools;
pub mod workspace_actions;

#[cfg(target_arch = "wasm32")]
static WASM_APP_MOUNTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Idempotent WASM entrypoint mounting `<App />` once whether loaded as a `cdylib` or `bin`.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn mount_wasm_app() {
    #[cfg(target_arch = "wasm32")]
    {
        if !WASM_APP_MOUNTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            if let Some(shell) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("boot-shell"))
            {
                shell.remove();
            }
            leptos::mount::mount_to_body(app::App);
        }
    }
}
