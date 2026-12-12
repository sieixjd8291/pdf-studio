## Goal
Fix and upgrade Whiteboard mode in PDF Studio (Leptos 0.7 CSR + Canvas 2D) to match Excalidraw UX across 10 tasks while preserving storage keys, `merge_notebooks`, `Cargo.toml`/`Cargo.lock`, and `-D warnings` safety.

## Tasks
- [x] Task 1: Fix Selection Bounding Box Misalignment (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`)
- [ ] Task 2: Interactive Multi-Page PDF Container + Extract Pages (`core/whiteboard.rs`, `renderer.rs`, `mod.rs`)
- [x] Task 3: Revamp Sidebar Search & Layout (`sidebar.rs`)
- [ ] Task 4: Lasso Selection Live Candidate Preview & Multi-Select (`geometry.rs`, `renderer.rs`, `mod.rs`)
- [ ] Task 5: Excalidraw-Style Sticky Note (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `export.rs`, `mod.rs`)
- [ ] Task 6: Excalidraw Text Box Drag-Width Wrapping & Single-Line Toggle (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `mod.rs`)
- [ ] Task 7: Excalidraw Pen / Stylus Mode (`geometry.rs`, `mod.rs`)
- [ ] Task 8: Fix Frame Tool Behavior (`core/whiteboard.rs`, `geometry.rs`, `renderer.rs`, `export.rs`, `mod.rs`)
- [ ] Task 9: Pure Black / Pure White Theme-Synced Canvas Background (`renderer.rs` & `export.rs` done; verify `mod.rs` presets/theme sync)
- [ ] Task 10: Compact Zoom Bar, Zoom Menu Actions & Icon-Only Minimap Button (`icons.rs`, `mod.rs`)

## Changes & Status
- Completed Turn 1:
  - `crates/pdf-studio-core/src/whiteboard.rs`: Fixed `WhiteboardElement::bounds()` to compute exact visual bounds from `points` for `Line`, `Arrow` (including curved midpoint), and `Freehand`, and normalized `min/max` for all shapes.
  - `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`: Updated `normalize_element_bounds` for point-based elements, added `rotated_aabb` & `fit_camera_to_bounds`, fixed `selection_bounds` and `apply_resize_to_element` for negative/point-based/rotated bounds.
  - `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs`: Fixed `draw_selection_chrome` for rotated/multi-selected elements with per-element selection outlines; switched default canvas & export background to pure `#ffffff` / `#000000`.
  - `crates/pdf-studio-web/src/tools/whiteboard/export.rs`: Switched default SVG export background to pure `#ffffff` / `#000000`.
  - `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`: Replaced broken search box with unified flex input, inside `IconKind::Search`, and clear (`IconKind::X`) button.
- Next files for Turn 2: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (read & wire Tasks 2, 4, 5, 6, 7, 8, 9, 10 alongside core/geometry/renderer/export model additions).
