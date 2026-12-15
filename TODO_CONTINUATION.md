## Goal
Reduce whiteboard ink and camera frame cost without changing saved strokes or exports. Follow `v0_plans/realistic-method.md`.

## Task Checklist
- [x] Add opt-in ink/scene timing windows and input-to-overlay latency (`?wb-perf=1`).
- [x] Reduce opaque live-ink and cursor work, and reuse the hold-to-shape callback.
- [x] Reuse covered minimap snapshots during camera motion and cap canvas backing pixels.
- [ ] Implement safe scene snapshot coverage and camera-state coalescing, PR follow-up.
- [ ] Validate incremental ink tail geometry, pressure, cancellation, and before/after responsiveness on a real high-refresh device.

## Changes & Status
Renderer optimizations and telemetry are in `crates/pdf-studio-web/src/tools/whiteboard/{renderer,mod}.rs`. Saved geometry and export paths were not changed. Camera frames still use the canonical scene renderer. Continue at the camera scheduler and snapshot coverage check.
