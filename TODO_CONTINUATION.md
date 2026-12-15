# TODO Continuation — Lossless Compressed Per-Page Delta Sync for Whiteboard Notebooks

## Resume here — new account
Open `sieixjd8291/pdf-studio` on **`v0/whiteboard-chunks`** (base: `rust-branch`, last code commit: `05c1f58`). Read `AGENTS.md` first. Tasks 1–3 are implemented; Tasks 5–6 are partially implemented. **Start with Task 4**, then finish 5 and 6 below. Keep v1 available for rollback.

## Goal
Implement a Notewise/Noteshelf-grade lossless, ultra-compact, low-latency notebook storage & cloud sync architecture in `pdf-studio` (pure Rust + Leptos WASM + existing Supabase `workspace-files` Storage & Realtime).

**In Scope (Techniques 1–3):**
1. **Vector Ink + Separate Immutable Assets (Zero Quality Loss):** Keep handwriting strictly as vector strokes (`ElementKind::Freehand` / `WhiteboardElement`) and extract all embedded PDFs/images into immutable, content-addressed binary blobs so assets are never re-serialized or re-uploaded when writing ink.
2. **Fixed-Point Delta Quantization + Compact Binary Packing + Gzip Compression:** Encode stroke point arrays `(x, y, pressure)` as fixed-point (`0.1 px` / `1/1024` pressure) ZigZag varint deltas inside a versioned binary page chunk format (`WBPG` v2) compressed with existing `flate2` Gzip (already in `crates/pdf-studio-web/src/supabase.rs`), shrinking stroke payloads 10–25x vs. JSON with zero perceptible quality loss and eliminating main-thread `JSON.stringify` stalls.
3. **Chunked Per-Page Storage + SHA-256 Asset Deduplication + IndexedDB Local Cache/Offline Queue:** Replace full-workspace monolithic uploads (`CLOUD_NOTEBOOK_FILE_ID = "whiteboard_notebook_v1"`) with:
   - Tiny `manifest` (`wb_v2/manifest.json.gz`, ~1–5 KB: folders, notebook metadata, page order, per-page content hashes/revisions, asset refs, tombstones).
   - Per-page chunks (`wb_v2/pages/<page_id>.bin.gz`, ~1–15 KB each, uploaded ONLY when that page is dirty).
   - Content-addressed immutable assets (`wb_v2/assets/<sha256>.bin`, uploaded ONCE and deduplicated across pages/notebooks).
   - Instant local persistence in IndexedDB (per-page + asset stores + dirty-page sync queue) with background flush to Supabase while online.

**Out of Scope (Explicitly Excluded):**
- **Technique 4 (Google Drive / OneDrive OAuth backup & sync):** Do NOT implement external Drive/OneDrive integration in this plan.

---

