## Goal
Implement 2 whiteboard-notebook improvements in the pure-Rust app (`crates/pdf-studio-web/src/tools/whiteboard/` + `crates/pdf-studio-core/src/whiteboard.rs`):
1. Update the 3 default brush/stroke width presets from `(1.5, 2.5, 4.5)` to `(1.5, 2.0, 3.0)`.
2. Significantly reduce stylus writing latency while keeping the exact same smooth, high-quality `perfect-freehand` strokes intact.

## Task Checklist
- [ ] Task 1 — Update default 3 brush/stroke width presets to `1.5`, `2.0`, `3.0` (and align default `stroke_width` if needed)
- [ ] Task 2 — Reduce stylus writing latency (predicted nib lookahead, live tip snap, immediate stylus overlay paint, O(1) bounds, scratch buffer reuse, skip idle DOM cursor writes)

## Detailed Plan

### Task 1: Default 3 Brush Stroke Sizes (`1.5`, `2.0`, `3.0`)
- **Root cause:** In `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (line 13059), the 3 segmented stroke-width buttons are hardcoded to `[(1.5, "Thin", ...), (2.5, "Bold", ...), (4.5, "Extra bold", ...)]` with an active-match tolerance of `< 0.3`.
- **Target files:**
  - `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`
  - `crates/pdf-studio-core/src/whiteboard.rs` (check `ElementStyle::default().stroke_width` so default new-stroke width aligns cleanly with `2.0` if it is currently `2.5`).
- **Changes:**
  - Change the 3 preset values to `1.5`, `2.0`, and `3.0`.
  - Tighten the active button highlight check from `< 0.3` to `< 0.2` so `1.5` and `2.0` (0.5 apart) never both appear active at intermediate slider values (e.g. `1.75`).
  - Keep the range slider (`min="1"`) and numeric input working identically for custom widths.
- **Edge cases:** Existing saved strokes with `2.5` or `4.5` still display their exact width in the label/slider without breaking; selecting one of the 3 presets updates either `default_style` (no selection) or the selected elements.

### Task 2: Low-Latency Stylus Writing (Preserve Exact Smoothness)
- **Root causes identified in the live-ink hot path:**
  1. **Next-frame RAF wait (+8–16.7ms):** On stylus `pointermove`, `mod.rs:7457` schedules `draw_active_raf()` (`requestAnimationFrame`), delaying painting until the next vsync frame instead of painting immediately on stylus input.
  2. **No hardware nib prediction (+12–24ms display-pipeline lag):** `mod.rs` only renders up to the last received pointer event, so on tablets the ink visually trails behind the physical stylus nib.
  3. **Live streamline tip pullback (+1–2 segments lag):** In `renderer.rs`, `pf_get_stroke_points(..., is_complete = false)` applies `streamline = 0.5` all the way to the last point without pinning the live tip to the actual nib position, causing the visible stroke tip to lag behind the pen.
  4. **Per-frame overhead on long strokes:** Every live frame calls `active_el.bounds()` (O(N) scan), allocates fresh `Vec`s inside `perfect-freehand`, and invokes `update_dom_cursor` even when the stylus hover dot is disabled (`is_pen && !show_stylus_dot`).
- **Target files:**
  - `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`
  - `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`
- **Changes (preserving committed stroke geometry & `perfect-freehand` rendering 100%):**
  1. **Ephemeral `getPredictedEvents()` lookahead tail (stylus only):**
     - Read up to 2 predicted pointer positions via safe `js_sys::Reflect` call on `ev.getPredictedEvents()` (no extra `web-sys` feature flag required; gracefully no-ops on browsers without it).
     - Pass predicted points as an ephemeral `&[[f64; 2]]` tail to `render_active_stroke_to_overlay` -> `draw_live_freehand` ONLY for overlay preview. Never commit predicted points to `active.element.kind` so committed strokes remain 100% exact and artifact-free.
  2. **Zero-lag live tip pinning:**
     - During live preview (`is_complete = false`), append the exact latest nib/predicted point at the end of `pf_get_stroke_points` so the rendered ink tip reaches the stylus nib immediately instead of trailing by 50% streamline lag. Committed strokes (`is_complete = true`) remain completely unchanged.
  3. **Immediate stylus overlay paint:**
     - On stylus `pointermove` when `changed` is true, paint to the overlay immediately (throttled to ~4ms / 240Hz cap so ultra-high-frequency bursts still coalesce cleanly) instead of always waiting for the next `requestAnimationFrame`.
  4. **Trim per-frame live hot-path work:**
     - Skip `update_dom_cursor` DOM work on stylus moves when `is_pen && !show_stylus_dot` (only hide once on pen-down).
     - Cache incremental stroke bounds `(min_x, min_y, max_x, max_y)` on `ActiveFreehandStroke` (updated in O(1) on point push) and pass them to `render_active_stroke_to_overlay` to eliminate O(N) `active_el.bounds()` scans per frame.
- **Edge cases:**
  - Browsers without `getPredictedEvents()` (Safari/Firefox) cleanly fall back to empty slice with zero errors.
  - Predicted points must be clamped to active notebook sheet bounds in notebook mode and discarded if abnormally far from the last real sample (> 80px jump guard against erratic digitizer spikes).
  - On `pointerup` / `pointercancel`, the overlay clears and commits ONLY real points, so there is zero "jump back" or hook artifact.
  - Mouse and touch strokes remain unaffected and keep their smooth gliding behavior.

## Changes & Status
- Plan created on `rust-branch`; awaiting user approval before editing code.
