-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- What the water does to props and players: every setting of a fluid, currents, and volumes that follow an entity.
local live = WLLive;
local function isWater(pos)
    return bit.band(util.PointContents(pos), CONTENTS_WATER) ~= 0;
end

-- The surface of the volume of scene `i`: they are side by side, so that all run at the same time.
local function place(i)
    return live.Air + Vector((i - 1) % 5 * 700, math.floor((i - 1) / 5) * 700, 0);
end

local function volume(at, options, opts)
    opts = opts or {};
    opts.fluidOptions = options;
    return live.Box(at - Vector(300, 300, 400), at + Vector(300, 300, 0), opts);
end

-- Crates (or what `make` makes) that are pushed and spun under water, and how far they came after some ticks and how
-- fast they still spin: the medians of three that lie differently, for each place.
local function stir(places, depth, speed, ticks, make)
    local props, found = {}, {};
    for i, at in ipairs(places) do
        props[i] = {};
        for k = 1, 3 do
            local pos = at - Vector(0, 0, depth);
            local prop = make and make(pos) or live.Prop(pos, Angle(k * 25, k * 40, 10));
            props[i][k] = {prop, prop:WorldSpaceCenter()};
        end
    end

    live.Wait(2);
    for _, list in ipairs(props) do
        for _, p in ipairs(list) do
            local phys = p[1]:GetPhysicsObject();
            phys:SetVelocity(Vector(speed, 0, 0));
            phys:SetAngleVelocity(Vector(0, 0, 360));
        end
    end

    live.Wait(ticks);
    for i, list in ipairs(props) do
        local travel, spin, rise = {}, {}, {};
        for k, p in ipairs(list) do
            local moved = p[1]:WorldSpaceCenter() - p[2];
            travel[k], rise[k] = moved.x, moved.z;
            spin[k] = p[1]:GetPhysicsObject():GetAngleVelocity():Length();
        end

        found[i] = {
            travel = live.Median(travel),
            spin = live.Median(spin),
            rise = live.Median(rise)
        };
    end
    return found;
end

-- The same for scenes of a name, the fluid's options and the volume's: by their names.
local function scenes(list, make)
    local places, found = {}, {};
    for i, scene in ipairs(list) do
        places[i] = place(i);
        volume(places[i], scene[2], scene[3]);
    end

    for i, result in ipairs(stir(places, 200, 150, 66, make)) do
        found[list[i][1]] = result;
    end
    return found;
end

-- What is measured of the named scenes goes down from each to the next, by at least `step`.
local function falls(found, what, step, names)
    for i = 2, #names do
        local before, after = names[i - 1], names[i];
        live.Above(("%s: %s - %s"):format(what, before, after), found[before][what] - found[after][what], step);
    end
end

live.Server("physics.settings", "gm_flatgrass", {}, function()
    local found = scenes({
        {"defaults", {}},
        {
            "the defaults by name",
            {
                density = 1000,
                damping = 0.01,
                friction = 0.05,
                torque = 0.01,
                viscosity = 0,
                viscosityinput = 0.1,
                balldamping = 0.01,
                aerodynamics = false
            }
        },
        {
            "damping 1",
            {
                damping = 1
            }
        },
        {
            "damping 5",
            {
                damping = 5
            }
        },
        {
            "friction 0",
            {
                friction = 0
            }
        },
        {
            "friction 1",
            {
                friction = 1
            }
        },
        {
            "torque -10",
            {
                torque = -10
            }
        },
        {
            "torque 10",
            {
                torque = 10
            }
        },
        {
            "input 10",
            {
                viscosityinput = 10
            }
        },
        {
            "input 10, viscosity 10",
            {
                viscosityinput = 10,
                viscosity = 10
            }
        },
        {
            "aerodynamics",
            {
                aerodynamics = true
            }
        },
        {
            "aerodynamics, damping 1",
            {
                aerodynamics = true,
                damping = 1
            }
        }
    });

    for what, value in pairs(found.defaults) do
        live.Near("the defaults by name: " .. what, found["the defaults by name"][what], value, 1);
    end

    falls(found, "travel", 15, {"defaults", "damping 1", "damping 5"});
    falls(found, "spin", 40, {"friction 0", "defaults", "friction 1"});
    falls(found, "spin", 30, {"torque 10", "defaults", "torque -10"});
    -- The water that props drag along: they go further with it, and less so if it soon stops.
    falls(found, "travel", 5, {"input 10", "input 10, viscosity 10", "defaults"});
    falls(found, "spin", 15, {"input 10", "input 10, viscosity 10", "defaults"});
    falls(found, "spin", 50, {"aerodynamics", "defaults"});
    falls(found, "spin", 50, {"aerodynamics, damping 1", "damping 1"});
end);

