## Goal
Fix 4 Whiteboard issues in PDF Studio (`v0/whiteboard-polish`, Pure Rust Leptos 0.7 CSR + Canvas 2D) with zero `-D warnings` Rust diagnostics:
1 & 4. Lightweight session-only delta Undo/Redo (`history.rs`, `mod.rs`)
2. Light-mode lag & tablet stylus choppiness (`renderer.rs`, `mod.rs`)
3. OneNote-style scribble-to-erase over handwritten ink (`geometry.rs`, `mod.rs`)

## Tasks
- [x] Task 1a: Implement O(1) in-memory session-only delta `HistoryStack` (`crates/pdf-studio-web/src/tools/whiteboard/history.rs`)
- [ ] Task 1b: Wire O(1) `record_added` + verify Undo/Redo/two-finger Undo & `scene_cache` invalidation (`mod.rs`)
- [x] Task 2: Diagnose & fix Light-mode lag and tablet stylus choppiness (`renderer.rs`, `mod.rs`)
- [x] Task 3: Refine OneNote-style scribble-to-erase over multi-stroke handwritten words (`geometry.rs`, `mod.rs`)
- [ ] Verification: Fast `RUSTFLAGS="-D warnings" cargo check --locked -p pdf-studio-web --target wasm32-unknown-unknown`

## Changes & Status
- Task 1a done (`history.rs`): replaced full-page `Vec<Arc<WhiteboardElement>>` history snapshots with bounded (64-step) in-memory `HistoryDelta` entries + side-table media blobs + O(1) `record_added` helper.
- Task 2 done (`renderer.rs`, `mod.rs`): zero-allocation `resolve_theme_stroke_str`, single-fill batched `draw_grid`, removed per-move `set_stroke_dash` JS Array allocation, and smoothed tablet stylus curves/pressure.
- Task 3 done (`geometry.rs`): refined `is_scribble_erase_gesture` to support both compact back-and-forth scratch-outs (`>= 5` passes, `density >= 3.2`, `avg_overlap >= 0.65`) and dense wide zig-zag scratches across multi-stroke handwritten words (`>= 6` passes, `avg_swing >= 0.58 * u_span`, `avg_overlap >= 0.72`, `density >= 3.6`) while rejecting normal cursive/print letters; upgraded `polyline_intersects_element` & `find_scribble_erase_targets` with symmetric segment distance checks and scribble stroke-width padding so all touched strokes in a handwritten word erase together in one 2-step Undo action (ignoring `Image`, `PdfDocument`, `FileCard`, `Text`, `StickyNote`, `Frame`).
- Next: Task 1b (`mod.rs` O(1) `record_added` wiring + Undo/Redo verification) + final `-D warnings` `cargo check`.
