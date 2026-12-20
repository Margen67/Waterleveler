-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- The materials the material window lists by default, by game: the ones that make sense for a
-- liquid. `water` and `slime` are for that liquid only, `either` for both. Names are relative to
-- materials/, without .vmt; one that the game does not have is left out of the list.
WLWater = WLWater or {};
--- `folders` are the game's search paths (a game can be several: Half-Life 2 and its episodes),
--- `icon` is shown in the window's game list, and `always` shows the game even when it is not
--- mounted (Garry's Mod itself includes Counter-Strike: Source's textures). `base` marks the games
--- whose materials are in every other game's search paths too: another game's full list leaves
--- them out, so each one is listed under its own game only.
WLWater.MaterialGames = {
    {
        key = "garrysmod",
        base = true,
        title = "Garry's Mod",
        folders = {"MOD"},
        icon = "games/16/garrysmod.png",
        always = true,
        water = {"gm_construct/water", "gm_construct/water_13", "gm_construct/water_dx7", "model/spawn_effect"},
    },
    {
        key = "hl2",
        base = true,
        title = "Half-Life 2 & Episodes",
        folders = {"hl2", "episodic", "ep2", "lostcoast"},
        icon = "games/16/hl2.png",
        water = {"dev/dev_water2", "dev/dev_water3", "dev/dev_water4", "dev/dev_water5", "effects/water_warp01", "effects/water_warp01_dx8", "glass/glasswindow_refract01c", "lostcoast/nature/water_ati", "models/shadertest/predator", "models/shadertest/shader3", "nature/sewer_water001", "nature/sewer_waterdarkfog", "nature/sewer_waterdarkfog2", "nature/sewer_waterdarkfog_dx70", "nature/water_canals03", "nature/water_canals03_dx70", "nature/water_canals_cheap001", "nature/water_canals_city", "nature/water_canals_city_murky", "nature/water_canals_city_murky_dx70", "nature/water_canals_water2", "nature/water_canals_water2_dx70", "nature/water_canals_water_clear", "nature/water_canals_water_murky", "nature/water_coast01", "nature/water_coast02", "nature/water_coast03", "nature/water_coast04", "nature/water_coast05", "nature/water_dx70", "nature/water_lowdirty001", "nature/water_lowdirty002", "nature/water_lowmurkref", "nature/water_movingplane", "nature/water_riverbed01", "nature/water_pretty1", "nature/water_riverbed01_dx8", "nature/water_riverbed02", "nature/water_riverbed02_dx8", "nature/water_riverbed03", "nature/water_riverbed04", "nature/water_riverbed04_dx8", "nature/water_silo_01", "nature/water_tunnels01", "nature/water_tunnels01_dx8", "nature/water_wasteland002a", "nature/water_wasteland002b", "nature/water_wasteland002c", "nature/water_wasteland002d", "perftest/water_pretty1"},
        slime = {"models/props_c17/frostedglass_01a", "nature/toxicslime002a", "nature/toxicslime002a_dx70", "nature/water_canals_cheap001_dx70", "nature/water_canals_city_dx70", "nature/water_canals_water_murky_dx70", "nature/water_movingplane_dx70", "nature/water_lowdirty001_dx70", "nature/water_lowmurkref_dx70"},
        either = {"effects/tp_refract", "models/props_combine/com_shield001a", "models/props_combine/stasisshield_sheet", "models/props_combine/tprings_globe", "models/props_lab/Tank_Glass001", "models/shadertest/shader4"},
    },
    {
        key = "cstrike",
        base = true,
        title = "Counter-Strike: Source",
        folders = {"cstrike"},
        icon = "games/16/cstrike.png",
        always = true,
        water = {"de_aztec/swampground_blend", "de_nuke/nukwater_movingplane", "liquids/aztecwater", "liquids/infernowater", "liquids/militiawater", "liquids/militiawater_dx70", "liquids/water_pretty1"},
        slime = {"de_nuke/nukwater_movingplane_dx70", "cs_havana/swampdirt01", "cs_havana/swampground01a"},
    },
    {
        key = "tf",
        title = "Team Fortress 2",
        folders = {"tf"},
        icon = "games/16/tf.png",
        water = {"effects/water_warp_2fort", "effects/water_warp_well", "swamp/water/water_murky", "swamp/water/water_swamp", "water/water_2fort", "water/water_2fort_dx80", "water/water_doublecross", "water/water_hydro_cheap", "water/water_hydro_cheap_dx80", "water/water_moon_redbase", "water/water_powerhouse", "water/water_sawmill", "water/water_underworld", "water/water_underworld2", "water/water_well", "water/water_well_dx80"},
        either = {"water/water_island_dx80"},
    },
    {
        key = "portal2",
        title = "Portal 2",
        folders = {"portal2"},
        icon = "games/16/portal2.png",
        slime = {"nature/water_bottomless_pit_01", "nature/water_glados_01"},
    },
};

--- Games that are never listed.
WLWater.MaterialGamesHidden = {
    hl2mp = true
};

--- The materials at the top of the window, below "Solid color" and above the game's own
--- (not shown while searching, and not listed again below). Returns a list of material names.
--- The default comes first; the dark sewer water is only a water material.
---@param liquid string
---@return string[]
function WLWater.PinnedMaterials(liquid)
    local list = {WLWater.DefaultMaterial(liquid)};
    if liquid ~= "slime" then list[#list + 1] = "nature/sewer_waterdarkfog_dx70"; end
    return list;
end
