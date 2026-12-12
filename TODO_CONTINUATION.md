## Goal
Upgrade PDF Studio Whiteboard Mode (`rust-branch`, Pure Rust Leptos 0.7 CSR + Canvas 2D) to match Excalidraw UX, fix toolbar/inspector layout & icons, upgrade hierarchy to Folders -> Notebooks -> Pages, add Google Drive sync, and add Excalidraw fonts + subtle GPU-light motions.

## Tasks
- [x] Task 2 (1st): Fix Post-Draw Selection Behavior in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (Pencil stays active & never auto-selects/shows bounding box; shapes/text switch to Select & select new element when `!tool_locked`, or stay on tool when `tool_locked`)
- [x] Task 1: Fix Top Toolbar & Panel Overflow in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (prevent overlap between toolbar and Grid/Snap/Menu, prevent right-edge clipping, bound left properties inspector with `max-h` + `overflow-y-auto`)
- [x] Task 3: Fix Mismatched Tool/Shape Icons (`Hand`, `Select`, `Rectangle`, `Diamond`, `Ellipse`) & Replace Stroke/Sloppiness/Edge Text Labels with SVG Icons in `crates/pdf-studio-web/src/icons.rs` and `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`
- [x] Task 4a: Add notebook records, optional page links, serde defaults and tombstone-aware notebook LWW merge in core `whiteboard.rs`.
- [x] Task 4b: Upgrade Hierarchy to `Folders -> Notebooks -> Pages` in `crates/pdf-studio-core/src/whiteboard.rs`, `sidebar.rs`, `export.rs`, `storage.rs`, `supabase.rs` with backwards-compatible serde defaults & LWW `merge_notebooks()`
- [x] Task 5a: Reuse existing Supabase notebook/folder sync; serialize and coalesce per-account saves in `supabase.rs`. Google Drive deferred by user.
- [x] Task 5b configuration review: `supabase.rs` reads `VITE_SUPABASE_URL` and `VITE_SUPABASE_ANON_KEY` at compile time or runtime. Neither listed in the workspace inventory; runtime injection not verified.
- [ ] Task 5b live verification: authenticated storage round trip, account isolation and failed uploads pending access to configured Supabase runtime. Google Drive deferred.
- [x] Task 6a: Added reduced-motion-aware button press feedback and sidebar row transitions in `crates/pdf-studio-xtask/src/resources/ui.rs`.
- [x] Task 6b.1: Set shared Hand/Sans/Mono font priorities in `crates/pdf-studio-core/src/whiteboard.rs`, retaining system fallbacks.
- [x] Task 6b.2: Declared Virgil, Nunito and Cascadia Code in `ui.rs` and requested canvas redraw after each successful `document.fonts.load` in `whiteboard/mod.rs`.
- [x] Task 6b.3: Verified all three CDN URLs return HTTP 200 with cross-origin access and font signatures. Corrected Cascadia format in `ui.rs` to WOFF despite its .woff2 filename. Browser rendering not tested.
- [x] Fixed the sole Rust diagnostic reported by Vercel for 58f9aa2 (E0382 in sidebar.rs). Vercel project pdf-studio reports no environment variables; Task 5b requires Supabase URL and public anon key.
- [ ] Verify the next Vercel commit check; local Cargo unavailable. Google Drive deferred.

## Changes & Status
- Completed Task 2 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`: cleared `selected_ids` on `DragAction::Create` start; on pointer-up, `Pencil` keeps active tool with empty selection (no bounding box), shapes select new element & switch to `Select` when `!tool_locked`, and stay on tool with empty selection when `tool_locked`.
- Completed Task 1 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` & `crates/pdf-studio-xtask/src/resources/ui.rs`: wrapped `.wb-top-left`, `.wb-dock`, and `.wb-top-right` in a responsive flex `.wb-topbar` (preventing overlap and right-edge clipping), and bounded `.wb-props` with `max-height: min(calc(100% - 126px), calc(100dvh - 150px))`, `overflow-y: auto`, `overscroll-behavior: contain`, `scrollbar-width: thin`.
- Completed Task 3 in `crates/pdf-studio-web/src/icons.rs` & `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`: added `Hand`, `MousePointer`, `Square`, `Diamond`, `Circle`, `StrokeThin/Bold/Extra`, `LineSolid/Dashed/Dotted`, `RoughArchitect/Artist/Cartoon`, and `EdgeSharp/Round` SVG icons; updated toolbar icons and replaced stroke/sloppiness/edge text buttons with icons + `title`/`aria-label`.
- Task 4a: `WhiteboardNotebook`, `NotebookWorkspace.notebooks` and `WhiteboardPage.notebook_id` added. Old files still use `folder_id`; no automatic conversion yet. Merge resolves missing parents without deleting pages.
- Task 4b: normalized fresh/local/imported/merged pages into stable notebooks; sidebar now groups and moves notebooks/pages, preserves children on deletion, and searches the hierarchy. PDF bookmarks include paths. Existing Supabase whole-workspace serde payload covers notebooks; mod.rs retains incoming tombstones for subsequent saves. Compilation and runtime round trips unverified.
- Next Task 5: Google Drive OAuth and sync; start with `settings_modal.rs`, `supabase.rs`, `storage.rs`.
