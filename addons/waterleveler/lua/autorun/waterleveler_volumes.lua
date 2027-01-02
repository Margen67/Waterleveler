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
--   waterleveler_explode        (server) explode where you look, through the normal
--                               explosion path
--   waterleveler_client_status  (client) client status, where your eyes are
--   waterleveler_material_info [material]  (client) how a material is wrapped for drawing
--   waterleveler_water_fog      (client convar) fog in the water
--
-- The volume is REAL to the engine's water logic (swimming, WaterLevel(),
-- OnEntityWaterLevelChanged, bullet splashes) because the module adds it to the map's
-- collision data as a water brush. What you see of it (when the volume has a material) is drawn by the
-- client half, as the game's own water where the material is that.
WLWater = WLWater or {};
--- How far the collision box of a volume placed by `WLWater.Placement` reaches into the surface
--- it rests on. The client draws the bottom of the volume this much shorter. The engine tests
--- for water 0.1 below where a bullet hit the floor (1/32 above it), so this must exceed 0.13.
WLWater.ContactDepth = 0.25;
--- Whether `liquid` names slime (any other value is water).
function WLWater.IsSlime(liquid)
    return tostring(liquid):lower() == "slime";
end

--- The debug view's colours: blue for water,
--- green for slime. `outline` asks for the outline's colour. Returns r, g, b (0-255).
function WLWater.DebugColor(liquid, outline)
    if WLWater.IsSlime(liquid) then
        if outline then return 0, 255, 0; end
        return 90, 255, 120;
    end
    return 90, 190, 255;
end

--- The material a liquid starts with: what a map's water brush of that liquid uses.
function WLWater.DefaultMaterial(liquid)
    if WLWater.IsSlime(liquid) then return "nature/water_movingplane_dx70"; end
    return "gm_construct/water_13";
end

--- How far above the bottom of the box mins..maxs the bottom face is drawn: clear of the floor
--- it rests on, which it would flicker against.
---@param mins Vector
---@param maxs Vector
---@return number
function WLWater.BottomGap(mins, maxs)
    return WLWater.ContactDepth + math.min(1, (maxs.z - mins.z) * 0.25);
end

--- The limits of the fluid options (`waterleveler.AttachFluid`). Density is in kg/m³: with more
--- than 3000, vphysics throws the lightest props (150 kg/m³) out of the fluid. At 0 it ignores
--- the fluid, and below 0 the fluid pushes props down. With less viscosity than this its numbers overflow in time, which crashes the
--- game. The current is per axis.
WLWater.FluidLimits = {
    density = {-3000, 3000},
    damping = {-10, 10},
    friction = {-10, 10},
    torque = {-10, 10},
    viscosity = {-0.1, 10},
    viscosityinput = {-10, 10},
    balldamping = {-1, 1},
    currentx = {-1000, 1000},
    currenty = {-1000, 1000},
    currentz = {-1000, 1000},
};

--- The density of a liquid: that of the game's own water and slime.
function WLWater.LiquidDensity(liquid)
    return WLWater.IsSlime(liquid) and 2000 or 1000;
end

--- Fluid options from a source that may hold anything (a player's tool, a saved volume): the
--- numbers that are any, within the limits. The rest is left to the defaults.
---@param options table
---@return table
function WLWater.CleanFluid(options)
    ---@type table<string, number|boolean>
    local clean = {
        aerodynamics = options.aerodynamics == true
    };

    for name, limit in pairs(WLWater.FluidLimits) do
        local value = tonumber(options[name]);
        if value and value == value then clean[name] = math.Clamp(value, limit[1], limit[2]); end
    end
    return clean;
end

--- The colors a volume can have instead of its material's, and the limit of its fog's distances.
WLWater.LookColors = {"fogColor", "refractColor", "reflectColor"};
WLWater.MaxFog = 32768;
--- The numbers a volume can have instead of its material's, in the order they are sent, and their limits. The
--- amounts are the shader's ($refractamount, $reflectamount; those of the games' materials are up to 10),
--- and the size and speed of the ripples are multiples of the material's own.
WLWater.LookNumbers = {"refractAmount", "reflectAmount", "rippleSize", "rippleSpeed"};
WLWater.LookLimits = {
    refractAmount = {0, 10},
    reflectAmount = {0, 10},
    rippleSize = {0.1, 10},
    rippleSpeed = {0, 10}
};

