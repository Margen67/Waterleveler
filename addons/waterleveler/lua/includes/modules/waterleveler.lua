-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- waterleveler: Lua library on top of the waterlevelercore binary module.
--   require("waterleveler")
-- Every function of the binary module is available unchanged (waterleveler.Set,
-- waterleveler.AddVolume, ...); the helpers below only add Vector-based
-- convenience on top. Server realm only: the client module's table is the global
-- waterlevelercore, which autorun/client/waterleveler.lua requires.
if not SERVER then return; end
if not util.IsBinaryModuleInstalled("waterlevelercore") then error("The Waterleveler server module is not installed. Get it from https://github.com/Margen67/Waterleveler", 0); end
require("waterlevelercore");
local core = waterlevelercore;
if not core then
    ErrorNoHalt("[waterleveler] waterlevelercore loaded but did not provide its table\n");
    return;
end

---@diagnostic disable-next-line: lowercase-global
waterleveler = waterleveler or {};
local lib = waterleveler;
for k, v in pairs(core) do
    lib[k] = v;
end

--- Raw module table, for anything the wrappers do not cover.
lib.Core = core;
--- true when the volumes are brushes in the engine (it answers point queries and traces itself).
function lib.IsAvailable()
    return core.HasBrushes();
end

--- Add a volume from two corner vectors (any order). `liquid` is "water" (default) or
--- "slime". Returns id | nil, err.
function lib.AddBox(a, b, liquid)
    return core.AddVolume(a.x, a.y, a.z, b.x, b.y, b.z, liquid);
end

--- Create a water volume from a position and a size.
---   pos    Vector, world position (see `anchor`)
---   size   Vector (x, y, z extents) or a number for a cube
---   anchor where `pos` sits on the box: "center" (default), "bottom" (centre of the
---          bottom face, so the surface is pos.z + size.z) or "mins" (lowest corner)
---   liquid "water" (default) or "slime"
--- Returns the volume id, or nil, err. Remove it with waterleveler.RemoveVolume(id).
function lib.CreateVolume(pos, size, anchor, liquid)
    if type(size) == "number" then size = Vector(size, size, size); end
    if not isvector(pos) or not isvector(size) then return nil, "CreateVolume needs a position Vector and a size (Vector or number)"; end
    if size.x <= 0 or size.y <= 0 or size.z <= 0 then return nil, "CreateVolume size must be positive"; end
    anchor = anchor or "center";
    local mins;
    if anchor == "center" then
        mins = pos - size * 0.5;
    elseif anchor == "bottom" then
        mins = Vector(pos.x - size.x * 0.5, pos.y - size.y * 0.5, pos.z);
    elseif anchor == "mins" then
        mins = pos;
    else
        return nil, "CreateVolume anchor must be \"center\", \"bottom\" or \"mins\"";
    end
    return core.AddVolume(mins.x, mins.y, mins.z, mins.x + size.x, mins.y + size.y, mins.z + size.z, liquid);
end

-- The numbers of the points in one list, or nothing if one is not a Vector.
local function flatten(points)
    local flat = {};
    for _, p in ipairs(points) do
        if not isvector(p) then return; end
        flat[#flat + 1] = p.x;
        flat[#flat + 1] = p.y;
        flat[#flat + 1] = p.z;
    end
    return flat;
end

--- Add a convex volume from a table of world-space Vectors: the hull of the points (at most 256
--- points, at most 128 faces, like a Hammer brush). `liquid` is "water" (default) or "slime".
--- Returns id, nx, ny, nz, dist (the surface plane: the most upward-facing face), or nil, err.
--- Remove it with waterleveler.RemoveVolume(id).
function lib.CreateHull(points, liquid)
    if type(points) ~= "table" then return nil, "CreateHull needs a table of Vectors"; end
    local flat = flatten(points);
    if not flat then return nil, "CreateHull points must be Vectors"; end
    return core.AddHull(flat, liquid);
end

--- Add a volume that is not convex: a table of hulls, each a table of world-space Vectors as for
--- CreateHull (at most 32 hulls). They may touch or overlap; the volume is wherever any of them
--- is, and one id removes all of them (waterleveler.RemoveVolume(id)). Returns id, nx, ny, nz,
--- dist (the surface plane: the most upward-facing face of any hull), or nil, err.
function lib.CreateHullGroup(hulls, liquid)
    if type(hulls) ~= "table" then return nil, "CreateHullGroup needs a table of tables of Vectors"; end
    local flats = {};
    for h, points in ipairs(hulls) do
        if type(points) ~= "table" then return nil, "CreateHullGroup needs a table of tables of Vectors"; end
        flats[h] = flatten(points);
        if not flats[h] then return nil, "CreateHullGroup points must be Vectors"; end
    end
    return core.AddHullGroup(flats, liquid);
end

--- Is the world position inside any volume?
function lib.InWater(pos)
    return core.PointInVolume(pos.x, pos.y, pos.z);
end
return lib;
