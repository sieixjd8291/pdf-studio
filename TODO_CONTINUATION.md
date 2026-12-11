# Whiteboard & Notebook Continuation Plan

## Goal
1. Fix the blank screen when opening Whiteboard & Notebook from Dashboard.
2. Make it **Notebook-first** (LaTeX Studio-style folders + rearrangeable files where each file is an infinite whiteboard canvas).
3. Implement full **Excalidraw-parity** (`github.com/excalidraw/excalidraw`) toolbar, tooltips, keyboard shortcuts, and all settings/properties.
4. Make brushes, freehand strokes, pan/zoom, and drawing ultra-smooth and accurate across mouse, touch, and stylus devices.

## Tasks
- [ ] **Task 1 — Diagnose & fix blank Whiteboard screen**: Inspect root `index.html` / CSS setup (`crates/pdf-studio-web` CSS vs Tailwind classes in `whiteboard/mod.rs`) and `dashboard.rs` / `load_local_notebook()` to fix why clicking Whiteboard renders blank below header.
- [ ] **Task 2 — Reference check (Excalidraw + LaTeX Studio tree)**: Inspect `github.com/excalidraw/excalidraw` tool/tooltip/settings inventory and existing LaTeX Studio folder/file tree in `crates/pdf-studio-core/src/workspace.rs` & `crates/pdf-studio-web/src/tools/latex_studio.rs`.
- [ ] **Task 3 — Notebook folder & file tree data model**: Extend `crates/pdf-studio-core/src/whiteboard.rs` (+ storage/cloud sync in `crates/pdf-studio-web/src/tools/whiteboard/storage.rs` & `supabase.rs`) with folders, nested file arrangement, rename/move/reorder/delete, where each file opens its own infinite canvas.
- [ ] **Task 4 — Notebook Explorer Sidebar UI**: Add LaTeX Studio-style collapsible folder/file sidebar to `crates/pdf-studio-web/src/tools/whiteboard/` (create folder, create whiteboard file, rename, move/arrange, delete, search, active file indicator).
- [ ] **Task 5 — Excalidraw-parity toolbar, tooltips & all settings**: Implement complete Excalidraw tools, rich tooltips with shortcuts, lock-tool toggle, full properties panel (stroke, background, fill style, stroke width, stroke style, sloppiness, edges, arrowheads, arrow routing, font family/size/align, opacity, layers, align, group, lock, duplicate, delete) and canvas settings menu (canvas bg, grid, snap, zen mode, view mode, import/export `.excalidraw`/PNG/SVG).
- [ ] **Task 6 — Ultra-smooth cross-device brush & canvas engine**: Upgrade `renderer.rs` & pointer pipeline with `getCoalescedEvents()`, pressure/velocity variable-width smooth freehand strokes (Catmull-Rom/quadratic outline), multi-touch pinch-zoom & two-finger pan, and stylus/touch palm rejection.
- [ ] **Task 7 — Verify & push**: Run `cargo check --locked --target wasm32-unknown-unknown` with `RUSTFLAGS='-D warnings'`, commit, push to `feat/whiteboard-notebook`, and clean up `TODO_CONTINUATION.md`.

## Changes & Status
- **Root cause of blank Whiteboard screen CONFIRMED**: `vercel-build.sh` runs `pdf-studio-xtask build-web` without `--rebuild-css`, so Vercel serves the frozen `crates/pdf-studio-xtask/src/resources/tailwind.rs` snapshot. `whiteboard/mod.rs` used Tailwind classes missing from that snapshot (`top-3`, `bottom-3`, `w-56`, `bg-white/95`, etc.), while `w-full h-full` existed on `<canvas>` — causing `<canvas>` to fill 100% of `.app-main` and push all toolbars below the fold where `.app-main { overflow: hidden }` clipped them completely out of view.
- **Fix strategy**: Style Notebook + Whiteboard with dedicated semantic CSS classes in `crates/pdf-studio-xtask/src/resources/ui.rs` (matching `latex_studio.rs` and every other tool in the app, always emitted on Vercel builds) and remove reliance on uncompiled Tailwind classes.
- Next files: `crates/pdf-studio-xtask/src/resources/ui.rs`, `crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-core/src/workspace.rs`, and `github.com/excalidraw/excalidraw` reference.
