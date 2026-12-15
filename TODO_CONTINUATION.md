## Goal
Keep freehand ink identical at release, remove stale erase marks immediately, and reduce confirmed input/render bottlenecks.

## Task Checklist
- [x] Unify live freehand geometry and reuse it at commit.
- [x] Clear stale erase pixels and batch ordered eraser input.
- [ ] Verify browser regressions and measure representative stylus/PDF frame pacing.

## Changes & Status
Approved plan: `/v0_plans/pure-method.md`. The WASM compile check passed. The whiteboard now shares freehand geometry across preview and commit, batches eraser processing, and can repaint a changed scene without a second queued frame. Representative stylus, touch, and dense PDF frame pacing still need device testing.
