# Rendering volumes as the game's own water

How a volume made at run time, and the view from inside it, are drawn with the same systems as a map's water. Approach 1 below is implemented (`src/client/view.rs`, and `waterFor` in the client's `waterleveler_volumes.lua`); the rest is what was looked into before.

How each statement is known: **[binary]** was read in the dev branch's Windows `engine.dll` and `client.dll`, **[SDK]** is how the public Source SDK 2013 does it and has not been checked in Garry's Mod, and **[idea]** is a proposal that nothing has tested. **[game]** was seen in the running game (Windows, dev branch).

## How the engine draws water

1. For each main view the client asks the engine one question, `IVRenderView::GetVisibleFogVolume(eye)` (`VEngineRenderView014`, slot 10). It has one call to it. **[binary]**; the slot is the same on Windows dev and x86-64 and on Linux dev, and was not looked up on Linux x86-64.
2. The engine finds the BSP leaf the eye is in. A leaf (0x50 bytes) has a 16-bit index at `+0x42` into the map's water data, or -1. With an index, the eye is in that water. Without one, the engine looks for water that can be seen from the leaf. **[binary]**
3. The water data is a table of 12-byte entries: surface height, lowest height, and a texinfo index that gives the material. Its count and pointer are at `+0x20` and `+0x28` of the world's brush data. **[binary]**
4. The answer has the water's index and leaf, whether the eye is in it, the distance to the nearest water (from a per-leaf table), the surface height and the material. **[binary]**
5. From that one answer the client chooses the views. It reads the material's settings, the cheap-water distance and the `r_WaterDraw*` convars, and then draws the scene from above water (`CAboveWaterView`: reflection, refraction and intersection views) or from under it (`CUnderWaterView`). **[binary]** for the choice and the classes, **[SDK]** for the order.
6. Under water, the material's `$underwateroverlay` becomes the screen overlay, which is the warp. **[binary]** The fog comes from the material's `$fogenable`, `$fogcolor`, `$fogstart` and `$fogend`, through the same table; underwater from its `$bottommaterial`, which has to be a file or, for a material made from Lua, `!` and its name (each copy names itself). **[binary]**
7. The reflection and refraction views are cut by a horizontal plane at the surface height and drawn to `_rt_WaterReflection` and `_rt_WaterRefraction`. `Water` materials such as `dev/dev_water2` sample those two textures. The depth fog seen from above is worked out by the world's own shaders, against that same height. **[SDK]**

`dev/dev_water2` asks for all of it: both textures, fog from 1 to 400 units, and `$bottommaterial` `dev/dev_waterbeneath2` for the surface seen from below. It has no `$underwateroverlay` of its own.

## How a volume is drawn this way