-- Only what is a sphere to the physics has this.
live.Server("physics.balls", "gm_flatgrass", {}, function()
    local found = scenes({
        {
            "0",
            {
                balldamping = 0
            }
        },
        {"0.01", {}},
        {
            "1",
            {
                balldamping = 1
            }
        }
    }, function(pos)
        local entity = live.Keep(ents.Create("sent_ball"));
        entity:SetPos(pos);
        entity:Spawn();
        return entity;
    end);

    falls(found, "spin", 50, {"0", "0.01", "1"});
end);

live.Server("physics.density", "gm_flatgrass", {}, function()
    local found = scenes({
        {
            "2000",
            {
                density = 2000
            }
        },
        {"1000", {}},
        {
            "0",
            {
                density = 0
            }
        },
        {
            "-1000",
            {
                density = -1000
            }
        },
        {
            "no buoyancy",
            {},
            {
                fluid = false
            }
        }
    });

    falls(found, "rise", 100, {"2000", "1000", "0", "-1000"});
    for what, value in pairs(found["no buoyancy"]) do
        live.Near("density 0 is as no buoyancy: " .. what, found["0"][what], value, 1);
    end
end);

-- The same in the map's water, and a volume over it.
live.Server("physics.native", "gm_construct", {}, function()
    local pool = live.Pool(100);
    local above = pool + Vector(0, 0, 700);
    live.Box(above - Vector(300, 300, 300), above + Vector(300, 300, 0));
    local native, own = unpack(stir({pool, above}, 50, 100, 25));
    live.Above("it moves in the map's water", native.travel, 10);
    for what, value in pairs(native) do
        live.Near("as in the map's water: " .. what, own[what], value, math.abs(value) * 0.05 + 1);
    end
end);

live.Server("physics.drift", "gm_flatgrass", {}, function()
    local currents = {Vector(3, 0, 0), Vector(-3, 0, 0), Vector(0, 3, 0), Vector(0, -3, 0), Vector(0, 0, 3), Vector(0, 0, -3), Vector(6, 0, 0), Vector()};
    local props, moved = {}, {};
    for i, c in ipairs(currents) do
        -- As dense as the crate, which then stays where it is.
        volume(place(i), {
            density = 700,
            currentx = c.x,
            currenty = c.y,
            currentz = c.z
        });

        props[i] = live.Prop(place(i) - Vector(0, 0, 200));
    end

    live.Wait(66);
    for i, c in ipairs(currents) do
        moved[i] = props[i]:WorldSpaceCenter() - (place(i) - Vector(0, 0, 200));
        local along = c:IsZero() and 0 or moved[i]:Dot(c:GetNormalized());
        if i <= 6 then live.Near(("drift with %s"):format(c), along, 11.6, 2); end
        live.Below(("drift across %s"):format(c), (moved[i] - c:GetNormalized() * along):Length(), 1);
    end

    live.Above("more with twice the current", moved[7].x, moved[1].x * 1.8);
end);

-- How far a swimming player who does nothing is carried in a second, once as fast as the water.
local function carried(ply, at, current)
    ply:SetMoveType(MOVETYPE_WALK);
    live.Move(ply, at - current * 0.75, Angle());
    live.Wait(40);
    local from = ply:GetPos();
    live.Wait(66);
    live.Equal("the player swims", ply:WaterLevel(), 3);
    return ply:GetPos() - from;
end

