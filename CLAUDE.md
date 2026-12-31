@AGENTS.md

## Working with Claude

- When the user pastes Codex suggestions with "What do you think?", answer only. "Yes" or "Do them" means implement, test, push and watch CI.
- There is no local Lua or glualint in the sandbox, so fix Lua formatting by hand from CI output.
- glualint's printer drops the parentheses in `(a == 0) == (b == 0)`; name the two sides first.
- LuaLS does run locally: take the release, repos and config from the `luals` job in `.github/workflows/build.yml`.
- Nightly Rust can't be downloaded in the sandbox; `RUSTC_BOOTSTRAP=1` with stable builds it.
- Never put a `Claude-Session` trailer in a commit message. `build.rs` fails the build on one.