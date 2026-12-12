# Whiteboard Upgrades Continuation

## Goal
Upgrade Whiteboard mode in PDF Studio (Pure Rust Leptos 0.7 CSR + Canvas 2D) using Excalidraw UX reference across 7 tasks while preserving existing tools, storage keys/tombstones, and deploy safety.

## Tasks
- [x] Task 1: Core types & serialization (`core/whiteboard.rs`: `EraserMode`, `WhiteboardTool::{Frame,Laser,BucketFill,Lasso}`, `ElementKind::{Frame,FileCard}`, `WhiteboardPage::is_draft`, Excalidraw JSON round-trip) + bottom-up helpers in `icons.rs`, `WB/geometry.rs`, `WB/renderer.rs`, `WB/export.rs`
- [x] Task 2: Default Open Sidebar & Quick Drafts Toggle (`WB/mod.rs`, `WB/sidebar.rs`)
- [x] Task 3: Move Grid/Snap to Menu & Add Excalidraw Toolbar / "More Tools" Dropdown (`WB/mod.rs`)
- [x] Task 4: Lasso Selection, Laser Pointer (`K`), Frame (`F`), Bucket Fill (`B`), & Draw-to-Shape wiring (`WB/renderer.rs` `RenderOverlay`, `WB/mod.rs`)
- [ ] Task 5: Two-Mode Eraser (Stroke + Point/Precision split) & Drag Trail Animation wiring (`WB/mod.rs`)
- [ ] Task 6: Universal File & PDF Import, Drag-and-Drop, & `Ctrl+V` Paste (`WB/mod.rs` + existing browser PDF helpers)
- [ ] Task 7: Right-Click / Touch Long-Press Panning, Minimap, `.wb-*` CSS (in `style/` or CSS file), & Consistency / `cargo check`

## Changes & Status
- Completed Tasks 1–4: Quick Drafts tab & CTA in `sidebar.rs`, moved Grid/Snap into Menu dropdown, added Excalidraw "More tools" dropdown (`Frame`, `Laser`, `Lasso`, `BucketFill`, `Draw-to-shape`), wired Lasso/Laser/BucketFill/Frame/Draw-to-Shape handlers and `RenderOverlay` (and removed duplicate helper block in `renderer.rs`).
- Next files to read & edit: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (Task 5 two-mode eraser & drag trail, Task 6 file/PDF drop & paste, Task 7 right-click/long-press pan & minimap) + whiteboard CSS file.
