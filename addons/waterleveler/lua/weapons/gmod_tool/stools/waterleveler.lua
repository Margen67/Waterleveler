-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Water Volume tool (Tools tab > Construction).
--   Left click: create a water volume where you are looking. It rests against the
--               surface you aim at and can be moved along each axis with Offset.
--   Right click: the same, parented to the entity you are looking at: the water moves and
--               turns with it.
--   Reload:     remove the water volumes that touch the preview.
-- Needs the waterleveler addon's autorun script (WLWater) and the binary module.
cleanup.Register("waterleveler");
TOOL.Category = "Construction";
TOOL.Name = "#tool.waterleveler.name";
TOOL.ClientConVar = {
    shape = "box", -- one of WLWater.Shapes
    pitch = "0", -- degrees: the shape is turned by pitch, yaw and roll like an Angle
    yaw = "0",
    roll = "0",
    size_x = "128",
    size_y = "128",
    size_z = "128",
    offset_x = "0",
    offset_y = "0",
    offset_z = "0",
    liquid = "water", -- "water" or "slime": the contents, and what the density and material are reset to
    fluid = "1",
    fluid_density = "1000", -- kg/m³: the liquid's (reset when the liquid changes)
    fluid_damping = "0.01",
    fluid_friction = "0.05",
    fluid_torque = "0.01",
    fluid_viscosity = "0",
    fluid_viscosityinput = "0.1",
    fluid_balldamping = "0.01",
    fluid_aero = "0",
    fluid_current_x = "0",
    fluid_current_y = "0",
    fluid_current_z = "0",
    material = WLWater.DefaultMaterial("water"),
    look = "0", -- whether the volume has the fog and colors below instead of its material's
};

-- The convars of WLWater.DefaultLook: a number, or one per channel of a color.
local lookConvars = {
    fogColor = "fog",
    refractColor = "refract",
    reflectColor = "reflect",
    fogStart = "fog_start",
    fogEnd = "fog_end",
    refractAmount = "refract_amount",
    reflectAmount = "reflect_amount",
    rippleSize = "ripple_size",
    rippleSpeed = "ripple_speed"
};

local channels = {"r", "g", "b"};
-- Below 0: the material's own.
local lookDefaults = {
    refract_amount = "-1",
    reflect_amount = "-1",
    ripple_size = "1",
    ripple_speed = "1"
};

for name, value in pairs(WLWater.DefaultLook) do
    local convar = lookConvars[name];
    if isnumber(value) then
        lookDefaults[convar] = tostring(value);
    else
        for _, channel in ipairs(channels) do
            lookDefaults[convar .. "_" .. channel] = tostring(value[channel]);
        end
    end
end

table.Merge(TOOL.ClientConVar, lookDefaults);
local defaults = TOOL.ClientConVar; -- the menu's reset button needs them after TOOL is gone
local debugOptions = {"debug_fill", "debug_outline", "debug_dx12_props"};
local minSize, maxSize = 1, 32768;
local fluidLimits = WLWater.FluidLimits;
-- The convar of a fluid option (`currentx` is fluid_current_x), without the tool's prefix.
local function fluidConvar(name)
    return "fluid_" .. name:gsub("^current", "current_");
end

-- The numeric convars have limits: the console can't set a value outside them.
-- (Created here, before the tool registers TOOL.ClientConVar, which would
-- otherwise create them without limits.)
if CLIENT then
    local limits = {
        pitch = {-180, 180},
        yaw = {-180, 180},
        roll = {-180, 180},
        fluid = {0, 1},
        fluid_aero = {0, 1},
        look = {0, 1},
        fog_start = {-WLWater.MaxFog, WLWater.MaxFog},
        fog_end = {-WLWater.MaxFog, WLWater.MaxFog},
    };

    for _, color in ipairs({"fog", "refract", "reflect"}) do
        for _, channel in ipairs(channels) do
            limits[color .. "_" .. channel] = {0, 255};
        end
    end

    for name, limit in pairs(WLWater.LookLimits) do
        local convar = lookConvars[name];
        limits[convar] = {math.min(limit[1], tonumber(defaults[convar])), limit[2]};
    end

    for _, axis in ipairs({"x", "y", "z"}) do
        limits["size_" .. axis] = {minSize, maxSize};
        limits["offset_" .. axis] = {-maxSize, maxSize};
    end

    for name, limit in pairs(fluidLimits) do
        limits[fluidConvar(name)] = limit;
    end

    for name, l in pairs(limits) do
        CreateClientConVar("waterleveler_" .. name, defaults[name], true, true, "", l[1], l[2]);
    end