--- What the tool starts with: the fog and colors of gm_construct/water_13.
WLWater.DefaultLook = {
    fogColor = Color(7, 58, 66),
    refractColor = Color(255, 255, 255),
    reflectColor = Color(255, 255, 255),
    fogStart = 0,
    fogEnd = 1024
};

--- The fog and colors from a source that may hold anything: `fogColor`, `refractColor` and `reflectColor`
--- (Colors), `fogStart` and `fogEnd` (units): what is missing is as in the default material. Those of
--- `WLWater.LookNumbers` stay missing: the volume's own material decides. Nil for none.
---@param look any
---@return table?
function WLWater.CleanLook(look)
    if not istable(look) then return; end
    local default = WLWater.DefaultLook;
    ---@param value any
    ---@param other number?
    ---@param min number
    ---@param max number
    ---@return any
    local function number(value, other, min, max)
        value = tonumber(value);
        return value and math.abs(value) < math.huge and math.Clamp(value, min, max) or other;
    end

    ---@type table<string, number|Color>
    local clean = {
        fogStart = number(look.fogStart, default.fogStart, -WLWater.MaxFog, WLWater.MaxFog - 1),
        fogEnd = number(look.fogEnd, default.fogEnd, -WLWater.MaxFog, WLWater.MaxFog)
    };

    for _, name in ipairs(WLWater.LookColors) do
        local c = istable(look[name]) and look[name] or default[name];
        clean[name] = Color(number(c.r, 255, 0, 255), number(c.g, 255, 0, 255), number(c.b, 255, 0, 255));
    end

    for name, limit in pairs(WLWater.LookLimits) do
        clean[name] = number(look[name], nil, limit[1], limit[2]);
    end

    -- The shader divides by the distance between them.
    clean.fogEnd = math.max(clean.fogEnd, clean.fogStart + 1);
    return clean;
end

--- On a map with the Infinite Map addon every position the scripts see is global, while the
--- engine's (and so the module's, and what the clients draw) is relative to a chunk. Returns the
--- chunk the box mins..maxs is in, by its middle (a Vector of whole numbers), and the offset to
--- add to the box's chunk-relative positions to get global ones. Elsewhere: no chunk, no offset.
---@param mins Vector
---@param maxs Vector
---@return Vector chunk
---@return Vector offset
function WLWater.ChunkOfBox(mins, maxs)
    if not InfMap then return Vector(), Vector(); end
    local _, chunk = InfMap.localize_vector((mins + maxs) * 0.5);
    return chunk, InfMap.unlocalize_vector(Vector(), chunk);
end

local axes = {"x", "y", "z"};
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
    for _, axis in ipairs(axes) do
        if n[axis] > 0.01 then
            mins[axis] = mins[axis] - depth;
        elseif n[axis] < -0.01 then
            maxs[axis] = maxs[axis] + depth;
        end
    end
    return mins, maxs, center;
end

--- Widens the box mins..maxs, in place, to hold `p`; a new one for the first point. Returns it.
---@param mins Vector?
---@param maxs Vector?
---@param p Vector
---@return Vector mins
---@return Vector maxs
function WLWater.Widen(mins, maxs, p)
    if not mins or not maxs then return Vector(p), Vector(p); end
    mins.x, mins.y, mins.z = math.min(mins.x, p.x), math.min(mins.y, p.y), math.min(mins.z, p.z);
    maxs.x, maxs.y, maxs.z = math.max(maxs.x, p.x), math.max(maxs.y, p.y), math.max(maxs.z, p.z);
    return mins, maxs;
