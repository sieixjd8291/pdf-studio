## Goal
Execute all 7 Whiteboard tasks in PDF Studio (Pure Rust Leptos 0.7 CSR + Canvas 2D), preserving serde `#[serde(default)]`/`camelCase`, `HistoryStack` blob stripping, `normalize_hierarchy`, `merge_notebooks`, localStorage/Supabase sync, and zero-warning compilation.

## Tasks
- [x] Task 1: Zero-Lag, Pixel-Consistent Freehand Ink (`WB/mod.rs`, `WB/renderer.rs`, `WB/export.rs`)
- [x] Task 2: Pen Pressure Control + Brush Width in Pencil Inspector (`core/whiteboard.rs`, `WB/mod.rs`, `WB/renderer.rs`)
- [ ] Task 3: Icon-Only PDF Controls + Custom Page-Number Extraction Input (`WB/mod.rs`, `icons.rs`)
- [ ] Task 4: Excalidraw-Style Image Cropping (`core/whiteboard.rs`, `WB/mod.rs`, `WB/geometry.rs`, `WB/renderer.rs`, `WB/history.rs`, `WB/export.rs`)
- [ ] Task 5: Infinite-Canvas Performance Scaling (`WB/mod.rs`, `WB/renderer.rs`, `WB/geometry.rs`)
- [ ] Task 6: High-Resolution Crisp PDF & Image Quality + Jitter-Free Panning (`WB/renderer.rs`, `pdf_interop.rs`, `WB/mod.rs`)
- [ ] Task 7: Icon-Only Layers & Actions in Properties Inspector (`WB/mod.rs`, `icons.rs`)

## Changes & Status
- Completed Tasks 1 & 2: removed post-stroke RDP decimation so committed ink matches live preview 1:1; always snapshot clean scene cache on Pencil pointerdown; stabilized pressure ribbon normals; added `simulate_pressure` (`#[serde(default)]`) to `ElementStyle` and wired live preview, committed canvas, SVG export, and always-visible Pencil inspector toggle.
- Next files for Tasks 3 & 7: `crates/pdf-studio-web/src/icons.rs`, `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (PDF floating bar lines ~5438-5800, left PDF panel ~7265-7560, Layers/Actions ~7616-7710).
