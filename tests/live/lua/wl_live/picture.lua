-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- What the tests see: where the eye is, what is drawn for them, and the colors that come out.
local live = WLLive;
if SERVER then
    util.AddNetworkString("wl_live_look");
    util.AddNetworkString("wl_live_click");
    -- What a click with the tool gun does.
    net.Receive("wl_live_click", function()
        ---@type Weapon|{PrimaryAttack: fun(self: Weapon)}
        local tool = player.GetAll()[1]:GetActiveWeapon();
        tool:PrimaryAttack();
    end);

    net.Receive("wl_live_look", function()
        local ply = player.GetAll()[1];
        live.Move(ply, net.ReadVector() - ply:GetViewOffset(), net.ReadAngle());
    end);
    return;
end

local drawn, wanted, colors, picture;
--- Puts the eye there.
---@param eye Vector
---@param to Vector where it looks
function live.Look(eye, to)
    net.Start("wl_live_look");
    net.WriteVector(eye);
    net.WriteAngle((to - eye):Angle());
    net.SendToServer();
    for _ = 1, 200 do
        live.Wait();
        if LocalPlayer():EyePos():DistToSqr(eye) < 1 and LocalPlayer():GetVelocity():IsZero() then break; end
    end

    live.Near("the eye is off by", LocalPlayer():EyePos():Distance(eye), 0, 1);
    live.Wait(10);
end

--- Draws this with the opaque things of every view from now on, until the test is over. It writes depth, or the water
--- behind it is drawn over it. Returns what was drawn before.
---@param draw function?
---@return function?
function live.Draw(draw)
    local before = drawn;
    drawn = draw;
    return before;
end

--- A flat rectangle: its middle, two vectors from there to the middles of its edges, and its color. Seen from both sides.
function live.Quad(middle, u, v, color)
    render.SetColorMaterial();
    render.DrawQuad(middle - u - v, middle - u + v, middle + u + v, middle + u - v, color);
    render.DrawQuad(middle + u - v, middle + u + v, middle - u + v, middle - u - v, color);
end

hook.Add("PostDrawOpaqueRenderables", "wl_live_scene", function(depth, skybox)
    if depth or skybox or not drawn then return; end
    render.OverrideDepthEnable(true, true);
    drawn();
    render.OverrideDepthEnable(false, false);
end);

-- Before the HUD, which would be in the way, and after the view with its warp.
hook.Add("HUDPaintBackground", "wl_live_scene", function()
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
    colors = {};
    render.CapturePixels();
    for i, point in ipairs(wanted) do
        local at = point.ToScreen and point:ToScreen() or point;
        local x, y = math.floor(at.x), math.floor(at.y);
        if x < 0 or y < 0 or x >= ScrW() or y >= ScrH() then error(("point %d is off the screen: %d %d"):format(i, x, y)); end
        local r, g, b = render.ReadPixel(x, y);
        colors[i] = Vector(r, g, b) / 255;
    end

    wanted = nil;
end);

--- The colors (Vectors, 0 to 1) the next frame has at these places: positions in the world, or tables with the x and y of
--- a pixel.
---@param points table[]
---@return Vector[]
function live.Colors(points)
    wanted, colors = points, nil;
    for _ = 1, 20 do
        live.Wait();
        if colors then return colors; end
    end

    error("nothing was drawn");
end

--- Keeps what the next frame looks like, for a person.
function live.Picture(name)
    picture = name;
    live.Wait(2);
end

--- The mean of the colors.
---@param list Vector[]
---@return Vector
function live.Mean(list)
    local sum = Vector();
    for _, color in ipairs(list) do
        sum:Add(color);
    end
    return sum / #list;
end

--- How far apart two lists of colors are, on average (0 to 1).
function live.Apart(a, b)
    local sum = 0;
    for i, color in ipairs(a) do
        sum = sum + math.abs(color.x - b[i].x) + math.abs(color.y - b[i].y) + math.abs(color.z - b[i].z);
    end
    return sum / (3 * #a);
end

--- Places in a rectangle of the world, in rows: its middle, and two vectors to the middles of its edges.
function live.Grid(middle, u, v, across, along)
    local points = {};
    for i = 1, across do
        for k = 1, along do
            points[#points + 1] = middle + u * ((i - 0.5) * 2 / across - 1) + v * ((k - 0.5) * 2 / along - 1);
        end
    end
    return points;
end

--- Every `step`th pixel of the screen, from its left top.
function live.Pixels(step)
    local points = {};
    for y = step, ScrH() - step, step do
        for x = step, ScrW() - step, step do
            points[#points + 1] = {
                x = x,
                y = y
            };
        end
    end
    return points;
end
