# TODO Continuation — Universal Cloud Backup (Drive / OneDrive / Files)

## Goal
Add a zero-OAuth "Cloud Backup (Drive / OneDrive / Files)" Save & Restore flow for notebooks and whiteboards, building on the existing `export.rs` ZIP/WBPG v3 bundle helpers and IndexedDB v2 chunk storage (`storage/chunks.rs`).

## Existing Building Blocks (Confirmed)
- `crates/pdf-studio-core/src/whiteboard_codec.rs` — `encode_page_chunk_v3`, `decode_page_chunk`, `compute_content_hash`, `is_hash`, `gzip`/`inflate`.
- `crates/pdf-studio-web/src/storage/chunks.rs` — IndexedDB `pdf_studio_whiteboard_v2` stores: `manifest`, `pages`, `assets`, `sync_queue`.
- `crates/pdf-studio-web/src/tools/whiteboard/export.rs` — existing `export_notebook_to_zip_bytes`, `export_workspace_to_zip_bytes`, `export_folder_to_zip_bytes`, `import_workspace_from_zip_bytes`, `merge_imported_workspace`, `trigger_download_bytes`.
- `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs` — Notebook Library UI & existing import/export triggers.

## Task Checklist (Cheapest → Heaviest)
- [ ] **Task 1 — Backup share/save transport helper** (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`)
  - Add a `save_backup_bytes(bytes, mime, filename)` helper with graceful fallback chain:
    1. Web Share API (`navigator.canShare({ files })` + `navigator.share`) on mobile/supported browsers so users can pick Google Drive, OneDrive, iCloud, or Files directly.
    2. File System Access API (`window.showSaveFilePicker`) on desktop Chromium for direct save to synced Drive/OneDrive folders.
    3. Fallback to existing `trigger_download_bytes`.
  - Keep filename sanitized with `.pdfstudio.zip` (library/multi-notebook) or `.wbpg` / `.pdfstudio.zip` (single notebook) extensions.
- [ ] **Task 2 — Strict backup validation & safe merge** (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`)
  - Validate imported `.pdfstudio.zip` / `.wbpg` bundles before touching state/IndexedDB: schema/manifest presence, chunk decode integrity, content hash checks (`is_hash` / `compute_content_hash`), and clear user-facing error messages on corrupt/unsupported files.
  - Ensure `merge_imported_workspace` never overwrites or duplicates existing notebooks/pages (dedupe by ID or remap conflicting IDs with `" (Restored)"` suffix as appropriate) and preserves assets.
- [ ] **Task 3 — IndexedDB restore persistence** (`crates/pdf-studio-web/src/storage/chunks.rs` + caller in `notebook_library.rs`)
  - Persist restored notebooks, pages, and assets into IndexedDB v2 (`manifest`, `pages`, `assets`) and enqueue sync if applicable.
  - Return a concise summary (e.g., restored notebook count, page count, skipped duplicates) for toast/banner feedback.
- [ ] **Task 4 — Notebook Library "Cloud Backup / Restore" UI** (`crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`)
  - Add "Save Backup to Cloud / Files" action for:
    - Single selected notebook (card/menu action).
    - Full library backup (header/menu action).
  - Add matching "Restore from Backup" file input (`accept=".zip,.wbpg,.json"`) in the Notebook Library header/menu.
  - Wire existing `persist_notebook` callback conventions (pre-clone `Arc` before `view!` closures to avoid `E0382`).
  - Surface clear success/error/unsupported-file feedback without leaving dialogs stuck on cancel (`AbortError` from file picker / share sheet is silent, not an error).

## Edge Cases & Guardrails
- User cancelling `showSaveFilePicker` or `navigator.share` (`AbortError`) must not show an error toast.
- Zero OAuth / server changes; pure client-side WASM.
- Dual-target safe (`#[cfg(target_arch = "wasm32")]` for browser APIs, no unused imports/vars, keep `Cargo.lock` untouched).
- Preserve existing v1 JSON import and legacy `storage.rs` compatibility.
