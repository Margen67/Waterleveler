-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The client half of the Water Volume script (drawing, materials,
-- the debug commands). Shared parts: autorun/waterleveler_volumes.lua.
-- The server sends the volumes (the "wl_volumes" net message); each one is drawn as a
-- translucent mesh with its material (or as one solid colour, with an optional outline), and
-- one with none of these is not drawn at all. The Debug section of the tool's menu draws every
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
local applyNative; -- defined with the materials below
local destroyBuilt; -- defined with the drawing code below
local modeReset, modeAdd, modeRemove = 0, 1, 2;
local function readVector()
    return Vector(net.ReadFloat(), net.ReadFloat(), net.ReadFloat());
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
        solid = net.ReadBool(),
        outline = net.ReadBool(),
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
    -- Only a solid volume uses its colour and only an outlined one its outline colour; the
    -- others skip the bytes without making a Color.
    local r, g, bl, a = net.ReadUInt(8), net.ReadUInt(8), net.ReadUInt(8), net.ReadUInt(8);
    if b.solid then b.color = Color(r, g, bl, a); end
    r, g, bl, a = net.ReadUInt(8), net.ReadUInt(8), net.ReadUInt(8), net.ReadUInt(8);
    if b.outline then b.outlineColor = Color(r, g, bl, a); end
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
    -- The bottom starts ContactDepth up, like a box's (the module cuts the hull there).
    b.faces = WLWater.ReadFaces(waterlevelercore.HullFaces(id, b.mins.z + WLWater.ContactDepth));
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
        local lo, hi = WLWater.Bounds(b);
        if (b.tool or any) and lo.x <= maxs.x and hi.x >= mins.x and lo.y <= maxs.y and hi.y >= mins.y and lo.z <= maxs.z and hi.z >= mins.z then return true; end
    end
    return false;
end

-- A volume gone: its meshes, its volume in the client module and its entries here.
-- The last volume takes its place in `boxes`, which `slot` indexes.
local function removeBox(b)
    drawDirty = true;
    destroyBuilt(b);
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
            destroyBuilt(b);
        end

        drawDirty = true;
        boxes, byId, parented = {}, {}, {};
        local ownBrushes = net.ReadBool();
        if waterlevelercore then
            waterlevelercore.ClearVolumes();
            waterlevelercore.SetBrushes(ownBrushes);
        end
    elseif mode == modeAdd then
        -- The module rebuilds its index once for the whole message, not once per volume.
        if waterlevelercore then waterlevelercore.BeginBatch(); end
        local ok, err = pcall(function()
            for _ = 1, net.ReadUInt(8) do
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
            end
        end);

        if waterlevelercore then waterlevelercore.EndBatch(); end
        if not ok then error(err, 0); end
    elseif mode == modeRemove then
        if waterlevelercore then waterlevelercore.BeginBatch(); end
        for _ = 1, net.ReadUInt(16) do
            local b = byId[net.ReadUInt(32)];
            if b then removeBox(b); end
        end

        if waterlevelercore then waterlevelercore.EndBatch(); end
    end
end);

-- Parented volumes follow their entity here too, so that the client's own prediction and
-- drawing are where the water is.
hook.Add("Think", "wl_volumes_follow", function()
    local batching = false;
    for _, b in pairs(parented) do
        local parent = Entity(b.parent);
        local rows = IsValid(parent) and not parent:IsDormant() and WLWater.Follow(b, parent);
        if rows then
            -- The draw order, and where it is culled from, follow.
            drawDirty, b.radius = true, nil;
            if waterlevelercore and b.moduleId then
                if not batching then
                    batching = true;
                    waterlevelercore.BeginBatch();
                end

                waterlevelercore.MoveVolume(b.moduleId, rows);
            end
        end
    end

    if batching then waterlevelercore.EndBatch(); end
end);

