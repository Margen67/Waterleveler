-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- waterleveler_splashes.lua (client)
-- In multiplayer the game sends your own water entry and exit splashes and your crowbar and
-- stunstick splashes to everyone but you, expecting your client to predict them, which it
-- does not. This predicts them, with the server's values, while waterleveler_mp_effects is on.
-- In singleplayer the server's own effects arrive.
if game.SinglePlayer() then return; end
-- CWeaponCrowbar's and CWeaponStunStick's fire rates; both reach 75 units.
local refire = {
    weapon_crowbar = 0.4,
    weapon_stunstick = 0.8
};

local reach = 75;
local up = Vector(0, 0, 1);
local levelBefore; -- the water level before the move, or nil
local nextSwing = 0;
---@param name string
---@param pos Vector
---@param normal Vector
---@param scale number
---@param slime boolean
local function effect(name, pos, normal, scale, slime)
    local data = EffectData();
    data:SetOrigin(pos);
    data:SetNormal(normal);
    data:SetScale(scale);
    data:SetFlags(slime and 1 or 0); -- FX_WATER_IN_SLIME
    util.Effect(name, data);
end

local liquid = bit.bor(CONTENTS_WATER, CONTENTS_SLIME);
local function isWater(contents)
    return bit.band(contents, liquid) ~= 0;
end

-- CBasePlayer::Splash: a ripple when slow, a splash when fast.
local function bodySplash(ply, mv)
    if not levelBefore then return; end
    local wasDry, dry = levelBefore == 0, ply:WaterLevel() == 0;
    if wasDry == dry then return; end
    local pos = mv:GetOrigin();
    local slime = bit.band(util.PointContents(pos), CONTENTS_SLIME) ~= 0;
    if mv:GetVelocity():Length() < 300 then
        effect("waterripple", pos, up, math.Rand(10, 12), slime);
    else
        effect("watersplash", pos, up, math.Rand(6, 8), slime);
    end
end

-- The bludgeons' ImpactWater: a swing from above the water that ends in it.
local function meleeSplash(ply, mv)
    if not mv:KeyDown(IN_ATTACK) or ply:InVehicle() then return; end
    local weapon = ply:GetActiveWeapon();
    if not IsValid(weapon) then return; end
    local delay = refire[weapon:GetClass()];
    if not delay then return; end
    local now = CurTime();
    if now < nextSwing or now < weapon:GetNextPrimaryFire() then return; end
    nextSwing = now + delay;
    local from = ply:GetShootPos();
    local swing = util.TraceLine({
        start = from,
        endpos = from + ply:GetAimVector() * reach,
        filter = ply,
        mask = MASK_SHOT_HULL
    });

    local to = swing.HitPos;
    if isWater(util.PointContents(from)) or not isWater(util.PointContents(to)) then return; end
    local surface = util.TraceLine({
        start = from,
        endpos = to,
        filter = ply,
        mask = MASK_WATER
    });

    -- A volume only splashes at its surface.
    local isSide = waterlevelercore and waterlevelercore.IsSide;
    if surface.Fraction < 1 and not (isSide and isSide(surface.HitPos:Unpack())) then effect("watersplash", surface.HitPos, surface.HitNormal, 8, bit.band(surface.Contents, CONTENTS_SLIME) ~= 0); end
end

local function before(ply)
    levelBefore = ply:WaterLevel();
end

local function after(ply, mv)
    if not IsFirstTimePredicted() or not ply:Alive() then return; end
    bodySplash(ply, mv);
    meleeSplash(ply, mv);
end

local function apply(on)
    levelBefore = nil;
    if on then
        hook.Add("SetupMove", "waterleveler_splashes", before);
        hook.Add("FinishMove", "waterleveler_splashes", after);
    else
        hook.Remove("SetupMove", "waterleveler_splashes");
        hook.Remove("FinishMove", "waterleveler_splashes");
    end
end

-- The server tells when it changes: callbacks for its convars are not to be relied on here.
net.Receive("wl_effects", function() apply(net.ReadBool()); end);
apply(WLWater.MPEffects:GetBool());
