## Goal
Implement 4 whiteboard-notebook features & fixes in `crates/pdf-studio-web/src/tools/whiteboard/` and `crates/pdf-studio-core/src/whiteboard.rs`:
1. Download option for uploaded PDFs & Images (context menu + side panel Actions)
2. Replace "Export Notebook as PDF" with high-resolution "Export Canvas as PDF"
3. Fix freezing, stuttering & crashes during PDF/Canvas export (chunking, yielding, memory release, progress indicator)
4. Add Dual Page Creation Modes (Infinite Canvas vs. Traditional Notebook paged vertical document) with cross-device compatibility

## Task Checklist
- [x] Task 1: Add Download option for uploaded PDFs & Images in right-click/long-press context menu and selected element side panel Actions section (`mod.rs`).
- [x] Task 2: Replace "Export Notebook as PDF" with high-resolution "Export Canvas as PDF" in main menu (`mod.rs`, `export.rs`, `renderer.rs`), rendering full canvas bounding box at crisp 3x (~288 DPI) with accurate PDF point dimensions and automatic multi-page tiling for huge canvases.
- [x] Task 3: Fix freezing, stuttering & crashes during PDF/Canvas export (`export.rs`, `renderer.rs`, `mod.rs`) — hardware-accelerated browser JPEG encoding (eliminates 64MB WASM RGBA copies & main-thread CPU JPEG encode), async UI yields between tiles, safe 16M pixel area cap, prompt canvas memory release (`set_width(0); set_height(0)`), and non-blocking `ctx_toast` progress indicator.
- [ ] Task 4: Add Dual Page Creation Modes (`whiteboard.rs`, `sidebar.rs`, `renderer.rs`, `mod.rs`) — Infinite Canvas vs. Notebook Mode (horizontal-fit vertically stacked multi-page document, add pages, vertical scroll, unified mouse/touch/stylus/keyboard support).

## Changes & Status
- **Completed Task 1, Task 2, Task 3**.
- **Next**: Read `crates/pdf-studio-core/src/whiteboard.rs` (`WhiteboardPage`), `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs` (page creation UI), and `renderer.rs`/`mod.rs` camera & wheel/touch scroll to implement Task 4 (Dual Page Creation Modes: Infinite Canvas vs. Notebook Mode).