end

---@param get fun(name: string): number
---@param out Vector? filled in and returned instead of a new Vector
---@return Vector
local function readSize(get, out)
    out = out or Vector();
    out.x, out.y, out.z = math.Clamp(get("size_x"), minSize, maxSize), math.Clamp(get("size_y"), minSize, maxSize), math.Clamp(get("size_z"), minSize, maxSize);
    return out;
end

-- The offset (a Vector) is limited, per axis, to the biggest dimension of the volume.
---@param get fun(name: string): number
---@param size Vector
---@param out Vector? filled in and returned instead of a new Vector
---@return Vector
local function readOffset(get, size, out)
    out = out or Vector();
    local max = math.max(size.x, size.y, size.z);
    out.x, out.y, out.z = math.Clamp(get("offset_x"), -max, max), math.Clamp(get("offset_y"), -max, max), math.Clamp(get("offset_z"), -max, max);
    return out;
end

-- The fog and colors, or nil while the section of the menu is closed.
---@param get fun(name: string): number
---@return table?
local function readLook(get)
    if get("look") == 0 then return; end
    local look = {};
    for name, default in pairs(WLWater.DefaultLook) do
        local convar = lookConvars[name];
        look[name] = isnumber(default) and get(convar) or Color(get(convar .. "_r"), get(convar .. "_g"), get(convar .. "_b"));
    end

    for _, name in ipairs(WLWater.LookNumbers) do
        local value = get(lookConvars[name]);
        if value >= 0 then look[name] = value; end
    end
    return WLWater.CleanLook(look);
end

-- The shape's points around the origin (nil for an axis-aligned box, which needs none), and
-- the key that changes when the shape does.
local function readShape(shape, size, pitch, yaw, roll)
    shape = shape:lower();
    if not WLWater.ShapeNames[shape] then shape = "box"; end
    pitch, yaw, roll = math.Clamp(pitch, -180, 180), math.Clamp(yaw, -180, 180), math.Clamp(roll, -180, 180);
    if shape == "box" and pitch == 0 and yaw == 0 and roll == 0 then return nil, "box"; end
    local points, faces, mins, maxs, surface, hulls = WLWater.ShapeHull(shape, size, pitch, yaw, roll);
    return points, ("%s|%s|%s|%s|%s|%s|%s"):format(shape, pitch, yaw, roll, size.x, size.y, size.z), faces, mins, maxs, surface, hulls;
end

-- Reads the numbers of the tool's user.
---@param tool Tool
---@return fun(name: string): number
local function reader(tool)
    return function(name) return tool:GetClientNumber(name, tonumber(defaults[name])); end;
end

-- Where the tool puts a volume: mins, maxs, and its size (without ContactDepth).
---@param tool Tool
---@param trace TraceResult
---@return Vector mins
---@return Vector maxs
---@return Vector size
local function place(tool, trace)
    local get = reader(tool);
    local size = readSize(get);
    local mins, maxs = WLWater.Placement(trace, size, readOffset(get, size));
    return mins, maxs, size;
end

if CLIENT then
    language.Add("tool.waterleveler.name", "Water Volume");
    language.Add("tool.waterleveler.desc", "Create a water volume that behaves like real water");
    language.Add("tool.waterleveler.left", "Create a water volume");
    language.Add("tool.waterleveler.right", "Create a water volume parented to the entity you are looking at");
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
        name = "right"
    },
    {
        name = "reload"
    }
};

function TOOL:Reload(trace)
    if not trace.Hit then return false; end
    local mins, maxs = place(self, trace);
    -- Only respond when something is in reach (the server removes it).
    if CLIENT then return WLWater.AnyInBox(mins, maxs); end
    local ply = self:GetOwner();
    if not WLWater.RemoveInBox then
        ply:ChatPrint("[waterleveler] the water module is not loaded");
        return false;
    end

    if not WLWater.Allowed(ply) then
        ply:ChatPrint("[waterleveler] only superadmins can remove water volumes");
        return false;
    end
    return WLWater.RemoveInBox(mins, maxs) > 0;
end

