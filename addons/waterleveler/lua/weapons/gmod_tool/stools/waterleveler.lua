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
    liquid = "water", -- "water" or "slime": the contents, and what the density and colours are reset to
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
    material = "nature/water_movingplane",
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
local debugOptions = {"debug_fill", "debug_outline"};
local minSize, maxSize = 1, 32768;
-- The material that means "no material: one translucent colour" (color_*).
local solidMaterial = "Solid color";
local function isSolid(material)
    return string.lower(string.Trim(material)) == string.lower(solidMaterial);
end

local fluidLimits = WLWater.FluidLimits;
-- The numeric convars have limits: the console can't set a value outside them.
-- (Created here, before the tool registers TOOL.ClientConVar, which would
-- otherwise create them without limits.)
if CLIENT then
    local limits = {
        pitch = {-180, 180},
        yaw = {-180, 180},
        roll = {-180, 180},
        size_x = {minSize, maxSize},
        size_y = {minSize, maxSize},
        size_z = {minSize, maxSize},
        offset_x = {-maxSize, maxSize},
        offset_y = {-maxSize, maxSize},
        offset_z = {-maxSize, maxSize},
        fluid = {0, 1},
        fluid_density = fluidLimits.density,
        fluid_damping = fluidLimits.damping,
        fluid_friction = fluidLimits.friction,
        fluid_torque = fluidLimits.torque,
        fluid_viscosity = fluidLimits.viscosity,
        fluid_viscosityinput = fluidLimits.viscosityinput,
        fluid_balldamping = fluidLimits.balldamping,
        fluid_aero = {0, 1},
        fluid_current_x = fluidLimits.currentx,
        fluid_current_y = fluidLimits.currenty,
        fluid_current_z = fluidLimits.currentz,
        color_r = {0, 255},
        color_g = {0, 255},
        color_b = {0, 255},
        color_a = {0, 255},
        outline = {0, 1},
        outline_r = {0, 255},
        outline_g = {0, 255},
        outline_b = {0, 255},
        outline_a = {0, 255},
    };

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
    if CLIENT then
        -- Only respond when something is in reach (the server removes it).
        if not WLWater or not WLWater.AnyInBox then return true; end
        local size = readSize(function(name) return self:GetClientNumber(name); end);
        local mins, maxs = WLWater.Placement(trace, size, readOffset(function(name) return self:GetClientNumber(name); end, size));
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
        return self:GetClientNumber(name);
    end

    local size = readSize(get);
    local mins, maxs = WLWater.Placement(trace, size, readOffset(get, size));
    return WLWater.RemoveInBox(mins, maxs) > 0;
end

