-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Volumes as water to the engine: contents, traces, water level, buoyancy, and what is left of them.
local live = WLLive;
local function isWater(pos, contents)
    return bit.band(util.PointContents(pos), contents or CONTENTS_WATER) ~= 0;
end

-- How far inside of each shape a point is (below 0: outside), from what the shapes are described as and not from
-- the addon's own geometry. x, y, z are from the middle, and hx, hy, hz half the size.
local function boxDepth(x, y, z, x1, y1, z1, x2, y2, z2)
    return math.min(x - x1, x2 - x, y - y1, y2 - y, z - z1, z2 - z);
end

local function boxes(list)
    return function(x, y, z, hx, hy, hz)
        local best = -math.huge;
        for _, b in ipairs(list) do
            best = math.max(best, boxDepth(x, y, z, b[1] * hx, b[2] * hy, b[3] * hz, b[4] * hx, b[5] * hy, b[6] * hz));
        end
        return best;
    end;
end

local third = 1 / 3;
local depths = {
    box = boxes({{-1, -1, -1, 1, 1, 1}}),
    -- The apex is in the middle of the +Y side.
    triangle = function(x, y, z, hx, hy, hz)
        local side = (hx * (hy - y) / (2 * hy) - math.abs(x)) * 2 * hy / math.sqrt(4 * hy * hy + hx * hx);
        return math.min(side, y + hy, hz - math.abs(z));
    end,
    diamond = function(x, y, z, hx, hy, hz) return math.min(hx - math.abs(x), (1 - math.abs(y) / hy - math.abs(z) / hz) * hy * hz / math.sqrt(hy * hy + hz * hz)); end,
    -- From half the height at -Y to all of it at +Y.
    slope = function(x, y, z, hx, hy, hz)
        local top = ((y / hy + 1) * hz * 0.5 - z) * 2 * hy / math.sqrt(4 * hy * hy + hz * hz);
        return math.min(top, hx - math.abs(x), hy - math.abs(y), z + hz);
    end,
    l = boxes({{-1, -1, -1, 1, 0, 1}, {-1, -1, -1, 0, 1, 1}}),
    step = boxes({{-1, -1, -1, 1, 1, -third}, {-third, -1, -1, 1, 1, third}, {third, -1, -1, 1, 1, 1}}),
    u = boxes({{-1, -1, -1, 1, 0, 1}, {-1, -1, -1, -third, 1, 1}, {third, -1, -1, 1, 1, 1}}),
    ring = boxes({{-1, -1, -1, 1, -third, 1}, {-1, third, -1, 1, 1, 1}, {-1, -1, -1, -third, 1, 1}, {third, -1, -1, 1, 1, 1}})
};

local size = Vector(200, 160, 120);
-- A volume of this shape. Returns what WLWater's functions do.
local function turned(shape, ang)
    local points, _, _, _, _, hulls = WLWater.ShapeHull(shape, size, ang.p, ang.y, ang.r);
    local placed = {};
    for h, hull in ipairs(hulls or {points or {}}) do
        placed[h] = {};
        for i, p in ipairs(hull) do
            placed[h][i] = p + live.Air;
        end
    end
    return WLWater.SpawnHullGroup(nil, placed);
end

live.Server("water.shapes", "gm_flatgrass", {"WLWater.Shapes", "WLWater.ShapeHull", "WLWater.SpawnHull", "WLWater.SpawnHullGroup", "waterleveler.CreateHull", "waterleveler.CreateHullGroup"}, function()
    for _, shape in ipairs(WLWater.Shapes) do
        local depth = depths[shape];
        live.Equal(shape .. " is known to this test", depth ~= nil, true);
        for turn = 1, depth and 3 or 0 do
            local ang = turn == 1 and Angle() or Angle(live.Random(-180, 180), live.Random(-180, 180), live.Random(-180, 180));
            local name = ("%s turned by %.3f %.3f %.3f"):format(shape, ang.p, ang.y, ang.r);
            local _, err, entity = turned(shape, ang);
            live.Equal(name .. ": made", err, nil);
            local inside, outside, wrong = 0, 0, 0;
            for _ = 1, 500 do
                local p = Vector(live.Random(-120, 120), live.Random(-100, 100), live.Random(-80, 80));
                local d = depth(p.x, p.y, p.z, size.x * 0.5, size.y * 0.5, size.z * 0.5);
                -- Not where rounding decides.
                if math.abs(d) > 0.5 then
                    local place = LocalToWorld(p, Angle(), live.Air, ang);
                    local water = isWater(place);
                    local isInside = d > 0;
                    if isInside then
                        inside = inside + 1;
                    else
                        outside = outside + 1;
                    end

                    if water ~= isInside then wrong = wrong + 1; end
                end
            end

            live.Above(name .. ": points inside", inside, 30);
            live.Above(name .. ": points outside", outside, 30);
            live.Equal(name .. ": wrong points", wrong, 0);
            if entity then entity:Remove(); end
            live.Wait(2);
        end
    end
end);

