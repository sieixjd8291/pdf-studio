# TODO_CONTINUATION

## Goal
Fix whiteboard freehand latency/smoothing, 1s hold-to-shape, scribble-to-erase accuracy, and 2-finger undo + palm rejection.

## Tasks
- [ ] Task 1: Reduce freehand stroke latency & jaggedness (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`) — increase EMA responsiveness (reduce lag from 0.28-0.48), avoid `get_bounding_client_rect()` + full active-stroke re-tessellation on every `pointermove` (or throttle/incremental render), and keep smooth quadratic/Catmull-Rom curves.
- [ ] Task 2: Fix 1-second hold-to-create shapes & lines (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `geometry.rs`) — check `hold_to_shape` default (currently `false` at line 879) & timer duration (around line 5120+), ensure exact 1000ms stationary hold detection and shape/line snapping.
- [ ] Task 3: Fix scribble-to-erase detection (`crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`, `mod.rs`) — `is_scribble_erase_gesture` & `find_scribble_erase_targets` so normal handwriting/shapes aren't misclassified and true scribbles erase reliably.
- [ ] Task 4: Fix 2-finger undo & palm rejection (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — `two_finger_tap_active` / `is_palm_contact` heuristics around lines 3751–3925, 4804–4835, 5857–5940.

## Changes & Status
- Inspected `draw_active_stroke_now` (lines 1814–1891) and `DragAction::Freehand` in `on_pointer_move` (lines 5008–5124).
- Identified root causes for Task 1 (heavy EMA lag `0.28–0.48`, high `min_screen_px`, full overlay redraw + `get_bounding_client_rect` per `pointermove`) and Task 2 (`hold_to_shape` defaults to `false` at line 879).
- Next: Read `render_active_stroke_to_overlay` in `renderer.rs` and lines 5120–5175 in `mod.rs`, then edit Task 1 & Task 2.
