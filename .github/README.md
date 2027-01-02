# waterleveler

Real, engine-level water volumes for Garry's Mod, made from Lua. A volume is not a trick
on top of the game: the engine itself treats it as water. It also lets you override the
water level of single entities.

It is a Rust binary module plus a Lua addon, for the default, dev and x86-64 branches of
the 64-bit game (Windows x64 and Linux x64). 32-bit Garry's Mod and macOS will never be
supported.

## What a volume does like real water

| Feature          | Details                                                                    |
|------------------|----------------------------------------------------------------------------|
| Swimming         | Players and NPCs swim, wade and drown; water level and its hooks work      |
| Splashes         | Bullets, grenades, props and players splash and make ripples               |
| Buoyancy         | Props float; density, drag, torque and viscosity are set per volume        |
| Currents         | Carry props and swimming players, in any direction                         |
| Explosions       | Underwater explosions use the water effect, with the muffled sound         |
| Bubble trails    | Bullets leave bubbles, kept inside the water (map water too)               |
| Moving water     | A volume can be parented to an entity and moves and turns with it          |
| Water or slime   | Slime has its own splashes, slower wading and physics material             |
| Underwater view  | Screen warp and muffled sound; fleck particles only in the water           |
| Multiplayer      | Clients that join later see every volume; undo and cleanup work            |
| Duplicator, saves | Volumes keep their shape and settings                                     |

Details of how each one works are in [NOTES.md](../docs/NOTES.md).

## Install

1. Download the build (CI artifact) or build it yourself (see below).
2. Copy the module files into `garrysmod/lua/bin/`. Garry's Mod does not load binary modules from an addon's `lua/bin`.
3. Copy the `addons/waterleveler` folder into `garrysmod/addons/`.
4. Every player who should see volumes correctly needs the **client** module too, because the server cannot send binary modules. Without it players see prediction errors and miss the effects their client makes.

| Platform | Realm  | File name                           |
|----------|--------|-------------------------------------|
| Windows  | server | `gmsv_waterlevelercore_win64.dll`   |
| Windows  | client | `gmcl_waterlevelercore_win64.dll`   |
| Linux    | server | `gmsv_waterlevelercore_linux64.dll` |
| Linux    | client | `gmcl_waterlevelercore_linux64.dll` |

The Linux files really end in `.dll`; Garry's Mod's module loader expects that.

`build.sh` (Linux) and `build.ps1` (Windows) do steps 2 and 3. They delete the installed addon first.
On Linux the default target is the dedicated server (`~/.local/share/Steam/steamapps/common/GarrysModDS/garrysmod`, or the `GarrysMod` folder if that is missing). Set `GMOD_DIR` to use another.

## Water Volume tool

Tools tab > Construction > **Water Volume**.

| Control        | What it does                                                          |
|----------------|-----------------------------------------------------------------------|
| Left click     | Create a volume where you aim; it rests on the surface you aim at     |
| Right click    | The same, parented to the entity you look at                          |
| Reload         | Remove every volume that touches the preview                          |
| Shape          | Box, triangle, diamond, slope, or the groups L, staircase, U and ring |
| Size, Offset, Pitch, Yaw, Roll | Size per axis (or all at once), an offset per axis, and the shape turned on every axis |
| Liquid         | Water or slime                                                        |
| Buoyancy and currents | Props float and currents carry props and players; density (set by the liquid you choose), damping, friction, torque, viscosity, viscosity input, ball spin damping, aerodynamics and the current on each axis. Off hides them and keeps their values |
| Material       | A text box and a `...` button that opens a window: a list of materials (a preview and the name) for all games or one chosen in its dropdown, by default the ones that suit the liquid, or every material with `Show all`. A click shows the material in the tool at once, a double-click keeps it, closing the window any other way puts the old one back. Starts with a few usual materials and `Nothing` |
| Water customization | Closed at first. While it is open, its fog color, fog distance (where the fog starts and ends), refraction and reflection color, refraction and reflection distortion (0-10), ripple size (0.1-10x) and ripple speed (0-10x) replace the material's. The arrow beside a slider goes back to the material's own value. Settings a material has no use for are hidden, and the whole section is for materials that are not real water |

