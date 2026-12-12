## Goal
Complete 4 Whiteboard UX/storage/auth/toolbar tasks in PDF Studio (Pure Rust Leptos 0.7 CSR), preserving `#[serde(default)]`, `merge_notebooks` tombstones, `storage.rs`/`supabase.rs` contracts, and `-D warnings` zero-warning Rust compilation.

## Tasks
- [x] Task 1: Revamp Sidebar Row Layout, File Renaming UI & Remove Page Element Counts (`crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`)
- [ ] Task 2: Empty Quick Drafts on Delete & Lazy Persistence for Untouched Canvases (`crates/pdf-studio-core/src/whiteboard.rs`, `crates/pdf-studio-web/src/tools/whiteboard/{sidebar.rs,mod.rs}`)
- [ ] Task 3: Integrate LaTeX Studio's Supabase Account & Cloud Sync UI into Whiteboard (`crates/pdf-studio-web/src/tools/latex_studio.rs` ref → `crates/pdf-studio-web/src/tools/whiteboard/{mod.rs,sidebar.rs}`)
- [ ] Task 4: Move "Insert Image" Directly Beside the `⋮` Three-Dots Menu (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`)

## Changes & Status
- Completed Task 1 (`crates/pdf-studio-web/src/tools/whiteboard/sidebar.rs`): removed element-count badges on Page rows (kept counts only on Folders & Notebooks); restructured row into a clean primary title line (never crushed) + explicit inline rename input with Save (`Check`) / Cancel (`X`) buttons + Enter/Escape/IME handling + secondary sub-row for move `<select>` and reorder `^`/`v` on active pages.
- Next up: Task 2 (`crates/pdf-studio-core/src/whiteboard.rs`, `sidebar.rs`, `mod.rs`).
