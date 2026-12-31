# Rendering volumes as the game's own water

An investigation only: nothing here is implemented. It answers what it would take to draw a volume made at run time, and the view from inside it, with the same systems as a map's water.

How each statement is known: **[binary]** was read in the dev branch's Windows `engine.dll` and `client.dll`, **[SDK]** is how the public Source SDK 2013 does it and has not been checked in Garry's Mod, and **[idea]** is a proposal that nothing has tested. No game client was run for this.

## How the engine draws water

1. For each main view the client asks the engine one question, `IVRenderView::GetVisibleFogVolume(eye)` (`VEngineRenderView014`, slot 10). It has one call to it. **[binary]**; the slot is the same on Windows dev and x86-64 and on Linux dev, and was not looked up on Linux x86-64.
2. The engine finds the BSP leaf the eye is in. A leaf (0x50 bytes) has a 16-bit index at `+0x42` into the map's water data, or -1. With an index, the eye is in that water. Without one, the engine looks for water that can be seen from the leaf. **[binary]**
3. The water data is a table of 12-byte entries: surface height, lowest height, and a texinfo index that gives the material. Its count and pointer are at `+0x20` and `+0x28` of the world's brush data. **[binary]**
4. The answer has the water's index and leaf, whether the eye is in it, the distance to the nearest water (from a per-leaf table), the surface height and the material. **[binary]**
5. From that one answer the client chooses the views. It reads the material's settings, the cheap-water distance and the `r_WaterDraw*` convars, and then draws the scene from above water (`CAboveWaterView`: reflection, refraction and intersection views) or from under it (`CUnderWaterView`). **[binary]** for the choice and the classes, **[SDK]** for the order.
6. Under water, the material's `$underwateroverlay` becomes the screen overlay, which is the warp. **[binary]** The fog comes from the material's `$fogcolor`, `$fogstart` and `$fogend`, through the same table. **[SDK]**
7. The reflection and refraction views are cut by a horizontal plane at the surface height and drawn to `_rt_WaterReflection` and `_rt_WaterRefraction`. `Water` materials such as `dev/dev_water2` sample those two textures. The depth fog seen from above is worked out by the world's own shaders, against that same height. **[SDK]**

`dev/dev_water2` asks for all of it: both textures, fog from 1 to 400 units, and `$bottommaterial` `dev/dev_waterbeneath2` for the surface seen from below. It has no `$underwateroverlay` of its own.

## What that means for a volume

A volume needs four things the map does not have for it: an entry in the water table, an answer that names it, a surface that is drawn, and a surface material of the `Water` shader.

Can be made at run time:
- **The table entry.** It is a small array with a count and pointer, so it could be copied, extended and swapped in, as `add_brushes` does for the collision data. It has to be put back before the map unloads. **[idea]**
- **The answer.** One vtable entry, found through its interface with no signature, as `WaterMove` is now. The module already knows exactly which volume the eye is in. **[idea]**
- **The surface.** The mesh the addon draws, with the real material instead of a wrapped one. **[idea]**

Cannot, or not in a sensible way:
- **World surfaces.** The map's water faces are in vertex buffers, sort groups and lightmaps built when the map loads. A mesh has to stand in for them.
- **Water per leaf.** Setting a leaf's index makes the whole leaf water, whatever the volume's shape. It is not usable on its own.

Hard limits of the native path:
- **One water per view.** There is one reflection, one refraction and one height. Of two pools at different heights only one can be right; the other has to use the cheap look (a cubemap).
- **Horizontal only.** The surface is a height. The sides of a box, a slope and a volume turned with its parent have no native reflection or refraction. Those faces need a cubemap or refraction only.
- **Fog is not contained.** Under water, the whole view is fogged by distance, also what is seen through a side in the air. From above, fog starts at the height, not at the volume's sides.

| Case | With the native path |
|---|---|
| Box or hull with a flat top, one in view | Reflection, refraction, fog by depth, native warp inside |
| Looking out through a side | Too much fog, and the outside is drawn as if it were under water |
| Sloped or turned surface | Cubemap or refraction only |
| Groups, hollow shapes | The mesh already leaves out faces between hulls. Being inside is the exact union, so a hollow is dry |
| Overlapping volumes | The one the eye is in wins; else the nearest surface. Changing over is visible as a jump |
| Moving volumes | Only the height changes, each frame. The entry must be written before the view is drawn |
| Camera crossing the surface | The client moves the split away from the eye by a small distance itself **[binary]** |

## `func_water_analog`

It is the closest thing the game has, and shows what is lost. It is a brush entity compiled into the map, so its shape cannot be made at run time. It is water for contents and its model has a water material, but it has no entry in the water table. So nothing chooses its height or material for the view: its surface shows whatever the reflection textures hold from a map's water, if there is any, and there is no fog or warp of its own. **[SDK]** This addon's volumes already match it for contents, movement and buoyancy. Using it alone would add nothing.

## The earlier experiment

`waterleveler-lux.patch` (reverted) took another road: two passes of its own shaders that add up, per pixel, how much water the view goes through, and one pass that mixes in fog, refraction and a baked cubemap. It handles what the native path cannot (contained fog, sides, slopes, hollows and several pools at once). It is not the game's water: it needs the DX12 renderer and five compiled shader files on every client, copies the screen and needs the depth texture, does not reflect anything that moves, and falls back to the present look everywhere else. Overlapping moving volumes count twice.

Its way of measuring the water along each pixel is worth keeping in mind for contained fog, whatever the rest becomes.

## Approaches

| | Native look | Containment | Needs | Main risk |
|---|---|---|---|---|
| 1. Native view (answer and table entry) | Yes, one flat surface at a time | No | 1 vtable entry, 1 table swap, client only | The table is used in more places than were read |
| 2. As 1, with per-pixel fog on top | Yes | Yes | 1, plus a shader that runs on every renderer | Two fogs have to agree |
| 3. Own shaders only (the experiment) | No | Yes | DX12 and shader files | Few players can use it |
| 4. World surfaces at run time | Yes | No | Vertex buffers, sort groups, lightmaps, leaves | Crashes, and breaks with updates |

Costs of 1, by what is drawn and not measured: the reflection view and the refraction view each draw the scene again, up to three times the scene in all, only while a volume with such a material is in view. The game's own water settings (`r_WaterDrawReflection`, `r_WaterDrawRefraction`, `r_cheapwaterend`) keep working and turn it down.

Risks of 1:
- Maps with no water at all have an empty table, and may never have made the two textures.
- Other users of the table (the fog state of each view, visibility, shadows) must accept an entry that no leaf refers to.
- On a listen server, or with several addons drawing extra views (mirrors, cameras), the question is asked for each view, so the answer must depend only on the eye.

## Recommended next step

Prototype approach 1 behind a client convar that is off by default, in this order. Stop at the first that fails:

1. Replace the vtable entry and, on a map **with** water, give that water's own index and material at a volume's height. This shows whether the client's views follow the answer, with no table change.
2. Draw a flat box's top with `dev/dev_water2` as it is, and compare with the map's water.
3. Extend the table, and repeat on a map without water (`gm_flatgrass`).
4. Then measure frame time with none, one and several volumes in view, and look at the sides from inside to decide whether approach 2 is needed.

Keep the present drawing for everything else: sides, slopes, and all volumes but the chosen one.
