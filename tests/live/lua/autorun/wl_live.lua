-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The live tests (tests/live/README.md). run.py puts this in a copy of the game.
if not file.Exists("wl_live/request.json", "DATA") then return; end
AddCSLuaFile();
AddCSLuaFile("wl_live/lib.lua");
include("wl_live/lib.lua");
for _, name in ipairs(file.Find("wl_live/tests/*.lua", "LUA")) do
    AddCSLuaFile("wl_live/tests/" .. name);
    include("wl_live/tests/" .. name);
end
