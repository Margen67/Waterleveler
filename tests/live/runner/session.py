# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Runs tests in one start of the game after another, until each has run or the game crashed too often."""
import collections
import json
import shutil
import socket
import time

from . import crash, install, judge
from .game import Game

LOADING, SILENCE, TEST, QUIT = 90, 20, 60, 20  # seconds
CRASHES = 3
# One tick is 0.015 s, so at 67 frames a second of game time every frame is at most one tick: the game never has to
# catch up. Needs sv_cheats. Vsync stays on and fps_max is limited, whatever is tested.
# The weapon in hand would hide a part of the picture.
SETTINGS = {"sv_cheats": "1", "host_framerate": "67", "mat_vsync": "1", "fps_max": "165",
            "r_drawviewmodel": "0"}
ARGUMENTS = "-game garrysmod -multirun -insecure -novid -noworkshop -condebug -windowed -w 1280 -h 720 +volume 0 +sv_lan 1"
# With a second player both games have to go by the clock. They meet at a port that no other game here uses.
DUO = SETTINGS | {"host_framerate": "0"}
PORT = 27455

# What is added to a test's name for each, and how the game is started with it.
DX12 = " (dx12)"
RENDERERS = {"": "", DX12: "-shaderapi shaderapidx12 -forceallmips -no_texture_stream"}


class Results(collections.defaultdict):
    """{(test, round): what came of it}, and what was found out about the game."""
    def __init__(self):
        super().__init__(lambda: {"ended": False, "checks": [], "errors": [], "crash": None})
        self.inventory = {}
        self.starts = []


def read_log(results, log, position, suffix=""):
    """Adds the new whole lines of the log. Returns the position after them, the running test and the last kind."""
    running = kind = None
    if log.exists():
        with open(log, "rb") as file:
            file.seek(position)
            for line in file:
                if not line.endswith(b"\n"):
                    break
                position += len(line)
                record = json.loads(line)
                kind = record.pop("kind")
                name = record.pop("test", None)
                key = (name and name + suffix, record.pop("round", None))
                match kind:
                    case "begin":
                        results[key].update(ended=False, checks=[], errors=[])
                        running = key
                    case "check":
                        results[key]["checks"].append(record)
                    case "error":
                        results[key]["errors"].append(record["text"])
                    case "end":
                        results[key]["ended"] = True
                        running = (None, None)
                    case "inventory":
                        results.inventory |= record
    return position, running, kind


