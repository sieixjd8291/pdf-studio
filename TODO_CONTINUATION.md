# Whiteboard-Notebook Overhaul

## Goal
Fix SVG/PDF export quality, pen smoothing & pressure, custom brush size, text box & sticky note bugs, PDF import lag, Excalidraw-style pen mode & minimap/zoom/undo-redo layout, shape-only sloppiness/edges UI, theme-synced pure white/black canvas, and default-off grid & minimap.

## Tasks
- [x] Task 1: Core model & defaults (`crates/pdf-studio-core/src/whiteboard.rs`) — grid off by default (`default_grid_enabled() -> false`, `WhiteboardPage::new`).
- [x] Task 2: Pen smoothing, jitter fix, sticky card edit preserve & zero-lag rendering (`crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`) — streamline EMA + Chaikin smoothing, pressure-sensitive ribbon only when pressure varies, viewport culling, O(1) image cache key, fast PDF shadow, sticky note card stays visible while editing, 6144px proportional high-DPI export scaling.
- [x] Task 3: High-quality SVG & PDF export (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`) — faithful SVG freehand `<path>`/`<circle>` + arrow heads matching canvas, 3x high-DPI Q98 PDF export.
- [ ] Task 4: Text box creation bug & sticky note inline editing (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — show live text box on drag/click, keep sticky note card template visible while editing (transparent textarea over canvas card).
- [ ] Task 5: Zero-lag PDF/file import (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — optimize PDF import & pointer-move state updates to avoid lag with many PDFs.
- [ ] Task 6: UI revamp (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-web/src/icons.rs` if needed) — preset + custom brush size (slider + number), shape-only sloppiness/edges, pen pressure toggle (active in pen mode), Excalidraw pen mode icon beside lock (stylus auto-detect), zoom + undo/redo beside proper minimap icon, minimap off by default, theme-synced pure white/black canvas.

## Changes & Status
- Completed Tasks 1–3 (`whiteboard.rs`, `renderer.rs`, `export.rs`).
- Next turn: Read `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` and complete Tasks 4–6.