A box with no pitch, yaw or roll is the plain box volume. Any other shape is a hull (see `AddHull` below): it is placed as if it were its box (the Size box, resting against what you aim at), then turned (pitch, yaw, roll, like an `Angle`) around the middle of that box, so a turned shape can reach slightly past the surface it rests on. `WLWater.ShapeHull(shape, size, pitch, yaw, roll)` (shared) returns the points, faces, box and surface plane of a preset around the origin. Shapes that need more than these presets are made with `WLWater.SpawnHull`.

Only superadmins can create volumes (anyone in singleplayer and for the listen server host).

## Lua API

Load the library with `require("waterleveler")`. It loads the binary module for you.

### Making volumes

Server side. This does everything the tool does: engine water, buoyancy, the box on every client, undo and cleanup.

```lua
-- Any two opposite corners. Returns the volume id, or nil, err.
local id, err = WLWater.Spawn(nil, mins, maxs)

-- ply (whose undo list and cleanup get it) and every option are optional:
local id = WLWater.Spawn(ply, mins, maxs, {
    liquid = "slime",                       -- default "water"
    fluid = false,                          -- default true: buoyancy for props
    material = "nature/water_movingplane",  -- default "": nothing is drawn
    look = {                                -- default nil: the fog and colors of the material
        fogColor = Color(7, 58, 66), fogStart = 0, fogEnd = 1024,
        refractColor = Color(255, 255, 255), reflectColor = Color(255, 255, 255),
        refractAmount = 1, reflectAmount = 0.4, -- 0-10, default: the material's $refractamount and $reflectamount
        rippleSize = 1, rippleSpeed = 1,        -- 0.1-10 and 0-10 times the material's own
    },
    fluidOptions = { density = 900, currentx = 100 },
    parent = ent,                           -- default nil: the volume follows this entity
})

WLWater.RemoveBox(id)                       -- remove it everywhere
WLWater.RemoveInBox(mins, maxs)             -- remove every volume touching a box; returns how many
```

`WLWater.Placement(tr, size, offset)` (shared; `offset` is an optional Vector) returns the mins and maxs of a volume resting against what a trace hit.

The engine side only (no entity, no drawing, clients are not told):

```lua
local id = waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, liquid])   -- "water" (default) or "slime"
waterleveler.RemoveVolume(id)
waterleveler.ClearVolumes()
waterleveler.PointInVolume(x, y, z [, id])   -- in any volume, or in that one
local id, nx, ny, nz, dist = waterleveler.AddHull({x1, y1, z1, x2, y2, z2, ...} [, liquid])  -- convex shape
```

`AddHull` takes the corners of a convex shape, what Hammer's Vertex tool can make: the hull of up to 256 points, with at most 128 faces. It returns the surface plane too: the most upward-facing face, which is the only face the engine treats as the water's surface. `waterleveler.CreateHull(points [, liquid])` takes a table of Vectors. `WLWater.SpawnHull(ply, points [, opts])` is `WLWater.Spawn` for a hull (entity, drawing, buoyancy that follows the shape, undo); `waterleveler_testhull [prism|diamond|slope]` makes one at the aim point.

A shape that is not convex is a group of hulls under one id: `AddHullGroup({points, points, ...} [, liquid])` (at most 32 hulls; they may touch or overlap), `waterleveler.CreateHullGroup(hulls [, liquid])` with Vectors, and `WLWater.SpawnHullGroup(ply, hulls [, opts])` (at most 2000 points in all, which is what fits in one net message) for the entity, drawing, buoyancy and undo. The volume is wherever any hull is, the joints between hulls are not drawn, every surface height has its own buoyancy and splashes (hulls with one surface between them share it), and removing the id, the entity or the undo entry removes the whole group. `waterleveler_testhull [l|step|u|ring]` makes one at the aim point.

`waterleveler.CreateVolume(center, size [, anchor])` takes a Vector or a number as the size, and an anchor of `"center"` (default), `"bottom"` or `"mins"`.

`fluidOptions` are the options of `waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options])`:

