# Whiteboard Upgrades Continuation

## Goal
Upgrade Whiteboard mode in PDF Studio (Pure Rust Leptos 0.7 CSR + Canvas 2D) using Excalidraw UX reference across 7 tasks while preserving existing tools, storage keys/tombstones, and deploy safety.

## Tasks
- [x] Task 1: Core types & serialization (`core/whiteboard.rs`: `EraserMode`, `WhiteboardTool::{Frame,Laser,BucketFill,Lasso}`, `ElementKind::{Frame,FileCard}`, `WhiteboardPage::is_draft`, Excalidraw JSON round-trip) + bottom-up helpers in `icons.rs`, `WB/geometry.rs`, `WB/renderer.rs`, `WB/export.rs`
- [ ] Task 2: Default Open Sidebar & Quick Drafts Toggle (`WB/mod.rs`, `WB/sidebar.rs`)
- [ ] Task 3: Move Grid/Snap to Menu & Add Excalidraw Toolbar / "More Tools" Dropdown (`WB/mod.rs`, `ui.rs`)
- [ ] Task 4: Lasso Selection, Laser Pointer (`K`), & Draw-to-Shape wiring (`WB/renderer.rs` `RenderOverlay`, `WB/mod.rs`)
- [ ] Task 5: Two-Mode Eraser (Stroke + Point/Precision split) & Drag Trail Animation wiring (`WB/renderer.rs`, `WB/mod.rs`)
- [ ] Task 6: Universal File & PDF Import, Drag-and-Drop, & `Ctrl+V` Paste (`WB/mod.rs` + existing browser PDF helpers)
- [ ] Task 7: Right-Click / Touch Long-Press Panning, Minimap, `.wb-*` CSS (`ui.rs`), & Consistency / `cargo check`

## Changes & Status
- Completed bottom-up core models, icons, geometry (lasso, draw-to-shape, point eraser split, Frame/FileCard hit-test), SVG export, and Canvas 2D rendering helpers.
- Next files to read & edit: `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs` (add Quick Drafts toggle) and `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (default open sidebar, toolbar/More tools, Grid/Snap in menu, interactions).