live.Server("physics.swimmers", "gm_flatgrass", {"waterleveler.SetVolumeCurrent"}, function()
    local ply = live.Player();
    local still;
    for _, scene in ipairs({
        {"none", Vector(), {{}}},
        {"x+", Vector(100, 0, 0), {{100, 0, 0}}},
        {"x-", Vector(-100, 0, 0), {{-100, 0, 0}}},
        {"y+", Vector(0, 100, 0), {{0, 100, 0}}},
        {"y-", Vector(0, -100, 0), {{0, -100, 0}}},
        {"z+", Vector(0, 0, 100), {{0, 0, 100}}},
        {"z-", Vector(0, 0, -100), {{0, 0, -100}}},
        {"two alike", Vector(100, 0, 0), {{100, 0, 0}, {100, 0, 0}}},
        {"two against each other", Vector(), {{100, 0, 0}, {-100, 0, 0}}},
        {
            "no buoyancy",
            Vector(),
            {{100, 0, 0}},
            {
                fluid = false
            }
        }
    }) do
        local name, want, currents, opts = unpack(scene);
        local made = {};
        for i, c in ipairs(currents) do
            made[i] = volume(live.Air, {
                currentx = c[1],
                currenty = c[2],
                currentz = c[3]
            }, table.Copy(opts or {}));
        end

        local moved = carried(ply, live.Air - Vector(0, 0, 200), want);
        -- Without a current it sinks.
        still = still or moved;
        live.Near(name .. ": sideways", (moved - still - want):Length2D(), 0, 3);
        live.Near(name .. ": up", moved.z - still.z, want.z, 3);
        for _, entity in ipairs(made) do
            entity:Remove();
        end

        live.Wait(2);
    end
end);

-- The physics object of a volume is solid for a moment, in which nothing may take it for an obstacle.
live.Server("physics.made", "gm_flatgrass", {}, function()
    local ply = live.Player();
    local from = live.Air - Vector(0, 0, 275);
    ply:SetMoveType(MOVETYPE_WALK); -- its body collides with nothing in noclip
    live.Move(ply, from, Angle());
    local crates, at = {}, {};
    for i = 1, 3 do
        at[i] = live.Air + Vector(150 * i - 300, 150, -200);
        crates[i] = live.Prop(at[i], Angle(i * 20, i * 30, 0));
        crates[i]:GetPhysicsObject():EnableGravity(false);
    end

    live.Wait(2); -- until the body of the player is there
    live.Move(ply, from);
    for i, crate in ipairs(crates) do
        at[i] = crate:GetPos();
    end

    volume(live.Air, {});
    live.Equal("a shot passes through", util.TraceLine({
        start = live.Air - Vector(400, 0, 200),
        endpos = live.Air + Vector(400, 0, -200),
        mask = MASK_SHOT,
        filter = ply
    }).Hit, false);

    local stuck, aside = 0, 0;
    for _ = 1, 40 do
        ply:SetLocalVelocity(Vector(0, 0, 100)); -- it is only pushed when it moves
        live.Wait();
        if ply:GetPhysicsObject():HasGameFlag(FVPHYSICS_PENETRATING) then stuck = stuck + 1; end
        aside = math.max(aside, (ply:GetPos() - from):Length2D());
    end

    live.Equal("the player is not stuck", stuck, 0);
    live.Below("nor pushed aside", aside, 1);
    for i, crate in ipairs(crates) do
        live.Below("crate " .. i .. " is not pushed aside", (crate:GetPos() - at[i]):Length2D(), 5);
        live.Above("crate " .. i .. " floats up", crate:GetPos().z - at[i].z, 10);
    end
end);

local offset, half = Vector(20, 0, 110), Vector(90, 70, 50);
-- A crate with a volume above it that follows it.
local function carrier(pos, opts)
    local parent = live.Prop(pos);
    parent:GetPhysicsObject():EnableMotion(false);
    opts = opts or {};
    opts.parent = parent;
    return parent, live.Box(pos + offset - half, pos + offset + half, opts);
end

