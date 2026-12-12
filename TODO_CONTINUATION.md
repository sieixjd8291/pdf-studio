# TODO_CONTINUATION

## Goal
Fix 7 bugs and UX issues in Notebook / Whiteboard mode (`crates/pdf-studio-web/src/tools/whiteboard/*`, `crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-web/src/pdf_interop.rs`) while preserving `localStorage` (`pdf-studio-whiteboard-notebook-v1`), Supabase (`whiteboard_notebook_v1`), tombstones, `#[serde(default)]`, and zero-warning deploy safety.

## Tasks
- [ ] Task 1a: Inspect `pdf_interop.rs` and `whiteboard.rs`; add fast PDF page-count + bounded on-demand single-page rasterizer in `pdf_interop.rs`
- [ ] Task 1b: Wire on-demand PDF page loading, `< 1 / N >` nav, visible `Extract Pages` button, and chunked extraction in `whiteboard/mod.rs` + `renderer.rs`
- [ ] Task 2: Context-aware, deduplicated Properties Inspector in `whiteboard/mod.rs` (hide when Select + empty; tool/selection-specific sections)
- [ ] Task 3: Buttery-smooth canvas pan/drag (no signal cascades or serialization on pointermove, viewport culling in `renderer.rs`, rAF coalescing)
- [ ] Task 4: Selection-aware right-click context menu vs right-drag canvas pan in `whiteboard/mod.rs`
- [ ] Task 5: Eliminate post-stroke & post-erase lag (debounced persistence, blob-free `HistoryStack` snapshots in `history.rs`, freehand point decimation)
- [ ] Task 6: Fix Pen cursor dot in `renderer.rs` / `mod.rs` (filled selected stroke color, scaled with brush width & zoom, remove crosshair/outer ring)
- [ ] Task 7: Compact, accurately positioned inline text box (`TextEditState`) with snug dashed border and no resize/rotate handles while editing

## Changes & Status
- Inspected `crates/pdf-studio-web/src/pdf_interop.rs` (has `open_raster_pdf_file_document`, `render_pdf_page_for_import`, `cleanup_pdf_document`) and `crates/pdf-studio-core/src/whiteboard.rs` (`ElementKind::PdfDocument` at line 254 currently stores `pages: Vec<String>` without `total_pages` or on-demand handle/cache).
- Mapped all `PdfDocument` references:
  - `crates/pdf-studio-core/src/whiteboard.rs`: lines 254, 926, 1302
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs`: line 313
  - `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`: line 1142
  - `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`: lines 873, 933, 2226-2247, 6446-6605
- Next turn: Read `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` around lines 840-960 (PDF import) and lines 6435-6640 (PDF nav + Extract Pages UI) to implement Task 1a/1b cleanly.
