## Goal
Fix 5 PDF Studio Whiteboard issues on `rust-branch` (sidebar import/export menu clipping, 1000ms hold-to-shape, OneNote scribble-to-erase, canvas lag + single-finger stylus-mode panning, two-finger tap undo misclicks) with zero Rust warnings.

## Tasks
- [x] Task 1: Fix Notebook Sidebar Import/Export menu clipping (`sidebar.rs`, `ui.rs`)
- [x] Task 2: Set "Hold to create shapes & lines" timer to exact `1000ms` (`mod.rs`)
- [x] Task 5: Fix two-finger tap Undo touch misclicks (`mod.rs`)
- [x] Task 3: Rework OneNote-style scribble-to-erase detection (`geometry.rs`, `mod.rs`)
- [ ] Task 4: Eliminate canvas-wide lag + fix single-finger panning in stylus/tablet mode (`mod.rs`, `renderer.rs`, `geometry.rs`)
- [ ] Verification: Fast `cargo check -p pdf-studio-web --target wasm32-unknown-unknown` with `-D warnings`

## Changes & Status
- Task 1 done (`crates/pdf-studio-xtask/src/resources/ui.rs`): sidebar IO menu clamped inside sidebar bounds (`left: 8px; right: 8px; z-index: 90; overflow: visible`).
- Task 2 done (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs:4457`): set `hold_shape_timer` timeout to exact `1000` ms.
- Task 5 done (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`): hardened two-finger tap Undo (`>10px` move disqualification including after first finger lifts and on `pointerup` actual coordinates, `>30px` / area `>700` palm rejection, `700ms` post-pen cooldown + active pen check, `Pan`/`Pinch` prior-action guard, `<=120ms` dual landing + `<=250ms` clean 2->1->0 lift).
- Task 3 done (`crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`): reworked `is_scribble_erase_gesture` to detect >= 4 overlapping back-and-forth passes along the dominant oscillation axis (`avg_overlap >= 0.55`, `avg_swing >= 0.42 * u_span`, `density >= 2.55`) plus non-adjacent self-crossings/tight retraces; preserves `is_scribble_erasable_element` protection and 2-step `HistoryStack` undo in `mod.rs`.
- Next: Task 4 (`crates/pdf-studio-web/src/tools/whiteboard/{mod,renderer,geometry}.rs`).
