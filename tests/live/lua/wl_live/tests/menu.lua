-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- "Use in water volume" on the material icons that another addon (such as Enhanced Spawnmenu) brings.
local live = WLLive;
live.Client("menu.material", "gm_flatgrass", {}, function() end, function()
    local menu;
    local function icon(text)
        return function()
            local panel = vgui.Create("DPanel");
            panel.OpenMenu = function()
                menu = DermaMenu();
                menu:AddOption(text, function() end);
                menu:Open();
            end;
            return panel;
        end;
    end

    local function options(kind, text)
        spawnmenu.AddContentType(kind, icon(text));
        local panel = spawnmenu.CreateContentIcon(kind, nil, {
            spawnname = "wl_live/material"
        });

        panel:OpenMenu();
        local found = {};
        for _, option in ipairs(menu:GetCanvas():GetChildren()) do
            found[#found + 1] = option.GetText and option:GetText() or nil;
        end

        menu:Remove();
        panel:Remove();
        return table.concat(found, "|");
    end

    live.Equal("a material", options("material", "Copy to clipboard"), "Copy to clipboard|Use in water volume");
    live.Equal("another one with the same name", options("material", "Copy to clipboard"), "Copy to clipboard|Use in water volume");
    live.Equal("something else", options("wl_live", "Copy to clipboard"), "Copy to clipboard");
end);

-- The context menu looks for what it is for on the client. A crate shows that it finds something at all.
live.Client("menu.context", "gm_flatgrass", {}, function()
    local size = Vector(40, 40, 40);
    live.Prop(live.Air - Vector(0, 300, 0)):GetPhysicsObject():EnableMotion(false);
    live.Box(live.Air - size, live.Air + size);
    local points = {};
    for i, p in ipairs(WLWater.ShapeHull("diamond", size * 2, 20, 30, 0) or {}) do
        points[i] = p + live.Air + Vector(0, 300, 0);
    end

    live.Made(WLWater.SpawnHull(nil, points));
    live.Wait(20);
end, function()
    for name, at in SortedPairs({
        ["a crate"] = live.Air - Vector(0, 300, 0),
        ["a box of water"] = live.Air,
        ["a turned hull"] = live.Air + Vector(0, 300, 0)
    }) do
        for _, far in ipairs({100, 5}) do
            local found = properties.GetHovered(at - Vector(far, 0, 0), Vector(1, 0, 0));
            if name ~= "a crate" or far == 100 then live.Equal(("%s from %d"):format(name, far), IsValid(found), name == "a crate"); end
        end
    end
end);
