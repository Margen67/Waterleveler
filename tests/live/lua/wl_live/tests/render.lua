-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- What the screen shows, measured on a board of stripes: straight lines tell exactly how far the picture is bent.
local live = WLLive;
-- Ahead of the eye, and over everything it sees.
local distance, spacing, width = 90, 20, 10;
local rows = 12;
local function quad(eye, x, y1, z1, y2, z2, color)
    render.DrawQuad(eye + Vector(x, y2, z2), eye + Vector(x, y1, z2), eye + Vector(x, y1, z1), eye + Vector(x, y2, z1), color);
end

local function drawBoard(depth, skybox)
    if depth or skybox then return; end
    local eye = EyePos();
    -- Without depth the water behind it is drawn over it, and bends it too.
    render.OverrideDepthEnable(true, true);
    render.SetColorMaterial();
    quad(eye, distance, -400, -300, 400, 300, color_white);
    for y = -400, 400, spacing do
        quad(eye, distance - 0.2, y - width / 2, -300, y + width / 2, 300, color_black);
    end

    render.OverrideDepthEnable(false, false);
end

local wanted, picture, found;
-- Before the HUD, which would be in the way, and after the view with its warp.
local function read()
    if picture then
        file.Write("wl_live/" .. picture .. ".png", render.Capture({
            format = "png",
            alpha = false,
            x = 0,
            y = 0,
            w = ScrW(),
            h = ScrH()
        }));

        picture = nil;
    end

    if not wanted then return; end
    wanted, found = false, {};
    render.CapturePixels();
    for row = 1, rows do
        local values, low, high = {}, 255, 0;
        local y = math.floor(ScrH() * row / (rows + 1));
        for x = 0, ScrW() - 1 do
            local r, g, b = render.ReadPixel(x, y);
            local value = (r + g + b) / 3;
            values[x], low, high = value, math.min(low, value), math.max(high, value);
        end

        local edges, middle = {}, (low + high) / 2;
        for x = 1, ScrW() - 1 do
            local a, b = values[x - 1], values[x];
            -- From white to black, to a part of a pixel.
            if a >= middle and b < middle then edges[#edges + 1] = x - 1 + (a - middle) / (a - b); end
        end

        found[row] = edges;
    end
end

local function measure()
    wanted, found = true, nil;
    while not found do
        live.Wait();
    end
    return found;
end

-- The root mean square of how far the edges are from where they are in `other`; and how many were compared. A
-- bent edge at the border of the screen can come or go: such rows are left out.
local function difference(edges, other)
    local sum, count = 0, 0;
    for row = 1, rows do
        for i, x in ipairs(#edges[row] == #other[row] and edges[row] or {}) do
            sum, count = sum + (x - other[row][i]) ^ 2, count + 1;
        end
    end
    return math.sqrt(sum / math.max(count, 1)), count;
end

local dry, wet = live.Air + Vector(0, 2000, 0), live.Air;
if SERVER then
    util.AddNetworkString("wl_live_move");
    net.Receive("wl_live_move", function() live.Move(live.Player(), net.ReadBool() and wet or dry, Angle()); end);
end

live.Client("render.warp", "gm_flatgrass", {"waterleveler_underwater_warp"}, function()
    live.Box(wet - Vector(500, 500, 500), wet + Vector(500, 500, 500), {
        material = WLWater.DefaultMaterial("water")
    });
end, function()
    live.Set("waterleveler_underwater_flecks", "0"); -- they drift before the stripes
    hook.Add("PostDrawOpaqueRenderables", "wl_live", drawBoard);
    hook.Add("HUDPaintBackground", "wl_live", read);
    local function look(name, water, warp)
        live.Set("waterleveler_underwater_warp", warp);
        net.Start("wl_live_move");
        net.WriteBool(water);
        net.SendToServer();
        live.Wait(70);
        live.Equal(name .. ": in water", LocalPlayer():WaterLevel(), water and 3 or 0);
        local first = measure();
        live.Wait(20);
        local second = measure();
        picture = "warp-" .. name;
        live.Wait(2);
        return first, second;
    end

    local straight, still = look("dry", false, "1");
    local enough = #straight[1] * rows / 2;
    live.Above("stripes", #straight[1], 8);
    live.Below("dry: moves", difference(straight, still), 0.1);
    local bent = {};
    for i, warp in ipairs({"1", "0", "1"}) do
        local name = ("wet %d, warp %s"):format(i, warp);
        local first, second = look(name, true, warp);
        local amount, count = difference(first, straight);
        local moved = difference(second, first);
        bent[i] = amount;
        live.Above(name .. ": edges compared", count, enough);
        if warp == "1" then
            live.Above(name .. ": bent, pixels", amount, 0.7);
            live.Above(name .. ": moves, pixels", moved, 0.7);
        else
            live.Below(name .. ": bent, pixels", amount, 0.1);
            live.Below(name .. ": moves, pixels", moved, 0.1);
        end
    end

    live.Effect("waterleveler_underwater_warp", bent[1], bent[2], 0.7);
    hook.Remove("PostDrawOpaqueRenderables", "wl_live");
    hook.Remove("HUDPaintBackground", "wl_live");
end);

-- Red fog, and a white board in the water or behind its side: the less green is left of it, the more fog is before it.
live.Client("render.fog", "gm_flatgrass", {"waterleveler_water_fog"}, function()
    live.Box(wet - Vector(200, 200, 200), wet + Vector(200, 200, 200), {
        material = WLWater.DefaultMaterial("water"),
        look = {
            fogColor = Color(255, 0, 0),
            fogStart = 0,
            fogEnd = 600
        }
    });
end, function()
    local board, green;
    hook.Add("PostDrawOpaqueRenderables", "wl_live", function(depth, skybox)
        if depth or skybox or not board then return; end
        render.OverrideDepthEnable(true, true);
        render.SetColorMaterial();
        quad(EyePos(), board, -4000, -4000, 4000, 4000, color_white);
        render.OverrideDepthEnable(false, false);
    end);

    hook.Add("HUDPaintBackground", "wl_live", function()
        read();
        if green ~= false then return; end
        render.CapturePixels();
        green = select(2, render.ReadPixel(ScrW() / 2, ScrH() / 2)) / 255;
    end);

    net.Start("wl_live_move");
    net.WriteBool(true);
    net.SendToServer();
    live.Wait(70);
    live.Equal("in water", LocalPlayer():WaterLevel(), 3);
    local seen = {};
    for i, mode in ipairs({2, 1, 0, 2}) do
        live.Set("waterleveler_water_fog", tostring(mode));
        seen[i] = {};
        for place, away in pairs({
            inside = 190,
            outside = 900
        }) do
            board = away;
            live.Wait(10);
            green = false;
            while not green do
                live.Wait();
            end

            seen[i][place] = green;
            picture = ("fog-%d-%s"):format(mode, place);
            live.Wait(2);
        end
    end

    hook.Remove("PostDrawOpaqueRenderables", "wl_live");
    hook.Remove("HUDPaintBackground", "wl_live");
    local enhanced, enabled, disabled, again = unpack(seen);
    live.Above("disabled: no fog inside", disabled.inside, 0.9);
    live.Above("disabled: none outside", disabled.outside, 0.9);
    live.Above("enabled: fog inside", disabled.inside - enabled.inside, 0.02);
    live.Below("enabled: outside it is all fog", enabled.outside, 0.1);
    live.Near("enhanced: as much inside", enhanced.inside, enabled.inside, 0.01);
    live.Above("enhanced: outside only the fog up to the side", enhanced.outside, 0.5);
    live.Near("enhanced again", again.outside, enhanced.outside, 0.03);
    live.Effect("waterleveler_water_fog", enhanced.outside, enabled.outside, 0.3);
end);
