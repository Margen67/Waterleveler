# Technical notes

How waterleveler works inside, what was verified, and the limits. The [README](../.github/README.md) has what you need to install and use it.

## How it works

`CBaseEntity::SetWaterLevel(int)` is detoured (Windows x64 and Linux x64 servers). It is the
engine's single writer of `m_nWaterLevel` (18 call sites), so when an entity has an override
the engine itself uses it, and networking and `GM:OnEntityWaterLevelChanged` stay consistent.
The function is found at load time by a signature (must match exactly once) in `server.dll`
(`server_srv.so` on Linux, with its own). `waterleveler.Set` also writes the level once, with
`Entity:SetSaveValue("m_nWaterLevel", level)`. If the signature does not match, overrides do
not stick and `HookStatus()` says why.

Facts taken from the 64-bit Windows `server.dll` of the default branch (the Linux server's layout is noted in `src/shared/linux.rs` and `src/server/linux.rs`; the dev branch's `CBaseEntity` is 8 bytes bigger before these fields, so the offsets of `m_iEFlags` and the `OnEntityEvent` slot are read out of the signature match instead of assumed): `m_nWaterLevel` is a
`FIELD_CHARACTER` datamap field at `this+0x2ab` (SAVE|KEY, map key
`waterlevel`); the entity index is `*(i16*)(*(void**)(this+0x30)+6)`
(`m_pPev->m_EdictIndex`, the same thing `Entity:EntIndex` reads).

## Water volumes

```lua
local id = waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, liquid])  -- world-space box; liquid "water" (default) or "slime"
local id, nx, ny, nz, dist = waterleveler.AddHull({x1, y1, z1, x2, y2, z2, ...} [, liquid])  -- convex hull, <= 128 faces; also returns the surface plane
waterleveler.HullFaces(id)  -- the faces of a hull as flat tables of corners (used for drawing)
waterleveler.AddHullGroup({flat, flat, ...}, liquid) -- one id for several hulls (a concave shape): each hull is its own Volume entry with that id, so point queries are the union and RemoveVolume(id) removes all
waterleveler.HullPieces(id) -- server (a group: the pieces of every hull): the hull split into pieces with one upward face each, {{corners, surface}, ...}
waterleveler.RemoveVolume(id)
waterleveler.ClearVolumes()
waterleveler.VolumeCount()
waterleveler.PointInVolume(x, y, z)   -- pure lookup
waterleveler.HasBrushes()             -- the engine's collision data was found
waterleveler.BrushCount()             -- volume brushes in it now
waterleveler.MoveVolume(id, rows)     -- the volume's first shape through a matrix: the top three rows (12 numbers) of a VMatrix
waterleveler.BeginBatch()             -- hold back the brush rebuild ...
waterleveler.EndBatch()               -- ... and do it once
waterleveler.BubbleClips()            -- server: bullet bubble trails clipped to a volume
waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options])  -- experimental buoyancy; options.contents = "water"|"slime"
waterleveler.DetachFluid(id)
waterleveler.FluidCount()
```

The client module (`gmcl_`) registers the same global `waterlevelercore` with the volume
functions, `SetBrushes`, `SetFlecks` and `HookStatus`; the override, fluid, piece and bubble
functions are server only.

