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
- Created `TODO_CONTINUATION.md`.
- Verified `app.rs` mounts `<WhiteboardView />` for `AppMode::Whiteboard`; `whiteboard/mod.rs` uses Tailwind utility classes (`relative flex-1 w-full ...`) whereas `app.rs` uses custom CSS (`app-main`), so CSS/styling and mount behavior are the first things to check in Task 1.
- Next files: root `index.html`, `crates/pdf-studio-web/src/styles/` (or CSS files), `crates/pdf-studio-web/src/tools/whiteboard/storage.rs`, `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`.