-- The Water Volume tool picks the materials of the top face and of the
-- bottom and sides. Any material path works, for example
-- nature/water_movingplane or models/shadertest/predator. A name that does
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
-- The brush's reflection is sparse and contrasty; a plain envmap on a mesh is a flat wash.
local envStrength = CreateClientConVar("waterleveler_envmap_strength", "0.2", true, false, "Reflection strength of world water volumes", 0, 1);
local envContrast = CreateClientConVar("waterleveler_envmap_contrast", "0.9", true, false, "Reflection contrast of world water volumes (0 = normal, 1 = high)", 0, 1);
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
    local lastStrength, lastContrast, lastBase, lastBump;
    return {
        mat = wrapped,
        color = color_white,
        vcol = false,
        directional = true,
        info = {
            baseFrames = baseFrames,
            bumpFrames = bumpFrames
        },
        animate = function(t)
            -- Written only when a setting changed.
            local strength, contrast = envStrength:GetFloat(), envContrast:GetFloat();
            if strength ~= lastStrength then
                lastStrength = strength;
                wrapped:SetVector("$envmaptint", Vector(strength, strength, strength));
            end

            if contrast ~= lastContrast then
                lastContrast = contrast;
                wrapped:SetFloat("$envmapcontrast", contrast);
            end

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

local function mat(name)
    local entry = cache[name];
    if entry == nil then
        -- "smooth mips noclamp" only applies to image files (png/jpg). VMT
        -- materials get their filtering and mipmaps from their VTF, so
        -- they are loaded as-is and the draw call forces filtering below.
        local lower = name:lower();
        local isImage = lower:match("%.png$") or lower:match("%.jpe?g$");
        local m = isImage and Material(name, "smooth mips noclamp") or Material(name);
        if m:IsError() then
            entry = {
                mat = fallback,
                color = Color(40, 120, 220, 90),
                vcol = false
            };
        else
            -- GetShader() reports the DX level too ("Refract_DX90", "Water_DX90").
            local shader = m:GetShader():lower():gsub("_dx%d+$", "");
            -- Texture parameters are read as strings: GetTexture() warns
            -- ("not a texture value") for vars a shader does not declare.
            local nm, dudv = m:GetString("$normalmap"), m:GetString("$dudvmap");
            local bump = m:GetString("$bumpmap");
            if shader == "water" and nm and nm ~= "" then
                -- The Water shader draws its reflection and refraction only for the
                -- world's own water surfaces; on a mesh the animated normal map
                -- (dev/water_normal, advanced by $bumpframe) never shows. A Refract
                -- material with the same normal map and the same animation does.
                local params = {
                    ["$normalmap"] = nm,
                    ["$bumpframe"] = 0,
                    ["$refractamount"] = 0.1,
                    ["$refracttint"] = "{190 215 255}",
                };

                if bump and bump ~= "" then params["$dudvmap"] = bump; end
                params.Proxies = {
                    AnimatedTexture = animated("$normalmap", 30),
                    -- water_13 and the other Water materials scroll their bump map.
                    TextureScroll = {
                        texturescrollvar = "$bumptransform",
                        texturescrollrate = 0.02,
                        texturescrollangle = 25
                    },
                };

                entry = wrapRefract("water", m, params);
            elseif shader == "refract" and m:GetInt("$model") == 1 and nm and nm ~= "" then
                -- Refract materials flagged "$model 1" (models/shadertest/shader3, ...)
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

        cache[name] = entry;
    end
    return entry;
end

-- Volumes as the game's own water: with the client module the engine treats a volume with a level
-- surface as the water of the view, and draws reflections, refraction and fog for it. Its surface
-- is then drawn with the real Water material, looked at from above or from below.
local nativeWater = CreateClientConVar("waterleveler_native_water", "0", true, false, "Draw the closest volume with a level surface as the game's own water", 0, 1);
local waterFog = CreateClientConVar("waterleveler_water_fog", "1", true, false, "Fog in volumes that are drawn as the game's own water", 0, 1);
-- The parameters a material was written with. A map's own copy of one only names what it changes.
local function readMaterial(name)
    local params = {};
    local path = "materials/" .. name .. ".vmt";
    for _ = 1, 4 do
        local read = util.KeyValuesToTable(file.Read(path, "GAME") or "");
        for _, part in ipairs({read, read.insert or {}, read.replace or {}}) do
            for key, value in pairs(part) do
                if (key:sub(1, 1) == "$" or key == "proxies") and params[key] == nil then params[key] = value; end
            end
        end

        if not read.include then break; end
        path = read.include;
    end
    return params;
end

local nativeCount = 0;
-- A copy of a Water material, so that the fog can be switched without changing the map's water.
local function copyWater(name, m, bottom)
    nativeCount = nativeCount + 1;
    local params = readMaterial(name);
    for key, value in pairs(params) do
        -- What the game made of it: colors and numbers that depend on the system, map changes.
        local own = not istable(value) and m:GetString(key);
        if own and own ~= "" then params[key] = own; end
    end

    params["$abovewater"] = bottom and 1 or 0;
    -- The engine takes the fog underwater from this one, and only finds those that are files.
    params["$bottommaterial"] = bottom;
    -- The warp is drawn by this script.
    params["$underwateroverlay"], params["$fallbackmaterial"] = nil, nil;
    return CreateMaterial("wl_native_" .. nativeCount, "Water", params);
end

local nativeCache = {}; -- by name: the materials from above and from below, or false
local function isWater(m)
    return not m:IsError() and m:GetShader():lower():find("^water") ~= nil;
end

local function nativeFor(name)
    local native = nativeCache[name];
    if native ~= nil then return native; end
    native = false;
    local m = Material(name);
    if isWater(m) then
        local bottom = m:GetString("$bottommaterial") or "";
        local below = bottom ~= "" and Material(bottom);
        if not (below and isWater(below)) then bottom, below = name, m; end
        native = {copyWater(name, m, bottom), copyWater(bottom, below)};
    end

    nativeCache[name] = native;
    return native;
end

-- Tells the module which materials the volume's surface has, if it is to be drawn that way.
applyNative = function(b)
    if not (waterlevelercore and waterlevelercore.SetVolumeWater and b.moduleId) then return; end
    b.native = nativeWater:GetBool() and not b.solid and b.material ~= "" and nativeFor(b.material) or nil;
    if b.native then
        waterlevelercore.SetVolumeWater(b.moduleId, b.native[1], b.native[2]);
    else
        waterlevelercore.SetVolumeWater(b.moduleId);
    end
end;

cvars.AddChangeCallback("waterleveler_native_water", function()
    for _, b in ipairs(boxes) do
        applyNative(b);
    end
end, "wl_volumes_native");

local function applyWaterFog()
    if waterlevelercore and waterlevelercore.SetWaterFog then waterlevelercore.SetWaterFog(waterFog:GetBool()); end
end

cvars.AddChangeCallback("waterleveler_water_fog", applyWaterFog, "wl_volumes_fog");
applyWaterFog();
-- The volume that is the water of this view, and whether the view is from inside it. In the
-- reflection and refraction views it is not drawn: its surface is where they end up.
local viewWater, viewInside, viewHidden;
local function findViewWater()
    viewWater, viewInside, viewHidden = nil, nil, false;
    if waterlevelercore and waterlevelercore.ViewWater then viewWater, viewInside, viewHidden = waterlevelercore.ViewWater(); end
    if not viewWater or viewHidden then return; end
    local target = render.GetRenderTarget();
    viewHidden = target ~= nil and target:GetName():lower():find("^_rt_water") ~= nil;
end

concommand.Add("waterleveler_material_info", function(_, _, args)
    local name = args[1];
    if not name or name == "" then
        local cv = GetConVar("waterleveler_material");
        name = cv and cv:GetString() or "";
        if name == "" then
            print("[waterleveler] no material is set (a volume without one is not drawn)");
            return;
        end
    end

    local original = Material(name);
    local e = mat(name);
    -- GetString returns nothing at all for a parameter the material does not have.
    local function param(m, key)
        return m:GetString(key) or "(not set)";
    end

    print(("[waterleveler] %s: shader %s, wrapped as %s"):format(name, original:GetShader(), e.mat:GetShader()));
    for _, key in ipairs({"$basetexture", "$bumpmap", "$envmap", "$normalmapalphaenvmapmask", "$translucent", "$frame", "$bumpframe"}) do
        print(("[waterleveler]   %s: original %s | wrapper %s"):format(key, param(original, key), param(e.mat, key)));
    end

    print(("[waterleveler]   flags as integers: $translucent %s, $nocull %s, $normalmapalphaenvmapmask %s"):format(original:GetInt("$translucent"), original:GetInt("$nocull"), original:GetInt("$normalmapalphaenvmapmask")));
    if e.info then print(("[waterleveler]   animation frames: base texture %d, bump map %d"):format(e.info.baseFrames, e.info.bumpFrames)); end
    local function frames(label)
        print(("[waterleveler]   %s: wrapper $frame = %s, $bumpframe = %s"):format(label, param(e.mat, "$frame"), param(e.mat, "$bumpframe")));
    end

    frames("now");
    timer.Simple(0.5, function() frames("after 0.5 s"); end);
    timer.Simple(1, function() frames("after 1 s"); end);
end);

local tile = 128; -- world units per texture repeat
local function emitCorner(p, u, v, s, t, n, cr, cg, cb, ca)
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

-- A box face is a quad, plus a second one facing the other way when the volume is seen from
-- inside as well (`twoSided`).
local function emitBoxFace(f, r, g, b, a, twoSided)
    local s, t = f.b - f.a, f.d - f.a;
    local u, v = s:Length() / tile, t:Length() / tile;
    s:Normalize();
    t:Normalize();
    emitQuad(f.a, f.b, f.c, f.d, u, v, s, t, r, g, b, a, f.outward);
    if twoSided then emitQuad(f.a, f.b, f.c, f.d, u, v, s, t, r, g, b, a, f.outward * -1); end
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
local function emitHullFace(f, r, g, b, a, twoSided)
    local corners, outward = f.corners, f.outward;
    -- The texture axes depend only on the plane's normal: the world axis the plane is most
    -- parallel to, projected onto it. Adjacent faces of a group on one plane then line up.
    local ax = Vector(1, 0, 0);
    if math.abs(outward.x) >= math.abs(outward.y) and math.abs(outward.x) >= math.abs(outward.z) then ax = Vector(0, 1, 0); end
    local s = (ax - outward * ax:Dot(outward)):GetNormalized();
    local t = outward:Cross(s);
    emitFan(corners, s, t, outward, r, g, b, a, true, f.back);
    if twoSided then emitFan(corners, s, t, outward * -1, r, g, b, a, false, f.back); end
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
    -- The collision box, except that its bottom starts ContactDepth up (the box reaches that
    -- far into the floor it rests on).
    local p = WLWater.Corners(bx.mins + Vector(0, 0, WLWater.ContactDepth), bx.maxs);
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
local function hullFaceNormal(corners)
    local first = corners[1];
    for i = 2, #corners - 1 do
        local normal = (corners[i] - first):Cross(corners[i + 1] - first);
        if normal:LengthSqr() > 0 then return normal:GetNormalized(); end
    end
    return vector_origin;
end

local function hullFaces(bx)
    local sn = Vector(bx.surface[1], bx.surface[2], bx.surface[3]);
    local sides, surface = {}, {};
    for _, corners in ipairs(bx.faces) do
        local n = hullFaceNormal(corners);
        -- Any face that faces the way the surface does: a group's faces are at several heights.
        local isSurface = n:Dot(sn) > 0.99999;
        local list = isSurface and surface or sides;
        list[#list + 1] = {
            corners = corners,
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

destroyBuilt = function(bx)
    if bx.lines then
        for _, lines in pairs(bx.lines) do
            if lines.mesh then lines.mesh:Destroy(); end
        end

        bx.lines = nil;
    end

    if bx.built then
        for _, key in ipairs({"mesh", "sides", "surface"}) do
            if bx.built[key] then bx.built[key]:Destroy(); end
        end

        bx.built = nil;
    end
end;

local preview = {}; -- the tool's preview volume: the mesh of its current size, around the origin
local previewMatrix = Matrix(); -- reused: only its translation changes
local previewCentre, previewMins, previewMaxs = Vector(), Vector(), Vector(); -- reused each frame
preview.mins, preview.maxs = previewMins, previewMaxs;
local noLights = {}; -- reused: SetLocalModelLights only reads it
-- The Debug section of the tool menu (client-only settings). The debug colours are fixed:
-- they ignore the colours a volume was made with.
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

-- Solid-colour entries, one per colour. The colour and alpha travel in the vertices (the plain
-- "color" material ignores colour modulation and blend, which drew these as opaque white).
local solidMaterial = CreateMaterial("wl_solid_color", "UnlitGeneric", {
    ["$basetexture"] = "color/white",
    ["$vertexcolor"] = 1,
    ["$vertexalpha"] = 1,
    ["$translucent"] = 1,
    ["$nocull"] = 0,
});

local solidEntries = {};
local function solidEntry(c)
    local key = c.r + c.g * 256 + c.b * 65536 + c.a * 16777216;
    local entry = solidEntries[key];
    if not entry then
        entry = {
            mat = solidMaterial,
            color = Color(c.r, c.g, c.b, c.a),
            vcol = true
        };

        solidEntries[key] = entry;
    end
    return entry, key;
end

-- The edges of a volume, as a static line mesh from the box's low corner (rebuilt when the size
-- changes). render.DrawWireframeBox cannot be used: with its writeZ argument true it tests depth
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
            mesh.Position(p - (bx.faceOrigin or bx.mins));
            mesh.Color(r, g, b, a);
            mesh.AdvanceVertex();
        end
    end

    mesh.End();
    return m;
end

local function drawLines(bx, c, ignoreZ, slot)
    local dx, dy, dz = bx.maxs.x - bx.mins.x, bx.maxs.y - bx.mins.y, bx.maxs.z - bx.mins.z;
    local kx, ky, kz = math.floor(dx * 100 + 0.5), math.floor(dy * 100 + 0.5), math.floor(dz * 100 + 0.5);
    local r, g, b, a = math.floor(c.r + 0.5), math.floor(c.g + 0.5), math.floor(c.b + 0.5), math.floor(c.a + 0.5);
    local sets = bx.lines;
    if not sets then
        sets = {};
        bx.lines = sets;
    end

    local lines = sets[slot];
    if not lines or lines.shapeKey ~= bx.shapeKey or lines.kx ~= kx or lines.ky ~= ky or lines.kz ~= kz or lines.r ~= r or lines.g ~= g or lines.b ~= b or lines.a ~= a then
        if lines and lines.mesh then lines.mesh:Destroy(); end
        lines = {
            shapeKey = bx.shapeKey,
            kx = kx,
            ky = ky,
            kz = kz,
            r = r,
            g = g,
            b = b,
            a = a,
            mesh = bx.faces and buildHullOutlineMesh(bx, r, g, b, a) or buildOutlineMesh(dx, dy, dz, r, g, b, a)
        };

        sets[slot] = lines;
    end

    outlineMatrix:SetTranslation(bx.mins);
    cam.PushModelMatrix(bx.matrix and bx.matrix * outlineMatrix or outlineMatrix);
    render.SetMaterial(solidMaterial);
    render.SetColorModulation(1, 1, 1);
    render.SetBlend(1);
    cam.IgnoreZ(ignoreZ);
    lines.mesh:Draw();
    cam.IgnoreZ(false);
    cam.PopModelMatrix();
end

-- `over`: drawn over everything else (the debug option), otherwise it is hidden by whatever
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
-- in order: the surface still blends over the sides. `twoSided` faces are drawn twice, facing
-- both ways. Returns the mesh, or nothing without faces.
local function buildMesh(entry, faces, primitive, emit, size, twoSided)
    if #faces == 0 then return; end
    local r, g, b, a = 255, 255, 255, 255;
    if entry.vcol then r, g, b, a = entry.color.r, entry.color.g, entry.color.b, entry.color.a; end
    local total = 0;
    for _, f in ipairs(faces) do
        total = total + size(f) * (twoSided and 2 or 1);
    end

    local m = Mesh(entry.mat);
    mesh.Begin(m, primitive, total);
    for _, f in ipairs(faces) do
        emit(f, r, g, b, a, twoSided);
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

-- The surface of the volume that is the water of the view: its material is set as it is drawn.
local nativeEntry = {
    mat = fallback,
    color = color_white,
    vcol = false
};

local drawFill;
-- True while the draw hook draws the volumes in one go, and whether the flat lighting is
-- already set in that pass.
local batching, lightMode = false, 0; -- lightMode: what the pass last set up (0 nothing, 1 flat, 2 directional)
-- In a pass the reset of the face state waits for whatever needs it (an outline, the end of the
-- pass) instead of running after every volume; CurTime is read once.
local pendingReset, passTime = false, 0;
local function settleFaceState()
    if pendingReset then
        pendingReset = false;
        resetFaceState();
    end
end

local function drawVolume(bx)
    if bx.hull and not bx.faces then -- a hull without the client module
        return;
    end

    -- The tool's preview (not persistent) has its own outline.
    local dbgFill = bx.persist and debugOn.fill;
    local fill = dbgFill and debugColor(bx.liquid, WLWater.FillAlpha) or bx.solid and bx.color or nil;
    if fill or bx.material and bx.material ~= "" then drawFill(bx, fill); end
    if bx.persist then
        local mode = debugOn.outline;
        if mode > 0 then
            settleFaceState();
            drawOutline(bx, debugColor(bx.liquid, 255), mode == 1, mode == 2);
        elseif bx.outline then
            settleFaceState();
            drawOutline(bx, bx.outlineColor, false);
        end
    end
end

drawFill = function(bx, fill)
    local top, pack;
    if fill then
        if bx.persist then
            -- A volume's colour does not change, so its entry is looked up once.
            if bx.fillSrc ~= fill then
                bx.fillSrc = fill;
                bx.fillTop, bx.fillPack = solidEntry(fill);
            end

            top, pack = bx.fillTop, bx.fillPack;
        else
            top, pack = solidEntry(fill);
        end
    else
        top, pack = mat(bx.material), -1;
    end

    -- Animated once per distinct time, however many volumes share the material.
    if top.animate then
        local now = batching and passTime or CurTime();
        if top.lastAnimated ~= now then
            top.lastAnimated = now;
            top.animate(now);
        end
    end

    -- Nothing changes the lighting between the volumes of a pass, so a volume that needs what
    -- the last one set up skips it. The preview is drawn alone, and always sets it.
    local mode = top.directional and 2 or 1;
    if not (batching and lightMode == mode) then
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
        owner.material = bx.material;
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

    local material = owner.material;
    if fill then material = ""; end
    local built = owner.built;
    if not built or built.material ~= material or built.pack ~= pack or built.shapeKey ~= owner.shapeKey or built.faces ~= owner.faces or built.sizeX ~= sizeX or built.sizeY ~= sizeY or built.sizeZ ~= sizeZ then
        destroyBuilt(owner);
        -- A group draws only its outer boundary, once each way (see hullFaces).
        local faces = owner.faces and hullFaces(owner) or boxFaces(owner);
        local function build(entry, list)
            if owner.faces then return buildMesh(entry, list, MATERIAL_TRIANGLES, emitHullFace, fanTriangles, not owner.grouped); end
            return buildMesh(entry, list, MATERIAL_QUADS, emitBoxFace, oneQuad, true);
        end

        built = {
            material = material,
            pack = pack,
            shapeKey = owner.shapeKey,
            sizeX = sizeX,
            sizeY = sizeY,
            sizeZ = sizeZ,
            mesh = build(top, faces),
            entry = top,
            faces = owner.faces
        };

        -- Made when the volume is first the water of a view: its surface apart from the rest.
        built.split = function()
            local sides, surface = {}, {};
            for _, f in ipairs(faces) do
                local list = f.surface and surface or sides;
                list[#list + 1] = f;
            end

            built.split = nil;
            built.sides, built.surface = build(top, sides), build(nativeEntry, surface);
        end;

        owner.built = built;
    end

    if built.mesh then
        if bx.matrix then cam.PushModelMatrix(bx.matrix); end
        if bx.native and viewWater and viewWater == bx.moduleId and not fill then
            nativeEntry.mat = bx.native[viewInside and 2 or 1];
            if built.split then built.split(); end
            -- A map's water has nothing at its sides: from inside, what is outside shows in its fog.
            if built.sides and not viewInside then
                setFaceState(built.entry);
                built.sides:Draw();
            end

            lastFaceEntry = nil;
            setFaceState(nativeEntry);
            built.surface:Draw();
        else
            setFaceState(built.entry);
            built.mesh:Draw();
        end

        if bx.matrix then cam.PopModelMatrix(); end
    end

    if moved then cam.PopModelMatrix(); end
    if batching then
        pendingReset = true;
    else
        resetFaceState();
    end
end;

-- Also used by the Water Volume tool for its preview.
WLWater.DrawVolume = drawVolume;
-- The tool's guide outline: depth-tested, with the faint see-through copy.
local guideBox = {
    mins = vector_origin,
    maxs = vector_origin
};

WLWater.DrawOutline = function(mins, maxs, c, faces, faceOrigin, shapeKey)
    guideBox.mins, guideBox.maxs = mins, maxs;
    guideBox.faces, guideBox.faceOrigin, guideBox.shapeKey = faces, faceOrigin, shapeKey;
    drawOutline(guideBox, c, false, true);
end;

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
-- The view cone depends on the field of view and the screen size only, so it is kept until they change.
local coneFov, coneW, coneH, coneTan, coneSec = -1, 0, 0, math.huge, math.huge;
-- Culling needs the view's field of view, which costs a table per frame to read: only with
-- enough volumes for it to pay off.
local cullMinVolumes = 4;
hook.Add("PreDrawTranslucentRenderables", "wl_volumes_draw", function(depth, skybox)
    if depth or skybox then return; end
    if #boxes == 0 then
        -- Let go of the removed volumes' records.
        if drawCount > 0 then drawOrder, drawCount = {}, 0; end
        return;
    end

    local eye, forward = EyePos(), EyeAngles():Forward();
    local ex, ey, ez = eye.x, eye.y, eye.z;
    local fx, fy, fz = forward.x, forward.y, forward.z;
    local cull = #boxes >= cullMinVolumes;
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
    batching, lightMode, passTime = true, 0, CurTime();
    for i = 1, drawCount do
        local bx = drawOrder[i].box;
        if not (viewHidden and viewWater == bx.moduleId) then drawVolume(bx); end
    end

    settleFaceState();
    batching = false;
end);

-- The first volume around the point, and how deep the point is below the top of its box.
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

concommand.Add("waterleveler_client_status", function()
    print("[waterleveler] map: " .. game.GetMap());
    if not waterlevelercore then return print("[waterleveler] client module not loaded (gmcl_waterlevelercore missing or failed): the client's water queries do not see volumes"); end
    print("[waterleveler] " .. waterlevelercore.HookStatus());
    print(("[waterleveler] volumes: %d (script knows %d) | engine brushes: %d"):format(waterlevelercore.VolumeCount(), #boxes, waterlevelercore.BrushCount()));
    for i, b in ipairs(boxes) do
        local lo, hi = WLWater.Bounds(b);
        print(("[waterleveler] volume #%d %s .. %s (%s) depth %.0f"):format(i, lo, hi, b.liquid, hi.z - lo.z));
    end

    print("[waterleveler] " .. describe());
end);

-- Fully submerged (water level 3): the water screen warp. It is drawn here, by this script
-- (the engine does not draw one for these volumes); the tool can turn it off.
local warpEnabled = CreateClientConVar("waterleveler_underwater_warp", "1", true, false, "0 removes the underwater screen warp", 0, 1):GetBool();
cvars.AddChangeCallback("waterleveler_underwater_warp", function(_, _, new) warpEnabled = tobool(new); end, "wl_volumes_warp");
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
-- The overlay a map's water asks for, with its own strength. Most water materials name none: they
-- get the one the game's water has.
local warps = {};
local function warpFor(name)
    local warp = warps[name];
    if warp then return warp; end
    local own = Material(name);
    local below = Material(own:GetString("$bottommaterial") or "");
    warp = Material(below:GetString("$underwateroverlay") or own:GetString("$underwateroverlay") or "effects/water_warp01");
    if warp:IsError() then warp = Material("effects/water_warp01"); end
    warps[name] = warp;
    return warp;
end

hook.Add("RenderScreenspaceEffects", "wl_volumes_overlay", function()
    local ply = LocalPlayer();
    if not (warpEnabled and ply:WaterLevel() >= 3 and ply:Alive()) then return; end
    local i = volumeAt(ply:EyePos());
    if not i then return; end
    render.UpdateScreenEffectTexture();
    render.SetMaterial(warpFor(boxes[i].material or ""));
    render.DrawScreenQuad(true);
end);
