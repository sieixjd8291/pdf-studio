## Goal
Add an **Excalidraw-style vertical left-side contextual properties rail** exclusively for **Android tablets in portrait mode** (matching the 4 attached Excalidraw reference screenshots). Keep desktop, tablet landscape, and phone layouts unchanged.

## Key Finding (Media Query Overlap)
In `crates/pdf-studio-xtask/src/resources/ui.rs`:
- Line `8975` defines tablet portrait: `@media (orientation: portrait) and (min-width: 561px) and (max-width: 1180px)`.
- Line `9164` defines phone dock: `@media (max-width: 560px), (max-width: 960px) and (orientation: portrait), (max-width: 960px) and (max-height: 540px) and (orientation: landscape)`.
- Because of `(max-width: 960px) and (orientation: portrait)`, portrait Android tablets (600px–960px wide) currently inherit the **phone bottom dock** instead of the tablet portrait layout.

## Detailed Implementation Plan

### 1. Isolate Android Tablet Portrait Breakpoint
- Narrow the phone-dock media query (`ui.rs:9164`) so portrait tablets (`min-width: 561px`) do **not** get `.wb-phone-dock-stack` and instead use the tablet top dock + new left-side vertical rail:
  - Phone query: `@media (max-width: 560px), (max-width: 960px) and (max-height: 540px) and (orientation: landscape)` (plus keep coarse-pointer/small-height phones covered).
  - Tablet portrait rail query: `@media (orientation: portrait) and (min-width: 561px) and (max-width: 1180px)`.
- Verify **Android desktop/laptop**, **tablet landscape**, and **phones (`<= 560px`)** are unaffected.

### 2. Position the Vertical Left Rail (`Excalidraw` Reference)
- Anchor a compact vertical card directly beneath the top-left **back button & page options** cluster (`.wb-top-left` in `ui.rs:6113` / `ui.rs:8499`):
  - `position: fixed;` (or absolute inside `.wb-stage`, matching `.wb-top-left` z-index layer)
  - `left: 12px;` (aligned cleanly with the left edge of the back button)
  - `top: calc(var(--wb-topbar-h, 52px) + 12px);` (exact clearance below the back button & page options row, safe against status-bar/notch inset via `env(safe-area-inset-top, 0px)`)
  - `width: 44px;` (compact single-column vertical icon strip)
  - `max-height: calc(100dvh - 140px); overflow-y: auto; overflow-x: hidden;` (scrollable if viewport height is short, e.g. split-screen)
  - Visual style: `display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 6px 5px; border-radius: 12px; border: 1px solid var(--line); background: var(--surface); box-shadow: var(--shadow-md);`
- **Popovers** (color picker, stroke/style sliders, font family/size, arrow routing/heads, more actions) open to the **right** of the vertical rail (`left: calc(100% + 8px); top: 0;`) so they never overlap the rail or the top dock.

### 3. Rail Contents per Selected Tool / Selection (Matching Reference)
Reuse existing reactive state and handlers (`inspector_vals`, `active_tool`, `selected_ids`, `update_arrow`, `default_routing`, `eraser_mode`, `cropping_image_id`, `wb-phone-popover` state) — do **not** duplicate business logic:
- **Draw / Pencil / Highlighter**:
  - Stroke color swatch button
  - Fill/background color swatch (when applicable)
  - Stroke width / style button
  - Sliders (`More properties` popover: opacity, roughness, pressure)
- **Shapes (Rectangle / Diamond / Ellipse)**:
  - Stroke color swatch
  - Background / fill color swatch
  - Sliders / style popover (stroke width, dash, edges, roughness, opacity)
- **Text (`A`)**:
  - Stroke/text color swatch
  - Sliders / style popover
  - Font family button (`A`)
  - Font size button (`Tt`)
- **Line / Arrow (tool active or single arrow selected)**:
  - Stroke color swatch
  - Sliders / style popover
  - Arrow type/routing button (`ArrowSharp` / `ArrowCurved` / `ArrowElbow` icons)
  - Arrowhead button (start/end heads)
  - *(when selected)* Duplicate, Delete, More (`...`)
- **Single or Multi-Selection (e.g., Ellipse + Arrow)**:
  - Stroke color swatch
  - Background / fill color swatch
  - Sliders / style popover
  - Action / layer or link icon (if applicable)
  - Duplicate icon
  - Delete (trash) icon
  - More (`...`) menu button (crop image if image selected, lock, group/ungroup, arrange/z-order)
- **Eraser**:
  - Show `EraserStroke` / `EraserPoint` icon toggles vertically in the same rail (+ point radius slider inside popover when `EraserMode::Point` is active).
- **Hand / Pan / View mode / empty canvas**:
  - Hide the vertical rail so the canvas stays uncluttered.

### 4. Target Files
- `crates/pdf-studio-xtask/src/resources/ui.rs`:
  - Fix the phone vs. tablet-portrait media query overlap (`~lines 8975 & 9164`).
  - Add `.wb-tablet-rail` and right-side popover positioning rules inside `@media (orientation: portrait) and (min-width: 561px) and (max-width: 1180px)`.
  - Hide horizontal `.wb-props` inside tablet portrait when `.wb-tablet-rail` is active.
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs`:
  - Render a clean `<TabletPortraitRail />` section reusing existing popover/action state, gated so it only displays on tablet portrait via CSS (`.wb-tablet-rail { display: none; }` outside the media query).

### 5. Edge Cases
- **Split-screen / small portrait tablet (600px wide)**: Rail sits at `left: 12px`, `width: 44px`, leaving `>540px` of clean canvas width.
- **Popover overflow near bottom**: Clamp popover `max-height: calc(100dvh - 120px); overflow-y: auto;`.
- **Top bar height**: If `.wb-top-left` wraps on narrow portrait tablets, keep `top` offset dynamically aligned below the back button + page options cluster (avoid overlapping `.wb-top-left` or the sidebar drawer).
- **Image crop mode**: Keep Task 5 behavior intact (no outer selection border while cropping).
- **Sidebar open**: Hide or lower z-index of `.wb-tablet-rail` so the notebook/page sidebar sits cleanly on top.

## Status
- **Status**: Planned (`plan first` — no source files edited yet).
- **Next step**: Approve plan and reply **`Continue`** / **`Implement`** to execute the edits in `ui.rs` and `mod.rs`, then verify.
