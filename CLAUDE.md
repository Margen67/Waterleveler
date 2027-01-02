@AGENTS.md

## Working with Claude

- When the user pastes Codex suggestions with "What do you think?", answer only. "Yes" or "Do them" means implement, test, push and watch CI.
- `tests/check.sh` (Linux or WSL) runs the checks of CI: `rust`, `lua`, and `game`, the Rust tests with the installed game's libraries.
- glualint's printer drops the parentheses in `(a == 0) == (b == 0)`; name the two sides first. It also turns `m * ((a + b) * 0.5)` into `m * (a + b) * 0.5`, which is something else for a matrix: name the vector first.
- Never put a `Claude-Session` trailer in a commit message. `build.rs` fails the build on one.

### Running locally (Linux)

- See [docs/LINUX.md](docs/LINUX.md): where the game is, what was never run there, and what the live tests still need.

### Running locally (Windows with WSL)

- Nightly Rust is installed on Windows and in WSL (Ubuntu). Only in a cloud sandbox, where nightly can't be downloaded, build with stable and `RUSTC_BOOTSTRAP=1`.
- `cargo test` on Windows runs 0 tests: they are Linux-only. Run them in WSL, with `CARGO_TARGET_DIR` outside the repository so the two systems' builds don't mix.
- Without the game's binaries the tests that need them skip themselves, and CI has none, so run them locally after touching a signature or patch. Set the variables listed in `docs/NOTES.md` (Verified vs not):
  - `~/Downloads/gmod/dev` and `~/Downloads/gmod/x86-64` (Windows home) have `server`, `client` and `engine` as `.dll` and `.so` (the x86-64 client is `client_client.so`). The `*_DLL_X64` variables take one branch at a time, so run once per branch.
  - The dedicated server in WSL, `~/.local/share/Steam/steamapps/common/GarrysModDS` (dev branch), has `server_srv.so` and `engine_srv.so` in `linux64` folders. The Windows one, `D:\SteamCMD\steamapps\common\GarrysModDS` (dev branch; `garrysmod/garrysmod.ver` names the installed one), has `server.dll` and `engine.dll` in `win64` folders.
- For function names, use GarrysModDS's 32-bit `garrysmod/bin/server_srv.so`: it is not stripped, the 64-bit ones are. Neighbouring functions are in the same order.
- `python tests/live/run.py` tests the addon in a copy of the Windows game (about two minutes, muted, leaves the focus and the user's settings alone): run it after a change to what the game does. See [tests/live/README.md](tests/live/README.md). Never turn off vsync or set `fps_max` above 165 in a test.
- Crash dumps are in `%LOCALAPPDATA%\CrashDumps` (Windows, named by process id) and `%TEMP%\wsl-crashes` (WSL).
- `build.sh` in WSL installs into GarrysModDS, `build.ps1` into the Windows game (`-GmodDir` for the dedicated server). To try the server module live, start `srcds_linux64` in a pseudo-terminal and wait until `lua_run` answers before sending commands. `srcds_console_win64.exe` reads no piped input: use a temporary `lua/autorun/server` script that writes its results to `data`.
- To join the server in WSL from the Windows game, start it without `-ip` and connect to the first address of `wsl hostname -I` (127.0.0.1 does not work).
- WSL's login shell is fish: put anything with quoting in a script and run it with `bash`.
