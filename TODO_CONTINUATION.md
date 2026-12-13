## Goal
Fix 5 PDF Studio Whiteboard issues on `rust-branch` (sidebar import/export menu clipping, 1000ms hold-to-shape, OneNote scribble-to-erase, canvas lag + single-finger stylus-mode panning, two-finger tap undo misclicks) with zero Rust warnings.

## Tasks
- [x] Task 1: Fix Notebook Sidebar Import/Export menu clipping (`sidebar.rs`, `ui.rs`)
- [ ] Task 2: Set "Hold to create shapes & lines" timer to exact `1000ms` (`mod.rs`)
- [ ] Task 3: Rework OneNote-style scribble-to-erase detection (`geometry.rs`, `mod.rs`)
- [ ] Task 4: Eliminate canvas-wide lag + fix single-finger panning in stylus/tablet mode (`mod.rs`, `renderer.rs`, `geometry.rs`)
- [ ] Task 5: Fix two-finger tap Undo touch misclicks (`mod.rs`)
- [ ] Verification: Fast `cargo check -p pdf-studio-web --target wasm32-unknown-unknown` with `-D warnings`

## Changes & Status
- Task 1 done: updated `.wb-sidebar`, `.wb-sidebar-head`, `.wb-sidebar-io-wrap`, and `.wb-sidebar-io-menu` in `crates/pdf-studio-xtask/src/resources/ui.rs` so the Import/Export menu anchors cleanly inside sidebar bounds (`left: 8px; right: 8px; max-width: calc(100vw - 16px); z-index: 90; overflow: visible`) with compact padding.
- Next: Task 2 (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs` — set hold-to-shape timer to exact `1000ms`).
