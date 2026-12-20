-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The material window of the Water Volume tool: a list of materials (a preview on the left, the
-- name on the right) for all the games or one of them. A click shows the material in the tool
-- at once; double-clicking keeps it, closing the window any other way puts the old one back.
local rowHeight = 56;
local pageSize = 1000; -- rows shown at once; the list ends with a button for more
local colorRow, colorHover, colorSelected = Color(245, 245, 245), Color(222, 232, 246), Color(70, 130, 200);
local colorText, colorTextSelected, colorEdge = Color(30, 30, 30), color_white, Color(200, 200, 200);
local solidName = "Solid color"; -- what the tool's material is set to for one translucent colour
-- Every .vmt of a search path, found a few directories at a time so the game does not stall
-- (a big game has tens of thousands). The result is kept for the next time the window opens.
local scans = {};
local function scanOf(pathId)
    local scan = scans[pathId];
    if scan then return scan; end
    scan = {
        done = false,
        names = {},
        pending = {"materials"}
    };

    scans[pathId] = scan;
    local timerName = "wl_material_scan_" .. pathId;
    timer.Create(timerName, 0, 0, function()
        local started = SysTime();
        while SysTime() - started < 0.004 do
            local dir = table.remove(scan.pending);
            if not dir then
                table.sort(scan.names);
                scan.done = true;
                timer.Remove(timerName);
                return;
            end

            local files, dirs = file.Find(dir .. "/*", pathId);
            local prefix = dir == "materials" and "" or dir:sub(11) .. "/"; -- after "materials/"
            for _, f in ipairs(files) do
                if f:sub(-4):lower() == ".vmt" then scan.names[#scan.names + 1] = prefix .. f:sub(1, -5); end
            end

            for _, d in ipairs(dirs) do
                scan.pending[#scan.pending + 1] = dir .. "/" .. d;
            end
        end
    end);
    return scan;
end

-- A material to draw in a 2D list: water and refraction shaders do not draw there, so the
-- picture is made from the material's own texture (its base texture, or its normal map).
local previews = {};
local previewCount = 0;
local function previewOf(name)
    local cached = previews[name];
    if cached ~= nil then return cached or nil; end
    previews[name] = false;
    local m = Material(name);
    if not m or m:IsError() then return nil; end
    for _, key in ipairs({"$basetexture", "$normalmap", "$bumpmap", "$dudvmap"}) do
        local tex = m:GetString(key);
        if tex and tex ~= "" then
            previewCount = previewCount + 1;
            previews[name] = CreateMaterial("wl_material_preview_" .. previewCount, "UnlitGeneric", {
                ["$basetexture"] = tex,
                ["$ignorez"] = 1,
                ["$vertexcolor"] = 1,
            });
            return previews[name];
        end
    end

    previews[name] = m;
    return m;
end

--- The games the window offers: All, then each game of WLWater.MaterialGames that is mounted (or
--- always shown), then any other mounted game. `paths` are the search paths to look through.
local function gamesToShow()
    local mounted = {};
    local engineGames = engine.GetGames();
    for _, g in ipairs(engineGames) do
        if g.mounted and g.folder then mounted[g.folder] = g; end
    end

    local out = {
        {
            key = "all",
            title = "All",
            icon = "icon16/world.png",
            paths = {"GAME"},
            games = WLWater.MaterialGames
        }
    };

    local known = {
        garrysmod = true
    };

    -- The search paths of the base games (Garry's Mod, Half-Life 2, Counter-Strike: Source).
    local basePaths = {};
    for _, g in ipairs(WLWater.MaterialGames) do
        local paths = {};
        for _, folder in ipairs(g.folders) do
            known[folder] = true;
            if folder == "MOD" or mounted[folder] then paths[#paths + 1] = folder; end
        end

        if g.base then table.Add(basePaths, paths); end
        if g.always or #paths > 0 then
            out[#out + 1] = {
                key = g.key,
                title = g.title,
                icon = g.icon,
                paths = paths,
                games = {g},
                base = g.base
            };
        end
    end

    for _, g in ipairs(engineGames) do
        if g.mounted and g.folder and not known[g.folder] and not WLWater.MaterialGamesHidden[g.folder] then
            out[#out + 1] = {
                key = g.folder,
                title = g.title or g.folder,
                icon = "games/16/" .. g.folder .. ".png",
                paths = {g.folder},
                games = {}
            };
        end
    end

    -- Any other game's full list leaves out what the base games have (the "All" list is one scan).
    for i = 2, #out do
        if not out[i].base then out[i].exclude = basePaths; end
    end
    return out;
end

--- True once every search path of the game's full list (its own, and the ones it leaves out) is scanned.
local function scanned(g)
    for _, list in ipairs({g.paths, g.exclude or {}}) do
        for _, path in ipairs(list) do
            if not scanOf(path).done then return false; end
        end
    end
    return true;
end

--- The default materials of some games for a liquid: its own and the "either" ones that the
--- game really has.
local function defaultNames(games, liquid)
    local names, seen = {}, {};
    for _, g in ipairs(games) do
        for _, kind in ipairs({liquid, "either"}) do
            local listed = g.either;
            if kind == "water" then
                listed = g.water;
            elseif kind == "slime" then
                listed = g.slime;
            end

            for _, name in ipairs(listed or {}) do
                local key = name:lower();
                if not seen[key] and file.Exists("materials/" .. name .. ".vmt", "GAME") then
                    seen[key] = true;
                    names[#names + 1] = name;
                end
            end
        end
    end
    return names;
end

--- Opens the window. `onPick(name)` is called with every material clicked (the tool shows it)
--- and with the old one when the window is closed without keeping a choice.
---@param current string
---@param onPick fun(name: string)
function WLWater.OpenMaterialPicker(current, onPick)
    if IsValid(WLWater.MaterialPicker) then
        -- Replaced by this one: the old window must not put its material back.
        WLWater.MaterialPickerState.kept = true;
        WLWater.MaterialPicker:Remove();
    end

    local frame = vgui.Create("DFrame");
    WLWater.MaterialPicker = frame;
    frame:SetTitle("Water material");
    frame:SetSize(660, 600);
    frame:SetSizable(true);
    frame:SetMinWidth(420);
    frame:SetMinHeight(320);
    frame:Center();
    frame:MakePopup();
    local original = string.Trim(current or "");
    local state = {
        selected = original,
        selectedKey = original:lower(), -- compared with each entry's `key`
        kept = false
    };

    WLWater.MaterialPickerState = state;
    ---@diagnostic disable-next-line: inject-field
    frame.OnRemove = function() if not state.kept then onPick(original); end end;
    local games = gamesToShow();
    local game = games[1];
    local showAll = false;
    local bar = vgui.Create("DPanel", frame);
    bar:Dock(TOP);
    bar:SetTall(24);
    bar:SetPaintBackground(false);
    local gameBox = vgui.Create("DComboBox", bar);
    gameBox:Dock(LEFT);
    gameBox:SetWide(220);
    gameBox:SetSortItems(false);
    -- The selected game shows its icon, in front of its name.
    local gameIcon = Material(game.icon);
    gameBox:SetTextInset(24, 0);
    ---@diagnostic disable-next-line: inject-field
    gameBox.PaintOver = function(_, _, h)
        surface.SetMaterial(gameIcon);
        surface.SetDrawColor(255, 255, 255);
        surface.DrawTexturedRect(5, (h - 16) / 2, 16, 16);
    end;

    local showAllBox = vgui.Create("DCheckBoxLabel", bar);
    showAllBox:Dock(RIGHT);
    showAllBox:DockMargin(8, 4, 0, 0);
    showAllBox:SetText("Show all");
    showAllBox:SetTextColor(color_black);
    surface.SetFont("DermaDefault");
    -- The box (15), a small gap and the text, with no room beyond it.
    local boxGap = 3;
    showAllBox:SetWide(15 + boxGap + surface.GetTextSize("Show all"));
    ---@diagnostic disable-next-line: inject-field
    showAllBox.PerformLayout = function(self)
        local h = self:GetTall();
        ---@type Panel
        local box, label = self["Button"], self["Label"];
        box:SetSize(15, 15);
        box:SetPos(0, (h - 15) / 2);
        label:SizeToContents();
        label:SetPos(15 + boxGap, (h - label:GetTall()) / 2);
    end;

    local search = vgui.Create("DTextEntry", bar);
    search:Dock(FILL);
    search:DockMargin(4, 0, 0, 0);
    search:SetPlaceholderText("Search");
    local list = vgui.Create("DScrollPanel", frame);
    list:Dock(FILL);
    list:DockMargin(0, 4, 0, 4);
    -- The rows: {value = what the tool's material is set to, label, kind}.
    local entries, rows, shown = {}, {}, 0;
    local solidR, solidG, solidB = GetConVar("waterleveler_color_r"), GetConVar("waterleveler_color_g"), GetConVar("waterleveler_color_b");
    local function liquid()
        return WLWater.IsSlime(GetConVar("waterleveler_liquid"):GetString()) and "slime" or "water";
    end

    local function choose(value)
        state.selected, state.selectedKey = value, value:lower();
        onPick(value);
    end

    local function more(upTo)
        local last = math.min(math.max(shown + pageSize, upTo or 0), #entries);
        for i = shown + 1, last do
            local entry = entries[i];
            local row = vgui.Create("DButton", list);
            rows[entry.value] = row;
            row:Dock(TOP);
            row:SetTall(rowHeight);
            row:DockMargin(0, 0, 0, 2);
            row:SetText("");
            ---@diagnostic disable-next-line: inject-field
            row.Paint = function(self, w, h)
                local selected = state.selectedKey == entry.key;
                surface.SetDrawColor(selected and colorSelected or self:IsHovered() and colorHover or colorRow);
                surface.DrawRect(0, 0, w, h);
                surface.SetDrawColor(colorEdge);
                surface.DrawOutlinedRect(0, 0, w, h);
                if entry.kind == "solid" then
                    surface.SetDrawColor(solidR:GetInt(), solidG:GetInt(), solidB:GetInt());
                    surface.DrawRect(4, 4, h - 8, h - 8);
                elseif entry.kind == "none" then
                    surface.SetDrawColor(colorEdge);
                    surface.DrawOutlinedRect(4, 4, h - 8, h - 8);
                    surface.DrawLine(4, 4, h - 4, h - 4);
                else
                    local pm = previewOf(entry.value);
                    if pm then
                        surface.SetMaterial(pm);
                        surface.SetDrawColor(255, 255, 255);
                        surface.DrawTexturedRect(4, 4, h - 8, h - 8);
                    end
                end

                draw.SimpleText(entry.label, "DermaDefault", h + 4, h / 2, selected and colorTextSelected or colorText, TEXT_ALIGN_LEFT, TEXT_ALIGN_CENTER);
            end;

            ---@diagnostic disable-next-line: inject-field
            row.DoClick = function() choose(entry.value); end;
            local function keep()
                choose(entry.value);
                state.kept = true;
                frame:Remove();
            end

            ---@diagnostic disable-next-line: inject-field
            row.DoDoubleClick = keep;
            ---@diagnostic disable-next-line: inject-field
            row.DoRightClick = function()
                local menu = DermaMenu();
                menu:AddOption("Set material", keep):SetIcon("icon16/accept.png");
                if entry.kind == "material" then menu:AddOption("Copy to clipboard", function() SetClipboardText(entry.value); end):SetIcon("icon16/page_copy.png"); end
                menu:Open();
            end;
        end

        shown = last;
        if IsValid(state.moreButton) then state.moreButton:Remove(); end
        if shown < #entries then
            local button = vgui.Create("DButton", list);
            button:Dock(TOP);
            button:SetTall(24);
            button:SetText(("Show more (%d of %d)"):format(shown, #entries));
            ---@diagnostic disable-next-line: inject-field
            button.DoClick = function() more(); end;
            state.moreButton = button;
        end
    end

    local function indexOfSelected()
        for i, entry in ipairs(entries) do
            if entry.key == state.selectedKey then return i; end
        end
    end

    local function scrollToSelected()
        timer.Simple(0, function()
            if not IsValid(list) then return; end
            local row = rows[state.selected];
            if not row then
                -- The row may be on a page that is not shown yet.
                local index = indexOfSelected();
                if index then
                    if index > shown then more(index); end
                    row = rows[entries[index].value];
                end
            end

            if IsValid(row) then
                list:InvalidateLayout(true);
                list:ScrollToChild(row);
            end
        end);
    end

    local function refresh(scroll)
        list:Clear();
        entries, rows, shown = {}, {}, 0;
        state.moreButton = nil;
        local text = search:GetValue():lower();
        local kind = liquid();
        local waiting = false;
        local function add(value, label, entryKind, key)
            entries[#entries + 1] = {
                value = value,
                key = key or value:lower(),
                label = label,
                kind = entryKind
            };
        end

        -- Not while searching: "Nothing", the solid colour and the usual materials.
        local pinned = {};
        if text == "" then
            add("", "Nothing", "none");
            add(solidName, solidName, "solid");
            for _, name in ipairs(WLWater.PinnedMaterials(kind)) do
                pinned[name:lower()] = true;
                add(name, name, "material");
            end
        end

        local matched = 0;
        -- A material that is not pinned and matches the search box.
        local function consider(name, key)
            if pinned[key] or text ~= "" and not key:find(text, 1, true) then return; end
            matched = matched + 1;
            add(name, name, "material", key);
        end

        if showAll then
            -- Each material once, as spelled by the first mounted path that has it, without the
            -- base games' (they are listed under their own games).
            local seen = {};
            for _, path in ipairs(game.exclude or {}) do
                local scan = scanOf(path);
                waiting = waiting or not scan.done;
                for _, name in ipairs(scan.names) do
                    seen[name:lower()] = true;
                end
            end

            for _, path in ipairs(game.paths) do
                local scan = scanOf(path);
                waiting = waiting or not scan.done;
                for _, name in ipairs(scan.names) do
                    local key = name:lower();
                    if not seen[key] then
                        seen[key] = true;
                        consider(name, key);
                    end
                end
            end
        else
            for _, name in ipairs(defaultNames(game.games, kind)) do
                consider(name, name:lower());
            end
        end

        more();
        -- The count is the search box's placeholder.
        if waiting then
            search:SetPlaceholderText(("Search (looking through the files: %d materials so far)"):format(matched));
        elseif not showAll and #game.games == 0 then
            search:SetPlaceholderText("Search (no default materials for this game: tick Show all)");
        else
            search:SetPlaceholderText(("Search %d materials"):format(matched));
        end

        if scroll then scrollToSelected(); end
    end

    for i, g in ipairs(games) do
        gameBox:AddChoice(g.title, g.key, i == 1, g.icon);
    end

    ---@diagnostic disable-next-line: inject-field
    gameBox.OnSelect = function(_, _, _, key)
        for _, g in ipairs(games) do
            if g.key == key then game = g; end
        end

        gameIcon = Material(game.icon);
        refresh(true);
    end;

    ---@diagnostic disable-next-line: inject-field
    showAllBox.OnChange = function(_, value)
        showAll = value;
        refresh(true);
    end;

    ---@diagnostic disable-next-line: inject-field
    search.OnChange = function() timer.Create("wl_material_search", 0.25, 1, function() if IsValid(frame) then refresh(false); end end); end;
    -- The usual materials follow the liquid; the list follows it while the window is open.
    cvars.AddChangeCallback("waterleveler_liquid", function() if IsValid(frame) then refresh(false); end end, "wl_material_picker");
    -- A "Show all" list is built when the files have been looked through.
    timer.Create("wl_material_follow", 0.25, 0, function()
        if not IsValid(frame) then return timer.Remove("wl_material_follow"); end
        if showAll then
            if not scanned(game) then return; end
            if not state.followed or state.followed ~= game.key then
                state.followed = game.key;
                refresh(true);
            end
        else
            state.followed = nil;
        end
    end);

    refresh(true);
end
