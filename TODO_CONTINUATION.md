# TODO_CONTINUATION

## Goal
Fix whiteboard freehand latency/smoothing, 1s hold-to-shape, scribble-to-erase accuracy, and 2-finger undo + palm rejection.

## Tasks
- [x] Task 1: Reduce freehand stroke latency & jaggedness (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`) — raised `streamline_alpha` (0.68–0.82), lowered `min_screen_px` (1.1–1.6px) for smooth curves without lag, and removed per-frame JS `Reflect::set` allocation in `render_active_stroke_to_overlay`.
- [ ] Task 2: Verify/polish 1-second hold-to-create shapes & lines (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `geometry.rs`) — `hold_to_shape` is now `true` by default; inspect `try_recognize_drawn_shape` in `geometry.rs` to ensure lines & shapes snap reliably at 1000ms.
- [ ] Task 3: Fix scribble-to-erase detection (`crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`, `mod.rs`) — fix `is_scribble_erase_gesture` & `find_scribble_erase_targets` so handwriting/shapes are not misclassified and true scribbles erase reliably.
- [ ] Task 4: Fix 2-finger undo & palm rejection (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — fix `two_finger_tap_active` / `is_palm_contact` heuristics around lines 3751–3925, 4804–4835, 5857–5940.

## Changes & Status
- Completed Task 1 + enabled `hold_to_shape: true` default in `mod.rs`.
- Next: Read `try_recognize_drawn_shape` and `is_scribble_erase_gesture` in `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs` (Tasks 2 & 3).