-- Whether the water and its fluid are where the parent has them, but for `slack` units.
local function follows(name, parent, entity, slack)
    local wrong = 0;
    for _ = 1, 300 do
        local p = Vector(live.Random(-1.5, 1.5) * half.x, live.Random(-1.5, 1.5) * half.y, live.Random(-1.5, 1.5) * half.z);
        local inside = math.min(half.x - math.abs(p.x), half.y - math.abs(p.y), half.z - math.abs(p.z));
        if math.abs(inside) > slack then
            local water = isWater(parent:LocalToWorld(offset + p));
            local wanted = inside > 0;
            if water ~= wanted then wrong = wrong + 1; end
        end
    end

    live.Equal(name .. ": wrong points", wrong, 0);
    local phys = entity:GetPhysicsObject();
    for _, corner in ipairs({Vector(), Vector(100, 0, 0), Vector(0, 100, 0)}) do
        live.Near(name .. ": fluid is off by", phys:LocalToWorld(corner):Distance(parent:LocalToWorld(offset + corner)), 0, slack);
    end
end

live.Server("physics.parents", "gm_flatgrass", {"waterleveler.MoveVolume", "WLWater.Attach", "WLWater.Follow", "WLWater.ParentPose", "hook Tick"}, function()
    local parent, entity = carrier(live.Air);
    live.Wait(5);
    follows("new", parent, entity, 1);
    parent:SetPos(live.Air + Vector(300, -200, 100));
    live.Wait(20);
    follows("put elsewhere", parent, entity, 1);
    parent:SetAngles(Angle(40, 120, -70));
    live.Wait(20);
    follows("turned", parent, entity, 1);
    local phys = parent:GetPhysicsObject();
    phys:EnableMotion(true);
    phys:Wake();
    phys:SetVelocity(Vector(0, 200, 200));
    phys:SetAngleVelocity(Vector(50, 90, 20));
    for i = 1, 3 do
        live.Wait(20);
        -- As far as it goes in two ticks.
        follows("thrown " .. i, parent, entity, 3 + parent:GetVelocity():Length() * 0.05);
    end

    for _ = 1, 1000 do
        if phys:IsAsleep() then break; end
        live.Wait();
    end

    live.Equal("it came to rest", phys:IsAsleep(), true);
    live.Wait(20);
    follows("asleep", parent, entity, 1);
    parent:Remove();
    live.Wait(5);
    live.Equal("gone with its parent", waterleveler.VolumeCount(), 0);
end);

live.Server("physics.carried", "gm_flatgrass", {}, function()
    -- A crate in the water it carries falls as one without water, also after its mass was changed.
    local function around(pos)
        local prop = live.Prop(pos);
        prop:GetPhysicsObject():EnableMotion(false);
        return prop, live.Box(pos - Vector(200, 200, 200), pos + Vector(200, 200, 200), {
            parent = prop,
            fluidOptions = {
                density = 3000
            }
        });
    end

    local free, parent, heavier = live.Prop(place(1)), around(place(2)), around(place(3));
    free:GetPhysicsObject():EnableMotion(false);
    live.Wait(5);
    for _, prop in ipairs({free, parent, heavier}) do
        prop:GetPhysicsObject():EnableMotion(true);
        prop:GetPhysicsObject():Wake();
    end

    live.Wait(5);
    heavier:GetPhysicsObject():SetMass(40);
    live.Wait(35);
    local fallen = live.Air.z - free:GetPos().z;
    live.Above("the free one fell", fallen, 50);
    live.Near("its own water does not lift it", live.Air.z - parent:GetPos().z, fallen, 2);
    live.Near("nor after a change of its mass", live.Air.z - heavier:GetPos().z, fallen, 2);
    -- Without its water it floats again.
    local pos = place(4);
    local prop, entity = around(pos);
    live.Wait(5);
    entity:Remove();
    live.Wait(5);
    volume(pos + Vector(0, 0, 20), {});
    prop:GetPhysicsObject():EnableMotion(true);
    prop:GetPhysicsObject():Wake();
    -- Others float in water that has been moved, and turned water has its current turned.
    local mover = carrier(place(5));
    local there = place(6);
    mover:SetPos(there);
    live.Wait(20);
    local crate = live.Prop(there + offset + Vector(0, 0, half.z + 10));
    live.Wait(400);
    live.Below("it floats again without its water", pos.z + 20 - prop:WorldSpaceCenter().z, 30);
    live.Below("a crate floats in water that was moved", there.z + offset.z + half.z - crate:WorldSpaceCenter().z, 30);
    local center = place(8);
    local turner = live.Prop(center + Vector(0, 0, 280));
    turner:GetPhysicsObject():EnableMotion(false);
    live.Box(center - Vector(300, 300, 300), center + Vector(300, 300, 300), {
        parent = turner,
        fluidOptions = {
            currentx = 100
        }
    });

    live.Wait(2);
    turner:SetAngles(Angle(0, 90, 0));
    live.Wait(20);
    local moved = carried(live.Player(), center, Vector(0, 100, 0));
    live.Near("the current turned with it: x", moved.x, 0, 3);
    live.Near("the current turned with it: y", moved.y, 100, 3);
end);

