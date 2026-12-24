## Goal
Fix excessive Supabase cached egress (>5.5 GB), slow cloud sync, and low IndexedDB cache hit rate (~150 kB) using targeted delta-sync, proper caching, and cache hygiene.

## Root Causes Found
1. **Unconditional 2s poll (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs:2854-2864`)**: While visible and idle, the `else` branch calls `pull_interval(false)` every 2 seconds, triggering ~1,800 remote manifest pulls/hour per tab.
2. **Cache-busting `?t={now_ms()}` on all GETs (`crates/pdf-studio-web/src/supabase/chunks.rs:44-46`, `supabase.rs:958,1753`)**: Forces full origin/egress downloads even on immutable content-addressed `wb_v2/pages/{id}-{hash}.bin.gz` and `wb_v2/assets/{id}.bin`.
3. **Missing IndexedDB write-back (`crates/pdf-studio-web/src/supabase/chunks.rs:158-161`)**: `load()` fetches missing remote page chunks and unpacks them into memory without saving the bytes back to IndexedDB, so every reload/sync re-downloads all chunks.
4. **No HTTP `If-None-Match` / `304` handling (`crates/pdf-studio-web/src/supabase/chunks.rs:37-105`)**: `manifest.json.gz` is re-downloaded in full even when unchanged on the server.
5. **No Service Worker in repo**: No `*sw*` / `*service-worker*` file found; Cache Storage hygiene requires either an `activate` cleanup handler if a SW is registered elsewhere or a lightweight cleanup step.

## Task Checklist
- [ ] **Task 1 — Fix 2s unconditional polling (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)**: Remove the idle `else { pull_interval(false); }` from the 2s interval. Rely on Realtime notifications + `focus`/`visibilitychange`/`online` events + a conservative fallback poll (e.g. 60s–120s only when Realtime is disconnected or stale).
- [ ] **Task 2 — Stop cache-busting immutable objects (`crates/pdf-studio-web/src/supabase/chunks.rs`, `supabase.rs`)**: Only append `?t={now_ms()}` on mutable paths (`wb_v2/manifest.json.gz`, legacy `whiteboard_notebook_v1`). Remove `?t=` from content-addressed page chunks and `wb_v2/assets/{id}.bin`, and set `cache-control: public, max-age=31536000, immutable` on immutable chunk uploads.
- [ ] **Task 3 — Persist downloaded chunks to IndexedDB (`crates/pdf-studio-web/src/supabase/chunks.rs`)**: In `load()`, after fetching each missing page chunk, persist the compressed bytes into IndexedDB (matching `db::idb_load_page_chunk` key/store) so subsequent loads/syncs only fetch changed chunks.
- [ ] **Task 4 — ETag / `If-None-Match` skip check for manifests (`crates/pdf-studio-web/src/supabase/chunks.rs`, `supabase.rs`)**: Send `If-None-Match` on manifest GETs and treat HTTP `304` as `CloudNotebookFetch::NotModified`, avoiding repeated manifest downloads and skipping redundant `index(uid)` calls during upload when the manifest hasn't changed.
- [ ] **Task 5 — Cache hygiene (SW/Cache Storage cleanup)**: Add/verify an `activate` handler (or one-time `caches.keys()` cleanup on app boot if no SW is used) to delete old unused Cache Storage entries, ensuring only active/changed chunks are retained.

## Changes & Status
- **Status**: Plan created (`Plan first`). No source files edited yet.
- **Next**: Awaiting approval to execute Tasks 1–5 (bottom-up: `chunks.rs` / `supabase.rs` first, then `mod.rs`, then cache hygiene).
