-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The server half of the Water Volume script (volume entities, undo and
-- cleanup, networking, the debug commands). Shared parts: autorun/waterleveler_volumes.lua.
require("waterleveler");
util.AddNetworkString("wl_volumes");
util.AddNetworkString("wl_effects");
-- What the volume's handle entity carries (set in WLWater.Spawn).
---@class Entity
---@field WLHalf Vector
---@field WLHulls Vector[][]? -- the hulls of a shape that is not a box, around its position
---@field WLSurface number[]?
---@field WLVolumeId integer
---@field WLFluidOptions table
---@field WLFluid integer
---@field WLError string? -- why it has no fluid
---@field WLExtras Entity[] -- the fluids of its other surfaces
---@field DoNotDuplicate boolean?
---@field CHUNK_OFFSET Vector? -- set by the Infinite Map addon
-- Buoyancy. Creates the same kind of engine object a map's
-- water brush uses: a static physics box that
-- gets a fluid controller (waterleveler.AttachFluid). vphysics then floats
-- props that overlap it. Every volume has one as its handle (undo and cleanup remove it, and the volume with it); the buoyancy is only attached unless the tool's buoyancy option is off.
do
    local fluidEnt = {};
    fluidEnt.Type = "anim";
    fluidEnt.WLExtras = {}; -- none, unless `finish` gives it a list of its own
    function fluidEnt:Initialize()
        -- A model (never drawn) is required: PhysicsInitBox raises a Lua error without one.
        self:SetModel("models/hunter/blocks/cube025x025x025.mdl");
        self:SetNoDraw(true);
        -- Without buoyancy this entity is only the volume's handle (undo, cleanup).
        if not self.WLFluidOptions then return; end
        local h = self.WLHalf;
        -- The surface plane: a box's flat top, or a hull's most upward-facing face.
        -- (With the Infinite Map addon GetPos is global; the engine's plane is chunk-relative.)
        self.WLSurface = self.WLSurface or {0, 0, 1, (self.InfMap_GetPos or self.GetPos)(self).z + h.z};
        self.WLError = self:Float(self.WLSurface);
    end

    -- Makes the physics object where the entity is, and a fluid of it with the surface plane
    -- `surface`. Returns what went wrong, if anything did.
    function fluidEnt:Float(surface)
        local h = self.WLHalf;
        self:RemoveSolidFlags(FSOLID_NOT_SOLID);
        if self.WLHulls then
            -- The physics object has the shape of the hulls, so props float where they
            -- would in a brush of that shape. Points are relative to the entity's position.
            -- The solid and move type come first (the convex functions leave them alone, and a
            -- fluid object without them does not float props); the mass is a box's: volume / 100.
            self:SetSolid(SOLID_VPHYSICS);
            self:SetMoveType(MOVETYPE_VPHYSICS);
            if not self:PhysicsInitMultiConvex(self.WLHulls) then return "the hull is not a valid physics shape"; end
        else
            self:PhysicsInitBox(-h, h);
        end

        local phys = self:GetPhysicsObject();
        if not IsValid(phys) then return "no physics object"; end
        -- A box's mass is its volume / 100 (what PhysicsInitBox gives it); a convex starts at 1.
        if self.WLHulls then phys:SetMass(math.Clamp(phys:GetVolume() / 100, 1, 50000)); end
        phys:EnableMotion(false);
        phys:SetPos(self:GetPos());
        phys:SetAngles(self:GetAngles());
        -- Not solid to players (the engine's fluid object is a trigger for props; the
        -- entity itself isn't).
        self:SetCollisionGroup(COLLISION_GROUP_DEBRIS_TRIGGER);
        local top = surface[4];
        local id, err = waterleveler.AttachFluid(phys, surface[1], surface[2], surface[3], top, self.WLFluidOptions);
        if not id then return tostring(err); end
        self.WLFluid = id;
        -- Rays (crowbar, bullets, the use key) must pass through: the water
        -- is not a solid thing. The fluid controller lives on the physics
        -- object and keeps working.
        self:AddSolidFlags(FSOLID_NOT_SOLID);
        if GetConVar("developer"):GetInt() > 0 then
            print(("[waterleveler] fluid controller #%d attached (surface plane %.3f %.3f %.3f, %.1f)"):format(id, surface[1], surface[2], surface[3], top));
            -- State of the fluid object right after the engine made it a fluid.
            print(("[waterleveler] fluid object: material=%s collisions=%s motion=%s solid=%d group=%d"):format(phys:GetMaterial(), phys:IsCollisionEnabled(), phys:IsMotionEnabled(), self:GetSolid(), self:GetCollisionGroup()));
            print(("[waterleveler] fluid shape: volume=%.0f convexes=%d vertices=%d bounds=%s"):format(phys:GetVolume(), #phys:GetMeshConvexes(), #phys:GetMesh(), phys:GetAABB()));
        end
    end

    -- vphysics leaves a destroyed controller's buoyancy solver on a live object, where its next
    -- step reads freed memory: the object goes in the same tick as the controller.
    fluidEnt.PhysgunDisabled = true;
    -- The duplicator and saved games keep only what the volume is made again from.
    function fluidEnt:OnEntityCopyTableFinish(data)
        local keep = {
            Class = true,
            Pos = true,
            Angle = true,
            Model = true,
            Mins = true,
            Maxs = true
        };

        for k in pairs(data) do
            if not keep[k] then data[k] = nil; end
        end

        data.WLVolume = WLWater.Describe(self.WLVolumeId);
    end

    function fluidEnt:OnRemove()
        if self.WLFluid then
            waterleveler.DetachFluid(self.WLFluid);
            self:PhysicsDestroy();
            self.WLFluid = nil; -- a script can remove one alone, which is still valid this tick
        end

        -- The fluids of the other surfaces go with the first.
        for _, extra in ipairs(self.WLExtras) do
            if IsValid(extra) then extra:Remove(); end
        end

        -- The entity is the volume's handle: removing it (undo, cleanup) removes the volume.
        if self.WLVolumeId then WLWater.RemoveBox(self.WLVolumeId); end
    end

    scripted_ents.Register(fluidEnt, "wl_fluid");
end

-- The fluid entity is part of the water, not a prop: nothing may grab,
-- punt, hit or tool it.
local function isFluid(ent)
    return IsValid(ent) and ent:GetClass() == "wl_fluid";
end

for _, event in ipairs({"PhysgunPickup", "GravGunPunt", "GravGunPickupAllowed"}) do
    hook.Add(event, "wl_fluid_lock", function(_, ent) if isFluid(ent) then return false; end end);
end

hook.Add("CanTool", "wl_fluid_lock", function(_, tr) if isFluid(tr.Entity) then return false; end end);
hook.Add("CanProperty", "wl_fluid_lock", function(_, _, ent) if isFluid(ent) then return false; end end);
hook.Add("EntityTakeDamage", "wl_fluid_lock", function(ent) if isFluid(ent) then return true; end end);
local boxes = {}; -- id -> { mins = Vector, maxs = Vector }
-- The clients get the volumes as a few small messages: a reset, then batches of volumes to add
-- (a new volume is a batch of one), and the ids of removed volumes. Nothing is resent when one
-- volume changes, and a message never gets near the net size limit.
local modeReset, modeAdd, modeRemove = 0, 1, 2;
local function send(ply)
    if IsValid(ply) then
        net.Send(ply);
    else
        net.Broadcast();
    end
end

-- Floats: net.WriteVector drops the high bits outside +-16384.
local function writeVector(v)
    net.WriteFloat(v.x);
    net.WriteFloat(v.y);
    net.WriteFloat(v.z);
end

local function writeBox(id, b)
    net.WriteUInt(id, 32);
    writeVector(b.mins);
    writeVector(b.maxs);
    net.WriteString(b.material or ""); -- "" = none: the client draws nothing
    net.WriteString(b.liquid);
    net.WriteBool(b.tool);
    net.WriteBool(b.inverse ~= nil);
    if b.inverse then
        -- The entity followed, and where it was when the volume was made.
        net.WriteUInt(b.parentIndex, 16);
        writeVector(b.pos0);
        net.WriteFloat(b.ang0.p);
        net.WriteFloat(b.ang0.y);
        net.WriteFloat(b.ang0.r);
    end

    net.WriteInt(b.chunk.x, 32);
    net.WriteInt(b.chunk.y, 32);
    net.WriteInt(b.chunk.z, 32);
    -- The corners of a hull follow (the box above is the box around it): the number of hulls (0
    -- for a box, more than one for a group), then each hull's corners.
    net.WriteUInt(b.hulls and #b.hulls or 0, 6);
    for _, points in ipairs(b.hulls or {}) do
        net.WriteUInt(#points, 9);
        for _, p in ipairs(points) do
            writeVector(p);
        end
    end

    -- What carries players (the client predicts it).
    net.WriteBool(b.current ~= nil);
    if b.current then writeVector(b.current); end
    net.WriteBool(b.look ~= nil);
    if b.look then
        for _, name in ipairs(WLWater.LookColors) do
            local c = b.look[name];
            net.WriteUInt(c.r, 8);
            net.WriteUInt(c.g, 8);
            net.WriteUInt(c.b, 8);
        end

        net.WriteFloat(b.look.fogStart);
        net.WriteFloat(b.look.fogEnd);
        for _, name in ipairs(WLWater.LookNumbers) do
            local value = b.look[name];
            net.WriteBool(value ~= nil);
            if value then net.WriteFloat(value); end
        end
    end
end

-- A message ends when it is this long: another volume (at most 2000 points of 12 bytes each) still fits
-- in the 64 KB that one can have.
local batchBytes = 32000;
local function sendAdded(ids, ply)
    local i, count = 1, #ids;
    while i <= count do
        net.Start("wl_volumes");
        net.WriteUInt(modeAdd, 2);
        repeat
            writeBox(ids[i], boxes[ids[i]]);
            i = i + 1;
            local more = i <= count and net.BytesWritten() < batchBytes;
            net.WriteBool(more);
        until not more

        send(ply);
    end
end

--- Every volume, to one player (or everyone when `ply` is nil).
---@param ply Player?
local function sync(ply)
    -- One player at a time: the reset tells each client whether it has to add the volumes'
    -- brushes to its own engine (a listen server's host shares the server's).
    if not ply then
        for _, p in ipairs(player.GetHumans()) do
            sync(p);
        end
        return;
    end

    net.Start("wl_volumes");
    net.WriteUInt(modeReset, 2);
    net.WriteBool(not (game.SinglePlayer() or ply:IsListenServerHost()));
    send(ply);
    local ids = {};
    for id in pairs(boxes) do
        ids[#ids + 1] = id;
    end

    sendAdded(ids, ply);
end

local parented = {}; -- id -> record, for the volumes that follow an entity
-- An entity is not floated by the water it carries: that would lift it forever.
local function setBuoyancy(ent, on)
    for i = 0, ent:GetPhysicsObjectCount() - 1 do
        local phys = ent:GetPhysicsObjectNum(i);
        if IsValid(phys) then
            if on then
                phys:SetMass(phys:GetMass()); -- works its own ratio out again
            else
                phys:SetBuoyancyRatio(0);
            end
        end
    end
end

-- A copy of fluid options with the current turned by the matrix `m`.
local function turnCurrent(options, m)
    options = table.Copy(options);
    local current = Vector(tonumber(options.currentx) or 0, tonumber(options.currenty) or 0, tonumber(options.currentz) or 0);
    current:Rotate(m:GetAngles());
    options.currentx, options.currenty, options.currentz = current.x, current.y, current.z;
    return options;
end

-- Copies of the hulls, moved by the matrix `m`.
local function moveHulls(hulls, m)
    local moved = {};
    for h, points in ipairs(hulls) do
        moved[h] = {};
        for i, p in ipairs(points) do
            moved[h][i] = m * p;
        end
    end
    return moved;
end

-- A volume as plain data: its hulls (a box's corners) moved by the matrix `m`, and the options it
-- was made with.
---@param b table
---@param m VMatrix
---@return table
local function describe(b, m)
    return {
        hulls = moveHulls(b.hulls or {WLWater.Corners(b.mins, b.maxs)}, m),
        box = b.hulls == nil,
        liquid = b.liquid,
        fluid = b.fluid,
        fluidOptions = turnCurrent(b.fluidOptions, m),
        material = b.material,
        look = b.look,
        tool = b.tool,
    };
end

--- A volume as plain data, around its middle.
function WLWater.Describe(id)
    local b = boxes[id];
    if not b then return; end
    local m = Matrix();
    m:SetTranslation((b.mins + b.maxs) * -0.5);
    return describe(b, m);
end

-- A copy of an entity takes the volumes that follow it along: they are kept in the entity's own
-- data, relative to it, instead of being copied as entities. Returns whether any of them floats props.
local function storeOnParent(parent)
    local volumes, floats = {}, false;
    for _, b in pairs(parented) do
        if b.parent == parent then
            volumes[#volumes + 1] = b.stored;
            floats = floats or b.floats;
        end
    end

    -- A copy made earlier has the same table: it keeps what it has.
    parent.EntityMods = table.Copy(parent.EntityMods or {});
    duplicator.ClearEntityModifier(parent, "waterleveler");
    if #volumes > 0 then
        duplicator.StoreEntityModifier(parent, "waterleveler", {
            volumes = volumes
        });
    end
    return floats;
end

local function unparent(id, b)
    parented[id] = nil;
    if not next(parented) then hook.Remove("Tick", "wl_volumes_follow"); end
    local parent = b.parent;
    if not IsValid(parent) then return; end
    parent:RemoveCallOnRemove("wl_volume_" .. id);
    if not storeOnParent(parent) and b.floats then setBuoyancy(parent, true); end
end

-- Removals are gathered and done together: each change to the volumes rebuilds the engine's
-- brushes, so an undo or cleanup of many would otherwise do that once per volume, in both realms.
local pending = {};
local function flushRemoved()
    local ids = pending;
    pending = {};
    WLWater.Batch(waterleveler, function()
        for _, id in ipairs(ids) do
            waterleveler.RemoveVolume(id);
        end
    end);

    net.Start("wl_volumes");
    net.WriteUInt(modeRemove, 2);
    net.WriteUInt(#ids, 16);
    for _, id in ipairs(ids) do
        net.WriteUInt(id, 32);
    end

    net.Broadcast();
end

--- Removes a volume (by id) from the module and the clients, at the end of this tick. Used when
--- its entity goes.
function WLWater.RemoveBox(id)
    local b = boxes[id];
    if not b then return; end
    boxes[id] = nil;
    unparent(id, b);
    if #pending == 0 then timer.Simple(0, flushRemoved); end
    pending[#pending + 1] = id;
end

local tick = engine.TickInterval();
-- An entity of a parented volume (and with it the fluid) goes where the volume does. A fluid is
-- moved as func_water_analog is: its object is a physics shadow that glides there, and keeps
-- its one controller (the surface plane is relative to the object).
local function moveFluid(e, pos, ang)
    if e.WLFluid then
        e:GetPhysicsObject():UpdateShadow(pos, ang, tick);
    else -- only the volume's handle
        e:SetPos(pos);
        e:SetAngles(ang);
    end
end

-- Props asleep in the water would not notice the new fluid. `seen` has what was dealt with this tick:
-- the volumes of one parent wake the same things at the same time.
local function wake(b, seen)
    local lo, hi = WLWater.Bounds(b);
    for _, ent in ipairs(ents.FindInBox(lo + b.shift, hi + b.shift)) do
        if not seen[ent] and ent ~= b.parent then
            seen[ent] = true;
            local phys = ent:GetClass() ~= "wl_fluid" and ent:GetPhysicsObject();
            if phys and IsValid(phys) then phys:Wake(); end
        end
    end
end

local function followAll()
    local now, sunk, seen = CurTime(), nil, nil; -- sunk: the parents that were kept from floating, once any moves
    local last, pos, ang; -- volumes of one parent are often together
    for id, b in pairs(parented) do
        local e, parent = b.handle, b.parent;
        if IsValid(e) and IsValid(parent) then
            if parent ~= last then last, pos, ang = parent, WLWater.ParentPose(parent); end
            if WLWater.Follow(b, pos, ang) then
                sunk = sunk or {};
                waterleveler.MoveVolume(id, WLWater.Rows(b));
                -- A change of its mass gives the parent its own buoyancy back, as does picking it up
                -- on the x86-64 branch. It cannot float without moving.
                if b.floats and not sunk[parent] then
                    sunk[parent] = true;
                    setBuoyancy(parent, false);
                end

                local to, turned = b.matrix * b.rest + b.shift, b.matrix:GetAngles();
                moveFluid(e, to, turned);
                for _, extra in ipairs(e.WLExtras) do
                    if IsValid(extra) then moveFluid(extra, to, turned); end
                end

                if e.WLFluid then b.wakeAt = b.wakeAt or now + 0.25; end
            end

            -- At most four times a second while it moves, and once after it stops.
            if b.wakeAt and now >= b.wakeAt then
                b.wakeAt = nil;
                seen = seen or {};
                wake(b, seen);
            end
        end
    end
end

-- Hooked while there are parented volumes.
local function follow()
    WLWater.Batch(waterleveler, followAll);
end

-- Ties a new volume (its record and its entities) to opts.parent.
local function parentVolume(id, b, e, parent)
    b.parent, b.parentIndex, b.handle = parent, parent:EntIndex(), e;
    b.pos0, b.ang0 = WLWater.ParentPose(parent);
    WLWater.Attach(b, b.pos0, b.ang0);
    b.rest = (e.InfMap_GetPos or e.GetPos)(e); -- all its entities are there
    local function rest(f)
        if not f.WLFluid then return; end
        -- A shadow only moves with motion enabled.
        f:MakePhysicsObjectAShadow(false, false);
        f:GetPhysicsObject():EnableMotion(true);
    end

    rest(e);
    e.DoNotDuplicate = true; -- the parent has it
    for _, extra in ipairs(e.WLExtras) do
        rest(extra);
    end

    parented[id], b.stored = b, describe(b, b.inverse);
    hook.Add("Tick", "wl_volumes_follow", follow);
    storeOnParent(parent);
    parent:CallOnRemove("wl_volume_" .. id, function() if IsValid(e) then e:Remove(); end end);
    b.floats = e.WLFluidOptions ~= nil;
    if b.floats then setBuoyancy(parent, false); end
end

-- Underwater bullet bubbles, which the game lacks in multiplayer.
local mpEffects = WLWater.MPEffects;
local function applyMPEffects()
    if game.SinglePlayer() then return; end
    local ok, err = waterlevelercore.SetMPEffects(mpEffects:GetBool());
    if not ok then ErrorNoHalt("[waterleveler] multiplayer effects inactive: " .. tostring(err) .. "\n"); end
    net.Start("wl_effects");
    net.WriteBool(mpEffects:GetBool());
    net.Broadcast();
end

cvars.AddChangeCallback("waterleveler_mp_effects", applyMPEffects, "waterleveler");
applyMPEffects();
-- Debug: let the tool remove volumes that other Lua created too (replicated: the tool's
-- client side asks it as well).
local removeAny = CreateConVar("waterleveler_debug_remove_any", "0", FCVAR_REPLICATED, "Debug: the Water Volume tool may remove volumes created by Lua code, not only its own", 0, 1);
--- Removes every volume the tool made whose box touches the box mins..maxs (volumes created
--- by other Lua code are skipped unless waterleveler_debug_remove_any is 1). Returns how many went.
function WLWater.RemoveInBox(mins, maxs)
    local removed, any = 0, removeAny:GetBool();
    for _, e in ipairs(ents.FindByClass("wl_fluid")) do
        local b = boxes[e.WLVolumeId];
        if b and (b.tool or any) then
            -- The box is global; a volume's own is relative to its chunk.
            local lo, hi = WLWater.Bounds(b);
            lo, hi = lo + b.shift, hi + b.shift;
            if lo.x <= maxs.x and hi.x >= mins.x and lo.y <= maxs.y and hi.y >= mins.y and lo.z <= maxs.z and hi.z >= mins.z then
                e:Remove(); -- OnRemove removes the volume
                removed = removed + 1;
            end
        end
    end
    return removed;
end

-- What every kind of volume does once the module has it: the record the clients are sent, the
-- handle entity (with the buoyancy unless it is switched off) and the undo entry. `box` holds the
-- bounds, and for a hull (or a group of them) its points and surface plane.
local function finish(ply, id, box, opts)
    box.material = opts.material;
    box.look = WLWater.CleanLook(opts.look);
    box.liquid = opts.liquid;
    -- Made by the Water Volume tool (opts.tool): only those can be removed with it.
    box.tool = opts.tool == true;
    -- Without buoyancy its options are kept (for a copy), but there is no current either.
    box.fluid = opts.fluid ~= false;
    box.fluidOptions = opts.fluidOptions;
    if box.fluid then
        local current = Vector(box.fluidOptions.currentx or 0, box.fluidOptions.currenty or 0, box.fluidOptions.currentz or 0);
        if not current:IsZero() and waterleveler.SetVolumeCurrent(id, current.x, current.y, current.z) then box.current = current; end
    end

    local mins, maxs = box.mins, box.maxs;
    -- Every volume has a wl_fluid entity: it is what undo and cleanup remove (the volume
    -- goes with it), and it carries the buoyancy unless that is switched off.
    local e = ents.Create("wl_fluid");
    if not IsValid(e) then
        waterleveler.RemoveVolume(id);
        return nil, "could not create the volume's entity";
    end

    local centre = (mins + maxs) / 2;
    e.WLHalf = (maxs - mins) / 2;
    e.WLVolumeId = id;
    -- The entity is put where the volume is in the world; with the Infinite Map addon SetPos
    -- takes global positions (and puts the entity in that chunk).
    local at = centre + box.shift;
    e:SetPos(at);
    if box.fluid then e.WLFluidOptions = box.fluidOptions; end
    if box.fluid and box.hulls then
        -- Only the buoyancy needs the shape. Each surface plane has a fluid object of its own, with
        -- the pieces below it: a hull with more than one upward-facing face (a roof, a diamond) is split,
        -- since a single plane would put the splashes of props over the other slope at the wrong
        -- height. Pieces that share their plane are one object, as in a map's water: a prop that is in
        -- two objects is floated by both.
        local parts = {};
        for _, piece in ipairs(waterleveler.HullPieces(id)) do
            local flat, surface, points, part = piece[1], piece[2], {}, nil;
            for k = 1, #flat, 3 do
                points[#points + 1] = Vector(flat[k], flat[k + 1], flat[k + 2]) - centre;
            end

            local normal = Vector(surface[1], surface[2], surface[3]);
            local height = surface[4] - normal:Dot(centre);
            for _, other in ipairs(parts) do
                if normal:IsEqualTol(other.normal, 1e-4) and math.abs(height - other.height) < 0.05 then part = other; end
            end

            if not part then
                part = {
                    normal = normal,
                    height = height,
                    surface = surface,
                    hulls = {}
                };

                parts[#parts + 1] = part;
            end

            table.insert(part.hulls, points);
        end

        e.WLExtras = {};
        for i, part in ipairs(parts) do
            local f = i == 1 and e or ents.Create("wl_fluid");
            if IsValid(f) then
                f.WLHulls, f.WLSurface = part.hulls, part.surface;
                if i > 1 then
                    f.WLHalf, f.WLFluidOptions = e.WLHalf, box.fluidOptions;
                    f.DoNotDuplicate = true;
                    f:SetPos(at);
                    table.insert(e.WLExtras, f);
                end
            else
                e.WLError = "could not create an entity for each surface";
            end
        end
    end

    local why = e.WLError;
    if not why then
        e:Spawn();
        why = e.WLError;
        for _, extra in ipairs(e.WLExtras) do
            if why then break; end
            extra:Spawn();
            why = extra.WLError;
        end
    end

    -- All of it or nothing. Nobody has been told of it yet.
    if why then
        e:Remove();
        waterleveler.RemoveVolume(id);
        return nil, "no buoyancy: " .. why;
    end

    boxes[id] = box;
    if IsValid(opts.parent) then parentVolume(id, box, e, opts.parent); end
    sendAdded({id});
    if IsValid(ply) then
        if not opts.pasted then -- the duplicator has its own undo
            local size = maxs - mins;
            undo.Create("Water Volume");
            undo.SetPlayer(ply);
            undo.AddEntity(e);
            undo.SetCustomUndoText("Undone Water Volume");
            undo.Finish(("Water Volume (%dx%dx%d)"):format(size.x, size.y, size.z));
        end

        ply:AddCleanup("waterleveler", e);
    end
    return id, nil, e;
end

-- The options of a volume with their liquid's name made one of the two; or nil, err.
---@param opts table?
---@return table? opts
---@return string? err
local function prepare(opts)
    opts = opts or {};
    opts.liquid = WLWater.IsSlime(opts.liquid) and "slime" or "water";
    if opts.fluidOptions ~= nil and not istable(opts.fluidOptions) then return nil, "fluidOptions must be a table"; end
    opts.fluidOptions = table.Copy(opts.fluidOptions or {}); -- empty = a map water brush's values
    opts.fluidOptions.contents = opts.liquid;
    if opts.fluid ~= false then
        local ok, err = waterleveler.CheckFluid(opts.fluidOptions);
        if not ok then return nil, err; end
    end
    return opts;
end

--- Create a volume (engine water + optional buoyancy + undo entry).
--- `ply` (the player whose undo list and cleanup get it) and `opts` are optional, and so is every
--- field of `opts`; the defaults are what a map's water brush has:
---   liquid        "water" ("slime" picks slime contents and density)
---   fluid         true (buoyancy for props, and currents; false = engine water only)
---   material      "" (none: the volume is real to the engine but nothing is drawn)
---   fluidOptions  {} (the options of waterleveler.AttachFluid: density 1000, or 2000 for slime,
---                 damping 0.01, friction 0.05, torque 0.01, viscosity 0, viscosityinput 0.1,
---                 balldamping 0.01, aerodynamics false, no current;
---                 `contents` follows liquid). The current also carries players who swim.
---   parent        nil (an entity: the volume moves and turns with it, and goes when it does)
---   look          nil (the material's own; else WLWater.CleanLook's fields, for a material that is water)
--- mins and maxs may be any two opposite corners.
--- Returns the volume id, or nil, err.
function WLWater.Spawn(ply, mins, maxs, opts)
    local why;
    opts, why = prepare(opts);
    if not opts then return nil, why; end
    mins, maxs = Vector(mins), Vector(maxs);
    OrderVectors(mins, maxs);
    -- Chunk-relative from here on (with the Infinite Map addon; else the offset is zero).
    local chunk, shift = WLWater.ChunkOfBox(mins, maxs);
    mins, maxs = mins - shift, maxs - shift;
    local id, err = waterleveler.AddVolume(mins.x, mins.y, mins.z, maxs.x, maxs.y, maxs.z, opts.liquid);
    if not id then return nil, err; end
    return finish(ply, id, {
        mins = mins,
        maxs = maxs,
        chunk = chunk,
        shift = shift
    }, opts);
end

local maxPoints = 2000;
--- Create a convex volume: the hull of `points` (a table of Vectors, at most 256), which has
--- at most 128 faces like a Hammer brush. Any shape the Vertex tool can make is a hull. The
--- surface plane (what the engine treats as the water's surface, and where props'
--- splashes appear) is the hull's most upward-facing face. `ply` and `opts` as WLWater.Spawn.
--- Returns the volume id, or nil, err.
function WLWater.SpawnHull(ply, points, opts)
    return WLWater.SpawnHullGroup(ply, {points}, opts, "SpawnHull");
end

--- Create a volume that is not convex: a group of convex hulls (a table of tables of Vectors,
--- each as for WLWater.SpawnHull; at most 32 hulls and 2000 points in all, which is what fits in
--- one net message) under one id, like an L made of two boxes.
--- The hulls may touch or overlap. The volume is wherever any of them is; the joints between
--- them are not drawn; each surface height has its own buoyancy. The undo entry and the cleanup remove all of
--- them together. `ply` and `opts` as WLWater.Spawn. Returns the volume id, or nil, err.
function WLWater.SpawnHullGroup(ply, hulls, opts, caller)
    caller = caller or "SpawnHullGroup";
    local why;
    opts, why = prepare(opts);
    if not opts then return nil, why; end
    if not istable(hulls) or #hulls == 0 then return nil, caller .. " needs a table of tables of Vectors"; end
    local lists = {};
    local mins, maxs;
    local total = 0;
    for h, points in ipairs(hulls) do
        if not istable(points) then return nil, caller .. " needs a table of Vectors"; end
        total = total + #points;
        if total > maxPoints then return nil, caller .. " takes at most " .. maxPoints .. " points in all"; end
        local list = {};
        for i, p in ipairs(points) do
            if not isvector(p) then return nil, caller .. " points must be Vectors"; end
            list[i] = Vector(p);
            mins, maxs = WLWater.Widen(mins, maxs, p);
        end

        lists[h] = list;
    end

    -- Chunk-relative from here on (with the Infinite Map addon; else the offset is zero).
    local chunk, shift = WLWater.ChunkOfBox(mins, maxs);
    if not shift:IsZero() then
        mins, maxs = mins - shift, maxs - shift;
        for _, list in ipairs(lists) do
            for _, p in ipairs(list) do
                p:Sub(shift);
            end
        end
    end

    local id, nx, ny, nz, d;
    if #lists == 1 then
        id, nx, ny, nz, d = waterleveler.CreateHull(lists[1], opts.liquid);
    else
        id, nx, ny, nz, d = waterleveler.CreateHullGroup(lists, opts.liquid);
    end

    if not id then return nil, nx; end
    return finish(ply, id, {
        mins = mins,
        maxs = maxs,
        chunk = chunk,
        shift = shift,
        hulls = lists,
        surface = {nx, ny, nz, d}
    }, opts);
end

-- Makes a volume again from what `describe` gave, with its origin at pos, ang. The data may come from
-- a player's file, so nothing in it is taken for granted.
---@param ply Player?
---@param data any
---@param pos Vector
---@param ang Angle
---@param parent Entity?
---@return Entity? handle
local function restore(ply, data, pos, ang, parent)
    if not istable(data) or not istable(data.hulls) or not WLWater.Allowed(ply) then return; end
    local m = Matrix();
    m:SetTranslation(pos);
    m:SetAngles(ang);
    local hulls, mins, maxs = {}, nil, nil;
    for h, points in ipairs(data.hulls) do
        if not istable(points) then return; end
        hulls[h] = {};
        for i, p in ipairs(points) do
            if not isvector(p) then return; end
            p = m * p;
            hulls[h][i] = p;
            mins, maxs = WLWater.Widen(mins, maxs, p);
        end
    end

    if not mins or not maxs then return; end
    -- A box that is still upright is a box again: every corner is one of the box around it.
    local upright = data.box == true and #hulls == 1;
    for _, p in ipairs(upright and hulls[1] or {}) do
        local a, b = p - mins, maxs - p;
        if math.max(math.min(a.x, b.x), math.min(a.y, b.y), math.min(a.z, b.z)) > 0.01 then
            upright = false;
            break;
        end
    end

    local opts = {
        liquid = data.liquid,
        fluid = data.fluid,
        fluidOptions = WLWater.CleanFluid(turnCurrent(istable(data.fluidOptions) and data.fluidOptions or {}, m)),
        material = isstring(data.material) and data.material or "",
        look = data.look,
        tool = data.tool,
        parent = parent,
        pasted = true
    };

    local id, err, handle;
    if upright then
        id, err, handle = WLWater.Spawn(ply, mins, maxs, opts);
    else
        id, err, handle = WLWater.SpawnHullGroup(ply, hulls, opts);
    end

    if not id then print("[waterleveler] a copied volume could not be created: " .. tostring(err)); end
    return handle;
end

duplicator.RegisterEntityClass("wl_fluid", function(ply, pos, ang, data) return restore(ply, data, pos, ang) or NULL; end, "Pos", "Angle", "WLVolume");
duplicator.RegisterEntityModifier("waterleveler", function(ply, ent, data)
    for _, volume in ipairs(istable(data.volumes) and data.volumes or {}) do
        restore(ply, volume, ent:GetPos(), ent:GetAngles(), ent);
    end
end);

function WLWater.Allowed(ply)
    return not IsValid(ply) or ply:IsSuperAdmin() or game.SinglePlayer() or ply:IsListenServerHost();
end

local function resolve(ply)
    if not IsValid(ply) then ply = player.GetAll()[1]; end
    return ply;
end

local allowed = WLWater.Allowed;
--- Prints the server's status, and asks the caller's client to print its own.
local function printStatus(caller)
    print("[waterleveler] " .. waterleveler.HookStatus());
    print(("[waterleveler] volumes: %d | engine brushes: %d | bubble trails clipped: %d | fluid controllers: %d"):format(waterleveler.VolumeCount(), waterleveler.BrushCount(), waterleveler.BubbleClips(), waterleveler.FluidCount()));
    local ply = resolve(caller);
    if IsValid(ply) then
        local p = ply:GetPos();
        print(("[waterleveler] %s: WaterLevel() = %d, feet inside a volume: %s"):format(ply:Nick(), ply:WaterLevel(), waterleveler.PointInVolume(p.x, p.y, p.z)));
    end
end

concommand.Add("waterleveler_status", printStatus);
concommand.Add("waterleveler_probe", function(caller)
    local ply = resolve(caller);
    if not IsValid(ply) then return; end
    local mins, maxs = ply:GetHull();
    local origin = ply:GetPos();
    local points = {{"feet", origin + Vector(0, 0, mins.z + 1)}, {"waist", origin + (mins + maxs) * 0.5}, {"eyes", ply:EyePos()}};
    -- The volume the player is in, else the one whose box is nearest to the eyes.
    local best, bestDistance;
    for _, b in pairs(boxes) do
        local eyes = points[3][2];
        local lo, hi = WLWater.Bounds(b);
        local dx = math.max(lo.x - eyes.x, 0, eyes.x - hi.x);
        local dy = math.max(lo.y - eyes.y, 0, eyes.y - hi.y);
        local dz = math.max(lo.z - eyes.z, 0, eyes.z - hi.z);
        local distance = dx * dx + dy * dy + dz * dz;
        if not bestDistance or distance < bestDistance then best, bestDistance = b, distance; end
    end

    print(("[waterleveler] %s: WaterLevel() = %d, hull %s to %s, ducking: %s"):format(ply:Nick(), ply:WaterLevel(), mins, maxs, ply:Crouching()));
    if not best then
        print("[waterleveler] no volumes");
        return;
    end

    local lo, hi = WLWater.Bounds(best);
    print(("[waterleveler] nearest volume: mins %s, maxs %s (surface z = %.2f)"):format(lo, hi, hi.z));
    for _, point in ipairs(points) do
        local p = point[2];
        print(("[waterleveler]   %-5s z = %.2f, %.2f below the surface, inside a volume (module): %s, inside this box (script): %s"):format(point[1], p.z, hi.z - p.z, waterleveler.PointInVolume(p.x, p.y, p.z), p:WithinAABox(lo, hi)));
    end
end);

-- One of the tool's shapes at the aim point, as another addon would make it.
concommand.Add("waterleveler_testhull", function(caller, _, args)
    if not allowed(caller) then return; end
    local ply = resolve(caller);
    if not IsValid(ply) then return; end
    local points, _, mins, _, _, hulls = WLWater.ShapeHull(args[1] or "triangle", Vector(128, 128, 128), 0, 0, 0);
    if not points or not mins then return print("[waterleveler] shapes: " .. table.concat(WLWater.Shapes, ", ")); end
    local m = Matrix();
    m:SetTranslation(ply:GetEyeTrace().HitPos - Vector(0, 0, mins.z));
    local id, err = WLWater.SpawnHullGroup(ply, moveHulls(hulls or {points}, m), {
        material = WLWater.DefaultMaterial("water")
    });

    print(id and "[waterleveler] hull volume #" .. id or "[waterleveler] hull failed: " .. tostring(err));
end);

concommand.Add("waterleveler_explode", function(caller)
    if not allowed(caller) then return; end
    local ply = resolve(caller);
    if not IsValid(ply) then return; end
    local tr = util.TraceLine({
        start = ply:EyePos(),
        endpos = ply:EyePos() + ply:GetAimVector() * 32768,
        filter = ply
    });

    local pos = tr.HitPos + tr.HitNormal * 8;
    local e = ents.Create("env_explosion");
    if not IsValid(e) then return; end
    e:SetPos(pos);
    e:SetKeyValue("iMagnitude", "100");
    e:SetOwner(ply);
    e:Spawn();
    e:Fire("Explode", "");
    e:Fire("Kill", "", 1);
    print(("[waterleveler] env_explosion at %s, inside a volume: %s"):format(pos, waterleveler.PointInVolume(pos.x, pos.y, pos.z)));
end);

-- "Clean up everything" (game.CleanUpMap) removes the fluid entities; the volumes
-- themselves live in the module and the script, so they go too.
hook.Add("PostCleanupMap", "wl_volumes_cleanup", function()
    waterleveler.ClearVolumes();
    boxes, parented, pending = {}, {}, {};
    hook.Remove("Tick", "wl_volumes_follow");
    sync();
end);

hook.Add("PlayerInitialSpawn", "wl_volumes_sync", function(ply) timer.Simple(2, function() if IsValid(ply) then sync(ply); end end); end);