def address():
    """This computer's in its network: the game does not join 127.0.0.1."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        probe.connect(("192.0.2.1", 9))  # sends nothing
        return probe.getsockname()[0]


def start_game(settings, arguments):
    return Game(install.COPY / install.EXE, install.COPY, f"{ARGUMENTS} "
                + " ".join(f"+{k} {v}" for k, v in settings.items()) + " " + arguments)


def play(results, map_name, renderer, players, tests, rounds, seed, out, options):
    """One start of the game. Returns a description of how it went wrong, or None."""
    install.install(**options)
    (install.DATA / "request.json").write_text(json.dumps(
        {"tests": [name.removesuffix(renderer) for name in tests], "rounds": rounds, "seed": seed, "convars": results.convars}), "utf-8")
    console = install.MOD / "console.log"
    console.unlink(missing_ok=True)
    began = time.monotonic()
    settings = DUO if players else SETTINGS
    game = start_game(settings, f"{RENDERERS[renderer]} +maxplayers {2 if players else 1} "
                      f"+hostport {PORT} +map {map_name}")
    guest = None
    log, beat = install.DATA / "log.txt", install.DATA / "beat.txt"
    position, running, kind, since, problem = 0, None, None, began, None
    try:
        while kind != "finish":
            time.sleep(0.1)
            code = game.exited()
            position, now_running, now_kind = read_log(results, log, position, renderer)
            kind = now_kind or kind
            if now_running:
                running, since = now_running, time.monotonic()
                if running[0] == "probe.crash":
                    game.crash()
            if players and not guest and beat.exists():
                install.modules(players != "bare" and options.get("module", True))
                guest = start_game(settings, f"+connect {address()}:{PORT}")
            if code is not None:
                problem = f"crashed (exit code 0x{code:08x})"
            elif guest and guest.exited() is not None:
                problem = f"lost its second player, which crashed (exit code 0x{guest.exited():08x})"
            elif guest and not running and time.monotonic() - began > 2 * LOADING:
                problem = "was not joined"
            elif not beat.exists():
                if time.monotonic() - began > LOADING:
                    problem = "did not load"
            elif time.time() - beat.stat().st_mtime > SILENCE:
                problem = "hung"
            elif running and running[0] and time.monotonic() - since > TEST:
                problem = f"did not finish {running[0]} in {TEST} s"
            if problem:
                break
        else:
            found = [results.inventory.get("settings")]
            if guest:
                # Nothing is measured on its screen, and it joins before it may hide the weapon.
                found.append(results.inventory.get("guest", {}).get("settings", {})
                             | {"r_drawviewmodel": settings["r_drawviewmodel"]})
            if (results.inventory.get("dxLevel", 0) >= 120) != bool(renderer):
                raise install.SetupError(f"the game has the wrong renderer for{renderer or ' the default one'}")
            if any(s != settings for s in found):
                raise install.SetupError(f"the game runs with {found}, not {settings}")
            game.command("quit")
            code = game.exited(QUIT)
            if code is None:
                problem = "did not quit"
            elif code:
                problem = f"crashed while quitting (exit code 0x{code:08x})"
        if guest:
            game.active += guest.active
            game.samples += guest.samples
        start = {"map": map_name + renderer + " (two players)" * bool(players), "tests": len(tests), "problem": problem, "active": game.active,
                 "samples": game.samples}
        if problem:
            probe = running and (running[0] or "").startswith("probe.")
            dump = crash.find(game.pid if code is not None else guest.pid) if "crashed" in problem else None
            if dump:
                start["crash"] = crash.describe(dump)
                if probe:
                    dump.unlink()
                else:
                    shutil.move(dump, out / dump.name)
                    start["dump"] = dump.name
            name = f"console-{len(results.starts)}.log"
            if console.exists():
                shutil.copy(console, out / name)
                start["console"] = name
            if running and running[0]:
                where = f" at {start['crash']['at']}" if dump else ""
                results[running]["errors"].append(f"the game {problem}{where}")
                results[running]["crash"] = start
    finally:
        if guest:
            guest.stop()
        game.stop()
        for picture in install.DATA.glob("*.png"):
            shutil.copy(picture, out / f"{picture.stem}{renderer}.png")
    start["seconds"] = round(time.monotonic() - began, 1)
    results.starts.append(start)
    return problem


def run(results, tests, out, seed, rounds=1, **options):
    """`tests` is {name: what coverage.py read of it}. A crash costs the test that ran; the rest goes on."""
    by_start = collections.defaultdict(list)
    for name, test in tests.items():
        players = "bare" if name.startswith("multi.bare") else "two" if name.startswith("multi.") else ""
        by_start[test["map"], test.get("renderer", ""), players].append(name)
    for (map_name, renderer, players), left in by_start.items():
        for _ in range(CRASHES):
            problem = play(results, map_name, renderer, players, left, rounds, seed, out, options)
            left = [name for name in left if not any(
                results[name, r]["ended"] or results[name, r]["errors"] for r in range(1, rounds + 1))]
            if not problem or not left:
                break


def failures(results, tests, rounds=1):
    """{test: [why each failed round failed]}"""
    found = {}
    for name in tests:
        reasons = [r for r in (judge.verdict(results[name, i]) for i in range(1, rounds + 1)) if r]
        if reasons:
            found[name] = reasons
    return found
