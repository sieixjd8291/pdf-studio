## Goal
1. **Task A (Smaller Lossless Exports — 100% Original Quality)**: Shrink Whiteboard `.zip` / `.json` exports without losing quality (compact JSON, binary asset deduplication in `assets/`, lossless DEFLATE compression).
2. **Task B (Whiteboard / Webapp Lag & Stutter Fix After Heavy Writing)**: Eliminate app-wide stutter/lag as stroke count grows on pure-Rust WASM canvas (PLAN FIRST — awaiting user confirmation before editing).

## Task Checklist
- [x] Task A1: Eliminate ZIP pretty-print bloat + triple base64 duplication by deduplicating raw binary assets into `assets/<asset_id>.<ext>` in `export_workspace_to_zip_bytes` and rehydrating them on `import_workspace_from_zip_bytes` (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`).
- [ ] Task A2: Add pure-Rust lossless `DEFLATE` (method 8) to `pdf-studio-export::zip_writer` (and inflate support in `read_stored_zip_entries`) + optional `.json.gz` single-file download once `cargo` / `Cargo.lock` sync is run (or pure-Rust RFC 1951 encoder/decoder).
- [ ] Task B1 (PLAN PENDING APPROVAL): Fix Leptos reactive full-workspace cloning & re-rendering on every stroke commit (`notebook.try_update` / `notebook.get()` triggering sidebar/topbar/toolbar DOM re-renders on every pen-up).
- [ ] Task B2 (PLAN PENDING APPROVAL): Offscreen static-layer / dirty-rect canvas caching so already-committed strokes are blitted as a single cached bitmap instead of re-tessellating & re-stroking all N thousand freehand paths on every frame / pan / pen-up.
- [ ] Task B3 (PLAN PENDING APPROVAL): Debounced & incremental persistence/sync (`persist_notebook` + `localStorage`/IndexedDB + cloud sync) so writing never serializes the entire workspace synchronously on the UI thread after strokes.
- [ ] Task B4 (PLAN PENDING APPROVAL): Spatial culling + LOD (level-of-detail) stroke decimation during pan/zoom + bounded undo/history snapshots without cloning whole page vectors on every stroke.

## Changes & Status
- Branch: `v0/zip-deflate-and-perf-plan`
- Completed in this low-credit turn: Task A1 (compact JSON + deduplicated raw binary `assets/` in ZIP export & import).
- Next files: `crates/pdf-studio-export/src/zip_writer.rs` (Task A2), `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` & `renderer.rs` (Task B1–B4 after user approves plan).
