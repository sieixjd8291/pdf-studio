# TODO_CONTINUATION

## Goal
Fix whiteboard freehand latency/smoothing, 1s hold-to-shape, scribble-to-erase accuracy, and 2-finger undo + palm rejection.

## Tasks
- [x] Task 1: Reduce freehand stroke latency & jaggedness (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`) — raised `streamline_alpha` (0.68–0.82), lowered `min_screen_px` (1.1–1.6px), removed per-frame `Reflect::set` in `render_active_stroke_to_overlay`.
- [x] Task 2: Fix 1-second hold-to-create shapes & lines (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `geometry.rs`) — enabled `hold_to_shape: true` default, 1000ms timer verified, relaxed closed-loop & fit thresholds in `try_recognize_drawn_shape`.
- [x] Task 3: Fix scribble-to-erase detection (`crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`) — added sharp reversal (>105°) filtering to reject shapes/cursive, lowered pass/overlap/density thresholds for real zig-zag scribbles.
- [ ] Task 4: Fix 2-finger undo & palm rejection (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — inspect & fix `two_finger_tap_active` / `is_palm_contact` heuristics around lines 3751–3925, 4804–4835, 5857–5940.

## Changes & Status
- Completed Tasks 1, 2, and 3.
- Next: Read `mod.rs` lines 3770–3845, 4800–4840, and 5870–5945, fix 2-finger undo & palm rejection (Task 4), then run `cargo check` and rebuild preview.
