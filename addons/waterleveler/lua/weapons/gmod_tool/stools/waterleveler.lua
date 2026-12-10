-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Water Volume tool (Tools tab > Construction).
--   Left click: create a water volume where you are looking. It rests against the
--               surface you aim at and can be moved along each axis with Offset.
--   Reload:     remove the water volumes that touch the preview.
-- Needs the waterleveler addon's autorun script (WLWater) and the binary module.
cleanup.Register("waterleveler");
TOOL.Category = "Construction";
TOOL.Name = "#tool.waterleveler.name";
TOOL.ClientConVar = {
    shape = "box", -- "box" or "triangle" (WLWater.Shapes)
    pitch = "0", -- degrees: the shape is turned by pitch, yaw and roll like an Angle
    yaw = "0",
    roll = "0",
    sizex = "128",
    sizey = "128",
    sizez = "128",
    offsetx = "0",
    offsety = "0",
    offsetz = "0",
    liquid = "water", -- "water" or "slime": the contents and the fluid's physics material
    fluid = "1",
    fluid_damping = "0.01",
    fluid_torque = "0",
    fluid_viscosity = "0",
    fluid_aero = "0",
    fluid_currentx = "0",
    fluid_currenty = "0",
    fluid_currentz = "0",
    material = "nature/water_movingplane",
    beneath = "0", -- the inside shows the material's _beneath texture; off: the material, double-sided
    color_r = "90", -- the liquid's colour: blue for water, green for slime (reset when the liquid changes)
    color_g = "190",
    color_b = "255",
    color_a = "110",
    outline = "0", -- draw the box's edges in outline_*
    outline_r = "90",
    outline_g = "190",
    outline_b = "255",
    outline_a = "255",
};

local defaults = TOOL.ClientConVar; -- the menu's reset button needs them after TOOL is gone
local minSize, maxSize = 1, 32768;
-- The material that means "no material: one translucent colour" (color_*).
local solidMaterial = "Solid color";
local function isSolid(material)
    return string.lower(string.Trim(material)) == string.lower(solidMaterial);
end

local maxFluid, maxCurrent = 10, 1000;
-- The numeric convars have limits: the console can't set a value outside them.
-- (Created here, before the tool registers TOOL.ClientConVar, which would
-- otherwise create them without limits.)
if CLIENT then
    local limits = {
        pitch = {0, -180, 180},
        yaw = {0, -180, 180},
        roll = {0, -180, 180},
        sizex = {128, minSize, maxSize},
        sizey = {128, minSize, maxSize},
        sizez = {128, minSize, maxSize},
        offsetx = {0, -maxSize, maxSize},
        offsety = {0, -maxSize, maxSize},
        offsetz = {0, -maxSize, maxSize},
        fluid = {1, 0, 1},
        fluid_damping = {0.01, 0, maxFluid},
        fluid_torque = {0, 0, maxFluid},
        fluid_viscosity = {0, 0, maxFluid},
        fluid_aero = {0, 0, 1},
        fluid_currentx = {0, -maxCurrent, maxCurrent},
        fluid_currenty = {0, -maxCurrent, maxCurrent},
        fluid_currentz = {0, -maxCurrent, maxCurrent},
        color_r = {90, 0, 255},
        color_g = {190, 0, 255},
        color_b = {255, 0, 255},
        color_a = {110, 0, 255},
        outline = {0, 0, 1},
        outline_r = {90, 0, 255},
        outline_g = {190, 0, 255},
        outline_b = {255, 0, 255},
        outline_a = {255, 0, 255},
    };

    for name, l in pairs(limits) do
        CreateClientConVar("waterleveler_" .. name, tostring(l[1]), true, true, "", l[2], l[3]);
    end
end

local function readSize(get)
    return Vector(math.Clamp(get("sizex"), minSize, maxSize), math.Clamp(get("sizey"), minSize, maxSize), math.Clamp(get("sizez"), minSize, maxSize));
end

-- The offset (a Vector) is limited, per axis, to the biggest dimension of the volume.
local function readOffset(get, size)
    local max = math.max(size.x, size.y, size.z);
    return Vector(math.Clamp(get("offsetx"), -max, max), math.Clamp(get("offsety"), -max, max), math.Clamp(get("offsetz"), -max, max));
