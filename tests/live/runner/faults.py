# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Deliberate faults, put into the copy of the addon only. A test that does not notice its fault is worth nothing."""

VOLUMES = "lua/autorun/{}/waterleveler_volumes.lua"
SHARED = "lua/autorun/waterleveler_volumes.lua"
TOOL = "lua/weapons/gmod_tool/stools/waterleveler.lua"
FAULTS = [
    {
        "name": "shapes turn the wrong way",
        "file": SHARED,
        "old": "y, z = y * cr - z * sr, y * sr + z * cr;",
        "new": "y, z = y * cr + z * sr, z * cr - y * sr;",
        "tests": ["water.shapes"],
    },
    {
        "name": "a limit of the density is gone",
        "file": SHARED,
        "old": "density = {-3000, 3000},",
        "new": "density = {-3000, 1e9},",
        "tests": ["options.fluid"],
    },
    {
        "name": "the density is ignored",
        "file": VOLUMES.format("server"),
        "old": "if box.fluid then e.WLFluidOptions = box.fluidOptions; end",
        "new": "",
        "tests": ["water.density"],
    },
    {
        "name": "cleaning up the map leaves the volumes",
        "file": VOLUMES.format("server"),
        "old": "    waterleveler.ClearVolumes();\n    boxes, parented",
        "new": "    boxes, parented",
        "tests": ["water.cleanup"],
    },
    {
        "name": "the tool's options have no limits",
        "file": TOOL,
        "old": 'true, true, "", l[1], l[2]);',
        "new": 'true, true, "");',
        "tests": ["options.client"],
    },
    {
        "name": "the warp option does nothing",
        "file": VOLUMES.format("client"),
        "old": "warpCvar:GetBool() and warped[material]",
        "new": "warped[material]",
        "tests": ["render.warp"],
    },
    {
        "name": "the fog goes on outside of the water",
        "file": VOLUMES.format("client"),
        "old": "if waterFog:GetInt() < 2 or",
        "new": "if true or",
        "tests": ["render.fog"],
    },
    {
        "name": "a new volume pushes out what is inside",
        "file": VOLUMES.format("server"),
        "old": "self:AddSolidFlags(FSOLID_NOT_SOLID);",
        "new": "",
        "tests": ["physics.made"],
    },
    {
        "name": "a fluid takes no options",
        "file": VOLUMES.format("server"),
        "old": "opts.fluidOptions = table.Copy(opts.fluidOptions or {});",
        "new": "opts.fluidOptions = {};",
        "tests": ["physics.settings", "physics.balls", "physics.density", "physics.drift"],
    },
    {
        "name": "players are carried the wrong way",
        "file": VOLUMES.format("server"),
        "old": "waterleveler.SetVolumeCurrent(id, current.x, current.y, current.z)",
        "new": "waterleveler.SetVolumeCurrent(id, current.y, current.x, current.z)",
        "tests": ["physics.swimmers"],
    },
    {
        "name": "the fluid stays where it was made",
        "file": VOLUMES.format("server"),
        "old": "e:GetPhysicsObject():UpdateShadow(pos, ang, tick);",
        "new": "",
        "tests": ["physics.parents"],
    },
    {
        "name": "an entity floats in its own water once its mass changes",
        "file": VOLUMES.format("server"),
        "old": "if b.floats and not sunk[parent] then",
        "new": "if false then",
        "tests": ["physics.carried"],
    },
    {
        "name": "copies leave their volumes behind",
        "file": VOLUMES.format("server"),
        "old": "if #volumes > 0 then",
        "new": "if false then",
        "tests": ["physics.copies"],
    },
]
# What the runner itself must notice: a part of the reason it has to give.
PROBES = {
    "probe.pass": None,
    "probe.wrong": "one: 1, expected equal 2",
    "probe.nothing": "it measured nothing",
    "probe.error": "on purpose",
    "probe.client": "on purpose",
    "probe.crash": "crashed (exit code 0xc0000005) at 0x10",
    "probe.hang": "hung",
}
