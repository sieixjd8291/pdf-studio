# Plan: Shrink `Save Library Backup` (`.pdfstudio.zip`) Size

## Goal
Reduce the `54.8 MB` `.pdfstudio.zip` backup produced by `Save Library Backup` without breaking restore compatibility (`BackupManifestV2` + legacy v1 ZIP fallback).

## Root Causes Found
1. **Huge `deleted_pages` (Bin) serialized raw into `manifest.json`** (`crates/pdf-studio-web/src/tools/whiteboard/export.rs:756,899`):
   - Active `export_ws.pages` run `extract_inline_assets`, SHA-256 deduplication, and `encode_page_chunk_v3` (`WBPG\x03` + `add_file_deflated_fast`).
   - `export_ws.deleted_pages` bypasses all of that and is dumped directly into `manifest.json` as raw JSON — including full stroke point arrays and **raw inline base64 `data:` URLs** for trashed images/PDFs.
   - `export_folder_to_zip_bytes` and `export_notebook_to_zip_bytes` leave `deleted_pages` empty, so only `Save Library Backup` (`export_workspace_to_zip_bytes`) pays this bloat.
2. **All `assets/<sha256>.<ext>` entries use uncompressed `STORE`** (`export.rs:793,842`):
   - `zip.add_file(...)` never compresses `.pdf`, `.svg`, `.json`, `.txt`, or other compressible binaries.
3. **Rendered PDF page caches (`PdfDocument.pages` `wb:` / `data:` entries) exported alongside the source PDF** (`export.rs:819-823`):
   - Every cached rasterized page image referenced by `PdfDocument.pages` is bundled into `assets/` even when the source PDF `asset_id` is already included.
4. **Over-broad IDB hydration during export** (`crates/pdf-studio-web/src/storage/chunks.rs:225-268`):
   - `hydrate_workspace_pages_from_idb` iterates every `uid` in `CACHE` (plus `""`) and can pull stale/extra pages matching `allowed_books` (or everything if `allowed_books.is_empty()`).

## Already Working (No Regression Allowed)
- `pages/<id>.wbpg` already uses `encode_page_chunk_v3` + `zip.add_file_deflated_fast`.
- `manifest.json` already uses `zip.add_file_deflated_fast`.
- Active-page assets are already pruned to referenced IDs only and deduplicated by `compute_content_hash` (SHA-256) with `id_remap`.

## Task Checklist (Cheapest → Heaviest)
- [ ] **Task 1 — Exclude `Bin` (`deleted_pages`) from library backup by default** (`export.rs:778-908`, `notebook_library.rs:761-776`)
  - Default `export_workspace_to_zip_bytes` to `deleted_pages: Vec::new()` (add an optional `include_bin: bool` helper/parameter if a toggle is added later).
  - Restore compatibility: `BackupManifestV2.deleted_pages` already has `#[serde(default)]`, so empty/omitted `deleted_pages` restores cleanly.
- [ ] **Task 2 — Compress compressible `assets/` entries with DEFLATE** (`export.rs:790-796,840-844`)
  - Add a tiny helper `add_asset_to_zip(zip, path, ext, raw_bytes)` that uses `add_file_deflated_fast` for compressible extensions (`pdf`, `svg`, `json`, `txt`, `xml`, `csv`, `html`, `bin`) and `STORE` (`add_file`) for already-compressed formats (`png`, `jpg`, `jpeg`, `webp`, `gif`, `zip`).
  - Restore compatibility: ZIP reader already handles both `STORE` and `DEFLATE` entries.
- [ ] **Task 3 — Skip redundant rasterized `PdfDocument.pages` assets when source PDF `asset_id` is bundled** (`export.rs:807-824,862-876`)
  - Keep `asset_id` (original PDF) and `cover_asset_id` (thumbnail), skip bundling extra `wb:` / inline page-render images when `asset_id` is present and successfully fetched.
  - Keep page-render assets as fallback when `asset_id` is missing/unavailable.
- [ ] **Task 4 — Scope `hydrate_workspace_pages_from_idb` to avoid pulling stale pages** (`storage/chunks.rs:225-268`)
  - Only hydrate pages that are already in `ws.pages` (empty/older) rather than appending arbitrary extra pages from other `uid`s when exporting.
- [ ] **Task 5 — Verify & report backup breakdown**
  - Run `cargo check` (or delimiter + `git diff --check` if `cargo` unavailable).
  - Optional: surface compressed byte size in the save status toast in `notebook_library.rs`.

## Changes & Status
- Status: **Plan ready — awaiting approval before editing code.**
- Target files:
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs`
  - `crates/pdf-studio-web/src/storage/chunks.rs`
  - `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`
