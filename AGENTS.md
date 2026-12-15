# PDF Studio — Pure Rust WebApp
Tech stack: Leptos WASM (`crates/pdf-studio-web`) + Axum/Vercel (`crates/pdf-studio-server`, `crates/pdf-studio-vercel`, `api/rs_router.rs`).
Preview: `sh scripts/preview.sh` (auto-installs pinned Rust from `rust-toolchain.toml`, builds `dist/` + `pdf-studio-server`, serves on port 3000; pass `--rebuild` after edits or `--build-only` for build-only).
Deploy/CI: `cargo check --workspace` / `.github/workflows/ci.yml` / Vercel Rust (`--locked`, keep `Cargo.lock` synced if deps change).

## Key Files
- `crates/pdf-studio-core/src/whiteboard_codec.rs` — WBPG v2 page codec, manifest and storage-only asset references.
- `crates/pdf-studio-core/src/whiteboard.rs` — Whiteboard/notebook data models & stroke types.
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` — Whiteboard UI, pointer events, PDF import, sync state.
- `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` — Canvas rendering & freehand stroke smoothing/drawing.
- `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs` — Hit-testing, bounds, stroke geometry helpers.
- `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs` — Notebook/page sidebar & page management.
- `crates/pdf-studio-web/src/browser/pdf.rs` — Browser PDF.js interop & page rendering.
- `crates/pdf-studio-web/src/pdf_interop.rs` — PDF loading/page extraction helpers.
- `crates/pdf-studio-web/src/storage.rs` — legacy persistence and asset cache; `storage/whiteboard_v2.rs` — scoped IndexedDB chunks and queue.
- `crates/pdf-studio-web/src/supabase.rs` — Cloud sync & Supabase storage/DB calls.

- `crates/pdf-studio-core/src/whiteboard_codec.rs` — WBPG v2 frames and SHA-256 references.
- `crates/pdf-studio-web/src/{storage,supabase}/chunks.rs` — IndexedDB queue and manifest-last sync; retain v1 for rollback.

## Critical Rules
- Zero unused imports/vars (`-D warnings` safe), balanced delimiters, valid WASM/SSR boundaries.
- Pre-clone `Arc` callbacks (e.g. `persist_notebook`) in the `persist_for_*` block before `view!` in `mod.rs` so sibling `move ||` closures never hit `E0382`.
- Never break `Cargo.lock` or Vercel Rust serverless routing.
