## Goal
Lossless vector whiteboard page delta sync on Supabase with offline IndexedDB and v1 rollback. No external drives.

## Task Checklist
- [x] WBPG v2 codec, SHA-256 media references and gzip.
- [x] Consolidate IndexedDB, queue, UI restore and cloud sync on storage/chunks.rs; remove incompatible whiteboard_v2 draft.
- [x] Provision private workspace-files with authenticated workspaces/<uid>/ RLS; inspect policy and example owner/other path matches.
- [x] Guard account changes and migrate legacy embedded PDF page references.
- [ ] Run locked workspace and wasm32 pdf-studio-web Cargo checks with warnings denied in CI (Cargo unavailable here). Fix any failures.
- [ ] Verify authenticated upload and cross-account denial, offline reload/reconnect, lazy media, v1 migration and simultaneous edits from two devices. Confirm simultaneous manifest publication cannot drop changes; current re-read is not an atomic conditional write.

## Changes & Status
Branch v0/finish-todo. Preserve v1. Resume in crates/pdf-studio-web/src/{storage/chunks.rs,supabase/chunks.rs,tools/whiteboard/mod.rs}. Remove this checkpoint after verification.