live.Server("physics.copies", "gm_flatgrass", {"WLWater.Describe"}, function()
    local parent, entity = carrier(live.Air, {
        liquid = "slime"
    });

    live.Wait(5);
    local copied = duplicator.Copy(parent);
    parent:Remove();
    live.Wait(5);
    live.Equal("nothing is left", waterleveler.VolumeCount(), 0);
    live.Equal("nor the fluid", IsValid(entity), false);
    local pasted = duplicator.Paste(live.Player(), copied.Entities, copied.Constraints);
    local _, copy = next(pasted);
    live.Keep(copy);
    copy:GetPhysicsObject():EnableMotion(false);
    live.Wait(5);
    live.Equal("the copy has a volume", waterleveler.VolumeCount(), 1);
    copy:SetPos(live.Air + Vector(400, 300, 100));
    copy:SetAngles(Angle(0, 45, 0));
    live.Wait(20);
    local middle = copy:LocalToWorld(offset);
    live.Equal("with its liquid, and it follows", bit.band(util.PointContents(middle), CONTENTS_SLIME) ~= 0, true);
    live.Equal("none above it", bit.band(util.PointContents(middle + Vector(0, 0, half.z + 2)), CONTENTS_SLIME) ~= 0, false);
end);

-- Nothing a player holds can reach the entity of a volume, and damage, which can, does nothing to it. A crate at the
-- same place shows that the test would notice.
live.Server("physics.hands", "gm_flatgrass", {}, function()
    local ply = live.Player();
    local at = live.Air;
    local events = {
        PhysgunPickup = 2,
        GravGunPunt = 2,
        GravGunPickupAllowed = 2,
        CanTool = 2
    };

    local target, reached = "", {};
    for event, argument in pairs(events) do
        hook.Add(event, "wl_live_hands", function(...)
            local what = select(argument, ...);
            if event == "CanTool" then what = what.Entity; end
            if IsValid(what) and what:GetClass() == target then reached[event] = true; end
        end);
    end

    local button = 0;
    hook.Add("StartCommand", "wl_live_hands", function(_, cmd) cmd:SetButtons(button); end);
    local function shape(name, ang, opts)
        local points = {};
        for i, p in ipairs(WLWater.ShapeHull(name, Vector(80, 80, 80), ang.p, ang.y, ang.r) or {}) do
            points[i] = p + at;
        end
        return live.Made(WLWater.SpawnHull(nil, points, opts));
    end

    local function box(opts)
        return live.Box(at - Vector(40, 40, 40), at + Vector(40, 40, 40), opts);
    end

    local kinds = {
        crate = function()
            local crate = live.Prop(at);
            crate:GetPhysicsObject():EnableGravity(false);
            return {crate};
        end,
        volumes = function()
            return {
                box(),
                box({
                    fluid = false
                }),
                shape("diamond", Angle()),
                shape("box", Angle(20, 30, 0))
            };
        end
    };

    ply:Give("weapon_physgun");
    ply:Give("weapon_physcannon");
    ply:Give("weapon_pistol");
    ply:Give("gmod_tool");
    ply:GiveAmmo(50, "Pistol", true);
    local tries = {{"weapon_physgun", IN_ATTACK}, {"weapon_physcannon", IN_ATTACK2}, {"weapon_physcannon", IN_ATTACK}, {"weapon_pistol", IN_ATTACK}, {"weapon_crowbar", IN_ATTACK}, {"gmod_tool", IN_ATTACK}};
    local function untouched(name, list)
        local count = 0;
        for _, entity in ipairs(list) do
            if IsValid(entity) and entity:GetPos() == at and entity:GetAngles() == Angle() and not entity:IsOnFire() then count = count + 1; end
        end

        live.Equal(name .. ": untouched", count, #list);
        live.Equal(name .. ": volumes", waterleveler.VolumeCount(), #list);
    end

    for name, make in SortedPairs(kinds) do
        reached = {};
        -- From outside, and volumes from inside.
        for _, far in ipairs(name == "crate" and {75} or {75, 10}) do
            for _, try in ipairs(tries) do
                local list = make();
                target = list[1]:GetClass();
                ply:SelectWeapon(try[1]);
                live.Move(ply, at - Vector(far, 0, 0) - ply:GetViewOffset(), Angle());
                live.Wait(45); -- the weapon is ready
                button = try[2];
                live.Wait(10);
                button = 0;
                live.Wait(2);
                if name ~= "crate" then untouched(("%s %d from %d"):format(try[1], try[2], far), list); end
                for _, entity in ipairs(list) do
                    if IsValid(entity) then entity:Remove(); end
                end

                live.Wait(2);
            end
        end

        for event in SortedPairs(events) do
            live.Equal(name .. ": " .. event, reached[event] or false, name == "crate");
        end
    end

    live.Move(ply, at - Vector(2000, 0, 0), Angle());
    local list = kinds.volumes();
    for _, kind in ipairs({DMG_BLAST, DMG_BURN, DMG_DISSOLVE, DMG_CRUSH, DMG_BULLET}) do
        local damage = DamageInfo();
        damage:SetDamage(100000);
        damage:SetDamageType(kind);
        damage:SetAttacker(ply);
        damage:SetInflictor(ply);
        damage:SetDamageForce(Vector(1e6, 0, 1e6));
        damage:SetDamagePosition(at);
        util.BlastDamageInfo(damage, at + Vector(0, 0, 50), 300);
        for _, entity in ipairs(list) do
            if IsValid(entity) then entity:TakeDamageInfo(damage); end
        end

        live.Wait(5);
        untouched("damage " .. kind, list);
    end

    hook.Remove("StartCommand", "wl_live_hands");
    for event in pairs(events) do
        hook.Remove(event, "wl_live_hands");
    end
end);

-- The client makes the splashes the server tells it of.
local splashes = {};
if SERVER then
    util.AddNetworkString("wl_live_splash");
    net.Receive("wl_live_splash", function() splashes[#splashes + 1] = net.ReadVector(); end);
else
    hook.Add("EntityEmitSound", "wl_live_splash", function(sound)
        if sound.OriginalSoundName ~= "Physics.WaterSplash" or not sound.Pos then return; end
        net.Start("wl_live_splash");
        net.WriteVector(sound.Pos);
        net.SendToServer();
    end);
end

-- The surface is the face that is on top now, not the one that was: crates float to it and splash at it, also those
-- that come in through a side.
live.Server("physics.tipped", "gm_flatgrass", {}, function()
    local parents, size = {}, Vector(150, 120, 60);
    local turns = {Angle(0, 0, 90), Angle(180, 0, 0), Angle(90, 0, 0), Angle(0, 0, 45)};
    local tops = {120, 60, 150, (120 + 60) * math.sqrt(0.5)};
    -- At 45 degrees the top is an edge.
    local edge = Vector(0, size.y, size.z);
    edge:Rotate(turns[4]);
    if edge.z < 1 then
        edge = Vector(0, -size.y, size.z);
        edge:Rotate(turns[4]);
    end

    local function topAt(i, y)
        return i == 4 and tops[i] - math.abs(y - edge.y) or tops[i];
    end

    for i in ipairs(turns) do
        local parent = live.Prop(place(i), nil, "models/props_junk/popcan01a.mdl");
        parent:GetPhysicsObject():EnableMotion(false);
        live.Box(place(i) - size, place(i) + size, {
            parent = parent
        });

        parents[i] = parent;
    end

    live.Wait(5);
    live.Move(live.Player(), place(2) + Vector(0, -600, 300), Angle(20, 90, 0));
    live.Wait(20);
    splashes = {};
    for i, parent in ipairs(parents) do
        parent:SetAngles(turns[i]);
    end

    live.Wait(40);
    live.Equal("a turn itself makes no splash", #splashes, 0);
    live.Equal("fluids", waterleveler.FluidCount(), 5); -- two slopes at 45 degrees
    local crates = {};
    for i, turn in ipairs(turns) do
        local at = place(i);
        -- One falls in from above, one is thrown at a side.
        crates[i] = live.Prop(at + Vector(0, 0, tops[i] + 60));
        local thrown = live.Prop(at + Vector(0, -260, 20));
        thrown:GetPhysicsObject():SetVelocity(Vector(0, 500, 60));
        live.Equal(("%s: the top"):format(turn), isWater(at + Vector(0, 0, topAt(i, 0) - 2)) and not isWater(at + Vector(0, 0, topAt(i, 0) + 2)), true);
    end

    live.Wait(50);
    for i, turn in ipairs(turns) do
        local count = 0;
        for _, pos in ipairs(splashes) do
            local off = pos - place(i);
            if math.abs(off.x) < 350 and math.abs(off.y) < 350 then
                count = count + 1;
                live.Near(("%s: height of splash %d"):format(turn, count), off.z, topAt(i, off.y), 25);
            end
        end

        live.Above(("%s: splashes"):format(turn), count, 0);
    end

    live.Wait(200);
    for i = 1, 3 do
        live.Near(("%s: the crate floats at the top"):format(turns[i]), crates[i]:WorldSpaceCenter().z - place(i).z, tops[i] - 10, 20);
    end

    -- Turning on and on, with crates in it.
    for step = 1, 150 do
        for _, parent in ipairs(parents) do
            parent:SetAngles(Angle(step * 7, 0, step * 4));
        end

        live.Wait();
    end

    live.Wait(30);
    live.Equal("volumes", waterleveler.VolumeCount(), #parents);
    for _, parent in ipairs(parents) do
        parent:Remove();
    end

    live.Wait(5);
    live.Equal("no fluid is left", waterleveler.FluidCount(), 0);
    live.Equal("nor an entity", #ents.FindByClass("wl_fluid"), 0);
end);

-- Advanced Duplicator 2 as it is on the Workshop: an area with a volume and a prop that carries one is copied, saved,
-- loaded and pasted turned.
live.Server("physics.dupe2", "gm_flatgrass", {}, function()
    local dupe2 = rawget(_G, "AdvDupe2");
    local function wait(done)
        for _ = 1, 600 do
            if done() then return; end
            live.Wait();
        end

        error("Advanced Duplicator 2 did not finish");
    end

    local ply = live.Player();
    local from, size = place(1), Vector(150, 120, 60);
    local loose = live.Box(from - size, from + size, {
        liquid = "slime",
        fluidOptions = {
            density = 1500
        },
        look = {
            fogColor = Color(20, 120, 60),
            fogStart = 5,
            fogEnd = 300
        }
    });

    local parent, rider = carrier(from + Vector(0, 0, 200));
    live.Wait(5);
    live.Equal("a volume can be copied", dupe2.duplicator.IsCopyable(loose), true);
    live.Equal("one that is carried is copied with its parent", dupe2.duplicator.IsCopyable(rider), false);
    local found = {};
    for _, ent in ipairs({loose, parent}) do
        found[ent:EntIndex()] = ent;
    end

    local entities, constraints = dupe2.duplicator.AreaCopy(ply, found, from, false);
    live.Wait(5);
    live.Near("copying leaves it where it is", loose:GetPos():Distance(from), 0, 0.1);
    live.Equal("and its water", isWater(from) or bit.band(util.PointContents(from), CONTENTS_SLIME) ~= 0, true);
    local saved;
    dupe2.Encode({
        Entities = entities,
        Constraints = constraints,
        HeadEnt = {
            Index = loose:EntIndex(),
            Pos = from,
            Z = 0
        },
        Description = ""
    }, dupe2.GenerateDupeStamp(ply), function(data) saved = data; end);

    wait(function() return saved; end);
    for i, unfreeze in ipairs({0, 1}) do
        ply:ConCommand("advdupe2_paste_unfreeze " .. unfreeze);
        live.Wait(10);
        dupe2.LoadDupe(ply, dupe2.Decode(saved));
        local before = {};
        for _, ent in ents.Iterator() do
            before[ent] = true;
        end

        local to = place(i + 1);
        local name = unfreeze == 0 and "frozen: " or "unfrozen: ";
        dupe2.InitPastingQueue(ply, to, Angle(0, 90, 0), nil, true, true, false, false);
        wait(function() return #dupe2.JobManager.Queue == 0; end);
        local copy, prop;
        for _, ent in ents.Iterator() do
            if not before[ent] then
                if ent:GetClass() == "wl_fluid" and not ent.DoNotDuplicate then copy = ent; end
                if ent:GetClass() == "prop_physics" then prop = ent; end
            end
        end

        live.Keep(prop);
        live.Equal(name .. "volumes", waterleveler.VolumeCount(), 3 + i); -- the first prop is gone
        live.Wait(66);
        live.Near(name .. "it stays where it was put", copy:GetPos():Distance(to), 0, 0.1);
        local function slime(x, y, z)
            return bit.band(util.PointContents(to + Vector(x, y, z)), CONTENTS_SLIME) ~= 0;
        end

        live.Equal(name .. "its liquid and its turn", slime(0, 140, 50) and not slime(140, 0, 50) and not slime(0, 140, 70), true);
        live.Equal(name .. "its density", WLWater.Describe(copy.WLVolumeId).fluidOptions.density, 1500);
        live.Equal(name .. "its color", WLWater.Describe(copy.WLVolumeId).look.fogColor.g, 120);
        live.Equal(name .. "the other follows its parent", isWater(prop:LocalToWorld(offset)), true);
        prop:Remove(); -- it floats too, with its water
        live.Wait(5);
        local crate = live.Prop(to + Vector(0, 0, 90));
        live.Wait(200);
        live.Near(name .. "a crate floats in it", crate:WorldSpaceCenter().z - to.z, size.z, 35);
        crate:Remove();
        live.Keep(copy);
    end
end);

-- What carries water is not in it: it makes no splash there however it moves, in a volume of any shape and also when it
-- is turned, and others still do.
live.Server("physics.rider", "gm_flatgrass", {}, function()
    live.Move(live.Player(), place(2) + Vector(0, -600, 300), Angle(20, 90, 0));
    live.Wait(20);
    local parents = {};
    for i, size in ipairs({Vector(100, 100, 100), Vector(30, 30, 20), Vector(300, 300, 20)}) do
        local parent = live.Prop(place(i) + Vector(0, 0, 300), nil, "models/props_c17/oildrum001.mdl");
        live.Box(parent:GetPos() - size, parent:GetPos() + size, {
            parent = parent
        });

        parents[i] = parent;
    end

    live.Wait(2);
    splashes = {};
    for _, parent in ipairs(parents) do
        local phys = parent:GetPhysicsObject();
        phys:SetMass(5000); -- it falls: one that its water lifts stays in it, without a splash
        phys:Wake();
        phys:SetVelocity(Vector(50, 0, 300));
        phys:SetAngleVelocity(Vector(200, 300, 100));
    end

    live.Wait(200);
    for _, parent in ipairs(parents) do
        parent:GetPhysicsObject():SetMass(40);
        parent:GetPhysicsObject():SetVelocity(Vector(-100, 0, 400));
    end

    live.Wait(200);
    live.Equal("splashes of what carries the water", #splashes, 0);
    local parent = parents[1];
    parent:GetPhysicsObject():EnableMotion(false);
    parent:SetPos(place(1));
    parent:SetAngles(Angle());
    live.Wait(40);
    splashes = {};
    local crate = live.Prop(place(1) + Vector(60, 0, 250));
    live.Wait(300);
    live.Above("splashes of a crate that falls in", #splashes, 0);
    live.Above("which floats", crate:GetPos().z - place(1).z, 50);
end);