-- Turned by nearly right angles, a side of a shape faces up a little: water over it is too thin for a physics object.
live.Server("water.slivers", "gm_flatgrass", {"waterleveler.HullPieces"}, function()
    local function nearlyRight()
        return math.floor(live.Random(-2, 2.99)) * 90 + live.Random(-1, 1) * live.Random(0, 1);
    end

    for _, shape in ipairs(WLWater.Shapes) do
        for turn = 1, 16 do
            -- The first is one that was refused.
            local ang = turn == 1 and Angle(-156.216, 174.439, 179.774) or Angle(nearlyRight(), nearlyRight(), nearlyRight());
            local _, err, entity = turned(shape, ang);
            live.Equal(("%s turned by %.3f %.3f %.3f: made"):format(shape, ang.p, ang.y, ang.r), err, nil);
            if entity then entity:Remove(); end
            live.Wait();
        end
    end
end);

live.Server("water.traces", "gm_flatgrass", {"WLWater.Spawn", "waterleveler.AddVolume"}, function()
    local half = Vector(100, 80, 60);
    live.Box(live.Air - half, live.Air + half);
    for _, axis in ipairs({"x", "y", "z"}) do
        for sign = -1, 1, 2 do
            local out = Vector();
            out[axis] = sign;
            local function trace(from, to, mask)
                return util.TraceLine({
                    start = live.Air + from,
                    endpos = live.Air + to,
                    mask = mask
                });
            end

            local name = axis .. (sign > 0 and "+" or "-");
            local tr = trace(out * 300, Vector(), MASK_WATER);
            live.Equal(name .. " hit", tr.Hit, true);
            live.Near(name .. " distance", tr.HitPos:Distance(live.Air), half[axis], 0.1);
            live.Near(name .. " normal", tr.HitNormal:Dot(out), 1, 1e-3);
            live.Equal(name .. " is not solid", trace(out * 300, Vector(), MASK_SOLID).Hit, false);
            live.Equal(name .. " beside it", trace(out * 300, out * (half[axis] + 1), MASK_WATER).Hit, false);
        end
    end
end);

live.Server("water.liquids", "gm_flatgrass", {"WLWater.IsSlime"}, function()
    for liquid, contents in pairs({
        water = CONTENTS_WATER,
        slime = CONTENTS_SLIME
    }) do
        local entity = live.Box(live.Air - Vector(50, 50, 50), live.Air + Vector(50, 50, 50), {
            liquid = liquid
        });

        live.Equal(liquid .. " water bit", isWater(live.Air), liquid == "water");
        live.Equal(liquid .. " slime bit", isWater(live.Air, CONTENTS_SLIME), liquid == "slime");
        live.Equal(liquid .. " above it", isWater(live.Air + Vector(0, 0, 51), contents), false);
        entity:Remove();
        live.Wait(2);
        live.Equal(liquid .. " removed", isWater(live.Air, contents), false);
    end
end);

