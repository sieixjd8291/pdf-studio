# TODO_CONTINUATION.md

## Goal
In the whiteboard-notebook section of PDF Studio (pure Rust/Leptos WASM):
1. Remove the small cloud sync button from the Notebook Library toolbar (next to the zip/backup icon).
2. Fix slow login and improper Supabase syncing by making initial pull/sync non-blocking, avoiding redundant manifest fetches, and preventing race/state overwrites.
3. Fix Google Drive and OneDrive OAuth2 PKCE UX to use direct same-tab redirect login + clean callback handling, with user-friendly `"Not configured"` disabled states when client IDs are unset.

## Task Checklist
- [ ] Task 1: Remove the small cloud button (`IconKind::Cloud`, lines 721–729) next to `FolderArchive` in `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`, and clean up any now-unused `sync_btn_cb` binding/prop.
- [ ] Task 2: Switch `start_pkce_connect()` in `crates/pdf-studio-web/src/cloud_storage.rs` (lines 283–297) from popup-first to direct same-tab redirect (`win.location().set_href(&auth_url)`). Replace developer-facing `VITE_*_CLIENT_ID` error strings with clean user-facing `"Not configured"` messages.
- [ ] Task 3: Update Google Drive / OneDrive buttons in `crates/pdf-studio-web/src/components/user_profile.rs` (lines 245–287) and `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs` (lines 835–870) to render a clean disabled `"Not configured"` state when `!is_provider_configured(provider)` instead of showing env var setup text. Ensure `try_complete_oauth_redirect()` runs reliably after redirect return (in `user_profile.rs` and/or app startup if the redirect lands on `/`).
- [ ] Task 4: Fix slow login & improper Supabase sync in `crates/pdf-studio-web/src/supabase/chunks.rs` (and verify callers in `crates/pdf-studio-web/src/supabase.rs` / `tools/whiteboard/mod.rs`):
  - Ensure login never blocks UI rendering on full `load()` chunk downloads; run initial pull asynchronously in the background after auth session is ready.
  - Reuse conditional manifest ETag checks and eliminate the redundant `index(uid)` + `index_conditional(uid)` round-trip inside `sync_whiteboard_chunks_to_cloud()`.
  - Guard against concurrent pulls/pushes racing and overwriting newer local state; persist manifest ETag across reloads when appropriate so unchanged workspaces skip chunk downloads.
- [ ] Task 5: Run targeted check (`cargo check --workspace` or syntax/delimiter check if `cargo` is unavailable), verify zero `-D warnings` issues (unused imports/vars), and remove `TODO_CONTINUATION.md` once all tasks are complete.

## Target Files
- `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`
- `crates/pdf-studio-web/src/cloud_storage.rs`
- `crates/pdf-studio-web/src/components/user_profile.rs`
- `crates/pdf-studio-web/src/supabase/chunks.rs`
- `crates/pdf-studio-web/src/supabase.rs` (caller verification during implementation)
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (caller verification during implementation)

## Changes & Status
- Planning complete. No code files edited yet. Waiting for user approval to implement.
