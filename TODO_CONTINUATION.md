## Goal
Implement 7 whiteboard-notebook UX & functional upgrades in `crates/pdf-studio-web/src/tools/whiteboard/` & `ui.rs` (matching Excalidraw reference):
1. Color picker revamp: vertical barrier/gap between quick swatches & active color button; preset color grid with automatic 5-step shades (S1–S5) per selected color; preserve custom color wheel.
2. Brush-size circular cursor on canvas when drawing (including stylus hover via pointer events), replacing crosshair.
3. Draw-to-shape OFF by default (only enabled on explicit click) + Excalidraw-matching `Shapes` icon.
4. Smooth laser pointer (fix stroke-bridge glitch/jitter) + context bar for laser color & type (`Beam` / `Dot` / `Trail`).
5. Smooth, lag-free point eraser (swept polyline + AABB fast-reject, eliminating jitter/lags).
6. Center the top floating tool strip properly in the viewport (3-column CSS grid).
7. Excalidraw-style arrow/line selection & revamp: straight 2-point arrows/lines show endpoint + midpoint handles without bounding box; dragging midpoint bends arrow (showing bounding box + corner/rotate/control handles); universal arrowheads & element snap/binding highlight.

## Tasks
- [x] Task 1: Fix Task 6 (center top toolbar strip) & Task 3 (draw-to-shape OFF by default + Excalidraw Shapes icon)
- [x] Task 2: Implement Task 1 (color picker barrier, preset palette + auto S1–S5 shades, keep custom wheel)
- [x] Task 3: Implement Task 2 (brush-size circular canvas cursor + stylus hover)
- [x] Task 4: Implement Task 4 (smooth laser pointer + color/type context bar)
- [x] Task 5: Implement Task 5 (smooth, fluent swept point eraser with AABB reject)
- [ ] Task 6: Implement Task 7 (Excalidraw arrow/line selection, midpoint bending, universal arrowheads & snap binding)

## Changes & Status
- Completed Tasks 1–5 across `crates/pdf-studio-web/src/tools/whiteboard/{mod.rs,renderer.rs,geometry.rs}` and `crates/pdf-studio-xtask/src/resources/ui.rs`.
- Next turn: Implement Task 6 (User's Task 7 & screenshot 7/8: Excalidraw-style arrow/line endpoint+midpoint handles without bounding box for 2-point straight lines/arrows, midpoint drag to bend into 3-point curved arrow with bounding box + corner/rotate/control handles, and element snap-binding highlight) in `crates/pdf-studio-web/src/tools/whiteboard/{renderer.rs,geometry.rs,mod.rs}` and `crates/pdf-studio-core/src/whiteboard.rs`.
