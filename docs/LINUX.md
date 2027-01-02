# Testing on Linux

For who tests Waterleveler in the Linux game. Read [NOTES.md](NOTES.md) first ("Verified vs not", "Open work").

The game is in `/home/user/.local/share/Steam/steamapps/common/GarrysMod`. `garrysmod/garrysmod.ver` there names its
branch (`dev` or `x86-64`): results only count for that one.

## What is known

- The signatures and patches were tested against the files of both branches, in WSL, with no game. The dev dedicated server ran
  in WSL too, with bots.
- The Linux game itself was last played in before the live tests existed. Everything in `tests/live` was only run
  on Windows, on both branches, where it passes.
- Never run on Linux: the x86-64 branch, drawing of turned volumes (`meshTurn`), looks, fog, and volumes whose parent
  does not touch their water (`hook_should_collide`, 1767e3b). Drawing is the most likely to differ: Linux has OpenGL.
- `shaderapidx12` is for Windows and the dev branch: nothing to test here.

## In this order

1. `tests/check.sh` runs the checks of CI, and the Rust tests with the installed game's libraries. `NOT TESTED` lines are tests
   without a library: with one branch installed those of the other are expected. Those of `*_DLL_X64` need the
   Windows files. A signature that does not match is the first thing to fix. If the library names differ from
   those in `game()` of that script, correct them there.
2. Install with `GMOD_DIR=/home/user/.local/share/Steam/steamapps/common/GarrysMod/garrysmod ./build.sh`. Without `GMOD_DIR` it takes the
   dedicated server's folder if there is one. It replaces `addons/waterleveler` in there.
3. In the game, `waterleveler_status` in the console: every hook must be there, on the server and the client.
4. Port the runner of the live tests (below), then `run.py`, `run.py render`, `run.py multi` and `run.py selftest`.
5. A dedicated server of the same branch, if there is one.

## The runner on Linux

`tests/live/runner` only runs on Windows. The Lua of the tests, `judge.py`, `coverage.py`, `report.py` and
`faults.py` have nothing of Windows in them. What has:

| File | On Windows | On Linux |
|---|---|---|
| `install.py` | `msvcrt` lock | `fcntl.flock` |
| | Junctions to the game's folders | Symbolic links. Remove the link, never what is in it |
| | `EXE`, `DEV` by the name of the program | By `garrysmod.ver`. See which program the start script of the game takes |
| | Modules `*_win64.dll` | `*_linux64.dll` |
| | `build.ps1 -GmodDir` | `build.sh` with `GMOD_DIR`, the copy's |
| | Video settings in the registry, put back | Find out which file they are in, and that the copy has its own |
| `game.py` | Functions of `win32u` patched: no focus, no mouse | Something else. Do not take either from the user: for example a display of its own (`Xvfb`, `gamescope`), if it draws with the graphics card |
| | A job object ends the game with the runner | A process group and `PR_SET_PDEATHSIG` |
| | `WM_COPYDATA` runs `quit`, which Lua may not | To be found |
| `crash.py` | Minidumps | The signal in the exit code, and `coredumpctl` if it is there |
| `session.py` | Exit codes as Windows has them | Negative: the signal |

Keep one runner for both systems, with what differs in files of its own, and leave the Windows side as it is: it cannot be tested from Linux, so say
so in the commit. The rules for the tests stay: vsync on, `fps_max` at most 165, `host_framerate 67` with `sv_cheats 1`,
muted, `-insecure`, the user's own game, settings and saves untouched.

A test that fails only on Linux is either a bug of the module or a wrong assumption of the test. Compare with the map's own water before
changing a limit, and never raise one only so that it passes.

## Afterwards

Write what was verified, on which branch and build, into "Verified vs not" in [NOTES.md](NOTES.md), and remove from this file
what is no longer true.
