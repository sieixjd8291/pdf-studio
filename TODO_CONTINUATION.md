# TODO_CONTINUATION

## Goal
Fix whiteboard freehand latency/smoothing, 1s hold-to-shape, scribble-to-erase accuracy, and 2-finger undo + palm rejection.

## Tasks
- [x] Task 1: Reduce freehand stroke latency & jaggedness (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`) — raised `streamline_alpha` (0.68–0.82), lowered `min_screen_px` (1.1–1.6px), removed per-frame `Reflect::set` in `render_active_stroke_to_overlay`.
- [ ] Task 2: Verify/polish 1-second hold-to-create shapes & lines (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `geometry.rs`) — `hold_to_shape: true` is now default and timer is 1000ms; verify closed-loop shape thresholds in `geometry.rs:1701+` if needed.
- [ ] Task 3: Fix scribble-to-erase detection (`crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`, `mod.rs`) — fix `is_scribble_erase_gesture` (`geometry.rs:1910–2180`): currently rejects real zig-zag scribbles (`min_passes=6`, `req_overlap=0.72`, `density>=3.6`, monotonic `v` rejection) while small tight cursive/loops can pass.
- [ ] Task 4: Fix 2-finger undo & palm rejection (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — fix `two_finger_tap_active` / `is_palm_contact` heuristics around lines 3751–3925, 4804–4835, 5857–5940.

## Changes & Status
- Inspected `try_recognize_drawn_shape` (`geometry.rs:1592–1700`) and `is_scribble_erase_gesture` (`geometry.rs:1910–2134`).
- Next: Read `geometry.rs:2135–2185` (end of `is_scribble_erase_gesture`) and edit `is_scribble_erase_gesture` (Task 3) + check `geometry.rs:1701–1780` (Task 2).