Each volume is a brush with `CONTENTS_WATER` (or `CONTENTS_SLIME`) added to the map's
collision data (`shared/engine_brushes.rs`), so the engine answers point queries and traces
itself: swimming, water level, splashes, ripples, explosions and the underwater sound work as
for a map's water, with no hooks. The brushes are rebuilt, all of them, after every change;
`BeginBatch` / `EndBatch` make many changes cost one rebuild, and the script uses them for
removals (an undo or cleanup of many volumes is done at the end of the tick) and for moving
volumes. A listen server's host shares the server's collision data, so its client module adds
no brushes of its own (`SetBrushes`, told by the server's reset message).

Limits (read these):
- **No real water surface.** Rendering water needs map data compiled into the BSP; a brush
  added at run time has no faces. `autorun/client/waterleveler_volumes.lua` draws a
  translucent mesh instead.
- **Player prediction.** The client predicts with its own collision data. Without the client
  module a player on a dedicated server sees prediction corrections (stutter).
- **Sides.** Bullets splash on the surface only, as with real water.
- **Buoyancy.** Props float only if a vphysics fluid controller exists; contents alone do
  nothing. A map's water brush is a static physics object with the `water` material plus
  `physenv->CreateFluidController(obj, &fluidparams_t)` (vtable slot 11; read from
  server.dll's world setup and vphysics.dll). `waterleveler.AttachFluid(physobj, nx, ny, nz,
  dist [, damping] [, options])` does the same for a PhysObj you created (plane in world space,
  normal out of the fluid); `options` is an optional table (also accepted as the 6th argument)
  with `damping` (default 0.01), `torque`, `viscosity`, `aerodynamics` (boolean) and the flow
  `currentx`, `currenty`, `currentz` (units/s). The defaults are what a map's water brush has:
  the engine reads only the plane, current, damping and contents from the map, so torque,
  viscosity and aerodynamics are 0. The fluid object's physics material (its density sets how
  high props float) follows the liquid. `waterleveler.DetachFluid(id)` removes it; **detach
  before the entity is removed**. The Water Volume tool builds one per volume.
- **Bullet bubble trails.** `UTIL_BubbleTrail` clips a trail by water depth only, never
  sideways, and sends one temp entity with `count` bubbles for the whole remaining segment. A
  shot leaving water through a side therefore produced a trail as long as its flight, and a
  few of those overflow the client's 500 temp-ent limit. The function is detoured: the engine
  is asked for the point contents along the trail (`IEngineTrace::GetPointContents`, every
  16 units, the surfaces found by bisection) and only its first stretch through water is
  kept, with `count` scaled to match. This covers any water: the map's, brush entities' and
  volumes. A trail with no water found is left alone.

## Parented volumes

`opts.parent` (the tool's right click) makes a volume follow an entity. It keeps the shape it
was made with; every tick the server, and the client for itself, works out the matrix from
where the entity was to where it is, and hands it to `MoveVolume`. The drawn mesh stays as
built and is drawn through the same matrix. The volume goes when the entity does. The fluid
object follows as `func_water_analog` (`CFuncMoveLinear`) does: it is made a physics shadow
and `UpdateShadow` glides it there with its one controller, whose surface plane vphysics keeps
relative to the object. Never destroy a controller and keep its object: `DestroyFluidController`
frees the surface descriptor but leaves the buoyancy solver on the object, which then reads freed
memory in the next step (the crash this used to cause). The parent's buoyancy
ratio is set to 0 meanwhile, so its own water does not lift it (other props constrained to it
are still floated). With Infinite Map, a parent that leaves the volume's chunk is not handled.

Lua is linted and formatted with [GLuaFixer](https://github.com/FPtje/GLuaFixer) (`glualint.json`; CI checks both; `glualint --pretty-print-files addons` formats).
Lua is also type-checked with [LuaLS](https://github.com/LuaLS/lua-language-server) (`.luarc.json`, with the Garry's Mod annotations through the CFC reusable workflow; every check is on except the few that contradict GLuaFixer's style or Garry's Mod's globals, each explained in the config).

Scripts (all loaded automatically as part of the addon), one file per realm so each side only gets the code it needs:
`autorun/waterleveler_volumes.lua` (shared: the `WLWater` table and placement),
`autorun/server/waterleveler_volumes.lua` (volume entities, undo and cleanup, networking) and
`autorun/client/waterleveler_volumes.lua` (materials and drawing), plus
`autorun/client/waterleveler.lua` (the client module loader and the spawnmenu option), all under `addons/waterleveler/lua/`.
Tool: **Water Volume** under Tools > Construction (size per axis, vertical offset up to the
biggest size, buoyancy and material; an outline previews the volume where you
are looking).
A volume whose material is empty is not drawn at all (no mesh); it still works for the engine, unless it has a solid color or an outline. "Draw as a solid color" (`waterleveler_solid`, with `waterleveler_color_r/g/b/a`) draws the volume as one translucent color instead of the material, and "Draw an outline" (`waterleveler_outline`, `waterleveler_outline_r/g/b/a`) draws its edges; both are per volume, and the colors default to blue for water and green for slime (picking the liquid in the tool resets them). The tool's collapsed Debug section (client-only) draws every volume as a solid color and/or outlined (`waterleveler_debug_fill`; `waterleveler_debug_outline`: 0 disabled, 1 always visible, 2 fades behind geometry, 3 hidden when blocked), in fixed colors (blue water, green slime) that ignore the colors above. Volumes are drawn with the material on both sides.

The "Underwater screen warp" option (`waterleveler_underwater_warp`, a client setting) turns off the screen overlay that the script draws while you are fully submerged in a volume. Its normal map (`$normalmap`, else `$bumpmap`) and `$refractamount` come from the volume material's `$bottommaterial`, else from the material itself; for what neither sets, `effects/water_warp01` and 0.1. While you are submerged the materials the script creates get `$ignorez`, so the world does not hide a volume's inside faces (not `cam.IgnoreZ`, which draws over the viewmodel; a material used as it is keeps depth testing). World-water style materials reflect `engine/defaultcubemap`, as a mesh has no cubemap of its own.

The "Fleck particles" option (`waterleveler_underwater_flecks`, a client setting) is about the floating specks while you are underwater. They are `fleck_cement` particles that `C_BasePlayer::CreateWaterEffects` spawns while the water level is 3, in a cube around you and only kept below the water surface, so beside a wall of water they appear outside it.
- **Enabled** (1, default): the game's own.
- **Enhanced** (2): none outside the water. The function is detoured to know when it is spawning, and `CParticleEffect::AddParticle` (the target of its own call, found after the particle size is loaded) returns null for a point whose contents are not water (`EngineTraceClient003`).
- **Disabled** (0): the function's `GetWaterLevel() < 3` check, found by signature (`FLECK_SIGS`, `linux_sigs::FLECK_SIGS`), is patched so that it always returns early: Windows and the Linux x86-64 branch have a `jae`/`jg` over the early return that becomes two NOPs, the Linux dev branch has a `jbe rel32` to it that becomes `nop; jmp rel32`.

The bytes are put back and the detours removed when the module unloads. If something is not found the option does nothing and a warning is printed.

Material icons in the spawnmenu (the stock one and Extended Spawnmenu's) have a right-click option "Use in water volume" (below "Copy to clipboard") that sets `waterleveler_material` and switches to the tool.

Every numeric `waterleveler_*` convar has limits (sizes 1-32768, offset +-32768, damping/torque/viscosity 0-10, current +-1000), and the server clamps what it receives. The muffled underwater explosion sound needs the blast to be more than 128 units below the surface (the client looks up to 512).

Debugging commands (the volumes themselves come from the Water Volume tool):
`waterleveler_status` (server: hook status, counters, your water level),
`waterleveler_probe` (server: your feet, waist and eyes against the nearest volume, and your water level),
`waterleveler_explode` (server, superadmin: explode where you look, through the normal explosion path),
`waterleveler_client_status` (client: module status, counters, your eyes against the volumes),
`waterleveler_envmap_strength` (0–1) / `waterleveler_envmap_contrast` (client convars, sliders in the tool's Debug section: reflection of `water_movingplane`-style world water) and
`waterleveler_material_info [material]` (client: how a material is wrapped, its parameters and animation frames, and whether the wrapper's frame counters advance).

## Verified vs not

Verified by `cargo test` (the tests that need a game binary take its path in `SERVER_DLL_X64`,
`CLIENT_DLL_X64`, `ENGINE_DLL_X64`; on Linux, per build, `SERVER_SO_X64` / `CLIENT_SO_X64` /
`ENGINE_SO_X64` for the dev branch and `SERVER_SO_X86_64` / `CLIENT_SO_X86_64` /
`ENGINE_SO_X86_64` for x86-64): the signatures match exactly once; the detour and trampoline
run the **real `SetWaterLevel` machine code**, and uninstall restores the bytes; the volume
store and hull maths, including moving; and each engine's own point-contents code finds an
added box.

Verified in a live game (Windows x64 and Linux x64, singleplayer, listen server and dedicated
server, default, dev and x86-64 branches where each exists, `gm_construct`), with the brush
volumes: swimming, bullet and shotgun splashes, explosion muffling, several volumes, hulls and
groups, slime, buoyancy, smooth multiplayer, and no crash could be provoked.

On a dedicated server, a client that does **not** have the client module installed sees
prediction errors and is missing the effects its own water queries make. Binary modules cannot
be sent by the server, so every player who should see volumes correctly needs
`gmcl_waterlevelercore_win64.dll` or `gmcl_waterlevelercore_linux64.dll` in
`garrysmod/lua/bin`.

Known game bugs (not caused by this module): crowbar hit splashes and bubble trails are
missing in multiplayer (see Multiplayer effects).

Not verified:
- Moving a parented fluid as a physics shadow, destroying the object of a removed one, and the
  `$ignorez` underwater flag. (The earlier crash fix, which rebuilt the fluid, was confirmed.)
- A dedicated server with several clients at once.
- Since the explosion, trace and contents hooks were removed: the water explosion from
  barrels, RPGs, grenades and SLAMs, left to the engine now.
- Parented volumes, and more than 27-35 volumes at once (the fix for that limit).
- `torque`, `viscosity`, `aerodynamics` and slime physics. They are passed to vphysics
  unchanged; Valve has not documented what the first two do. `damping` and currents are
  verified.
- Linux: the signatures have one alternative per build of the 64-bit game (dev and x86-64
  branch). The x86-64 branch's modules reach globals through the GOT, and its game client
  loads `client_client.so`, `server_client.so` and `lua_shared_client.so`.
- Game updates: everything is found by signature, so an update that changes a function
  disables only what needs it (`HookStatus()` says which).

## Removing a volume with props in it

vphysics keeps a list of the fluids each physics object touches and calls the game's `FluidEndTouch` for them when the object is destroyed, even for a fluid controller that was destroyed in the meantime. The splash code in there read the dead controller and crashed the game. The function (`CCollisionEvent::FluidEndTouch`, found by signature) is detoured: for a controller this module destroyed, it skips the splash and does the rest (clears `EFL_TOUCHING_FLUID`, sends `ENTITY_EVENT_WATER_UNTOUCH`). `HookStatus()` shows `FluidEndTouch` when it is active.

## Multiplayer effects

`waterleveler_mp_effects 1` (a replicated server convar, off by default) restores three things
the game only shows in singleplayer, or never shows to the player who caused them:

- **Underwater bubbles** (`server/effects.rs`, `waterlevelercore.SetMPEffects`; nothing is
  touched until it is first turned on). The game makes them only when `maxClients == 1` and
  player 1 is at water level 3. The check is inlined twice (`FireBullets`,
  `HandleShotImpactingWater`); both are patched to test the shooter, which a detour on
  `FireBullets` remembers. They are temp entities sent while the player's command runs, which
  the engine hides from that player, so `UTIL_BubbleTrail` raises `te`'s `m_nStatusPushed`
  (+0x18, `te` read from `DispatchEffect`) while sending during `FireBullets`.
- **Your own water entry and exit, and melee splashes**
  (`autorun/client/waterleveler_splashes.lua`). The server sends these to everyone but you;
  your client has no code that predicts them, so the script does, in `FinishMove`:
  - `CBasePlayer::Splash` (server only): on the water level going from or to 0, a
    `waterripple` (scale 10-12) under 300 units/s, else a `watersplash` (6-8), at the origin.
  - `CWeaponCrowbar` / `CWeaponStunStick`: every 0.4 / 0.8 s of attack, a swing from above the
    water whose end (75 units, or what it hits) is in it makes a `watersplash` of scale 8 on
    the surface.

## Water or slime

`AddVolume`, `AddBox` and `CreateVolume` take an optional liquid, `"water"` (default) or `"slime"`, and
`AttachFluid` takes `contents = "water"|"slime"` in its options (keep it equal to the volume's liquid). The
engine derives the water type from the point contents, so slime volumes get slime-coloured splashes and
ripples and a different swim sound value, players can wade in them, only more slowly, and underwater explosions do not
use the water explosion effect (the engine only does that for water). The Water Volume tool has a Liquid
dropdown, and the liquid also picks the fluid object's physics material (`water` or `slime`).

- Groups: `Hull::group_faces` removes the parts of a face that lie inside another hull of the group (sequential cut by that hull's planes, 0.01 slack); flush faces that overlap keep the earlier hull's. The outline skips edges between coplanar faces (the pieces' seams). The client treats every face with the surface's normal as a water surface. Unverified in-game.
- The drawn bottom of a hull starts `WLWater.ContactDepth` above its lowest point, like a box's: `HullFaces(id, cutZ)` / `GroupFaces(hulls, cutZ)` cut each hull there first (`Hull::trimmed`: the points above plus where the edges cross the cut, so the hull gets a real bottom face). Faces of a group are cut by the other hulls' planes exactly (no slack gap between pieces); only faces lying on a plane (within 0.01) count as inside it.

## Design decisions

- Server and client are separate DLLs (cargo features `server` and `client`). The Lua is split by realm (`autorun/client`, `autorun/server`, shared at `autorun`), with no realm in file names.
- The module is 64-bit only: Windows x64 and Linux x64, never 32-bit or macOS.
- Server patches are preferred over client ones, though client patches are still made. Explosion and underwater behaviour is fixed in `server.dll`, not with Lua hooks.
- Shapes are what Hammer's Vertex tool makes: convex, at most 128 faces. A concave shape is a group of hulls under one id.
- A volume's outer visual layer equals its collision box exactly. Only the inner `_beneath` layer is inset. Placement never offsets the position: the volume is made shorter on the contact face instead.
- `WLWater.Spawn` parameters are optional with real defaults. No material means no mesh.
- The goal is to replicate Source water as closely as possible. The one intended difference is that bullets splash from a box's sides.

## Status

The hook-based volumes (up to `master`) are confirmed on Windows and Linux. On the branch
`collision-brush` the volumes are brushes and the engine hooks for contents, traces and
explosions are gone; the underwater fleck patch (`waterleveler_underwater_flecks`) stays.

## Open work

- **Multiplayer effects** (written, not tried in game): see Multiplayer effects. Try crowbar,
  stunstick, slow and fast water entry and exit, and underwater shots on a server with two
  clients. The bubble patch has signatures for Windows and the Linux dev branch, not the Linux
  x86-64 branch (needs its `server.so`; there it reports not found and does nothing).
- **Fleck and bubble water tests** (not tried in game): the enhanced flecks, and bubble
  trails on map water. Try the x86-64 branches, whose `AddParticle` call was not checked.
- **Old Linux test address:** `linux_patches_install_on_the_mapped_server_so` expects the
  `SetWaterLevel` address of an older dev `server_srv.so`, and fails on a newer one.
- **FluidEndTouch patch**: probably unneeded if the object is destroyed before `DetachFluid`
  (the controller is then still alive in the callback), in the same tick. Untested.
- `master` fails cargo-outdated (`region` 4.1.1); the user declined updating it there.
- **Infinite Map support** (gmod-infinite-map by meetric1). Volumes should draw only in their
  own chunk (currently every chunk) and replace the addon's fake water (a global plane at
  z < -5000) if possible. Done: Rust `SetVolumeActive`; the server stores volumes
  chunk-relative and sends the chunk; the client reads it. Pending: occupancy gating
  (`PropUpdateChunk`), client view-chunk placement and shift drawing, `AnyInBox` for the same
  chunk only, ocean replacement, docs. All new Lua must be a no-op without Infinite Map.
- **Set aside:** the envmap on the fake water flashed on a pistol shot (not rechecked with the
  default cubemap).

## Collision brushes

- `brush_sides` (`shared/brush.rs`) gives a hull's planes with the bevels box traces need;
  `add_brushes` (`shared/collision.rs`) puts brushes in and takes them out. The data is found
  by signature in `engine.dll`, `engine_srv.so` (dev) and `engine.so` (x86-64).
- A box whose bottom is level with the floor splashes only sometimes, since the hit lands on
  its boundary, so `WLWater.ContactDepth` is still needed.
- The leaf-brush list is indexed by `u16`: it is written out afresh, once for each distinct set
  of brushes, and only the newest volumes are left out if it does not fit.

### Collision data in the Windows x64 `engine.dll`

SHA-256 `3eb70108...6c6551`; from the dev branch. The loader (RVA `0x18c940`) gets the map name and a pointer to one global, at RVA `0x88c4c0` in this build (`lea rdx` before the call at `0x189ebe`). Offsets in that global, each as count (`i32`) then pointer:

| Count, pointer | Array | Element |
|---|---|---|
| `0x68`, `0x70` | brush sides | 16 bytes: `cplane_t*`, `u16` surface, `u16` bevel |
| `0x78`, `0x80` | box brushes | `0x30` bytes |
| `0x88`, `0x90` | planes | `0x14` bytes: normal, dist, `u8` type, `u8` signbits |
| `0x98`, `0xa0` | nodes | 16 bytes: `cplane_t*`, `i32` children[2] (the first pointer in the global also points here) |
| `0xa8`, `0xb0` | leaves | 16 bytes: `i32` contents, `i16` cluster, area and flags, `u16` first leaf brush at `+8`, `u16` count at `+0xa` |
| `0xc0`, `0xc8` | leaf brushes | `u16` brush index |
| `0xd0`, `0xd8` | submodels | `0x40` bytes |
| `0xe0`, `0xe8` | brushes | 12 bytes: `i32` contents, sides, first side. Sides `-1`: a box brush, and first side is its index |

- A leaf's first leaf brush is a `u16`, so the whole leaf-brush list, with any copies made for added brushes, has to stay under 65536 entries.
- The arrays come from the engine's map allocator, so swapped-in pointers must be put back before the map unloads.
- `CM_PointContents` starts from the leaf's own contents and adds the brushes', so water must not be set on a leaf. Traces do not look at leaf contents.
- Traces size their per-brush visited marks from the live brush count, and reread the array pointers each time.