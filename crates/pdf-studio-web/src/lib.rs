pub mod app;
pub mod cloud_storage;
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

#[cfg(target_arch = "wasm32")]
fn cleanup_stale_cache_storage() {
    wasm_bindgen_futures::spawn_local(async {
        use wasm_bindgen::JsCast;
        let Some(win) = web_sys::window() else { return };
        let Ok(caches) = js_sys::Reflect::get(&win, &"caches".into()) else { return };
        if caches.is_undefined() || caches.is_null() {
            return;
        }
        let Ok(keys_fn) = js_sys::Reflect::get(&caches, &"keys".into())
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let Ok(del_fn) = js_sys::Reflect::get(&caches, &"delete".into())
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let Ok(keys_promise) = keys_fn
            .call0(&caches)
            .and_then(|v| v.dyn_into::<js_sys::Promise>())
        else {
            return;
        };
        let Ok(keys_val) = wasm_bindgen_futures::JsFuture::from(keys_promise).await else {
            return;
        };
        let keys = js_sys::Array::from(&keys_val);
        for i in 0..keys.length() {
            let key = keys.get(i);
            if let Ok(p) = del_fn
                .call1(&caches, &key)
                .and_then(|v| v.dyn_into::<js_sys::Promise>())
            {
                let _ = wasm_bindgen_futures::JsFuture::from(p).await;
            }
        }
    });
}

/// Idempotent WASM entrypoint mounting `<App />` once whether loaded as a `cdylib` or `bin`.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn mount_wasm_app() {
    #[cfg(target_arch = "wasm32")]
    {
        if !WASM_APP_MOUNTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            cleanup_stale_cache_storage();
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
