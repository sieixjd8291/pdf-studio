## Goal
Fix all 9 whiteboard-notebook issues in PDF Studio (pure Rust Leptos WASM): scribble-to-erase, undo/redo + position scrambling, auto-deletion of content, zoom/pan snap-back, mouse/stylus dot cursor, smooth low-latency strokes + erase lag, crisp high-DPI PDF/file viewing, and mobile/portrait UI revamp.

## Task Checklist
- [x] Task 1 (Req #9): Refine scribble-to-erase detection (`geometry.rs`, `mod.rs`)
- [x] Task 2 (Req #5 & #8): Fix undo/redo removing wrong work & position shifting/scrambling on undo/pan (`history.rs`, `mod.rs`)
- [x] Task 3 (Req #7): Fix automatic deletion of past strokes and text (`mod.rs`, `core/whiteboard.rs`)
- [x] Task 4 (Req #6): Fix zoom/pan stutter & snap-back to previous canvas region (`mod.rs`, `core/whiteboard.rs`)
- [ ] Task 5 (Req #2): Add mouse & stylus stroke/hover dot cursor (`mod.rs`, `renderer.rs`)
- [ ] Task 6 (Req #3): Smooth freehand strokes, reduce latency, fix dot-erase lag/sticking & lag over files (`renderer.rs`, `mod.rs`, `geometry.rs`)
- [ ] Task 7 (Req #4): Crisp high-DPI PDF/file canvas rendering & smooth viewing/writing (`browser/pdf.rs`, `renderer.rs`, `mod.rs`)
- [ ] Task 8 (Req #1): Revamp mobile & portrait UI layout (`mod.rs`, `sidebar.rs`)

## Changes & Status
- Completed Tasks 1–4 (scribble detection refinement, exact-equality HistoryStack + undo/redo timestamp & tombstone sync, camera preservation across cloud merges, and scene_cache_sig invalidation on pan/pinch/wheel/stroke-commit).
- Next: Task 5 (mouse/stylus dot cursor) -> Task 6 (smooth low-latency strokes & erase lag) -> Task 7 (crisp PDF/file viewing) -> Task 8 (mobile/portrait layout revamp).