---@param tool Tool
---@param trace TraceResult
---@param parent Entity? the entity the new volume follows
---@return boolean
local function create(tool, trace, parent)
    local ply = tool:GetOwner();
    if not WLWater or not WLWater.Spawn then
        ply:ChatPrint("[waterleveler] the water module is not loaded");
        return false;
    end

    if not WLWater.Allowed(ply) then
        ply:ChatPrint("[waterleveler] only superadmins can create water volumes");
        return false;
    end

    local function get(name)
        return tool:GetClientNumber(name);
    end

    local size = readSize(get);
    local mins, maxs = WLWater.Placement(trace, size, readOffset(get, size));
    local localPoints, _, _, _, _, _, localHulls = readShape(tool:GetClientInfo("shape"), size, get("pitch"), get("yaw"), get("roll"));
    local material = tool:GetClientInfo("material");
    local solid = isSolid(material);
    local opts = {
        tool = true,
        parent = parent,
        liquid = tool:GetClientInfo("liquid"), -- the spawn functions normalize it
        fluid = tool:GetClientNumber("fluid", 1) ~= 0,
        fluidOptions = WLWater.CleanFluid({
            density = tool:GetClientInfo("fluid_density"), -- "" (the liquid's) from an older client
            damping = tool:GetClientNumber("fluid_damping", 0.01),
            friction = tool:GetClientNumber("fluid_friction", 0.05),
            torque = tool:GetClientNumber("fluid_torque", 0.01),
            viscosity = tool:GetClientNumber("fluid_viscosity"),
            viscosityinput = tool:GetClientNumber("fluid_viscosityinput", 0.1),
            balldamping = tool:GetClientNumber("fluid_balldamping", 0.01),
            aerodynamics = tool:GetClientNumber("fluid_aero") ~= 0,
            currentx = tool:GetClientNumber("fluid_current_x"),
            currenty = tool:GetClientNumber("fluid_current_y"),
            currentz = tool:GetClientNumber("fluid_current_z"),
        }),
        material = solid and "" or material,
        solid = solid,
        color = readColor(get, "color"),
        outline = tool:GetClientNumber("outline") ~= 0,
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

        id, err = WLWater.SpawnHullGroup(ply, hulls, opts);
    elseif localPoints then
        local centre = (mins + maxs) * 0.5;
        local points = {};
        for i, p in ipairs(localPoints) do
            points[i] = p + centre;
        end

        id, err = WLWater.SpawnHull(ply, points, opts);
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
    -- A full row: a label and a dropdown (not the form's label and control pair, which sizes the
    -- control itself).
    local function comboRow(text)
        local row = vgui.Create("DPanel");
        row:SetPaintBackground(false);
        row:SetTall(controlHeight);
        local label = vgui.Create("DLabel", row);
        label:SetText(text);
        label:SetDark(true);
        label:Dock(LEFT);
        label:SetWide(100);
        local combo = vgui.Create("DComboBox", row);
        combo:Dock(FILL);
        combo:SetSortItems(false);
        return row, combo;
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

    -- The density, the colours and the material follow the liquid; nothing else of the fluid does.
    cvars.AddChangeCallback("waterleveler_liquid", function(_, _, value)
        local liquid = WLWater.IsSlime(value) and "slime" or "water";
        GetConVar("waterleveler_fluid_density"):SetInt(WLWater.LiquidDensity(liquid));
        local r, g, b = WLWater.LiquidColor(liquid);
        -- A real material (not the solid colour) goes back to the liquid's own.
        if not isSolid(GetConVar("waterleveler_material"):GetString()) then RunConsoleCommand("waterleveler_material", WLWater.DefaultMaterial(liquid)); end
        for prefix, alpha in pairs({
            color = WLWater.LiquidAlpha(liquid),
            outline = 255
        }) do
            RunConsoleCommand("waterleveler_" .. prefix .. "_r", r);
            RunConsoleCommand("waterleveler_" .. prefix .. "_g", g);
            RunConsoleCommand("waterleveler_" .. prefix .. "_b", b);
            RunConsoleCommand("waterleveler_" .. prefix .. "_a", alpha);
        end
    end, "waterleveler_liquid_colours");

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

        local offsets = {};
        local function updateOffsetRange()
            local max = math.max(GetConVar("waterleveler_size_x"):GetFloat(), GetConVar("waterleveler_size_y"):GetFloat(), GetConVar("waterleveler_size_z"):GetFloat());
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
        all:SetValue(math.max(GetConVar("waterleveler_size_x"):GetFloat(), GetConVar("waterleveler_size_y"):GetFloat(), GetConVar("waterleveler_size_z"):GetFloat()));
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

        local function fluidSlider(label, convar, limit, decimals)
            showWhen(numSlider(label, "waterleveler_fluid_" .. convar, limit[1], limit[2], decimals), buoyant);
        end

        fluidSlider("Density (kg/m³)", "density", fluidLimits.density, 1);
        showWhen(panel:ControlHelp("Denser water floats props higher. 0 leaves them alone, and less pushes them down."), buoyant);
        fluidSlider("Damping (drag)", "damping", fluidLimits.damping, 3);
        fluidSlider("Friction (skin drag)", "friction", fluidLimits.friction, 3);
        fluidSlider("Torque factor", "torque", fluidLimits.torque, 3);
        fluidSlider("Viscosity factor", "viscosity", fluidLimits.viscosity, 3);
        fluidSlider("Viscosity input", "viscosityinput", fluidLimits.viscosityinput, 3);
        showWhen(panel:ControlHelp("Water that props drag along. An input below 0 needs a viscosity factor at least as large."), buoyant);
        fluidSlider("Ball spin damping", "balldamping", fluidLimits.balldamping, 3);
        showWhen(panel:CheckBox("Aerodynamic drag", "waterleveler_fluid_aero"), buoyant);
        fluidSlider("Current (X)", "current_x", fluidLimits.currentx, 0);
        fluidSlider("Current (Y)", "current_y", fluidLimits.currenty, 0);
        fluidSlider("Current (Z)", "current_z", fluidLimits.currentz, 0);
        local liquidRow, liquid = comboRow("Liquid");
        local isSlime = WLWater.IsSlime(GetConVar("waterleveler_liquid"):GetString());
        liquid:AddChoice("Water", "water", not isSlime);
        liquid:AddChoice("Slime", "slime", isSlime);
        bindDropdown(liquid, "waterleveler_liquid", function(value) return WLWater.IsSlime(value) and "slime" or "water"; end);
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
        local outline = panel:CheckBox("Outline", "waterleveler_outline");
        showWhen(colorMixer("outline"), function() return flag("outline"); end);
        local warp = panel:CheckBox("Underwater screen warp", "waterleveler_underwater_warp");
        local flecksRow, flecks = comboRow("Fleck particles");
        flecks:SetTooltip("The specks that float around you underwater. Enhanced: none outside the water.");
        local flecksNow = GetConVar("waterleveler_underwater_flecks"):GetInt();
        for _, choice in ipairs({{"Enabled", 1}, {"Enhanced", 2}, {"Disabled", 0}}) do
            flecks:AddChoice(choice[1], choice[2], choice[2] == flecksNow);
        end

        bindDropdown(flecks, "waterleveler_underwater_flecks", function(value) return math.floor(tonumber(value) or 2); end);
        panel:AddItem(flecksRow);
        -- Debug (minimized): these only change what this client draws, for every volume, in fixed
        -- colors (blue water, green slime) that ignore the colors above.
        local debugForm = vgui.Create("DForm", panel);
        debugForm:SetLabel("Debug");
        local function debugActive()
            for _, name in ipairs(debugOptions) do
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

        for _, name in ipairs(debugOptions) do
            cvars.AddChangeCallback("waterleveler_" .. name, function() timer.Simple(0, function() if IsValid(debugForm) and debugActive() then debugForm:SetExpanded(true); end end); end, "waterleveler_debug_panel_" .. name);
        end

        for _, slider in ipairs({{"Reflection strength", "waterleveler_envmap_strength", 0, 1, 2}, {"Reflection contrast", "waterleveler_envmap_contrast", 0, 1, 2}}) do
            local sl = debugForm:NumSlider(slider[1], slider[2], slider[3], slider[4], slider[5]);
            sl:SetTall(rowHeight);
        end

        debugForm:CheckBox("Draw every volume as a solid color", "waterleveler_debug_fill");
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

            GetConVar("waterleveler_underwater_warp"):Revert();
            GetConVar("waterleveler_underwater_flecks"):Revert();
            GetConVar("waterleveler_envmap_strength"):Revert();
            GetConVar("waterleveler_envmap_contrast"):Revert();
            for _, name in ipairs(debugOptions) do
                GetConVar("waterleveler_" .. name):Revert();
            end

            -- A server setting: like its checkbox, this only takes effect where the player may change it.
            local removeAnyVar = GetConVar("waterleveler_debug_remove_any");
            if removeAnyVar then RunConsoleCommand("waterleveler_debug_remove_any", removeAnyVar:GetDefault()); end
            all:SetValue(tonumber(defaults.size_x) or 128);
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

        refresh();
    end

    -- Preview: the volume drawn with the selected materials, plus an outline, where the player is looking.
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

    local function convar(name, default)
        local cv = handle(name);
        return cv and cv:GetFloat() or default;
    end

    -- Hooks that run every frame: no closures or tables are made in them.
    local function sizeConvar(name)
        return convar(name, 128);
    end

    local function offsetConvar(name)
        return convar(name, 0);
    end

    local previewFill, previewOutline = Color(0, 0, 0), Color(0, 0, 0); -- reused each draw
    local previewSize, previewOffset = Vector(), Vector();
    local previewVolume = {
        color = previewFill
    };

    local lastMaterial, lastSolid; -- isSolid of the last material seen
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
        local size = readSize(sizeConvar, previewSize);
        local mins, maxs = WLWater.Placement(tr, size, readOffset(offsetConvar, size, previewOffset));
        -- A shape other than an upright box: its faces (around the origin) and the box around it.
        -- Only the shape, size and angles decide them, so they are worked out again only when one
        -- of those changes; the preview itself follows the aim point every frame.
        local shapeCvar = handle("shape");
        local shapeName, pitch, yaw, roll = shapeCvar and shapeCvar:GetString() or "box", convar("pitch", 0), convar("yaw", 0), convar("roll", 0);
        local c = shapeCache;
        if c.shapeName ~= shapeName or c.sx ~= size.x or c.sy ~= size.y or c.sz ~= size.z or c.pitch ~= pitch or c.yaw ~= yaw or c.roll ~= roll then
            c.shapeName, c.sx, c.sy, c.sz, c.pitch, c.yaw, c.roll = shapeName, size.x, size.y, size.z, pitch, yaw, roll;
            local points, key, faces, hullMins, hullMaxs, plane, hulls = readShape(shapeName, size, pitch, yaw, roll);
            -- A hull is drawn like the box: its bottom starts ContactDepth up, and a group is drawn
            -- without the joints between its hulls (the module cuts both).
            if points and hullMins and type(faces) == "table" then faces = WLWater.GroupFaces(hulls or {points}, key, hulls and {} or faces, hullMins.z + WLWater.ContactDepth); end
            c.points, c.key, c.faces, c.hullMins, c.hullMaxs, c.surface, c.hulls = points, key, faces, hullMins, hullMaxs, plane, hulls;
        end

        local points, shapeKey, faces, hullMins, shapeSurface, shapeHulls = c.points, c.key, c.faces, c.hullMins, c.surface, c.hulls;
        local origin = (mins + maxs) * 0.5;
        if points then mins, maxs = origin + hullMins, origin + c.hullMaxs; end
        if WLWater.DrawVolume then
            local materialCvar = handle("material");
            local material = materialCvar and materialCvar:GetString() or "";
            if material ~= lastMaterial then lastMaterial, lastSolid = material, isSolid(material); end
            -- Only a solid-color preview uses the fill color.
            if lastSolid then previewFill.r, previewFill.g, previewFill.b, previewFill.a = convar("color_r", 90), convar("color_g", 190), convar("color_b", 255), convar("color_a", 110); end
            local v = previewVolume;
            v.mins, v.maxs, v.origin, v.shapeKey = mins, maxs, origin, shapeKey;
            v.material, v.solid = lastSolid and "" or material, lastSolid;
            v.faces, v.grouped, v.surface = points and faces or nil, shapeHulls ~= nil, points and shapeSurface or nil;
            WLWater.DrawVolume(v);
        end

        -- The guide outline uses the outline color picker's color: hidden by whatever is in front of
        -- it, with a fainter copy (a quarter of the opacity) showing through everything.
        previewOutline.r, previewOutline.g, previewOutline.b, previewOutline.a = convar("outline_r", 90), convar("outline_g", 190), convar("outline_b", 255), convar("outline_a", 255);
        if WLWater.DrawOutline then WLWater.DrawOutline(mins, maxs, previewOutline, points and faces or nil, hullMins, shapeKey); end
    end);
end
