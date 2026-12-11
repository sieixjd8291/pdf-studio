## Goal
Add a Pure-Rust Excalidraw-first + tldraw-ergonomic **Notebook / Infinite Whiteboard** workflow to PDF Studio (`rust-branch`, Leptos 0.7 CSR + Axum 0.8, zero npm/Node, zero-warning `RUSTFLAGS="-D warnings"` locked Vercel build) with clean extension hooks for future add-ons.

## Tasks (Bottom-Up, Build-Safe)
- [x] Task 1a: Inspect `crates/pdf-studio-core/src/{lib,types}.rs` and `crates/pdf-studio-web/src/app.rs`, create continuation plan.
- [ ] Task 1b: Add serializable Notebook/Whiteboard domain models (`crates/pdf-studio-core/src/whiteboard.rs`: versioned `NotebookWorkspace`, `WhiteboardPage`, `WhiteboardElement`, `ElementKind` + `Custom(CustomElementPayload)` extension hook, `CameraState`, `ElementStyle`, `ArrowRouting`, `FillStyle`, `StrokeStyle`, `TextAlign`, `FontFamily`, LWW merge helper, Excalidraw-compatible JSON import/export) and export from `crates/pdf-studio-core/src/lib.rs`.
- [ ] Task 1c: Inspect `crates/pdf-studio-web/src/{browser/mod.rs,storage.rs,supabase.rs}` to design Canvas 2D / DPR / SVG / PNG / PDF interop helpers and isolated local + cloud board persistence.
- [ ] Task 2a: Add Pure-Rust Canvas 2D + DPR + image/SVG/PNG helper bindings in `crates/pdf-studio-web/src/browser/mod.rs` (using `#[wasm_bindgen(inline_js)]` so `Cargo.toml`/`Cargo.lock` stay unchanged).
- [ ] Task 2b: Implement whiteboard core engine (`crates/pdf-studio-web/src/tools/whiteboard/state.rs`, `geometry.rs`, `history.rs`) — camera pan/zoom/fit/grid-snap, hit-testing, 8-handle resize, rotation, marquee/shift multi-select, undo/redo, clipboard/duplicate, z-order, group/ungroup, lock/unlock, and tool/element extension traits.
- [ ] Task 2c: Implement Pure-Rust Canvas 2D renderer (`crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`) — DPR-aware dirty-redraw, rough/hand-drawn vs clean geometry, solid/hachure/cross-hatch fills, dashed/dotted strokes, straight/curved/elbow arrows with arrowheads, smooth freehand pencil, text, images, selection/rotation handles, grid, and light/dark board theme sync.
- [ ] Task 2d: Implement SVG + PNG + PDF export (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`, integrating `pdf-studio-export`) and Excalidraw/native JSON save/load.
- [ ] Task 2e: Implement Leptos 0.7 Whiteboard UI (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`) — floating Excalidraw-style top tool dock (`V,H,R,D,O,A,L,P,T,Image,E`), left properties panel, tldraw-style bottom/top page switcher, inline canvas text editor, zoom/grid/undo/export controls, input-focus shortcut guards, and `.try_set`/`.try_update`/`.try_get_untracked` async safety.
- [ ] Task 3a: Add `AppMode::Whiteboard` / `ToolMode::Whiteboard` in `crates/pdf-studio-core/src/types.rs` and wire into `icons.rs`, `theme.rs`, `header.rs`, `dashboard.rs`, `app.rs`, and `tools/mod.rs`.
- [ ] Task 3b: Wire isolated local (`storage.rs`) and cloud (`supabase.rs`) persistence for `NotebookWorkspace` (compatible with existing revision/tombstone sync).
- [ ] Task 3c: Run `RUSTFLAGS="-D warnings" cargo check --workspace` (and `wasm32` check if available), fix any warnings/errors, commit on a feature branch, and clean up `TODO_CONTINUATION.md`.

## Changes & Status
- Inspected `crates/pdf-studio-core/src/lib.rs`, `crates/pdf-studio-core/src/types.rs`, and `crates/pdf-studio-web/src/app.rs`.
- No code modified yet; workspace remains build-safe.
- Next files: create `crates/pdf-studio-core/src/whiteboard.rs` and expose `pub mod whiteboard;` in `crates/pdf-studio-core/src/lib.rs`.
