## Goal
Implement a cross-device Highlighter tool (shared ink slot `7`, `More tools` entry, `M` shortcut, properties toggle/presets, separate saved highlighter style, `multiply` blend mode on light pages, stylus barrel-button toggle, straight-line snap on hold).

## Task Checklist
- [x] Task 1: Add `WhiteboardTool::Highlighter` and `ElementStyle.is_highlighter` (`#[serde(default)]`) in `pdf-studio-core/src/whiteboard.rs`.
- [x] Task 2: Add `IconKind::Highlighter` in `icons.rs` and `StylusButtonAction::ToggleHighlighter` in `pen_settings_modal.rs`.
- [x] Task 3: Render highlighter strokes cleanly in `renderer.rs` (blend mode, cache hash, single-pass live draw).
- [x] Task 4: Wire Highlighter state, prefs, shortcuts (`M`, slot `7` flip), dock/more-menu/inspector UI, cursor tint, pointer drawing, hold-to-straight-line, and stylus action in `mod.rs`.
- [ ] Task 5: Verify with `cargo check` (or fallback check) and preview/commit.

## Changes & Status
- Tasks 1–4 complete; running Task 5 verification.
