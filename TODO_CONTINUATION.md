## Goal
Complete 6 Whiteboard tasks in PDF Studio (`rust-branch`, Leptos 0.7 CSR + Canvas 2D + `.wb-*` CSS in `crates/pdf-studio-xtask/src/resources/ui.rs`).

## Tasks
- [x] Task 1: Fix missing images & files in `.excalidraw` / JSON exports (`core/whiteboard.rs`, `WB/export.rs`)
- [ ] Task 2: Revamp sidebar search/layout & fix tab bounce-back glitch (`WB/sidebar.rs`, `WB/mod.rs`, `xtask/resources/ui.rs`)
- [ ] Task 3: Fix scribble-to-erase false positives & missed real scribbles (`WB/geometry.rs` done; verify `WB/mod.rs` + `WB/history.rs`)
- [ ] Task 4: Robust palm rejection for two-finger tap Undo on stylus tablets/phones (`WB/mod.rs`)
- [ ] Task 5: 900ms "Hold to Create Shapes & Lines" (`WB/mod.rs`, `WB/geometry.rs`)
- [ ] Task 6: Convert "Quick Notes" into unorganized quick-write canvas pages (`core/whiteboard.rs` done; wire `WB/sidebar.rs` + `WB/mod.rs`)

## Changes & Status
- Done:
  - `crates/pdf-studio-core/src/whiteboard.rs`: Populated Excalidraw top-level `files` map + `fileId`/`status: "saved"`/`scale` for `Image` and `PdfDocument` in `export_page_to_excalidraw_json`; resolved `files[fileId].dataURL` + `customData.pdfStudio` fallbacks on `import_notebook_or_excalidraw_json`; added `#[serde(default)] pub is_quick_note: bool` and `WhiteboardPage::new_quick_note` preserved in `normalize_hierarchy` and `merge_notebooks`.
  - `crates/pdf-studio-web/src/tools/whiteboard/geometry.rs`: Upgraded `is_scribble_erase_gesture` with dominant-axis oscillation hysteresis (`>= 4` reversals, `avg_swing >= 0.42 * u_span`), `path_len / diag >= 3.5`, and `>= 4` sharp reversals (`>= ~125°`, allowing 1-chord rounded U-turn); upgraded `find_scribble_erase_targets` to direct 2D segment intersection with target drawing outlines (or interior when filled).
- Next:
  - Read `WB/sidebar.rs` (lines 930-1729), `xtask/resources/ui.rs` (`.wb-sidebar*` / `.wb-search*`), and `WB/mod.rs` (scribble-erase commit, two-finger tap Undo, hold-to-shape timer, NotebookSidebar mounting).
  - Complete Tasks 2, 3 (`mod.rs`/`history.rs`), 4, 5, and 6 (`sidebar.rs`/`mod.rs`).
