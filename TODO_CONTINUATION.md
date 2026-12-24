## Goal
Add real in-app client-side OAuth2 PKCE Cloud Storage Linking for **Google Drive** and **OneDrive** (zero backend server required) inside the User Profile / Library Cloud Backup menu, keeping the local `.pdfstudio.zip` fallback when disconnected.

## Task Checklist
- [ ] **Task 1 — Env forwarding & config resolvers**: Forward `VITE_GOOGLE_CLIENT_ID` and `VITE_ONEDRIVE_CLIENT_ID` (with optional `NEXT_PUBLIC_*` / unprefixed fallbacks) in `crates/pdf-studio-xtask/src/main.rs` alongside `VITE_SUPABASE_URL`, and expose runtime/compile-time config resolvers in Rust (`crates/pdf-studio-web/src/cloud_storage.rs` or module).
- [ ] **Task 2 — OAuth2 PKCE flow & token persistence**: Implement client-side PKCE (`code_verifier` + SHA-256 `code_challenge` via Web Crypto / `sha2`, `state` CSRF check), popup/redirect connect + disconnect, token storage in `localStorage`, and expiry/refresh handling for:
  - Google Drive (`drive.appdata` / `drive.file` scope — upload/update/download backup bundle in Drive)
  - OneDrive (Microsoft Graph `Files.ReadWrite.AppFolder` / `Files.ReadWrite` — upload/update/download backup bundle in OneDrive)
- [ ] **Task 3 — Wire backup/restore bundle helpers**: Reuse `export_workspace_to_zip_bytes`, `import_workspace_from_zip_bytes`, and `merge_restored_backup` from `crates/pdf-studio-web/src/tools/whiteboard/export.rs` for uploading, updating (by file ID / appFolder path), and downloading the `.pdfstudio.zip` backup bundle.
- [ ] **Task 4 — User Profile & Library Cloud Menu UI**: Update `crates/pdf-studio-web/src/components/user_profile.rs` and `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs` with **Connect Google Drive**, **Connect OneDrive**, **Disconnect**, **Sync Backup Now**, and **Restore from Connected Cloud** buttons, inline status/error feedback, and local `.pdfstudio.zip` fallback when disconnected.

## Changes & Status
- **Status**: Plan ready (no code edited yet).
- **Inspected**: `AGENTS.md`, `crates/pdf-studio-xtask/src/main.rs`, `crates/pdf-studio-web/src/components/user_profile.rs`, `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`, `crates/pdf-studio-web/src/tools/whiteboard/export.rs`.
- **Target files**:
  - `crates/pdf-studio-xtask/src/main.rs`
  - `crates/pdf-studio-web/src/cloud_storage.rs` (new module for PKCE + Drive/OneDrive API calls)
  - `crates/pdf-studio-web/src/components/user_profile.rs`
  - `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs` (reuse existing zip export/import/merge helpers)
- **Edge cases to handle**:
  - Missing client IDs (disable connect button with setup hint instead of failing silently).
  - Popup blocked fallback to redirect flow; OAuth `state` mismatch / user cancellation.
  - Token expiration / 401 handling (prompt reconnect cleanly).
  - Dual-target `#[cfg(target_arch = "wasm32")]` safety and zero unused imports/warnings (`-D warnings`).