| Option                             | Default | Limits   | Notes                          |
|------------------------------------|---------|----------|--------------------------------|
| `density`                          | 1000, slime 2000 | +-3000 | kg/m³; denser floats props higher, 0 leaves them alone, negative pushes them down |
| `damping`                          | 0.01    | +-10     | Slows props; negative speeds them up |
| `friction`                         | 0.05    | +-10     | Drag along the surface; negative speeds props up |
| `torque`                           | 0.01    | +-10     | Keeps props spinning; negative slows the spin |
| `viscosity`                        | 0       | -0.1-10  | How fast water dragged along by a prop stops |
| `viscosityinput`                   | 0.1     | +-10     | How fast a prop drags water along; below 0 it needs a `viscosity` at least as large |
| `balldamping`                      | 0.01    | +-1      | Slows the spin of balls; negative speeds it up |
| `aerodynamics`                     | false   |          | Uses the prop's own drag shape |
| `currentx`, `currenty`, `currentz` | 0       | +-1000   | Flow; a player drifts at this many units per second, props go faster |

### Entity water level

```lua
ent:SetWaterLevelOverride(level)   -- 0 none, 1 feet, 2 waist, 3 submerged
ent:GetWaterLevelOverride()
ent:ClearWaterLevelOverride()

waterleveler.Set(ent, level)       -- the same, as functions
waterleveler.Get(ent)
waterleveler.Clear(ent)
waterleveler.ClearAll()
```

Overrides are dropped when the entity is removed and when the module unloads.

### Status

| Function                       | Returns                                         |
|--------------------------------|-------------------------------------------------|
| `waterleveler.IsAvailable()`   | Whether volumes work (the engine's data found)  |
| `waterleveler.IsHooked()`      | Whether water level overrides are hooked (from the first one set) |
| `waterleveler.HookStatus()`    | Which hooks are active and where                |

Console commands: `waterleveler_status` (server) and `waterleveler_client_status` (client). More are in [NOTES.md](../docs/NOTES.md).

## Original game bugs

These happen without this module too:

1. Crowbar hit splashes are missing in multiplayer.
2. Bullet bubble trails are missing in multiplayer.
3. You don't see your own splash or ripple when entering or leaving water in multiplayer.

`waterleveler_mp_effects 1` (server convar, off by default) fixes all three.

## Build

1. Install Rust nightly (the `gmod` crate needs it).
2. Run `./build.sh` on Linux or `./build.ps1` in PowerShell on Windows.

The server and the client module are separate builds of one crate, selected with the `server` and `client` cargo features. Release builds enable one each, so each module only has the code it needs.

Tests need the game's binaries, which are not in the repo. Each environment variable points at one file; tests for a binary you do not set are skipped.

| Variable                   | File                                               |
|----------------------------|----------------------------------------------------|
| `SERVER_DLL_X64`, `CLIENT_DLL_X64`, `ENGINE_DLL_X64` | Windows `server.dll`, `client.dll`, `engine.dll` |
| `ENGINE_SO_X64`, `ENGINE_SO_X86_64` | Linux dev `engine_srv.so`, x86-64 `engine.so` |
| `SERVER_SO_X64`, `CLIENT_SO_X64`       | Linux dev branch `server_srv.so`, `client.so` |
| `SERVER_SO_X86_64`, `CLIENT_SO_X86_64` | Linux x86-64 branch `server.so`, `client.so`  |
| `SERVER_SO_X86_64_CLIENT`  | The x86-64 branch game client's `server_client.so` |

```sh
SERVER_DLL_X64=/path/to/server.dll cargo test --release
```

Lua is linted and formatted with [GLuaFixer](https://github.com/FPtje/GLuaFixer) (`glualint --pretty-print-files addons` formats) and type-checked with [LuaLS](https://github.com/LuaLS/lua-language-server).

## More

[NOTES.md](../docs/NOTES.md): how it works, limits, what was verified, and debugging commands.
[RENDERING.md](../docs/RENDERING.md): what drawing volumes as the game's own water would take.

## License

Copyright (C) 2026 Margen67. AGPL-3.0-or-later; see `LICENSE`.