---@param tool Tool
---@param trace TraceResult
---@param parent Entity? the entity the new volume follows
---@return boolean
local function create(tool, trace, parent)
    local ply = tool:GetOwner();
    if not WLWater.Spawn then
        ply:ChatPrint("[waterleveler] the water module is not loaded");
        return false;
    end

    if not WLWater.Allowed(ply) then
        ply:ChatPrint("[waterleveler] only superadmins can create water volumes");
        return false;
    end

    local get = reader(tool);
    local mins, maxs, size = place(tool, trace);
    local points, _, _, _, _, _, hulls = readShape(tool:GetClientInfo("shape"), size, get("pitch"), get("yaw"), get("roll"));
    ---@type table<string, any>
    local fluidOptions = {
        aerodynamics = get("fluid_aero") ~= 0
    };

    for name in pairs(fluidLimits) do
        -- As text: an older client has none of some, which leaves the fluid its default.
        fluidOptions[name] = tool:GetClientInfo(fluidConvar(name));
    end

    local opts = {
        tool = true,
        parent = parent,
        liquid = tool:GetClientInfo("liquid"), -- the spawn functions normalize it
        fluid = tool:GetClientNumber("fluid", 1) ~= 0,
        fluidOptions = WLWater.CleanFluid(fluidOptions),
        material = tool:GetClientInfo("material"),
        look = readLook(get),
    };

    local id, err;
    if points then
        local centre = (mins + maxs) * 0.5;
        local moved = {};
        for h, list in ipairs(hulls or {points}) do
            moved[h] = {};
            for i, p in ipairs(list) do
                moved[h][i] = p + centre;
            end
        end

        id, err = WLWater.SpawnHullGroup(ply, moved, opts);
    else
        id, err = WLWater.Spawn(ply, mins, maxs, opts);
    end

    if not id then
        ply:ChatPrint("[waterleveler] could not create the volume: " .. tostring(err));
        return false;
    end
    return true;
end

---@param trace TraceResult
---@return boolean
function TOOL:LeftClick(trace)
    if not trace.Hit then return false; end
    if CLIENT then return true; end
    return create(self, trace);
end

---@param trace TraceResult
---@return boolean
function TOOL:RightClick(trace)
    local ent = trace.Entity;
    if not trace.Hit or ent == nil or not IsValid(ent) then return false; end
    if CLIENT then return true; end
    return create(self, trace, ent);
end

