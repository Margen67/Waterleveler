# Technical notes

How waterleveler works inside, what was verified, and the limits. The [README](../.github/README.md) has what you need to install and use it.

## How it works

`CBaseEntity::SetWaterLevel(int)` is detoured (Windows x64 and Linux x64 servers) when the first
override is set; until then nothing is patched for it and `IsHooked()` is false. If it cannot be
found, `waterleveler.Set` returns nil and why. It is the engine's single writer of
`m_nWaterLevel` (18 call sites), so when an entity has an override the engine itself uses it, and
networking and `GM:OnEntityWaterLevelChanged` stay consistent. `waterleveler.Set` also writes the
level once, with `Entity:SetSaveValue("m_nWaterLevel", level)`. The detour knows the entity by its
edict (`m_pPev`, whose offset is read from the game's own `BaseEntityToEdict`: `+0x30` on Windows, `+0x40` on
Linux) and the index at `+6` in that. Before, Linux read the index from the wrong place, so an
override was undone at the engine's next update there.

### How the engine is found

Loading the server module takes about 2.3 ms on Linux and 3 ms on Windows.

One signature serves dev and x86-64 on both systems wherever the compilers allow it, and what can be
reached through the game's own interfaces has none. A signature is a short run of bytes; where that
is not enough, the instructions after it are decoded and checked (`shared/decode.rs`), and a
function's start comes from the module's unwind tables (`function_start`), never from counting bytes
back. Anything missing or found twice turns off only what needs it, and `HookStatus()` says so.

| What | How |
|---|---|
| `SetWaterLevel`, `FluidStartTouch`, `FluidEndTouch`, bubble checks | One signature each for every build, then decoded |
| `ShouldCollide` | One on Windows, one per branch on Linux: both entities' collision group compared with `COLLISION_GROUP_WORLD` |
| `UTIL_BubbleTrail`, `FireBullets` | One per system |
| Underwater flecks | One on Windows, two on Linux: the check is compiled differently per branch |
| Collision data | `IEngineTrace::GetPointContents`, followed to `CM_PointContents` and its global |
| Entity index | `BaseEntityToEdict` of `ServerGameEnts001` (slot 4 on Windows, 5 on Linux): a null check and one load, decoded; anything else in it is refused |
| `te` (temp entities) | `VSERVERTOOLS002` |
| Physics environments | `VPhysics031` (`GetActiveEnvironmentByIndex`: slot 7, or 11 on the x86-64 branch); the one that has the object is used, as a listen server has two |
| `CGameMovement::WaterMove` | The vtable of `GameMovement001`, by what the function does |

Differences between the branches that remain: the Linux x86-64 modules reach globals through the
GOT, their bubble check is a function of its own instead of two copies, the fleck check branches
the other way round, and the fields of `CBaseEntity` are in other places (all offsets are read from
the code).

What is changed in the game: detours on `UTIL_BubbleTrail`, `FluidStartTouch`, `FluidEndTouch` and `CCollisionEvent::ShouldCollide`, on `SetWaterLevel`
with the first override and on `FireBullets` with `SetMPEffects(true)`; the vtable entry of
`WaterMove` (server and client); and, in the client, one jump (flecks off) or one call (enhanced), and the call that draws the ring of a splash.

## Water volumes

