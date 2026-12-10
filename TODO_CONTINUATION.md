# TODO Continuation — PDF Studio Performance & Background Resilience

## Goal
Optimize PDF Studio (`rust-branch`, Pure Rust Leptos 0.7 WASM + Axum 0.8) for low-end/mobile devices, minimal memory/CPU usage, rapid exports, and background-resilient import/export. Preserve all existing functionality, UI/theme tokens, local vs. cloud storage isolation, `.cargo/config.toml`, `vercel.json`, and `cargo xtask` builds.

## Tasks
- [x] Task 1: Smooth Cam Scanner Thumbnails & Drag Reordering (`crates/pdf-studio-web/src/tools/cam_scanner.rs`, `crates/pdf-studio-cv/`)
  - Lightweight downscaled thumbnail previews (`ObjectURL`s revoked on delete/unmount) instead of full-res/base64 in thumbnail grid.
  - Store heavy full-res page bytes outside reactive UI state behind lightweight IDs/handles so drag/touch reordering only mutates an ID vector without cloning buffers or re-rendering unaffected DOM nodes.
  - Smooth touch/pointer drag interactions without main-thread blocking or full-grid layout thrashing.
- [ ] Task 2: Fast, Low-Memory PDF / DOCX / ZIP Exports (`crates/pdf-studio-export/src/{pdf_writer,docx_writer,zip_writer}.rs`, export triggers in `crates/pdf-studio-web/`)
  - Pre-allocate buffers, eliminate redundant `Vec<u8>` clones, avoid unnecessary image re-decoding/re-compression when source JPEG/image bytes can be embedded or bounded.
  - Incremental/chunked multi-page export with async yields for responsive UI and low WASM memory.
- [ ] Task 3: Minimal Device Resource Usage Across All Local Tools (`crates/pdf-studio-web/src/{app,storage,pdf_interop}.rs`, `browser/`, `tools/{book_mapper,question_extractor,assignment_maker,upload_dropzone}.rs`)
  - Lazy-load and cache page renders/blobs (IndexedDB/OPFS or bounded LRU cache) instead of retaining all full-res pages/canvases in `RwSignal`s.
  - Explicitly release temporary `Canvas`/`ImageData`/WASM buffers after CV, orientation, PDF rendering, or handwriting synthesis passes; batch/yield heavy loops.
- [ ] Task 4: Background & Resumable Import/Export (`crates/pdf-studio-web/src/tools/upload_dropzone.rs`, `crates/pdf-studio-core/src/archive_import.rs`, `crates/pdf-studio-web/src/storage.rs`, `crates/pdf-studio-xtask/src/web_shell.rs`)
  - Offload heavy import parsing and export assembly to Web Worker / chunked background pipeline with progress synced to UI.
  - Checkpoint active import/export jobs & partial artifacts in IndexedDB/OPFS (preserving local vs. Supabase isolation), hook `visibilitychange`/`pagehide` and Service Worker (`dist/sw.js`) sync/wake hooks, and auto-resume unfinished jobs on foreground/reopen.

## Changes & Status
- Task 1 completed in `crates/pdf-studio-web/src/tools/cam_scanner.rs`:
  - Moved full-resolution JPEG bytes out of reactive `ScanPageItem` into thread-local `PAGE_JPEG_STORE` (`store_page_jpeg` / `get_page_jpeg` / `remove_page_jpeg`).
  - Replaced base64 thumbnail/filter/arrange-preview data URLs with lightweight `ObjectURL`s (`create_jpeg_object_url` / `revoke_object_url_if_blob`), revoking on replace, page delete, and unmount cleanup.
  - Replaced synchronous Arranging preview rendering in the view closure with an async `arrange_preview_url` `Effect`.
  - Switched both Arranging grid and Editor filmstrip to keyed `<For each=page_order key=|id| id.clone()>` with per-tile `Memo`s so reordering/selection never recreates unaffected DOM nodes or `<img>`s.
  - Moved `pointer_sort_session` to non-reactive `StoredValue::new_local` and throttled drag ghost `translate3d` transform + `element_from_point` hit-testing to `requestAnimationFrame`.
- Next up: Task 2 (`crates/pdf-studio-export/src/{pdf_writer,docx_writer,zip_writer}.rs` + export triggers in `crates/pdf-studio-web/`).
