# Whiteboard Mobile Contextual Submenu Plan (Excalidraw Portrait + Landscape Phone Parity)

## Goal
Replace the wide horizontal-scrolling `.wb-props` strip on **phone portrait & phone landscape** with an Excalidraw-inspired **two-tier bottom bar** (slim contextual row with Undo/Redo on right + compact grouped main toolstrip) and **floating anchored popovers** directly above active triggers, while keeping desktop and tablet layouts unchanged and cleanly accommodating PDF Studio extras (Highlighter, Image Crop/Reset, PDF Page nav, Download, Group/Lock, Eraser/Laser modes).

Reference: User's 8-screenshot grid from `excalidraw.com` mobile (1: Arrow/Line, 2: Text, 3/6: Pen popover & closed, 4/8: Multi-select/Image `•••` & `Sliders` popovers, 5: Shape picker pill, 7: Select/Lasso picker pill).

## Target Files
- `crates/pdf-studio-web/src/tools/whiteboard/mod.rs` — Phone contextual submenu state, grouped tool-pill pickers, slim contextual row + popovers, reuse existing `upd_*` / `z_ord` / `al_sel` / `grp` / `lck` / `dup` / `del` / `p_crop_reset` callbacks.
- `crates/pdf-studio-xtask/src/resources/ui.rs` — Scoped phone portrait (`@media (max-width: 560px)`) and phone landscape (`@media (max-width: 960px) and (orientation: landscape)`) styles for the two-tier bar, tool pills, contextual row, and floating popovers (leave tablet/desktop rules untouched).

## Task Checklist
- [ ] Task 1: Add phone contextual popover state & tool-group pill signals in `mod.rs`
  - Add `PhonePopover` enum (`None`, `StrokeColor`, `BgColor`, `StyleProps`, `ArrowHeads`, `ArrowRoute`, `FontFamily`, `FontSize`, `Actions`, `ToolGroupSelect`, `ToolGroupShape`, `ToolGroupInk`, `ToolGroupLine`) as `RwSignal<PhonePopover>`.
  - Auto-reset popover when switching tool, clearing/changing selection kind, pressing Escape, or tapping outside/on canvas.
- [ ] Task 2: Group compact phone main toolstrip with floating sub-tool pills (`mod.rs`)
  - Keep phone dock sequence: `[Hand]` `[Select/Lasso▾]` `[Pen/Highlighter▾]` `[Eraser]` `[Shape▾]` `[Arrow/Line▾]` `[Text]` `[••• More]`.
  - Tapping active group button toggles its floating pill directly above the button:
    - Select group (shot 7): `[Pointer] [Lasso]`
    - Shape group (shot 5): `[Rectangle] [Diamond] [Ellipse]`
    - Ink group: `[Pen] [Highlighter]`
    - Line group: `[Arrow] [Line]`
  - Note: Keep `Lock` (`Q`) & `Pen mode` accessible in `[••• More]` on phone so the main row never overflows on 360px portrait screens.
- [ ] Task 3: Build slim contextual submenu row above the main dock (`mod.rs`)
  - Left side renders context-aware quick triggers (swatches/icons only, zero horizontal scrolling); right side always renders `[Undo] [Redo]` (hidden in view/zen mode).
  - Exact mapping per context:
    - **Select/Lasso, nothing selected** (shot 7): Left empty; right `[Undo] [Redo]`.
    - **Pen / Highlighter** (shots 3 & 6): `[Stroke swatch]` `[Bg/checker swatch (if applicable)]` `[Sliders]` | `[Undo] [Redo]`.
    - **Shapes (Rect / Diamond / Ellipse)** (shot 5): `[Stroke swatch]` `[Bg swatch]` `[Sliders]` `[••• if selected]` | `[Undo] [Redo]`.
    - **Arrow / Line** (shot 1): `[Stroke swatch]` `[Sliders]` `[Arrowheads]` `[Routing/Curve]` `[••• if selected]` | `[Undo] [Redo]`.
    - **Text / StickyNote** (shot 2): `[Stroke swatch]` `[Bg swatch (sticky)]` `[Sliders]` `[Font 'A']` `[Size 'TT']` `[••• if selected]` | `[Undo] [Redo]`.
    - **Image / PDF / FileCard / Multi-select** (shots 4 & 8): `[Sliders]` `[•••]` (+ inline `[Done crop]` / `[Reset crop]` when `cropping_image_id` is active) | `[Undo] [Redo]`.
    - **Eraser / Laser**: Inline mode toggle (`Stroke`/`Object` or Laser options) + size trigger | `[Undo] [Redo]`.
- [ ] Task 4: Implement floating popover cards anchored above triggers (`mod.rs`)
  - `StrokeColor` / `BgColor`: Reuse existing `STROKE_SWATCHES`/`HIGHLIGHTER_SWATCHES` + `POPOVER_PRESETS`, shades, hex input, custom color wheel.
  - `StyleProps` (`Sliders` button):
    - Pen/Highlighter (shot 3): `Stroke width` (3 presets + slider/num), `Pressure` (2 buttons: variable vs constant), `Opacity` (0–100 slider).
    - Shapes/Lines: `Fill style`, `Stroke width`, `Stroke style` (solid/dashed/dotted), `Sloppiness`, `Edges` (sharp/round), `Opacity` (0–100).
    - Images/Multi-media (shot 8): `Edges` (sharp/rounded), `Opacity` (0–100).
  - `ArrowHeads` / `ArrowRoute`: Start/end arrowheads (`None`, `Arrow`, `Triangle`, `Dot`, `Bar`) and routing mode (sharp/curved/elbow).
  - `FontFamily` / `FontSize`: `Hand / Sans / Mono`, size presets, and text alignment (`L / C / R`).
  - `Actions` (`•••` button, shot 4):
    - `Layers`: 4 icons (send to back, send backward, bring forward, bring to front).
    - `Align` (when `sel_count >= 2`): 2×3 icon grid (`L/CX/R` over `T/MY/B`).
    - `Actions`: `[Crop]` (single image), `[Reset crop]` (if cropped), `[PDF Prev/Next]` (single PDF card), `[Download]` (single Image/PDF), `[Group/Ungroup]`, `[Lock/Unlock]`, `[Duplicate]`, `[Delete]`.
- [ ] Task 5: Add phone portrait & landscape CSS rules in `crates/pdf-studio-xtask/src/resources/ui.rs`
  - Scope strictly to phone portrait (`@media (max-width: 560px)`) and phone landscape (`@media (max-width: 960px) and (orientation: landscape)`) — same placement and submenu structure in both orientations.
  - Style `.wb-phone-dock-stack`, `.wb-phone-subrow`, `.wb-phone-popover` (with speech-bubble caret arrow, `var(--surface)` / `var(--line)` / `var(--accent)` tokens, `max-height` clamp + `overflow-y: auto` for short landscape viewports), `.wb-tool-pill`, and `.wb-align-grid-2x3`.
  - Respect `env(safe-area-inset-bottom)` and ensure `.wb-bottom-left` top bar hides duplicate Undo/Redo on phones only (so they live cleanly on the right of the contextual row).
  - Hide existing `.wb-props` on phone portrait/landscape only; keep desktop & tablet `.wb-props` intact.
- [ ] Task 6: Edge cases & verification pass
  - Pre-clone all `Arc` callbacks in `persist_for_*` style before `view!` (prevent `E0382`).
  - Verify `cargo check --workspace` (zero unused imports/warnings, balanced delimiters).

## Changes & Status
- Status: Plan created — awaiting user approval before editing source files.
- Open note: Tablet layout is intentionally excluded pending the user's separate tablet reference screenshots.