end

-- The shape's points around the origin (nil for an axis-aligned box, which needs none), and
-- the key that changes when the shape does.
local function readShape(shape, size, pitch, yaw, roll)
    shape = tostring(shape):lower();
    if not WLWater.ShapeNames[shape] then shape = "box"; end
    pitch, yaw, roll = math.Clamp(pitch, -180, 180), math.Clamp(yaw, -180, 180), math.Clamp(roll, -180, 180);
    if shape == "box" and pitch == 0 and yaw == 0 and roll == 0 then return nil, "box"; end
    local points, faces, mins, maxs, surface, hulls = WLWater.ShapeHull(shape, size, pitch, yaw, roll);
    return points, ("%s|%s|%s|%s|%s|%s|%s"):format(shape, pitch, yaw, roll, size.x, size.y, size.z), faces, mins, maxs, surface, hulls;
end

-- The colour stored in the convars <prefix>_r, _g, _b and _a.
local function readColor(get, prefix)
    local function byte(channel)
        return math.Clamp(math.floor(get(prefix .. "_" .. channel)), 0, 255);
    end
    return Color(byte("r"), byte("g"), byte("b"), byte("a"));
end

if CLIENT then
    language.Add("tool.waterleveler.name", "Water Volume");
    language.Add("tool.waterleveler.desc", "Create a water volume that behaves like real water");
    language.Add("tool.waterleveler.left", "Create a water volume");
    language.Add("tool.waterleveler.reload", "Remove the water volumes that touch the preview");
    language.Add("Undone_Water Volume", "Undone Water Volume");
    language.Add("Cleanup_waterleveler", "Water volumes");
    language.Add("Cleaned_waterleveler", "Cleaned up all water volumes");
end

TOOL.Information = {
    {
        name = "left"
    },
    {
        name = "reload"
    }
};

function TOOL:Reload(trace)
    if not trace.Hit then return false; end
    if CLIENT then
        -- Only respond when something is in reach (the server removes it).
        if not WLWater or not WLWater.AnyInBox then return true; end
        local size = readSize(function(name) return self:GetClientNumber(name, 0); end);
        local mins, maxs = WLWater.Placement(trace, size, readOffset(function(name) return self:GetClientNumber(name, 0); end, size));
        return WLWater.AnyInBox(mins, maxs);
    end

    local ply = self:GetOwner();
    if not WLWater or not WLWater.RemoveInBox then
        ply:ChatPrint("[waterleveler] the water module is not loaded");
        return false;
    end

    if not WLWater.Allowed(ply) then
        ply:ChatPrint("[waterleveler] only superadmins can remove water volumes");
        return false;
    end

    local function get(name)
        return self:GetClientNumber(name, 0);
    end

    local size = readSize(get);
    local mins, maxs = WLWater.Placement(trace, size, readOffset(get, size));
    return WLWater.RemoveInBox(mins, maxs) > 0;
end

