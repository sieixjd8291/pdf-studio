## Goal
Plan and implement 3 whiteboard-notebook improvements in pure Rust (`crates/pdf-studio-web/src/tools/whiteboard/`):
1. Add a **Recent** section to the Notebook dashboard sorted by repeat opens, with a **Clear** button.
2. Heavily optimize zoom-out and pan performance for both **Notebook pages** and **Infinite canvas** when pages contain lots of writings.
3. Fix mouse freehand drawing feeling slow, uneven, and stalling ("stoppages").

## Task Checklist
- [ ] Task 1 — Recent notebooks section + Clear button on NotebookLibrary dashboard
- [ ] Task 2 — Optimize zoom-out & pan lag on both Notebook pages and Infinite canvas
- [ ] Task 3 — Fix mouse freehand stoppage, lag, and over-smoothing

## Detailed Plan

### Task 1: Recent Notebooks Section (`notebook_library.rs`)
- **Data model & persistence:**
  - Add a compact `RecentNotebookEntry { notebook_id: String, open_count: u32, last_opened_ms: f64 }` struct stored in `localStorage` under `"pdf_studio_recent_notebooks_v1"`.
  - Provide helpers: `load_recent_notebooks()`, `save_recent_notebooks()`, `record_notebook_open(notebook_id)`, `clear_recent_notebooks()`.
- **Behavior:**
  - Whenever a user opens a notebook from the library (card click, sidebar, search result, or new-notebook open), increment `open_count` and update `last_opened_ms`.
  - Sort entries by `open_count` descending, then `last_opened_ms` descending; filter out deleted/missing notebook IDs; cap display to top 6.
  - Render a compact **Recent** row/section above the main folder/notebook grid in Explorer view (only when non-empty and search is empty), showing notebook title, open count badge (e.g. `5×`), and a **Clear** button that empties `localStorage` and hides the section.
- **Edge cases:**
  - Deleted or synced-away notebooks are automatically filtered out.
  - Clearing recents must not delete any actual notebooks or pages.
  - Empty state hides the section completely so the dashboard stays clean.

### Task 2: Heavy Zoom-Out & Pan Optimization — Notebook & Infinite Canvas (`renderer.rs`, `mod.rs`)
- **Root causes:**
  1. Notebook sheet grid loop (`renderer.rs:888–907`) draws every grid line on every visible sheet even when zoomed way out (sub-pixel lines causing huge path stroke cost and moiré).
  2. Notebook `Page N` text (`renderer.rs:909–915`) renders even when unreadable at far zoom.
  3. `draw_smooth_freehand` (`renderer.rs:4119`) fills full-resolution `Path2D` bezier outlines even at `zoom < 0.55` when hundreds/thousands of strokes are on screen.
  4. Zooming out via wheel/pinch re-renders the entire scene synchronously every frame without a zoom-out LOD fast-path.
- **Changes:**
  - **Notebook sheet culling/LOD (`renderer.rs`):**
    - Skip drawing grid lines when `step * zoom < 6.0`.
    - Skip `Page N` label when `11.0 * zoom < 4.5`.
    - Skip paper drop-shadow rects when `zoom < 0.35`.
  - **Element & Freehand zoom-out LOD (`renderer.rs`):**
    - Skip rendering tiny off-detail strokes whose screen bounding box is `< 1.0px × 1.0px`.
    - When `zoom < 0.55` and a freehand stroke has `> 16` points, use a fast decimated centerline polyline (`draw_centerline_xy` with zoom-proportional step) instead of filling full-resolution `Path2D` polygons.
  - **Smooth wheel-zoom / pan stability (`mod.rs`):**
    - Keep `pan_snapshot_covers_viewport` active during pan, and coalesce wheel-zoom redraws cleanly so rapid trackpad/scroll zooms never queue overlapping full-scene repaints.
- **Edge cases:**
  - Returning to `zoom >= 0.55` immediately restores crisp full `Path2D` `perfect-freehand` outlines.
  - Hit-testing, bounds, and saved geometry are completely untouched.

### Task 3: Fix Mouse Freehand Slowness, Stoppage & Unevenness (`mod.rs`, `renderer.rs`)
- **Root causes (triple-filtering + dead zone + RAF wait):**
  1. `mod.rs:7447–7459`: Aggressive EMA glide (`alpha: 0.42..0.68`) drags the mouse stroke behind the cursor.
  2. `mod.rs:7409`: `min_screen_px = 1.55` creates dead-zone "stoppages" during slow/small mouse writing.
  3. `mod.rs:7564`: `paint_sync` explicitly excludes mouse (`if !a.is_pen { return false; }`), forcing every mouse move to wait a full `requestAnimationFrame` (+8–16ms).
  4. `renderer.rs`: Extra 3rd Laplacian pass + `streamline: 0.62` / `smoothing: 0.62` on top of the EMA filter over-smooths and lags mouse curves.
- **Changes:**
  - In `mod.rs`:
    - Remove heavy EMA lag for mouse (use raw coordinates so mouse never stalls behind the cursor — let `perfect-freehand` smooth once).
    - Lower mouse `min_screen_px` from `1.55` to `0.65` for continuous, stall-free small writing.
    - Enable immediate `paint_sync` (throttled ~3ms) for mouse as well as stylus.
  - In `renderer.rs`:
    - Remove the extra 3rd Laplacian pass in `smooth_freehand_points`.
    - Tune non-pressure `perfect-freehand` `streamline`/`smoothing` from `0.62`/`0.62` to balanced `0.48`/`0.50` (crisp, free, even Excalidraw/OneNote feel without sluggish drag).
- **Edge cases:**
  - Stylus low-latency path (prediction, tip pinning, cached ctx, scratch buffers) stays 100% intact.
  - Touch strokes keep light stabilization (`alpha: 0.65`).

## Changes & Status
- Plan created on `rust-branch`; awaiting user approval before editing code.
