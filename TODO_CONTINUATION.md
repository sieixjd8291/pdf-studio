## Goal
Fix 4 Whiteboard issues in PDF Studio (`v0/whiteboard-polish`, Pure Rust Leptos 0.7 CSR + Canvas 2D) with zero `-D warnings` Rust diagnostics:
1 & 4. Lightweight session-only delta Undo/Redo (`history.rs`, `mod.rs`)
2. Light-mode lag & tablet stylus choppiness (`renderer.rs`, `mod.rs`)
3. OneNote-style scribble-to-erase over handwritten ink (`geometry.rs`, `mod.rs`)

## Tasks
- [x] Task 1a: Implement O(1) in-memory session-only delta `HistoryStack` (`crates/pdf-studio-web/src/tools/whiteboard/history.rs`)
- [ ] Task 1b: Wire O(1) `record_added` + verify Undo/Redo/two-finger Undo & `scene_cache` invalidation (`mod.rs`)
- [ ] Task 2: Diagnose & fix Light-mode lag and tablet stylus choppiness (`renderer.rs`, `mod.rs`)
- [ ] Task 3: Refine OneNote-style scribble-to-erase over multi-stroke handwritten words (`geometry.rs`, `mod.rs`)
- [ ] Verification: Fast `RUSTFLAGS="-D warnings" cargo check --locked -p pdf-studio-web --target wasm32-unknown-unknown`

## Changes & Status
- Task 1a done (`history.rs`): replaced full-page `Vec<Arc<WhiteboardElement>>` history snapshots with bounded (64-step) in-memory `HistoryDelta` entries (`undo_remove_ids`, `undo_restore`, `redo_remove_ids`, `redo_restore`) + side-table media blobs + O(1) `record_added` helper.
- Next: Task 1b & Task 2 — inspect `mod.rs` (`do_redo`, `push_history`, freehand commit) and `renderer.rs` (`is_dark`, `resolve_theme_stroke`, grid/background, `scene_cache`).