function TOOL:LeftClick(trace)
    if not trace.Hit then return false; end
    if CLIENT then return true; end
    local ply = self:GetOwner();
    if not WLWater or not WLWater.Spawn then
        ply:ChatPrint("[waterleveler] the water module is not loaded");
        return false;
    end

    if not WLWater.Allowed(ply) then
        ply:ChatPrint("[waterleveler] only superadmins can create water volumes");
        return false;
    end

    local function get(name)
        return self:GetClientNumber(name, 0);
    end

    local size = readSize(get);
    local mins, maxs = WLWater.Placement(trace, size, readOffset(get, size));
    local localPoints, _, _, _, _, _, localHulls = readShape(self:GetClientInfo("shape"), size, get("pitch"), get("yaw"), get("roll"));
    local opts = {
        liquid = self:GetClientInfo("liquid"):lower() == "slime" and "slime" or "water",
        fluid = self:GetClientNumber("fluid", 1) ~= 0,
        fluidOptions = {
            damping = math.Clamp(self:GetClientNumber("fluid_damping", 0.01), 0, maxFluid),
            torque = math.Clamp(self:GetClientNumber("fluid_torque", 0), 0, maxFluid),
            viscosity = math.Clamp(self:GetClientNumber("fluid_viscosity", 0), 0, maxFluid),
            aerodynamics = self:GetClientNumber("fluid_aero", 0) ~= 0,
            currentx = math.Clamp(self:GetClientNumber("fluid_currentx", 0), -maxCurrent, maxCurrent),
            currenty = math.Clamp(self:GetClientNumber("fluid_currenty", 0), -maxCurrent, maxCurrent),
            currentz = math.Clamp(self:GetClientNumber("fluid_currentz", 0), -maxCurrent, maxCurrent),
        },
        material = isSolid(self:GetClientInfo("material")) and "" or self:GetClientInfo("material"),
        beneath = self:GetClientNumber("beneath", 0) ~= 0,
        solid = isSolid(self:GetClientInfo("material")),
        color = readColor(get, "color"),
        outline = self:GetClientNumber("outline", 0) ~= 0,
        outlineColor = readColor(get, "outline"),
    };

    local id, err;
    if localHulls then
        -- A group of hulls under one id.
        local centre = (mins + maxs) * 0.5;
        local hulls = {};
        for h, list in ipairs(localHulls) do
            hulls[h] = {};
            for i, p in ipairs(list) do
                hulls[h][i] = p + centre;
            end
        end

        opts.tool = true;
        id, err = WLWater.SpawnHullGroup(ply, hulls, opts);
    elseif localPoints then
        local centre = (mins + maxs) * 0.5;
        local points = {};
        for i, p in ipairs(localPoints) do
            points[i] = p + centre;
        end

        opts.tool = true;
        id, err = WLWater.SpawnHull(ply, points, opts);
    else
        opts.tool = true;
        id, err = WLWater.Spawn(ply, mins, maxs, opts);
    end

    if not id then
        ply:ChatPrint("[waterleveler] could not create the volume: " .. tostring(err));
        return false;
    end
    return true;
end

