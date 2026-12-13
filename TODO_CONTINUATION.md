## Goal
Whiteboard preferences persistence, <2000ms Hold-to-Shape timeout, and OneNote-style Scribble-to-Erase with 2-step Undo (`rust-branch` / `v0/whiteboard-revamp`).

## Tasks
- [x] Task 1: Persist all user-toggled Whiteboard preferences (`localStorage` key `pdf-studio-whiteboard-prefs-v1` with `#[serde(default)]`) and restore on mount (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`).
- [x] Task 2: Reduce "Hold to create shapes & lines" stationary hold timeout to 1400ms (< 2000ms) with 7.5px stationary jitter tolerance (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`).
- [ ] Task 3: Add OneNote-style "Scribble to erase" gesture detection (`geometry.rs`), menu toggle (enabled by default, persisted via `scribble_to_erase`), drawn-element-only filtering, and 2-step `HistoryStack` commit (`mod.rs`, `geometry.rs`, `history.rs`).

## Changes & Status
- Completed Tasks 1 & 2 in `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (build-safe; `scribble_to_erase` signal is already wired into `WhiteboardPrefs` persistence).
- Next turn: read freehand commit block in `mod.rs` (around `on_pointer_up` / `active_freehand`) + menu toggle section (around line 8170) + `geometry.rs` end, implement Task 3, run fast check, commit & push, and delete `TODO_CONTINUATION.md`.
