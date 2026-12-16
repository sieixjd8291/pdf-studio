# Whiteboard & Notebook Continuation Plan (`TODO_CONTINUATION.md`)

This document captures the complete, codebase-grounded implementation plan for the next session working on the **Whiteboard / Notebook** module of `pdf-studio` (pure Rust/WASM).

---

## Task 1: Pen & Stylus Settings Submenu + Pen Settings Popup

### Current State in Codebase
- **Hamburger Menu**: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (lines `10525–10672`) renders `.wb-menu` with `Two-finger tap to Undo` and `Stylus hover dot` sitting flat inside `"Canvas & Grid"`.
- **Preferences**: `WhiteboardPrefs` (`mod.rs`, lines `1221–1337`) persists whiteboard settings to `localStorage` under `WB_PREFS_STORAGE_KEY`.
- **Pointer Input**: `mod.rs` (`pointerdown` around lines `4890–5330`) currently only checks `ev.button() == 1` / `ev.button() == 2` and does not map stylus barrel buttons (`button == 5` / `buttons & 32`, `button == 2` / `buttons & 2`) or Android Bluetooth stylus key events.
- **Menu CSS**: `crates/pdf-studio-xtask/src/resources/ui.rs` holds `.wb-menu`, `.wb-menu-item`, etc.

### Implementation Steps

- [ ] **1. Hamburger Menu -> Floating Side-Menu (`Pen & Stylus Settings ›`)**
  - In `mod.rs` (`.wb-menu`), remove the flat `Two-finger tap to Undo` and `Stylus hover dot` buttons from `"Canvas & Grid"` and replace them with a single trigger row: **`Pen & Stylus Settings ›`**.
  - Clicking/hovering this row opens a **floating side-panel flyout** (`.wb-submenu-flyout`, positioned to the left of `.wb-menu` on desktop, or an inline expandable drawer on narrow touchscreens) containing:
    - **Two-finger tap to Undo** toggle (`two_finger_tap_undo`)
    - **Stylus hover dot** toggle (`stylus_hover_dot`)
    - *(Optional clean grouping)* **Hold to create shapes & lines** (`hold_to_shape`) & **Scribble to erase** (`scribble_to_erase`)
    - Separator + **`Pen Settings…`** button that closes the menus and opens the Pen Settings modal popup.