## Architecture & Key File Map
- `crates/pdf-studio-core/src/whiteboard.rs` — Core models: `NotebookWorkspace`, `NotebookFolder`, `WhiteboardNotebook`, `WhiteboardPage`, `WhiteboardElement`, `ElementKind`, LWW merge (`WHITEBOARD_SCHEMA_VERSION`).
- `crates/pdf-studio-core/src/whiteboard_codec.rs` *(NEW)* — Pure-Rust lossless binary delta encoder/decoder for `WhiteboardPage` strokes & elements, plus content hashing (`sha256` or deterministic 256-bit hash) and `ChunkedNotebookManifest` types.
- `crates/pdf-studio-web/src/storage.rs` — Browser local persistence (`WHITEBOARD_STORAGE_KEY`); add IndexedDB chunked store (`pages`, `assets`, `manifest`, `dirty_queue`) so local saves never rewrite the full workspace into `localStorage`.
- `crates/pdf-studio-web/src/supabase.rs` — Cloud sync against existing `BUCKET = "workspace-files"` using existing `flate2::{GzEncoder, GzDecoder}` and `notify_whiteboard_realtime` / `connect_whiteboard_realtime` (currently uploads monolithic `CLOUD_NOTEBOOK_FILE_ID = "whiteboard_notebook_v1"` around line 1154).
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` — Whiteboard state, `persist_notebook` callback, dirty-page tracking (`HashSet<String>` of modified `page_id`s), asset extraction on image/PDF import, and sync status indicator.
- `crates/pdf-studio-xtask/src/resources/supabase_storage.rs` — Check bucket path/RLS assumptions if `wb_v2/` prefix needs any storage policy alignment (existing `workspace-files` per-user `<uid>/...` path should already allow nested paths).

---

## Task Checklist (Cost-Sorted, Bottom-Up, Build-Safe)

- [x] **Task 1: Add pure-Rust binary delta codec & manifest types (`crates/pdf-studio-core/src/whiteboard_codec.rs`)**
  - Export module from `crates/pdf-studio-core/src/lib.rs` (zero new heavy dependencies; reuse `serde` and existing workspace deps, or pure-Rust varint/ZigZag + SHA-256 helper so `Cargo.lock` stays untouched unless a tiny crate is already in workspace).
  - Define `ChunkedNotebookManifest` (`schema_version: 2`, `updated_at`, `folders`, `notebooks` with metadata + ordered `page_ids`, `page_hashes: BTreeMap<String, PageChunkMeta>` where `PageChunkMeta { hash, updated_at, byte_len }`, `tombstones`).
  - Implement fixed-point quantization + delta ZigZag varint encoding for `ElementKind::Freehand` stroke points:
    - Quantize `x, y` to `i64` at `0.1 px` (`(v * 10.0).round() as i64`), `pressure` to `u16` (`(p.clamp(0.0, 1.0) * 1024.0).round() as u16`).
    - Store first point absolute, subsequent points as `(dx, dy, dp)` ZigZag varints.
    - Keep non-freehand element fields (shapes, text, styles, transforms, asset refs) in compact binary/JSON-envelope section inside the `WBPG` v2 frame (`magic: b"WBPG"`, `version: u8`, payload).
  - Implement `encode_page_chunk(&WhiteboardPage) -> Vec<u8>` and `decode_page_chunk(&[u8]) -> Result<WhiteboardPage, String>` with full round-trip fidelity (non-stroke fields exact, stroke coords within `<= 0.05 px`).
  - Implement deterministic `compute_content_hash(bytes: &[u8]) -> String` (hex SHA-256) for both page chunks and deduplicated assets.

- [x] **Task 2: Separate & content-address immutable assets (`crates/pdf-studio-core/src/whiteboard.rs` & `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)**
  - Audit `WhiteboardPage` / `ElementKind::Image` / PDF background page fields in `whiteboard.rs` for any inline base64/data-URL blobs.
  - Add optional `asset_hash: Option<String>` (SHA-256 hex) reference on image/PDF-backed elements and page PDF references, while keeping backward-compatible deserialization (`#[serde(default)]`) for existing inline `data_url` / `src` fields.
  - Add helper `extract_inline_assets(page: &mut WhiteboardPage) -> Vec<(String, Vec<u8>, String)>` (returns `(sha256_hex, raw_bytes, mime_type)`) that strips heavy binary payloads out of the page struct and replaces them with `asset_hash` references.
  - Ensure identical images/PDFs/templates imported across multiple pages produce the exact same `sha256_hex` and are stored only once.

- [x] **Task 3: Add IndexedDB chunked local storage & dirty-page queue (`crates/pdf-studio-web/src/storage.rs`)**
  - Create an IndexedDB database `pdf_studio_whiteboard_v2` with 4 object stores:
    1. `manifest` (key `"current"` -> `ChunkedNotebookManifest`)
    2. `pages` (key `page_id` -> gzipped `WBPG` bytes + `hash`)
    3. `assets` (key `sha256_hex` -> raw `Uint8Array` + `mime_type`)
    4. `sync_queue` (key `page_id` or `asset:<hash>` -> pending upload metadata)
  - Expose async helpers: `idb_save_manifest`, `idb_load_manifest`, `idb_save_page_chunk`, `idb_load_page_chunk`, `idb_save_asset`, `idb_load_asset`, `idb_enqueue_dirty`, `idb_take_dirty`.
  - Keep graceful fallback to existing `WHITEBOARD_STORAGE_KEY` if IndexedDB is unavailable (e.g., restricted private browsing).

- [ ] **Task 4: Implement incremental chunked Supabase sync (`crates/pdf-studio-web/src/supabase.rs`)**
  - Use existing `BUCKET` (`"workspace-files"`) and existing `flate2` gzip helpers under user-scoped paths:
    - `<uid>/wb_v2/manifest.json.gz`
    - `<uid>/wb_v2/pages/<page_id>.bin.gz`
    - `<uid>/wb_v2/assets/<sha256>.bin`
  - **Upload (`sync_whiteboard_chunks_to_cloud`):**
    1. Upload only missing/dirty assets first (skip if hash already recorded as uploaded or `HEAD`/exists).
    2. Upload ONLY pages in `dirty_page_ids` (each encoded with `encode_page_chunk` + gzipped -> ~2–10 KB).
    3. Upload updated `manifest.json.gz` (~1–5 KB) last (atomic commit point) and fire `notify_whiteboard_realtime(uid, manifest.updated_at)`.
  - **Download (`pull_whiteboard_chunks_from_cloud`):**
    1. Fetch `manifest.json.gz` first (1 tiny request).
    2. Diff remote `page_hashes` against local `page_hashes`; download ONLY pages whose hash differs (or are missing locally).
    3. Lazy-load `assets/<sha256>.bin` on demand when a page referencing that hash becomes active (and cache permanently in IndexedDB `assets` store).
    4. Merge per-page using existing LWW (`updated_at` / element-level LWW merge in `whiteboard.rs`) so two devices editing different pages never clobber each other.

