-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- A real server with two players, each a game of their own: the host, and a guest who joined over the network.
local live = WLLive;
local function ground()
    return util.TraceLine({
        start = live.Air,
        endpos = live.Air - Vector(0, 0, 4000),
        mask = MASK_SOLID_BRUSHONLY
    }).HitPos;
end

-- Volumes from before the guest joined, and from after: the client has each of them, until it is removed.
live.Duo("multi.join", "gm_flatgrass", {"message wl_volumes", "hook PlayerInitialSpawn"}, function(_, guest)
    live.Wait(200); -- two seconds after joining the server tells what is there
    local function ask(name, count, early, late)
        local told = live.Clients({guest})[guest][1];
        live.Equal(name .. ": volumes on the server", waterleveler.VolumeCount(), count);
        live.Equal(name .. ": on the client", told.count, count);
        live.Equal(name .. ": in the one from before", told.early, early);
        live.Equal(name .. ": in the one from after", told.late, late);
    end

    ask("joined", 1, true, false);
    local box = live.Box(live.Air - Vector(50, 50, 50), live.Air + Vector(50, 50, 50));
    live.Wait(40);
    ask("one more", 2, true, true);
    box:Remove();
    live.Wait(40);
    ask("removed", 1, true, false);
end, function()
    local function water(at)
        return bit.band(util.PointContents(at), CONTENTS_WATER) ~= 0;
    end

    live.Tell({
        count = waterlevelercore.VolumeCount(),
        early = water(live.Early),
        late = water(live.Air)
    });
end);

