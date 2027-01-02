# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""A copy of the game that is kept apart from the user's own.

Large folders that the game only reads are links to the real ones, made for a run and removed after it. Everything
the game may write to is the copy's own, and the video settings in the registry are put back.
"""
import _winapi
import filecmp
import json
import msvcrt
import os
import pathlib
import shutil
import struct
import subprocess
import winreg

REPO = pathlib.Path(__file__).resolve().parents[3]
GAME = pathlib.Path(os.environ.get("GMOD_DIR") or r"C:\Program Files (x86)\Steam\steamapps\common\GarrysMod\garrysmod").parent
# Not in the repository: a `git clean` must never meet the links.
HOME = pathlib.Path(os.environ.get("WL_LIVE_DIR") or pathlib.Path.home() / ".cache" / "waterleveler-live")
# The dev branch, else x86-64: each has a copy of its own.
DEV = (GAME / "gmod_win64.exe").exists()
EXE = "gmod_win64.exe" if DEV else "bin/win64/gmod.exe"
COPY = HOME / ("game" if DEV else "game-x86-64")
MOD = COPY / "garrysmod"
DATA = MOD / "data" / "wl_live"
REGISTRY = r"Software\Valve\Source\garrysmod"
SAVED = HOME / "registry.json"

LINKS = ["platform", "sourceengine"] + ["garrysmod/" + d for d in (
    "backgrounds", "bin", "fallbacks", "gamemodes", "html", "materials", "media", "models", "particles", "resource",
    "scenes", "shaders")]
CONFIGS = ("config_default.cfg", "game.cfg", "mapcycle.txt", "mount.cfg", "mountdepots.txt", "settings_default.scr",
           "skill*.cfg", "valve.rc")


class SetupError(Exception):
    """The suite itself cannot run."""


def dx12():
    """Whether shaderapidx12 is installed. It does not support the x86-64 branch, where its files can be left over."""
    return DEV and (GAME / "bin" / "win64" / "shaderapidx12.dll").exists()


def dupe2():
    """Advanced Duplicator 2 from the Workshop, if the user has it."""
    return next(GAME.parents[1].glob("workshop/content/4000/773402917/*.gma"), None)


def unpack(gma, target):
    """The Lua of an addon from the Workshop. Nothing is written outside `target`."""
    data, at = gma.read_bytes(), 21
    if data[:4] != b"GMAD":
        raise SetupError(f"{gma} is not an addon")

    def text():
        nonlocal at
        start, at = at, data.index(b"\0", at) + 1
        return data[start:at - 1].decode("utf-8", "replace")

    while data[4] > 1 and text():
        pass  # the content it needs
    for _ in range(3):
        text()  # its name, description and author
    at += 4
    files = []
    while struct.unpack_from("<I", data, at)[0]:
        at += 4
        name = text()
        files.append((name, struct.unpack_from("<q", data, at)[0]))
        at += 12
    at += 4
    for name, size in files:
        path = (target / name).resolve()
        if path.suffix == ".lua" and path.is_relative_to(target.resolve()):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data[at:at + size])
        at += size


def lock():
    HOME.mkdir(parents=True, exist_ok=True)
    handle = open(HOME / "lock", "w")
    try:
        msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)  # the system lets go of it when this process dies
    except OSError:
        raise SetupError("another run is in progress") from None
    return handle


def copy(source, target, link=False):
    if target.exists() and filecmp.cmp(source, target, shallow=True):
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    target.unlink(missing_ok=True)
    if link:
        try:
            return os.link(source, target)
        except OSError:
            pass  # another drive
    shutil.copy2(source, target)


def copy_tree(source, target, skip=()):
    for path in source.rglob("*"):
        relative = path.relative_to(source)
        if path.is_file() and relative.parts[0] not in skip:
            copy(path, target / relative)


def links(on):
    for name in LINKS:
        target = COPY / name
        if os.path.isjunction(target):
            os.rmdir(target)  # the link only, never what is in it
        if on and (GAME / name).is_dir():
            target.parent.mkdir(parents=True, exist_ok=True)
            _winapi.CreateJunction(str(GAME / name), str(target))


def read_registry(path=REGISTRY):
    """Every value below the key, as {key: {name: [value, type]}}."""
    found = {}
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
            keys, values, _ = winreg.QueryInfoKey(key)
            found[path] = {n: [v, t] for n, v, t in (winreg.EnumValue(key, i) for i in range(values))
                           if isinstance(v, (int, str))}
            names = [winreg.EnumKey(key, i) for i in range(keys)]
    except FileNotFoundError:
        return found
    for name in names:
        found |= read_registry(path + "\\" + name)
    return found


def restore_registry():
    if not SAVED.exists():
        return
    saved = json.loads(SAVED.read_text("utf-8"))
    for path, values in read_registry().items():
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, access=winreg.KEY_SET_VALUE) as key:
            for name, now in values.items():
                before = saved.get(path, {}).get(name)
                if before is None:
                    winreg.DeleteValue(key, name)
                elif before != now:
                    winreg.SetValueEx(key, name, 0, before[1], before[0])
    SAVED.unlink()


def modules(on):
    """Without it a game that starts has none. One that runs keeps its own."""
    for path in (MOD / "lua" / "bin").glob("gm*_waterlevelercore_win64.dll" + ".off" * on):
        path.replace(path.with_name(path.name.removesuffix(".off") + ".off" * (not on)))


def close():
    links(False)
    modules(True)
    restore_registry()


def prepare(build=True):
    close()  # what a run that died has left
    if not (GAME / EXE).exists():
        raise SetupError(f"no 64-bit Garry's Mod in {GAME} (set GMOD_DIR to its garrysmod folder)")
    SAVED.write_text(json.dumps(read_registry()), "utf-8")
    for name in (EXE, "steam_appid.txt"):
        copy(GAME / name, COPY / name)
    copy_tree(GAME / "bin", COPY / "bin")
    source = GAME / "garrysmod"
    for pattern in ("*.vpk", "gameinfo.txt", "*.inf", "*.ver", "*.vbsp", "*.rad"):
        for path in source.glob(pattern):
            copy(path, MOD / path.name, link=path.suffix == ".vpk")
    for path in source.glob("maps/gm_*.*"):
        copy(path, MOD / "maps" / path.name, link=True)
    for pattern in CONFIGS:
        for path in (source / "cfg").glob(pattern):
            copy(path, MOD / "cfg" / path.name)
    copy_tree(source / "settings", MOD / "settings")
    copy_tree(source / "lua", MOD / "lua", skip=("bin",))
    if build or not (MOD / "lua" / "bin").is_dir():
        done = subprocess.run(["pwsh", "-NoProfile", "-File", REPO / "build.ps1", "-GmodDir", MOD], capture_output=True,
                              encoding="utf-8", errors="replace")
        if done.returncode:
            raise SetupError("the build failed:\n" + (done.stdout + done.stderr)[-3000:])
    links(True)


def install(faults=(), module=True):
    """The addon as it is in the repository (but for `faults`) and the tests, for one start of the game."""
    for source, name in ((REPO / "addons" / "waterleveler", "waterleveler"), (REPO / "tests" / "live", "wl_live")):
        target = MOD / "addons" / name
        if target.exists():
            shutil.rmtree(target)
        shutil.copytree(source / "lua", target / "lua")
    other = MOD / "addons" / "advdupe2"
    if other.exists():
        shutil.rmtree(other)
    if dupe2():
        unpack(dupe2(), other)
    for fault in faults:
        path = MOD / "addons" / "waterleveler" / fault["file"]
        text = path.read_bytes().decode("utf-8").replace("\r\n", "\n")
        if text.count(fault["old"]) != 1:
            raise SetupError(f"fault {fault['name']}: its text is in {fault['file']} {text.count(fault['old'])} times")
        path.write_bytes(text.replace(fault["old"], fault["new"]).encode("utf-8"))
    modules(True)
    if not module:
        modules(False)
    for name in ("config.cfg", "client.vdf", "server.vdf"):  # every start has the default settings
        (MOD / "cfg" / name).unlink(missing_ok=True)
    if DATA.exists():
        shutil.rmtree(DATA)
    DATA.mkdir(parents=True)
