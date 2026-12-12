## Goal
Complete 4 Whiteboard UX/storage/auth/toolbar tasks in PDF Studio (Pure Rust Leptos 0.7 CSR), preserving `#[serde(default)]`, `merge_notebooks` tombstones, `storage.rs`/`supabase.rs` contracts, and `-D warnings` zero-warning Rust compilation.

## Tasks
- [x] Task 1: Revamp Sidebar Row Layout, File Renaming UI & Remove Page Element Counts (`crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`)
- [x] Task 2: Empty Quick Drafts on Delete & Lazy Persistence for Untouched Canvases (`crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-web/src/tools/whiteboard/{sidebar.rs,mod.rs}`)
- [ ] Task 3: Integrate LaTeX Studio's Supabase Account & Cloud Sync UI into Whiteboard (`crates/pdf-studio-web/src/tools/latex_studio.rs` ref → `crates/pdf-studio-web/src/tools/whiteboard/{mod.rs,sidebar.rs}`)
- [x] Task 4: Move "Insert Image" Directly Beside the `⋮` Three-Dots Menu (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)

## Changes & Status
- Completed Task 1 (`sidebar.rs`): removed Page element counts, full-width primary row + explicit Save/Cancel inline rename + secondary sub-row for move/reorder.
- Completed Task 2 (`core/whiteboard.rs`, `sidebar.rs`, `mod.rs`): empty fresh workspace (`pages: []`, `active_page_id: None`), removed fallback `"page_1"` recreation in `merge_notebooks`, deleting any Quick Draft clears to 0 items, blank canvas renders cleanly when `active_page()` is `None`, and first draw lazily materializes a Quick Draft via `ensure_active_page_mut`.
- Completed Task 4 (`mod.rs`): placed the dedicated **Insert Image** (`IconKind::ImagePlus`, shortcut `9`) button on the main top floating toolbar directly beside the `⋮` (`MoreVertical`) More Tools button, closing open popovers on click.
- Remaining: Task 3 (`latex_studio.rs` Supabase Account & Cloud Sync UI → Whiteboard).