-- The player's water level with the feet this far below the surface, as one text.
local function levels(ply, surface)
    local found = {};
    for depth = -4, 84, 4 do
        live.Move(ply, surface - Vector(0, 0, depth + 0.5));
        live.Wait(3);
        found[#found + 1] = ply:WaterLevel();
    end
    return table.concat(found);
end

local poolDepth = 100;
-- A volume in the air over the map's water, as deep as that is at least. Returns both surfaces.
local function beside(opts)
    local pool = live.Pool(poolDepth);
    local surface = pool + Vector(0, 0, 700);
    local entity = live.Box(surface - Vector(300, 300, poolDepth * 3), surface + Vector(300, 300, 0), opts);
    return pool, surface, entity;
end

live.Server("water.level", "gm_construct", {"Player water level"}, function()
    local pool, surface, entity = beside();
    local ply = live.Player();
    local native, own = levels(ply, pool), levels(ply, surface);
    live.Equal("the map's water has every level", native:find("0+1+2+3+") ~= nil, true);
    live.Equal("the same levels in a volume", own, native);
    entity:Remove();
    live.Equal("none without it", levels(ply, surface), ("0"):rep(#own));
end);

-- How deep the middle of a crate floats below the surface: the median of several that were dropped differently,
-- since where one comes to rest depends on how it fell. They are made together, and go through each other.
local function floatDepth(surface, drops, group)
    local props, sums = {}, {};
    for i = 1, drops do
        local offset = Vector(live.Random(-10, 10), live.Random(-10, 10), live.Random(10, 30));
        props[i] = live.Prop(surface + offset, Angle(live.Random(-30, 30), live.Random(-180, 180), live.Random(-30, 30)));
        props[i]:SetCollisionGroup(group or COLLISION_GROUP_NONE);
        sums[i] = 0;
    end

    live.Wait(600);
    for _ = 1, 200 do
        for i, prop in ipairs(props) do
            sums[i] = sums[i] + (surface.z - prop:WorldSpaceCenter().z) / 200;
        end

        live.Wait();
    end

    for _, prop in ipairs(props) do
        prop:Remove();
    end
    return live.Median(sums);
end

live.Server("water.buoyancy", "gm_construct", {"waterleveler.AttachFluid"}, function()
    local pool, surface, entity = beside();
    local native = floatDepth(pool, 9);
    live.Near("as deep as in the map's water", floatDepth(surface, 9), native, 1.5);
    entity:Remove();
    live.Wait(2);
    beside({
        fluid = false
    });

    live.Above("without buoyancy it sinks", floatDepth(surface, 3), native + 100);
end);

-- Props that collide with nothing but the world, as the No Collide tool makes them.
live.Server("water.nocollide", "gm_construct", {}, function()
    local pool, surface, entity = beside();
    local group = COLLISION_GROUP_WORLD;
    local native = floatDepth(pool, 9, group);
    live.Below("the crate floats in the map's water", native, 20);
    live.Near("as deep as in the map's water", floatDepth(surface, 9, group), native, 1.5);
    entity:Remove();
    live.Wait(2);
    -- One that is held there before the volume is made, and then let go.
    local prop = live.Prop(surface - Vector(0, 0, 50), Angle(20, 30, 10));
    prop:SetCollisionGroup(group);
    prop:GetPhysicsObject():EnableMotion(false);
    live.Wait(5);
    _, _, entity = beside();
    live.Wait(5);
    prop:GetPhysicsObject():EnableMotion(true);
    prop:GetPhysicsObject():Wake();
    live.Wait(800);
    -- How deep a single one comes to rest depends on how it lies.
    live.Below("one that was there before the volume floats", surface.z - prop:WorldSpaceCenter().z, 30);
    entity:Remove();
    live.Wait(2);
    beside({
        fluid = false
    });

    live.Above("without buoyancy it sinks", floatDepth(surface, 3, group), native + 100);
end);

live.Server("water.density", "gm_flatgrass", {"option density of a volume's fluid"}, function()
    local depth = {};
    for i, density in ipairs({1000, 1600, 2500}) do
        local entity = live.Box(live.Air - Vector(300, 300, 400), live.Air + Vector(300, 300, 0), {
            fluidOptions = {
                density = density
            }
        });

        depth[i] = floatDepth(live.Air, 9);
        entity:Remove();
        live.Wait(2);
    end

    live.Above("denser water carries higher", depth[1] - depth[2], 2);
    live.Above("and higher still", depth[2] - depth[3], 2);
    live.Effect("density", depth[1], depth[3], 4);
end);

live.Server("water.capacity", "gm_flatgrass", {"waterleveler.VolumeCount", "waterleveler.BrushCount"}, function()
    local function at(i)
        return live.Air + Vector(i % 16 * 40, math.floor(i / 16) * 40, 0);
    end

    local function add(i)
        return WLWater.Spawn(nil, at(i) - Vector(10, 10, 10), at(i) + Vector(10, 10, 10), {
            fluid = false
        });
    end

    local made = 0;
    for i = 0, 255 do
        if add(i) then made = made + 1; end
    end

    live.Equal("volumes made", made, 256);
    live.Equal("volumes counted", waterleveler.VolumeCount(), 256);
    local id, err = add(256);
    live.Equal("one more is refused", id, nil);
    live.Equal("with a reason", isstring(err), true);
    local water, dry = 0, 0;
    for i = 0, 255 do
        if isWater(at(i)) then water = water + 1; end
        if not isWater(at(i) + Vector(20, 0, 0)) then dry = dry + 1; end
    end

    live.Equal("of them water", water, 256);
    live.Equal("dry between them", dry, 256);
end);

live.Server("water.remove", "gm_flatgrass", {"waterleveler.RemoveVolume", "waterleveler.DetachFluid", "waterleveler.FluidCount"}, function()
    for i = 1, 20 do
        local entity = live.Box(live.Air - Vector(100, 100, 100), live.Air + Vector(100, 100, 100));
        for _ = 1, 3 do
            live.Prop(live.Air + Vector(live.Random(-60, 60), live.Random(-60, 60), live.Random(0, 120)));
        end

        live.Wait(math.floor(live.Random(1, 40)));
        entity:Remove();
        live.Wait(2);
        live.Equal("removed " .. i, isWater(live.Air), false);
        live.Equal("fluids after " .. i, waterleveler.FluidCount(), 0);
    end
end);

live.Server("water.cleanup", "gm_flatgrass", {"hook PostCleanupMap", "waterleveler.ClearVolumes"}, function()
    live.Box(live.Air - Vector(50, 50, 50), live.Air + Vector(50, 50, 50));
    live.Equal("there before", isWater(live.Air), true);
    game.CleanUpMap();
    live.Wait(2);
    live.Equal("gone after", isWater(live.Air), false);
    live.Equal("volumes", waterleveler.VolumeCount(), 0);
end);

live.Server("water.invalid", "gm_flatgrass", {"waterleveler.CreateVolume", "waterleveler.AddBox", "waterleveler.AddHull", "waterleveler.AddHullGroup"}, function()
    local nan, inf = 0 / 0, math.huge;
    local lib = waterleveler;
    local function refused(name, f, ...)
        local ok, result = pcall(f, ...);
        -- An error is a refusal too.
        live.Equal(name .. " is refused", not ok or not result, true);
    end

    refused("AddVolume nan", lib.AddVolume, nan, 0, 0, 10, 10, 10);
    refused("AddVolume inf", lib.AddVolume, -inf, 0, 0, inf, 10, 10);
    refused("AddVolume text", lib.AddVolume, "a", 0, 0, 10, 10, 10);
    refused("AddVolume nothing", lib.AddVolume);
    refused("AddHull empty", lib.AddHull, {});
    refused("AddHull flat", lib.AddHull, {0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0});
    refused("AddHull odd count", lib.AddHull, {0, 0, 0, 10});
    refused("AddHull nan", lib.AddHull, {nan, 0, 0, 10, 0, 0, 0, 10, 0, 0, 0, 10});
    refused("AddHullGroup empty", lib.AddHullGroup, {});
    refused("AddHullGroup of nothing", lib.AddHullGroup, {{}});
    refused("CreateVolume size 0", lib.CreateVolume, Vector(), 0);
    refused("CreateVolume negative", lib.CreateVolume, Vector(), Vector(10, -10, 10));
    refused("CreateVolume anchor", lib.CreateVolume, Vector(), 10, "nowhere");
    refused("CreateHull no Vectors", lib.CreateHull, {1, 2, 3, 4});
    refused("RemoveVolume unknown", lib.RemoveVolume, 99999);
    refused("MoveVolume unknown", lib.MoveVolume, 99999, {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0});
    refused("SetVolumeCurrent unknown", lib.SetVolumeCurrent, 99999, 1, 0, 0);
    refused("DetachFluid unknown", lib.DetachFluid, 99999);
    live.Equal("volumes", lib.VolumeCount(), 0);
    lib.ClearVolumes();
    -- The control: the same calls with something right.
    local id = lib.AddVolume(0, 0, 0, 10, 10, 10);
    live.Equal("a right one is made", isnumber(id), true);
    live.Equal("and removed", lib.RemoveVolume(id) ~= false, true);
end);
