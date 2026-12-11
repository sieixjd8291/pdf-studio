## Goal
Fix CamScanner mode performance & background execution for large documents (~60MB, 50+ pages):
1. Smooth, low-resource, non-blocking background PDF/document import (no main-thread lag, no RAM spikes, periodic PDF.js cache cleanup, yielding per page, safe across component unmount/tab switches).
2. Speedy, low-memory, non-blocking background export (incremental PDF streaming via `IncrementalPdfWriter`, yielding per page, safe across component unmount/tab switches, non-blocking UI).

## Checklist
- [x] Task 1: Optimize `crates/pdf-studio-web/src/browser/pdf.rs` for low-memory, fast large-PDF streaming import (periodic `doc.cleanup()` helper, immediate canvas/blob buffer release in `render_jpeg_for_import`, exposed via `pdf_interop::cleanup_pdf_document`).
- [ ] Task 2: Make CamScanner import in `crates/pdf-studio-web/src/tools/cam_scanner.rs` smooth, low-resource, and background-safe (adaptive resolution/batching for 50+ page docs, per-page yielding with `setTimeout(0)` / frame budget, periodic `cleanup_pdf_document`, unmount-safe signal updates via `try_set`/`try_update` so import keeps running in background).
- [ ] Task 3: Make CamScanner export in `crates/pdf-studio-web/src/tools/cam_scanner.rs` fast, low-memory, and background-safe (stream pages with `IncrementalPdfWriter` instead of buffering all JPEGs + full PDF simultaneously, non-blocking background execution, unmount-safe signal updates, per-page yielding).

## Changes & Status
- Branch: `v0/camscanner-bg-perf` (from `rust-branch`)
- Completed: Added `cleanup_document` / `cleanup_pdf_document` and tightened buffer drops in `crates/pdf-studio-web/src/browser/pdf.rs` & `crates/pdf-studio-web/src/pdf_interop.rs`.
- Next: Task 2 in `crates/pdf-studio-web/src/tools/cam_scanner.rs` (lines 690–720, 2280–2575).
