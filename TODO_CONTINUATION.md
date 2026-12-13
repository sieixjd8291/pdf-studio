## Goal
Fix 4 Whiteboard issues in PDF Studio (`v0/whiteboard-polish`, Pure Rust Leptos 0.7 CSR + Canvas 2D) with zero `-D warnings` Rust diagnostics:
1 & 4. Lightweight session-only delta Undo/Redo (`history.rs`, `mod.rs`)
2. Light-mode lag & tablet stylus choppiness (`renderer.rs`, `mod.rs`)
3. OneNote-style scribble-to-erase over handwritten ink (`geometry.rs`, `mod.rs`)

## Tasks
- [x] Task 1a: Implement O(1) in-memory session-only delta `HistoryStack` (`crates/pdf-studio-web/src/tools/whiteboard/history.rs`)
- [ ] Task 1b: Wire O(1) `record_added` + verify Undo/Redo/two-finger Undo & `scene_cache` invalidation (`mod.rs`)
- [x] Task 2: Diagnose & fix Light-mode lag and tablet stylus choppiness (`renderer.rs`, `mod.rs`)
- [ ] Task 3: Refine OneNote-style scribble-to-erase over multi-stroke handwritten words (`geometry.rs`, `mod.rs`)
- [ ] Verification: Fast `RUSTFLAGS="-D warnings" cargo check --locked -p pdf-studio-web --target wasm32-unknown-unknown`

## Changes & Status
- Task 1a done (`history.rs`): replaced full-page `Vec<Arc<WhiteboardElement>>` history snapshots with bounded (64-step) in-memory `HistoryDelta` entries + side-table media blobs + O(1) `record_added` helper.
- Task 2 done (`renderer.rs`, `mod.rs`):
  - Zero-allocation `resolve_theme_stroke_str` eliminates per-element/per-move String allocations in Light & Dark modes.
  - Batched `draw_grid` into a single `begin_path()` + `rect()` + `fill()` GPU call (replacing thousands of per-dot `fill_rect` flushes on opaque Light-mode canvases).
  - Removed per-`pointermove` `set_stroke_dash` JS Array allocation in `render_active_stroke_incremental`.
  - Smoothed tablet stylus curves (`min_screen_px = 1.35`, `streamline_alpha = 0.62`), damped stylus pressure steps (`max_delta = 0.12`), and interpolated segment widths (`(p_prev + p_cur) * 0.5`) to eliminate width notches and jagged/choppy strokes.
- Next: Task 1b (`mod.rs` O(1) `record_added` wiring + Undo/Redo verification) & Task 3 (`geometry.rs` scribble-to-erase over handwritten words), then `-D warnings` `cargo check`.