```lua
local id = waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, liquid [, preview]])  -- world-space box; liquid "water" (default) or "slime"; preview: see below
local id, nx, ny, nz, dist = waterleveler.AddHull({x1, y1, z1, x2, y2, z2, ...} [, liquid])  -- convex hull, <= 128 faces; also returns the surface plane
waterleveler.HullFaces(id)  -- the faces of a hull as flat tables of corners (used for drawing)
waterleveler.AddHullGroup({flat, flat, ...} [, liquid [, preview]]) -- one id for several hulls (a concave shape): each hull is its own Volume entry with that id, so point queries are the union and RemoveVolume(id) removes all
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
waterleveler.SetVolumeCurrent(id, x, y, z)  -- the current (units/s) that players in it drift with
waterleveler.BubbleClips()            -- server: bullet bubble trails clipped to a volume
waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options] [, parent])  -- the entity of `parent` (a PhysObj) does not touch it; experimental buoyancy; options.contents = "water"|"slime"
waterleveler.CheckFluid(options)      -- true, or nil and why AttachFluid would refuse them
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
volumes. Batches can be in each other: only the outer `EndBatch` rebuilds, so one that is never ended
holds back every later change. `WLWater.Batch(core, f)` ends it after an error too. A volume added with
`preview` replaces the last preview and has a list of its own: only the client's drawing of a view's water
sees it, it is not one of the 256, and `ClearVolumes` takes it too. A listen server's host shares the server's collision data, so its client module adds
no brushes of its own (`SetBrushes`, told by the server's reset message).

Limits (read these):
- **No real water surface.** Rendering water needs map data compiled into the BSP; a brush
  added at run time has no faces. One volume at a time can have the views of a map's water ([RENDERING.md](RENDERING.md)). `autorun/client/waterleveler_volumes.lua` draws a
  translucent mesh instead.
- **Player prediction.** The client predicts with its own collision data. Without the client
  module a player on a dedicated server sees prediction corrections (stutter).
- **Sides.** A hit splashes on any side, but without the flat ring on the water, which stuck out of it: only the
  surface has that, the face that points up the most, also when it is turned. The game does not look, as a map's
  water has no sides: a crowbar splashes on every face, and a bullet on every one less than about 72 degrees from
  level (measured from 0 to 135). The ring is `FX_WaterRipple`, which `FX_GunshotSplash` calls for both; that one
  call is redirected in the client (`client/splash.rs`). The server sends the place of an effect in steps of 1/8 per
  axis, so the point is up to 0.25 units off a slanted face: with a limit of 0.1 some hits had the ring (`render.walls`).
- **Buoyancy.** Props float only if a vphysics fluid controller exists; contents alone do
  nothing. A map's water brush is a static physics object with the `water` material plus
  `physenv->CreateFluidController(obj, &fluidparams_t)` (vtable slot 11; read from
  server.dll's world setup and vphysics.dll). `waterleveler.AttachFluid(physobj, nx, ny, nz,
  dist [, damping] [, options])` does the same for a PhysObj you created (plane in world space,
  normal out of the fluid); `options` is an optional table (also accepted as the 6th argument)
  described under Fluid settings. `waterleveler.DetachFluid(id)` removes it; **detach
  before the entity is removed**. The Water Volume tool builds one per volume.
- **Bullet bubble trails.** `UTIL_BubbleTrail` clips a trail by water depth only, never
  sideways, and sends one temp entity with `count` bubbles for the whole remaining segment. A
  shot leaving water through a side therefore produced a trail as long as its flight, and a
  few of those overflow the client's 500 temp-ent limit. The function is detoured: the engine
  is asked for the point contents along the trail (`IEngineTrace::GetPointContents`, every
  16 units, the surfaces found by bisection) and only its first stretch through water is
  kept, with `count` scaled to match. This covers any water: the map's, brush entities' and
  volumes. A trail with no water found is left alone.

### Fluid settings

`density` (kg/m³), `damping`, `friction`, `torque`, `viscosity`, `viscosityinput`, `balldamping`,
`aerodynamics` and `currentx`/`y`/`z` belong to one fluid: they are written into the values its own
vphysics controller and buoyancy solver use, so two volumes with different settings do not touch each
other, and no shared physics material is changed. The offsets are read from vphysics' code when a
fluid is made. The defaults are what a map's water has: density 1000 (slime 2000), and the rest as in
the table below.

What each did to the same wooden crate (density 700) in one second, spun and pushed under water. Live
on the dev branch; Linux and Windows gave the same numbers:

| Setting | Moved (units) | Spin left (degrees/s) |
|---|---|---|
| defaults | 89.8 | 88.9 |
| damping -0.05 | 93.4 | 105 |
| friction 0 / 1 / -0.05 | 98.6 / 40.6 / 110.5 | 131 / 9.4 / 211 |
| torque -10 / 10 | 89.9 / 89.5 | 65 / 121 |
| viscosity -0.1 / 10 | 89.8 / 89.5 | 88.9 / 87.7 |
| viscosity input 10 | 97.4 | 114.7 |
| viscosity input -5, viscosity 5 | 56.6 | 80.7 |

Ball spin damping only acts on real spheres (`sent_ball`): 0, 0.01, 1 and -0.1 left a spin of 271, 214,
0 and 2696. Density: at 1000 the crate's middle rests 22.6 units under the surface, at 1600 about 1 to 3
above it, at 500 it sinks. Density 0 is a volume without physics for props: no buoyancy, drag or current. Below 0 the volume
pushes props down.

#### The template

`IVP_Template_Buoyancy`, 0x4C bytes at `CBuoyancyAttacher`+0x30 (the attacher is at the controller's
+8). Read from the code of the symbolized Linux build and checked by running the real libraries of all
four builds (Linux and Windows, dev and x86-64), which have the same layout and defaults.

| Offset | Field | Default | What it does |
|---|---|---|---|
| `0x00` | aerodynamics (32-bit bool) | 0 | Drag along a face's normal instead of against the motion |
| `0x04` | density, kg/m³ | the material's | Rewritten for each object: density × its buoyancy ratio. The fluid's own is at attacher+0x90 |
| `0x08` | damping | 0.01 | Pressure drag on faces that meet the flow; × density, quadratic in speed |
| `0x0C` | friction | 0.05 | Drag along the whole wet surface; × density, quadratic, independent of damping |
| `0x10` | torque | 0.01 | Scales the turning force of the drag |
| `0x14` | epsilon | 1e-10 | A tolerance (smallest area, volume, speed²). Not a setting: 0.1 already distorts |
| `0x18` | ball rotation damping | 0.01 | Slows the spin of real spheres, whatever the density; unstable from about 5 |
| `0x1C` | viscosity | 0 | How fast, per second, the water an object drags along stops |
| `0x20` | viscosity input | 0.1 | How fast, per second, that water takes on the object's motion |
| `0x24` to `0x48` | extrapolation settings | 0; ints 10, 15, 1, 1; floats 1, 1, 1, 0.01; int 1 | Dead: only functions that nothing calls read them |

- The dead ones: NaN, -1, the largest float and 0 in each left a box and a ball bit-identical on all four
  builds. Their names are only partly known (`0x30` picks a mode, `0x34` a flag, `0x48` steps ahead).
- `damping`, `friction` and `torque` depend on the density; the other three do not.

#### Limits

`WLWater.FluidLimits` and `FluidSettings::check`. The server clamps what it receives, and refuses a
density out of range, or a viscosity input below 0 without a viscosity at least as large.

| Setting | Limits | Why |
|---|---|---|
| density | ±3000 | Unstable when a fluid is 25 to 50 times as dense as an object; the lightest material is 150 |
| damping, friction, torque | ±10 | Always finite, singly and together. Negative damping or friction speeds props up to the engine's caps, and so can 5 or more on thin, light props; they can then leave through walls |
| viscosity | -0.1 to 10 | Below 0 the dragged water grows exponentially |
| viscosity input | ±10 | Below 0 it needs a viscosity at least as large, or it grows the same way |
| ball spin damping | ±1 | Below 0 it spins balls up |
| currents | ±1000 | |

How long negative viscosity lasts, in the real Linux library without a game (an overflow becomes NaN, and
NaN can crash the server):

| Viscosity | Input | Result |
|---|---|---|
| -10, -1 | 0.1 | Overflow after about 4 s, 30 to 66 s |
| -0.3 | 0.1 | Overflow after about 110 s |
| -0.2 | 0.1 | In 10 minutes 6 of 60 runs crashed and 5 gave NaN |
| -0.1 | 0.1 and 10 | 80 of 80 fine for an hour, always awake |
| 0 | -0.5, -0.02 | 11 of 60 crashed, 1 of 60 crashed |
| at least the input's size | below 0 | 180 of 180 fine for 10 minutes, 80 of 80 for an hour |

This is evidence, not proof: below 0 the growth never stops while a prop stays awake, it only takes much
longer than an hour. One run gave NaN from a fault of vphysics' own, a near-zero division
in `IVP_Contact_Point::friction_force_local_constraint_2d`, which has nothing to do with fluids.

#### Negative density

The solver starts with `if (density <= 0) return 0;` (`xorps xmm0, xmm0; comiss xmm0, [this+density]; jae`).
The first fluid with a density below 0 changes that `jae` to `je`, one byte, until the module is unloaded
(`find_density_patch`): 0 and NaN still return there, only negative values are let through. 0 would be
safe anyway: nothing divides by the density, and ±1e-45 to ±0.001 act like 0.

| Build | The `comiss` in the file | Density in the solver |
|---|---|---|
| Linux, dev | `0x125236` | `+0x2C` |
| Linux, x86-64 | `0x1348D1` | `+0x28` |
| Windows, dev | `0xACB3B` | `+0x2C` |
| Windows, x86-64 | `0xB6D79` | `+0x28` |

Similar code that compares a computed value with a field at `+0x2C` is something else, so `density_check` also
wants the zero before the comparison and the cleared sums after it.

- Damping and friction are multiplied by the density, so `tune_fluid` gives them the density's sign:
  positive ones slow props down whatever the density.
- Speed a wooden crate gained in 0.15 seconds, live, without drag (Linux and Windows the same): 42 at
  density 1000, -96 at 0, -160 at -500, -221 at -1000, -438 at -3000.
- Ordinary fluids are bit-identical with the patch on all four builds. In the real Linux library, 16
  random runs of 10 minutes at each of -1, -100, -1000 and -3000 were fine; with drag at ±10
  props reach the speed caps and can leave through walls, as they do at positive densities.
- All fluids share the code: once patched, an object that another addon gave a negative buoyancy ratio
  is pushed down by ordinary water too, instead of being left alone.

vphysics takes a current as metres per second (39 units), not units: a current of 40 moved a prop 823
units in 1.5 seconds, and a player 60. That is how it always was for props here, and it was left alone.

### Currents and players

The volume's current also carries swimming players (`shared/movement.rs`), on the server and in the
prediction of a client that has the module. The engine's own currents (`CONTENTS_CURRENT_*`) are
six fixed directions at fixed speeds, so `CGameMovement::WaterMove` is wrapped instead: swimming,
friction and sinking work relative to the moving water, and the player drifts with exactly the
current.

- Only a swimming player (water level 2 or 3) is carried; wading players are not.
- The player keeps the speed on leaving the water, as after a `trigger_push`.
- In overlapping volumes the strongest in each direction counts, per axis: equal currents do not add
  up, and opposite ones cancel.
- The current turns with a volume's parent.
- Buoyancy off means no current for players either. Swimming does not depend on it.

## Duplicating and saving

The duplicator, [Advanced Duplicator 2](https://steamcommunity.com/sharedfiles/filedetails/?id=773402917) and saves keep
volumes with every setting (`WLWater.Describe`, entity class `wl_fluid`). A parented volume is
stored on its parent. Pasted turned, the shape and the current turn with it. What is loaded is
checked like a new volume, and each refused one prints why.

Advanced Duplicator 2 calls `OnEntityCopyTableFinish` with its own `PhysicsObjects` and `BuildDupeInfo` in the table and
fails without them (`AreaCopy`: "bad argument #1 to 'pairs'"). It can also unfreeze what it pastes, so the object of every
volume is a shadow, which does not fall. What it does not copy is what has `DoNotDuplicate` or is refused by `CanTool`
with the mode `advdupe2`. `physics.dupe2` runs the Workshop's version, if it is installed.

## Parented volumes

`opts.parent` (the tool's right click) makes a volume follow an entity. It keeps the shape it
was made with; every tick the server, and the client for itself, works out the matrix from
where the entity was to where it is, and hands it to `MoveVolume`. The drawn mesh stays as
built and is drawn through the same matrix, until another face is on top (see below). The volume goes when the entity does. The fluid
object follows as `func_water_analog` (`CFuncMoveLinear`) does: it is made a physics shadow
and `UpdateShadow` glides it there with its one controller, whose surface plane vphysics keeps
relative to the object. The entities of a volume are all in one place, so that is worked out once. A turn counts
as a move when it takes the volume's farthest corner 0.05 units, not at a fixed angle. Never destroy a controller and keep its object: `DestroyFluidController`
frees the surface descriptor but leaves the buoyancy solver on the object, which then reads freed
memory in the next step (the crash this used to cause). The parent does not
touch its own water: the hook of `ShouldCollide`, which vphysics also asks for fluids, says no for the two
(the last argument of `AttachFluid`: set later it is too late, as vphysics looks at once what is in a fluid). So that water does not lift or slow it and it makes no splash in it, which it did whenever it moved
or the fluid was made again (`physics.rider`). Props constrained to it still float, and so does the parent in other water.
Before, its buoyancy ratio was set to 0 again and again, as every change of its mass undid that.

**The surface is the face on top now.** The module works it out on every move. vphysics keeps its plane where it was in the
object, so props splashed at a wall of a volume that had tipped over, and floated to it: `retop` makes the fluids again
once the volume has turned 10 degrees, at most four times a second. Each controller goes with its object, in one tick, and
what is in the water makes no splash by it. The client takes the faces with the new surface from the module
(`findTop`). The Water shader ignores the model matrix for normals and tangents (a map's water is never turned), so these
are in the world's directions in the mesh, which is made again for each degree of turn (`physics.tipped`, `render.tipped`).

Because the fluid moves, it also runs into the ground, which the engine's fluids never do. vphysics then tells the game that the ground entered the water, and `PhysicsSplash` asks
for its extent (`CollideGetExtent`): displacement ground that is a virtual mesh has no compact
surface, so that read a null pointer (`d2_coast_08` crashed on the first volume dropped on it;
`gm_construct` has other ground and did not). `FluidStartTouch` and `FluidEndTouch` are therefore
skipped for objects that are `IsStatic`; frozen props are not. With Infinite Map, a parent that leaves the volume's chunk is not handled.

Lua is linted and formatted with [GLuaFixer](https://github.com/FPtje/GLuaFixer) (`glualint.json`; CI checks both; `glualint --pretty-print-files addons` formats).
Lua is also type-checked with [LuaLS](https://github.com/LuaLS/lua-language-server) (`.luarc.json`, with the Garry's Mod annotations through the CFC reusable workflow; every check is on except the few that contradict GLuaFixer's style or Garry's Mod's globals, each explained in the config).

Scripts (all loaded automatically as part of the addon), one file per realm so each side only gets the code it needs:
`autorun/waterleveler_volumes.lua` (shared: the `WLWater` table and placement),
`autorun/server/waterleveler_volumes.lua` (volume entities, undo and cleanup, networking) and
`autorun/client/waterleveler_volumes.lua` (materials and drawing), plus
`autorun/client/waterleveler.lua` (the client module loader and the spawnmenu option), all under `addons/waterleveler/lua/`.
Tool: **Water Volume** under Tools > Construction (size per axis, vertical offset up to the
biggest size, buoyancy, density and material; the volume is previewed where you
are looking).
A volume whose material is empty is not drawn at all (no mesh); it still works for the engine. The tool's collapsed Debug section (client-only) draws every volume as a solid color and/or outlined (`waterleveler_debug_fill`; `waterleveler_debug_outline`: 0 disabled, 1 always visible, 2 fades behind geometry, 3 hidden when blocked), in fixed colors (blue water, green slime). It also has the switch for the workaround for `shaderapidx12` (`waterleveler_debug_dx12_props`, see [RENDERING.md](RENDERING.md)). Volumes are drawn with the material on both sides.

The "Underwater screen warp" option (`waterleveler_underwater_warp`, a client setting) is about the screen overlay underwater. In the water of the view the game draws it: the `$underwateroverlay` of the material from below (the `$bottommaterial`), with its own strength. About half of the game's water materials name none (`nature/water_canals03`, `dev/dev_water2`), so there is none in them, as on a map. Only the engine draws it, never a script: a volume that is not the view's water has none. Volumes are depth-tested underwater too, like a map's water. World-water style materials reflect `engine/defaultcubemap`, as a mesh has no cubemap of its own.

Volumes with a material of the `Water` shader (the default, `gm_construct/water_13`, is one) are drawn as the game's own water: the closest one has the reflections, refraction and fog of a map's water (if its surface is not level, a level one's reflection and no fog by depth), and so has the tool's preview. Sides and bottom are drawn too, from outside and from inside, unlike a map's water, which usually has none there. Underwater, the player's `WaterLevel()` decides whether there is fog, not where the camera is: there is none below level 3. Only for the player's own view: other cameras, vehicles, spectators and the dead have it where the camera is. "Water fog" (`waterleveler_water_fog`) is 2, Enhanced (the default: what is outside the volume has no fog, for one more drawing of the scene), 1, Enabled (the game's own, which goes by distance only), or 0, Disabled. The sides do not reflect; they have as much of the fog as the surface has, so the same color. Other materials (`nature/water_movingplane`, slime, pictures) are drawn with their own values on a mesh. [RENDERING.md](RENDERING.md) has how it works and its limits.

Each volume can have its own fog and colors (`look`, the tool's "Liquid customization" section, `waterleveler_look` while it is open): they are written over `$fogcolor`, `$fogstart`, `$fogend`, `$reflecttint`, `$refractamount`, `$reflectamount` and what moves the ripples of the addon's copies of the material, and nothing is laid over the water. The server cleans them (`WLWater.CleanLook`), sends them with the volume and keeps them in copies. Seen from above the game only uses the distance between start and end; the start counts underwater. With a long distance the surface of a shallow volume is hard to see from above, reflections included: the game fades shallow water. The game ignores `$refracttint`, in the map's own water too (measured with both renderers), so a look has no color for it.

The four numbers of a look (`WLWater.LookNumbers`) are optional: one that is missing, or below 0 in the tool, leaves the material's own, which is not the same from above and from below. The distortions are the shader's amounts, 0 to 10 (the most any material of the mounted games has); faces that refract the screen stay at 0.1 at most. Ripple size and speed are multiples:

- Nearly all water (76 of 79 materials) is moved by the game's `TextureScroll` proxy, which writes the whole `$bumptransform` each time the material is bound, so setting that matrix does nothing. A proxy can read its numbers from parameters, so those of the copies read `$wl_rate` and `$wl_scale`, and a change of the two takes effect at the next draw. Without a proxy `$bumptransform` itself is changed, around its own center.
- With `$scroll1` the shader adds two more layers, which it moves by `$scroll1` and `$scroll2`. Speed changes them too, but never to quite 0: the shader has another pattern for that. Their size is fixed in the shader, so for such water (`gm_construct/water_13`) size changes one layer of three.
- The speed is that of the texture, so larger ripples also cross the water faster.
- Many materials also step through the frames of their normal map (`AnimatedTexture`, as in `nature/water_canals_water2`). That proxy reads its rate once, so those ripples keep changing at speed 0.

`WLWater.LookSupport(material)` says which settings a material has use for, from the shader, the parameters as loaded and the proxies; the tool hides the others, and drawing ignores a look for what is not water. Distortion and ripples need a `$normalmap`, the reflection settings a `$reflecttexture` that is used, and speed something that moves. The wrappers of other materials have none of it.

The copies are made from the material's file. Parameters in blocks for some systems (`">=dx90"`) are taken if the loaded material has them (`nature/water_canals_water2` was black without), and water that reflects only a cubemap is drawn without it (a mesh has none, and it was black).

Checked live (dev branch, Windows client): a listen server, and a client that joined the Linux dedicated server with 101
volumes there (in three messages) and then got a parented one and its copy. Missing and explicit 0 values arrived as they were. In singleplayer a save keeps them, and one without them loads with the material's own. Not checked in a game: the x86-64 branch.

Without the client module, upright boxes are drawn as plain colored faces. Tilted volumes, other shapes and groups are not
drawn, since the module works out their faces.

The "Fleck particles" option (`waterleveler_underwater_flecks`, a client setting) is about the floating specks while you are underwater. They are `fleck_cement` particles that `C_BasePlayer::CreateWaterEffects` spawns while the water level is 3, in a cube around you and only kept below the water surface, so beside a wall of water they appear outside it.
- **Enabled** (1): the game's own.
- **Enhanced** (2, default): none outside the water. The function's own call of `CParticleEffect::AddParticle` (found after the particle size is loaded) is sent to code that returns null for a point whose contents are not water (`EngineTraceClient003`); the game already handles that. Nothing else that makes particles passes through it.
- **Disabled** (0): the function's `GetWaterLevel() < 3` check, found by signature (`FLECK_SIG`), is patched so that it always returns early: Windows and the Linux x86-64 branch have a `jae`/`jg` over the early return that becomes two NOPs, the Linux dev branch has a `jbe rel32` to it that becomes `nop; jmp rel32`.

The bytes are put back when the module unloads. If something is not found the option does nothing and a warning is printed.

Material icons in the spawnmenu (the stock one and Extended Spawnmenu's) have a right-click option "Use in water volume" (below "Copy to clipboard") that sets `waterleveler_material` and switches to the tool.

Every numeric `waterleveler_*` convar has limits (sizes 1-32768, offset +-32768, fluid settings as under Fluid settings), and the server clamps what it receives. The muffled underwater explosion sound needs the blast to be more than 128 units below the surface (the client looks up to 512). An `env_explosion` goes off 8 units above its entity.

Debugging: `waterleveler_status` prints the server's status (hooks, counters, your water level) and then your
client's (module, counters, your eyes against the volumes). In the server's console it prints the server's only,
with every player.

### Controllers of a shape

Each surface plane of a volume has one `wl_fluid` entity with one physics object (`PhysicsInitMultiConvex`) and one
controller. Hulls that share their plane share it. Before, every hull had its own, and a prop over the seam of two was
floated by both: a crate rose at 173 instead of 42 units/s after 0.15 s and came to rest 50 units too high. The
hole of a ring stays dry.

| Shape | Controllers before | Now |
|---|---|---|
| L, U | 3 | 1 |
| Ring | 4 | 1 |
| Ring tilted by 10 degrees | 8 | 3 |
| Staircase (three heights) | 3 | 3 |

Different planes keep their own controllers. A Lua entity has one physics object, so they are entities of their own
too, removed with the first. At the ridge of a diamond a prop is still in both (287 instead of 79 units/s after 0.3 s).
If one piece fails, nothing of the volume is left and nobody is told of it; options are checked before anything is made.

**One controller for different planes: rejected.** With one plane for all, crates in a staircase came to rest 14 and 36
units too high, and one in a diamond 37: vphysics floats by the plane it is given. Changing where the splash is drawn would
not change that. `PhysicsSplash`, which both touch callbacks call, asks `GetSurfacePlane` once on all four builds, so a
correction for splashes alone could be one place, without patching where the effects are sent. There is
no gain to weigh against its risk while every plane has its own controller.

### `SetParent`: tried and rejected

Live on the dedicated server (dev branch), with the volume's entity as a native child of a moving `prop_physics`:

- With `MOVETYPE_VPHYSICS` the physics object stays where it was made (204 units off after a second).
- With `MOVETYPE_NONE` the object and its controller stay the same ones and follow while the parent is awake, but when it
  sleeps the object turns back to its first angle (66 degrees off, every time), and a frozen parent that is turned leaves it
  61 units behind for a moment and its angle wrong until the parent wakes.

`UpdateShadow` was right in every one of these, costs 8 to 12 µs for 32 volumes, and brushes, prediction and meshes need
`MoveVolume` anyway.

Turning 32 boxes on one parent takes 126 to 143 µs a tick (155 to 172 before), 8 hulls of 64 points (496 controllers) 505 to
748 µs (778 to 887), standing still 23 µs (24). Of the boxes' time the brushes are 28 µs and the shadows 8 to 12; of the
hulls' 165 and 165. The rest is Lua.

A copy of a prop keeps its volumes when the original is removed before it is pasted: the duplicator's copy has the
entity's own `EntityMods` table, so it is replaced, not changed.

Live with this: the dedicated server, singleplayer, a listen host, and a remote client with and without the client module
(all dev branch). The first override takes 1.0 ms instead of 2.1 now that the edict is not searched for. Only
by the tests: the x86-64 branch. Not tried: Infinite Map, picking a parent up by hand, several clients.

## Verified vs not

Verified by `cargo test` (the tests that need a game binary take its path in `SERVER_DLL_X64`,
`CLIENT_DLL_X64`, `ENGINE_DLL_X64`; on Linux, per build, `SERVER_SO_X64` / `CLIENT_SO_X64` /
`ENGINE_SO_X64` for the dev branch and `SERVER_SO_X86_64` / `CLIENT_SO_X86_64` /
`ENGINE_SO_X86_64` for x86-64; `VPHYSICS_DLL_X64`, `VPHYSICS_SO_X64` and `VPHYSICS_SO_X86_64`): the signatures match exactly once; the detour and trampoline
run the **real `SetWaterLevel` machine code**, and uninstall restores the bytes; the volume
store and hull maths, including moving; and each engine's own point-contents code finds an
added box.

Verified by the live tests ([tests/live](../tests/live/README.md)) in the Windows game, dev and x86-64 branches (`shaderapidx12` only supports dev): the contents of every
shape at random angles, traces, slime, the player's water levels and a crate's floating depth against the map's own
water (also with `COLLISION_GROUP_WORLD`), shapes turned by nearly right angles, density, 256 volumes, removal, map cleanup, invalid arguments, every option's limits, the underwater warp, the three kinds of fog, what each fluid setting does to a crate (and ball spin damping to a ball), currents
for props and swimming players, and what is inside a volume that is being made, and volumes that follow an entity: put elsewhere, turned, thrown, asleep, with a changed mass, removed and copied.
Also, with the default renderer and with `shaderapidx12`: what each setting of a look does, the fog by distance and close to a side, the mirror image of what is above, things behind, in and before water,
the order of several volumes, flecks, the debug views, the preview against the placed volume, and every listed material
that is installed (80). By the name of the sound: explosions (`env_explosion`, barrel, grenade, RPG, SLAM) are muffled from
the same depth as in the map's water, 128 units, and never in slime. With two players on a listen server: a player's
prediction is the server's position exactly, in still water, in a current and in a turned hull, and up to 7 units off
without the client module; both players get each entry and crowbar splash once, and see underwater bubbles; and who joins
late has the volumes.

Verified in a live game (Windows x64 and Linux x64, singleplayer, listen server and dedicated
server, default, dev and x86-64 branches where each exists, `gm_construct`), with the brush
volumes: swimming, bullet and shotgun splashes, explosion muffling, several volumes, hulls and
groups, slime, buoyancy, smooth multiplayer, and no crash could be provoked. Also bubble trail
clipping in all water (the map's too) and the "Fleck particles" option.

Verified on dedicated servers (dev branch on Linux and Windows, 64-bit, 4 player
slots, no players): with `SetMPEffects(true)` a submerged entity's bullets make bubble trails, and with it off, or from a
dry shooter, they make none. Also there, with a bot and props on `gm_construct` and, after a map
change, `gm_flatgrass`: water level overrides; density, each fluid setting, and invalid values;
currents in every direction for swimming, wading and prop-touching players, overlapping volumes and
a turned parent; duplicating and saving through JSON, also turned; 256 volumes at once; removing a
fluid with a prop in it; moving and removing a parent; map cleanup; and a clean exit (Linux).

On a dedicated server, a client that does **not** have the client module installed sees
prediction errors and is missing the effects its own water queries make. Binary modules cannot
be sent by the server, so every player who should see volumes correctly needs
`gmcl_waterlevelercore_win64.dll` or `gmcl_waterlevelercore_linux64.dll` in
`garrysmod/lua/bin`. Who lacks a module gets an error with the link to the repository, which the main menu
lists under Problems (`FireProblem` itself exists only in the menu's Lua).

Known game bugs (not caused by this module): crowbar hit splashes and bubble trails are
missing in multiplayer (see Multiplayer effects).

Not verified:
- The Enhanced specks (now the default) against a side wall, and box traces at a slightly turned volume as a
  real client predicts them: the client module has the same code, but only servers and the tests ran it.
- Moving a parented fluid as a physics shadow, and destroying the object of a removed one. (The earlier crash fix, which rebuilt the fluid, was confirmed.)
- A dedicated server with several clients at once.
- Parented volumes, and more than 27-35 volumes at once (the fix for that limit).
- The new controls of the tool.
- The x86-64 branch on Linux and its dedicated servers: checked only against their files.
- Linux: the x86-64 branch's game client loads `client_client.so`, `server_client.so` and `lua_shared_client.so`.
- Game updates: everything is found by signature, so an update that changes a function
  disables only what needs it (`HookStatus()` says which).

## Removing a volume with props in it

vphysics keeps a list of the fluids each physics object touches and calls the game's `FluidEndTouch` for them when the object is destroyed, even for a fluid controller that was destroyed in the meantime. The splash code in there read the dead controller and crashed the game. The function (`CCollisionEvent::FluidEndTouch`, found by signature) is detoured: for a controller this module destroyed, it skips the splash and does the rest (clears `EFL_TOUCHING_FLUID`, sends `ENTITY_EVENT_WATER_UNTOUCH`). `HookStatus()` shows `FluidEndTouch` when it is active.

The object of a destroyed fluid can last one more physics step, and a prop that reaches it in that step makes vphysics call `FluidStartTouch` with the dead controller (water removed while it moves onto a prop: crashed within seconds on both branches). That one is skipped.

The module remembers every controller it destroyed until the address is used again. It used to keep the last 256, but one tick can destroy more before the first callback comes: removing 400 fluids (200 diamonds) with props in them crashed the server on Windows and Linux, 100 did not. The list is only locked by the Lua thread and never across an engine call, so the callbacks' `try_lock` has nothing to lose to. Not handled: a fluid the game itself makes at a remembered address (`func_water_analog` made again by a map cleanup) would count as destroyed. Not seen.

## Multiplayer effects

`waterleveler_mp_effects 1` (a replicated server convar, on by default) restores three things
the game only shows in singleplayer, or never shows to the player who caused them:

- **Underwater bubbles** (`server/effects.rs`, `waterlevelercore.SetMPEffects`; nothing is
  touched while it is off from the start). The game makes them only when `maxClients == 1` and
  player 1 is at water level 3. The check is inlined twice (`FireBullets`,
  `HandleShotImpactingWater`), except on the Linux x86-64 branch, where both call
  `ShouldDrawUnderwaterBulletBubbles`; each copy is patched to test the shooter, which a detour
  on `FireBullets` remembers. They are temp entities sent while the player's command runs, which
  the engine hides from that player, so `UTIL_BubbleTrail` raises `te`'s `m_nStatusPushed`
  (+0x18, `te` from `VSERVERTOOLS002`) while sending during `FireBullets`.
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
dropdown; choosing one sets the density slider to that liquid's, and nothing else.

- The physics object of a volume is an ordinary solid until `AttachFluid`. What was inside then was taken for stuck
  (`CCollisionEvent::ShouldSolvePenetration`), which lasts a second: `CBasePlayer::VPhysicsShadowUpdate` let vphysics push
  players out (17 units sideways, when they moved), and crates were thrown 57 units. So the
  entity is `FSOLID_NOT_SOLID` before it has the object, which is all it needs: no collision group. Switching the
  collisions off once the object was made is too late. It is also why nothing can grab, tool or hit a `wl_fluid`, so it needs no
  hooks against that (`physics.hands`, `menu.context`). In volumes older than that, jumping in never pushed.
- Props in `COLLISION_GROUP_WORLD` (No Collide, thrusters, hoverballs) collide with the world only. They float in the map's water because its
  objects are the world's, and sank in volumes, whose objects are a `wl_fluid`'s. `hook_should_collide` asks the game about the world in
  place of a fluid's entity. Really giving the object to the world (`SetGameData`) also floats them, but the game ends with
  "VPhysicsDestroyObject tried to destroy a physics object that does not belong to this entity" when the volume is removed.
- `Hull::pieces` leaves out pieces that are thinner than about a unit and than a tenth of the widest (`SLIVER`): a side that faces up a
  little, as after a turn by nearly 180 degrees, has one, and vphysics refuses some of them, which refused the whole volume.
- Groups: `Hull::group_faces` removes the parts of a face that lie inside another hull of the group (sequential cut by that hull's planes, 0.01 slack); flush faces that overlap keep the earlier hull's. The debug outline skips edges between coplanar faces (the pieces' seams). The client treats every face with the surface's normal as a water surface. Unverified in-game.
- The drawn bottom of a hull starts `WLWater.BottomGap` above its lowest point (`ContactDepth`, and up to 1 unit more so that it does not flicker against the floor), like a box's: `HullFaces(id, cutZ)` / `GroupFaces(hulls, cutZ)` cut each hull there first (`Hull::trimmed`: the points above plus where the edges cross the cut, so the hull gets a real bottom face). Faces of a group are cut by the other hulls' planes exactly (no slack gap between pieces); only faces lying on a plane (within 0.01) count as inside it.

## Design decisions

- Server and client are separate DLLs (cargo features `server` and `client`). The Lua is split by realm (`autorun/client`, `autorun/server`, shared at `autorun`), with no realm in file names.
- The module is 64-bit only: Windows x64 and Linux x64, never 32-bit or macOS.
- Server patches are preferred over client ones, though client patches are still made. Explosion and underwater behaviour is fixed in `server.dll`, not with Lua hooks.
- Shapes are what Hammer's Vertex tool makes: convex, at most 128 faces. A concave shape is a group of hulls under one id.
- A volume's outer visual layer equals its collision box exactly. Only the inner `_beneath` layer is inset. Placement never offsets the position: the volume is made shorter on the contact face instead.
- `WLWater.Spawn` parameters are optional with real defaults. No material means no mesh.
- The goal is to replicate Source water as closely as possible. Sides, which a map's water does not have, splash without the ring.

## Status

The volumes are brushes, and the engine hooks for contents, traces and explosions are gone; the
underwater fleck patch (`waterleveler_underwater_flecks`) stays.

## Open work

- **Multiplayer effects**: see Multiplayer effects. The live tests have fast entry, crowbar and pistol with two
  players; stunstick, slow entry and exit were not tried. The signatures match on every build tested (dev and x86-64 branches on Windows and
  Linux), but the x86-64 branch was only run on Windows (singleplayer and a listen host with a second client).
- **FluidEndTouch patch**: probably unneeded if the object is destroyed before `DetachFluid`
  (the controller is then still alive in the callback), in the same tick. Untested.
- **Infinite Map support** (gmod-infinite-map by meetric1). Volumes should draw only in their
  own chunk (currently every chunk) and replace the addon's fake water (a global plane at
  z < -5000) if possible. Done: Rust `SetVolumeActive`; the server stores volumes
  chunk-relative and sends the chunk; the client reads it. Pending: occupancy gating
  (`PropUpdateChunk`), client view-chunk placement and shift drawing, `AnyInBox` for the same
  chunk only, ocean replacement, docs. All new Lua must be a no-op without Infinite Map.
- **Water rendering** like the map's: fog that ends at a volume's sides ([RENDERING.md](RENDERING.md), approach 2).
- **Set aside:** the envmap on the fake water flashed on a pistol shot (not rechecked with the
  default cubemap).

## Hooks

Each Lua hook is only there while it has something to do. `updateHooks` in the client's script decides it, after each message about volumes, when the preview comes or goes, and when the warp is switched.

| Hook | There while |
|---|---|
| `Think` (client), `Tick` (server) | a volume has a parent |
| `RenderScene`, `PreDrawTranslucentRenderables`, `PostDrawTranslucentRenderables` | there is a volume or a preview |
| `PreRender` (preview) | the tool gun is set to this tool (`gmod_toolmode`) |
| `SetupMove`, `FinishMove` | `waterleveler_mp_effects` is on, never in singleplayer |

Measured in the game where they run (gm_construct, Windows dev branch, singleplayer, µs per frame or tick, all hooks of the addon):

| | Before | After |
|---|---|---|
| Client, no volumes | 20 | 0 |
| Client, no volumes, the tool selected but not held | 19 | 3 |
| Server, no parented volumes | 1 | 0 |
| Client, 32 volumes, drawing | 400 | 377 |
| Client, 32 on one parent, `Think` | 54 | 31 |
| Server, 32 on one parent, `Tick` | 34 | 33 |
| Client, the preview's `PreRender` | 74 | 44 |
| Client, a volume in sight on a map with water (`RenderScene`) | 6 | 990 |

The differences for `Think`, `Tick` and the preview are mostly noise: that code is the same. The last row is new work, not overhead: the scene drawn apart for the volume ([RENDERING.md](RENDERING.md)). A volume made and removed every tick adds nothing measurable.

Left as they were:

- `PostCleanupMap`, `PlayerInitialSpawn` and `InitPostEntity`: they run on events, not per frame.
- Removing the preview's hook while another weapon is held: nothing tells the client of every change of weapon in singleplayer, so it would take a poll. That is the 3 µs.
- The module's vtable hooks: with no volume they are two uncontended locks a view. `touches` takes none for the map's water.

The splash hooks go by a message from the server when `waterleveler_mp_effects` changes, and by the convar when the client starts. Checked on a listen server.

## Collision brushes

Time to add and remove volumes, on `gm_construct` (5002 leaves). First: before the rebuild wrote out only
the leaves that change and kept a hull's sides. Second: before boxes were made into sides directly.

| Volumes | First | Second | Now |
|---|---|---|---|
| 1 box | 0.15 ms | 0.009 ms | 0.008 ms |
| 32 boxes | 0.31 ms | 0.040 ms | 0.012 ms |
| 256 boxes | 1.4 ms | 0.28 ms | 0.038 ms |
| 256 boxes, one of them moving | | 0.28 ms | 0.041 ms |
| 32 boxes, all moving and turned | | 0.094 ms | 0.090 ms |
| 32 hulls of 64 points | 21 ms | 0.063 ms | 0.031 ms |
| the same, one of them moving | | 0.36 ms | 0.30 ms |

Making a hull from points, once per volume (the new code gave the same planes, faces and sides as the old
for 4000 random sets of points):

| Points | Before | Now |
|---|---|---|
| 8 | 0.004 ms | 0.004 ms |
| 32 | 0.29 ms | 0.17 ms |
| 64 | 3.1 ms | 1.2 ms |
| 128 | 24 ms | 6.7 ms |

Attaching and removing a fluid, live: 2.7 to 0.68 µs on Linux and 7.0 to 0.82 µs on Windows, since the
function that lists the physics environments is looked up once; the environments themselves are always
asked for. With 600 more props it is 0.1 µs slower.

Measured and left alone:

- Reading the density getter and template layout again for each fluid: part of those 0.7 µs.
- Finding a player's current in one pass instead of one per height: 0.27 instead of 0.84 µs for a miss
  among 256 volumes, but 1.84 instead of 0.65 where they overlap. With 4 volumes it is 0.015 µs.
- An index for currents: at most 0.84 µs per move, and nothing when no volume has a current.

### Moving volumes

Medians of release builds, `9d86bcc` against the version after it. Live: the server's whole follow hook
on the Windows dev dedicated server (`gm_construct`, LuaJIT 2.1, 60 runs, the parents moved before each), with
buoyancy. The 90th percentile is about 1.5 times the median in both.

| Per tick, live | Before | After |
|---|---|---|
| 1 volume on 1 parent | 23 µs | 9 µs |
| 32 on 1 parent | 507 µs | 110 µs |
| 32 on 32 parents | 491 µs | 137 µs |
| 128 on 1 parent | 1890 µs | 401 µs |
| 128 on 128 parents | 2070 µs | 480 µs |
| 32 on 1 parent, turning | 539 µs | 165 µs |
| 1 moving among 256 | 65 µs | 52 µs |
| 8 hulls of 64 points, moving only | 2.3 ms | 0.53 ms |
| the same, turning | 2.4 ms | 1.5 ms |
| 256 `MoveVolume` in a batch | 517 µs | 198 µs |
| A batch that changes nothing, 256 volumes | 37 µs | 0.1 µs |
| 32 volumes, parents still | 12 µs | 12 to 16 µs (the same code) |

Garbage per moving volume: 2.8 KB before, 1.0 KB after. Once: giving one parent 128 boxes, 60 to 16 ms.

| Rust, offline on `gm_construct`'s data | Before | After |
|---|---|---|
| 32 hulls of 64 points, one moving | 278 µs | 41 µs |
| the same, one turning | 280 µs | 190 µs |
| 32 boxes, all moving | 84 µs | 28 µs |
| 32 boxes, all turning | 84 µs | 86 µs |
| Faces of 32 touching boxes | 62 µs | 45 µs |
| Looking a fluid up among 256 destroyed ones | 0.06 µs | 0.01 µs |

The client's follow hook was only timed synthetically (the real script run in the server's Lua with the
game's drawing and network functions, and the module, replaced): 256 volumes of which none has a parent 0.4 to
0.1 µs, 1 moving 12 to 0.7 µs, 32 moving 374 to 18 µs. No client was run.

What changed:

- `WLWater.Follow` no longer works out the box around the volume: `WLWater.Bounds` does when it is
  asked, a few times a second. That was 10 of the 16 µs per volume. `VMatrix:Unpack` gives the rows.
- A parent is kept from floating once per tick, not once for each of its volumes.
- The client goes through the volumes with a parent, not all of them.
- A description for the duplicator is made once per volume, not again for all of a parent's with each new one.
- A hull that moves without turning takes its brush sides along. They start from the first hull turned
  that way, so rounding does not add up. An edge that two faces share is looked at once.
- Moving a volume does not look through all of them for currents (a turned current is still one), and a
  batch that changed nothing does not rebuild the brushes.
- A face that lies wholly outside another hull is found before anything is cut.

4000 random hulls, as made and moved: the same planes and faces as the old code, the same sides as made, and
after moves of thousands of units 0.3% of the sides differ by rounding (either way; both fit the hull
equally well). 1500 groups: the same faces and pieces. The modules grew by 15 KB (server) and 7 KB (client).

Tried or measured, and left alone:

- Looking at each edge only from its lower corner: loses sides of hulls with points inside a face.
- Cutting a polygon into both halves at once: groups 20% faster, `HullPieces` 18% slower; both happen once.
- Skipping `HullPieces` for a hull with one surface: 1 µs of 225 for a box.
- Keeping the inverse matrix for `volumeAt`, or a moving volume's radius: about 0.1 µs per volume and frame.
- The per-volume scratch memory in `add_brushes`.
- Attaching hulls: 32 hulls of 32 points in one place take 2.9 s, nearly all of it vphysics making
  about 1000 overlapping convex objects. 8 apart take 63 ms.

### Slightly turned volumes

A box trace could stop up to 17 units (random shapes, offline) before a volume that was turned by less than
half a degree: a face nearly along an axis was taken for the side of the box around the volume, and the
distance of a bevel was compared with that of another plane, both measured at the world's origin. Far from
it, or on a wide volume, a tiny turn moves such a distance by many units. Now a face counts as a side of the box
only if all its corners are on it, and planes are compared where the edge is. To reproduce: a box of
1000 x 1000 x 100 units turned by 0.03 to 0.6 degrees, and a box swept down to it from above.

| | Before | After |
|---|---|---|
| Live, 10080 swept traces at 336 poses: a box stopped too early by at most | 5.3 units | 0.002 |
| the same: a moved volume and one made there differ by at most | 0.2 units | 0.03 |
| Offline, 359160 boxes against the separating axis test: wrong by more than 0.15 units | 89 | 0 |

Live is both dev dedicated servers (`gm_flatgrass`), water and slime, up to 14000 units out. Point contents were
right before too. The sides are the same with and without FMA instructions.

### Turning volumes and the scripts

`2513fc6` against the version after it, as in Moving volumes (Windows dev server; medians of two runs each).
The fix alone costs nothing that can be measured.

| Per tick, live | Before | After |
|---|---|---|
| 8 hulls of 64 points, turning | 1.35 ms | 0.67 ms |
| the same, moving only | 0.50 ms | 0.46 ms |
| 32 on 1 parent, turning | 167 µs | 117 µs |
| 32 on 1 parent, moving only | 103 µs | 105 µs |
| 1 moving among 256 | 54 µs | 48 µs |
| 256 `MoveVolume` in a batch | 200 µs | 135 µs |
| 128 on 1 parent, a tick that wakes props | 3.6 ms (at most 8.6) | 1.1 ms (at most 1.4) |
| 8 hulls of 64 points, a tick that wakes props | 1.4 ms | 0.8 ms |

| Rust, offline | Before | After |
|---|---|---|
| `brush_sides`, 64 points | 107 µs | 28 µs |
| `brush_sides`, 32 points | 41 µs | 12 µs |
| `brush_sides`, a box | 2.5 µs | 0.85 µs |
| Turning a hull of 64 points | 5.2 µs, 126 allocations | 1.6 µs, 2 allocations |
| Memory per pose of a hull of 64 points | 9.4 KB | 2.8 KB |
| Making a hull (`from_points`), 64 points / a box | 0.49 ms / 2.2 µs | 0.48 ms / 2.6 µs |

- All poses of a hull share its faces and edges, kept as the numbers of its corners (`Shape`).
- `brush_sides` asks first whether the whole hull is behind a plane, and whether it has the plane only then.
  The corner that ruled out the last one is tried first.
- The volumes of one parent wake the props around them in the same tick: each prop once, not once per volume.
- A volume that is removed or switched off twice, or does not exist, no longer has the brushes rebuilt.
- Data that is restored more than once (`duplicator.RegisterEntityClass`) had its current turned again each time,
  since the saved table itself was changed. It is copied now.

The old and new scripts were run side by side in the server's Lua: the same shapes (4000, within 0.001 units), net
messages, buoyancy pieces, menu, tool options and previews, and the same 63747 drawing calls, with the
game's drawing functions recorded. The preview costs 2.6 µs per frame as before, and 34 instead of 39 KB of garbage when
the shape changes. In all, production source went from 413711 to 399653 characters.

Measured and left alone:

- Physics shadows: 6 to 9 of 150 µs per tick for 32 boxes, 100 of 620 µs for the 488 pieces of 8 hulls.
- Bubble trails: the engine keeps a shot's trail to some hundred units, so a bullet costs 2.5 µs more in 500 units
  of water and in 16000.
- Remembering a corner per direction, and testing eight corners at once in `brush_sides`: 1 to 2% faster, or slower.
- Not tried: SIMD by hand and a maths crate.
- Not copying a new volume's empty options: too little to measure, and longer.

The largest cost left is a turning complex hull (0.08 ms for 64 points, a third of it in `brush_sides`), then the
physics shadows of its pieces. Once, it is making the convex objects of overlapping hulls in vphysics.

### Liquid customization and materials

`f8f3be8` against the version after the customization controls. The Rust rows are both versions in one program, by turns (Linux,
portable build, medians of 60); the others are live (`gm_flatgrass`, Windows dev branch, singleplayer).

| | Before | After |
|---|---|---|
| 32 volumes with a look each: materials made | 256 in 59 ms | 158 in 36 ms, most when first drawn |
| the same again with other looks | 256 in 59 ms | 2 in 0.6 ms |
| First look of the preview | 2.3 ms | 1.1 ms |
| Choosing a view's water, 256 volumes, farthest first | 19.3 µs | 3.3 µs |
| the same, nearest first / eye inside the last | 2.9 / 0.16 µs | 3.0 / 0.15 µs |
| the same, no water materials | 0.15 µs | 0.25 µs |
| Adding and removing 1 / 32 / 256 boxes, `gm_construct` | 7.9 / 11.9 / 40 µs | 4.4 / 8.1 / 35 µs |
| 256 moves in a batch, without the rebuild | 101 µs | 75 µs |
| `brush_sides`, a box / a turned box / 64 points | 0.26 / 1.47 / 45.5 µs | 0.06 / 1.33 / 42.6 µs |
| Making a hull, a box / 64 points | 4.5 µs / 1.20 ms | 4.0 µs / 1.18 ms |

With the CPU's own instructions (`build.sh`) `brush_sides` only gains for an upright box. Both versions gave the same to the
bit: brush sides and pieces of 2360 poses, faces of 300 groups, and the water of 48000 views.

- The game never frees a material a script made, and each look had eight. Each is made when first needed (two at
  once, for the view's water), and the copies of a look that no volume has any more go to the next look.
- The pieces of a volume are added and switched together, so they are side by side in one list (`VolumeList::edit`).
  Only the neighbors of the closest volume are compared with it.
- Removing a volume that is switched off (the preview's) no longer rebuilds the brushes.

Measured and left alone:

- The preview when nothing changes: 40 µs a frame with the tool in hand, about 20 of it the trace, which the
  tool gun shares. `MoveVolume` is 2 µs, so remembering where it was is not worth it.
- Making the preview's hull once instead of for its faces and its volume: 4 µs each, only when the shape changes.
  Its brush rebuild is 4 to 35 µs, also only then.
- `RenderScene` without any water material: 3.5 µs.
- The material window: a search takes 3 ms, and 26 ms when 1000 rows are made. Only rows made as they
  are scrolled to would change that.
- Taking the sums in `leafs_in` out of its loop: no difference.

The largest cost left is the scene drawn apart (about 1 ms a frame, and only on a map with water), then what 32
volumes in sight take to draw (0.2 to 0.4 ms), then new materials at 0.23 ms each.

There are no older benchmark notes in the repository. The commits before the volumes were engine brushes
sped up trace hooks that no longer exist; `f03b53a` (signature scans 15 to 25 times faster) still holds.

- `brush_sides` (`shared/brush.rs`) gives a hull's planes with the bevels box traces need;
  `add_brushes` (`shared/collision.rs`) puts brushes in and takes them out. The data is found
  through `EngineTraceServer003` / `EngineTraceClient003`.
  A bevel is moved out to the furthest corner, or next to a face that is turned a little it cuts a layer off
  (up to 0.08 units were dry where two pieces of a ring met).
- A box whose bottom is level with the floor splashes only sometimes, since the hit lands on
  its boundary, so `WLWater.ContactDepth` is still needed.
- The leaf-brush list is indexed by `u16`: the leaves a volume touches get their list after the map's
  own, once for each distinct set of brushes. If that does not fit, all of it is written afresh, and
  then only the newest volumes are left out.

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