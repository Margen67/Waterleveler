# Waterleveler

A Rust Garry's Mod binary module (`waterlevelercore`) plus a Lua addon. It sets per-entity water level and makes engine-level water volumes from Lua. Hook the engine; don't fake it. The Lua library `waterleveler` sits over the binary `waterlevelercore`. The DLL goes in `garrysmod/lua/bin`, not in an addon's folder.

How it works, what was verified, the design decisions and the open work are in [docs/NOTES.md](docs/NOTES.md). Read it before changing engine hooks.

License: AGPL-3.0-or-later, (C) 2026 Margen67.

## Rules

- 64-bit only (Windows x64, Linux x64). Never build or send a 32-bit or macOS DLL; if one turns up, say so.
- Binary patches and signatures must survive game updates.
- No hardcoded addresses: use signatures.
- No test-only wrappers.
- Old convar values need no migration.
- Never re-add the Linux `lua_shared*.so` hack (gmod-rs PR #19 is merged).
- Optimizations should improve performance and cut character count. The Lua draw culling is done.

## Rust

- Nightly is fine.
- `foo.rs` sits beside the `foo/` folder. No `mod.rs`, no `build.rs` logic beyond what exists.
- Warnings fail CI.

## Lua

- Keep semicolons (`prettyprint_semicolons`).
- Don't disable the `unusedParameters`, `unusedLoopVars`, `need-check-nil` or `param-type-mismatch` lints, except for known false positives.
- Lua is split by realm and the realm is not in file names.

## CI

- LuaLS and GLuaFixer run in CI.
- The build job needs all the other jobs.
- GitHub Actions: no `shell:` unless it is non-default; reference actions by default branch (master/main), not tag; use `|-` for multi-line `run`; set `POWERSHELL_TELEMETRY_OPTOUT: 1` in Windows jobs.

## Workflow

- The branch is `master`; push directly.
- After a change, push and watch CI.
- Screenshots: WebP preferred, PNG fallback; max lossless compression.