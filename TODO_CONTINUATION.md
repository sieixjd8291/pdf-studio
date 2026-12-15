## Goal
Eliminate whiteboard freehand stroke lag/jitter, fill the pen cursor dot inside, and unify live + final rendering on Excalidraw's `perfect-freehand` pipeline.

## Task Checklist
- [x] Task 1: Fill pen dot cursor solidly inside (`update_dom_cursor` in `mod.rs`, `draw_brush_cursor` in `renderer.rs`) and stop injecting synthetic velocity pressure into `pressures` on non-pressure input (`mod.rs`).
- [ ] Task 2: Unify `render_active_stroke_to_overlay` (`renderer.rs`) onto `get_perfect_freehand_outline` + dirty-rect overlay clearing and tune Excalidraw `perfect-freehand` params (`thinning: 0.6`, `smoothing: 0.5`, `streamline: 0.5`).
- [ ] Task 3: Zero-stall `pointerup` commit — pre-seed `FREEHAND_OUTLINE_CACHE` with finalized `Path2D`, stamp onto cached scene bitmap when possible, and audit hot-path DOM reads in `mod.rs`.

## Changes & Status
Branch `v0/finish-todo` ([PR #256](https://github.com/sieixjd8291/pdf-studio/pull/256)). Task 1 complete and build-safe. Next resume files: `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` (lines 1474–1690, 3550–3860) and `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (pointerup commit & overlay rAF).
