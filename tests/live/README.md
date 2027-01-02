# Live tests

They run Waterleveler in the real game, without anyone at the keyboard, and compare what it does with the map's own water
wherever that is possible. CI cannot run them: it has no game.

```
python tests/live/run.py                       every test but those of `multi`, about two minutes
python tests/live/run.py --only water.shapes   tests whose name has this in it (more with commas)
python tests/live/run.py --failed              those that failed the last time
python tests/live/run.py render                the pictures, with the default renderer and with shaderapidx12
python tests/live/run.py multi                 two players: prediction, splashes and who sees them
python tests/live/run.py selftest              do the tests notice deliberate faults?
```

`--seed` repeats a run's random numbers, `--no-build` takes the modules of the last run. The result is in
`out/live/<time>/`: `summary.md`, `results.json`, pictures, and the console and dump of a crash. The exit code is 0
(passed), 1 (something failed) or 2 (the tests could not run).

Needed: Windows ([Linux](../../docs/LINUX.md#the-runner-on-linux) is still to do), Python 3.12 or later, PowerShell 7, Rust as for the build, and the game. Steam should be running.

## What it does to your computer

- The game runs from a copy in `~/.cache/waterleveler-live` (`WL_LIVE_DIR`), about 1.4 GB for each branch: the one that is installed, dev or x86-64, is
  tested. What it only reads is linked
  to the real game (`GMOD_DIR`, as for `build.ps1`) during a run. Your settings, saves and addons are not used or changed,
  and the video settings in the registry are put back.
- It is muted, in a window, with vsync and at most 165 frames a second. It cannot take the focus or the mouse until you
  click it: the Windows functions for that are changed in the memory of that process. It is always started with `-insecure`.
- It ends with the runner, however the runner ends. What a killed run leaves is removed by the next one.

## How it works

`run.py` puts `lua/` into the copy as an addon and starts the game once per map. The tests only measure; each
measurement goes to a log with what it should be compared with, and `runner/judge.py` decides. So a test that stops
halfway, or measures nothing, fails.

- **Time:** `host_framerate 67` (with `sv_cheats 1`) makes every frame 1/67 s of game time, so there is at most one tick
  (1/66 s) per frame, and a test takes as long as its frames do. The runner checks that these settings are in effect.
- **Pictures:** a test puts up its own boards and cubes (`live.Look`, `live.Draw`, `live.Colors`) and measures a property:
  how far a line is bent, how much fog is before a white board, which color wins. Nothing is compared with an older
  picture. `shaderapidx12` is tested if the game has it, on the dev branch: it does not support x86-64.
- **Two players:** the second is the same program once more, which joins by this computer's network address. Both go by
  the clock then, without `host_framerate`. What the guest measures goes to the server. Tests named `multi.bare` have a
  guest without the client module: the control for the others.
- **Sounds:** only the name of the one that would be played is looked at.
- **Chance:** physics is not the same every time in general. A test uses several different drops and the median, with a
  tolerance. What fails is run twice more: if it passes then, it is reported as unstable and does not count as passed.
- **Crashes:** the test that ran has failed, the others go on in a new game. The dump Windows wrote
  (`%LOCALAPPDATA%\CrashDumps`) is read for the module and the calls, and moved to the results.
- **Coverage:** the options, functions, hooks and messages come from the source and the running game. An option counts as
  "effect seen" only if a test measured a difference between two values of it.

## Adding a test

In `lua/wl_live/tests/`, `live.Server(name, map, {what it covers}, function)`, `live.Client` with a part for the server
first, or `live.Duo` with two players. Keep name, map and list in the same place: the runner reads them from the source. Each test should have a control,
where the effect must be absent, and a fault in `runner/faults.py` that it notices. `selftest` puts all the faults in at once, and one can hide
another, so try a new one alone first.

- `live.Prop` and `live.Box` are removed after the test. Props of a test go through each other.
- Set `SetCustomCollisionCheck` before a prop is spawned. Later, while it touches something, it crashes the game.
- What is drawn for a measurement must write depth, or the water behind it is drawn over it.
