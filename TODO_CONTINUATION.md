## Goal
Implement 5 UI/UX polish tasks for the PDF Studio whiteboard-notebook (pure Rust / Leptos WASM) across all devices (desktop/laptop/tablet/phone).

## Task Checklist
- [ ] **Task 1 — Top bar centering & bottom strip spacing ("For 1.")**
  - **1a. Center top-bar zoom pill (`- 23% +`)**: Align the zoom pill to the top-center slot of the whiteboard header/toolbar on narrow/mobile viewports so it sits cleanly centered at the top instead of shifted left.
  - **1b. Center 4-square grid/menu icon**: Properly center the app/grid icon next to `PDF Studio` in the top bar (fix flex/alignment offset).
  - **1c. Tighten bottom multi-tool strip gap**: Reduce vertical gap between the secondary strip (`back to content` / tool options) and the main bottom tool strip (`wb-phone-dock` / `wb-phone-options`).
  - **Target files**: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`, `crates/pdf-studio-xtask/src/resources/ui.rs` (or whiteboard CSS).
  - **Edge cases**: Keep safe-area insets (`env(safe-area-inset-bottom)`) intact; avoid overlapping the zoom pill with `PDF Studio` title on 320px–375px screens.

- [ ] **Task 2 — Arrow type icons replacing text ("For 2.", all devices)**
  - Add 3 Excalidraw-style SVG icons to `IconKind` in `crates/pdf-studio-web/src/icons.rs`:
    - `ArrowSharp` / `ArrowStraight` (straight diagonal line with small arrowhead)
    - `ArrowCurved` (smooth S/arc curve with small arrowhead)
    - `ArrowElbow` (orthogonal 90° stepped elbow path with small arrowhead)
  - Replace text buttons (`Straight`/`Sharp`, `Curved`, `Elbow`) with `<Icon kind=... />` + accessible `title`/`aria-label`:
    - Desktop inspector: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs:14171`
    - Mobile/phone popover (`PhonePopover::ArrowRoute`): `crates/pdf-studio-web/src/tools/whiteboard/mod.rs:16684`
  - **Edge cases**: Preserve active state highlight (`.active`), keyboard/screen-reader labels, and `ArrowRouting` selection logic when no elements are selected vs. when an arrow is selected.

- [ ] **Task 3 — Eraser mode icons replacing text (all devices)**
  - Add/reuse clean icons in `crates/pdf-studio-web/src/icons.rs` for the two eraser modes:
    - `EraserMode::Stroke`: icon representing whole-stroke erase (e.g. existing `IconKind::Eraser` with a diagonal stroke/slash cue, or dedicated stroke-eraser icon).
    - `EraserMode::Point`: icon representing precision point/partial erase (e.g. small dot/circle inside eraser/cursor cue).
  - Replace `"Stroke"` and `"Point"` text spans with icon-only buttons + `title`/`aria-label`:
    - Desktop eraser bar: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs:13061–13079`
    - Mobile/phone chip row: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs:17158–17165`
  - **Edge cases**: Keep the radius range slider (`6px`–`40px`) visible only when `EraserMode::Point` is active.

- [ ] **Task 4 — Minimal, compact, single-line contextual right menu ("For 4.", all devices)**
  - Shorten/tighten menu item labels and prevent wrapping (`white-space: nowrap`) so every item sits on a **single line** on both desktop and mobile.
  - Compact vertical padding, font size, row height, and shortcut badge spacing so shortcuts (`Ctrl+V`, `Shift+Alt+C`, `Alt+S`, etc.) **never clip** on the right edge.
  - Clamp menu width to viewport (`max-width: calc(100vw - 16px)`) with compact overflow handling (`overflow-x: hidden; overflow-y: auto`) and optional hiding of desktop-only keyboard shortcut hints on very narrow touch viewports (`@media (max-width: 640px)`).
  - **Target files**: `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (context menu blocks around lines `10826–11280`), plus context menu CSS in `crates/pdf-studio-xtask/src/resources/ui.rs` (or relevant stylesheet).
  - **Edge cases**: Long labels like `"Copy to clipboard as PNG"` -> `"Copy PNG"`, `"Copy to clipboard as SVG"` -> `"Copy SVG"`, `"Canvas & Shape properties"` -> `"Properties"`; ensure right-click menu repositions within viewport bounds.

- [ ] **Task 5 — Hide selection border while cropping images (Excalidraw-style, all devices)**
  - In `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs:1564`, when `overlay.cropping_image_id` matches the selected image element, **do not draw** the outer selection bounding-box border / rotation handle / standard resize border — render **only** the Excalidraw-style crop frame and crop corner/edge handles.
  - Ensure pointer hit-testing in `mod.rs` / `geometry.rs` treats only crop handles (and outside-click/Enter/Esc to exit) while `cropping_image_id` is `Some(...)`.
  - **Target files**: `crates/pdf-studio-web/src/tools/whiteboard/renderer.rs` (`~line 1564`), `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` (crop state checks around lines `3725`, `5358`, `8530`, `15066`, `16880`, `17116`).
  - **Edge cases**: Exiting crop via `Enter`, `Escape`, clicking outside, or the crop toggle button immediately restores the normal selection border and handles; `reset_image_crop` continues to work unchanged.

## Changes & Status
- **Status**: Planned (`plan first` — no source files edited yet).
- **Next step**: Approve plan and reply `Continue` / `Implement` to execute Tasks 1–5 bottom-up (`icons.rs` -> `renderer.rs` -> `mod.rs` -> CSS), followed by a single `cargo check --workspace` (or `git diff --check` + bracket check if `cargo` is unavailable).
