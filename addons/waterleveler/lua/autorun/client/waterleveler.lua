-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Client half of the addon:
--  * loads the client module (gmcl_waterlevelercore) when it is installed: it lets the
--    client's own water queries (swimming prediction, splashes, the underwater explosion
--    sound) see the volumes;
--  * adds "Use in water volume" to the right-click menu of material icons in the spawnmenu (the
--    stock menu and Extended Spawnmenu's), below "Copy to clipboard".
if util.IsBinaryModuleInstalled("waterlevelercore") then
    local ok, err = pcall(require, "waterlevelercore");
    if not ok then ErrorNoHalt("[waterleveler] ", err, "\n"); end
else
    -- The main menu lists errors under Problems. Its FireProblem is out of reach here.
    ErrorNoHalt("The Waterleveler client module is not installed, so water volumes do not look or feel right. Get it from https://github.com/Margen67/Waterleveler\n");
end

---@class Panel
---@field OpenMenu fun(...)
local wrapped = {}; -- content type functions, each with the one this file made of it
local function useWithWaterTool(spawnname)
    RunConsoleCommand("waterleveler_material", spawnname);
    spawnmenu.ActivateTool("waterleveler");
    surface.PlaySound("garrysmod/ui_click.wav");
end

-- The menu is built by the icon's own code (the stock one, Extended Spawnmenu's, the Material
-- tool's list), so it is caught while it is built: once its "Copy to clipboard" option is added
-- (named by a token, "#spawnmenu.menu.copy", or by the text), ours follows it.
local function isCopyOption(name)
    if not isstring(name) then return false; end
    return name:lower():find("clipboard", 1, true) ~= nil or language.GetPhrase(name):lower():find("clipboard", 1, true) ~= nil;
end

---@param build fun() builds and opens the menu
---@param spawnname fun(): string
local function withWaterOption(build, spawnname)
    local dermaMenu = DermaMenu;
    ---@param ... any
    ---@return DMenu
    DermaMenu = function(...)
        DermaMenu = dermaMenu;
        ---@type DMenu
        local menu = dermaMenu(...);
        local addOption = menu.AddOption;
        local copyOption, toolOption;
        menu.AddOption = function(self, name, ...)
            local option = addOption(self, name, ...);
            if not copyOption and isCopyOption(name) then copyOption = option; end
            if not toolOption and isstring(name) and name:lower():find("material tool", 1, true) then toolOption = option; end
            return option;
        end;

        -- Placed when the menu opens, once the options that decide where it goes are known: below
        -- "Use with Material Tool" where the menu has it, otherwise below "Copy to clipboard".
        local open = menu.Open;
        menu.Open = function(self, ...)
            local after = toolOption or copyOption;
            local ours = addOption(self, "Use in water volume", function() useWithWaterTool(spawnname()); end);
            ours:SetIcon("icon16/wrench.png");
            if after and IsValid(after) then ours:MoveToAfter(after); end
            return open(self, ...);
        end;
        return menu;
    end;

    local ok, err = pcall(build);
    DermaMenu = dermaMenu;
    if not ok then ErrorNoHalt(err, "\n"); end
end

local function wrapOpenMenu(icon, spawnname)
    local openMenu = icon.OpenMenu;
    if not openMenu then return; end
    icon.OpenMenu = function(...)
        local args = {...};
        withWaterOption(function() openMenu(unpack(args)); end, function() return spawnname; end);
    end;
end

-- Only when something asks for it: the game itself has no "material" type, and prints a line when it is asked.
local getContentType = spawnmenu.GetContentType;
function spawnmenu.GetContentType(name)
    local original = getContentType(name);
    if name ~= "material" or not original then return original; end
    wrapped[original] = wrapped[original] or function(container, obj)
        local icon = original(container, obj);
        if IsValid(icon) and obj and obj.spawnname then wrapOpenMenu(icon, obj.spawnname); end
        return icon;
    end;
    return wrapped[original];
end

-- The Material tool's own list of materials (a MatSelect) has its right-click menu in the panel.
local function wrapMatSelect()
    local control = vgui.GetControlTable("MatSelect");
    if not control or control.WLWrapped then return; end
    local original = control.OnRightClick;
    if not original then return; end
    control.WLWrapped = true;
    control.OnRightClick = function(self, button)
        if self:ConVar() ~= "material_override" or not IsValid(button) then return original(self, button); end
        withWaterOption(function() original(self, button); end, function() return button.Value; end);
    end;
end

wrapMatSelect();
hook.Add("InitPostEntity", "waterleveler_matselect_menu", wrapMatSelect);
--- The faces the client module gives (flat lists of numbers) as lists of Vectors, counter-clockwise
--- seen from outside.
---@param flats number[][]
---@return Vector[][]
function WLWater.ReadFaces(flats)
    local faces = {};
    for i, flat in ipairs(flats) do
        local corners = {};
        for k = 1, #flat, 3 do
            corners[#corners + 1] = Vector(flat[k], flat[k + 1], flat[k + 2]);
        end

        faces[i] = corners;
    end
    return faces;
end

--- The points of hulls as the flat lists of numbers that the module takes.
---@param hulls Vector[][]
---@return number[][]
function WLWater.FlatPoints(hulls)
    local flats = {};
    for h, points in ipairs(hulls) do
        local flat, n = {}, 0;
        for _, p in ipairs(points) do
            flat[n + 1], flat[n + 2], flat[n + 3] = p.x, p.y, p.z;
            n = n + 3;
        end

        flats[h] = flat;
    end
    return flats;
end

local groupFacesKey, groupFacesList;
--- The outer faces of a hull or a group of hulls (a list of lists of Vectors) for the preview: the
--- client module cuts away the parts inside other hulls. Without the module, or for a hull it refuses,
--- `fallback` is given as it is (the tool passes a hull's own faces, and an empty list for a group).
--- Reused while `key` is.
---@param hulls Vector[][]
---@param key string
---@param fallback Vector[][]
---@param cutZ number? the height to cut the hulls off below (a new bottom face is made there)
---@return Vector[][]
function WLWater.GroupFaces(hulls, key, fallback, cutZ)
    if groupFacesKey == key then return groupFacesList; end
    groupFacesKey, groupFacesList = key, fallback;
    if not waterlevelercore or not waterlevelercore.GroupFaces then return fallback; end
    local result = waterlevelercore.GroupFaces(WLWater.FlatPoints(hulls), cutZ);
    if result then groupFacesList = WLWater.ReadFaces(result); end
    return groupFacesList;
end
