# Whiteboard Tasks Continuation

## Goal
Complete all 9 Whiteboard tasks in PDF Studio (`rust-branch`, Pure Rust Leptos 0.7 CSR + Canvas 2D + `.wb-*` CSS in `crates/pdf-studio-xtask/src/resources/ui.rs`), preserving `dist/`, storage keys, IDs, tombstones, `Cargo.lock`, and zero-warning Rust compilation.

## Tasks
- [x] Task 1: Eliminate Post-Stroke Jitter, Jagged Lines & Improve Stroke Speed (`WB/mod.rs`, `WB/renderer.rs`)
- [x] Task 2: Fix Eraser Line Lag (`WB/mod.rs`, `WB/renderer.rs`, `WB/geometry.rs`)
- [ ] Task 3: Segregated Folder/Notebook ZIP Export in Explorer (`WB/sidebar.rs`, `WB/export.rs`)
- [x] Task 4: Auto-Enable Stylus Pressure With Manual Override to Uniform (`WB/mod.rs`)
- [ ] Task 5: Eliminate Remaining Drawing, Panning & Import Lags/Bugs (`WB/mod.rs`, `WB/renderer.rs`, `browser/pdf.rs`)
- [ ] Task 6: Live Real-Time Zoom Percentage Preview (`WB/mod.rs`)
- [ ] Task 7: Menu Toggle for 2.5-Second Hold-to-Shape / Line / Arrow (`WB/mod.rs`, `WB/geometry.rs`)
- [ ] Task 8: Icon-Only Top-Right Menu Button & Smooth Scrollable Menu (`WB/mod.rs`, `icons.rs`, `xtask/resources/ui.rs`)
- [x] Task 9: Fix Two-Finger Tap Undo Gesture (`WB/mod.rs`, `WB/history.rs`)

## Changes & Status
- Completed Tasks 1, 2, 4, and 9 in `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` and `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`:
  - Task 1: Stamp finalized freehand strokes onto main canvas + `scene_cache` before clearing overlay for zero-flicker O(1) commit.
  - Task 2: Added `render_eraser_overlay` + quadratic stroke-ID-aware `draw_eraser_trail` on overlay canvas, self-stopping overlay fade rAF, and fast viewport/sweep AABB + protected-media skipping without rebuilding `scene_cache`.
  - Task 4: Added `pressure_manual_uniform` override so stylus auto-enables Pressure unless user explicitly toggles Uniform.
  - Task 9: Fixed `TouchTracker` pointer-ID tracking, allowed 2-finger tap undo when cancelling accidental <180ms finger-1 dot without polluting `HistoryStack`.
- Next files to edit: `WB/export.rs`, `WB/sidebar.rs` (Task 3), `WB/mod.rs`, `WB/renderer.rs`, `browser/pdf.rs` (Tasks 5, 6, 7, 8), `xtask/resources/ui.rs` (Task 8).
