## Goal
Fix 5 PDF Studio Whiteboard issues on `rust-branch` (sidebar import/export menu clipping, 1000ms hold-to-shape, OneNote scribble-to-erase, canvas lag + single-finger stylus-mode panning, two-finger tap undo misclicks) with zero Rust warnings.

## Tasks
- [x] Task 1: Fix Notebook Sidebar Import/Export menu clipping (`sidebar.rs`, `ui.rs`)
- [x] Task 2: Set "Hold to create shapes & lines" timer to exact `1000ms` (`mod.rs`)
- [ ] Task 5: Fix two-finger tap Undo touch misclicks (`mod.rs`) — lines 3170..3245, 4155..4195, 5175..5235
- [ ] Task 3: Rework OneNote-style scribble-to-erase detection (`geometry.rs`, `mod.rs`)
- [ ] Task 4: Eliminate canvas-wide lag + fix single-finger panning in stylus/tablet mode (`mod.rs`, `renderer.rs`, `geometry.rs`)
- [ ] Verification: Fast `cargo check -p pdf-studio-web --target wasm32-unknown-unknown` with `-D warnings`

## Changes & Status
- Task 1 done (`crates/pdf-studio-xtask/src/resources/ui.rs`): sidebar IO menu clamped inside sidebar bounds (`left: 8px; right: 8px; z-index: 90; overflow: visible`).
- Task 2 done (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs:4457`): set `hold_shape_timer` timeout to exact `1000` ms.
- Next: Task 5 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (lines `3170..3245`, `4155..4195`, `5175..5235`).
