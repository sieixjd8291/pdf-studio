## Goal
Add an **Excalidraw-style vertical left-side contextual properties rail** exclusively for **Android tablets in portrait mode** (`@media (orientation: portrait) and (min-width: 561px) and (max-width: 1180px)`), positioned directly beneath the top-left back button & page options cluster.

## Completed Tasks
- [x] **Isolated Android tablet portrait breakpoint** (`crates/pdf-studio-xtask/src/resources/ui.rs`): Removed the overlapping `(max-width: 960px) and (orientation: portrait)` clause from the phone bottom-dock media query so portrait tablets (`561px–1180px`) no longer inherit the phone bottom dock, while phones (`<= 560px` & short landscape phones), tablet landscape, and desktop stay unchanged.
- [x] **Shared contextual button & popover styling** (`crates/pdf-studio-xtask/src/resources/ui.rs`): Promoted `.wb-phone-sub-btn`, `.wb-phone-swatch`, `.wb-phone-popover`, `.wb-phone-opt-btn`, `.wb-phone-align-grid`, etc. to shared styles so both phone bottom-dock and tablet portrait vertical rail stay visually consistent with zero CSS duplication.
- [x] **Positioned vertical left rail below top-left controls** (`crates/pdf-studio-xtask/src/resources/ui.rs`): Anchored `.wb-phone-dock-stack` at `position: absolute; left: 8px; top: 58px; z-index: 42;` inside `.wb-stage` (aligned directly beneath `.wb-top-left` and safely below `.wb-sidebar` at `z-index: 90`), with `.wb-phone-subrow-left` styled as a `44px` vertical Excalidraw card (`:empty { display: none; }`), vertical mini-range for Point Eraser, chip auto-expansion for Crop/Laser, and `.wb-phone-popover` opening cleanly to the right (`left: calc(100% + 10px); top: 0;`).
- [x] **Added Duplicate & Delete quick-action buttons for tablet rail** (`crates/pdf-studio-web/src/tools/whiteboard/mod.rs`): Added `.wb-tablet-rail-only` Duplicate and Delete buttons right above the `...` Actions button on selection, matching all 4 Excalidraw reference screenshots while remaining hidden on phones.

## Status
- **Status**: Implemented and verified (`git diff --check` clean).
