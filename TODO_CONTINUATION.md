## Goal
Reduce `pdf-studio-library.pdfstudio.zip` from 54.6 MB to a few MBs by eliminating heavy binary bloat and adding a **Notes-only Backup** option alongside Full Backup.

## Diagnosis (from `export.rs` & `storage/chunks.rs`)
1. **No raw IDB dump bug**: `export_workspace_to_zip_bytes` (`export.rs:790-925`) already clears `export_ws.deleted_pages` and only reads asset IDs referenced by `export_ws.pages`. It does **not** dump the whole IndexedDB `assets` or `pages` stores.
2. **Where the 54.6 MB actually comes from**:
   - **Source PDFs & FileCards**: `ElementKind::PdfDocument { asset_id }` and `ElementKind::FileCard { asset_id }` (`export.rs:816-830`) embed full PDF/binary blobs in `assets/<sha256>.pdf`; already-compressed PDFs barely shrink with DEFLATE.
   - **Rasterized PDF page fallbacks**: When `asset_id` is absent (`!has_source_pdf`, `export.rs:834-840`), every `wb:` rasterized page image is exported.
   - **High-DPI raster images & covers**: `ElementKind::Image` and `PdfDocument.cover_asset_id` are stored raw (and `STORE`d without recompression for PNG/JPEG).
   - **Inline `data:` URLs**: `extract_inline_assets(page)` (`export.rs:803-809`) extracts any remaining inline PNGs/covers directly into `assets/`.

## Task Checklist
- [ ] **Task 1 — Add `BackupOptions` / `include_heavy_pdfs: bool` to `export_workspace_to_zip_bytes`**: Keep existing full-backup behavior when `true`; when `false`, skip `PdfDocument.asset_id` (source PDFs), `FileCard` binaries, and rasterized `wb:` page caches while preserving strokes, annotations, page layout, and metadata.
- [ ] **Task 2 — Strict active-page filtering & asset size telemetry**: Double-check that only non-deleted `export_ws.pages` contribute assets and expose a lightweight per-category size breakdown (notes/strokes vs. images vs. PDFs) so users see why a backup is large.
- [ ] **Task 3 — Add "Notes-only Backup" menu option**: In `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`, offer **Save Notes-only Backup (fast, small)** alongside **Save Full Backup (includes PDFs)** and wire both to local download and connected Google Drive / OneDrive sync.

## Changes & Status
- **Status**: Diagnosis & plan complete (no code edited yet).
- **Inspected**: `crates/pdf-studio-web/src/tools/whiteboard/export.rs`, `crates/pdf-studio-web/src/storage/chunks.rs`.
- **Target files**:
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs`
  - `crates/pdf-studio-web/src/tools/whiteboard/notebook_library.rs`
