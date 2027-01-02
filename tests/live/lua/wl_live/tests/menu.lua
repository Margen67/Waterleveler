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
