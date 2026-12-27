# Technical notes

How waterleveler works inside, what was verified, and the limits. The [README](../.github/README.md) has what you need to install and use it.

## How it works

1. **Engine hook (Windows x64 and Linux x64 servers).** `CBaseEntity::SetWaterLevel(int)` is
   detoured. It is the engine's single writer of `m_nWaterLevel` (18 call
   sites), so when an entity has an override the engine itself uses it, and
   networking and `GM:OnEntityWaterLevelChanged` stay consistent. The function
   is found at load time by a 63-byte signature (must match exactly once) in
   the executable sections of `server.dll` (`server_srv.so` on Linux, with its own signature). If it does not match, for example
   on a different build, the hook is skipped and the other layers still work.
2. **`Entity:WaterLevel()` wrapper.** Lua always sees the override.
3. **Per-tick datamap write.** `Entity:SetSaveValue("m_nWaterLevel", level)`
   covers code that writes the byte directly (one player-state restore path
   does).

Facts taken from the 64-bit Windows `server.dll` of the default branch (the Linux server's layout is noted in `src/shared/linux.rs` and `src/server/linux.rs`; the dev branch's `CBaseEntity` is 8 bytes bigger before these fields, so both builds read the offsets of `m_nWaterLevel`, `m_iEFlags` and the `OnEntityEvent` slot, and `Ray_t`'s layout, out of their signature matches instead of assuming them): `m_nWaterLevel` is a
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
waterleveler.IsContentsHooked()
waterleveler.ContentsHits()           -- engine point queries answered with water
waterleveler.TraceHits()              -- traces rewritten or flagged by a volume
waterleveler.BubbleClips()            -- bullet bubble trails clipped to a volume
waterleveler.ExplosionFixes()         -- explosives whose water level was raised to 2
waterleveler.ExplosionsRedirected()   -- explosion events sent as the water explosion
waterleveler.SetDebug(1)              -- log what the hooks answer near a volume ...
waterleveler.TakeDebugLog()           -- ... and read (and empty) that log; see waterleveler_debug
waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options])  -- experimental buoyancy; options.contents = "water"|"slime"
waterleveler.DetachFluid(id)
waterleveler.FluidCount()
```

The client module (`gmcl_`) registers the same global `waterlevelercore` with the volume functions
(`AddVolume`, `AddHull`, `AddHullGroup`, `HullFaces` (a group: the outer faces, `Hull::group_faces` cuts the parts inside other hulls away), `HullPieces` (server only), `RemoveVolume`, `ClearVolumes`, `VolumeCount`, `PointInVolume`), the counters
`IsContentsHooked`, `ContentsHits` and `TraceHits`, `SetDebug`, `TakeDebugLog` and `HookStatus`; the
override, fluid, bubble and explosion functions are server only.

Every point inside a volume reports `CONTENTS_WATER` to the engine. This works
by replacing vtable slot 0 of the engine's `IEngineTrace` object
(`GetPointContents`); no code is patched. The object is found through the
`enginetrace` pointer inside `CBaseEntity::UpdateWaterState` (located by
signature), which is the exact object server code uses. `UpdateWaterState`
tests the result against `MASK_WATER` (0x4030) at the feet, waist and eyes to
set water level 1, 2 and 3, so volumes behave like map water for everything
that goes through it: NPCs, `Entity:WaterLevel()`, `OnEntityWaterLevelChanged`
and server-side player movement.

Limits (read these):
- **No real water surface.** Rendering water needs map data compiled into the
  BSP; this cannot create it. `addons/waterleveler/lua/autorun/client/waterleveler_volumes.lua` draws a translucent
  box client-side as a placeholder.
- **Player prediction.** The client predicts swimming with its own trace object. With the client module it knows the volumes too (see below); without it a player inside one may see prediction corrections (stutter).
- **Buoyancy.** Props float only if a vphysics
  fluid controller exists; point contents alone do nothing. A map's water brush
  is a static physics object with the `water` material plus
  `physenv->CreateFluidController(obj, &fluidparams_t)` (vtable slot 11; read
  from server.dll's world setup and vphysics.dll). `waterleveler.AttachFluid(
  physobj, nx, ny, nz, dist [, damping] [, options])` does the same for a PhysObj you
  created (plane in world space, normal out of the fluid) and
  `options` is an optional table (also accepted as the 6th argument) with `damping` (default 0.01), `torque`, `viscosity`, `aerodynamics` (boolean) and the flow `currentx`, `currenty`, `currentz` (units/s). The defaults are what a map's water brush has: the engine reads only the plane, current, damping and contents from the map, so torque, viscosity and aerodynamics are 0. The Water Volume tool has a control for each. The fluid object's physics material (its density sets how high props float) follows the liquid: `water` or `slime`. `waterleveler.DetachFluid(id)` removes it; **detach before the entity is
  removed**. The `physenv` pointer is found by signature. the Water Volume tool builds one. Unknowns: whether a Lua-created
  object is accepted exactly like the world's, and the engine-side teardown.
- **Traces.** `IEngineTrace::TraceRay` (vtable slot 4, 214 call sites in
  server.dll) is hooked too: when the mask contains `CONTENTS_WATER`, a ray or
  hull that enters a volume from outside before it hits anything else is
  rewritten as a water-surface hit (fraction, endpos, plane, contents). This is
  what the engine's splash code (`ImpactWater`, bullet splash) uses to find the
  surface. The hit entity is the world entity (see below), and `ClipRayToEntity`/`ClipRayToCollideable` are not
  hooked. `waterleveler.TraceHits()` counts rewrites.
  A ray that **starts inside** a volume behaves like one starting inside a
  real water brush: `startsolid`, and when it also ends inside, `allsolid`
  with fraction 0 and the end point at the start. The engine's water-height
  probe (a downward `MASK_WATER` ray from 256 units above the entity) relies on that; before this, a probe starting inside
  a volume looked like "no water" and the surface height collapsed to the
  entity's own height.
- **Bullet splashes.** The engine decides that a shot hit water from the point contents at the
  end of its normal trace, then re-traces with `CONTENTS_WATER` and tests the point 0.1 units
  *straight below* that trace's end. A real water brush only has a top face, so that point is
  always under the surface; a volume has side faces too. Three things make shots through the
  sides and next to the floor work: a point ray that enters a volume ends 1/8 unit inside it
  (hulls end on the face as before); the box a volume gets from `WLWater.Placement` reaches
  `WLWater.ContactDepth` (1/4 unit) into the surface it rests on, and the client draws the bottom
  that much shorter; and the shotgun's odd pellets, which are 3 unit hull traces whose end is the
  hull's centre, are answered for where the bullet's own line reaches the surface the hull
  stopped at. A bullet that lands on the floor outside a box, even by a fraction of a unit, gets
  no splash, as with real water.
- **Bullet bubble trails.** `UTIL_BubbleTrail` clips a
  trail by water depth only, never sideways, and sends one temp entity with
  `count` bubbles for the whole remaining segment. A shot leaving a volume
  through a side wall therefore produced a trail as long as its flight, and a
  few of those overflow the client's 500 temp-ent limit ("Overflow 500
  temporary ents!"). The function is detoured: the trail is clipped to the
  volume it is in (or enters) and `count` is scaled by the kept fraction.
  Trails outside every volume are untouched.
- **Client-decided effects** (the flat `effects/splashwake1` ripple, `FX_WaterRipple`) are
  only created if the client's *own* `TraceRay` with `MASK_WATER` hits something just below
  the splash point. The splash effect data the server sends is enough for the particle
  splashes, but the ripples need the client module (`gmcl_waterlevelercore_win64.dll`, or `gmcl_waterlevelercore_linux64.dll` on Linux), which
  hooks the client's trace so the engine makes them itself. Without it there are no ripples.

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

The "Underwater screen warp" option (`waterleveler_underwater_warp`, a client setting) turns off the `effects/water_warp01` screen overlay that the script draws while you are fully submerged in a volume.

The "Draw underwater fleck particles" option (`waterleveler_underwater_flecks`, a client setting, on by default) stops the floating specks while you are underwater. They are `fleck_cement` particles that `C_BasePlayer::CreateWaterEffects` spawns while the water level is 3; the client module finds that function's `GetWaterLevel() < 3` check in client.dll / client.so by signature (`FLECK_SIGS`, `linux_sigs::FLECK_SIGS`) and makes its branch to the early return always taken (`waterlevelercore.SetFlecks`): Windows and the Linux x86-64 branch have a `jae`/`jg` over the early return that becomes two NOPs, the Linux dev branch has a `jbe rel32` to it that becomes `nop; jmp rel32`. The original bytes are put back when the option is on or the module unloads. With no match the option does nothing and a warning is printed.

Material icons in the spawnmenu (the stock one and Extended Spawnmenu's) have a right-click option "Use in water volume" (below "Copy to clipboard") that sets `waterleveler_material` and switches to the tool.

Every numeric `waterleveler_*` convar has limits (sizes 1-32768, offset +-32768, damping/torque/viscosity 0-10, current +-1000), and the server clamps what it receives. The muffled underwater explosion sound needs the blast to be more than 128 units below the surface (the client looks up to 512).

Debugging commands (the volumes themselves come from the Water Volume tool):
`waterleveler_status` (server: hook status, counters, your water level),
`waterleveler_probe` (server: your feet, waist and eyes against the nearest volume, and your water level),
`waterleveler_debug [0|1]` (server, superadmin: prints the status of both realms, then every water trace near a volume, every small hull trace (shotgun pellets) and every point query just outside one, as the hooks answered them; the status again when stopped),
`waterleveler_explode` (server, superadmin: explode where you look, through the normal explosion path),
`waterleveler_client_status` (client: module status, counters, your eyes against the volumes),
`waterleveler_envmap_strength` (0–1) / `waterleveler_envmap_contrast` (client convars, sliders in the tool's Debug section: reflection of `water_movingplane`-style world water),
`waterleveler_material_info [material]` (client: how a material is wrapped, its parameters and animation frames, and whether the wrapper's frame counters advance) and
`waterleveler_watch [0|1]` (client: once a second, how many point queries and traces the engine made against the volumes, plus what `util.PointContents` answers at your eyes; for the underwater sound muffling).

## Engine layout notes

`Ray_t` differs between builds: the x86-64 branch inserted an 8-byte member at
+0x40, so `m_IsSwept` moved from +0x41 to +0x49. The module reads the offset
from the engine's own ray-building helper at load time (shown in
`HookStatus()` as `Ray_t m_IsSwept at +0x..`).

## Verified vs not

Verified by `cargo test` (the ones that need `server.dll` take its path in `SERVER_DLL_X64`, the Linux ones, per build, the dev branch's `server_srv.so` / `client.so` in `SERVER_SO_X64` / `CLIENT_SO_X64` and the x86-64 branch's in `SERVER_SO_X86_64` / `CLIENT_SO_X86_64`):
the signatures match exactly once; the detour and trampoline run the **real
`SetWaterLevel` machine code** from that DLL, substitute the override, pass other calls
through, and uninstall restores the bytes exactly; the volume store and its lookup (lanes and
BVH), the trace maths (`plan_trace_in`: inside, leaving, entering, hulls, the entry depth), the
hull-pellet probe, and the vtable hooks run against fake `IEngineTrace` objects.

Verified in a live game (Windows x64 and Linux x64, singleplayer, listen server and dedicated server, on the default, dev and x86-64 branches where each exists, `gm_construct`): the
server and client modules load, the hooks install, volumes answer point queries and rewrite
traces, bullets (single and shotgun) splash on entering a volume through the top, the sides and
at the floor, props float up in a volume, removing a volume (with props inside it too) does not crash, the visible box has the collision box's size, and the water level, explosion and
bubble-trail patches act. CI lints (`cargo clippy`, no warnings allowed) and builds both modules on Windows and on Linux.

On a dedicated server, a client that does **not** have the client module installed sees prediction
errors, and the effects the client makes from its own water queries are missing: the wake
splash, bullet and crowbar impact splashes, and the underwater muffling of explosions; a
glitchy underwater sound can play about every tick. With the client module installed
everything works. Binary modules cannot be sent by the server, so every player who should see
volumes correctly needs the client module (`gmcl_waterlevelercore_win64.dll` or `gmcl_waterlevelercore_linux64.dll`) in `garrysmod/lua/bin`.

Known game bugs (not caused by this module): crowbar hit splashes and bubble trails are missing in multiplayer.

Not verified:
- A dedicated server with several clients at once.
- Buoyancy beyond the basics: `torque`, `viscosity`, `aerodynamics` and slime physics. They are
  passed to vphysics unchanged (as `torqueFactor`, `viscosityFactor` and `useAerodynamics`), and
  Valve has not documented what the first two do; a map's water brush has them at 0. `damping`
  is verified: at 10, props are stopped even when punted into the volume with the gravity gun.
  Currents (`currentx`, `currenty`, `currentz`) are verified too.
- Whether `SetSaveValue` accepts a number for a `FIELD_CHARACTER` field. If not, use
  `waterleveler.SetSaveKey("")`; the engine hook does not depend on it.
- Linux: the hooks (server and client) are found by signature, with one alternative per build of the 64-bit game (the dev branch and the x86-64 branch). The x86-64 branch's modules reach globals through the GOT (so the decoders follow that), its `Ray_t` flags are 8 bytes later and its `CBaseEntity` fields differ from the dev branch's. Its game client loads `client_client.so`, `server_client.so` and `lua_shared_client.so`, and the module finds them by those names too. The Lua API comes from `gmod`'s own lookup (no workaround for `lua_shared*.so` names or the working directory).
  The Linux server has no RTTI for `CTEExplosion`, so explosion events are recognised by the
  temp entity's name; entities are keyed by their handle's index instead of the edict's.
- Game updates: the hooks are found by signature, so an update that changes those functions
  disables the affected hook (`HookStatus()` and `waterleveler_status` say which) and leaves the others.
- Patching happens at module load. Do it while the server is idle (normal `require` at startup
  is fine).

## Removing a volume with props in it

vphysics keeps a list of the fluids each physics object touches and calls the game's `FluidEndTouch` for them when the object is destroyed, even for a fluid controller that was destroyed in the meantime. The splash code in there read the dead controller and crashed the game. The function (`CCollisionEvent::FluidEndTouch`, found by signature) is detoured: for a controller this module destroyed, it skips the splash and does the rest (clears `EFL_TOUCHING_FLUID`, sends `ENTITY_EVENT_WATER_UNTOUCH`). `HookStatus()` shows `FluidEndTouch` when it is active.

## Explosions

Explosive entities pick the water explosion (underwater sound, splash and wake, all produced by the client from one effect) from their own water level, not from point contents; one of them needs a water level of 2 or more. Three of those server functions are patched so an entity whose origin is inside a volume has its water level raised to 2 before the original runs (`waterleveler.ExplosionFixes()` counts them; `HookStatus()` reports how many of the 3 signatures matched).

## Trace hits and the hit entity

A water hit produced for a volume names the world entity (entry 0 of the engine's entity array, found by signature) as the hit entity, like a real water brush. Without it, code that calls a virtual on the trace's entity (for example the SLAM's impact handling) crashed. If the world entity cannot be found, hits the engine gave no entity are skipped.

## Explosion events

Barrels, RPGs, grenades and SLAMs send the client an explosion *event*; the client picks the normal or the water explosion (underwater sound, splash, wake) from its own point-contents check, which a volume cannot feed. `CBaseTempEntity::Create` (every temp entity goes through it) is therefore detoured and checks for the `CTEExplosion` vtable (found through its RTTI name; on Linux, which has no RTTI for it, the temp entity's name is checked instead): an explosion whose origin is inside a volume is sent as the `WaterSurfaceExplosion` effect instead (the same effect and data the engine's own water-explosion code sends) and the event is dropped. The effect is sent at the blast point; the client traces up from it with `MASK_WATER` to find the surface (splash and wake go there) and the depth, and plays the muffled `WaterExplosionEffect.Sound` file when that depth is over 128 units. The client module's trace hook therefore reports the exit point (`fractionleftsolid`) for rays that start inside a volume. `waterleveler.ExplosionsRedirected()` counts them.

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

Everything is confirmed on Windows and Linux, on the dev and x86-64 branches, including the underwater fleck option (`waterleveler_underwater_flecks`, a signature patch of `C_BasePlayer::CreateWaterEffects` in `client.dll` / `client.so`).

## Open work

- **Infinite Map support** (gmod-infinite-map by meetric1). Volumes should draw only in their own chunk (currently every chunk) and replace the addon's fake water (a global plane at z < -5000) if possible. Done: Rust `SetVolumeActive`; the server stores volumes chunk-relative and sends the chunk; the client reads it. Pending: occupancy gating (`PropUpdateChunk`), client view-chunk placement and shift drawing, `AnyInBox` for the same chunk only, ocean replacement, docs. All new Lua must be a no-op without Infinite Map.
- **Set aside:** the envmap on the fake water flashes on a pistol shot.
- **Later:** parent volumes to entities.

## Collision brushes (branch `collision-brush`)

The aim is to add each volume to the engine's collision BSP as a `CONTENTS_WATER` brush, so the engine answers point queries and traces itself. A hook is removed only once its replacement works in game.

- Done: `brush_sides` (`src/shared/brush.rs`) gives a hull's planes with the bevels box traces need.
- Done (Windows): the data is found by signature, and `add_brush` (`src/shared/collision.rs`) inserts a brush and takes it out again. With `ENGINE_DLL_X64` set, a test runs the engine's own `CM_PointContents` over the result.
- Next, in game on the dev branch: `waterlevelercore.AddBrush(x1, y1, z1, x2, y2, z2)` makes one water box with no volume behind it, so no hook answers for it. Check `util.PointContents`, a `MASK_WATER` trace from the top and the sides, swimming, traces elsewhere, `RemoveBrush()`, and a map change with the box still in.
- Verified in game (dev branch, singleplayer): swimming, bullet splashes, explosion muffling in a larger box, `util.PointContents` (288), and `MASK_WATER` traces from the top and a side. No buoyancy, as expected. `RemoveBrush()` works, and changing maps with the box still in does not crash. Not yet checked: traces elsewhere.
- A box whose bottom is level with the floor splashes only sometimes, since the hit lands on its boundary; sunk 1 unit into the floor it worked. The brush version still needs `ContactDepth`.
- Decided: side splashes are not worth a hook, so the brush version drops them, and with them the point handling for shots through a side (see Bullet splashes). The client module stays, to add brushes on a dedicated server's clients, and the fleck patch must stay.
- Verified on Windows and Linux (dev and x86-64 branches, the game and `srcds`): singleplayer, listen and multiplayer behave as expected. A listen server's host shares the server's collision data; other clients do not have the brush, so they mispredict until the client module adds it too.
- Done (Linux server, verified in game): `AddBrush` finds the data in the dev branch's `engine_srv.so` and the x86-64 branch's `engine.so`. The layout is the Windows one in both. With `ENGINE_SO_X64` and `ENGINE_SO_X86_64` set, a test runs each engine's `CM_HeadnodeContents` over an added box. The x86-64 branch's Windows `engine.dll` matches the existing signature, and its `CM_PointContents` finds an added box.
- Done: both modules make their own volume list into brushes (`shared/engine_brushes.rs`), rebuilt on every change, so hull, group, slime and dormant volumes follow it. The test box (`AddBrush`) is gone. The reset message tells a client whether to add brushes (`SetBrushes`): a listen server's host must not, as it shares the server's collision data.
- The two trace hooks (`GetPointContents`, `TraceRay`) are now installed only when the engine's collision data is not found. Explosion, bubble trail and fluid hooks are unchanged.
- Verified in game: multiplayer is smooth (Linux on the dev and x86-64 branches), several volumes, hulls and groups, slime and shotgun splashes work, and no crash could be provoked on Linux or Windows.
- Fixed, not yet tried in game: past about 27-35 volumes (depending on the map) every volume stopped working. The leaf-brush list is indexed by `u16`, each touched leaf got a second copy of its brushes, and an overflow added none. The list is now written out afresh, once for each distinct set of brushes, and only the newest volumes are left out if it still does not fit.
- Later: delete the fallback hooks, and move volumes without a rebuild of everything.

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