end

--- The eight corners of a box: the bits of (index - 1) say where x, y and z are at the maximum.
---@param mins Vector
---@param maxs Vector
---@return Vector[]
function WLWater.Corners(mins, maxs)
    local corners = {};
    for i = 0, 7 do
        corners[i + 1] = Vector(bit.band(i, 1) == 0 and mins.x or maxs.x, bit.band(i, 2) == 0 and mins.y or maxs.y, bit.band(i, 4) == 0 and mins.z or maxs.z);
    end
    return corners;
end

---@class Entity
---@field InfMap_GetPos (fun(self: Entity): Vector)? -- the engine's GetPos, under Infinite Map
-- A volume parented to an entity keeps the shape it was made with (mins, maxs, hulls) and is
-- moved as a whole: each realm follows the entity and hands its module the matrix.
local function frame(pos, ang)
    local m = Matrix();
    m:SetTranslation(pos);
    m:SetAngles(ang);
    return m;
end

--- Where the entity a volume follows is (chunk-relative with the Infinite Map addon).
---@param ent Entity
---@return Vector pos
---@return Angle ang
function WLWater.ParentPose(ent)
    return (ent.InfMap_GetPos or ent.GetPos)(ent), ent:GetAngles();
end

-- How far any part of a volume may be from where it belongs, in units.
local slack = 0.05;
--- Makes `b` (a volume's record, with its box) follow an entity that is now at pos, ang.
---@param b table
---@param pos Vector
---@param ang Angle
function WLWater.Attach(b, pos, ang)
    b.pos, b.ang = pos, ang;
    b.inverse = frame(pos, ang):GetInverseTR();
    -- The turn that moves the farthest corner that much.
    local reach = ((b.mins + b.maxs) * 0.5 - pos):Length() + (b.maxs - b.mins):Length() * 0.5;
    b.turnSlack = math.deg(slack / math.max(reach, 1));
end

--- If the entity `b` follows, now at pos, ang, has moved: sets b.matrix (from the shape the volume
--- was made with to where it is now) and returns true.
---@param b table
---@param pos Vector
---@param ang Angle
---@return boolean?
function WLWater.Follow(b, pos, ang)
    if b.pos:IsEqualTol(pos, slack) and b.ang:IsEqualTol(ang, b.turnSlack) then return; end
    b.pos, b.ang = pos, ang;
    b.matrix = frame(pos, ang) * b.inverse;
    return true;
end

--- The numbers of b.matrix in rows, as the module's MoveVolume takes them. The table is used again.
---@param b table
---@return number[]
function WLWater.Rows(b)
    local r = b.rows or {};
    b.rows = r;
    r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], r[9], r[10], r[11], r[12] = b.matrix:Unpack();
    return r;
end

--- Runs `f`. What it changes in the module `core` (if there is one) reaches the engine once, also after an error.
---@param core table?
---@param f function
function WLWater.Batch(core, f)
    if core then core.BeginBatch(); end
    local ok, err = pcall(f);
    if core then core.EndBatch(); end
    if not ok then ErrorNoHalt(tostring(err) .. "\n"); end
end

--- The box around a volume where it is now. Worked out when asked for: a volume moves far more often.
---@param b table
---@return Vector mins
---@return Vector maxs
function WLWater.Bounds(b)
    local m = b.matrix;
    if not m then return b.mins, b.maxs; end
    local centre, half = (b.mins + b.maxs) * 0.5, (b.maxs - b.mins) * 0.5;
    centre = m * centre;
    local x, y, z, abs = half.x, half.y, half.z, math.abs;
    local a, c, d, _, e, f, g, _, h, i, j = m:Unpack();
    half:SetUnpacked(abs(a) * x + abs(c) * y + abs(d) * z, abs(e) * x + abs(f) * y + abs(g) * z, abs(h) * x + abs(i) * y + abs(j) * z);
    return centre - half, centre + half;
