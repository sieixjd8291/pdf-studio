# Whiteboard / Notebook Performance & Zoom Plan

## Goal
1. Cut perceived stroke latency across **all inputs** (stylus/pen, mouse, touch), specifically fixing sluggish/sticky **tiny strokes & small handwriting**.
2. Eliminate **notebook canvas** pan/zoom lag and jitter on multi-page notebooks with dense ink (without disturbing the already-smooth infinite canvas), and enforce a **layout-aware maximum zoom-out limit** (fit-width / portrait-tablet-friendly) plus clean pan bounds.

---

## Root Causes Verified in Code
- **Tiny-stroke input drops (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)**:
  - `extract_coalesced_samples` drops samples with `d < 0.45` screen px (lines `1055`, `1104`).
  - `pointermove` applies a second gate `min_screen_px`: `0.55` pen / `0.65` mouse / `1.25` touch (lines `7409-7415`).
  - Tiny strokes (2–6 px tall) stall until movement exceeds those thresholds, then jump.
- **Short-stroke dot collapse (`crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`)**:
  - `pf_get_stroke_outline_points` uses `min_distance = (size * smoothing).powi(2)` (line `3515`), skipping interior vertices on small strokes (`3657`, `3662`).
  - `total_length <= radius * 2.0` (line `3532`) collapses the stroke to a static 13-vertex dot until it grows past `2 * radius`.
- **Active-stroke overlay overhead (`mod.rs:2893-2924`, `renderer.rs:1515-1624`)**:
  - Every `pointermove` waits for `request_animation_frame` before drawing to the overlay canvas.
  - Notebook mode rebuilds `ctx.rect` + `ctx.clip()` on every active-stroke overlay frame (lines `1563-1572`).
- **Notebook pan/zoom cache thrash & multi-page redraw (`mod.rs:9260-9291`, `renderer.rs:828-973`)**:
  - `on_wheel` clears `pan_cache_origin` and `scene_cache_sig` on every wheel event (lines `9290-9291`), forcing full re-rasterization of shadows, borders, per-sheet grid line loops, and every visible stroke inside a multi-rect `ctx.clip()`.
  - `on_wheel` uses a hardcoded zoom floor `0.1` (line `9268`), letting users zoom way out so many ink-heavy pages enter the viewport at once.
  - `cx` is unclamped on notebook pan, and zoom does not re-clamp `cx`/`cy`.

---

## Task Checklist (Cost-Sorted)

- [ ] **Task 1 — Shared layout-aware notebook zoom-limit & pan-bounds helper** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)
  - Add pure helper `notebook_min_zoom(stage_w: f64, stage_h: f64) -> f64`:
    - Portrait / narrow layouts (e.g. portrait Android tablet / phone): fit full sheet width with small margin `((stage_w - 24.0) / NOTEBOOK_SHEET_WIDTH).clamp(0.35, 1.0)`.
    - Landscape / wide desktop layouts: allow slightly smaller fit-height or comfortable width floor `((stage_w - 48.0) / NOTEBOOK_SHEET_WIDTH).min((stage_h - 48.0) / NOTEBOOK_SHEET_HEIGHT).clamp(0.35, 1.0)` (capped so a user never zooms out into tiny multi-page soup).
  - Add pure helper `clamp_notebook_camera(cx, cy, cz, stage_w, stage_h, total_h) -> (f64, f64, f64)`:
    - Clamp `cz` to `[notebook_min_zoom(stage_w, stage_h), 6.0]`.
    - Center sheet horizontally when `sheet_w * cz <= stage_w`; otherwise clamp `cx` so the sheet stays inside viewport bounds with small margin.
    - Clamp `cy` to keep top/bottom pages reachable without drifting into empty desk void.
  - **Edge cases**: resize/orientation change (portrait ↔ landscape) should re-clamp `cz`/`cx`/`cy` smoothly; zero-size canvas guard (`stage_w.max(1.0)`).

