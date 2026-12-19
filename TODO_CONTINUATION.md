## Goal
Plan and implement 5 UX/input fixes for the pure-Rust whiteboard-notebook tool (`crates/pdf-studio-web/src/tools/whiteboard/` + `crates/pdf-studio-xtask/src/resources/ui.rs`).

## Task Checklist
- [ ] Task 1 — Fix Export & Import submenu flyout positioning (CSS + markup)
- [ ] Task 2 — Block stylus long-press context menu while keeping finger context menu + accurate palm rejection
- [ ] Task 3 — Fix scribble-to-erase false positives (circles/fast cursive) and false negatives (real scribbles)
- [ ] Task 4 — Fix hold-to-shape detection for straight lines and arrows
- [ ] Task 5 — Improve mouse/non-stylus freehand stroke smoothness and gliding (OneNote/Excalidraw feel)

## Detailed Plan

### Task 1: Export & Import Submenu Position
- **Root cause:** In `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (lines 11917 & 12013), both the **Export & Import** and **Pen & Stylus gestures** submenus use the same `.wb-menu-flyout` class with static positioning defined in `crates/pdf-studio-xtask/src/resources/ui.rs` (lines 6396, 8928, 9125), so Export & Import opens at the Pen & Stylus anchor instead of beside its own button.
- **Target files:** `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-xtask/src/resources/ui.rs`.
- **Changes:**
  - Anchor the Export & Import flyout relative to the Export & Import button row (either add a modifier class e.g. `.wb-menu-flyout.is-export` positioned vertically aligned to the button, or compute its `top` dynamically from the button's `get_bounding_client_rect()` relative to `.wb-menu-wrap` and clamp within the viewport).
  - Keep existing mobile drawer/back-button behavior (`.wb-menu-flyout-back`) intact on narrow viewports.
- **Edge cases:** Viewport bottom overflow (clamp upward if needed), scrolled menu container (`menu_scroll_ref`), responsive/mobile breakpoints at lines 8928 & 9125 in `ui.rs`.

### Task 2: Stylus Context Menu Suppression + Finger + Palm Rejection
- **Root cause:** `on:contextmenu` in `mod.rs` (lines 9693–9785) only checks `suppress_next_context_menu` and right-button drag pan; it does not check whether the triggering pointer is a stylus (`pen` / `is_stylus_pointer`) or a rejected palm contact. Android/iPadOS/Windows browsers fire `contextmenu` on stylus press-and-hold.
- **Target files:** `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`.
- **Changes:**
  - Track the last pointer-down's `pointer_type` (and whether it was a stylus or rejected palm) in the pointer tracker state.
  - In `on:contextmenu`, ignore/suppress (`ev.prevent_default(); return;`) when triggered by a stylus pointer (`pen` / `is_stylus_pointer`), while stylus is active (`pen_active_now`), during the post-pen guard window, or when the touch contact is classified as a palm (`is_palm_touch_event` / `rejected_pointer_ids`).
  - Allow finger (`touch` non-palm) long-press and mouse right-click to open the context menu normally.
- **Edge cases:** Late palm classification on `pointermove`, stylus hover-to-touchdown timing, multi-touch pinch/pan (must not pop up context menu), and ensuring `suppress_next_context_menu` resets cleanly after suppression.

### Task 3: Scribble-to-Erase Accuracy
- **Root cause:** `is_scribble_erase_gesture` in `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs` (lines 2343–2610) uses a 2x2 structure tensor, `axis_reversals >= 2`, `density >= 2.2`, `passes.len() >= 3`, and `avg_overlap >= 0.52`. Fast cursive loops/circles can hit `density >= 2.2` and `>= 3` passes, while real tight/angled/diagonal scribbles fail `avg_swing`, `avg_overlap`, or `axis_reversals`.
- **Target files:** `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`.
- **Changes:**
  - Reject smooth circular/elliptical/cursive loops explicitly (high directional continuity / consistent signed curvature / low sharp-reversal count).
  - Require sharper direction reversals (acute turning angles) along the dominant oscillation axis rather than gentle curved loops.
  - Relax perpendicular-progression / overlap thresholds slightly for real diagonal/compact back-and-forth scribbles so intentional scratch-outs reliably trigger.
  - Verify `find_scribble_erase_targets` tolerance (line 2647) stays tight to the scribble ink so adjacent untouched writing is preserved.
- **Edge cases:** Cursive `e/l/o/m/w/8`, fast circles/ovals, horizontal vs vertical vs diagonal scribbles, small vs large scratch-outs, and 2-step undo snapshot in `mod.rs` (lines 8428–8485).

### Task 4: Hold-to-Shape for Lines & Arrows
- **Root cause:** Hold-to-shape triggers `try_recognize_drawn_shape` in `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs` (line 2001) from `mod.rs` (lines 6786–6787). Straight lines and hand-drawn arrows (shaft + V-head/two short strokes or hooked tip) often fail straightness/corner tolerances or get dropped/misclassified.
- **Target files:** `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`, `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`.
- **Changes:**
  - Inspect `try_recognize_drawn_shape` for line straightness threshold, minimum length, and arrow-head detection logic.
  - Add/refine single-stroke line detection (max perpendicular deviation relative to chord length) and arrow detection (dominant straight/gentle-curve shaft + trailing sharp reversal/hook at the end forming a V-wing, snapped to `ElementKind::Arrow` with `Arrowhead::Arrow`).
  - Ensure hold timer fires reliably even with minor hand micro-jitter while holding still.
- **Edge cases:** Very short lines/arrows, diagonal/vertical/horizontal angles, slightly bowed lines, arrows drawn in one stroke (shaft + tip) vs reverse direction, and post-conversion drag-to-adjust endpoint stretching (`mod.rs` lines 7246–7270).

### Task 5: Smooth Freehand Gliding for Mouse & Standard Input
- **Root cause:** `smooth_freehand_points` in `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` (lines 3246–3313) runs a single fixed 2-pass `[0.22, 0.56, 0.22]` Laplacian filter regardless of input device (mouse vs stylus). Mouse input has coarser sampling, stepping, and jitter, making strokes feel jagged compared to OneNote/Excalidraw.
- **Target files:** `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`.
- **Changes:**
  - Add input-aware stabilization/EMA gliding during live mouse capture in `mod.rs` (lightweight spring/moving-average filter so mouse strokes glide smoothly with minimal lag; keep stylus low-latency and faithful to fast inflections).
  - Tune resampling/minimum distance & smoothing parameters in `renderer.rs` (`smooth_freehand_points` and `perfect-freehand` options around line 3703) so mouse curves render evenly with quadratic midpoint curves and consistent velocity-based pressure taper.
  - Keep live overlay, committed canvas, and SVG export paths consistent.
- **Edge cases:** Sharp corners/dots/short ticks (avoid over-smoothing tiny punctuation), fast mouse flicks (keep endpoint pinned to actual release coordinate), and no performance regression on long strokes.

## Changes & Status
- Plan created; awaiting user approval before editing code.