- [ ] **2. Pen Settings Modal Popup (2 Tabs: `Stylus` and `Pen Tablet`)**
  - Create a dedicated component file `crates/pdf-studio-web/src/tools/whiteboard/pen_settings_modal.rs` (keeps `mod.rs` clean) with two tabs:
  - **Tab 1 — `Stylus` (Android & Tablet Styluses)**
    - **Stylus Preset Selector**:
      - **Redmi Smart Pen / Smart Pen 1S / Xiaomi Focus Pen** — shows *Primary Button (Writing)* and *Secondary Button (Screenshot/Page)*.
      - **Samsung S Pen** — shows *Side Button (Click / Hold)*.
      - **Other / Generic Android Stylus (USI 2.0 / MPP / Bluetooth)** — shows *Barrel Button 1* (`PointerEvent` `button=2` / `buttons&2`), *Barrel Button 2 / Tail Eraser* (`button=5` / `buttons&32`), plus a **"Detect Button"** live-capture pill that listens for the next `PointerEvent` button or `KeyboardEvent` key code (since many Android Bluetooth styluses like Redmi Smart Pen / S Pen emit `PageUp`, `PageDown`, `F20`, `Enter`, or media keys to mobile browsers).
    - **Action Mapper** (active inside Whiteboard & Notebook modes):
      - Dropdown per button with: `None`, `Hold to Erase` (switch to Eraser while held, revert on release), `Toggle Eraser`, `Switch to Last Tool`, `Undo`, `Redo`, `Lasso Select`, `Hand / Pan`, `Laser Pointer`, `Next Page`, `Previous Page`, `Cycle Pen Color`.
    - Persist the selected stylus preset, custom captured bindings, and button-to-action map inside `WhiteboardPrefs`.
  - **Tab 2 — `Pen Tablet` (XP-Pen, Wacom, Huion, etc.)**
    - No custom per-model button generator (users configure express keys in their tablet's own driver).
    - **Automatic Live Detection**:
      - Detect active pen tablet input automatically via desktop `PointerEvent` (`pointerType == "pen"` with hover/pressure/tilt telemetry) and display a compact status card: **"Pen Tablet Detected"** (showing live pressure %, tilt X/Y, and active button state when hovering/drawing).
      - Optionally check `navigator.hid.getDevices()` (guarded for browsers that support WebHID) to display the connected brand name (Wacom `0x056a`, XP-Pen/UGEE `0x28bd`, Huion/Gaomon `0x256c`, Veikk `0x2feb`) if already paired, with graceful fallback to `PointerEvent` detection.
    - **Driver-Friendly Mode**:
      - Toggle: **"Pass through tablet driver shortcuts"** (default ON when a desktop pen tablet is detected) so the Android stylus mapper doesn't intercept bindings the user set in XP-Pen / Wacom drivers.
      - Compact read-only **Shortcut Reference** card listing Whiteboard/Notebook shortcuts (`P` Pen, `E` Eraser, `L` Lasso, `H` Hand, `Ctrl+Z` Undo, `Ctrl+Y` Redo, etc.) so users can easily map them in their tablet driver.

- [ ] **3. Runtime Input Wiring (`mod.rs`)**
  - In `pointerdown` / `pointermove` / `pointerup`: check `is_stylus_pointer(ev)` and inspect `ev.button()` (`2` or `5`) and `ev.buttons()` (`2` or `32`). Dispatch the mapped Whiteboard/Notebook action (supporting temporary hold-to-erase via a `stylus_temp_prev_tool` slot).
  - In the Whiteboard `keydown` listener: if a captured Bluetooth stylus key matches a bound action (and no text editor/input is focused), call `ev.prevent_default()` and run the mapped action.

---

## Task 2: Fix Cloud Sync Glitches (Erased/Written Strokes Coming Back & Flickering)

### Exact Root Causes Found in the Codebase
1. **Stale `known` ETag in the coalesced upload queue (`supabase.rs:1782–1844`, `mod.rs:1757–1761`)**:
   - Upload #1 starts with `known = E0`. While it is in flight, drawing or erasing again advances `local_dirty_rev` and queues Upload #2 with the **still-stale `known = E0`**.
   - When Upload #1 finishes with `E1`, `mod.rs:1757` sees `local_dirty_rev != expected_rev` and returns early **without saving `E1`**.
   - Upload #2 then runs with `E0 != E1`, assumes another device modified the cloud, downloads `E1` (pre-erase), and merges it back over the new edits.
2. **Unconditional Canvas Overwrite on Every Push (`supabase/chunks.rs:254`, `mod.rs:1769–1794`)**:
   - `sync_whiteboard_chunks_to_cloud` **always** returns `merged_remote: Some(...)` even when no remote changes existed.
   - `mod.rs:1769` then overwrites `*local = merged_nb.clone()`, invalidates `scene_cache_sig`, and triggers a full re-render — causing visible flicker/glitches right after drawing or erasing.
3. **Tombstone Loss & Clock-Skew Resurrection (`mod.rs:1471–1495`, `mod.rs:2165`, `whiteboard.rs:846–895`)**:
   - Deletions are inferred lazily by diffing `last_known_element_ids` instead of recording them at erase/undo time. If `page_tombstones` is reset (`mod.rs:2165`) or `refresh_known_element_ids` runs out of order, erased strokes lose their tombstone and **come back** on the next merge.
   - `merge_notebooks` compares raw `el.updated_at > tombstone_ts` using local `now_ms()`. Even 1–2 seconds of clock skew between a tablet and laptop lets an older stroke's `updated_at` beat a newer erase's `tombstone_ts`, resurrecting erased strokes.
4. **Pull/Push Overlap & Realtime Self-Echo (`supabase.rs:1982–2077`, `mod.rs:1935–2145`)**:
   - `notify_whiteboard_realtime` sends no `sender_id` or `etag`. Concurrent pulls (from realtime, focus, or the 15s timer) can read a slightly stale Supabase Storage object and merge old strokes back in.

### Implementation Steps

- [ ] **1. Single Serial Sync Coordinator per Account (`supabase/chunks.rs` + `supabase.rs`)**
  - Keep `last_known_etag` inside the sync coordinator (a `thread_local!` map keyed by `uid`), **not** passed as a stale snapshot from `mod.rs`.
  - Always update `last_known_etag` immediately after a successful manifest upload — even if a newer local edit arrived mid-flight.
  - Enforce mutual exclusion between Pull and Push: if a Push is running, defer any incoming Pull until the Push settles; if a Pull is running and the user edits, cancel applying the Pull result.
  - **Fix `merged_remote`**: In `sync_whiteboard_chunks_to_cloud`, only return `merged_remote: Some(...)` when `remote.is_some()` **and** the merged result actually differs from the local snapshot that was pushed. On a normal push, return `merged_remote: None` so the live canvas is never overwritten or flickered.

- [ ] **2. Bulletproof Deletion Tombstones (`mod.rs` + `whiteboard.rs` + `storage/chunks.rs`)**
  - Record element/page tombstones **synchronously at the mutation site** (Stroke Eraser, Point Eraser, Delete key, Scribble Erase, Undo) with:
    ```rust
    let tomb_ts = now_ms().max(el.updated_at.saturating_add(1));
    ```
    This guarantees a tombstone ALWAYS beats the deleted element's `updated_at`, even under cross-device clock skew.
  - When **Undo/Redo** revives a previously tombstoned element, bump `el.updated_at = now_ms().max(prev_tomb_ts.saturating_add(1))` and remove its tombstone so the revived stroke wins cleanly across devices.
  - Never wipe `page_tombstones` while local dirty changes exist; always merge tombstones monotonically (`max(local_ts, remote_ts)`) inside the `PENDING` upload queue so rapid consecutive erases never drop earlier tombstones.

- [ ] **3. Eliminate Realtime Self-Echo & Stale CDN Reads (`supabase.rs` + `mod.rs`)**
  - Generate a per-tab `CLIENT_SESSION_ID` (random hex string) and include `"sender": CLIENT_SESSION_ID, "etag": new_etag` in `notify_whiteboard_realtime`.
  - In `connect_whiteboard_realtime`'s `onmessage`, ignore broadcasts where `sender == CLIENT_SESSION_ID` or `etag == last_known_etag`.
  - In `pull_whiteboard_chunks_from_cloud`, ignore any pulled manifest whose `updated_at` is strictly older than our last successfully pushed manifest (guards against transient CDN staleness).

- [ ] **4. Smooth Local-First Persistence**
  - Keep IndexedDB chunk saves incremental (only re-pack the single dirty page, already supported by `storage/chunks.rs`).
  - Keep cloud push debounced (~700ms after the last stroke/erase) and ensure `cloud_status` transitions cleanly (`syncing` -> `synced`) without ever touching `scene_cache_sig` on a clean push.

---

## Task 3: Notewise / Noteshelf-Grade ZIP Backup (100% Original Quality, Tiny Size, Ultra-Fast)

### Exact Root Causes of Large Size & Slow Speed Found in `export.rs`
1. **2x Duplicate Storage (`export.rs:805–875`)**: The exporter writes ALL pages into `workspace.json` AND THEN writes every single page **a second time** as `<Folder>/<Notebook>/<Page>.json`.
2. **Verbose JSON Instead of Binary Delta-Varint Ink (`export.rs:805`, `whiteboard_codec.rs`)**:
   - The fast binary stroke codec (`WBPG\x02` delta-zigzag-varint) already exists in `crates/pdf-studio-core/src/whiteboard_codec.rs`, but `export.rs` doesn't use it.
   - JSON stores each freehand point as ~45–60 bytes (`[123.4567890123,456.7890123456]`). Delta-varint binary stores each `(dx, dy, dp)` in **2–4 bytes** raw (~1–1.5 bytes deflated) — a **20x–40x size reduction** with zero visual degradation.
3. **Un-extracted PDF & FileCard Media + Wasted Base64 Round-Trips (`export.rs:768–803`)**:
   - Only `ElementKind::Image` is extracted to `assets/`. `ElementKind::PdfDocument` (rendered `pages` data URLs + PDF binary) and `ElementKind::FileCard` are NOT extracted.
   - For images, `export.rs` calls `get_wb_asset_data_url_sync` (bytes -> base64) and immediately calls `decode_base64_data_url` (base64 -> bytes), wasting CPU and doubling RAM. Because export is synchronous, any asset only in IndexedDB is missed.
4. **Slow Compression & 2x Memory Buffering (`zip_writer.rs`, `export.rs`)**:
   - `ZipBuilder` buffers all entries in RAM before copying into `StoredZipWriter`, and uses `Compression::default()` (level 6) instead of fast level 1–3.
   - `import_workspace_from_zip_bytes` eagerly decompresses **every** entry in the ZIP (including the duplicate page JSONs it immediately ignores).

### Implementation Steps: `.zip` Backup v2 Format (`WBBackup v2`)

- [ ] **1. Compact, Zero-Duplication Archive Layout (100% Original Quality)**
  ```text
  manifest.json          (DEFLATE fast — tiny: folders, notebooks, page list & metadata, asset index)
  pages/<page_id>.wbpg   (DEFLATE fast — binary WBPG v3 delta-varint strokes + style table)
  assets/<sha256>.<ext>  (STORE method 0 — 100% raw untouched PNG/JPEG/WebP/PDF/file bytes, deduplicated globally)
  ```
  - **Zero duplication**: Each page is stored **once** (`pages/<page_id>.wbpg`).
  - **100% original media quality**: Every `Image`, `PdfDocument` (original PDF + cover), and `FileCard` binary is stored verbatim as `STORE` (method 0, zero re-compression, zero quality loss) and globally deduplicated by SHA-256 hash.

- [ ] **2. Upgrade Binary Page Codec (`WBPG\x03` in `crates/pdf-studio-core/src/whiteboard_codec.rs`)**
  - Build on the existing `WBPG\x02` codec (keep `WBPG\x02` decode support for backward compatibility with cloud chunks):
    - **Style Palette Deduplication**: Most strokes on a page share the exact same `ElementStyle` (color, width, opacity, roughness). Store a small unique `styles` table per page and reference each stroke's style by a 1-byte varint index instead of repeating `"strokeColor":"#1e1e1e","fillColor":"transparent",...` on every single stroke.
    - **Compact Binary Freehand Table**: Pack freehand elements (`id`, `x`, `y`, `z_index`, `updated_at`, `style_idx`, `points` delta-varint at 0.1px / 1/16px fixed-point, `pressures` delta-varint — omitting pressures entirely when uniform/empty).
    - Keep non-freehand elements (shapes, text, images, PDFs, frames) in the tiny JSON header envelope with `data_url` stripped (only `asset_id` kept).
  - **Result**: Even a notebook with **100,000+ strokes** compresses down to a few hundred KB instead of tens of MB, while preserving exact fidelity.

- [ ] **3. Streaming, Fast, Non-Blocking Export (`export.rs` + `zip_writer.rs`)**
  - Add `StoredZipWriter::add_file_deflated_fast(&mut self, path, data)` using `Compression::fast()` (level 1–2) in `crates/pdf-studio-export/src/zip_writer.rs`, and write directly to `StoredZipWriter` instead of `ZipBuilder` (cuts peak RAM in half).
  - Convert `export_workspace_to_zip_bytes`, `export_folder_to_zip_bytes`, and `export_notebook_to_zip_bytes` to **`async`** functions:
    - Fetch raw asset bytes directly via `storage::get_wb_asset_bytes(&id).await` (checks RAM cache, then IndexedDB — **zero base64 encode/decode**).
    - Extract inline `data:` URLs for `Image`, `PdfDocument`, and `FileCard` uniformly using SHA-256 content hashes.
    - Yield to the UI (`yield_to_ui().await`) every few pages/assets so the browser never freezes and can show a snappy progress status (`"Packing page 12/40…"`).

- [ ] **4. Snappy Lazy-Indexed Import (`export.rs` + `archive_import.rs`)**
  - Use `pdf_studio_core::archive_import::list_zip_raw_entries` (zero-copy central directory index — does NOT decompress entries until needed).
  - Make `import_workspace_from_zip_bytes` **`async`**:
    - **Fast path (v2 format)**: If `manifest.json` exists, inflate only `manifest.json`, decode each `pages/<id>.wbpg` directly via `decode_page_chunk`, and stream `assets/<hash>.<ext>` directly into IndexedDB (`chunks::idb_save_asset`) + RAM cache in batches, yielding between batches.
    - **Legacy fallback (v1 format)**: If `workspace.json` exists (old backups), inflate **only** `workspace.json` + `assets/*` (skipping the redundant `<Folder>/<Notebook>/<Page>.json` entries completely). If neither exists, fall back to scanning `.json` / `.excalidraw` entries.

---

## Recommended Implementation Order

1. **Task 2 (Cloud Sync)** first — fixes data-integrity/flicker issues at the core (`supabase/chunks.rs`, `supabase.rs`, `whiteboard.rs`, `mod.rs`) and ensures tombstones & ETags are rock-solid.
2. **Task 3 (ZIP Backup v2)** second — upgrades `whiteboard_codec.rs` (`WBPG\x03`), `zip_writer.rs` (fast deflate streaming), and `export.rs` / `sidebar.rs` (async zero-duplication export & lazy-indexed import).
3. **Task 1 (Pen & Stylus Settings UI + Button Mapping)** third — adds the `.wb-submenu-flyout` in `mod.rs`, `ui.rs` CSS, `pen_settings_modal.rs` (Stylus presets + custom button mapper + auto-detecting Pen Tablet tab), and pointer/key event dispatch in `mod.rs`.

## Verification Checklist After Implementing

- [ ] `cargo test -p pdf-studio-core -p pdf-studio-export` (unit tests for `WBPG\x03` round-trip, tombstone clock-skew merge, v2 ZIP export/import + legacy v1 fallback).
- [ ] `cargo check -p pdf-studio-web --target wasm32-unknown-unknown` to verify clean WASM compilation.
- [ ] Manual/browser check:
  - Rapid draw + erase + undo while signed in (verify zero resurrection & zero flicker).
  - Export/re-import a multi-page notebook with images + PDFs + heavy strokes (verify tiny ZIP size, instant speed, 100% crisp images).
  - Test the hamburger submenu (`Pen & Stylus Settings ›`) + Pen Settings modal (`Stylus` & `Pen Tablet` tabs).
