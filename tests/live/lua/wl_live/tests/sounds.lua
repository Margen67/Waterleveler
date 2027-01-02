-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Which sound an explosion gets, by its name alone: nothing has to be heard. The map's own water is the measure.
local live = WLLive;
local kinds = {"barrel", "grenade", "rocket", "slam"};
if SERVER then
    util.AddNetworkString("wl_live_blast");
    local make = {
        env_explosion = function(pos)
            local blast = live.Keep(ents.Create("env_explosion"));
            blast:SetPos(pos);
            blast:SetKeyValue("iMagnitude", "20");
            blast:Spawn();
            blast:Fire("Explode");
        end,
        barrel = function(pos)
            local barrel = live.Prop(pos, Angle(), "models/props_c17/oildrum001_explosive.mdl");
            barrel:GetPhysicsObject():EnableMotion(false);
            barrel:Fire("Break");
        end,
        grenade = function(pos)
            local grenade = live.Keep(ents.Create("npc_grenade_frag"));
            grenade:SetPos(pos);
            grenade:Spawn();
            grenade:SetMoveType(MOVETYPE_NONE);
            grenade:Fire("SetTimer", "0.05");
        end,
        rocket = function(pos)
            local rocket = live.Keep(ents.Create("rpg_missile"));
            rocket:SetPos(pos);
            rocket:SetOwner(live.Player());
            rocket:Spawn();
            live.Prop(pos + Vector(30, 0, 0)):GetPhysicsObject():EnableMotion(false); -- what it hits
            rocket:SetMoveType(MOVETYPE_FLY);
            rocket:SetVelocity(Vector(500, 0, 0));
        end,
        slam = function(pos)
            local slam = live.Keep(ents.Create("npc_satchel"));
            slam:SetPos(pos);
            slam:Spawn();
            slam:SetMoveType(MOVETYPE_NONE);
            slam:Fire("Explode");
        end
    };

    net.Receive("wl_live_blast", function() make[net.ReadString()](net.ReadVector()); end);
end

live.Client("sounds.explosions", "gm_construct", {}, function()
    live.Player();
    local pool = live.Pool(185);
    local volume, slime, size = pool + Vector(0, 0, 1400), pool + Vector(1200, 0, 1400), Vector(200, 200, 0);
    live.Box(volume - size - Vector(0, 0, 800), volume + size);
    live.Box(slime - size - Vector(0, 0, 800), slime + size, {
        liquid = "slime"
    });

    for name, at in pairs({
        pool = pool,
        volume = volume,
        slime = slime,
        air = volume + Vector(0, 0, 800)
    }) do
        SetGlobalVector("wl_live_" .. name, at);
    end
end, function()
    live.Wait(30);
    local top, heard;
    hook.Add("EntityEmitSound", "wl_live", function(sound)
        -- Far from others: the last one may still go off.
        if heard and sound.Pos and sound.SoundName:find("explode") and sound.Pos:DistToSqr(top) < 300 ^ 2 then
            heard.muffled = heard.muffled or sound.SoundName:find("underwater_explode") ~= nil;
            heard.depth = heard.depth or top.z - sound.Pos.z;
            heard.count = heard.count + 1;
        end
    end);

    local function blast(kind, depth)
        heard = {
            muffled = false,
            count = 0
        };

        net.Start("wl_live_blast");
        net.WriteString(kind);
        net.WriteVector(top - Vector(0, 0, depth));
        net.SendToServer();
        live.Wait(25);
        return heard;
    end

    local edge = {};
    for _, place in ipairs({"pool", "volume"}) do
        top = GetGlobalVector("wl_live_" .. place, vector_origin);
        local plain, muffled = blast("env_explosion", 100).depth or 0, blast("env_explosion", 175);
        live.Equal(place .. ": muffled when deep", muffled.muffled, true);
        local high = muffled.depth or 0;
        local up = 100 - plain; -- it goes off a little above
        while high - plain > 1 do
            local middle = (high + plain) / 2;
            if blast("env_explosion", middle + up).muffled then
                high = middle;
            else
                plain = middle;
            end
        end

        edge[place] = high;
        for _, kind in ipairs(kinds) do
            local shallow, deep = blast(kind, 60), blast(kind, 180);
            live.Above(place .. ", " .. kind .. ": heard, shallow and deep", math.min(shallow.count, deep.count), 0);
            live.Equal(place .. ", " .. kind .. ": muffled when shallow", shallow.muffled, false);
            live.Equal(place .. ", " .. kind .. ": muffled when deep", deep.muffled, true);
        end
    end

    live.Near("the depth from where it is muffled", edge.volume, edge.pool, 1.1);
    for _, place in ipairs({"slime", "air"}) do
        top = GetGlobalVector("wl_live_" .. place, vector_origin);
        for _, kind in ipairs({"env_explosion", unpack(kinds)}) do
            local deep = blast(kind, 180);
            live.Above(place .. ", " .. kind .. ": heard", deep.count, 0);
            live.Equal(place .. ", " .. kind .. ": muffled", deep.muffled, false);
        end
    end

    hook.Remove("EntityEmitSound", "wl_live");
end);
