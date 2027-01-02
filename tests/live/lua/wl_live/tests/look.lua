-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The look of the water from outside: its options, by what the tool previews, and what is seen through and in it.
local live = WLLive;
local plain = {
    fogStart = 30000, -- no fog
    fogEnd = 32000,
    rippleSpeed = 0
};

-- The ground below live.Air, which is flat and empty.
local function ground()
    return util.TraceLine({
        start = live.Air,
        endpos = live.Air - Vector(0, 0, 4000),
        mask = MASK_SOLID_BRUSHONLY
    }).HitPos;
end

local function giveTool()
    local ply = live.Player();
    ply:Give("gmod_tool");
    ply:SelectWeapon("gmod_tool");
end

local function set(values)
    for name, value in pairs(values) do
        live.Set("waterleveler_" .. name, tostring(value));
    end
end

-- Has the tool preview a pool of 400x400x60 on the ground, before the eye and with white stripes on its bottom.
local function pool(values)
    live.Set("gmod_toolmode", "waterleveler");
    set({
        material = WLWater.DefaultMaterial("water"),
        shape = "box",
        pitch = 0,
        size_x = 400,
        size_y = 400,
        size_z = 60,
        look = 1,
        ripple_speed = 0
    });

    set(values or {});
    local at = ground();
    live.Look(at + Vector(-380, 0, 200), at);
    live.Draw(function()
        for i = -9, 9 do
            live.Quad(at + Vector(i * 20, 0, 1), Vector(5, 0, 0), Vector(0, 200, 0), color_white);
            live.Quad(at + Vector(300, i * 20, 160), Vector(0, 5, 0), Vector(0, 0, 80), color_white);
        end
    end);

    live.Wait(150); -- the tool gun is drawn
    return at, live.Grid(at + Vector(0, 0, 60), Vector(120, 0, 0), Vector(0, 120, 0), 20, 20);
end

-- What the options of the tool change, each with the others the same.
live.Client("render.look", "gm_flatgrass", {"WLWater.SetPreview", "hook PreRender", "WLWater.LookSupport"}, giveTool, function()
    local _, points = pool();
    local function see(values)
        set(values);
        live.Wait(5);
        return live.Colors(points);
    end

    local function effect(name, channel, low, high, tolerance)
        local one = live.Mean(see({
            [name] = low
        }))[channel];

        live.Effect("waterleveler_" .. name, live.Mean(see({
            [name] = high
        }))[channel], one, tolerance);
    end

    set({
        fog_end = 200
    });

    for channel, letter in ipairs({"r", "g", "b"}) do
        effect("fog_" .. letter, channel, 0, 255, 0.1);
    end

    set({
        fog_r = 0
    });

    effect("fog_end", 1, 150, 1000, 0.05);
    effect("fog_start", 1, 0, 850, 0.05);
    set({
        fog_end = 32000,
        fog_start = 30000
    });

    for channel, letter in ipairs({"r", "g", "b"}) do
        effect("reflect_" .. letter, channel, 255, 0, 0.02);
        set({
            ["reflect_" .. letter] = 255
        });
    end

    -- How far the picture is from that with nothing bent.
    local function bent(name, values)
        local straight, found = see({
            [name] = 0
        }), {};

        for i, value in ipairs(values) do
            found[i] = live.Apart(see({
                [name] = value
            }), straight);
        end

        live.Effect("waterleveler_" .. name, found[1], 0, 0.005);
        live.Above(name .. ": more bends it more", found[2], found[1]);
        set({
            [name] = -1
        });
    end

    bent("refract_amount", {0.5, 4});
    bent("reflect_amount", {1, 3});
    live.Effect("waterleveler_look", live.Apart(see({
        look = 0
    }), see({
        look = 1
    })), 0, 0.005);

    live.Picture("look");
end);

