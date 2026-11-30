-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- waterleveler_volumes.lua (shared)
-- The part of the script both realms need: the WLWater table and WLWater.Placement. The
-- server half is autorun/server/waterleveler_volumes.lua and the client half
-- (drawing) autorun/client/waterleveler_volumes.lua.
--
-- Volumes are created with the Water Volume tool (Tools > Construction) or
-- the waterleveler library. Debugging commands:
--   waterleveler_status         (server) hook status, counters, your water level
--   waterleveler_probe          (server) where your feet, waist and eyes are against the nearest
--                               volume (its box, its surface) and your water level
--   waterleveler_debug [0|1]    (server) prints the status of both realms, then every water trace
--                               near a volume, every small hull trace (shotgun pellets) and every
--                               point query just outside one, as the hooks answered them; runs the
--                               status again when stopped
--   waterleveler_explode        (server) explode where you look, through the normal
--                               explosion path (water explosion, sound, particles)
--   waterleveler_client_status  (client) client hook status, counters, where your eyes are
--   waterleveler_client_debug [0|1]  (client) the client's point queries near volumes (also
--                               started and stopped by waterleveler_debug)
--   waterleveler_material_info [material]  (client) how a material is wrapped for drawing
--   waterleveler_envmap_strength / waterleveler_envmap_contrast  (client convars) the
--                               reflection of world-water style materials
--   waterleveler_watch [0|1]    (client) print, once a second, what the client's water
--                               queries answer at your eyes (underwater muffling)
--
-- The volume is REAL to the engine's water logic (swimming, WaterLevel(),
-- OnEntityWaterLevelChanged, bullet splashes) because the module makes the engine report
-- CONTENTS_WATER for every point inside it and stops traces at its faces. The translucent
-- box you see (when the volume has a material) is only a client-side placeholder: there is
-- no real water surface shader.
WLWater = WLWater or {};
--- How far the collision box of a volume placed by `WLWater.Placement` reaches into the surface
--- it rests on. The client draws the bottom of the volume this much shorter. The engine tests
--- for water 0.1 below where a bullet hit the floor (1/32 above it), so this must exceed 0.13.
WLWater.ContactDepth = 0.25;
--- The colour of a liquid when it is drawn as a solid colour or outlined (also the Water Volume
--- tool's defaults and the debug view's colours): blue for water, green for slime.
--- Returns r, g, b (0-255).
function WLWater.LiquidColor(liquid)
    if tostring(liquid or ""):lower() == "slime" then return 90, 255, 120; end
    return 90, 190, 255;
end

--- Alpha of a solid-colour fill by default, and of the debug view's fill.
WLWater.FillAlpha = 110;
--- Where a volume of `size` (Vector) goes for the trace `tr`: it rests against the surface the
--- trace hit (floor, wall or ceiling), then moves by `offset` (a Vector, optional).
--- Returns mins, maxs, center. Shared by the tool's preview (client) and the spawn (server).
function WLWater.Placement(tr, size, offset)
    local half = size * 0.5;
    local n = tr.HitNormal;
    local center = tr.HitPos + Vector(n.x * half.x, n.y * half.y, n.z * half.z);
    if offset then center = center + offset; end
    local mins, maxs = center - half, center + half;
    -- A trace stops DIST_EPSILON (1/32) short of the surface it hit, on the open side, and a
    -- bullet's impact point is the same 1/32 off the surface. A box that began exactly at the
    -- trace's hit position would have that impact point on its very edge, where rounding
    -- decides whether it is "in the water" (and so whether there is a splash). The face that
    -- touches the surface reaches ContactDepth into it instead, like a brush.
    local depth = WLWater.ContactDepth;
    if n.x > 0.01 then
        mins.x = mins.x - depth;
    elseif n.x < -0.01 then
        maxs.x = maxs.x + depth;
    end

    if n.y > 0.01 then
        mins.y = mins.y - depth;
    elseif n.y < -0.01 then
        maxs.y = maxs.y + depth;
    end

    if n.z > 0.01 then
        mins.z = mins.z - depth;
    elseif n.z < -0.01 then
        maxs.z = maxs.z + depth;
    end
    return mins, maxs, center;
end
