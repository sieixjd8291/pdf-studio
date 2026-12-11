## Goal
Upgrade PDF Studio Whiteboard Mode (`rust-branch`, Pure Rust Leptos 0.7 CSR + Canvas 2D) to match Excalidraw UX, fix toolbar/inspector layout & icons, upgrade hierarchy to Folders -> Notebooks -> Pages, add Google Drive sync, and add Excalidraw fonts + subtle GPU-light motions.

## Tasks
- [x] Task 2 (1st): Fix Post-Draw Selection Behavior in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (Pencil stays active & never auto-selects/shows bounding box; shapes/text switch to Select & select new element when `!tool_locked`, or stay on tool when `tool_locked`)
- [ ] Task 1: Fix Top Toolbar & Panel Overflow in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (prevent overlap between toolbar and Grid/Snap/Menu, prevent right-edge clipping, bound left properties inspector with `max-h` + `overflow-y-auto`)
- [ ] Task 3: Fix Mismatched Tool/Shape Icons (`Hand`, `Select`, `Rectangle`, `Diamond`, `Ellipse`) & Replace Stroke/Sloppiness/Edge Text Labels with SVG Icons in `crates/pdf-studio-web/src/icons.rs` and `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`
- [ ] Task 4: Upgrade Hierarchy to `Folders -> Notebooks -> Pages` in `crates/pdf-studio-core/src/whiteboard.rs`, `sidebar.rs`, `export.rs`, `storage.rs`, `supabase.rs` with backwards-compatible serde defaults & LWW `merge_notebooks()`
- [ ] Task 5: Add Google Drive Notebook & Folder Sync (OAuth + Drive REST v3) in `crates/pdf-studio-web/src/` (`supabase.rs`/`storage.rs`/`settings_modal.rs`/`Cargo.toml`)
- [ ] Task 6: Add Excalidraw Text Fonts (`Excalifont`/`Virgil`, `Nunito`/`Assistant`, `Cascadia`/`Comic Shanns` + `document.fonts` redraw) and Minimalist Fluid Motions (`crates/pdf-studio-xtask/src/resources/ui.rs`) + Final Verification (`cargo check` / `-D warnings`)

## Changes & Status
- Completed Task 2 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`: cleared `selected_ids` on `DragAction::Create` start; on pointer-up, `Pencil` keeps active tool with empty selection (no bounding box), shapes select new element & switch to `Select` when `!tool_locked`, and stay on tool with empty selection when `tool_locked`.
- Next: Task 1 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (top toolbar / right controls overflow & left properties inspector `max-h` + `overflow-y-auto`).
