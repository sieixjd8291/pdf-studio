# TODO_CONTINUATION

## Goal
Complete all 6 Whiteboard tasks in PDF Studio (`rust-branch`, Rust Leptos 0.7 CSR + Canvas 2D + `.wb-*` CSS) cleanly, deploy-safely, and with zero warnings.

## Tasks
- [x] Task 1 (Core & Data): Add Recycle Bin (`deleted_pages`/`DeletedPageRecord`), Quick Notes (`quick_notes`/`QuickNoteRecord`), `normalize_hierarchy` draft migration (`is_draft` -> default notebook), and merge/tombstone support in `crates/pdf-studio-core/src/whiteboard.rs`.
- [x] Task 2 (Export/Import): Add ZIP export/import (`<Folder>/<Notebook>/<Page>`) & `.excalidraw`/`.json` item/workspace helpers in `crates/pdf-studio-web/src/tools/whiteboard/export.rs`.
- [ ] Task 3 (Sidebar Revamp + Undo + Recycle Bin + Quick Notes + Import/Export): Revamp `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs` (remove clutter & Quick Drafts, add 10s Undo banner, Recycle Bin view, Quick Notes section, unified Import/Export menu) and any needed icons in `crates/pdf-studio-web/src/icons.rs`.
- [ ] Task 4 (Mod.rs): Remove JSON/`.excalidraw` load/download from top-right Menu, add strict 2-second post-press tool tooltip pill, and wire updated sidebar props in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`.
- [ ] Task 5 (CSS): Add compact explorer, Undo toast, Recycle Bin, Quick Notes, and GPU-friendly fluid `.wb-*` animations (`prefers-reduced-motion`) in `crates/pdf-studio-xtask/src/resources/ui.rs`.

## Changes & Status
- Completed Task 1 (`crates/pdf-studio-core/src/whiteboard.rs`): Added `DeletedPageRecord`, `QuickNoteRecord`, `NotebookWorkspace::{deleted_pages, quick_notes}`, LWW merge + tombstone support in `merge_notebooks`, legacy `is_draft` migration in `normalize_hierarchy`, non-draft `ensure_active_page_mut`, and fixed empty `ws.pages[0]` panic in `import_excalidraw_json`.
- Completed Task 2 (`crates/pdf-studio-web/src/tools/whiteboard/export.rs`): Added `export_folder_to_zip_bytes`, `export_notebook_to_zip_bytes`, `export_notebook_to_json`, `import_whiteboard_json`, pure-Rust PKZIP `STORE` reader `import_workspace_from_zip_bytes`, and `merge_imported_workspace`.
- Next files: `crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`, `crates/pdf-studio-web/src/icons.rs`, `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-xtask/src/resources/ui.rs`.