end

--- The tool's preset shapes.
WLWater.Shapes = {"box", "triangle", "diamond", "slope", "l", "step", "u", "ring"};
--- The names the tool's Shape list shows.
WLWater.ShapeNames = {
    box = "Box",
    triangle = "Triangle",
    diamond = "Diamond",
    slope = "Slope",
    l = "L",
    step = "Staircase",
    u = "U",
    ring = "Ring"
};

-- Shapes that are groups of boxes (not convex): each box as fractions of the size,
-- {x1, y1, z1, x2, y2, z2}.
local third = 1 / 3;
local groupBoxes = {
    l = {{0, 0, 0, 0.5, 0.5, 1}, {0.5, 0, 0, 1, 0.5, 1}, {0, 0.5, 0, 0.5, 1, 1}},
    step = {{0, 0, 0, third, 1, third}, {third, 0, 0, 2 * third, 1, 2 * third}, {2 * third, 0, 0, 1, 1, 1}},
    u = {{0, 0, 0, third, 1, 1}, {third, 0, 0, 2 * third, 0.5, 1}, {2 * third, 0, 0, 1, 1, 1}},
    ring = {{0, 0, 0, 1, third, 1}, {0, 2 * third, 0, 1, 1, 1}, {0, third, 0, third, 2 * third, 1}, {2 * third, third, 0, 1, 2 * third, 1}},
};

local lastShape = {
    key = ""
};

local function rectangle(x1, y1, x2, y2)
    return {{x1, y1}, {x2, y1}, {x2, y2}, {x1, y2}};
end