- [ ] **Task 5: Wire dirty-page tracking & lazy asset hydration into Whiteboard UI (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)**
  - Track `dirty_page_ids: StoredValue<HashSet<String>>` whenever a stroke finishes, element edits/deletes, or page properties change (mark only the active `page_id` dirty — never mark all pages dirty).
  - Update `persist_notebook` (preserve pre-cloned `Arc` pattern in `persist_for_*` block before `view!`) to:
    1. Save only the dirty page chunk(s) + manifest to IndexedDB immediately (sub-millisecond, zero UI jank).
    2. Debounce cloud sync (e.g. ~800–1200 ms after pointer idle) and push only `dirty_page_ids` + new assets to Supabase.
  - On page switch / notebook open, hydrate referenced `asset_hash` blobs from IndexedDB first, falling back to Supabase Storage download once and caching locally.
  - On `online` browser event and on startup, flush any queued items from IndexedDB `sync_queue`.

- [ ] **Task 6: Backward-compatible migration from legacy `whiteboard_notebook_v1` & final verification**
  - On startup, if `wb_v2/manifest.json.gz` does not exist in IndexedDB or Supabase, check legacy `WHITEBOARD_STORAGE_KEY` (localStorage) and legacy cloud `CLOUD_NOTEBOOK_FILE_ID` (`whiteboard_notebook_v1`):
    - Automatically convert all pages via `extract_inline_assets` + `encode_page_chunk`, save to IndexedDB `v2`, and upload chunked `wb_v2/` without deleting legacy v1 immediately (safe rollback).
  - Run `cargo check --workspace` and WASM check (`RUSTFLAGS="-D warnings" cargo check --target wasm32-unknown-unknown -p pdf-studio-web`) to verify 0 warnings, 0 errors, and intact `Cargo.lock`.
  - Delete `TODO_CONTINUATION.md` once all tasks are `[x]` and verified.

---

## Key Edge Cases & Invariants to Preserve
- **Zero `-D warnings`:** CI runs WASM check with `-D warnings`. No unused imports, dead helper functions, or shadowed `web_sys::HtmlElement::style` calls.
- **Leptos 0.7 `Send` / `Arc` rules:** Use `RwSignal` / `StoredValue::new` / `StoredValue::new_local` properly; pre-clone `Arc` callbacks in `persist_for_*` before `view!`.
- **No `Cargo.lock` drift:** Avoid adding new crates unless necessary (remember `flate2` and `serde` are already in the workspace). If adding any crate (e.g. `sha2` if not already in workspace), update `Cargo.lock` cleanly so `--locked` deploys pass.
- **Crash/refresh safety:** Never upload `manifest.json.gz` before its referenced `pages/<id>.bin.gz` and `assets/<sha256>.bin` uploads succeed, so remote manifests never point to missing chunks.
- **Offline safety:** Local strokes must always persist to IndexedDB immediately even when offline or logged out; cloud sync only runs when authenticated + online.

## Changes & Status
- **Task 1 implemented, compilation pending:** `whiteboard_codec.rs` adds WBPG v2, gzip, SHA-256, manifest with trash refs and global page order. Cargo unavailable here; verify locked build and round trips in Rust environment. Quantization is not bit-exact.
- **Tasks 2–3 implemented, runtime verification pending:** Existing optional asset_id and cover_asset_id now carry SHA-256 on import (no duplicate model fields); legacy IDs resolved from byte cache on storage copies. PDF previews retain indexed wb-asset: refs. `storage/whiteboard_v2.rs` exposes scoped load_workspace/save_workspace, hydrate_page, binary asset helpers and revision-checked queue. Page and manifest writes are deliberately batched, not independent. Verify WASM bindings/Trunk and offline behavior with Rust available.
- [x] **5 — Local:** `tools/whiteboard/mod.rs` tracks dirty pages, serializes IndexedDB writes, hydrates active-page media and debounces cloud saves by 900 ms. Current cloud saves and offline retries still use v1.
- [x] **6 — Local:** `storage/whiteboard_v2.rs` restores scoped notebooks and migrates legacy local data without deleting the source.
- [ ] **4 — Next:** Implement transport in `supabase.rs`. Confirm the existing `workspaces/{uid}/` bucket prefix and access policies. Use `scope_for(Some(uid))` and `idb_take_dirty`; call `idb_ack_dirty` only for matching revisions after a successful v2 manifest commit. Never acknowledge v2 on v1 success.
- [ ] **5 — Remaining:** Connect v2 saves, startup/reconnect queue replay and missing-media downloads. Cache verified assets, address full-workspace cloning and retire the v1 retry marker after cutover.
- [ ] **6 — Remaining:** Migrate cloud v1 only on confirmed v2 absence, not network/auth errors. Recover missing legacy binaries before publishing. Verify offline reload, account switching, interrupted uploads, two-device merges and rollback.
- **Validation at handoff:** Only `git diff --check` and Rust delimiter checks passed for `05c1f58`. Cargo was unavailable; workspace/WASM compilation and runtime behavior remain unverified.