-- What the guest does, in movement commands: for how many, where to, and what is held.
local steps = {{55, 0, 400}, {40, 0, 400, IN_JUMP}, {30, 60, 400, 0, -40}, {45, 90, 0, IN_JUMP}, {35, 0, 0}, {35, 180, 400, IN_DUCK}, {40, 250, 400, IN_JUMP}, {40, 250, 400, IN_SPEED}, {60, 120, 400, IN_SPEED}, {45, 0, 400, 0, 30}, {40, 30, 400, IN_JUMP}};
local function act()
    local done, positions = 0, {};
    local started = false;
    hook.Add("StartCommand", "wl_live_multi", function(_, cmd)
        cmd:ClearMovement();
        cmd:ClearButtons();
        if not started then return; end
        local left = done;
        for _, step in ipairs(steps) do
            if left < step[1] then
                cmd:SetViewAngles(Angle(step[5] or 0, step[2], 0));
                cmd:SetForwardMove(step[3]);
                cmd:SetButtons(step[4] or 0);
                break;
            end

            left = left - step[1];
        end

        -- Those with number 0 are not commands, only frames between them.
        if cmd:CommandNumber() ~= 0 then done = done + 1; end
    end);

    hook.Add("FinishMove", "wl_live_multi", function(ply, mv)
        if not (started and IsFirstTimePredicted()) then return; end
        local at = mv:GetOrigin();
        positions[#positions + 1] = {ply:GetCurrentCommand():CommandNumber(), at.x, at.y, at.z};
    end);

    live.Wait(60);
    started = true;
    local total = 0;
    for _, step in ipairs(steps) do
        total = total + step[1];
    end

    while done < total do
        live.Wait();
    end

    hook.Remove("StartCommand", "wl_live_multi");
    hook.Remove("FinishMove", "wl_live_multi");
    live.Tell(positions);
end

-- After how many commands the client's own guess of where its player is differs from where the server puts them. One
-- or two do now and then, on dry land as well.
local function errors(guest, setup)
    local at = ground();
    setup(at);
    live.Move(guest, at + Vector(-250, 0, 1), Angle());
    guest:SetMoveType(MOVETYPE_WALK);
    live.Wait(40);
    local seen, wet, crossed = {}, 0, 0;
    local was = false;
    hook.Add("FinishMove", "wl_live_multi", function(ply, mv)
        if ply ~= guest then return; end
        seen[ply:GetCurrentCommand():CommandNumber()] = mv:GetOrigin();
        local now = ply:WaterLevel() > 0;
        if now then wet = wet + 1; end
        if now ~= was then crossed = crossed + 1; end
        was = now;
    end);

    local told = live.Clients({guest})[guest][1];
    live.Wait(20);
    hook.Remove("FinishMove", "wl_live_multi");
    local off, count = 0, 0;
    for _, line in ipairs(told) do
        local there = seen[line[1]];
        if there then
            local far = there:Distance(Vector(line[2], line[3], line[4]));
            off, count = off + (far > 0.1 and 1 or 0), count + 1;
        end
    end

    for _, entity in ipairs(ents.FindByClass("wl_fluid")) do
        entity:Remove();
    end

    live.Wait(10);
    return off, count, wet, crossed;
end

local scenes = {
    dry = function() end,
    still = function(at) live.Box(at + Vector(-150, -200, 0), at + Vector(200, 200, 120)); end,
    current = function(at)
        live.Box(at + Vector(-150, -200, 0), at + Vector(200, 200, 120), {
            fluidOptions = {
                currentx = 20,
                currenty = 90
            }
        });
    end,
    tilted = function(at)
        local points = {};
        for i, p in ipairs(WLWater.ShapeHull("diamond", Vector(300, 300, 160), 15, 20, 0) or {}) do
            points[i] = p + at + Vector(0, 0, 80);
        end

        live.Made(WLWater.SpawnHull(nil, points));
    end
};

live.Duo("multi.prediction", "gm_flatgrass", {"Player prediction"}, function(_, guest)
    for name, setup in SortedPairs(scenes) do
        local off, count, wet, crossed = errors(guest, setup);
        live.Above(name .. ": commands compared", count, 400);
        live.Below(name .. ": commands with an error", off, 10);
        if name ~= "dry" then
            live.Above(name .. ": commands in water", wet, 80);
            live.Above(name .. ": times in or out", crossed, 1);
        end
    end
end, act);

-- The same without the client module: the client knows of no water.
live.Duo("multi.bare", "gm_flatgrass", {}, function(_, guest)
    local off, count = errors(guest, scenes.dry);
    live.Above("dry: commands compared", count, 400);
    live.Below("dry: commands with an error", off, 10);
    for _, name in ipairs({"still", "current"}) do
        local wrong, compared, wet = errors(guest, scenes[name]);
        live.Above(name .. ": commands compared", compared, 400);
        live.Above(name .. ": commands in water", wet, 80);
        live.Above(name .. ": commands with an error", wrong, 50);
    end
end, act);

-- What the guest does by themself is theirs to predict: the server shows it to everyone else. So each of the two
-- must get every splash once, at the surface.
local deep = Vector(0, 0, 150);
local function here()
    return GetGlobalString("wl_live_act");
end

local function see(host, guest, what, pos, ang)
    SetGlobalString("wl_live_act", what);
    guest:Give("weapon_pistol");
    guest:Give("weapon_crowbar");
    guest:SelectWeapon(what == "shoot" and "weapon_pistol" or "weapon_crowbar");
    guest:SetMoveType(MOVETYPE_NOCLIP);
    live.Move(guest, pos, ang);
    live.Seconds(1); -- the weapon is ready
    if what == "fall" then guest:SetMoveType(MOVETYPE_WALK); end
    local told = live.Clients({host, guest});
    return told[host][1], told[guest][1];
end

local function attack()
    if here() == "fall" or LocalPlayer():EntIndex() == 1 then return; end
    hook.Add("CreateMove", "wl_live_multi", function(cmd) cmd:AddKey(IN_ATTACK); end);
end

live.Duo("multi.splashes", "gm_flatgrass", {"message wl_effects", "hook SetupMove", "hook FinishMove"}, function(host, guest)
    local at = ground();
    local top = (at + deep).z;
    live.Box(at - Vector(200, 200, -1), at + Vector(200, 200, 0) + deep);
    live.Move(host, at + Vector(-500, 0, 200), Angle(20, 0, 0));
    local found = {};
    for _, on in ipairs({"1", "0"}) do
        RunConsoleCommand("waterleveler_mp_effects", on);
        live.Seconds(0.3);
        found[on] = {};
        for name, place in SortedPairs({
            fall = Vector(0, 0, 450),
            swing = Vector(0, 0, 100)
        }) do
            local others, own = see(host, guest, name, at + place, Angle(name == "swing" and 80 or 0, 0, 0));
            name = name .. (on == "1" and ", predicted" or ", not predicted");
            found[on][#found[on] + 1] = #own;
            live.Above(name .. ": splashes the other player gets", #others, 0);
            live.Equal(name .. ": that the swimmer gets", #own, on == "1" and #others or 0);
            for _, list in ipairs({others, own}) do
                for _, z in ipairs(list) do
                    -- A body's is where it was at the tick it went in, up to one tick of falling away.
                    live.Near(name .. ": height over the surface", z - top, 0, place.z > 150 and 12 or 1);
                end
            end
        end
    end

    RunConsoleCommand("waterleveler_mp_effects", "1");
    live.Effect("waterleveler_mp_effects", found["1"][1] + found["1"][2], found["0"][1] + found["0"][2], 1.5);
end, function()
    local heights = {};
    hook.Add("EntityEmitSound", "wl_live_multi", function(sound) if sound.OriginalSoundName == "Physics.WaterSplash" then heights[#heights + 1] = sound.Pos.z; end end);
    attack();
    live.Seconds(1.6);
    hook.Remove("CreateMove", "wl_live_multi");
    live.Seconds(0.4);
    hook.Remove("EntityEmitSound", "wl_live_multi");
    live.Tell(heights);
end);

-- Bullets leave bubbles in the water: the shooter sees them, and so does who looks on from beside.
live.Duo("multi.bubbles", "gm_flatgrass", {}, function(host, guest)
    local at = ground();
    live.Box(at - Vector(400, 400, -1), at + Vector(400, 400, 0) + deep, {
        material = ""
    });

    local found = {};
    for _, on in ipairs({"1", "0"}) do
        RunConsoleCommand("waterleveler_mp_effects", on);
        live.Move(host, at + Vector(100, -150, 20), Angle(0, 90, 0));
        live.Seconds(0.3);
        found[on] = {see(host, guest, "shoot", at + Vector(-300, 0, 20), Angle())};
    end

    RunConsoleCommand("waterleveler_mp_effects", "1");
    for i, name in ipairs({"beside", "the shooter"}) do
        live.Above(name .. ": pixels with bubbles", found["1"][i], 8);
        live.Below(name .. ": with the option off, only the shot itself", found["0"][i], 6);
    end
end, function()
    for name, value in pairs({
        waterleveler_underwater_flecks = "0",
        waterleveler_underwater_warp = "0"
    }) do
        live.Set(name, value);
    end

    RunConsoleCommand("r_drawviewmodel", "0"); -- the guest's is on
    live.Draw(function()
        local eye = EyeAngles();
        live.Quad(EyePos() + eye:Forward() * 260, eye:Right() * 900, eye:Up() * 500, Color(30, 30, 30));
    end);

    live.Seconds(0.3);
    -- Over the ground and the empty shells. The muzzle flash and the smoke are darker than the bubbles.
    local points = {};
    for _, point in ipairs(live.Pixels(4)) do
        if point.y < ScrH() * 0.42 then points[#points + 1] = point; end
    end

    attack();
    local most, till = 0, CurTime() + 1.5;
    while CurTime() < till do
        local colors, count = live.Colors(points), 0;
        for _, color in ipairs(colors) do
            if color.y > 0.55 then count = count + 1; end
        end

        most = math.max(most, count);
        live.Seconds(0.05);
    end

    live.Picture("bubbles-" .. LocalPlayer():EntIndex() .. "-" .. WLWater.MPEffects:GetString());
    hook.Remove("CreateMove", "wl_live_multi");
    live.Tell(most);
end);