--- A preset shape of `size` (Vector) turned by `pitch`, `yaw` and `roll` degrees (the engine's
--- Angle: yaw about the vertical axis, pitch about Y, roll about X; applied roll first, then
--- pitch, then yaw), around the origin: "box"; "triangle" (a triangular prism: before turning,
--- the box's low edge is the base and the apex is the middle of the opposite edge, seen from above);
--- "diamond" (a prism along X whose end is a diamond) and "slope" (a box with a sloped top, high
--- on the +Y side); and the groups "l", "step", "u" and "ring" (made of boxes).
--- Returns points (the corners, Vectors), faces (the corners of each face, counter-clockwise seen
--- from outside), mins and maxs (the box around it), the surface plane {nx, ny, nz, dist}
--- (the most upward-facing face, as the engine picks it) and, for a group, its hulls (a list of
--- the points of each; the faces are then all of theirs, with the joints between hulls), or nil,
--- err. The result is reused while the arguments stay the same, so it must not be changed.
---@param shape string
---@param size Vector
---@param pitch number
---@param yaw number
---@param roll number
---@return Vector[]?, Vector[][]|string, Vector?, Vector?, number[]?, Vector[][]?
function WLWater.ShapeHull(shape, size, pitch, yaw, roll)
    local key = ("%s|%.3f|%.3f|%.3f|%.3f|%.3f|%.3f"):format(shape, size.x, size.y, size.z, pitch, yaw, roll);
    if lastShape.key == key then return lastShape.points, lastShape.faces, lastShape.mins, lastShape.maxs, lastShape.surface, lastShape.hulls; end
    local hx, hy, hz = size.x * 0.5, size.y * 0.5, size.z * 0.5;
    -- Each piece is a polygon (counter-clockwise in its own two axes) extruded along the third:
    -- the axis, the polygon, and where the extrusion starts and ends.
    local pieces = {};
    if shape == "box" then
        pieces[1] = {"z", rectangle(-hx, -hy, hx, hy), -hz, hz};
    elseif shape == "triangle" then
        pieces[1] = {"z", {{-hx, -hy}, {hx, -hy}, {0, hy}}, -hz, hz};
    elseif shape == "diamond" then
        pieces[1] = {"x", {{0, -hz}, {hy, 0}, {0, hz}, {-hy, 0}}, -hx, hx};
    elseif shape == "slope" then
        pieces[1] = {"x", {{-hy, -hz}, {hy, -hz}, {hy, hz}, {-hy, 0}}, -hx, hx};
    elseif groupBoxes[shape] then
        for i, b in ipairs(groupBoxes[shape]) do
            pieces[i] = {"z", rectangle((b[1] - 0.5) * size.x, (b[2] - 0.5) * size.y, (b[4] - 0.5) * size.x, (b[5] - 0.5) * size.y), (b[3] - 0.5) * size.z, (b[6] - 0.5) * size.z};
        end
    else
        return nil, "unknown shape " .. tostring(shape);
    end

    local cr, sr = math.cos(math.rad(roll)), math.sin(math.rad(roll));
    local cp, sp = math.cos(math.rad(pitch)), math.sin(math.rad(pitch));
    local cy, sy = math.cos(math.rad(yaw)), math.sin(math.rad(yaw));
    local function turn(x, y, z)
        y, z = y * cr - z * sr, y * sr + z * cr; -- roll, about X
        x, z = x * cp + z * sp, -x * sp + z * cp; -- pitch, about Y
        x, y = x * cy - y * sy, x * sy + y * cy; -- yaw, about Z
        -- Snapped to 1/1000 so that the corners the hulls of a group share are the same numbers.
        return Vector(math.floor(x * 1000 + 0.5) / 1000, math.floor(y * 1000 + 0.5) / 1000, math.floor(z * 1000 + 0.5) / 1000);
    end

    local points, faces, hulls = {}, {}, {};
    local mins, maxs;
    for h, piece in ipairs(pieces) do
        local axis, base = piece[1], piece[2];
        local low, high, own = {}, {}, {};
        -- A cyclic permutation of the axes keeps a counter-clockwise polygon counter-clockwise.
        local function corner(p, along)
            local point = axis == "x" and turn(along, p[1], p[2]) or turn(p[1], p[2], along);
            own[#own + 1], points[#points + 1] = point, point;
            mins, maxs = WLWater.Widen(mins, maxs, point);
            return point;
        end

        for i, p in ipairs(base) do
            low[i], high[i] = corner(p, piece[3]), corner(p, piece[4]);
        end

        faces[#faces + 1] = table.Reverse(low); -- seen from outside, the bottom end
        faces[#faces + 1] = high;
        for i = 1, #base do
            local j = i % #base + 1;
            faces[#faces + 1] = {low[i], low[j], high[j], high[i]};
        end

        hulls[h] = own;
    end

    -- The surface: the most upward-facing face, the higher one on a tie; a flat plane at the top
    -- when no face points up.
    local surface = {0, 0, 1, maxs.z};
    local best = 0;
    for _, f in ipairs(faces) do
        local n = (f[2] - f[1]):Cross(f[3] - f[1]):GetNormalized();
        local d = n:Dot(f[1]);
        if n.z > 0 and (n.z > best + 1e-6 or math.abs(n.z - best) <= 1e-6 and d > surface[4]) then
            best = n.z;
            surface = {n.x, n.y, n.z, d};
        end
    end

    local group = groupBoxes[shape] and hulls;
    lastShape = {
        key = key,
        points = points,
        faces = faces,
        mins = mins,
        maxs = maxs,
        surface = surface,
        hulls = group
    };
    return points, faces, mins, maxs, surface, group;
end

-- Underwater bullet bubbles (the server module) and your own melee, water entry and exit
-- splashes (predicted: autorun/client/waterleveler_splashes.lua) in multiplayer.
local mpFlags = FCVAR_REPLICATED;
if SERVER then mpFlags = bit.bor(mpFlags, FCVAR_ARCHIVE); end
WLWater.MPEffects = CreateConVar("waterleveler_mp_effects", "0", mpFlags, "Show underwater bullet bubbles and your own melee, water entry and exit splashes in multiplayer", 0, 1);
