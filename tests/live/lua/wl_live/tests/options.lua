-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- Every option by itself: what it takes, and what it makes of what it should not take.
local live = WLLive;
-- Text is 0 to a convar. None of these may get past the limits.
local wrong = {"", "abc", "nan", "inf", "-inf", "1e99", "-1e99"};
local function values(name)
    local convar = GetConVar(name);
    if not convar then return live.Equal(name .. " exists", false, true); end
    local before, default, min, max = convar:GetString(), convar:GetDefault(), convar:GetMin(), convar:GetMax();
    -- The saved settings write 0.1 as 0.100000.
    local function isDefault(text)
        return text == default or tonumber(default) ~= nil and math.abs((tonumber(text) or math.huge) - tonumber(default)) < 1e-6;
    end

    live.Equal(name .. " starts at its default", isDefault(before), true);
    if tonumber(default) then
        live.Equal(name .. " has limits", min ~= nil and max ~= nil, true);
        if min and max then
            convar:SetString(tostring(min));
            live.Near(name .. " at its lowest", convar:GetFloat(), min, 1e-3);
            convar:SetString(tostring(max));
            live.Near(name .. " at its highest", convar:GetFloat(), max, 1e-3);
            convar:SetString(tostring(min - 1));
            live.Near(name .. " below its lowest", convar:GetFloat(), min, 1e-3);
            convar:SetString(tostring(max + 1));
            live.Near(name .. " above its highest", convar:GetFloat(), max, 1e-3);
            for _, text in ipairs(wrong) do
                convar:SetString(text);
                local value = convar:GetFloat();
                live.Equal(("%s within its limits after \"%s\" (%s)"):format(name, text, value), value >= min - 1e-3 and value <= max + 1e-3, true);
            end
        end
    end

    convar:Revert();
    live.Equal(name .. " reset", isDefault(convar:GetString()), true);
    convar:SetString(before);
end

local function each(list)
    for _, name in ipairs(list) do
        values(name);
        live.Wait();
    end
end

live.Client("options.client", "gm_flatgrass", {"only set: client convars"}, function() end, function()
    each(live.convars);
    each(live.request.convars.client);
end);

live.Server("options.server", "gm_flatgrass", {"only set: server convars"}, function() each(live.request.convars.server); end);
live.Server("options.fluid", "gm_flatgrass", {"WLWater.CleanFluid", "WLWater.FluidLimits", "waterleveler.CheckFluid"}, function()
    -- Written out again, so that a changed limit is noticed.
    local limits = {
        density = {-3000, 3000},
        damping = {-10, 10},
        friction = {-10, 10},
        torque = {-10, 10},
        viscosity = {-0.1, 10},
        viscosityinput = {-10, 10},
        balldamping = {-1, 1},
        currentx = {-1000, 1000},
        currenty = {-1000, 1000},
        currentz = {-1000, 1000}
    };

    for name in pairs(WLWater.FluidLimits) do
        live.Equal(name .. " is known to this test", limits[name] ~= nil, true);
    end

    for name, limit in pairs(limits) do
        for i, beyond in ipairs({limit[1] - 1, limit[2] + 1}) do
            local clean = WLWater.CleanFluid({
                [name] = beyond
            });

            live.Near(name .. (i == 1 and " below" or " above"), clean[name], limit[i], 1e-6);
            if name == "viscosityinput" and i == 1 then
                -- Below 0 it needs as much viscosity, or the water's speed grows without end.
                live.Equal("viscosity input below 0 alone is refused", waterleveler.CheckFluid(clean) == true, false);
                clean.viscosity = 10;
            end

            live.Equal(("%s %g is accepted"):format(name, limit[i]), waterleveler.CheckFluid(clean) == true, true);
        end

        for _, value in ipairs({0 / 0, "text", {}}) do
            live.Equal(name .. " of no number", WLWater.CleanFluid({
                [name] = value
            })[name], nil);
        end

        live.Equal(name .. " nan is refused", waterleveler.CheckFluid({
            [name] = 0 / 0
        }) == true, false);
    end
end);
