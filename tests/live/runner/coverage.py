# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""What there is to test, from the source and the running game, against what the tests say they cover.

An option counts as tested only if a test measured a difference between two values of it. That it takes a value says
nothing.
"""
import re

from . import judge
from .install import REPO

LUA = REPO / "addons" / "waterleveler" / "lua"
TESTS = REPO / "tests" / "live" / "lua" / "wl_live" / "tests"
# The tool's functions are reached through its clicks and menu.
SOURCE = {
    "hook": r'hook\.Add\("(\w+)"',
    "message": r'util\.AddNetworkString\("(\w+)"',
    "command": r'concommand\.Add\("(\w+)"',
}


def tests():
    """{name: {"map", "covers"}}, from the lines that register them."""
    found = {}
    for path in sorted(TESTS.glob("*.lua")):
        for name, map_name, covers in re.findall(r'live\.(?:Server|Client|Duo)\("([\w.]+)", "(\w+)", \{([^}]*)\}',
                                                 path.read_text("utf-8")):
            found[name] = {"map": map_name, "covers": re.findall(r'"([^"]*)"', covers)}
    return found


def source():
    return {path: path.read_text("utf-8") for path in sorted(LUA.rglob("*.lua"))}


def convars():
    """Those that are not the tool's, by the side that makes them."""
    found = {"client": [], "server": []}
    for path, text in source().items():
        found["client"] += re.findall(r'CreateClientConVar\("(\w+)"', text)
        found["server"] += re.findall(r'CreateConVar\("(\w+)"', text)
    return {side: [n for n in names if n != "waterleveler_"] for side, names in found.items()}


def table(results, passed, chosen):
    """{kind: {item: "effect seen" | "tested" | "only set" | "no test"}}"""
    covered = {c for name in passed for c in chosen[name]["covers"]}
    effects = {c["name"] for (name, _), r in results.items() if name in passed for c in r["checks"]
               if c["op"] == "effect" and judge.holds(c)}
    found = results.inventory
    options = {*found.get("clientConvars", []), *results.convars["client"], *results.convars["server"]}
    items = {
        "option": options,
        "function": {f"waterleveler.{n}" for n in found.get("library", [])}
                    | {f"WLWater.{n}" for n in found.get("script", [])}
                    | {f"waterlevelercore.{n} (client)" for n in found.get("clientModule", [])},
    }
    for kind, pattern in SOURCE.items():
        items[kind] = {f"{kind} {n}" for text in source().values() for n in re.findall(pattern, text)}

    def state(item, kind):
        if item in effects:
            return "effect seen"
        if kind == "option":
            return "only set" if {"options.client", "options.server"} & set(passed) else "no test"
        return "tested" if item in covered else "no test"

    return {kind: {item: state(item, kind) for item in sorted(names)} for kind, names in items.items()}
