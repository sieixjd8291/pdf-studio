## Goal
Implement 4 whiteboard-notebook features & fixes in `crates/pdf-studio-web/src/tools/whiteboard/` and `crates/pdf-studio-core/src/whiteboard.rs`:
1. Download option for uploaded PDFs & Images (context menu + side panel Actions)
2. Replace "Export Notebook as PDF" with high-resolution "Export Canvas as PDF"
3. Fix freezing, stuttering & crashes during PDF/Canvas export (chunking, yielding, memory release, progress indicator)
4. Add Dual Page Creation Modes (Infinite Canvas vs. Traditional Notebook paged vertical document) with cross-device compatibility

## Task Checklist
- [x] Task 1: Add Download option for uploaded PDFs & Images in right-click/long-press context menu and selected element side panel Actions section (`mod.rs`).
- [ ] Task 2: Replace "Export Notebook as PDF" with high-resolution "Export Canvas as PDF" in main menu (`mod.rs`, `export.rs`), rendering full canvas bounding box at crisp high DPI/scale.
- [ ] Task 3: Fix freezing, stuttering & crashes during PDF/Canvas export (`export.rs`, `mod.rs`) — async chunked/yielded rendering, prompt temporary canvas/blob cleanup, non-blocking loading/progress UI.
- [ ] Task 4: Add Dual Page Creation Modes (`whiteboard.rs`, `sidebar.rs`, `renderer.rs`, `mod.rs`) — Infinite Canvas vs. Notebook Mode (horizontal-fit vertically stacked multi-page document, add pages, vertical scroll, unified mouse/touch/stylus/keyboard support).

## Changes & Status
- **Completed Task 1**: Added `DownloadableMedia`, `extract_downloadable_media`, `spawn_download_media` in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`; wired "Download" option into selection context menu and side panel Actions section for `PdfDocument` (original filename + PDF bytes) and `Image` (original asset bytes/MIME or data URL fallback).
- **Next**: Read `crates/pdf-studio-web/src/tools/whiteboard/export.rs` and `mod.rs` around line 9470–9510 to implement Task 2 & Task 3.
