-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The client half of the Water Volume script (drawing, materials,
-- the debug commands). Shared parts: autorun/waterleveler_volumes.lua.
-- The server sends the volumes (the "wl_volumes" net message); each one is drawn as a
-- translucent mesh with its material, and one without is not drawn at all. The Debug section of the tool's menu draws every
-- volume as a solid colour and/or outlined (blue water, green slime), whatever it looks like.
-- The engine side of the volumes on this client is the client module (waterlevelercore),
-- loaded by autorun/client/waterleveler.lua.
-- Client half of the networked fluid entity (invisible; the volume is drawn below).
scripted_ents.Register({
    Type = "anim",
    Draw = function() end
}, "wl_fluid");

local boxes = {}; -- every volume (unordered: a removed one's place goes to the last); also by id in `byId`
-- Set whenever the volumes change; the draw hook then rebuilds its order even if the view is the same.
local drawDirty = true;
local byId = {};
local parented = {}; -- by id, those that follow an entity
local applyNative, forget; -- defined with the materials below
local updateHooks; -- defined with the drawing code below
local modeReset, modeAdd, modeRemove = 0, 1, 2;
local function readVector()
    return Vector(net.ReadFloat(), net.ReadFloat(), net.ReadFloat());
end

--- What tells one look from another: all its values, and which are missing.
---@param look table
---@return string
function WLWater.LookKey(look)
    local parts = {look.fogStart, look.fogEnd};
    for _, name in ipairs(WLWater.LookColors) do
        parts[#parts + 1] = tostring(look[name]);
    end

    for _, name in ipairs(WLWater.LookNumbers) do
        parts[#parts + 1] = look[name] or "-";
    end
    return table.concat(parts, " ");
end

local function readBox()
    local id = net.ReadUInt(32);
    local mins, maxs = readVector(), readVector();
    local b = {
        id = id,
        mins = mins,
        maxs = maxs,
        material = net.ReadString(),
        liquid = net.ReadString(),
        tool = net.ReadBool(),
        persist = true -- as opposed to the tool's preview
    };

    if net.ReadBool() then
        b.parent = net.ReadUInt(16);
        WLWater.Attach(b, readVector(), Angle(net.ReadFloat(), net.ReadFloat(), net.ReadFloat()));
    end

    -- The chunk the volume is in (the Infinite Map addon; zero elsewhere).
    b.chunk = Vector(net.ReadInt(32), net.ReadInt(32), net.ReadInt(32));
    local hullCount = net.ReadUInt(6);
    if hullCount > 0 then
        -- A hull, or a group of them: the corners of each (the box above is the box around them).
        b.hull = true;
        b.flats = {}; -- let go of once the hull is made
        for h = 1, hullCount do
            local flat = {};
            for i = 1, net.ReadUInt(9) * 3 do
                flat[i] = net.ReadFloat();
            end

            b.flats[h] = flat;
        end
    end

    if net.ReadBool() then b.current = {net.ReadFloat(), net.ReadFloat(), net.ReadFloat()}; end
    if net.ReadBool() then
        local look = {};
        for _, name in ipairs(WLWater.LookColors) do
            look[name] = Color(net.ReadUInt(8), net.ReadUInt(8), net.ReadUInt(8));
        end

        look.fogStart, look.fogEnd = net.ReadFloat(), net.ReadFloat();
        for _, name in ipairs(WLWater.LookNumbers) do
            if net.ReadBool() then look[name] = net.ReadFloat(); end
        end

        look.key = WLWater.LookKey(look);
        b.look = look;
    end
    return b;
end

-- A hull volume: the client module builds the hull (its own water queries then use it), and
-- gives back the faces that are drawn. Without the module a hull is not drawn at all.
local function makeHull(b)
    if not waterlevelercore then return; end
    local id, nx, ny, nz, d;
    if #b.flats == 1 then
        id, nx, ny, nz, d = waterlevelercore.AddHull(b.flats[1], b.liquid);
    else
        id, nx, ny, nz, d = waterlevelercore.AddHullGroup(b.flats, b.liquid);
    end

    if not id then return print("[waterleveler] hull volume refused: " .. tostring(nx)); end
    b.moduleId = id;
    b.grouped = #b.flats > 1;
    b.surface = {nx, ny, nz, d};
    -- The module cuts the hull where the drawn bottom is.
    b.faces = WLWater.ReadFaces(waterlevelercore.HullFaces(id, b.mins.z + WLWater.BottomGap(b.mins, b.maxs)));
end

--- Is there a volume whose box touches this one? What the tool's Reload asks, so that it only
--- responds (animation, sound) when it would remove something. The server does the removing.
---@param mins Vector
---@param maxs Vector
---@return boolean
function WLWater.AnyInBox(mins, maxs)
    local cv = GetConVar("waterleveler_debug_remove_any");
    local any = cv and cv:GetBool();
    for _, b in ipairs(boxes) do
        if b.tool or any then
            local lo, hi = WLWater.Bounds(b);
            if lo.x <= maxs.x and hi.x >= mins.x and lo.y <= maxs.y and hi.y >= mins.y and lo.z <= maxs.z and hi.z >= mins.z then return true; end
        end
    end
    return false;
end

-- A volume gone: its meshes, its volume in the client module and its entries here.
-- The last volume takes its place in `boxes`, which `slot` indexes.
local function removeBox(b)
    drawDirty = true;
    forget(b);
    if waterlevelercore and b.moduleId then waterlevelercore.RemoveVolume(b.moduleId); end
    byId[b.id], parented[b.id] = nil, nil;
    local last = boxes[#boxes];
    boxes[b.slot] = last;
    last.slot = b.slot;
    boxes[#boxes] = nil;
end

-- The client module (gmcl_waterlevelercore) makes the client's own water queries see the
-- volumes: ripples and splashes, the underwater sound filter, particles, prediction.
net.Receive("wl_volumes", function()
    local mode = net.ReadUInt(2);
    if mode == modeReset then
        for _, b in ipairs(boxes) do
            forget(b);
        end

        drawDirty = true;
        boxes, byId, parented = {}, {}, {};
        local ownBrushes = net.ReadBool();
        if waterlevelercore then
            waterlevelercore.ClearVolumes();
            waterlevelercore.SetBrushes(ownBrushes);
        end
    elseif mode == modeAdd then
        WLWater.Batch(waterlevelercore, function()
            repeat
                local b = readBox();
                if byId[b.id] then removeBox(byId[b.id]); end
                boxes[#boxes + 1] = b;
                b.slot = #boxes;
                drawDirty = true;
                byId[b.id] = b;
                if b.parent then parented[b.id] = b; end
                if b.hull then
                    makeHull(b);
                    b.flats = nil;
                elseif waterlevelercore then
                    b.moduleId = waterlevelercore.AddVolume(b.mins.x, b.mins.y, b.mins.z, b.maxs.x, b.maxs.y, b.maxs.z, b.liquid);
                end

                applyNative(b);
                if b.current and b.moduleId then waterlevelercore.SetVolumeCurrent(b.moduleId, b.current[1], b.current[2], b.current[3]); end
            until not net.ReadBool()
        end);
    elseif mode == modeRemove then
        WLWater.Batch(waterlevelercore, function()
            for _ = 1, net.ReadUInt(16) do
                local b = byId[net.ReadUInt(32)];
                if b then removeBox(b); end
            end
        end);
    end

    updateHooks();
end);

local function hullFaceNormal(corners)
    local first = corners[1];
    for i = 2, #corners - 1 do
        local normal = (corners[i] - first):Cross(corners[i + 1] - first);
        if normal:LengthSqr() > 0 then return normal:GetNormalized(); end
    end
    return vector_origin;
end

-- The surface is the face that points up the most. When that is another one, because the volume `b` was turned,
-- it gets the faces it has now: in its own space, with the new surface.
local function findTop(b)
    local back, rows = b.matrix:GetInverseTR(), b.rows;
    local up = Vector(rows[9], rows[10], rows[11]);
    local id, turn = b.moduleId, back:GetAngles();
    if not b.normals then
        b.normals, b.top = {}, b.surface and Vector(b.surface[1], b.surface[2], b.surface[3]) or Vector(0, 0, 1);
        for i, corners in ipairs(WLWater.ReadFaces(waterlevelercore.HullFaces(id))) do
            b.normals[i] = hullFaceNormal(corners);
            b.normals[i]:Rotate(turn);
        end
    end

    local top, most = nil, b.top:Dot(up) + 0.001;
    for _, normal in ipairs(b.normals) do
        local d = normal:Dot(up);
        if d > most then top, most = normal, d; end
    end

    if not top then return; end
    local lo, hi = WLWater.Bounds(b);
    b.faces = WLWater.ReadFaces(waterlevelercore.HullFaces(id, lo.z + WLWater.BottomGap(lo, hi)));
    for _, corners in ipairs(b.faces) do
        for i, corner in ipairs(corners) do
            corners[i] = back * corner;
        end
    end

    b.top, b.surface = top, {top:Unpack()};
end

-- Parented volumes follow their entity here too, so that the client's own prediction and
-- drawing are where the water is.
local function followAll()
    local last, here, pos, ang; -- volumes of one parent are often together
    for _, b in pairs(parented) do
        if b.parent ~= last then
            last = b.parent;
            local parent = Entity(last);
            here = IsValid(parent) and not parent:IsDormant();
            if here then pos, ang = WLWater.ParentPose(parent); end
        end

        if here and WLWater.Follow(b, pos, ang) then
            -- The draw order, and where it is culled from, follow.
            drawDirty, b.radius = true, nil;
            if waterlevelercore and b.moduleId then
                waterlevelercore.MoveVolume(b.moduleId, WLWater.Rows(b));
                findTop(b);
            end
        end
    end
end

local function follow()
    WLWater.Batch(waterlevelercore, followAll);
end

-- The Water Volume tool picks the material. Any material path works, for example
-- gm_construct/water_13 or nature/water_movingplane. A name that does
-- not resolve falls back to a translucent blue so the volume never disappears.
local fallback = Material("color"); -- plain white, tinted by the color below
local cache = {};
local unlitCount = 0;
-- World textures (LightmappedGeneric etc.) need lightmap data a dynamic
-- mesh does not have, which renders as black faces and blocky garbage.
-- Only shaders that work on plain meshes are used as they are (VertexLitGeneric
-- too, e.g. models/shadertest/*: its envmap, bump map and alpha masks are
-- authored for that shader, and re-wrapping it showed them as raw texture
-- alpha: pink with holes); anything
-- else is re-wrapped as UnlitGeneric using the same base texture.
local passthrough = {
    refract = true,
    unlitgeneric = true,
    spritecard = true,
    vertexlitgeneric = true
};

-- A re-wrapped material keeps every parameter the original sets ($basetexture,
-- $nocull, $refractamount, ...); the values written here are only the defaults for
-- what the original leaves out (and what the shader needs to work on a mesh).
local function inherit(m, params)
    for key in pairs(params) do
        if key ~= "Proxies" then
            local own = m:GetString(key);
            if own and own ~= "" then params[key] = own; end
        end
    end

    -- Backface culling is always on (the engine's own flag included); the inside of a volume
    -- gets backfaces of its own where it needs them (see emitBoxFace).
    if params["$nocull"] ~= nil then params["$nocull"] = 0; end
    return params;
end

-- World water drawn by the cheap path (nature/water_movingplane): a LightmappedGeneric with an
-- animated, translucent base texture and a bump map whose alpha masks an envmap. That is what a
-- map brush shows, so a VertexLitGeneric (lightmaps do not exist on a mesh) with the same
-- parameters is used, with the original's proxies.
local carried = {"$envmap", "$envmaptint", "$envmapcontrast", "$normalmapalphaenvmapmask", "$color", "$alpha"};
local function wrapLightmappedWater(m, base, bump)
    unlitCount = unlitCount + 1;
    local params = inherit(m, {
        ["$basetexture"] = base,
        ["$bumpmap"] = bump,
        ["$translucent"] = 1,
        ["$bumpframe"] = 0,
        ["$frame"] = 0
    });

    for _, key in ipairs(carried) do
        local own = m:GetString(key);
        if own and own ~= "" then params[key] = own; end
    end

    -- The loaded material reports no $envmap (GetString and GetTexture cannot see it), but its
    -- brush reflects the sky: the .vmt has env_cubemap, masked by the bump map's alpha. A mesh
    -- has no cubemap of its own to stand for that, so the engine's default one is used.
    local envmap = params["$envmap"];
    if not envmap or envmap:lower() == "env_cubemap" then params["$envmap"] = "engine/defaultcubemap"; end
    params["$normalmapalphaenvmapmask"] = params["$normalmapalphaenvmapmask"] or 1;
    -- Both frames are set from Lua, at 21 frames per second like the original's proxies, and by
    -- nothing else: a proxy writing $frame as well ran on its own clock, so the two fought and the
    -- water flashed between two frame sequences. (A LinearRamp proxy for the bump map counts past
    -- the last frame, which the engine clamps, so it stood still.)
    local baseTex, bumpTex = m:GetTexture("$basetexture"), m:GetTexture("$bumpmap");
    local baseFrames = baseTex and baseTex:GetNumAnimationFrames() or 1;
    local bumpFrames = bumpTex and bumpTex:GetNumAnimationFrames() or 1;
    local wrapped = CreateMaterial("wl_water_lit_" .. unlitCount, "VertexLitGeneric", params);
    local lastBase, lastBump;
    return {
        mat = wrapped,
        color = color_white,
        vcol = false,
        directional = true,
        animate = function(t)
            -- The frame index changes about 21 times a second; written only when it does.
            local step = math.floor(t * 21);
            local baseFrame, bumpFrame = step % baseFrames, step % bumpFrames;
            if baseFrame ~= lastBase and baseFrames > 1 then
                lastBase = baseFrame;
                wrapped:SetInt("$frame", baseFrame);
            end

            if bumpFrame ~= lastBump and bumpFrames > 1 then
                lastBump = bumpFrame;
                wrapped:SetInt("$bumpframe", bumpFrame);
            end
        end
    };
end

-- Any other shader (world textures etc.) is re-wrapped as UnlitGeneric with the same base texture,
-- and the animation its proxies would have given it is redone in Lua.
local function wrapGeneric(m)
    local tex = m:GetTexture("$basetexture");
    if tex and not tex:IsError() then
        unlitCount = unlitCount + 1;
        local animate;
        -- The animation does not come along with the texture: re-create the
        -- proxies water materials use. The frame advances like the original
        -- (about 20 per second); the DX7 water also scrolls and scales its
        -- texture ($texscale is how it is recognised) and has a $color.
        local params = {
            ["$basetexture"] = tex:GetName(),
            ["$frame"] = 0,
            ["$vertexcolor"] = 1,
            ["$vertexalpha"] = 1,
            ["$translucent"] = 1,
            ["$nocull"] = 0,
        };

        local scale = m:GetString("$texscale");
        local scaled = scale and scale ~= "";
        if scaled then params["$basetexturetransform"] = "center .5 .5 scale 1 1 rotate 0 translate 0 0"; end
        local um = CreateMaterial("wl_unlit_" .. unlitCount, "UnlitGeneric", inherit(m, params));
        local frames = tex:GetNumAnimationFrames();
        -- Each part of the animation is set up only when the material has it.
        local advance, scroll;
        if frames > 1 then
            local lastFrame;
            advance = function(t)
                local frame = math.floor(t * 20) % frames;
                if frame ~= lastFrame then
                    lastFrame = frame;
                    um:SetInt("$frame", frame);
                end
            end;
        end

        if scaled then
            local sv = m:GetVector("$texscale") or Vector(1, 1, 0);
            local scrollX, scrollY = math.cos(math.rad(45)) * 0.025, math.sin(math.rad(45)) * 0.025;
            local scrollMatrix, scrollMove = Matrix(), Vector();
            scrollMatrix:SetScale(Vector(sv.x, sv.y, 1));
            scroll = function(t)
                scrollMove.x, scrollMove.y = scrollX * t, scrollY * t;
                scrollMatrix:SetTranslation(scrollMove);
                um:SetMatrix("$basetexturetransform", scrollMatrix);
            end;
        end

        if advance and scroll then
            animate = function(t)
                advance(t);
                scroll(t);
            end;
        else
            animate = advance or scroll;
        end

        local color = Color(255, 255, 255, 200);
        local tintText = m:GetString("$color");
        if tintText and tintText ~= "" then
            local tint = m:GetVector("$color");
            if tint then color = Color(tint.x * 255, tint.y * 255, tint.z * 255, 200); end
        end
        return {
            mat = um,
            color = color,
            vcol = true,
            animate = animate
        };
    end
    return {
        mat = fallback,
        shared = true,
        color = Color(40, 120, 220, 90),
        vcol = false
    };
end

-- Steps a texture's frames: the material's own animation does not come along.
local function animated(var, rate)
    return {
        animatedtexturevar = var,
        animatedtextureframenumvar = "$bumpframe",
        animatedtextureframerate = rate
    };
end

-- `m` as a Refract material with `params`, unless it has its own.
local function wrapRefract(kind, m, params)
    unlitCount = unlitCount + 1;
    params["$bluramount"] = params["$bluramount"] or 0;
    params["$scale"] = "[1 1]";
    params["$nocull"] = 0;
    return {
        mat = CreateMaterial("wl_" .. kind .. "_" .. unlitCount, "Refract", inherit(m, params)),
        color = color_white,
        vcol = false,
        refract = true
    };
end

-- Volumes as the game's own water: with the client module the engine treats a volume with a level
-- surface as the water of the view, and draws reflections, refraction and fog for it. The surface
-- is then drawn with the real Water material, looked at from above or from below.
-- The parameters the material `m` was written with. A map's own copy of one only names what it changes.
local function readMaterial(name, m)
    local params = {};
    local function add(values, conditional)
        for key, value in pairs(values) do
            if key == "proxies" then
                params[key] = params[key] or value;
            elseif key:sub(1, 1) == "$" then
                -- What the game made of it: colors and numbers that depend on the system, map changes.
                local own = m:GetString(key);
                if own and own ~= "" then
                    params[key] = own;
                elseif not conditional and params[key] == nil then
                    params[key] = value;
                end
            elseif istable(value) then
                -- "insert" and "replace", or what is for some systems (">=dx90"): the material knows if for this one.
                add(value, conditional or key ~= "insert" and key ~= "replace");
            end
        end
    end

    local path = "materials/" .. name .. ".vmt";
    for _ = 1, 4 do
        local read = util.KeyValuesToTable(file.Read(path, "GAME") or "");
        add(read);
        if not read.include then break; end
        path = read.include;
    end
    return params;
end

-- A Water material as it is written, with what its ripples move by:
--   scroll  the TextureScroll proxy, if it moves (and then sets) the first layer's $bumptransform
--   rate, scale  that proxy's numbers
--   transform, pivot  $bumptransform when nothing sets it
--   layers  $scroll1 and $scroll2, by which the shader moves two more layers, unless the first is 0
-- A proxy can read its numbers from parameters, so those of the copies do, and are changed there.
local function readWater(name, m)
    local params = readMaterial(name, m);
    params["$fallbackmaterial"] = nil;
    local cheap = (m:GetInt("$forcecheap") or 0) ~= 0;
    local water = {
        params = params,
        refractAmount = m:GetFloat("$refractamount") or 0,
        reflectAmount = m:GetFloat("$reflectamount") or 0,
        ripples = (m:GetString("$normalmap") or "") ~= "",
        cheap = cheap,
        -- (As the shader decides it: without $forceexpensive it is on.)
        reflects = (m:GetString("$reflecttexture") or "") ~= "" and not cheap and m:GetInt("$forceexpensive") ~= 0
    };

    local owned = false;
    for proxy, values in pairs(istable(params.proxies) and params.proxies or {}) do
        for key, value in pairs(istable(values) and values or {}) do
            if tostring(value):lower() == "$bumptransform" then
                owned = true;
                local rate, scale = tonumber(values.texturescrollrate or 1), tonumber(values.texturescale or 1);
                if proxy == "texturescroll" and key == "texturescrollvar" and rate and scale then
                    water.scroll, water.rate, water.scale = true, rate, scale;
                    params["$wl_rate"], params["$wl_scale"] = rate, scale;
                    values.texturescrollrate, values.texturescale = "$wl_rate", "$wl_scale";
                end
            end
        end
    end

    if not owned then
        local written = params["$bumptransform"] or "center .5 .5 scale 1 1 rotate 0 translate 0 0";
        params["$bumptransform"] = written;
        local x, y = written:match("center%s+(%S+)%s+(%S+)");
        water.transform, water.pivot = m:GetMatrix("$bumptransform") or Matrix(), Vector(tonumber(x) or 0.5, tonumber(y) or 0.5);
    end

    local first, second = m:GetVector("$scroll1"), m:GetVector("$scroll2");
    if first and first.x ~= 0 then
        water.layers = {
            ["$scroll1"] = first,
            ["$scroll2"] = second
        };
    end
    return water;
end

-- Loads a material by the name a volume has.
local function load(name)
    -- "smooth mips noclamp" only applies to image files (png/jpg). VMT
    -- materials get their filtering and mipmaps from their VTF, so
    -- they are loaded as-is and the draw call forces filtering below.
    local lower = name:lower();
    local image = lower:match("%.png$") or lower:match("%.jpe?g$");
    -- There is nothing at all for a name that is too long.
    return Material(name, image and "smooth mips noclamp" or nil) or Material("___error");
end

-- The shader of a material, without the DX level ("Refract_DX90", "Water_DX9_HDR").
local function shaderOf(m)
    return m:GetShader():lower():gsub("_dx%d+.*$", "");
end

local function isWater(m)
    return not m:IsError() and shaderOf(m) == "water";
end

-- A Water material and the one it has from below, as they are written: read once.
local sources = {};
local function sourceOf(name)
    local source = sources[name];
    if source then return source; end
    local m = load(name);
    if not isWater(m) then return; end
    -- Some name it with the extension (water/water_well).
    local bottom = (m:GetString("$bottommaterial") or ""):lower():gsub("%.vmt$", "");
    local below = bottom ~= "" and Material(bottom);
    local above = readWater(name, m);
    source = {
        above = above,
        below = below and isWater(below) and readWater(bottom, below) or above,
        fogStart = m:GetFloat("$fogstart") or 0,
        fogEnd = m:GetFloat("$fogend") or 0
    };

    sources[name] = source;
    return source;
end

--- Which fields of a look (WLWater.CleanLook) change what a volume with this material looks like, each with
--- what the material itself has (true for a color or distance). Nil if none does.
---@param name string
---@return table?
function WLWater.LookSupport(name)
    local source = name ~= "" and sourceOf(name);
    if not source then return; end
    if source.support then return source.support; end
    local above, below = source.above, source.below;
    local function either(key)
        return above[key] or below[key];
    end

    -- Any water refracts: its sides are always drawn that way.
    local ripples, reflects = either("ripples"), either("reflects");
    local moves = either("layers") or above.rate and above.rate ~= 0 or below.rate and below.rate ~= 0;
    source.support = {
        fogColor = true,
        fogStart = true,
        fogEnd = true,
        reflectColor = reflects and true or nil,
        refractAmount = ripples and above.refractAmount or nil,
        reflectAmount = ripples and reflects and above.reflectAmount or nil,
        rippleSize = ripples and (either("scroll") or either("transform")) and 1 or nil,
        rippleSpeed = ripples and moves and 1 or nil
    };
    return source.support;
end

local nativeCount = 0;
-- A copy of a Water material, with `changes` (false takes a parameter away).
local function copyWater(source, changes)
    nativeCount = nativeCount + 1;
    -- The engine takes the fog underwater from the bottom material, which is the copy itself.
    local own = "wl_native_" .. nativeCount;
    local params = {};
    for key, value in pairs(source.params) do
        params[key] = value;
    end

    params["$bottommaterial"] = "!" .. own;
    for key, value in pairs(changes) do
        params[key] = value or nil;
    end
    return CreateMaterial(own, "Water", params);
end

-- What the screen shows so far, updated by render.UpdateRefractTexture.
local frameTexture = "_rt_PowerOfTwoFB";
-- The screen warp underwater. The game draws the one that the material from below names, if any.
local warpCvar = CreateClientConVar("waterleveler_underwater_warp", "1", true, false, "0 removes the underwater screen warp", 0, 1);
local warped = {}; -- the materials that name one, and its name
local function applyWarp(material)
    material:SetString("$underwateroverlay", warpCvar:GetBool() and warped[material] or "");
end

cvars.AddChangeCallback("waterleveler_underwater_warp", function()
    for material in pairs(warped) do
        applyWarp(material);
    end
end, "wl_volumes_warp");

-- Every material here has the same `strength` of fog at any distance.
local strengths = {};
local function setStrength(material, strength)
    if strengths[material] == strength then return; end
    strengths[material] = strength;
    material:SetFloat("$fogstart", strength * -1e6);
    material:SetFloat("$fogend", (1 - strength) * 1e6);
end

-- What is on the screen has its place already: much refraction only scatters what is far away.
local maxScreenRefract = 0.1;
-- The copies of a Water material that a volume is drawn with, each made when it is first needed. The
-- reflection and refraction the game draws for a view are for one level surface: whatever they are not for
-- refracts what is on the screen.
--   above     it is a copy of the material from above, else of the one from below
--   reflects, fogged  whether it does that
--   onScreen  it refracts the screen
local function kind(above, reflects, fogged, onScreen)
    return {
        above = above,
        reflects = reflects,
        fogged = fogged,
        onScreen = onScreen
    };
end

local kinds = {
    -- The surface of the view's water, and the same without fog.
    above = kind(true, true, true),
    below = kind(false, true, true),
    clear = kind(true, true, false),
    clearBelow = kind(false, true, false),
    -- Any other surface, as for a map's second pool: with the reflection of the view's water.
    other = kind(true, true, false, true),
    -- Any other face, from outside and from inside.
    side = kind(true, false, false, true),
    inner = kind(false, false, true, true),
    innerClear = kind(false, false, false, true),
    -- And from inside, with the picture of what is outside without fog.
    outside = kind(false, false, true, true)
};

-- Gives `copies` the fog, colors and ripples of `look` (WLWater.CleanLook), and their own of what it lacks.
local lookColors = {
    ["$fogcolor"] = "fogColor",
    ["$reflecttint"] = "reflectColor"
};

local function applyLook(copies, look)
    local size, speed = look.rippleSize or 1, look.rippleSpeed or 1;
    local colors = {};
    for key, name in pairs(lookColors) do
        local c = look[name];
        colors[key] = Vector(c.r / 255, c.g / 255, c.b / 255);
    end

    for _, copy in ipairs(copies) do
        local material, side = copy.material, copy.side;
        for key, color in pairs(colors) do
            material:SetVector(key, color);
        end

        if not strengths[material] then
            material:SetInt("$fogenable", 1);
            material:SetFloat("$fogstart", look.fogStart);
            material:SetFloat("$fogend", look.fogEnd);
        end

        local amount = look.refractAmount or side.refractAmount;
        material:SetFloat("$refractamount", copy.onScreen and math.min(amount, maxScreenRefract) or amount);
        material:SetFloat("$reflectamount", look.reflectAmount or side.reflectAmount);
        -- Larger ripples repeat less often.
        if side.scroll then
            material:SetFloat("$wl_rate", side.rate * speed);
            material:SetFloat("$wl_scale", side.scale / size);
        elseif side.transform then
            local scaled = Matrix();
            scaled:SetScale(Vector(1 / size, 1 / size, 1));
            scaled:SetTranslation(side.pivot * (1 - 1 / size));
            material:SetMatrix("$bumptransform", side.transform * scaled);
        end

        -- Never quite 0: the shader has another pattern for that.
        for key, scroll in pairs(side.layers or {}) do
            local by = math.max(speed, 1e-6);
            material:SetVector(key, Vector(scroll.x * by, scroll.y * by, scroll.z));
        end
    end
end

local waterCopies = {};
waterCopies.__index = function(water, name)
    local made = kinds[name];
    if not made then return; end
    local side = made.above and water.source.above or water.source.below;
    local changes = {
        ["$abovewater"] = made.above and made.fogged and 1 or 0
    };

    if made.onScreen then changes["$refracttexture"], changes["$refractamount"] = frameTexture, math.min(side.refractAmount, maxScreenRefract); end
    -- Without the reflection texture the shader takes the cheap look of water far away for the whole
    -- face, if there is a cubemap for it: black on a mesh, which has none.
    if not made.reflects or not (side.reflects or side.cheap) then changes["$reflecttexture"], changes["$envmap"], changes["$forcecheap"], changes["$forceexpensive"] = false, false, false, 1; end
    local material = copyWater(side, changes);
    water[name] = material;
    -- Only a surface seen from above over fog can tell from it how deep the water is. Any other is
    -- fogged by how far away it is, but what it refracts has the fog it needs.
    if not made.fogged then setStrength(material, 0); end
    local copy = {
        material = material,
        side = side,
        onScreen = made.onScreen
    };

    table.insert(water.copies, copy);
    if water.look then applyLook({copy}, water.look); end
    local overlay = name == "below" and material:GetString("$underwateroverlay") or "";
    if overlay ~= "" then
        warped[material] = overlay;
        applyWarp(material);
    end
    return material;
end;

-- The entry of a material, with the fog and colors of `look` if there is one and it is water.
-- No material is ever freed: the copies for a look that no volume has any more go to the next look.
local spare = {}; -- by the material's name
local function mat(name, look)
    if look and not sourceOf(name) then look = nil; end
    -- The preview has one of its own, which changes with its look.
    local id = look and name .. "|" .. (look.preview and "preview" or look.key) or name;
    local entry = cache[id];
    if not entry and look and not look.preview then
        entry = table.remove(spare[name] or {});
        cache[id] = entry;
    end

    if not entry then
        local source, m = sourceOf(name), load(name);
        if source then
            local water = setmetatable({
                source = source,
                copies = {},
                fogStart = source.fogStart,
                fogEnd = source.fogEnd
            }, waterCopies);

            entry = {
                mat = water.above,
                color = color_white,
                vcol = false,
                water = water
            };
        elseif m:IsError() then
            entry = {
                mat = fallback,
                color = Color(40, 120, 220, 90),
                vcol = false
            };
        else
            local shader = shaderOf(m);
            -- Texture parameters are read as strings: GetTexture() warns
            -- ("not a texture value") for vars a shader does not declare.
            local nm, dudv = m:GetString("$normalmap"), m:GetString("$dudvmap");
            local bump = m:GetString("$bumpmap");
            if shader == "refract" and m:GetInt("$model") == 1 and nm and nm ~= "" then
                -- Refract materials flagged "$model 1"
                -- are built for model vertex data and an env_cubemap; on a plain
                -- mesh they come out pink with holes. Same refraction, minus those.
                local params = {
                    ["$normalmap"] = nm,
                    ["$refractamount"] = m:GetFloat("$refractamount"),
                    ["$bluramount"] = m:GetInt("$bluramount"),
                    Proxies = {
                        TextureScroll = {
                            texturescrollvar = "$bumptransform",
                            texturescrollrate = 0.3,
                            texturescrollangle = -90
                        }
                    },
                };

                if dudv and dudv ~= "" then params["$dudvmap"] = dudv; end
                local tint = m:GetVector("$refracttint");
                if tint then params["$refracttint"] = ("{%d %d %d}"):format(tint.x * 255, tint.y * 255, tint.z * 255); end
                entry = wrapRefract("refract", m, params);
            elseif shader == "lightmappedgeneric" and bump and bump ~= "" and (m:GetString("$basetexture") or "") ~= "" then
                entry = wrapLightmappedWater(m, m:GetString("$basetexture"), bump);
            elseif not passthrough[shader] and bump and bump ~= "" then
                -- World water such as nature/water_movingplane: its look is the animated
                -- bump map (dev/water_normal), which only a refracting shader can show.
                entry = wrapRefract("bump", m, {
                    ["$normalmap"] = bump,
                    ["$bumpframe"] = 0,
                    ["$refractamount"] = 0.1,
                    ["$refracttint"] = "{190 215 255}",
                    Proxies = {
                        AnimatedTexture = animated("$normalmap", 21)
                    },
                });
            elseif passthrough[shader] then
                -- UnlitGeneric (png/jpg) takes its alpha from the vertex colour.
                entry = {
                    mat = m,
                    shared = true,
                    color = color_white,
                    vcol = shader == "unlitgeneric",
                    refract = shader == "refract"
                };
            else
                entry = wrapGeneric(m);
            end
        end

        cache[id] = entry;
    end

    if look and entry.look ~= look.key then
        entry.look, entry.id = look.key, id;
        local water = entry.water;
        water.look, water.fogStart, water.fogEnd = look, look.fogStart, look.fogEnd;
        applyLook(water.copies, look);
    end
    return entry;
end

-- Gives the module the materials the surface of the volume `id` has, if it is water. Returns whether there is one.
local function setWater(id, water)
    if not water then return waterlevelercore.SetVolumeWater(id); end
    return waterlevelercore.SetVolumeWater(id, water.above, water.below);
end

local canBeWater = waterlevelercore ~= nil and waterlevelercore.SetMainView ~= nil;
applyNative = function(b)
    if b.material == "" then return; end
    b.entry = mat(b.material, b.look);
    b.entry.users = (b.entry.users or 0) + 1;
    if canBeWater and b.moduleId then setWater(b.moduleId, b.entry.water); end
end;

-- Frees the meshes of a volume.
local function destroyBuilt(bx)
    if bx.lines then
        for _, lines in pairs(bx.lines) do
            lines:Destroy();
        end

        bx.lines = nil;
    end

    if bx.built then
        for _, m in pairs(bx.built.meshes) do
            if m then m:Destroy(); end
        end

        bx.built = nil;
    end
end

-- Lets go of what a volume that is gone was drawn with.
forget = function(b)
    destroyBuilt(b);
    local entry = b.entry;
    if not entry then return; end
    entry.users = entry.users - 1;
    if entry.users > 0 or not entry.look then return; end
    cache[entry.id] = nil;
    spare[b.material] = spare[b.material] or {};
    table.insert(spare[b.material], entry);
end;

local waterFog = CreateClientConVar("waterleveler_water_fog", "2", true, false, "Fog in volumes that are drawn as the game's own water: 0 none, 1 the game's own, 2 only in water (underwater, draws the scene once more)", 0, 2);
local function applyWaterFog()
    if waterlevelercore and waterlevelercore.SetWaterFog then waterlevelercore.SetWaterFog(waterFog:GetBool()); end
end

cvars.AddChangeCallback("waterleveler_water_fog", applyWaterFog, "wl_volumes_fog");
applyWaterFog();
-- The map's own water is the water of every view that can see some. What the game draws for a view's
-- water is then drawn for the closest volume before the view, and copied: the scene once more, at the
-- size of a dot, with the volume as its water. The same goes for a surface that is not level, which the
-- game's water cannot be: it has the reflection of a level one through its middle.
local apart, apartSeen, apartX, apartY, apartZ = nil, 0, 0, 0, 0; -- the volume's id, when it was last drawn, and the view's origin
local hasApart, drawingApart = false, false; -- whether the copies are there, and whether they are being made
local apartLevel = true;
-- The textures the game draws a view's water to: each with its copy, which is made when it is first needed.
local textures = {};
---@type any
local clamped = bit.bor(4, 8); -- TEXTUREFLAGS_CLAMPS and _CLAMPT
for key, name in pairs({
    ["$reflecttexture"] = "_rt_WaterReflection",
    ["$refracttexture"] = "_rt_WaterRefraction"
}) do
    local from = CreateMaterial("wl" .. name, "UnlitGeneric", {
        ["$basetexture"] = name
    }):GetTexture("$basetexture");

    textures[key] = {
        from = from,
        name = "wl_copy" .. name
    };
end

local apartView = {
    x = 0,
    y = 0,
    w = 1,
    h = 1,
    drawhud = false,
    drawmonitors = false,
    drawviewmodel = false,
    dopostprocess = false,
    bloomtone = false
};

-- The fog of the view's water goes by distance only, also outside the water. So from inside, the scene is
-- first drawn without that water, and the sides are drawn with this: they add the fog up to them.
local insideId, insideWater, insideSeen = nil, nil, 0; -- the volume the last view with fog was inside of
local outsideId, outside, outsideX, outsideY, outsideZ; -- while it is left out, and the picture with the view's origin
local outsideView = {
    drawhud = false,
    drawmonitors = false,
    drawviewmodel = false,
    dopostprocess = false,
    bloomtone = false
};

local function prepareOutside(origin, angles, fov)
    outside = nil;
    if waterFog:GetInt() < 2 or FrameNumber() - insideSeen > 2 then return; end
    local w, h = ScrW(), ScrH();
    outsideView.x, outsideView.y, outsideView.w, outsideView.h = 0, 0, w, h;
    outsideView.origin, outsideView.angles, outsideView.fov = origin, angles, fov;
    outsideId = insideId;
    setWater(insideId);
    render.RenderView(outsideView);
    setWater(insideId, insideWater);
    outsideId = nil;
    outside = GetRenderTargetEx(("wl_outside_%dx%d"):format(w, h), w, h, RT_SIZE_LITERAL, MATERIAL_RT_DEPTH_NONE, clamped, 0, render.GetHDREnabled() and IMAGE_FORMAT_RGBA16161616F or IMAGE_FORMAT_RGBA8888);
    render.CopyRenderTargetToTexture(outside);
    outsideX, outsideY, outsideZ = origin:Unpack();
end

-- Underwater the player's water level decides whether there is fog, not where the camera is. It says
-- nothing about other cameras, and is not kept up in a vehicle.
local function prepareScene(origin, angles, fov)
    local ply = LocalPlayer();
    local x, y, z = origin:Unpack();
    local id, level = waterlevelercore.SetMainView(x, y, z, ply:WaterLevel() < 3 and ply:Alive() and not ply:InVehicle() and ply:GetViewEntity() == ply and ply:GetObserverMode() == OBS_MODE_NONE);
    if id ~= apart then drawDirty = true; end
    local known = id ~= nil and id == apart and FrameNumber() - apartSeen < 3;
    apartLevel = level ~= false;
    hasApart, apart, apartX, apartY, apartZ = false, id, x, y, z;
    prepareOutside(origin, angles, fov);
    if not known then return; end
    apartView.origin, apartView.angles, apartView.fov, apartView.aspect = origin, angles, fov, ScrW() / ScrH();
    drawingApart = true;
    waterlevelercore.SetApart(true);
    render.RenderView(apartView);
    waterlevelercore.SetApart(false);
    drawingApart = false;
    hasApart = true;
    for _, texture in pairs(textures) do
        local from = texture.from;
        texture.to = texture.to or GetRenderTargetEx(texture.name, from:Width(), from:Height(), RT_SIZE_LITERAL, MATERIAL_RT_DEPTH_NONE, clamped, 0, render.GetHDREnabled() and IMAGE_FORMAT_RGBA16161616F or IMAGE_FORMAT_RGBA8888);
        render.CopyTexture(from, texture.to);
    end
end

-- The volume that is the water of this view, whether the view is from inside it, and whether it has
-- fog. In the reflection and refraction views it is not drawn: its surface is where they end up.
local viewWater, viewInside, viewHidden, viewFog, viewLevel;
local viewApart; -- or the one that was drawn apart for it
local function findViewWater()
    viewWater, viewInside, viewHidden = nil, nil, false;
    if waterlevelercore and waterlevelercore.ViewWater then viewWater, viewInside, viewHidden, viewFog, viewLevel = waterlevelercore.ViewWater(); end
    if not viewWater or viewHidden then return; end
    if drawingApart then
        viewHidden = true;
        return;
    end

    local target = render.GetRenderTarget();
    viewHidden = target ~= nil and target:GetName():lower():find("^_rt_water") ~= nil;
end

local tile = 128; -- world units per texture repeat
-- A map's water is never turned, so the Water shader takes these directions for the world's: the turn of the
-- volume whose meshes are made, if they are for that shader.
local meshTurn;
local function emitCorner(p, u, v, s, t, n, cr, cg, cb, ca)
    if meshTurn then
        s, t, n = Vector(s), Vector(t), Vector(n);
        s:Rotate(meshTurn);
        t:Rotate(meshTurn);
        n:Rotate(meshTurn);
    end

    mesh.Position(p);
    mesh.Color(cr, cg, cb, ca);
    mesh.Normal(n);
    mesh.TangentS(s);
    mesh.TangentT(t);
    -- Bump-mapped VertexLitGeneric reads its tangent from the user data (S, then the
    -- sign of the binormal); without it the bump map has no effect on a mesh.
    mesh.UserData(s.x, s.y, s.z, 1);
    mesh.TexCoord(0, u, v);
    mesh.AdvanceVertex();
end

-- One tiled quad, a -> b -> c -> d, with texture axes `s` and `t`. Every vertex carries a colour, a normal
-- and tangents: leaving them unset makes lit or shader-driven materials
-- (including water) flicker or render black.
---@param a Vector
---@param b Vector
---@param c Vector
---@param d Vector
---@param u number
---@param v number
---@param s Vector
---@param t Vector
---@param cr number
---@param cg number
---@param cb number
---@param ca number
---@param outward Vector
local function emitQuad(a, b, c, d, u, v, s, t, cr, cg, cb, ca, outward)
    -- The engine's front face is the clockwise one, so the quad is wound clockwise as seen from
    -- outside the box; the lighting normal points out of it.
    if s:Cross(t):Dot(outward) > 0 then
        emitCorner(d, 0, v, s, t, outward, cr, cg, cb, ca);
        emitCorner(c, u, v, s, t, outward, cr, cg, cb, ca);
        emitCorner(b, u, 0, s, t, outward, cr, cg, cb, ca);
        emitCorner(a, 0, 0, s, t, outward, cr, cg, cb, ca);
    else
        emitCorner(a, 0, 0, s, t, outward, cr, cg, cb, ca);
        emitCorner(b, u, 0, s, t, outward, cr, cg, cb, ca);
        emitCorner(c, u, v, s, t, outward, cr, cg, cb, ca);
        emitCorner(d, 0, v, s, t, outward, cr, cg, cb, ca);
    end
end

-- A box face is a quad that faces out (`front`), one that faces in (`back`), or both.
local function emitBoxFace(f, r, g, b, a, front, back)
    local s, t = f.b - f.a, f.d - f.a;
    local u, v = s:Length() / tile, t:Length() / tile;
    s:Normalize();
    t:Normalize();
    if front then emitQuad(f.a, f.b, f.c, f.d, u, v, s, t, r, g, b, a, f.outward); end
    if back then emitQuad(f.a, f.b, f.c, f.d, u, v, s, t, r, g, b, a, f.outward * -1); end
end

-- One triangle fan for a convex polygon (corners counter-clockwise seen from outside), with the
-- texture laid out in world units along the face. `reverse` winds it clockwise from outside.
local function emitVertex(p, s, t, n, cr, cg, cb, ca)
    -- Measured from the world origin, so faces on the same plane share one texture layout.
    emitCorner(p, p:Dot(s) / tile, p:Dot(t) / tile, s, t, n, cr, cg, cb, ca);
end

local function emitFan(corners, s, t, n, cr, cg, cb, ca, reverse, back)
    local count = #corners;
    -- `back` walks the corners from the last to the first, as a copy in reverse order would.
    local origin = back and corners[count] or corners[1];
    for i = 2, count - 1 do
        local second, third;
        if back then
            second, third = corners[count + 1 - i], corners[count - i];
        else
            second, third = corners[i], corners[i + 1];
        end

        if reverse then second, third = third, second; end
        emitVertex(origin, s, t, n, cr, cg, cb, ca);
        emitVertex(second, s, t, n, cr, cg, cb, ca);
        emitVertex(third, s, t, n, cr, cg, cb, ca);
    end
end

-- A face of a hull, the polygon version of emitBoxFace.
local function emitHullFace(f, r, g, b, a, front, back)
    local corners, outward = f.corners, f.outward;
    -- The texture axes depend only on the plane's normal: the world axis the plane is most
    -- parallel to, projected onto it. Adjacent faces of a group on one plane then line up.
    local ax = Vector(1, 0, 0);
    if math.abs(outward.x) >= math.abs(outward.y) and math.abs(outward.x) >= math.abs(outward.z) then ax = Vector(0, 1, 0); end
    local s = (ax - outward * ax:Dot(outward)):GetNormalized();
    local t = outward:Cross(s);
    if front then emitFan(corners, s, t, outward, r, g, b, a, true, f.back); end
    if back then emitFan(corners, s, t, outward * -1, r, g, b, a, false, f.back); end
end

-- The entry whose render state is set now; nil when it is not known (after a reset, a model
-- drawn, ...), so a volume drawn right after one with the same entry skips setting it again.
local lastFaceEntry;
---@param entry table
local function setFaceState(entry)
    if entry == lastFaceEntry then return; end
    lastFaceEntry = entry;
    render.SetMaterial(entry.mat);
    render.CullMode(MATERIAL_CULLMODE_CCW);
    local col = entry.color;
    if entry.vcol then
        -- Colour and alpha travel in the vertices.
        render.SetColorModulation(1, 1, 1);
        render.SetBlend(1);
    else
        render.SetColorModulation(col.r / 255, col.g / 255, col.b / 255);
        render.SetBlend(col.a / 255);
    end
end

local function resetFaceState()
    lastFaceEntry = nil;
    render.CullMode(MATERIAL_CULLMODE_CCW);
    render.SetColorModulation(1, 1, 1);
    render.SetBlend(1);
end

-- The faces of a box: which of its corners (WLWater.Corners) they have, and where they face. Sides and
-- bottom first, the surface last, so the surface blends over them.
local boxSides = {{1, 2, 4, 3, Vector(0, 0, -1)}, {1, 2, 6, 5, Vector(0, -1, 0)}, {3, 4, 8, 7, Vector(0, 1, 0)}, {1, 3, 7, 5, Vector(-1, 0, 0)}, {2, 4, 8, 6, Vector(1, 0, 0)}, {5, 6, 8, 7, Vector(0, 0, 1)}};
local function boxFaces(bx)
    local p = WLWater.Corners(bx.mins + Vector(0, 0, WLWater.BottomGap(bx.mins, bx.maxs)), bx.maxs);
    local faces = {};
    for i, side in ipairs(boxSides) do
        faces[i] = {
            a = p[side[1]],
            b = p[side[2]],
            c = p[side[3]],
            d = p[side[4]],
            outward = side[5],
            surface = i == #boxSides
        };
    end
    return faces;
end

-- The faces of a hull volume like boxFaces: sides first, the surface (the face the engine treats
-- as the water's surface) last so it blends over them.
local function hullFaces(bx)
    local sn = Vector(bx.surface[1], bx.surface[2], bx.surface[3]);
    local sides, surface = {}, {};
    for _, corners in ipairs(bx.faces) do
        local n = hullFaceNormal(corners);
        -- Any face that faces the way the surface does: a group's faces are at several heights.
        local isSurface = n:Dot(sn) > 0.99999;
        local list = isSurface and surface or sides;
        local top = -math.huge;
        for _, corner in ipairs(corners) do
            top = math.max(top, math.Round(corner:Dot(sn), 1));
        end

        list[#list + 1] = {
            corners = corners,
            top = top,
            outward = n,
            surface = isSurface
        };
    end

    local faces = table.Add(sides, surface);
    if bx.grouped then
        -- Both sides of the group's outer boundary, with opposite winding: the inside first.
        local both = {};
        for _, f in ipairs(faces) do
            both[#both + 1] = {
                corners = f.corners,
                top = f.top,
                outward = -f.outward,
                surface = f.surface,
                back = true
            };
        end

        for _, f in ipairs(faces) do
            both[#both + 1] = f;
        end
        return both;
    end
    return faces;
end

local preview = {}; -- the tool's preview volume: the mesh of its current size, around the origin
local previewMatrix = Matrix(); -- reused: only its translation changes
local previewCentre, previewMins, previewMaxs = Vector(), Vector(), Vector(); -- reused each frame
preview.mins, preview.maxs = previewMins, previewMaxs;
local noLights = {}; -- reused: SetLocalModelLights only reads it
-- The Debug section of the tool menu (client-only settings).
local debugFill = CreateClientConVar("waterleveler_debug_fill", "0", true, false, "Draw every water volume as a solid colour (blue water, green slime)", 0, 1);
-- 0 off, 1 always visible, 2 fades behind geometry, 3 hidden when blocked.
local debugOutline = CreateClientConVar("waterleveler_debug_outline", "0", true, false, "Outline every water volume: 0 off, 1 always visible, 2 fade behind geometry, 3 hide when blocked", 0, 3);
-- The debug settings are read for every volume of every frame: kept here, updated when they change.
local debugOn = {
    fill = debugFill:GetBool(),
    outline = debugOutline:GetInt()
};

cvars.AddChangeCallback("waterleveler_debug_fill", function(_, _, value) debugOn.fill = tobool(value); end, "waterleveler_debug_cache");
cvars.AddChangeCallback("waterleveler_debug_outline", function(_, _, value) debugOn.outline = math.floor(tonumber(value) or 0); end, "waterleveler_debug_cache");
local debugColors = {
    water = {},
    slime = {}
};

local function debugColor(liquid, alpha)
    local byAlpha = debugColors[liquid];
    local c = byAlpha[alpha];
    if not c then
        local r, g, b = WLWater.DebugColor(liquid, alpha == 255);
        c = Color(r, g, b, alpha);
        byAlpha[alpha] = c;
    end
    return c;
end

-- The debug view's fill, one entry per liquid. The colour and alpha travel in the vertices (the plain
-- "color" material ignores colour modulation and blend, which drew these as opaque white).
local solidMaterial = CreateMaterial("wl_solid_color", "UnlitGeneric", {
    ["$basetexture"] = "color/white",
    ["$vertexcolor"] = 1,
    ["$vertexalpha"] = 1,
    ["$translucent"] = 1,
    ["$nocull"] = 0,
});

local fillEntries = {};
for liquid in pairs(debugColors) do
    fillEntries[liquid] = {
        mat = solidMaterial,
        color = debugColor(liquid, 110),
        vcol = true
    };
end

-- The edges of a volume, as a static line mesh from the box's low corner (made once: a volume's
-- size never changes). render.DrawWireframeBox cannot be used: with its writeZ argument true it tests depth
-- but draws opaque (alpha ignored), with false it ignores depth.
local outlineMatrix = Matrix();
-- The color and alpha travel in the vertices (the plain material ignores modulation and blend).
local function buildOutlineMesh(dx, dy, dz, r, g, b, a)
    local m = Mesh(solidMaterial);
    mesh.Begin(m, MATERIAL_LINES, 12);
    local corners = WLWater.Corners(vector_origin, Vector(dx, dy, dz));
    -- Four edges along each axis, from the corners that are at its minimum.
    for _, axis in ipairs({1, 2, 4}) do
        for i = 0, 7 do
            if bit.band(i, axis) == 0 then
                for _, corner in ipairs({i + 1, i + axis + 1}) do
                    mesh.Position(corners[corner]);
                    mesh.Color(r, g, b, a);
                    mesh.AdvanceVertex();
                end
            end
        end
    end

    mesh.End();
    return m;
end

local function byT(l, m)
    return l[1] < m[1];
end

-- The edges of a hull, from the box's low corner. A group's faces are cut into pieces and
-- meet along joints, so the outline is the boundary of what lies in each plane (edges that two
-- coplanar pieces share cancel out, whether or not the pieces' corners line up), and an edge
-- two planes share is drawn once (a translucent line drawn twice would be twice as opaque).
local function buildHullOutlineMesh(bx, r, g, b, a)
    local function round(v, scale)
        return math.floor(v * scale + 0.5) / scale + 0.0;
    end

    local function key(p)
        return ("%.2f,%.2f,%.2f"):format(round(p.x, 100), round(p.y, 100), round(p.z, 100));
    end

    local planes, order = {}, {};
    for _, corners in ipairs(bx.faces) do
        local n = hullFaceNormal(corners);
        local pk = ("%.3f,%.3f,%.3f,%.2f"):format(round(n.x, 1000), round(n.y, 1000), round(n.z, 1000), round(n:Dot(corners[1]), 100));
        local plane = planes[pk];
        if not plane then
            plane = {};
            planes[pk] = plane;
            order[#order + 1] = plane;
        end

        plane[#plane + 1] = corners;
    end

    local drawn, edges = {}, {};
    for _, plane in ipairs(order) do
        -- Every directed edge, split at the other corners that lie on it.
        local corners = {};
        for _, poly in ipairs(plane) do
            for _, p in ipairs(poly) do
                corners[#corners + 1] = p;
            end
        end

        local forward = {};
        local function add(p, q)
            local k1, k2 = key(p), key(q);
            if k1 == k2 then return; end
            local back = forward[k2 .. "|" .. k1];
            if back and back.count > 0 then
                back.count = back.count - 1; -- shared with a piece on the other side: a seam
            else
                local entry = forward[k1 .. "|" .. k2];
                if entry then
                    entry.count = entry.count + 1;
                else
                    forward[k1 .. "|" .. k2] = {
                        p = p,
                        q = q,
                        count = 1
                    };
                end
            end
        end

        for _, poly in ipairs(plane) do
            for i, p in ipairs(poly) do
                local q = poly[i % #poly + 1];
                local along = q - p;
                local lengthSqr = along:LengthSqr();
                local cuts = {};
                for _, c in ipairs(corners) do
                    local t = (c - p):Dot(along) / lengthSqr;
                    if t > 0.001 and t < 0.999 and (p + along * t):DistToSqr(c) < 0.0004 then cuts[#cuts + 1] = {t, c}; end
                end

                if #cuts > 1 then table.sort(cuts, byT); end
                local from = p;
                for _, cut in ipairs(cuts) do
                    add(from, cut[2]);
                    from = cut[2];
                end

                add(from, q);
            end
        end

        for k, entry in pairs(forward) do
            local k1, k2 = k:match("^(.-)|(.*)$");
            local both = k1 < k2 and k or k2 .. "|" .. k1;
            if entry.count > 0 and not drawn[both] then
                drawn[both] = true;
                edges[#edges + 1] = {entry.p, entry.q};
            end
        end
    end

    local m = Mesh(solidMaterial);
    mesh.Begin(m, MATERIAL_LINES, #edges);
    for _, e in ipairs(edges) do
        for _, p in ipairs(e) do
            mesh.Position(p - bx.mins);
            mesh.Color(r, g, b, a);
            mesh.AdvanceVertex();
        end
    end

    mesh.End();
    return m;
end

local function drawLines(bx, c, ignoreZ, slot)
    local sets = bx.lines or {};
    bx.lines = sets;
    local lines = sets[slot];
    if not lines then
        local size = bx.maxs - bx.mins;
        lines = bx.faces and buildHullOutlineMesh(bx, c.r, c.g, c.b, c.a) or buildOutlineMesh(size.x, size.y, size.z, c.r, c.g, c.b, c.a);
        sets[slot] = lines;
    end

    outlineMatrix:SetTranslation(bx.mins);
    cam.PushModelMatrix(bx.matrix and bx.matrix * outlineMatrix or outlineMatrix);
    render.SetMaterial(solidMaterial);
    render.SetColorModulation(1, 1, 1);
    render.SetBlend(1);
    cam.IgnoreZ(ignoreZ);
    lines:Draw();
    cam.IgnoreZ(false);
    cam.PopModelMatrix();
end

-- `over`: drawn over everything else, otherwise it is hidden by whatever
-- is in front of it. `ghost`: also a copy at a quarter of the opacity that shows through whatever
-- hides the outline.
local ghostColor = Color(0, 0, 0);
local function drawOutline(bx, c, over, ghost)
    if over then
        drawLines(bx, c, true, "main");
    elseif ghost then
        -- The outline marks the stencil where it is drawn; the faint copy is drawn (ignoring
        -- depth) only where it is not, so visible edges keep the exact color.
        render.ClearStencil();
        render.SetStencilEnable(true);
        render.SetStencilWriteMask(255);
        render.SetStencilTestMask(255);
        render.SetStencilReferenceValue(1);
        render.SetStencilFailOperation(STENCIL_KEEP);
        render.SetStencilZFailOperation(STENCIL_KEEP);
        render.SetStencilCompareFunction(STENCIL_ALWAYS);
        render.SetStencilPassOperation(STENCIL_REPLACE);
        drawLines(bx, c, false, "main");
        render.SetStencilCompareFunction(STENCIL_NOTEQUAL);
        render.SetStencilPassOperation(STENCIL_KEEP);
        ghostColor.r, ghostColor.g, ghostColor.b, ghostColor.a = c.r, c.g, c.b, c.a * 0.25;
        drawLines(bx, ghostColor, true, "ghost");
        render.SetStencilEnable(false);
    else
        drawLines(bx, c, false, "main");
    end
end

-- All the faces of a volume share one material entry, so they go into one mesh (one draw call),
-- in order: the surface still blends over the sides. Each faces out (`front`), in (`back`) or both
-- ways. Returns the mesh, or false without faces.
local function buildMesh(entry, faces, primitive, emit, size, front, back)
    if #faces == 0 then return false; end
    local r, g, b, a = 255, 255, 255, 255;
    if entry.vcol then r, g, b, a = entry.color.r, entry.color.g, entry.color.b, entry.color.a; end
    local total = 0;
    for _, f in ipairs(faces) do
        total = total + size(f) * (front and back and 2 or 1);
    end

    local m = Mesh(entry.mat);
    mesh.Begin(m, primitive, total);
    for _, f in ipairs(faces) do
        emit(f, r, g, b, a, front, back);
    end

    mesh.End();
    return m;
end

local function oneQuad()
    return 1;
end

local function fanTriangles(f)
    return #f.corners - 2;
end

-- A Water material is opaque, and which copy of it a face has depends on the view: those faces are in
-- meshes of their own.
local outSides, outSurface, inSides, inSurface = 1, 2, 3, 4;
local waterEntry = {
    mat = fallback,
    color = color_white,
    vcol = false
};

local function drawPart(built, part, material, level)
    -- All of a part, or what of it belongs to one of the surface's heights.
    local key = part + (#built.levels > 1 and level or 0) * 4;
    local m = built.meshes[key];
    if m == nil then
        m = built.build(part, key > 4 and level);
        built.meshes[key] = m;
    end

    if not m then return; end
    waterEntry.mat = material;
    lastFaceEntry = nil;
    setFaceState(waterEntry);
    m:Draw();
end

-- The surface of the view's water, or of the volume drawn apart for it. What the game refracts for it has
-- everything below it, so it is drawn before what is translucent, like a map's.
local copied = {}; -- the materials that have the textures of the latter
local function useTextures(material, isLive)
    if (copied[material] or false) ~= isLive then return; end
    copied[material] = not isLive;
    for key, texture in pairs(textures) do
        -- What refracts the screen keeps doing that.
        if key == "$reflecttexture" or not material:GetString("$refracttexture"):lower():find(frameTexture:lower(), 1, true) then material:SetTexture(key, isLive and texture.from or texture.to); end
    end
end

local function drawSurface(built, water, isView)
    if isView and viewInside then
        -- One that is not level refracts the screen, like the sides.
        if viewLevel ~= false then drawPart(built, inSurface, viewFog and water.below or water.clearBelow); end
        return;
    end

    local surface = waterFog:GetBool() and water.above or water.clear;
    useTextures(surface, isView);
    drawPart(built, outSurface, surface);
end

-- With the eye close to a side, a part of the view starts beyond it: the side is before what the view can
-- show, so nothing would take the fog away there. Along a pixel that starts inside there is one more face to
-- leave by than to enter by, so where there are as many of both goes the picture of what is outside.
local counter = CreateMaterial("wl_counter", "UnlitGeneric", {
    ["$basetexture"] = "color/white"
});

local beyond = CreateMaterial("wl_beyond", "UnlitGeneric", {
    ["$basetexture"] = "color/white",
    ["$ignorez"] = 1,
    ["$nofog"] = 1
});

local function drawBeyondSides(built)
    -- The game clips at the height of the surface, screen quads too.
    local clipping = render.EnableClipping(false);
    render.SetStencilWriteMask(255);
    render.SetStencilTestMask(255);
    render.SetStencilReferenceValue(0);
    render.SetStencilCompareFunction(STENCIL_ALWAYS);
    render.SetStencilFailOperation(STENCIL_KEEP);
    render.ClearStencil();
    render.SetStencilEnable(true);
    render.OverrideColorWriteEnable(true, false);
    render.OverrideDepthEnable(true, false);
    for part = outSides, inSurface do
        local operation = part < inSides and STENCIL_DECR or STENCIL_INCR;
        render.SetStencilPassOperation(operation);
        render.SetStencilZFailOperation(operation);
        drawPart(built, part, counter);
    end

    render.OverrideDepthEnable(false, false);
    render.OverrideColorWriteEnable(false, false);
    render.SetStencilPassOperation(STENCIL_KEEP);
    render.SetStencilZFailOperation(STENCIL_KEEP);
    render.SetStencilCompareFunction(STENCIL_EQUAL);
    beyond:SetTexture("$basetexture", outside);
    render.SetMaterial(beyond);
    render.DrawScreenQuad();
    render.SetStencilEnable(false);
    render.EnableClipping(clipping);
end

-- The faces that refract the screen: drawn after what is translucent, which they would hide.
local function drawSides(built, water, isView, isApart, isTilted)
    render.UpdateRefractTexture();
    if isView and viewInside then
        local material = viewFog and water.inner or water.innerClear;
        if viewFog then
            insideId, insideWater, insideSeen = viewWater, water, FrameNumber();
            local eye = EyePos();
            if outside and math.abs(eye.x - outsideX) + math.abs(eye.y - outsideY) + math.abs(eye.z - outsideZ) < 0.1 then
                material = water.outside;
                material:SetTexture("$refracttexture", outside);
            end
        end

        if viewLevel == false then drawPart(built, inSurface, material); end
        drawPart(built, inSides, material);
        if material == water.outside then drawBeyondSides(built); end
        return;
    end

    -- The fog gives the surface its color: as much as over a slanted way down through the volume. As from
    -- above, only the distance from its start to its end counts.
    local strength, range = 0.1, water.fogEnd - water.fogStart;
    if range > 0 and waterFog:GetBool() then strength = math.Clamp((built.sizeX + built.sizeY + built.sizeZ) / 150 / range, 0.1, 0.7); end
    if not (isView or isApart) then
        -- What faces away is not drawn, and the near faces cover the far ones.
        drawPart(built, inSides, water.innerClear);
        drawPart(built, inSurface, water.innerClear);
    end

    setStrength(water.side, strength);
    if isView or isApart then return drawPart(built, outSides, water.side); end
    -- The closest one that is not level has its own reflection, the others have that of the view's water.
    local live = viewWater ~= nil and not viewInside and not isTilted;
    local surface = (live or viewApart) and water.other or water.side;
    if live or viewApart then useTextures(surface, live); end
    setStrength(surface, strength);
    -- These may not write depth (see drawAfter), so they go from the lowest surface up: the far side of a hole
    -- is before the surface around it, and the side of a step is after the lower surface behind it.
    for level = 1, math.max(#built.levels, 1) do
        drawPart(built, outSides, water.side, level);
        drawPart(built, outSurface, surface, level);
    end
end

local drawFill;
-- Whether a volume farther away has faces that are drawn late.
local lateBehind = false;
local lightMode = 0; -- the lighting the pass last set up (0 nothing, 1 flat, 2 directional)
-- The reset of the face state waits for whatever needs it (an outline, the end of the pass) instead
-- of running after every volume; CurTime is read once.
local pendingReset, passTime = false, 0;
local function settleFaceState()
    if pendingReset then
        pendingReset = false;
        resetFaceState();
    end
end

-- Draws what of a volume goes before (or, `late`, after) the map's translucent entities.
local function drawVolume(bx, late)
    if bx.hull and not bx.faces then -- a hull without the client module
        return;
    end

    -- The debug view is of the volumes, not of the tool's preview (which is not persistent).
    local fill = bx.persist and debugOn.fill;
    local entry = fill and fillEntries[bx.liquid] or bx.entry;
    if entry then drawFill(bx, entry, late); end
    if late and bx.persist then
        local mode = debugOn.outline;
        if mode > 0 then
            settleFaceState();
            drawOutline(bx, debugColor(bx.liquid, 255), mode == 1, mode == 2);
        end
    end
end

drawFill = function(bx, top, late)
    local water, id = top.water, bx.moduleId;
    local isView, isTilted = id ~= nil and id == viewWater, id ~= nil and id == viewApart;
    local isApart = isTilted and apartLevel;
    -- What refracts the screen is drawn late, water but for the surface of the view's.
    if water then
        lateBehind = true;
        if not (late or isView or isApart) then return; end
    else
        -- So is what one sees such faces through, or they would cover it. What is opaque hides them anyway.
        -- ($vertexalpha is 0x20 of the flags, $translucent 0x200000.)
        if top.blends == nil then top.blends = bit.band(top.mat:GetInt("$flags") or 0, 0x200020) ~= 0; end
        local isLate = top.refract or lateBehind and top.blends;
        lateBehind = lateBehind or isLate;
        if late ~= isLate then return; end
    end

    -- Animated once per distinct time, however many volumes share the material.
    if top.animate and top.lastAnimated ~= passTime then
        top.lastAnimated = passTime;
        top.animate(passTime);
    end

    -- Nothing changes the lighting between the volumes of a pass, so a volume that needs what
    -- the last one set up skips it.
    local mode = top.directional and 2 or 1;
    if lightMode ~= mode then
        if mode == 2 then
            -- A bump map only shows under uneven light (a brush gets the map's lightmap): light
            -- from above, dimmer from the sides.
            render.ResetModelLighting(0.45, 0.45, 0.45);
            -- Local lights are left over from whichever model was drawn last (they change with
            -- the view); only the ambient light set here should count.
            render.SetLocalModelLights(noLights);
            render.SetModelLighting(BOX_TOP, 1, 1, 1);
            render.SetModelLighting(BOX_BOTTOM, 0.2, 0.2, 0.2);
        else
            render.ResetModelLighting(1, 1, 1); -- VertexLitGeneric materials: even, full light
        end

        lightMode = mode;
    end

    -- Refract materials sample a copy of the frame, which is only updated when
    -- asked to: once per volume, before any face, so no face refracts another one
    -- (that flickered), and never stale.
    if top.refract then
        render.UpdateRefractTexture();
        lastFaceEntry = nil;
    end

    -- Every volume is drawn from static meshes. Rebuilding them as immediate meshes every
    -- frame shares the dynamic vertex buffer with the particles and sprites a gunshot
    -- creates, which corrupted the faces (and made the preview flicker). The preview moves
    -- with the aim point, so its mesh is built around the origin and translated.
    local owner = bx;
    local moved = false;
    if not bx.persist then
        -- A shape's faces are around its own origin, which is not always the middle of its box.
        local mins, maxs, origin = bx.mins, bx.maxs, bx.origin;
        local cx, cy, cz;
        if origin then
            cx, cy, cz = origin.x, origin.y, origin.z;
        else
            cx, cy, cz = (mins.x + maxs.x) * 0.5, (mins.y + maxs.y) * 0.5, (mins.z + maxs.z) * 0.5;
        end

        previewCentre.x, previewCentre.y, previewCentre.z = cx, cy, cz;
        previewMins.x, previewMins.y, previewMins.z = mins.x - cx, mins.y - cy, mins.z - cz;
        previewMaxs.x, previewMaxs.y, previewMaxs.z = maxs.x - cx, maxs.y - cy, maxs.z - cz;
        owner = preview;
        owner.faces = bx.faces;
        owner.grouped = bx.grouped;
        owner.surface = bx.surface;
        owner.shapeKey = bx.shapeKey;
        previewMatrix:SetTranslation(previewCentre);
        cam.PushModelMatrix(previewMatrix);
        moved = true;
    end

    -- The meshes are rebuilt only when the material, or the size
    -- changed: compared as plain numbers, so a frame allocates nothing for the check.
    -- Rounded to 0.01: the preview's size is a difference of positions that move with the
    -- aim point, and float noise must not rebuild its meshes every frame.
    -- A persistent volume never changes size (an update replaces it), so its key is made once.
    local sizeX, sizeY, sizeZ = owner.sizeX, owner.sizeY, owner.sizeZ;
    if not sizeX or not owner.persist then
        sizeX, sizeY, sizeZ = math.floor((owner.maxs.x - owner.mins.x) * 100 + 0.5), math.floor((owner.maxs.y - owner.mins.y) * 100 + 0.5), math.floor((owner.maxs.z - owner.mins.z) * 100 + 0.5);
        owner.sizeX, owner.sizeY, owner.sizeZ = sizeX, sizeY, sizeZ;
    end

    local built = owner.built;
    if not built or built.entry ~= top or built.shapeKey ~= owner.shapeKey or built.faces ~= owner.faces or built.sizeX ~= sizeX or built.sizeY ~= sizeY or built.sizeZ ~= sizeZ then
        destroyBuilt(owner);
        -- A group draws only its outer boundary, once each way (see hullFaces).
        local faces = owner.faces and hullFaces(owner) or boxFaces(owner);
        local function build(list, front, back)
            if owner.faces then return buildMesh(top, list, MATERIAL_TRIANGLES, emitHullFace, fanTriangles, front, back); end
            return buildMesh(top, list, MATERIAL_QUADS, emitBoxFace, oneQuad, front, back);
        end

        local grouped = owner.grouped;
        built = {
            shapeKey = owner.shapeKey,
            sizeX = sizeX,
            sizeY = sizeY,
            sizeZ = sizeZ,
            entry = top,
            faces = owner.faces,
            meshes = {}
        };

        if water then
            -- The heights of the surface, from the lowest up.
            local levels, known = {}, {};
            for _, f in ipairs(faces) do
                if f.surface and not known[f.top or 0] then
                    known[f.top or 0] = true;
                    levels[#levels + 1] = f.top or 0;
                end
            end

            table.sort(levels);
            built.levels = levels;
            built.build = function(part, level)
                local low, high = level and levels[level - 1] or -math.huge, level and levels[level + 1] and levels[level] or math.huge;
                local surface, inward = part == outSurface or part == inSurface, part >= inSides;
                local list = {};
                for _, f in ipairs(faces) do
                    if f.surface == surface and (not grouped or (f.back or false) == inward) and (not level or f.top > low and f.top <= high) then list[#list + 1] = f; end
                end

                -- A group's faces are already there each way.
                local front = grouped or not inward;
                meshTurn = built.turn;
                local m = build(list, front, not front);
                meshTurn = nil;
                return m;
            end;
        else
            built.meshes.all = build(faces, true, not grouped);
        end

        owner.built = built;
    end

    if bx.matrix then
        if water and not (built.ang and built.ang:IsEqualTol(bx.ang, 1)) then
            built.ang, built.turn = bx.ang, bx.matrix:GetAngles();
            for key, m in pairs(built.meshes) do
                if m then m:Destroy(); end
                built.meshes[key] = nil;
            end
        end

        cam.PushModelMatrix(bx.matrix);
    end

    if water then
        (late and drawSides or drawSurface)(built, water, isView, isApart, isTilted);
    elseif built.meshes.all then
        setFaceState(top);
        built.meshes.all:Draw();
    end

    if bx.matrix then cam.PopModelMatrix(); end
    if moved then cam.PopModelMatrix(); end
    pendingReset = true;
end;

-- What the Water Volume tool is about to make: drawn with the volumes, and the module's preview
-- (only the drawing of a view's water sees it).
local ghost, ghostId, ghostWater, ghostChanges, ghostHeight;
local ghostBase, ghostAt = Vector(), {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0};
local function dropGhost()
    if ghostId then waterlevelercore.RemoveVolume(ghostId); end
    ghostId = nil;
end

--- Sets what the tool previews: a volume's record, with `hulls` (lists of points around `origin`) unless
--- it is a box and `changes`, a number that differs whenever the shape does. Nil for none.
---@param v table?
function WLWater.SetPreview(v)
    local before, after = ghost ~= nil, v ~= nil;
    local toggled = before ~= after;
    if not (v or toggled) then return; end
    ghost = v;
    if toggled then updateHooks(); end
    local entry = v and v.material ~= "" and mat(v.material, v.look) or nil;
    if v then v.entry, v.moduleId = entry, nil; end
    if not canBeWater then return; end
    local water = entry and entry.water;
    if not v or not water then
        dropGhost();
        return;
    end

    -- A box reaches into what it rests on, so its height depends on that too.
    local height = v.maxs.z - v.mins.z;
    if not ghostId or ghostChanges ~= v.changes or math.abs(ghostHeight - height) > 0.05 then
        dropGhost();
        ghostChanges, ghostHeight, ghostWater = v.changes, height, nil;
        if v.hulls then
            ghostBase:Zero();
            ghostId = waterlevelercore.AddHullGroup(WLWater.FlatPoints(v.hulls), nil, true);
        else
            ghostBase:Set(v.mins);
            ghostId = waterlevelercore.AddVolume(v.mins.x, v.mins.y, v.mins.z, v.maxs.x, v.maxs.y, v.maxs.z, nil, true);
        end

        if not ghostId then return; end
        waterlevelercore.SetVolumeActive(ghostId, false); -- for an older module: it is a volume there
    end

    if ghostWater ~= water then
        ghostWater = water;
        setWater(ghostId, water);
    end

    local at = v.hulls and v.origin or v.mins;
    ghostAt[4], ghostAt[8], ghostAt[12] = at.x - ghostBase.x, at.y - ghostBase.y, at.z - ghostBase.z;
    -- It is gone when all the volumes were cleared.
    if not waterlevelercore.MoveVolume(ghostId, ghostAt) then ghostId = nil; end
    v.moduleId = ghostId;
end

-- The volumes are drawn all at once before the map's translucent entities, like a map's own
-- water (which is drawn before them): as translucent entities each one was sorted among the
-- props, particles and sprites by the position of its middle, so a big volume came out in front
-- of or behind things at random, and refracting materials copied a frame that lacked whatever
-- had been drawn before them. Among themselves the volumes go far to near.
local drawOrder = {};
local function farther(a, b)
    return a.dist > b.dist;
end

-- The order is rebuilt only when the volumes or the view changed.
local drawCount, lastEx, lastEy, lastEz, lastFx, lastFy, lastFz, lastFov, lastW, lastH = 0, 0, 0, 0, 0, 0, 0, 0, 0, 0;
local seen = false; -- whether the volume that is drawn apart is among them
-- The view cone depends on the field of view and the screen size only, so it is kept until they change.
local coneFov, coneW, coneH, coneTan, coneSec = -1, 0, 0, math.huge, math.huge;
-- Culling needs the view's field of view, which costs a table per frame to read: only with
-- enough volumes for it to pay off.
local cullMinVolumes = 4;
-- The view's water is not drawn in what its surface is made from, nor in the picture of what is outside it.
local function isLeftOut(bx)
    local id = bx.moduleId;
    return id ~= nil and (id == outsideId or viewHidden and id == viewWater);
end

local function drawAll(late)
    lightMode, passTime, lateBehind = 0, CurTime(), false;
    for i = 1, drawCount do
        local bx = drawOrder[i].box;
        if not isLeftOut(bx) then drawVolume(bx, late); end
    end

    if ghost and not isLeftOut(ghost) then drawVolume(ghost, late); end
    settleFaceState();
end

local function drawBefore(depth, skybox)
    if depth or skybox then return; end
    local eye, forward = EyePos(), EyeAngles():Forward();
    local ex, ey, ez = eye.x, eye.y, eye.z;
    local fx, fy, fz = forward.x, forward.y, forward.z;
    local cull = apart or #boxes >= cullMinVolumes;
    local fov, screenW, screenH = cull and render.GetViewSetup().fov or 0, ScrW(), ScrH();
    if drawDirty or ex ~= lastEx or ey ~= lastEy or ez ~= lastEz or fx ~= lastFx or fy ~= lastFy or fz ~= lastFz or fov ~= lastFov or screenW ~= lastW or screenH ~= lastH then
        drawDirty = false;
        lastEx, lastEy, lastEz, lastFx, lastFy, lastFz, lastFov, lastW, lastH = ex, ey, ez, fx, fy, fz, fov, screenW, screenH;
        -- The view as a cone around the forward direction, wide enough to hold the whole
        -- screen: the fov is for 4:3, so a wider screen sees more sideways (a larger or already
        -- true horizontal fov only makes the cone wider, never too narrow), and a little extra.
        if fov ~= coneFov or screenW ~= coneW or screenH ~= coneH then
            coneFov, coneW, coneH = fov, screenW, screenH;
            coneTan, coneSec = math.huge, math.huge;
            if fov > 0 then
                local aspect = math.max(screenW / screenH, 16 / 9);
                local tanSide = math.tan(math.rad(fov) * 0.5) * 0.75;
                coneTan = tanSide * math.sqrt(aspect * aspect + 1) * 1.05;
                coneSec = math.sqrt(1 + coneTan * coneTan);
            end
        end

        seen = false;
        local tanR, secR = coneTan, coneSec;
        local count = 0;
        for i = 1, #boxes do
            local bx = boxes[i];
            -- Made once, and again after a parented volume has moved (its size never changes).
            local radius = bx.radius;
            if not radius then
                local centre = (bx.mins + bx.maxs) * 0.5;
                radius = (bx.maxs - bx.mins):Length() * 0.5;
                if bx.matrix then centre = bx.matrix * centre; end
                bx.centreX, bx.centreY, bx.centreZ, bx.radius = centre.x, centre.y, centre.z, radius;
            end

            local dx, dy, dz = bx.centreX - ex, bx.centreY - ey, bx.centreZ - ez;
            -- Behind the view, or beside it outside the cone around it: nothing to draw.
            local along = dx * fx + dy * fy + dz * fz;
            local distSqr = dx * dx + dy * dy + dz * dz;
            if along > -radius and (along <= 0 or distSqr - along * along <= (along * tanR + radius * secR) ^ 2) then
                count = count + 1;
                seen = seen or bx.moduleId == apart;
                local entry = drawOrder[count];
                if not entry then
                    entry = {};
                    drawOrder[count] = entry;
                end

                entry.box = bx;
                entry.dist = distSqr;
            end
        end

        for i = count + 1, #drawOrder do
            drawOrder[i] = nil;
        end

        -- Nothing to order with fewer than two.
        if count > 1 then table.sort(drawOrder, farther); end
        drawCount = count;
    end

    findViewWater();
    local taken = viewWater and apartLevel;
    viewApart = hasApart and not taken and math.abs(ex - apartX) + math.abs(ey - apartY) + math.abs(ez - apartZ) < 0.1 and apart or nil;
    if apart and not drawingApart and (ghost and ghost.moduleId == apart or seen) then apartSeen = FrameNumber(); end
    drawAll(false);
end

-- shaderapidx12 leaves out entities that are behind what wrote depth, also behind water one can see through.
local noDepth = CreateClientConVar("waterleveler_debug_dx12_props", "1", true, false, "Keep shaderapidx12 from hiding props behind water, by not writing the water's depth", 0, 1);
local function drawAfter(depth, skybox)
    if depth or skybox then return; end
    local hidesByDepth = render.GetDXLevel() >= 120 and noDepth:GetBool();
    if hidesByDepth then render.OverrideDepthEnable(true, false); end
    drawAll(true);
    if hidesByDepth then render.OverrideDepthEnable(false, false); end
end

-- The first volume whose box is around the point, and how deep the point is below the top of it.
local function volumeAt(p)
    for i, b in ipairs(boxes) do
        -- A parented volume's box is in the shape's own space.
        local q = b.matrix and b.matrix:GetInverseTR() * p or p;
        if q.x >= b.mins.x and q.x <= b.maxs.x and q.y >= b.mins.y and q.y <= b.maxs.y and q.z >= b.mins.z and q.z <= b.maxs.z then return i, b.maxs.z - q.z; end
    end
end

-- Debugging: what do the client's own water queries answer?
local function describe()
    local ply = LocalPlayer();
    if not IsValid(ply) then return "no player"; end
    local eye = ply:EyePos();
    local idx, depth = volumeAt(eye);
    local contents = util.PointContents(eye);
    local line = ("eye %s | in bounds of volume: %s | eye depth below its surface: %s | util.PointContents(eye) = 0x%x (water %s, slime %s) | WaterLevel() = %d"):format(eye, idx and "#" .. idx or "no", depth and ("%.1f"):format(depth) or "-", contents, bit.band(contents, CONTENTS_WATER) ~= 0, bit.band(contents, CONTENTS_SLIME) ~= 0, ply:WaterLevel());
    if waterlevelercore then line = line .. (" | module point-in-volume: %s"):format(waterlevelercore.PointInVolume(eye.x, eye.y, eye.z)); end
    return line;
end

-- The answer to waterleveler_status.
net.Receive("wl_status", function()
    print(net.ReadString());
    print("[waterleveler] map: " .. game.GetMap());
    if not waterlevelercore then return print("[waterleveler] client module not loaded (gmcl_waterlevelercore missing or failed): the client's water queries do not see volumes"); end
    print("[waterleveler] client: " .. waterlevelercore.HookStatus());
    print(("[waterleveler] volumes: %d (script knows %d) | engine brushes: %d"):format(waterlevelercore.VolumeCount(), #boxes, waterlevelercore.BrushCount()));
    for i, b in ipairs(boxes) do
        local lo, hi = WLWater.Bounds(b);
        print(("[waterleveler] volume #%d %s .. %s (%s) depth %.0f"):format(i, lo, hi, b.liquid, hi.z - lo.z));
    end

    print("[waterleveler] " .. describe());
end);

-- The specks that float in the water are fleck particles the engine spawns while the player
-- is fully submerged, also outside the water next to it. The client module changes that.
local flecks = CreateClientConVar("waterleveler_underwater_flecks", "2", true, false, "Floating fleck particles while underwater: 0 none, 1 the game's own, 2 only in water", 0, 2);
local function applyFlecks()
    if not waterlevelercore or not waterlevelercore.SetFlecks then return; end
    local ok, err = waterlevelercore.SetFlecks(flecks:GetInt());
    if not ok then ErrorNoHalt("[waterleveler] fleck option inactive: " .. tostring(err) .. "\n"); end
end

cvars.AddChangeCallback("waterleveler_underwater_flecks", applyFlecks, "wl_volumes_flecks");
applyFlecks();
local function toggle(event, name, func)
    if func then
        hook.Add(event, name, func);
    else
        hook.Remove(event, name);
    end
end

-- Each hook is only there while there is something for it to do.
updateHooks = function()
    local any = boxes[1] or ghost;
    if not any then drawOrder, drawCount, apart, hasApart = {}, 0, nil, false; end
    toggle("Think", "wl_volumes_follow", next(parented) and follow);
    toggle("RenderScene", "wl_volumes_scene", any and canBeWater and prepareScene);
    toggle("PreDrawTranslucentRenderables", "wl_volumes_draw", any and drawBefore);
    toggle("PostDrawTranslucentRenderables", "wl_volumes_draw", any and drawAfter);
end;

updateHooks();
