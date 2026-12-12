## Goal
Fix and upgrade Whiteboard mode in PDF Studio (Leptos 0.7 CSR + Canvas 2D) to match Excalidraw UX across 10 tasks while preserving storage keys, `merge_notebooks`, `Cargo.toml`/`Cargo.lock`, and `-D warnings` safety.

## Tasks
- [x] Task 1: Fix Selection Bounding Box Misalignment (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`)
- [ ] Task 2: Interactive Multi-Page PDF Container + Extract Pages (`core/whiteboard.rs`, `renderer.rs`, `mod.rs`)
- [x] Task 3: Revamp Sidebar Search & Layout (`sidebar.rs`)
- [x] Task 4: Lasso Selection Live Candidate Preview & Multi-Select (`geometry.rs`, `renderer.rs`, `mod.rs`)
- [ ] Task 5: Excalidraw-Style Sticky Note (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `export.rs`, `mod.rs`)
- [ ] Task 6: Excalidraw Text Box Drag-Width Wrapping & Single-Line Toggle (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `mod.rs`)
- [x] Task 7: Excalidraw Pen / Stylus Mode (`mod.rs` — core auto-detect + touch-pan palm rejection; toolbar toggle pill in Task 10 pass)
- [ ] Task 8: Fix Frame Tool Behavior (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `export.rs`, `mod.rs`)
- [x] Task 9: Pure Black / Pure White Theme-Synced Canvas Background (`renderer.rs`, `export.rs`, `mod.rs`)
- [ ] Task 10: Compact Zoom Bar, Zoom Menu Actions & Icon-Only Minimap Button (`mod.rs`)

## Changes & Status
- Completed Turn 1:
  - `crates/pdf-studio-core/src/whiteboard.rs`: Fixed `WhiteboardElement::bounds()` for `Line`, `Arrow` (curved midpoint), `Freehand`, and normalized shapes.
  - `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`: Updated `normalize_element_bounds`, added `rotated_aabb` & `fit_camera_to_bounds`, fixed `selection_bounds` and `apply_resize_to_element`.
  - `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`: Fixed `draw_selection_chrome` for rotated/multi-selected elements; pure `#ffffff`/`#000000` default background.
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs`: Pure `#ffffff`/`#000000` default SVG export background.
  - `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`: Revamped search input with inside search icon & clear button.
- Completed Turn 2:
  - `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`: Added `lasso_candidates` to `RenderOverlay` and live dashed candidate bounding-box highlights during Lasso drag.
  - `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`: Upgraded `DragAction::Lasso` for Shift additive multi-select, group expansion, live candidate preview, and auto-switch to Select on release; added `pen_mode` auto-detection on stylus input with single-touch pan; added Pure Black preset to `CANVAS_BG_SWATCHES`.
- Next files for Turn 3: `crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-web/src/tools/whiteboard/export.rs`, `geometry.rs`, `renderer.rs`, `mod.rs` (model + renderer + export + UI for Tasks 2, 5, 6, 8, 10 + Pen Mode toolbar pill).
