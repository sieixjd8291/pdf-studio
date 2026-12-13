## Goal
Fix v0 App Preview for this pure-Rust Leptos WASM app (`pdf-studio-web`), which has no `package.json` or saved v0 blueprint and currently lacks `cargo`/`rustup` and `dist/` in the sandbox.

## Tasks
- [x] Inspect workspace preview state, root files, installed tools, and `vercel-build.sh`
- [ ] Install `rustup` + Rust `stable` + `wasm32-unknown-unknown` target (and check `crates/pdf-studio-xtask` for dev/build-web options)
- [ ] Build the web bundle into `dist/` using `cargo run --locked -p pdf-studio-xtask -- build-web`
- [ ] Start a lightweight SPA static server serving `dist/` on port `8080`, expose port `8080`, and call `Workspace.show_preview` with a saved blueprint

## Changes & Status
- Inspected workspace: no `package.json`, no `dist/`, no saved blueprint, `cargo`/`rustup`/`trunk` missing, `node` v24.16.0 and `python3` available.
- Next files/commands: `crates/pdf-studio-xtask/src/main.rs` + `rustup` install + `build-web` + SPA preview server.