if CLIENT then
    local rowHeight = 20;
    local controlHeight = 22; -- the Liquid and Material rows
    ---@param panel ControlPanel
    function TOOL.BuildCPanel(panel)
        local function numSlider(label, convar, min, max, decimals)
            local sl = panel:NumSlider(label, convar, min, max, decimals);
            sl:SetTall(rowHeight);
            return sl;
        end

        -- A control whose visibility follows a convar; its form row goes with it.
        local toggled = {};
        local function showWhen(ctrl, visible)
            toggled[#toggled + 1] = {
                ctrl = ctrl,
                visible = visible
            };
        end

        local function refresh()
            if not IsValid(panel) then return; end
            for _, t in ipairs(toggled) do
                local row = t.ctrl:GetParent();
                if IsValid(row) and row ~= panel then row:SetVisible(t.visible()); end
            end

            panel:InvalidateLayout(true);
        end

        local function flag(convar)
            return GetConVar("waterleveler_" .. convar):GetBool();
        end

        local function colorMixer(prefix)
            local mixer = vgui.Create("DColorMixer");
            mixer:SetPalette(false);
            mixer:SetAlphaBar(true);
            mixer:SetTall(92);
            for _, channel in ipairs({"R", "G", "B", "A"}) do
                mixer["SetConVar" .. channel](mixer, "waterleveler_" .. prefix .. "_" .. channel:lower());
            end

            panel:AddItem(mixer);
            return mixer;
        end

        local sliders = {};
        local offsets = {};
        local function updateOffsetRange()
            local max = math.max(GetConVar("waterleveler_sizex"):GetFloat(), GetConVar("waterleveler_sizey"):GetFloat(), GetConVar("waterleveler_sizez"):GetFloat());
            for axis, sl in pairs(offsets) do
                if IsValid(sl) then
                    sl:SetMin(-max);
                    sl:SetMax(max);
                    local cur = GetConVar("waterleveler_offset" .. axis):GetFloat();
                    if math.abs(cur) > max then RunConsoleCommand("waterleveler_offset" .. axis, tostring(math.Clamp(cur, -max, max))); end
                end
            end
        end

        -- The shape: a full row like Liquid.
        local shapeRow = vgui.Create("DPanel");
        shapeRow:SetPaintBackground(false);
        shapeRow:SetTall(controlHeight);
        local shapeLabel = vgui.Create("DLabel", shapeRow);
        shapeLabel:SetText("Shape");
        shapeLabel:SetDark(true);
        shapeLabel:Dock(LEFT);
        shapeLabel:SetWide(100);
        local shape = vgui.Create("DComboBox", shapeRow);
        shape:Dock(FILL);
        shape:SetSortItems(false);
        local shapeNow = GetConVar("waterleveler_shape");
        local chosen = shapeNow and shapeNow:GetString() or "box";
        for _, name in ipairs(WLWater.Shapes) do
            shape:AddChoice(WLWater.ShapeNames[name], name, name == chosen);
        end

        ---@diagnostic disable-next-line: inject-field
        shape.OnSelect = function(_, _, _, data) RunConsoleCommand("waterleveler_shape", data); end;
        panel:AddItem(shapeRow);
        -- Sets all three axes at once.
        local all = numSlider("All axes", "", minSize, maxSize, 0);
        all:SetValue(math.max(GetConVar("waterleveler_sizex"):GetFloat(), GetConVar("waterleveler_sizey"):GetFloat(), GetConVar("waterleveler_sizez"):GetFloat()));
        ---@diagnostic disable-next-line: inject-field
        all.OnValueChanged = function(_, value)
            value = math.Round(value);
            for _, axis in ipairs({"x", "y", "z"}) do
                if GetConVar("waterleveler_size" .. axis):GetInt() ~= value then RunConsoleCommand("waterleveler_size" .. axis, tostring(value)); end
            end

            timer.Simple(0, updateOffsetRange);
        end;

        for _, axis in ipairs({{"x", "Width (X)"}, {"y", "Length (Y)"}, {"z", "Height (Z)"}}) do
            local sl = numSlider(axis[2], "waterleveler_size" .. axis[1], minSize, maxSize, 0);
            ---@diagnostic disable-next-line: inject-field
            sl.OnValueChanged = function() timer.Simple(0, updateOffsetRange); end;
            sliders[#sliders + 1] = sl;
        end

        panel:ControlHelp("The muffled underwater explosion sound needs the blast to be more than 128 units below the surface.\nThe client looks up to 512 units.");
        for _, axis in ipairs({"x", "y", "z"}) do
            offsets[axis] = numSlider("Offset (" .. axis:upper() .. ")", "waterleveler_offset" .. axis, -maxSize, maxSize, 0);
        end

        updateOffsetRange();
        numSlider("Pitch (degrees)", "waterleveler_pitch", -180, 180, 0);
        numSlider("Yaw (degrees)", "waterleveler_yaw", -180, 180, 0);
        numSlider("Roll (degrees)", "waterleveler_roll", -180, 180, 0);
        panel:CheckBox("Buoyancy (props float)", "waterleveler_fluid");
        local function buoyant()
            return flag("fluid");
        end

        showWhen(numSlider("Damping (drag)", "waterleveler_fluid_damping", 0, maxFluid, 3), buoyant);
        showWhen(numSlider("Torque factor", "waterleveler_fluid_torque", 0, maxFluid, 3), buoyant);
        showWhen(numSlider("Viscosity factor", "waterleveler_fluid_viscosity", 0, maxFluid, 3), buoyant);
        showWhen(panel:CheckBox("Aerodynamic drag", "waterleveler_fluid_aero"), buoyant);
        showWhen(numSlider("Current (X)", "waterleveler_fluid_currentx", -maxCurrent, maxCurrent, 0), buoyant);
        showWhen(numSlider("Current (Y)", "waterleveler_fluid_currenty", -maxCurrent, maxCurrent, 0), buoyant);
        showWhen(numSlider("Current (Z)", "waterleveler_fluid_currentz", -maxCurrent, maxCurrent, 0), buoyant);
        -- A full row (not the form's label and control pair, which sizes the control itself).
        local liquidRow = vgui.Create("DPanel");
        liquidRow:SetPaintBackground(false);
        liquidRow:SetTall(controlHeight);
        local liquidLabel = vgui.Create("DLabel", liquidRow);
        liquidLabel:SetText("Liquid");
        liquidLabel:SetDark(true);
        liquidLabel:Dock(LEFT);
        liquidLabel:SetWide(100);
        local liquid = vgui.Create("DComboBox", liquidRow);
        liquid:Dock(FILL);
        liquid:SetSortItems(false);
        local current = GetConVar("waterleveler_liquid");
        local isSlime = current and current:GetString() == "slime";
        liquid:AddChoice("Water", "water", not isSlime);
        liquid:AddChoice("Slime", "slime", isSlime);
        ---@diagnostic disable-next-line: inject-field
        liquid.OnSelect = function(_, _, _, data)
            RunConsoleCommand("waterleveler_liquid", data);
            -- The colours follow the liquid: blue for water, green for slime.
            local r, g, b = WLWater.LiquidColor(data);
            -- A real material (not the solid colour) goes back to the liquid's own.
            if not isSolid(GetConVar("waterleveler_material"):GetString()) then RunConsoleCommand("waterleveler_material", WLWater.DefaultMaterial(data)); end
            for prefix, alpha in pairs({
                color = WLWater.LiquidAlpha(data),
                outline = 255
            }) do
                RunConsoleCommand("waterleveler_" .. prefix .. "_r", tostring(r));
                RunConsoleCommand("waterleveler_" .. prefix .. "_g", tostring(g));
                RunConsoleCommand("waterleveler_" .. prefix .. "_b", tostring(b));
                RunConsoleCommand("waterleveler_" .. prefix .. "_a", tostring(alpha));
            end
        end;

        panel:AddItem(liquidRow);
        -- Material: a text entry and a button for the window with the materials of every game.
        -- One full row (not the form's label and control pair, which sizes the control itself).
        local materialRow = vgui.Create("DPanel");
        materialRow:SetPaintBackground(false);
        materialRow:SetTall(controlHeight);
        local label = vgui.Create("DLabel", materialRow);
        label:SetText("Material");
        label:SetDark(true);
        label:Dock(LEFT);
        label:SetWide(100);
        -- The text sits inside a padded holder that draws the field's background.
        local holder = vgui.Create("DPanel", materialRow);
        holder:Dock(FILL);
        holder:DockPadding(6, 0, 6, 0);
        ---@diagnostic disable-next-line: inject-field
        holder.Paint = function(_, w, h)
            surface.SetDrawColor(255, 255, 255);
            surface.DrawRect(0, 0, w, h);
            surface.SetDrawColor(120, 120, 120);
            surface.DrawOutlinedRect(0, 0, w, h);
        end;

        local entry = vgui.Create("DTextEntry", holder);
        entry:Dock(FILL);
        entry:SetPaintBackground(false);
        entry:SetConVar("waterleveler_material");
        -- The window with every material of every mounted game.
        local browse = vgui.Create("DButton", materialRow);
        browse:Dock(RIGHT);
        browse:DockMargin(2, 0, 0, 0);
        browse:SetWide(controlHeight);
        browse:SetText("...");
        browse:SetTooltip("Pick a material (the list of every game you have mounted)");
        ---@diagnostic disable-next-line: inject-field
        browse.DoClick = function() WLWater.OpenMaterialPicker(GetConVar("waterleveler_material"):GetString(), function(name) RunConsoleCommand("waterleveler_material", name); end); end;
        panel:AddItem(materialRow);
        local function solid()
            return isSolid(GetConVar("waterleveler_material"):GetString());
        end

        showWhen(colorMixer("color"), solid);
        showWhen(panel:CheckBox("Inside shows the material's _beneath texture", "waterleveler_beneath"), function() return not solid() and string.Trim(GetConVar("waterleveler_material"):GetString()) ~= ""; end);
        local outline = panel:CheckBox("Outline", "waterleveler_outline");
        showWhen(colorMixer("outline"), function() return flag("outline"); end);
        local warp = panel:CheckBox("Underwater screen warp", "waterleveler_underwater_warp");
        -- Debug (minimized): these only change what this client draws, for every volume, in fixed
        -- colors (blue water, green slime) that ignore the colors above.
        local debugForm = vgui.Create("DForm", panel);
        debugForm:SetLabel("Debug");
        local function debugActive()
            for _, name in ipairs({"debug_fill", "debug_outline", "debug_outline_top"}) do
                if GetConVar("waterleveler_" .. name):GetBool() then return true; end
            end
            return false;
        end

        -- The section stays open while any of its options is on, so none is forgotten.
        debugForm:SetExpanded(debugActive());
        local baseToggle = debugForm.Toggle;
        ---@diagnostic disable-next-line: inject-field
        debugForm.Toggle = function(self)
            if self:GetExpanded() and debugActive() then return; end
            baseToggle(self);
        end;

        for _, name in ipairs({"debug_fill", "debug_outline", "debug_outline_top"}) do
            cvars.AddChangeCallback("waterleveler_" .. name, function() timer.Simple(0, function() if IsValid(debugForm) and debugActive() then debugForm:SetExpanded(true); end end); end, "waterleveler_debug_panel_" .. name);
        end

        for _, slider in ipairs({{"Reflection strength", "waterleveler_envmap_strength", 0, 1, 2}, {"Reflection contrast", "waterleveler_envmap_contrast", 0, 1, 2}}) do
            local sl = debugForm:NumSlider(slider[1], slider[2], slider[3], slider[4], slider[5]);
            sl:SetTall(rowHeight);
        end

        debugForm:CheckBox("Draw every volume as a solid color", "waterleveler_debug_fill");
        debugForm:CheckBox("Draw an outline around every volume", "waterleveler_debug_outline");
        local overBox = debugForm:CheckBox("The outline draws over everything else", "waterleveler_debug_outline_top");
        -- A server setting (replicated): changing it needs the server console (rcon on a dedicated server).
        local removeAny = debugForm:CheckBox("Reload may remove volumes created by Lua too", "waterleveler_debug_remove_any");
        removeAny:SetTooltip("waterleveler_debug_remove_any: by default the tool only removes volumes it created");
        panel:AddItem(debugForm);
        local reset = panel:Button("Reset to defaults");
        ---@diagnostic disable-next-line: inject-field
        reset.DoClick = function()
            for name, default in pairs(defaults) do
                RunConsoleCommand("waterleveler_" .. name, default);
            end

            RunConsoleCommand("waterleveler_underwater_warp", "1");
            RunConsoleCommand("waterleveler_envmap_strength", "0.2");
            RunConsoleCommand("waterleveler_envmap_contrast", "0.9");
            for _, name in ipairs({"debug_fill", "debug_outline", "debug_outline_top"}) do
                RunConsoleCommand("waterleveler_" .. name, "0");
            end

            all:SetValue(tonumber(defaults.sizex) or 128);
            liquid:ChooseOptionID(1);
            shape:ChooseOptionID(1);
        end;

        for _, convar in ipairs({"material", "outline", "fluid"}) do
            cvars.AddChangeCallback("waterleveler_" .. convar, function() timer.Simple(0, refresh); end, "waterleveler_panel_" .. convar);
        end

        ---@diagnostic disable-next-line: undefined-field
        for _, item in ipairs(debugForm.Items or {}) do
            if IsValid(item) then item:DockPadding(10, 2, 10, 0); end
        end

        debugForm:DockPadding(0, 0, 0, 2);
        -- Tighter rows: the form's items start with 10 units of padding above them.
        ---@diagnostic disable-next-line: undefined-field
        for _, item in ipairs(panel.Items or {}) do
            if IsValid(item) then item:DockPadding(10, 2, 10, 0); end
        end

        -- A little more room above the Liquid and Material rows, the Outline checkbox, the screen warp, the
        -- Debug section and the reset button.
        for _, ctrl in ipairs({liquidRow, materialRow, outline, warp, debugForm, reset}) do
            local row = ctrl:GetParent();
            if IsValid(row) then row:DockPadding(10, 8, 10, 0); end
        end

        -- The "over everything else" option only means something while the debug outline is on.
        local function syncOverBox()
            if not IsValid(debugForm) then return; end
            local row = overBox:GetParent();
            local target = IsValid(row) and row ~= debugForm and row or overBox;
            target:SetVisible(flag("debug_outline"));
            debugForm:InvalidateLayout(true);
            refresh();
        end

        cvars.AddChangeCallback("waterleveler_debug_outline", function() timer.Simple(0, syncOverBox); end, "waterleveler_panel_debug_outline");
        syncOverBox();
    end

    -- Preview: the volume drawn with the selected materials, plus an outline, where the player is looking.
    -- Handles are looked up once; a missing ConVar is retried on the next draw.
    local handles = {};
    local function handle(name)
        local cv = handles[name];
        if not cv then
            cv = GetConVar(name);
            handles[name] = cv or nil;
        end
        return cv;
    end

    local function convar(name, default)
        local cv = handle(name);
        return cv and cv:GetFloat() or default;
    end

    local previewFill, previewOutline = Color(0, 0, 0), Color(0, 0, 0); -- reused each draw
    -- The preview is hidden while the toolgun is being drawn or holstered, and while a prop is held.
    local function toolgunBusy(ply)
        local vm = ply:GetViewModel(0);
        if not IsValid(vm) then return false; end
        local act = vm:GetSequenceActivity(vm:GetSequence());
        return act == ACT_VM_HOLSTER or act == ACT_VM_DRAW and vm:GetCycle() < 0.99;
    end

    ---@param ply Player
    ---@param tr TraceResult
    ---@return boolean
    local function holdingProp(ply, tr)
        local used = ply:GetEntityInUse();
        if IsValid(used) and used ~= ply and used:GetClass() ~= "worldspawn" then return true; end
        local ent = tr.Entity;
        if ent == nil or not IsValid(ent) then return false; end
        return ent.IsPlayerHolding ~= nil and ent:IsPlayerHolding();
    end

    hook.Add("PostDrawTranslucentRenderables", "waterleveler_tool_preview", function(_, skybox)
        if skybox then return; end
        local ply = LocalPlayer();
        if not IsValid(ply) then return; end
        ---@type Weapon|{GetMode: fun(self: Weapon): string}
        local wep = ply:GetActiveWeapon();
        if not IsValid(wep) or wep:GetClass() ~= "gmod_tool" or wep:GetMode() ~= "waterleveler" then return; end
        if not WLWater or toolgunBusy(ply) then return; end
        local tr = ply:GetEyeTrace();
        if not tr.Hit or holdingProp(ply, tr) then return; end
        local size = readSize(function(name) return convar("waterleveler_" .. name, 128); end);
        local mins, maxs = WLWater.Placement(tr, size, readOffset(function(name) return convar("waterleveler_" .. name, 0); end, size));
        -- A shape other than an upright box: its faces (around the origin) and the box around it.
        local shapeCvar = handle("waterleveler_shape");
        local points, shapeKey, faces, hullMins, hullMaxs, shapeSurface, shapeHulls = readShape(shapeCvar and shapeCvar:GetString() or "box", size, convar("waterleveler_pitch", 0), convar("waterleveler_yaw", 0), convar("waterleveler_roll", 0));
        local origin = (mins + maxs) * 0.5;
        if points then mins, maxs = origin + hullMins, origin + hullMaxs; end
        -- A hull is drawn like the box: its bottom starts ContactDepth up, and a group is drawn
        -- without the joints between its hulls (the module cuts both).
        if points and hullMins and type(faces) == "table" then faces = WLWater.GroupFaces(shapeHulls or {points}, shapeKey, shapeHulls and {} or faces, hullMins.z + WLWater.ContactDepth); end
        if WLWater.DrawVolume then
            local function str(name, default)
                local cv = handle(name);
                return cv and cv:GetString() or default;
            end

            previewFill.r, previewFill.g, previewFill.b, previewFill.a = convar("waterleveler_color_r", 90), convar("waterleveler_color_g", 190), convar("waterleveler_color_b", 255), convar("waterleveler_color_a", 110);
            local material = str("waterleveler_material", "");
            local solid = isSolid(material);
            WLWater.DrawVolume({
                mins = mins,
                maxs = maxs,
                material = solid and "" or material,
                beneath = convar("waterleveler_beneath", 0) ~= 0,
                solid = solid,
                color = previewFill,
                faces = points and faces or nil,
                grouped = shapeHulls ~= nil,
                surface = points and shapeSurface or nil,
                origin = origin,
                shapeKey = shapeKey,
            });
        end

        -- The guide outline uses the outline color picker's color: hidden by whatever is in front of
        -- it, with a fainter copy (a quarter of the opacity) showing through everything.
        previewOutline.r, previewOutline.g, previewOutline.b, previewOutline.a = convar("waterleveler_outline_r", 90), convar("waterleveler_outline_g", 190), convar("waterleveler_outline_b", 255), convar("waterleveler_outline_a", 255);
        if WLWater.DrawOutline then WLWater.DrawOutline(mins, maxs, previewOutline, points and faces or nil, hullMins, shapeKey); end
    end);
end