- [ ] **Task 2 — Reduce tiny-stroke latency in pointer sampling** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)
  - Lower `extract_coalesced_samples` minimum step from `0.45` px to `0.15` px (keep bogus `(0,0)` and `> 260.0` outlier guards intact for Android WebView).
  - Make `min_screen_px` adaptive / tighter for all inputs:
    - Pen/stylus: `0.20` px (was `0.55`).
    - Mouse: `0.25` px (was `0.65`).
    - Touch: `0.60` px (was `1.25`) with lighter EMA smoothing on short steps (`alpha` boosted when total stroke length is small so tiny strokes track the finger/stylus immediately).
  - **Edge cases**: prevent duplicate identical points (`< 0.15` px) so point arrays don't bloat when hovering/pressing still; keep Android outlier rejection unchanged.

- [ ] **Task 3 — Fix short-stroke dot collapse & vertex filtering** (`crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`)
  - In `pf_get_stroke_outline_points` (lines `3515`, `3532`):
    - Lower the short-stroke dot threshold from `total_length <= radius * 2.0` to `total_length <= radius * 0.65` (with `n >= 2`), so tiny letters immediately render as oriented strokes instead of freezing as a dot.
    - Cap `min_distance` for small strokes (when `total_length < size * 6.0`) to `(size * smoothing * 0.35).powi(2)` so tight curves and small loops don't drop vertices.
  - Keep existing `is_complete` tapering and full-size stroke aesthetics identical.

- [ ] **Task 4 — Optimize active-stroke overlay redraw for minimal latency** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`)
  - In `render_active_stroke_to_overlay` (`renderer.rs:1563-1572`), avoid unnecessary `ctx.clip()` cost when the active stroke's local bounds are already safely inside the clamped sheet rect (we already clamp points in `mod.rs:7436`).
  - Keep dirty-rect clearing tightly fitted to the active stroke (smaller pad for thin/tiny strokes instead of always adding `18.0 * dpr`).
  - Consider allowing immediate overlay flush on the very first few samples of a stroke (`points.len() <= 6`) so the start of tiny letters shows up with zero extra rAF frame wait.

- [ ] **Task 5 — Heavy optimization for notebook canvas pan/zoom (leave infinite canvas untouched)** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `renderer.rs`)
  - Apply `clamp_notebook_camera` in `on_wheel` (lines `9265-9281`), pinch-zoom, and zoom buttons/fit controls **only when `page.is_notebook_mode()`**.
  - **Do not destroy `pan_cache_origin` / GPU-blit path unnecessarily during notebook pan** when camera `zoom` hasn't changed (`dx/dy` pan can shift the cached bitmap immediately at O(1) GPU cost, just like drag-pan).
  - During active zoom gestures (`wheel_sync_timer.get_value().is_some()` or active pinch), use a **lightweight zoom-preview path** for notebook mode:
    - Scale/blit the cached scene bitmap smoothly during rapid wheel/pinch frames, then perform a single crisp full re-raster once the gesture settles (debounced via `wheel_sync_timer`).
    - Skip paper drop-shadow `fill_rect`s and fine grid line loops while `camera_gesture` is true in notebook mode (restore on settled frame).
  - Optimize notebook element loop (`renderer.rs:950-973`): skip `ctx.rect` + `ctx.clip()` when all visible elements are already strictly inside their sheet, or clip per-sheet only when elements actually touch a sheet edge.

- [ ] **Task 6 — Verify & build-safe checkpoint**
  - Run `cargo check --workspace` (or `git diff --check` + delimiter balance check if cargo is unavailable in shell) to verify zero warnings/errors (`-D warnings` safe, zero unused vars/imports).
  - Verify infinite canvas code path is completely unchanged.

---

## Target Files
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` — input sampling gates, notebook zoom-limit/pan-clamp helpers, `on_wheel` / pinch-zoom optimization & gesture-settled re-raster.
- `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` — short-stroke outline handling in `pf_get_stroke_outline_points`, active-stroke overlay clip/pad optimization, notebook pan/zoom render fast-path.

## Changes & Status
- **Status**: Planned (`TODO_CONTINUATION.md` created). Waiting for user approval before editing code.