if CLIENT then
    local rowHeight = 20;
    local controlHeight = 22; -- the Liquid and Material rows
    -- A full row with a label (not the form's label and control pair, which sizes the control itself).
    local function labelledRow(text)
        local row = vgui.Create("DPanel");
        row:SetPaintBackground(false);
        row:SetTall(controlHeight);
        local label = vgui.Create("DLabel", row);
        label:SetText(text);
        label:SetDark(true);
        label:Dock(LEFT);
        label:SetWide(100);
        return row;
    end

    local function comboRow(text)
        local row = labelledRow(text);
        local combo = vgui.Create("DComboBox", row);
        combo:Dock(FILL);
        combo:SetSortItems(false);
        return row, combo;
    end

    -- A slider with two ends, between -max and max, for the convars `from` and `to`. Its scale is cubic:
    -- most distances that are of use are small.
    ---@param text string
    ---@param from string
    ---@param to string
    ---@param max number
    ---@return DPanel
    local function rangeRow(text, from, to, max)
        local row = vgui.Create("DPanel");
        row:SetPaintBackground(false);
        row:SetTall(50);
        local label = vgui.Create("DLabel", row);
        label:SetText(text);
        label:SetDark(true);
        label:Dock(TOP);
        label:SetTall(16);
        local ends = {GetConVar(from), GetConVar(to)};
        for i, side in ipairs({LEFT, RIGHT}) do
            local number = vgui.Create("DNumberWang", row);
            number:Dock(side);
            number:DockMargin(0, 0, 0, 14);
            number:SetWide(52);
            number:SetDecimals(0);
            number:SetMinMax(-max, max);
            number:HideWang();
            number:SetConVar(i == 1 and from or to);
            -- It has one of its own, which does not follow the convar.
            ---@diagnostic disable-next-line: inject-field
            number.Think = number.ConVarNumberThink;
        end

        local track = vgui.Create("DPanel", row);
        track:Dock(FILL);
        track:SetCursor("hand");
        local margin, line = 18, 10; -- room beside the track for the names, and how far down it is
        local held;
        local function knob(i)
            local part = ends[i]:GetFloat() / max;
            return margin + (track:GetWide() - 2 * margin) * (0.5 + 0.5 * (part < 0 and -1 or 1) * math.abs(part) ^ (1 / 3));
        end

        local function drag(x)
            local part = math.Clamp(2 * (x - margin) / math.max(1, track:GetWide() - 2 * margin) - 1, -1, 1);
            local value = math.Round(part ^ 3 * max);
            -- Neither end goes past the other.
            if held == 1 then
                value = math.min(value, ends[2]:GetInt() - 1);
            else
                value = math.max(value, ends[1]:GetInt() + 1);
            end

            value = math.Clamp(value, -max, max);
            if value ~= ends[held]:GetInt() then RunConsoleCommand(held == 1 and from or to, value); end
        end

        ---@diagnostic disable-next-line: inject-field
        track.OnMousePressed = function(self)
            local x = self:CursorPos();
            local a, b = knob(1), knob(2);
            held = (x < a or x - a < b - x) and 1 or 2;
            self:MouseCapture(true);
            drag(x);
        end;

        ---@diagnostic disable-next-line: inject-field
        track.OnMouseReleased = function(self)
            held = nil;
            self:MouseCapture(false);
        end;

        ---@diagnostic disable-next-line: inject-field
        track.OnCursorMoved = function(_, x) if held then drag(x); end end;
        local knobColor, nameColor = Color(40, 130, 220), Color(60, 60, 60);
        local function drawKnob(x, name, at)
            draw.RoundedBox(5, x - 5, line - 5, 10, 10, knobColor);
            draw.SimpleText(name, "DermaDefault", at, line + 7, nameColor, TEXT_ALIGN_CENTER);
        end

        ---@diagnostic disable-next-line: inject-field
        track.Paint = function(_, w)
            local a, b = knob(1), knob(2);
            local middle = (a + b) * 0.5;
            surface.SetDrawColor(150, 150, 150);
            surface.DrawRect(margin, line - 1, w - 2 * margin, 2);
            surface.SetDrawColor(knobColor);
            surface.DrawRect(a, line - 2, b - a, 4);
            -- Side by side, the names would be on top of each other.
            drawKnob(a, "Start", math.min(a, middle - 15));
            drawKnob(b, "End", math.max(b, middle + 15));
        end;
        return row;
    end

    -- Ties a dropdown, whose options carry the convar's values as their data, to the convar:
    -- picking an option sets it, and setting it any other way picks the option.
    ---@param combo DComboBox
    ---@param convar string
    ---@param parse fun(value: string): any
    local function bindDropdown(combo, convar, parse)
        local syncing = false;
        ---@diagnostic disable-next-line: inject-field
        combo.OnSelect = function(_, _, _, data) if not syncing then RunConsoleCommand(convar, data); end end;
        cvars.AddChangeCallback(convar, function(_, _, value)
            if not IsValid(combo) then return; end
            value = parse(value);
            if select(2, combo:GetSelected()) == value then return; end
            local id = 1;
            while combo:GetOptionData(id) ~= nil do
                if combo:GetOptionData(id) == value then
                    syncing = true;
                    combo:ChooseOptionID(id);
                    syncing = false;
                    return;
                end

                id = id + 1;
            end
        end, convar .. "_dropdown");
    end

    -- A dropdown for a convar that is a number, with its choices as {text, number}.
    ---@param text string
    ---@param convar string
    ---@param tooltip string
    ---@param choices table
    ---@return DPanel
    local function modeRow(text, convar, tooltip, choices)
        local row, combo = comboRow(text);
        combo:SetTooltip(tooltip);
        local now = GetConVar(convar):GetInt();
        for _, choice in ipairs(choices) do
            combo:AddChoice(choice[1], choice[2], choice[2] == now);
        end

        bindDropdown(combo, convar, function(value) return math.floor(tonumber(value) or 0); end);
        return row;
    end

    -- The density and the material follow the liquid; nothing else of the fluid does.
    cvars.AddChangeCallback("waterleveler_liquid", function(_, _, value)
        local liquid = WLWater.IsSlime(value) and "slime" or "water";
        GetConVar("waterleveler_fluid_density"):SetInt(WLWater.LiquidDensity(liquid));
        RunConsoleCommand("waterleveler_material", WLWater.DefaultMaterial(liquid));
    end, "waterleveler_liquid_defaults");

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

        -- What the selected material can have instead of its own (WLWater.LookSupport), and what shows it.
        local support = {};
        local syncs = {};
        local lookForm = vgui.Create("DForm", panel);
        local function refresh()
            if not IsValid(panel) then return; end
            support = WLWater.LookSupport(GetConVar("waterleveler_material"):GetString()) or {};
            for _, sync in ipairs(syncs) do
                sync();
            end

            for _, t in ipairs(toggled) do
                local row = t.ctrl:GetParent();
                if IsValid(row) and row ~= panel then row:SetVisible(t.visible()); end
            end

            -- A form takes the height its rows had before they moved: once to move them, once to fit.
            for _, form in ipairs({lookForm, lookForm, panel}) do
                form:InvalidateLayout(true);
            end
        end

        local function flag(convar)
            return GetConVar("waterleveler_" .. convar):GetBool();
        end

        local function largest()
            return math.max(GetConVar("waterleveler_size_x"):GetFloat(), GetConVar("waterleveler_size_y"):GetFloat(), GetConVar("waterleveler_size_z"):GetFloat());
        end

        local offsets = {};
        local function updateOffsetRange()
            local max = largest();
            for axis, sl in pairs(offsets) do
                if IsValid(sl) then
                    sl:SetMin(-max);
                    sl:SetMax(max);
                    local cur = GetConVar("waterleveler_offset_" .. axis):GetFloat();
                    if math.abs(cur) > max then RunConsoleCommand("waterleveler_offset_" .. axis, math.Clamp(cur, -max, max)); end
                end
            end
        end

        -- The shape: a full row like Liquid.
        local shapeRow, shape = comboRow("Shape");
        local chosen = GetConVar("waterleveler_shape"):GetString():lower();
        for _, name in ipairs(WLWater.Shapes) do
            shape:AddChoice(WLWater.ShapeNames[name], name, name == chosen);
        end

        bindDropdown(shape, "waterleveler_shape", string.lower);
        panel:AddItem(shapeRow);
        -- Sets all three axes at once.
        local all = numSlider("All axes", "", minSize, maxSize, 0);
        all:SetValue(largest());
        ---@diagnostic disable-next-line: inject-field
        all.OnValueChanged = function(_, value)
            value = math.Round(value);
            for _, axis in ipairs({"x", "y", "z"}) do
                if GetConVar("waterleveler_size_" .. axis):GetInt() ~= value then RunConsoleCommand("waterleveler_size_" .. axis, value); end
            end

            timer.Simple(0, updateOffsetRange);
        end;

        for _, axis in ipairs({{"x", "Width (X)"}, {"y", "Length (Y)"}, {"z", "Height (Z)"}}) do
            local sl = numSlider(axis[2], "waterleveler_size_" .. axis[1], minSize, maxSize, 0);
            ---@diagnostic disable-next-line: inject-field
            sl.OnValueChanged = function() timer.Simple(0, updateOffsetRange); end;
        end

        panel:ControlHelp("The muffled underwater explosion sound needs the blast to be more than 128 units below the surface.\nThe client looks up to 512 units.");
        for _, axis in ipairs({"x", "y", "z"}) do
            offsets[axis] = numSlider("Offset (" .. axis:upper() .. ")", "waterleveler_offset_" .. axis, -maxSize, maxSize, 0);
        end

        updateOffsetRange();
        numSlider("Pitch (degrees)", "waterleveler_pitch", -180, 180, 0);
        numSlider("Yaw (degrees)", "waterleveler_yaw", -180, 180, 0);
        numSlider("Roll (degrees)", "waterleveler_roll", -180, 180, 0);
        panel:CheckBox("Buoyancy and currents", "waterleveler_fluid");
        local function buoyant()
            return flag("fluid");
        end

        local function fluidSlider(label, name, decimals)
            local limit = fluidLimits[name];
            showWhen(numSlider(label, "waterleveler_" .. fluidConvar(name), limit[1], limit[2], decimals or 3), buoyant);
        end

        fluidSlider("Density (kg/m³)", "density", 1);
        showWhen(panel:ControlHelp("Denser water floats props higher. 0 leaves them alone, and less pushes them down."), buoyant);
        fluidSlider("Damping (drag)", "damping");
        fluidSlider("Friction (skin drag)", "friction");
        fluidSlider("Torque factor", "torque");
        fluidSlider("Viscosity factor", "viscosity");
        fluidSlider("Viscosity input", "viscosityinput");
        showWhen(panel:ControlHelp("Water that props drag along. An input below 0 needs a viscosity factor at least as large."), buoyant);
        fluidSlider("Ball spin damping", "balldamping");
        showWhen(panel:CheckBox("Aerodynamic drag", "waterleveler_fluid_aero"), buoyant);
        fluidSlider("Current (X)", "currentx", 0);
        fluidSlider("Current (Y)", "currenty", 0);
        fluidSlider("Current (Z)", "currentz", 0);
        local liquidRow, liquid = comboRow("Liquid");
        local isSlime = WLWater.IsSlime(GetConVar("waterleveler_liquid"):GetString());
        liquid:AddChoice("Water", "water", not isSlime);
        liquid:AddChoice("Slime", "slime", isSlime);
        bindDropdown(liquid, "waterleveler_liquid", function(value) return WLWater.IsSlime(value) and "slime" or "water"; end);
        panel:AddItem(liquidRow);
        -- Material: a text entry and a button for the window with the materials of every game.
        local materialRow = labelledRow("Material");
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
        local fogRow = modeRow("Water fog", "waterleveler_water_fog", "Fog in the volume you are in or looking into. Enhanced: none outside the water; draws the scene a second time while you are in a volume.", {{"Enhanced", 2}, {"Enabled", 1}, {"Disabled", 0}});
        panel:AddItem(fogRow);
        panel:CheckBox("Underwater screen warp", "waterleveler_underwater_warp");
        panel:AddItem(modeRow("Fleck particles", "waterleveler_underwater_flecks", "The specks that float around you underwater. Enhanced: none outside the water.", {{"Enabled", 1}, {"Enhanced", 2}, {"Disabled", 0}}));
        -- While this section is open, its values replace those of the material.
        lookForm:SetLabel("Water customization");
        lookForm:SetExpanded(flag("look"));
        local toggleLook = lookForm.Toggle;
        ---@diagnostic disable-next-line: inject-field
        lookForm.Toggle = function(self)
            toggleLook(self);
            RunConsoleCommand("waterleveler_look", self:GetExpanded() and "1" or "0");
        end;

        cvars.AddChangeCallback("waterleveler_look", function(_, _, value) if IsValid(lookForm) then lookForm:DoExpansion(tobool(value)); end end, "waterleveler_panel_look");
        showWhen(lookForm, function() return next(support) ~= nil; end);
        local function supported(ctrl, name)
            showWhen(ctrl, function() return support[name] ~= nil; end);
        end

        local function colorMixer(text, name)
            local prefix = lookConvars[name];
            supported(lookForm:Help(text), name);
            local mixer = vgui.Create("DColorMixer");
            mixer:SetPalette(false);
            mixer:SetAlphaBar(false);
            mixer:SetTall(68);
            for _, channel in ipairs(channels) do
                mixer["SetConVar" .. channel:upper()](mixer, "waterleveler_" .. prefix .. "_" .. channel);
            end

            lookForm:AddItem(mixer);
            supported(mixer, name);
        end

        -- A slider that shows what the material has until it is moved, and a button that goes back to it.
        local function lookSlider(text, name)
            local var, limit = GetConVar("waterleveler_" .. lookConvars[name]), WLWater.LookLimits[name];
            local slider = lookForm:NumSlider(text, "", limit[1], limit[2], 3);
            slider:SetTall(rowHeight);
            local revert = vgui.Create("DImageButton", slider);
            revert:SetImage("icon16/arrow_undo.png");
            revert:SetTooltip("Back to the material's own");
            revert:Dock(RIGHT);
            revert:DockMargin(4, 2, 0, 2);
            revert:SetWide(16);
            local syncing = false;
            local function sync(force)
                if not IsValid(slider) then return; end
                revert:SetEnabled(var:GetString() ~= var:GetDefault());
                if slider:IsEditing() and not force then return; end
                syncing = true;
                local value = var:GetFloat();
                slider:SetValue(value < 0 and support[name] or value);
                syncing = false;
            end

            ---@diagnostic disable-next-line: inject-field
            slider.OnValueChanged = function(_, value) if not syncing then RunConsoleCommand(var:GetName(), math.Round(value, 3)); end end;
            ---@diagnostic disable-next-line: inject-field
            revert.DoClick = function()
                var:Revert();
                sync(true);
            end;

            cvars.AddChangeCallback(var:GetName(), function() sync(); end, "waterleveler_panel_look");
            syncs[#syncs + 1] = sync;
            supported(slider, name);
        end

        colorMixer("Fog color", "fogColor");
        local distance = rangeRow("Fog distance", "waterleveler_fog_start", "waterleveler_fog_end", WLWater.MaxFog);
        lookForm:AddItem(distance);
        supported(distance, "fogStart");
        colorMixer("Refraction", "refractColor");
        lookSlider("Refraction distortion", "refractAmount");
        colorMixer("Reflection", "reflectColor");
        lookSlider("Reflection distortion", "reflectAmount");
        lookSlider("Ripple size", "rippleSize");
        lookSlider("Ripple speed", "rippleSpeed");
        panel:AddItem(lookForm);
        -- Debug (minimized): these only change what this client draws, for every volume, in fixed
        -- colors (blue water, green slime).
        local debugForm = vgui.Create("DForm", panel);
        debugForm:SetLabel("Debug");
        local function debugActive()
            for _, name in ipairs(debugOptions) do
                local var = GetConVar("waterleveler_" .. name);
                if var:GetString() ~= var:GetDefault() then return true; end
            end
            return false;
        end

        -- The section stays open while any of its options is changed, so none is forgotten.
        debugForm:SetExpanded(debugActive());
        local baseToggle = debugForm.Toggle;
        ---@diagnostic disable-next-line: inject-field
        debugForm.Toggle = function(self)
            if self:GetExpanded() and debugActive() then return; end
            baseToggle(self);
        end;

        for _, name in ipairs(debugOptions) do
            cvars.AddChangeCallback("waterleveler_" .. name, function() timer.Simple(0, function() if IsValid(debugForm) and debugActive() then debugForm:SetExpanded(true); end end); end, "waterleveler_debug_panel_" .. name);
        end

        debugForm:CheckBox("Draw every volume as a solid color", "waterleveler_debug_fill");
        local props = debugForm:CheckBox("DX12: keep props behind water visible", "waterleveler_debug_dx12_props");
        props:SetTooltip("shaderapidx12 hides props behind what writes depth, so the water does not. Only matters with that renderer.");
        local outlineRow, debugOutline = comboRow("Outline");
        local outlineNow = GetConVar("waterleveler_debug_outline"):GetInt();
        for mode, name in ipairs({"Disabled", "Always visible", "Fade behind geometry", "Hide when blocked"}) do
            debugOutline:AddChoice(name, mode - 1, mode - 1 == outlineNow);
        end

        -- The renderer reads the convar with GetInt: a fraction means its integer part.
        bindDropdown(debugOutline, "waterleveler_debug_outline", function(value) return math.floor(tonumber(value) or 0); end);
        debugForm:AddItem(outlineRow);
        -- A server setting (replicated): changing it needs the server console (rcon on a dedicated server).
        local removeAny = debugForm:CheckBox("Reload can remove Lua-created volumes", "waterleveler_debug_remove_any");
        removeAny:SetTooltip("waterleveler_debug_remove_any: by default the tool only removes volumes it created");
        panel:AddItem(debugForm);
        local reset = panel:Button("Reset to defaults");
        ---@diagnostic disable-next-line: inject-field
        reset.DoClick = function()
            for name in pairs(defaults) do
                GetConVar("waterleveler_" .. name):Revert();
            end

            for _, name in ipairs({"water_fog", "underwater_warp", "underwater_flecks", unpack(debugOptions)}) do
                GetConVar("waterleveler_" .. name):Revert();
            end

            -- A server setting: like its checkbox, this only takes effect where the player may change it.
            local removeAnyVar = GetConVar("waterleveler_debug_remove_any");
            if removeAnyVar then RunConsoleCommand("waterleveler_debug_remove_any", removeAnyVar:GetDefault()); end
            all:SetValue(tonumber(defaults.size_x) or 128);
        end;

        for _, name in ipairs({"fluid", "material"}) do
            cvars.AddChangeCallback("waterleveler_" .. name, function() timer.Create("waterleveler_panel", 0, 1, refresh); end, "waterleveler_panel");
        end

        -- Tighter rows: the forms' items start with 10 units of padding above them.
        for _, form in ipairs({debugForm, lookForm, panel}) do
            ---@diagnostic disable-next-line: undefined-field
            for _, item in ipairs(form.Items or {}) do
                if IsValid(item) then item:DockPadding(10, 2, 10, 0); end
            end
        end

        lookForm:DockPadding(0, 0, 0, 6);
        debugForm:DockPadding(0, 0, 0, 2);
        -- A little more room above the Liquid and Material rows, the water
        -- options, the Debug section and the reset button.
        for _, ctrl in ipairs({liquidRow, materialRow, fogRow, lookForm, debugForm, reset}) do
            local row = ctrl:GetParent();
            if IsValid(row) then row:DockPadding(10, 8, 10, 0); end
        end

        refresh();
    end

    -- Preview: the volume drawn with the selected material where the player is looking.
    -- Handles are looked up once; a missing ConVar is retried on the next draw.
    local shapeCache = {};
    local handles = {};
    local function handle(name)
        local cv = handles[name];
        if not cv then
            cv = GetConVar("waterleveler_" .. name);
            handles[name] = cv;
        end
        return cv;
    end

    -- Runs every frame: a default is read only when the convar is missing.
    ---@param name string
    ---@return number
    local function convar(name)
        local cv = handle(name);
        return cv and cv:GetFloat() or tonumber(defaults[name]) or 0;
    end

    local previewSize, previewOffset = Vector(), Vector();
    local previewVolume = {};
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

    -- Where the player looks, when there is something to preview.
    ---@return TraceResult?
    local function aim()
        local ply = LocalPlayer();
        if not IsValid(ply) then return; end
        ---@type Weapon|{GetMode: fun(self: Weapon): string}
        local wep = ply:GetActiveWeapon();
        if not IsValid(wep) or wep:GetClass() ~= "gmod_tool" or wep:GetMode() ~= "waterleveler" then return; end
        if toolgunBusy(ply) then return; end
        local tr = ply:GetEyeTrace();
        if tr.Hit and not holdingProp(ply, tr) then return tr; end
    end

    -- Read again only when one of its convars has changed.
    local function updateLook()
        previewVolume.look = readLook(convar);
        if previewVolume.look then previewVolume.look.preview, previewVolume.look.key = true, WLWater.LookKey(previewVolume.look); end
    end

    cvars.AddChangeCallback("waterleveler_look", updateLook, "waterleveler_preview_look");
    for name in pairs(lookDefaults) do
        cvars.AddChangeCallback("waterleveler_" .. name, updateLook, "waterleveler_preview_look");
    end

    updateLook();
    -- Before the views are drawn: the preview can be their water.
    local function preview()
        local tr = aim();
        if not tr then return WLWater.SetPreview(); end
        local size = readSize(convar, previewSize);
        local mins, maxs = WLWater.Placement(tr, size, readOffset(convar, size, previewOffset));
        -- A shape other than an upright box: its faces (around the origin) and the box around it.
        -- Only the shape, size and angles decide them, so they are worked out again only when one
        -- of those changes; the preview itself follows the aim point every frame.
        local shapeCvar = handle("shape");
        local shapeName, pitch, yaw, roll = shapeCvar and shapeCvar:GetString() or "box", convar("pitch"), convar("yaw"), convar("roll");
        local c = shapeCache;
        if c.shapeName ~= shapeName or c.sx ~= size.x or c.sy ~= size.y or c.sz ~= size.z or c.pitch ~= pitch or c.yaw ~= yaw or c.roll ~= roll then
            c.shapeName, c.sx, c.sy, c.sz, c.pitch, c.yaw, c.roll = shapeName, size.x, size.y, size.z, pitch, yaw, roll;
            local points, key, faces, hullMins, hullMaxs, plane, hulls = readShape(shapeName, size, pitch, yaw, roll);
            -- A hull is drawn like the box: its bottom starts a little up, and a group is drawn
            -- without the joints between its hulls (the module cuts both).
            if points and hullMins and hullMaxs and type(faces) == "table" then faces = WLWater.GroupFaces(hulls or {points}, key, hulls and {} or faces, hullMins.z + WLWater.BottomGap(hullMins, hullMaxs)); end
            c.points, c.key, c.faces, c.hullMins, c.hullMaxs, c.surface, c.hulls = points, key, points and faces or nil, hullMins, hullMaxs, plane, hulls or points and {points};
            c.changes = (c.changes or 0) + 1;
        end

        local origin = (mins + maxs) * 0.5;
        if c.points then mins, maxs = origin + c.hullMins, origin + c.hullMaxs; end
        local v = previewVolume;
        v.mins, v.maxs, v.origin = mins, maxs, origin;
        local materialCvar = handle("material");
        v.shapeKey, v.changes, v.hulls = c.key, c.changes, c.hulls;
        v.material = materialCvar and materialCvar:GetString() or "";
        v.faces, v.grouped, v.surface = c.faces, c.hulls ~= nil and #c.hulls > 1, c.points and c.surface or nil;
        WLWater.SetPreview(v);
    end

    -- Hooked while the tool gun is set to this tool.
    local function toolChanged(_, _, mode)
        if mode == "waterleveler" then
            hook.Add("PreRender", "waterleveler_tool_preview", preview);
        else
            hook.Remove("PreRender", "waterleveler_tool_preview");
            WLWater.SetPreview();
        end
    end

    cvars.AddChangeCallback("gmod_toolmode", toolChanged, "waterleveler_tool_preview");
    toolChanged(nil, nil, GetConVar("gmod_toolmode"):GetString());
end
