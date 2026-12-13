## Stack & strict build/deploy rules
- Rust 2021 workspace: stable Rust, Leptos 0.7 CSR on `wasm32-unknown-unknown`, Trunk, Axum 0.8/Tokio, and Supabase Auth/workspace sync.
- Leptos shared signals and callbacks must satisfy their `Send`/`Sync` bounds. Keep `web_sys`/JS handles in local storage primitives and browser futures on `wasm_bindgen_futures::spawn_local`; do not add unsafe `Send`/`Sync` impls to bypass bounds.
- Use `cargo dev` locally and `cargo check-all` for strict WASM checks and native workspace tests (`-D warnings`). Commit `Cargo.lock`; keep release WASM builds locked and release LTO disabled.
- Vercel: no npm install or framework preset. `sh vercel-build.sh` runs `cargo run --locked -p pdf-studio-xtask -- build-web`, which runs `trunk build --release --locked`; publish `dist/` and use the official Rust runtime for the API.
- Change generated HTML/CSS/service-worker inputs in xtask, not `dist/`; run `cargo xtask build-css` when Tailwind inputs or utilities change.

## Main modules & screens
- `crates/pdf-studio-web/src/main.rs` → Browser WASM startup and Leptos mount.
- `crates/pdf-studio-web/src/app.rs` → App shell, screen switching, uploads, and workspace orchestration.
- `crates/pdf-studio-web/src/components/dashboard.rs` → Workspace folders and projects dashboard.
- `crates/pdf-studio-web/src/tools/book_mapper.rs` → Chapter mapping, PDF splitting, and ZIP export.
- `crates/pdf-studio-web/src/tools/question_extractor.rs` → Question crops, review, and export.
- `crates/pdf-studio-web/src/tools/latex_studio.rs` → LaTeX editing, compile preview, and repair.
- `crates/pdf-studio-web/src/tools/cam_scanner.rs` → Camera/import, document cleanup, and scan export.
- `crates/pdf-studio-web/src/tools/assignment_maker.rs` → Handwritten assignment layout, preview, and export.
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` → Canvas editor, tools, history, and export.
- `crates/pdf-studio-web/src/supabase.rs` → Browser auth and cloud workspace sync.
- `crates/pdf-studio-web/src/storage.rs` → Browser-side persistence for offline work.
- `crates/pdf-studio-web/src/browser/pdf.rs` → Browser PDF loading and rendering via PDF.js.
- `crates/pdf-studio-core/src/lib.rs` → Shared types, workspace data, and document-processing modules.
- `crates/pdf-studio-cv/src/lib.rs` → Scanner geometry, filters, and cleanup algorithms.
- `crates/pdf-studio-orient/src/lib.rs` → Document orientation detection.
- `crates/pdf-studio-export/src/lib.rs` → PDF, DOCX, and ZIP writers.
- `rust/handwriting-engine/src/lib.rs` → Handwriting layout, ink rendering, and procedural paper.
- `crates/pdf-studio-api/src/lib.rs` → Shared Axum route registry and HTTP response contracts.
- `crates/pdf-studio-server/src/main.rs` → Standalone Axum API and static SPA server.
- `crates/pdf-studio-xtask/src/main.rs` → Build, validation, asset generation, and local serving.

## Critical files & routes
- Preserve `Cargo.toml`/`Cargo.lock`, the empty `[build]` table in `.cargo/config.toml` required by `@vercel/rust`, and the root `rs_router` binary target at `api/rs_router.rs`.
- Keep `vercel.json`, `vercel-build.sh`, `crates/pdf-studio-web/Trunk.toml`, and `crates/pdf-studio-vercel/src/lib.rs` aligned: `/api/*` goes to the Rust function before SPA fallback to `/index.html`.
- Preserve GET `/api/health`; POST `/api/analyze-page`, `/api/detect-chapter-title`, `/api/transcribe-handwriting`, `/api/latex-compile`, `/api/latex-repair`; unknown `/api/*` must return JSON 404, not HTML.
- Keep `/sw.js` uncached and its fetch handler off `/api/*`; preserve `/fonts/*`, `/papers/*`, `/models/*`, and the camera permission policy.
