# TODO_CONTINUATION

## Goal
Fix 7 bugs and UX issues in Notebook / Whiteboard mode (`crates/pdf-studio-web/src/tools/whiteboard/*`, `crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-web/src/pdf_interop.rs`) while preserving `localStorage` (`pdf-studio-whiteboard-notebook-v1`), Supabase (`whiteboard_notebook_v1`), tombstones, `#[serde(default)]`, and zero-warning deploy safety.

## Tasks
- [x] Task 1a: Inspect `pdf_interop.rs` and `whiteboard.rs`; add fast PDF page-count + bounded on-demand single-page rasterizer in `pdf_interop.rs`
- [x] Task 1b: Wire on-demand PDF page loading, `< 1 / N >` nav, visible `Extract Pages` button, and chunked extraction in `whiteboard/mod.rs` + `renderer.rs`
- [x] Task 2: Context-aware, deduplicated Properties Inspector in `whiteboard/mod.rs` (hide when Select + empty; tool/selection-specific sections)
- [ ] Task 3: Buttery-smooth canvas pan/drag (no signal cascades or serialization on pointermove, viewport culling in `renderer.rs`, rAF coalescing)
- [ ] Task 4: Selection-aware right-click context menu vs right-drag canvas pan in `whiteboard/mod.rs`
- [ ] Task 5: Eliminate post-stroke & post-erase lag (debounced persistence, blob-free `HistoryStack` snapshots in `history.rs`, freehand point decimation)
- [x] Task 6: Fix Pen cursor dot in `renderer.rs` / `mod.rs` (filled selected stroke color, scaled with brush width & zoom, remove crosshair/outer ring)
- [x] Task 7: Compact, accurately positioned inline text box (`TextEditState`) with snug dashed border and no resize/rotate handles while editing

## Changes & Status
- Verified Task 1a/1b already present on `v0/whiteboard-fixes` (`total_pages` in `whiteboard.rs`, bounded `LIVE_PDF_HANDLES`/`PDF_PAGE_CACHE` in `renderer.rs`, on-demand PDF page loading + floating `Extract Pages` toolbar in `mod.rs`).
- Completed Task 2: Removed duplicate unconditional Background/Stroke/Sloppiness/Arrow/Typography blocks and unused closure clones in `mod.rs`; hid Background for Pencil.
- Completed Task 6: Replaced Pen outer-ring/halo cursor in `renderer.rs` with a single filled circular dot colored with the active stroke color and scaled proportionally with brush width * zoom (`mod.rs`).
- Completed Task 7: Hid selection chrome/handles during active text edit (`renderer.rs`), made `TextEditState` compact and pixel-aligned with a snug dashed border (`mod.rs`, `crates/pdf-studio-xtask/src/resources/ui.rs`).
- Next turn: Implement Task 3 (buttery-smooth pan/drag + rAF coalescing), Task 4 (selection-aware right-click context menu vs right-drag pan), and Task 5 (debounced persistence, blob-free `HistoryStack` in `history.rs`, freehand point decimation). Target files: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-web/src/tools/whiteboard/history.rs`.
