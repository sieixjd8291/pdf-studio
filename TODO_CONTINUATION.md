# TODO_CONTINUATION.md

## Goal
Make Supabase login instant/local-first and eliminate whiteboard canvas stutter during cloud sync without losing offline/multi-device safety.

## Diagnosis (from `AGENTS.md`, `whiteboard/mod.rs`, `supabase.rs`, `supabase/chunks.rs`)

**Why Supabase login is slow**
- `whiteboard/mod.rs:2646-2750`: Auth `Effect` sets `restoring = true`, swaps in `load_cloud_cached_notebook` (localStorage only), awaits `chunks::restore(&uid)` (IndexedDB), bumps `render_tick` twice, and only then triggers `pull(true)`.
- `whiteboard/mod.rs:2454-2458` & `2712`: Initial login calls `pull(true)` which discards `known_etag` (`None`), bypassing `If-None-Match` (`304`) and forcing a full manifest fetch + page download even when IndexedDB is already up to date.
- `supabase/chunks.rs:200-238`: `load()` checks IndexedDB page-by-page sequentially before batching remote fetches (`CHUNK_CONCURRENCY = 4`).
- `supabase.rs:416-435`: Background token check runs on boot; `sign_in_with_email` (`545-563`) has an 8s fetch timeout and no UI progress decoupling.

**Why cloud sync stutters the whiteboard canvas**
- **Mid-stroke forced flushes**:
  - `whiteboard/mod.rs:2303-2322`: `persist_timer` debounces only `650ms` and its retry **unconditionally flushes after `350ms` even if `is_drawing_freehand` is still true**.
  - `whiteboard/mod.rs:2251-2271`: `local_chunk_timer` (`450ms`) **unconditionally calls `save_chunks` after `300ms` retry** even while still drawing.
  - Neither timer checks active `DragAction` (move/resize/create/erase).
- **Main-thread serialization stalls**:
  - `whiteboard/mod.rs:2096` clones the full `NotebookWorkspace` on every flush; `supabase.rs:1973` runs `offload_notebook_media_in_place` synchronously on enqueue.
  - `supabase/chunks.rs:344-378` deep-clones `local.notebook`, runs full-tree `!=`, and runs `db::pack(page)` (gzip + SHA-256) in a tight loop with **zero frame yielding**.
- **Unnecessary full canvas redraws**:
  - `whiteboard/mod.rs:2507`: `notebook.try_update(...)` notifies the canvas redraw `Effect` (`4033-4052`) on **every** pull response even when `changed == false`.
  - `whiteboard/mod.rs:2570-2590`: `show_syncing` / tombstone-only / other-page updates set `changed = true`, calling `clear_all_asset_failures()`, clearing `scene_cache_sig`, and bumping `render_tick`.
  - `whiteboard/mod.rs:2175-2176`: Post-upload merge clears `scene_cache_sig` and bumps `render_tick` even if the active page didn't change.
  - `whiteboard/mod.rs:2441`: Pull idle guard is only `220ms` after `last_local_edit_ms`.

## Task Checklist
- [ ] Task 1: **Defer & debounce sync strictly until drawing settles** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)
  - Add a shared `is_canvas_interacting()` helper checking `is_drawing_freehand`, `active_freehand.borrow().is_some()`, `!matches!(*drag_state.borrow(), DragAction::None)`, and `editing_text.is_some()`.
  - Remove the forced mid-stroke fallback in both `schedule_local_chunks` (`2251-2271`) and `schedule_persist` (`2303-2322`); re-arm the timer until interaction stops.
  - Raise upload debounce from `650ms` to `2500ms` (2–3s idle) and local chunk debounce from `450ms` to `900ms`.
  - Raise pull quiet window (`last_local_edit_ms`) from `220ms` to `2500ms` (`2441`).
  - Gate the 2s watchdog flush (`2824-2833`) on `!is_canvas_interacting()` and `now_ms() - last_local_edit_ms >= 2500`.

- [ ] Task 2: **Decouple sync/metadata updates from canvas redraws & guard stale pulls** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)
  - Replace `notebook.try_update(...)` in pull apply (`2507`) with `notebook.try_update_untracked(...)` so non-content responses never trigger the canvas `Effect` (`4033-4052`).
  - Compute `active_page_content_changed` (comparing active page `elements`, `background`, `sheet_count`, `template`, `page_size` — ignoring `camera` and other pages) and `metadata_changed` separately.
  - Remove `show_syncing` from the `changed` condition (`2570`). Only clear `scene_cache_sig`, `clear_all_asset_failures()`, and bump `render_tick` when `active_page_content_changed` is true (both pull apply `2586-2590` and post-upload merge `2175-2176`).
  - Keep `cloud_status` updates strictly isolated from `notebook`/`render_tick` (only updates `UserProfile` indicator via `set_notebook_sync_status`).
  - Strengthen stale-pull rejection: skip applying remote pulls whenever `local_dirty`, `persist_timer.is_some()`, `is_canvas_interacting()`, or `last_local_edit_ms > pull_started_ms`.

- [ ] Task 3: **Non-blocking local-first login boot** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-web/src/supabase.rs`)
  - On auth transition (`2646-2750`), restore from IndexedDB immediately **without** keeping `restoring = true` blocking canvas input/UI; apply cached state in a single `notebook.set` + `render_tick` bump (avoid double-rendering before & after `chunks::restore`).
  - Change initial login pull (`2712`) from `pull(true)` to `pull(false)` (or preserve `known_etag` for `show_syncing` on initial login) so Supabase can return `304 Not Modified` when local IndexedDB matches remote.
  - Defer `connect_whiteboard_realtime` and background pull by one animation frame / short yield after local hydration so login paint settles first.
  - Keep `provide_auth_context` non-blocking (already optimistic when cached user exists); ensure `sign_in_with_email` does not block canvas interaction after credentials return.

- [ ] Task 4: **Yield between heavy chunk/gzip operations** (`crates/pdf-studio-web/src/supabase/chunks.rs`, `crates/pdf-studio-web/src/supabase.rs`)
  - Add a tiny `yield_to_frame()` helper (using `requestAnimationFrame` with `setTimeout(0)` fallback for hidden tabs).
  - Call `yield_to_frame().await` before `offload_notebook_media_in_place` / manifest serialization and between each `db::pack(page)` inside `sync_whiteboard_chunks_to_cloud` (`365-378`), and re-check online/abort state without touching the DOM.
  - Avoid redundant full-notebook `clone()` in `chunks.rs:344` by checking `remote.notebook` timestamps/page counts or comparing only changed pages before falling back to full diff.
  - In `chunks.rs:200-238`, check whether `idb_load_page_chunk` hits can be batched/parallelized cleanly alongside remote chunk fetches.

## Target Files
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`
- `crates/pdf-studio-web/src/supabase.rs`
- `crates/pdf-studio-web/src/supabase/chunks.rs`

## Edge Cases to Preserve
- Multi-tab/multi-device monotonic tombstones and CAS retry (`Notebook changed during sync; retrying later`) remain intact.
- `visibilitychange`/`pagehide` (`flush_before_unload`) still flushes immediately without the 2.5s idle wait.
- Manual "Sync now" button (`sync_cloud_now`) still forces an explicit pull/push immediately.
- Account switch / sign-out `cache_epoch` cancellation still drops stale in-flight restores, pulls, and uploads.

## Changes & Status
- Plan created; no code edited yet. Awaiting approval to implement Tasks 1–4.