-- The ripples: smaller ones change more from one pixel to the next, and twice the speed moves them twice as far.
live.Client("render.ripples", "gm_flatgrass", {}, giveTool, function()
    local at, points = pool({
        fog_start = 30000,
        fog_end = 32000,
        refract_amount = 1
    });

    local speeds = {};
    for i, speed in ipairs({1, 2, 0, 1}) do
        set({
            ripple_speed = speed
        });

        live.Wait(5);
        local sum, time = 0, 0;
        for _ = 1, 20 do
            local before, began = live.Colors(points), CurTime();
            local after = live.Colors(points);
            sum, time = sum + live.Apart(before, after), time + CurTime() - began;
            live.Wait(3);
        end

        speeds[i] = sum / time;
    end

    live.Below("speed 0 stands still", speeds[3], speeds[1] * 0.02); -- the shader never gets quite 0
    live.Near("twice the speed", speeds[2] / speeds[1], 2, 0.6);
    live.Near("speed 1 again", speeds[4] / speeds[1], 1, 0.35);
    live.Effect("waterleveler_ripple_speed", speeds[2], speeds[1], speeds[1] * 0.3);
    -- One edge between black and white, from above: how far it is bent in every column of the screen. Larger
    -- ripples bend it as far, but more slowly from one column to the next.
    live.Look(at + Vector(0, 0, 360), at);
    live.Draw(function()
        live.Quad(at + Vector(100, 0, 1), Vector(100, 0, 0), Vector(0, 200, 0), color_white);
        live.Quad(at + Vector(-100, 0, 1), Vector(100, 0, 0), Vector(0, 200, 0), color_black);
    end);

    set({
        material = "nature/water_canals03", -- all its ripples have the size that is set
        refract_amount = 3,
        ripple_speed = 0
    });

    local columns, reach = 200, 40;
    local pixels = {};
    for x = 1, columns do
        for y = -reach, reach do
            pixels[#pixels + 1] = {
                x = ScrW() / 2 + x * 2 - columns,
                y = ScrH() / 2 + y
            };
        end
    end

    local rough = {};
    for _, size in ipairs({1, 3, 9}) do
        set({
            ripple_size = size
        });

        live.Wait(5);
        local change, far = 0, 0;
        for _ = 1, 5 do
            local colors, light, mean = live.Colors(pixels), {}, 0;
            for x = 1, columns do
                light[x] = 0;
                for y = 1, reach * 2 + 1 do
                    light[x] = light[x] + colors[(x - 1) * (reach * 2 + 1) + y].y;
                end

                mean = mean + light[x] / columns;
            end

            for x = 1, columns do
                change = change + math.abs(light[x] - (light[x - 1] or light[x]));
                far = far + math.abs(light[x] - mean);
            end

            live.Wait(7); -- this normal map has several frames
        end

        rough[#rough + 1] = change / far;
    end

    live.Above("ripples of size 1 are rougher than of 3", rough[1], rough[2] * 1.2);
    live.Above("and those of 3 than of 9", rough[2], rough[3] * 1.2);
    live.Effect("waterleveler_ripple_size", rough[1], rough[3], rough[3] * 0.5);
end);

-- What is previewed is what one gets: the same pixels, for a box and for a shape that is not level.
live.Client("render.preview", "gm_flatgrass", {"WLWater.SetPreview", "hook PreRender", "WLWater.Placement"}, giveTool, function()
    pool({
        refract_amount = 0 -- the ripples of a side are not at the same place
    });

    local points = live.Pixels(16);
    for name, values in pairs({
        box = {
            pitch = 0
        },
        tilted = {
            shape = "diamond",
            pitch = 20,
            size_z = 150
        }
    }) do
        set(values);
        live.Set("gmod_toolmode", "weld");
        live.Wait(10);
        local nothing = live.Colors(points);
        live.Set("gmod_toolmode", "waterleveler");
        live.Wait(40); -- the server hears of the options
        local preview = live.Colors(points);
        live.Picture("preview-" .. name);
        net.Start("wl_live_click");
        net.SendToServer();
        live.Wait(40);
        live.Set("gmod_toolmode", "weld");
        live.Wait(60);
        local placed = live.Colors(points);
        live.Picture("placed-" .. name);
        live.Above(name .. ": there is a preview", live.Apart(preview, nothing), 0.01);
        live.Below(name .. ": what was placed is another", live.Apart(preview, placed), 0.002);
        RunConsoleCommand("gmod_cleanup");
        live.Wait(40);
        live.Below(name .. ": left after the cleanup", live.Apart(live.Colors(points), nothing), 0.004);
    end
end);

-- Every material the tool lists is there, is drawn, and is not black.
live.Client("render.materials", "gm_flatgrass", {"WLWater.PinnedMaterials", "WLWater.DefaultMaterial"}, giveTool, function()
    local at, points = pool({
        look = 0
    });

    -- The surface of the darkest ones is black by their own color: then their side is not.
    table.Add(points, live.Grid(at + Vector(-200, 0, 30), Vector(0, 0, 20), Vector(0, 120, 0), 10, 20));
    live.Set("gmod_toolmode", "weld");
    live.Wait(5);
    local nothing = live.Colors(points);
    local function see(name)
        set({
            material = name or ""
        });

        live.Wait(4);
        local colors, purple = live.Colors(points), 0;
        for _, color in ipairs(colors) do
            if math.min(color.x, color.z) - color.y > 0.3 then purple = purple + 1; end
        end
        return live.Apart(colors, nothing), live.Mean(colors):Length(), purple / #colors;
    end

    local stripes = live.Draw(function()
        render.SetMaterial(Material("wl_live/missing"));
        render.DrawQuadEasy(at + Vector(0, 0, 60), Vector(0, 0, 1), 400, 400, color_white, 0);
    end);

    local _, _, missing = see();
    live.Above("one that is missing: purple", missing, 0.2);
    live.Draw(stripes);
    live.Set("gmod_toolmode", "waterleveler");
    local count = 0;
    for _, game in ipairs(WLWater.MaterialGames) do
        for _, liquid in ipairs({"water", "slime"}) do
            ---@type any
            local names = game[liquid] or {};
            for _, name in ipairs(names) do
                if file.Exists("materials/" .. name .. ".vmt", "GAME") then
                    count = count + 1;
                    local apart, light, purple = see(name);
                    live.Above(name .. ": can be seen", apart, 0.01);
                    live.Above(name .. ": light", light, 0.03);
                    live.Below(name .. ": purple", purple, 0.05);
                end
            end
        end
    end

    live.Above("materials", count, 20);
end);

-- A red board above the water is seen in it where a mirror would have it.
local function shallow(look)
    return function()
        live.Player();
        live.Box(live.Air - Vector(300, 300, 50), live.Air + Vector(300, 300, 0), {
            material = WLWater.DefaultMaterial("water"),
            look = look
        });
    end;
end

local function mirror(name, black)
    live.tests[name].client = function()
        local board, u, v = live.Air + Vector(150, 20, 60), Vector(0, 50, 0), Vector(0, 0, 25);
        live.Look(live.Air + Vector(-250, 0, 90), live.Air + Vector(50, 0, 0));
        live.Draw(function() live.Quad(board, u, v, Color(255, 0, 0)); end);
        live.Wait(20);
        local eye = EyePos();
        -- Where the line from the eye to the board's image goes through the surface.
        local function seen(side, height)
            local image = board + u * side + v * height;
            image.z = 2 * live.Air.z - image.z;
            return LerpVector((eye.z - live.Air.z) / (eye.z - image.z), eye, image);
        end

        local function red(places)
            local sum = 0;
            for _, color in ipairs(live.Colors(places)) do
                sum = sum + color.x - (color.y + color.z) / 2;
            end
            return sum / #places;
        end

        local around = red({seen(-1.3, 0), seen(1.3, 0), seen(0, -1.5), seen(0, 1.5)});
        local corners = {};
        for _, side in ipairs({-0.8, 0.8}) do
            for _, height in ipairs({-0.7, 0.7}) do
                corners[#corners + 1] = seen(side, height);
            end
        end

        live.Picture(name);
        live.Near("the board itself", red({board}), 1, 0.05);
        if black then
            live.Near("no image", red(corners), around, 0.02);
            return;
        end

        for i, corner in ipairs(corners) do
            live.Above("corner " .. i .. " of the image", red({corner}) - around, 0.1);
        end
    end;
end

live.Client("render.mirror", "gm_flatgrass", {}, shallow({
    fogColor = Color(0, 0, 60),
    fogEnd = 20,
    reflectAmount = 0,
    rippleSpeed = 0
}));

mirror("render.mirror", false);
live.Client("render.nomirror", "gm_flatgrass", {}, shallow({
    fogColor = Color(0, 0, 60),
    fogEnd = 20,
    reflectColor = color_black,
    reflectAmount = 0,
    rippleSpeed = 0
}));

mirror("render.nomirror", true);
-- Cubes behind, in and before the water: the nearest one wins, and water hides none.
local cubes = {
    {
        at = Vector(200, 80, 60),
        color = Color(0, 255, 0)
    },
    {
        at = Vector(0, 25, 15),
        color = Color(0, 0, 255)
    },
    {
        at = Vector(-150, -18, -15),
        color = Color(255, 0, 0)
    }
};

live.Client("render.hidden", "gm_flatgrass", {"waterleveler_debug_dx12_props"}, function()
    live.Player();
    live.Box(live.Air - Vector(80, 120, 80), live.Air + Vector(80, 120, 80), {
        material = WLWater.DefaultMaterial("water"),
        look = plain
    });

    for _, cube in ipairs(cubes) do
        local prop = live.Prop(live.Air + cube.at, Angle(), "models/hunter/blocks/cube1x1x1.mdl");
        prop:GetPhysicsObject():EnableMotion(false);
        prop:SetMaterial("models/debug/debugwhite");
        prop:SetColor(cube.color);
    end
end, function()
    -- 1 if there is nothing of another color.
    local function pure(color, channel)
        return color[channel] / math.max(color.x + color.y + color.z, 0.01);
    end

    local eye = live.Air + Vector(-400, 0, 0);
    live.Look(eye, live.Air);
    local function see(name)
        live.Wait(20);
        -- Where only one of them is, and where two are behind each other.
        local colors = live.Colors({live.Air + Vector(176, 95, 75), live.Air + Vector(-24, 35, 30), live.Air + Vector(-174, -30, -30), live.Air + Vector(-174, 2, 4)});
        live.Picture("hidden-" .. name);
        return pure(colors[1], 2), pure(colors[2], 3), pure(colors[3], 1), pure(colors[4], 1);
    end

    local behind, inside, front, over = see("normal");
    live.Above("behind: green", behind, 0.6);
    live.Above("inside: blue", inside, 0.6);
    live.Above("in front: red", front, 0.9);
    live.Above("in front of both: red", over, 0.9);
    live.Set("waterleveler_debug_dx12_props", "0");
    local without = see("depth");
    if render.GetDXLevel() >= 120 then
        live.Effect("waterleveler_debug_dx12_props", behind, without, 0.2);
    else
        live.Near("no matter here", without, behind, 0.02);
    end
end);

-- A red and a blue volume on a diagonal, from its ends and from beside it: the nearer one covers the other, and
-- nothing flickers.
live.Client("render.volumes", "gm_flatgrass", {"hook PreDrawTranslucentRenderables", "hook PostDrawTranslucentRenderables"}, function()
    live.Player();
    for side, color in pairs({
        [-1] = Color(255, 0, 0),
        [1] = Color(0, 0, 255)
    }) do
        local middle = live.Air + Vector(70, 70, 0) * side;
        live.Box(middle - Vector(60, 60, 60), middle + Vector(60, 60, 60), {
            material = WLWater.DefaultMaterial("water"),
            look = {
                fogColor = color,
                fogEnd = 200,
                rippleSpeed = 0
            }
        });
    end
end, function()
    live.Draw(function() live.Quad(live.Air - Vector(0, 0, 65), Vector(400, 0, 0), Vector(0, 400, 0), Color(128, 128, 128)); end);
    local over = {};
    for name, view in pairs({
        red = Vector(-1, -1, 0),
        blue = Vector(1, 1, 0),
        left = Vector(-1, 1, 0),
        right = Vector(1, -1, 0)
    }) do
        live.Look(live.Air + view * 280 + Vector(0, 0, 130), live.Air);
        -- On a side of each volume that is seen; and where the nearer one is before the other.
        local red, blue = live.Air + Vector(-70 + view.x * 60, -70, -20), live.Air + Vector(70 + view.x * 60, 70, -20);
        local points = {red, blue};
        if view.x == view.y then points = {view.x < 0 and red or blue, live.Air + view * 129 + Vector(0, 0, 40)}; end
        local first, most = live.Colors(points), 0;
        for _ = 1, 10 do
            most = math.max(most, live.Apart(live.Colors(points), first));
        end

        live.Picture("volumes-" .. name);
        live.Below(name .. ": flickers", most, 0.01);
        local a, b = first[1].x - first[1].z, first[2].x - first[2].z;
        live.Above(name .. ": its own color", name == "blue" and -a or a, 0.3);
        if view.x == view.y then
            over[name] = b;
            live.Above(name .. ": the other one is seen through it", math.abs(a) - math.abs(b), 0.1);
        else
            live.Below(name .. ": the other's", b, -0.3);
        end
    end

    live.Above("the nearer one is over the other", over.red - over.blue, 0.2);
end);

-- The debug views, on a volume that is not drawn itself, half behind a wall.
live.Client("render.debug", "gm_flatgrass", {"waterleveler_debug_fill", "waterleveler_debug_outline", "WLWater.DebugColor"}, function()
    live.Player();
    live.Box(live.Air - Vector(60, 100, 60), live.Air + Vector(60, 100, 60), {
        material = ""
    });
end, function()
    live.Look(live.Air - Vector(350, 0, 0), live.Air);
    live.Draw(function() live.Quad(live.Air + Vector(-150, 100, 0), Vector(0, 100, 0), Vector(0, 0, 150), Color(200, 200, 200)); end);
    live.Wait(10);
    local middle = {live.Air + Vector(-60, -50, 0)};
    -- Across the nearer upper edge, before and behind the wall.
    local open, hidden = {}, {};
    for side, list in pairs({
        [-50] = open,
        [50] = hidden
    }) do
        for k = -4, 4 do
            local at = (live.Air + Vector(-60, side, 60)):ToScreen();
            list[#list + 1] = {
                x = at.x,
                y = at.y + k
            };
        end
    end

    local function see(list, other)
        local colors, most = live.Colors(list), 0;
        for i, color in ipairs(colors) do
            most = math.max(most, other and live.Apart({color}, {other[i]}) or 0);
        end
        return colors, most;
    end

    local bare, bareOpen, bareHidden = see(middle), see(open), see(hidden);
    live.Set("waterleveler_debug_fill", "1");
    live.Wait(3);
    local filled = see(middle);
    live.Effect("waterleveler_debug_fill", filled[1].z, bare[1].z, 0.1);
    live.Above("fill: blue", filled[1].z - filled[1].x, 0.2);
    live.Set("waterleveler_debug_fill", "0");
    local seen = {};
    for mode = 0, 3 do
        live.Set("waterleveler_debug_outline", tostring(mode));
        live.Wait(3);
        seen[mode] = {
            open = select(2, see(open, bareOpen)),
            hidden = select(2, see(hidden, bareHidden))
        };

        live.Picture("outline-" .. mode);
    end

    live.Below("no outline", math.max(seen[0].open, seen[0].hidden), 0.02);
    for mode = 1, 3 do
        live.Above("outline " .. mode .. ": seen", seen[mode].open, 0.1);
    end

    live.Above("always visible: behind the wall too", seen[1].hidden, 0.1);
    live.Below("fades: less behind the wall", seen[2].hidden, seen[1].hidden * 0.8);
    live.Above("fades: but still seen", seen[2].hidden, 0.02);
    live.Below("hidden when blocked", seen[3].hidden, 0.02);
    live.Effect("waterleveler_debug_outline", seen[1].open, seen[0].open, 0.1);
end);

-- From inside: the fog by distance, and close to a side where nearly all of what one sees is outside. And the flecks.
local half = 250;
local function around(look)
    return function()
        live.Player();
        live.Box(live.Air - Vector(half, half, half), live.Air + Vector(half, half, half), {
            material = WLWater.DefaultMaterial("water"),
            look = look
        });
    end;
end

local function wall(away, color)
    live.Draw(function() live.Quad(EyePos() + Vector(away, 0, 0), Vector(0, away * 2, 0), Vector(0, 0, away * 2), color); end);
    live.Wait(3);
end

live.Client("render.depth", "gm_flatgrass", {}, around({
    fogColor = Color(255, 0, 0),
    fogStart = 50,
    fogEnd = 450,
    rippleSpeed = 0
}), function()
    live.Set("waterleveler_underwater_warp", "0");
    live.Set("waterleveler_underwater_flecks", "0");
    local function green(away)
        wall(away, color_white);
        local color = live.Mean(live.Colors({
            {
                x = ScrW() / 2,
                y = ScrH() / 2
            }
        }));

        live.Above(away .. ": red", color.x, 0.95);
        live.Near(away .. ": as much blue as green", color.z, color.y, 0.01);
        return color.y;
    end

    live.Look(live.Air - Vector(half - 20, 0, 0), live.Air);
    live.Wait(60);
    live.Equal("in water", LocalPlayer():WaterLevel(), 3);
    live.Above("none before the start", green(45), 0.97);
    local before = 1;
    for _, away in ipairs({150, 250, 350}) do
        local now = green(away);
        -- The shader mixes by the square of the distance, and the screen's values are not linear.
        live.Near(away .. ": what is left", now ^ 2.2, 1 - ((away - 50) / 400) ^ 2, 0.04);
        live.Below(away .. ": less than nearer", now, before - 0.01);
        before = now;
    end

    live.Below("all after the end", green(460), 0.05);
    live.Look(live.Air + Vector(half - 2, 0, 0), live.Air + Vector(half, 0, 0)); -- the view starts beyond it
    live.Above("close to the side: outside", green(900), 0.9);
    live.Look(live.Air + Vector(half + 20, 0, 0), live.Air + Vector(half + 100, 0, 0));
    live.Wait(30);
    live.Above("outside of it", green(900), 0.97);
end);

live.Client("render.flecks", "gm_flatgrass", {"waterleveler_underwater_flecks"}, around(plain), function()
    live.Set("waterleveler_underwater_warp", "0");
    live.Set("waterleveler_water_fog", "0");
    local points = live.Pixels(4);
    local function count(mode)
        live.Set("waterleveler_underwater_flecks", tostring(mode));
        live.Wait(350); -- those that are there fade
        local sum = 0;
        for _ = 1, 4 do
            local colors = live.Colors(points);
            local even = colors[1];
            for _, color in ipairs(colors) do
                if math.abs(color.x - even.x) + math.abs(color.y - even.y) + math.abs(color.z - even.z) > 0.03 then sum = sum + 1; end
            end

            live.Wait(25);
        end
        return sum;
    end

    local found = {};
    for place, at in pairs({
        inside = -100,
        side = half - 12
    }) do
        live.Look(live.Air + Vector(at, 0, 0), live.Air + Vector(at + 50, 0, 0));
        wall(240, Color(20, 20, 20));
        live.Wait(60);
        found[place] = {};
        for mode = 0, 2 do
            found[place][mode] = count(mode);
            live.Picture(("flecks-%s-%d"):format(place, mode));
        end
    end

    live.Equal("none: in water", found.inside[0], 0);
    live.Equal("none: at the side", found.side[0], 0);
    live.Above("the game's: in water", found.inside[1], 20);
    live.Above("the game's: outside too", found.side[1], 20);
    live.Above("only in water: in water", found.inside[2], 20);
    live.Below("only in water: not outside", found.side[2], found.side[1] * 0.3);
    live.Effect("waterleveler_underwater_flecks", found.inside[1], found.inside[0], 20);
end);

-- A volume that was turned with its parent looks as one that was made that way: the face on top is its surface.
if SERVER then util.AddNetworkString("wl_live_tipped"); end
local tippedSize = Vector(100, 80, 40);
local tippedLook = {
    fogColor = Color(20, 120, 60),
    fogStart = 0,
    fogEnd = 300,
    refractAmount = 0,
    rippleSpeed = 0
};

live.Client("render.tipped", "gm_flatgrass", {}, function()
    local at, last = ground() + Vector(0, 0, 100), {};
    net.Receive("wl_live_tipped", function()
        local turn, turned = Angle(0, 0, net.ReadFloat()), net.ReadBool();
        for _, entity in ipairs(last) do
            entity:Remove();
        end

        local opts = {
            material = WLWater.DefaultMaterial("water"),
            look = tippedLook
        };

        if turned then
            local parent = live.Prop(at - Vector(0, 0, 90), nil, "models/props_junk/popcan01a.mdl");
            -- Not SetNoDraw: the client would not hear where it is.
            parent:SetRenderMode(RENDERMODE_TRANSALPHA);
            parent:SetColor(Color(255, 255, 255, 0));
            parent:GetPhysicsObject():EnableMotion(false);
            opts.parent, last = parent, {parent};
            live.Box(at - tippedSize, at + tippedSize, opts);
            -- Around the middle of the volume.
            local offset = Vector(0, 0, 90);
            offset:Rotate(turn);
            timer.Simple(0.2, function()
                parent:SetPos(at - offset);
                parent:SetAngles(turn);
            end);
        else
            local points = {};
            for i, p in ipairs(WLWater.Corners(-tippedSize, tippedSize)) do
                p:Rotate(turn);
                points[i] = at + p;
            end

            last = {live.Made(WLWater.SpawnHull(nil, points, opts))};
        end
    end);

    live.Player();
end, function()
    local at = ground() + Vector(0, 0, 100);
    live.Look(at + Vector(-260, 30, 170), at);
    live.Draw(function()
        for i = -9, 9 do
            live.Quad(at + Vector(i * 20, 0, -99), Vector(5, 0, 0), Vector(0, 200, 0), color_white);
            live.Quad(at + Vector(300, i * 20, 60), Vector(0, 5, 0), Vector(0, 0, 80), color_white);
        end
    end);

    live.Wait(60);
    local points = live.Pixels(16);
    local nothing = live.Colors(points);
    for _, turn in ipairs({90, 180, 50, -90}) do
        local seen = {};
        for i, turned in ipairs({true, false}) do
            net.Start("wl_live_tipped");
            net.WriteFloat(turn);
            net.WriteBool(turned);
            net.SendToServer();
            live.Wait(60);
            seen[i] = live.Colors(points);
            live.Picture(("tipped-%d-%s"):format(turn, turned and "turned" or "made"));
        end

        live.Above(turn .. ": there is water", live.Apart(seen[2], nothing), 0.01);
        live.Below(turn .. ": turned, not made that way", live.Apart(seen[1], seen[2]), 0.003);
    end
end);

-- The ring of a splash is for the surface only. On the walls, also slanted ones, a crowbar splashes without it.
if SERVER then util.AddNetworkString("wl_live_wall"); end
live.Client("render.walls", "gm_flatgrass", {}, function()
    local size, last = Vector(100, 80, 60), nil;
    net.Receive("wl_live_wall", function()
        local turn, shift, down = Angle(net.ReadFloat(), 0, 0), net.ReadFloat(), net.ReadBool();
        if last then last:Remove(); end
        local ply, at = live.Player(), live.Air;
        ply:SetMoveType(MOVETYPE_NOCLIP);
        last = live.Prop(at, nil, "models/props_junk/popcan01a.mdl");
        last:GetPhysicsObject():EnableMotion(false);
        live.Box(at - size, at + size, {
            parent = last
        });

        local parent = last;
        timer.Simple(0.1, function()
            parent:SetAngles(turn);
            timer.Simple(0.3, function()
                local way = down and Vector(0, 0, -1) or Vector(1, 0, 0);
                local middle = at + Vector(0, shift, shift);
                local hit = util.TraceLine({
                    start = middle - way * 300,
                    endpos = middle,
                    mask = MASK_WATER
                });

                live.Move(ply, hit.HitPos - way * 50 - ply:GetViewOffset(), way:Angle());
            end);
        end);
    end);

    live.Player();
end, function()
    local points = live.Pixels(16);
    local function swing(turn, shift, down)
        net.Start("wl_live_wall");
        net.WriteFloat(turn);
        net.WriteFloat(shift);
        net.WriteBool(down);
        net.SendToServer();
        live.Wait(60);
        local before = live.Colors(points);
        hook.Add("CreateMove", "wl_live_wall", function(cmd) cmd:AddKey(IN_ATTACK); end);
        live.Wait(4);
        hook.Remove("CreateMove", "wl_live_wall");
        live.Wait(14);
        local change = live.Apart(live.Colors(points), before);
        live.Picture(("wall-%d-%d%s"):format(turn, shift, down and "-top" or ""));
        live.Wait(40);
        return change;
    end

    live.Above("on the surface there is a ring", swing(0, 10, true), 0.05);
    for _, turn in ipairs({0, 25, -60, 40, 155}) do
        for _, shift in ipairs({4.3, 10}) do
            local change = swing(turn, shift, false);
            live.Above(("%d, %g: a splash"):format(turn, shift), change, 0.002);
            live.Below(("%d, %g: without a ring"):format(turn, shift), change, 0.03);
        end
    end
end);