- **The answer.** The vtable entry of `GetVisibleFogVolume` names the volume the eye is in, else the closest one with a level surface, also from below it (the sides reflect then), unless some of the map's own water can be seen from there. Only volumes whose material has the `Water` shader.
- **The table entry.** The map's list of waters and its list of textures are replaced by copies with one entry more. The counts stay: the engine allows an index equal to the count. The address of the world comes from decoding `SetFogVolumeState` (slot 30).
- **The world below the surface.** The engine sorts world surfaces into above and below by the map's water leaves, and a volume has none: the pool's floor would be missing. `DrawWorldLists` (slot 13), `DrawTranslucentSurfaces` (18) and the question whether a leaf has any (33) are asked for both when they are asked for what is below. The views are cut at the surface anyway.
- **Props below the surface.** The client's `CRendering3dView::PruneWorldListInfo` leaves out the leaves on the other side, with everything in them. Its two calls go to a function that keeps them all while a volume is the view's water.
- **The surface.** The addon's mesh, with a copy of the material. It is not drawn in the reflection and refraction views: it would end up in the texture it is made from. From above those have their own render target; from below the refraction view is drawn on the screen and then copied, and is known by asking only for the world above.
- **Crossing the surface.** The client asks `DoesBoxIntersectWaterVolume` (slot 34) whether the view's near plane touches the water, and then draws both sides of it. For a volume the answer comes from its box.
- **On a map with water.** The map's water is drawn with the one reflection, refraction and height of the view: with a volume's, a lake beside it had its reflections in the wrong place. So it always wins, and the closest volume gets a view of its own before the main one (`prepareScene`): the scene once more, one pixel large, with the volume as its water. The two textures the game draws for that are in full size; they are copied, and the volume's surface uses the copies. It looks the same as when the volume is the view's water **[game]**, and costs about 1 ms of processor time, only while the volume is in the view cone (not when it is behind a wall).
- **Order.** The surface of the view's water is drawn before the map's translucent entities, like a map's. Whatever refracts the screen is drawn after them: before, the sides hid everything translucent in the water (glass, sprites, particles). What is translucent in front of a side is refracted a little too. A volume with another, translucent material is drawn late as well if one of those is farther away, or its sides would cover it.
- **Depth and `shaderapidx12`.** That renderer does not draw entities that are behind what wrote depth, also if it is see-through: with the eye close to a side, a prop behind it was gone (seen by its draw calls stopping; the default renderer draws it). So with it (`GetDXLevel` 120, unless `waterleveler_debug_dx12_props` is 0) what is drawn late writes no depth, and the faces of a volume go from its lowest surface up instead. Volumes that reach into each other then cover each other by distance only. The view's surface still writes depth, like a map's: what is under it is drawn in the refraction view.
- **Sides and bottom.** They have copies of the same material without reflection. They, and every face of a volume that is not the view's water, refract the screen (`_rt_PowerOfTwoFB`), at most a tenth of the usual amount: with more, what is far away was scattered beyond recognition. The surfaces of such volumes reflect what the view's surface reflects, as a map's second pool does. What the game refracts for the surface ends at its height: with that, sides seen from below it were one flat color at the top, and changed as the eye passed the surface. Their fog is as much as the surface has over a slanted way down through a volume of that size.
- **The shader's fog.** With `$abovewater 1` the alpha of the refracted texture is how deep the water is, and the shader scales everything by it. Only the view's water with fog has that. With `$abovewater 0` the face is fogged by its distance from the eye, so copies for other uses have their fog out of reach, or the same little of it everywhere.
- **Cubemaps.** A material with `$envmap` and no reflection texture gets the cheap look of far water, which is black on a mesh. Those copies lose `$envmap`.
- **The preview.** A volume of its own list (`AddVolume` with `preview`) that follows the aim point: `water_for` counts it, no other query does, and it is not one of the 256.
- **When there is fog.** From inside, when the player is submerged (`SetMainView` names the view that is not: the game itself goes by the camera). While a view from outside touches the surface, the game draws the world below it once more, without the surface in front: on a map that is all in the water, here it is also the ground beside the volume, so that pass has no fog.
- **Fog ends at the sides.** The game fogs by distance only. So while the player is submerged in a volume, the scene is first drawn without that volume (and so without fog) into a texture, and the sides, seen from inside, refract that texture instead of the screen: they add the fog up to themselves. With the eye within a few units of a side, the near plane is beyond it in a part of the view, where there is no side to draw: the stencil buffer counts the faces along each pixel, and where as many go in as out, the texture goes on the screen as it is. (The material's own fog can start before 0, as that of `gm_construct/water_13` does: then a third of it is there at any distance, in the volume and on its sides.) That is "Enhanced" (`waterleveler_water_fog 2`); "Enabled" (1) leaves it out. It costs one more drawing of the scene, at 1920x1080: 0.49 to 0.64 ms per frame on `gm_flatgrass`, 0.82 to 1.51 ms on `gm_construct` with `shaderapidx12`.
- **Surfaces that are not level.** The surface of a volume is the face that points up the most. If that is not level, the scene is drawn apart for it as for a volume beside the map's water, with a level surface through its middle, and the face gets that reflection. It refracts the screen like the sides, as what the game refracts ends at one height. From inside, such a volume counts as water up to its top. The reflection fits less the more the surface is turned.
- **No fog.** `SetFogVolumeState` with the index -1 turns it off. The surface then has the `$abovewater 0` copies: without the depth it came out as if the water were bottomless.

**[game]** Compared with the lake of `gm_construct`, with the same material: the same from above, from below and while crossing the surface, where both show a strip without fog below the waterline. On `gm_flatgrass`, which has no water: two and eight volumes, a tilted one, previews (box, ring, turned, and from inside), removing a volume while inside it, and a change of map. About 1 ms per frame at 1280x720 on both maps, with and without volumes. It works on the x86-64 branch on Windows, in singleplayer. Not run: Linux. The signature matches there, and slot 34 is the same function on Windows x86-64 and Linux dev, but on Linux x86-64 the vtable entries were not checked; what is not found is reported, and every volume is then drawn like the ones that are not the view's water.

## What was known to be needed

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
- **Horizontal only.** The surface is a height. The sides of a box, a slope and a volume turned with its parent have no native reflection or refraction. Sides have refraction only, a slope borrows a level surface's reflection.
- **Fog is not contained.** Under water, the whole view is fogged by distance, also what is seen through a side in the air; the second drawing above replaces that. From above, fog starts at the height, not at the volume's sides.

| Case | With the native path |
|---|---|
| Box or hull with a flat top, one in view | Reflection, refraction, fog by depth, native warp inside |
| Looking out through a side | Fog up to the side, from a second drawing of the scene |
| Sloped or turned surface | Refraction, the reflection of a level surface, and no fog by depth |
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
| 1. Native view (implemented) | Yes, one flat surface at a time | From inside | 6 vtable entries, 2 redirected calls, 2 lists, client only | The lists are used in more places than were read |
| 2. As 1, with per-pixel fog on top | Yes | Yes | 1, plus a shader that runs on every renderer | Two fogs have to agree |
| 3. Own shaders only (the experiment) | No | Yes | DX12 and shader files | Few players can use it |
| 4. World surfaces at run time | Yes | No | Vertex buffers, sort groups, lightmaps, leaves | Crashes, and breaks with updates |

1 draws the scene up to three times, only while a volume with such a material is the view's water. The game's own water settings (`r_WaterDrawReflection`, `r_WaterDrawRefraction`, `r_cheapwaterend`) keep working and turn it down.

Risks of 1:
- Other users of the table (the fog state of each view, visibility, shadows) must accept an entry that no leaf refers to.
- On a listen server, or with several addons drawing extra views (mirrors, cameras), the question is asked for each view, so the answer must depend only on the eye.

What 2 would add: fog that ends at the sides without the second drawing, and from above too.