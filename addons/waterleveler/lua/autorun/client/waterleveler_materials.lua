-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The material window of the Water Volume tool: a tab for every mounted game, each a list of
-- that game's materials with a preview on the left and the name on the right.
local rowHeight = 56;
local pageSize = 120; -- rows shown at once; the list ends with a button for more
local liquidWords = {"water", "slime", "lava", "liquid", "refract", "shadertest", "ocean", "puddle", "toxic", "acid", "sludge", "tar"};

local colorRow, colorHover, colorSelected = Color(245, 245, 245), Color(222, 232, 246), Color(70, 130, 200);
local colorText, colorTextSelected, colorEdge = Color(30, 30, 30), color_white, Color(200, 200, 200);

-- Every .vmt of a search path, found a few directories at a time so the game does not stall
-- (a big game has tens of thousands). The result is kept for the next time the window opens.
local scans = {};
local function scanOf(pathId)
    local scan = scans[pathId];
    if scan then return scan; end
    scan = {
        done = false,
        names = {},
        lower = {},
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
                for i, name in ipairs(scan.names) do
                    scan.lower[i] = name:lower();
                end

                scan.done = true;
                timer.Remove(timerName);
                return;
            end

            local files, dirs = file.Find(dir .. "/*", pathId);
            local prefix = dir == "materials" and "" or dir:sub(11) .. "/"; -- after "materials/"
            for _, f in ipairs(files or {}) do
                if f:sub(-4):lower() == ".vmt" then scan.names[#scan.names + 1] = prefix .. f:sub(1, -5); end
            end

            for _, d in ipairs(dirs or {}) do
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

local function isLiquid(lowerName)
    for _, word in ipairs(liquidWords) do
        if lowerName:find(word, 1, true) then return true; end
    end
    return false;
end

--- The inside of a tab: a search box, the liquids-only switch and the list for a search path.
local function fill(tab, pathId, state)
    local bar = vgui.Create("DPanel", tab);
    bar:Dock(TOP);
    bar:SetTall(24);
    bar:SetPaintBackground(false);
    local liquids = vgui.Create("DCheckBoxLabel", bar);
    liquids:Dock(RIGHT);
    liquids:DockMargin(8, 4, 0, 0);
    liquids:SetText("Liquids and refraction only");
    liquids:SetTextColor(color_black);
    liquids:SetChecked(true);
    liquids:SizeToContents();
    local search = vgui.Create("DTextEntry", bar);
    search:Dock(FILL);
    search:SetPlaceholderText("Search");
    local status = vgui.Create("DLabel", tab);
    status:Dock(BOTTOM);
    status:SetTall(18);
    status:SetTextColor(color_black);
    local list = vgui.Create("DScrollPanel", tab);
    list:Dock(FILL);
    list:DockMargin(0, 4, 0, 4);
    local scan = scanOf(pathId);
    local matches, shown = {}, 0;
    local addRows;
    local function more()
        local last = math.min(shown + pageSize, #matches);
        for i = shown + 1, last do
            local name = matches[i];
            local row = vgui.Create("DButton", list);
            row:Dock(TOP);
            row:SetTall(rowHeight);
            row:DockMargin(0, 0, 0, 2);
            row:SetText("");
            ---@diagnostic disable-next-line: inject-field
            row.Paint = function(self, w, h)
                local selected = state.selected == name;
                surface.SetDrawColor(selected and colorSelected or (self:IsHovered() and colorHover or colorRow));
                surface.DrawRect(0, 0, w, h);
                surface.SetDrawColor(colorEdge);
                surface.DrawOutlinedRect(0, 0, w, h);
                local pm = previewOf(name);
                if pm then
                    surface.SetMaterial(pm);
                    surface.SetDrawColor(255, 255, 255);
                    surface.DrawTexturedRect(4, 4, h - 8, h - 8);
                end

                draw.SimpleText(name, "DermaDefault", h + 4, h / 2, selected and colorTextSelected or colorText, TEXT_ALIGN_LEFT, TEXT_ALIGN_CENTER);
            end;

            ---@diagnostic disable-next-line: inject-field
            row.DoClick = function() state.selected = name; end;
            ---@diagnostic disable-next-line: inject-field
            row.DoDoubleClick = function()
                state.selected = name;
                state.accept();
            end;
        end

        shown = last;
        if state.moreButton and IsValid(state.moreButton[pathId]) then state.moreButton[pathId]:Remove(); end
        if shown < #matches then
            local button = vgui.Create("DButton", list);
            button:Dock(TOP);
            button:SetTall(24);
            button:SetText(("Show more (%d of %d)"):format(shown, #matches));
            ---@diagnostic disable-next-line: inject-field
            button.DoClick = function() addRows(); end;
            state.moreButton = state.moreButton or {};
            state.moreButton[pathId] = button;
        end
    end

    addRows = more;
    local function refresh()
        list:Clear();
        matches, shown = {}, 0;
        local text = search:GetValue():lower();
        local onlyLiquids = liquids:GetChecked();
        local lower = scan.lower;
        -- While the scan runs the names are not sorted or lowered yet.
        for i, name in ipairs(scan.names) do
            local l = lower[i] or name:lower();
            if (text == "" or l:find(text, 1, true)) and (not onlyLiquids or isLiquid(l)) then matches[#matches + 1] = name; end
        end

        more();
        status:SetText(scan.done and ("%d materials"):format(#matches) or ("Looking through the game's files: %d materials so far (%d shown)"):format(#scan.names, #matches));
    end

    ---@diagnostic disable-next-line: inject-field
    search.OnChange = function() timer.Create("wl_material_search", 0.25, 1, function() if IsValid(tab) then refresh(); end end); end;
    ---@diagnostic disable-next-line: inject-field
    liquids.OnChange = refresh;
    refresh();
    -- Until the scan is done, the list follows it (a few times a second).
    if not scan.done then
        timer.Create("wl_material_follow_" .. pathId, 0.5, 0, function()
            if not IsValid(tab) then return timer.Remove("wl_material_follow_" .. pathId); end
            if scan.done then timer.Remove("wl_material_follow_" .. pathId); end
            refresh();
        end);
    end
end

-- A tab is filled when it is first shown, so only the games looked at are searched.
local function buildTab(parent, pathId, state)
    local tab = vgui.Create("DPanel", parent);
    tab:SetPaintBackground(false);
    ---@diagnostic disable-next-line: inject-field
    tab.Think = function(self)
        ---@diagnostic disable-next-line: inject-field
        self.Think = nil;
        fill(self, pathId, state);
    end;
    return tab;
end

--- Opens the window. `current` is the material to show selected, and `onPick(name)` is
--- called with the chosen material when the player accepts it.
---@param current string
---@param onPick fun(name: string)
function WLWater.OpenMaterialPicker(current, onPick)
    if IsValid(WLWater.MaterialPicker) then WLWater.MaterialPicker:Remove(); end
    local frame = vgui.Create("DFrame");
    WLWater.MaterialPicker = frame;
    frame:SetTitle("Water material");
    frame:SetSize(660, 600);
    frame:SetSizable(true);
    frame:SetMinWidth(420);
    frame:SetMinHeight(320);
    frame:Center();
    frame:MakePopup();
    local state = {
        selected = string.Trim(current or "")
    };

    local function accept()
        if state.selected ~= "" then onPick(state.selected); end
        frame:Remove();
    end

    state.accept = accept;
    local buttons = vgui.Create("DPanel", frame);
    buttons:Dock(BOTTOM);
    buttons:SetTall(28);
    buttons:DockMargin(0, 4, 0, 0);
    buttons:SetPaintBackground(false);
    local cancel = vgui.Create("DButton", buttons);
    cancel:Dock(RIGHT);
    cancel:SetWide(90);
    cancel:SetText("Cancel");
    ---@diagnostic disable-next-line: inject-field
    cancel.DoClick = function() frame:Remove(); end;
    local use = vgui.Create("DButton", buttons);
    use:Dock(RIGHT);
    use:DockMargin(0, 0, 4, 0);
    use:SetWide(90);
    use:SetText("Select");
    ---@diagnostic disable-next-line: inject-field
    use.DoClick = accept;
    local sheet = vgui.Create("DPropertySheet", frame);
    sheet:Dock(FILL);
    -- Garry's Mod itself, then every mounted game (engine.GetGames lists them with their
    -- search path names).
    sheet:AddSheet("Garry's Mod", buildTab(sheet, "MOD", state));
    for _, game in ipairs(engine.GetGames()) do
        if game.mounted and game.folder and game.folder ~= "" then sheet:AddSheet(game.title or game.folder, buildTab(sheet, game.folder, state)); end
    end
end
