@AGENTS.md

## Working with Claude

- When the user pastes Codex suggestions with "What do you think?", answer only. "Yes" or "Do them" means implement, test, push and watch CI.
- There is no local Lua or glualint in the sandbox, so fix Lua formatting by hand from CI output.
- Never put a `Claude-Session` trailer in a commit message. `build.rs` fails the build on one.