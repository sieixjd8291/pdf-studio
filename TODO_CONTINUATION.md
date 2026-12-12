## Goal
Execute all 7 Whiteboard tasks in PDF Studio (Pure Rust Leptos 0.7 CSR + Canvas 2D), preserving serde `#[serde(default)]`/`camelCase`, `HistoryStack` blob stripping, `normalize_hierarchy`, `merge_notebooks`, localStorage/Supabase sync, and zero-warning compilation.

## Tasks
- [x] Task 1: Zero-Lag, Pixel-Consistent Freehand Ink (`WB/mod.rs`, `WB/renderer.rs`, `WB/export.rs`)
- [x] Task 2: Pen Pressure Control + Brush Width in Pencil Inspector (`core/whiteboard.rs`, `WB/mod.rs`, `WB/renderer.rs`)
- [x] Task 3: Icon-Only PDF Controls + Custom Page-Number Extraction Input (`WB/mod.rs`, `icons.rs`)
- [ ] Task 4: Excalidraw-Style Image Cropping (`core/whiteboard.rs`, `WB/mod.rs`, `WB/geometry.rs`, `WB/renderer.rs`, `WB/history.rs`, `WB/export.rs`)
- [x] Task 5: Infinite-Canvas Performance Scaling (`WB/mod.rs`, `WB/renderer.rs`, `WB/geometry.rs`)
- [x] Task 6: High-Resolution Crisp PDF & Image Quality + Jitter-Free Panning (`WB/renderer.rs`, `pdf_interop.rs`, `WB/mod.rs`)
- [x] Task 7: Icon-Only Layers & Actions in Properties Inspector (`WB/mod.rs`, `icons.rs`)

## Changes & Status
- Completed Tasks 1 & 2: removed post-stroke RDP decimation so committed ink matches live preview 1:1; always snapshot clean scene cache on Pencil pointerdown; stabilized pressure ribbon normals; added `simulate_pressure` (`#[serde(default)]`) to `ElementStyle` and wired live preview, committed canvas, SVG export, and always-visible Pencil inspector toggle.
- Completed Tasks 3 & 7 (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`): converted floating PDF card bar and left PDF inspector controls (prev/next/extract current/extract pages) to icon-only SVG buttons with tooltips/`aria-label`; added `pdf_extract_spec` input + `parse_pdf_page_spec` range parser (`1,3-5`, blank = all up to 24); converted Layers, Align, and Actions in Properties Inspector to icon-only SVG buttons.
- Completed Tasks 5 & 6 (`WB/geometry.rs`, `WB/renderer.rs`, `WB/mod.rs`): O(N) zero-allocation `hit_test_page` with fast unrotated AABB reject; cull-first before z-sorting + unrotated AABB fast-path + sub-pixel LOD skip in `render_page_to_canvas`; enabled `imageSmoothingEnabled = true` + `imageSmoothingQuality = "high"` and device-pixel-snapped camera translation for jitter-free panning; upgraded PDF page rasterization to `2.0` scale / `1800px` max edge / `0.88` JPEG quality.
- Next (final) task — Task 4 (Excalidraw-Style Image Cropping): `crates/pdf-studio-core/src/whiteboard.rs` (`ImageCrop` + `#[serde(default)] crop: Option<ImageCrop>` on `ElementKind::Image`), `WB/history.rs`, `WB/renderer.rs` (9-arg `drawImage` + crop overlay), `WB/export.rs`, `WB/mod.rs` (double-click / Crop button + drag handles + Reset Crop).
