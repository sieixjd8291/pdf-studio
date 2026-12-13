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
- [ ] Verification (Todo 1): Fast `RUSTFLAGS="-D warnings" cargo check --locked -p pdf-studio-web --target wasm32-unknown-unknown`
- [ ] Task 4a (Cloud Sync): Fix backend persistence failing across refresh (`supabase.rs`, `mod.rs`: audit `enqueue_cloud_notebook_save`, auth headers/refresh, `x-upsert`, HTTP error handling, `updated_at`, immediate flush + `visibilitychange`/`pagehide` `keepalive`, `"Saved to Cloud"` only after confirmed `2xx`)
- [ ] Task 4b (Cloud Sync): Eliminate sync slowness (remove long debounce stalls, coalesce pending edits into immediate follow-up upload, optimize payload/merge overhead in `supabase.rs`, `mod.rs`, `core/whiteboard.rs`)
- [ ] Task 4c (Cloud Sync): Fast simultaneous multi-device sync (lightweight Supabase Realtime WS and/or ETag/revision polling + `focus`/`online` triggers + safe pre-save/incoming LWW `merge_notebooks` preserving tombstones/active strokes/unsaved edits)
- [ ] Verification (Todo 2): Fast `RUSTFLAGS="-D warnings" cargo check --locked -p pdf-studio-web --target wasm32-unknown-unknown` (no `Cargo.lock` changes)

## Changes & Status
- Task 1a done (`history.rs`): replaced full-page `Vec<Arc<WhiteboardElement>>` history snapshots with bounded (64-step) in-memory `HistoryDelta` entries + side-table media blobs + O(1) `record_added(&mut self, added: &WhiteboardElement, current_before_add: &[WhiteboardElement])` helper.
- Task 2 done (`renderer.rs`, `mod.rs`): zero-allocation `resolve_theme_stroke_str`, single-fill batched `draw_grid`, removed per-move `set_stroke_dash` JS Array allocation, and smoothed tablet stylus curves/pressure.
- Task 3 done (`geometry.rs`): refined `is_scribble_erase_gesture` to support both compact back-and-forth scratch-outs (`>= 5` passes, `density >= 3.2`, `avg_overlap >= 0.65`) and dense wide zig-zag scratches across multi-stroke handwritten words (`>= 6` passes, `avg_swing >= 0.58 * u_span`, `avg_overlap >= 0.72`, `density >= 3.6`) while rejecting normal cursive/print letters; upgraded `polyline_intersects_element` & `find_scribble_erase_targets` with symmetric segment distance checks and scribble stroke-width padding so all touched strokes in a handwritten word erase together in one 2-step Undo action (ignoring `Image`, `PdfDocument`, `FileCard`, `Text`, `StickyNote`, `Frame`).
- Next: Read `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` around freehand/element commit + `do_undo`/`do_redo` (lines ~2165-2265 & pointer-up commit) to wire `HistoryStack::record_added` and verify `scene_cache_sig` invalidation, then run Todo 1 `cargo check`, then proceed to Tasks 4a–4c (`supabase.rs`, `mod.rs`, `core/whiteboard.rs`).
