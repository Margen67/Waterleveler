// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Volumes as the water of the client's views, so that the game draws its reflections, refraction
//! and fog for them as for a map's water (see docs/RENDERING.md).
//!
//! For each view the client asks `IVRenderView::GetVisibleFogVolume` which water there is, and
//! chooses what to draw from the answer. Here the answer names a volume when one with a flat
//! surface is the closest water. Its index is one past the map's own list of waters, where a copy
//! of that list has an entry for it, with a material that a copy of the map's texture list
//! has for it: the fog is looked up there.
//!
//! There is one water per view, and where the map's own can be seen it is that one. For a volume the
//! scene is then drawn once more before, with the volume as its water (`APART`).
//!
//! The engine draws the world below a water's surface by the map's water leaves, and a volume has
//! none, so for those views the rest of the world is asked for too. They are cut at the
//! surface anyway. That goes through vtable entries of one interface. For the same reason the client
//! would leave out what is in such a part of the map, like props: its calls of the function that does
//! that (`PRUNE_SIG`) go to `prune`.

use crate::*;
use gmod::lua::State;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What `GetVisibleFogVolume` fills in.
#[repr(C)]
pub(crate) struct FogVolume {
    /// The water's place in the map's list, or -1.
    index: i32,
    leaf: i32,
    eye_inside: bool,
    distance: f32,
    height: f32,
    material: usize,
}

/// A water of the map.
#[repr(C)]
#[derive(Clone, Copy)]
struct Water {
    height: f32,
    lowest: f32,
    texture: i16,
    leaf: i16,
}

/// A texture of the map, with its material.
#[repr(C)]
#[derive(Clone, Copy)]
struct Texture {
    axes: [u64; 10],
    material: usize,
}

/// The part of the loaded world that is used here.
#[repr(C)]
struct World {
    unknown0: [u8; 0x20],
    water_count: i32,
    waters: *mut Water,
    unknown1: [u8; 0x78],
    texture_count: i32,
    textures: *mut Texture,
}

const _: () = {
    assert!(std::mem::offset_of!(FogVolume, material) == 0x18);
    assert!(size_of::<Water>() == 12 && size_of::<Texture>() == 0x58);
    assert!(std::mem::offset_of!(World, waters) == 0x28);
    assert!(std::mem::offset_of!(World, texture_count) == 0xa8);
    assert!(std::mem::offset_of!(World, textures) == 0xb0);
};

/// The lists the engine reads instead of the map's, each with one entry more.
struct Lists {
    world: *mut World,
    map_waters: *mut Water,
    map_textures: *mut Texture,
    waters: Vec<Water>,
    textures: Vec<Texture>,
}

/// The volume the last view was given as its water.
#[derive(Clone, Copy)]
struct Shown {
    id: u32,
    inside: bool,
    level: bool,
    fog: bool,
}

struct View {
    interface: *mut c_void,
    /// The vtable, and the address of the engine's pointer to the world.
    vtable: *mut usize,
    world: *const *mut World,
    lists: Option<Lists>,
    shown: Option<Shown>,
    /// The client's calls that go to `prune`, and the code that takes them there.
    prune: Vec<(CodePatch, NearCode)>,
}

// The pointers are to the engine's data; only the main thread uses them.
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Send for View {}

static VIEW: Mutex<Option<View>> = Mutex::new(None);
/// Whether a volume is the water of the view that is being drawn.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Whether only the world above the water is being drawn: from below, that is what shows through
/// the surface.
static ABOVE_ONLY: AtomicBool = AtomicBool::new(false);
/// Whether that view is from outside it.
static OUTSIDE: AtomicBool = AtomicBool::new(false);
/// Whether that volume has no fog in this view.
static CLEAR: AtomicBool = AtomicBool::new(false);
/// Whether the world above the water of a view from outside has been drawn. What is drawn below it
/// after that is not seen through the surface: it is there because the view touches the water.
static CROSSING: AtomicBool = AtomicBool::new(false);
/// Whether volumes have no fog at all.
static NO_FOG: AtomicBool = AtomicBool::new(false);
/// Whether volumes come before the map's own water.
static APART: AtomicBool = AtomicBool::new(false);
/// Where the player's own view is from while the player is not submerged: it has no fog underwater.
static DRY_VIEW: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// `DRAWWORLDLISTS_DRAW_STRICTLYABOVEWATER` and `..._STRICTLYUNDERWATER`.
const ABOVE: u32 = 1;
const UNDER: u32 = 2;
/// `DRAWWORLDLISTS_DRAW_REFLECTION`.
const REFLECTION: u32 = 0x100;

const GET_FOG_VOLUME: usize = 0;
const DRAW_WORLD: usize = 1;
const DRAW_TRANSLUCENT: usize = 2;
const HAS_TRANSLUCENT: usize = 3;
const SET_FOG: usize = 4;
const TOUCHES: usize = 5;
/// The functions of `IVRenderView` that are replaced: slot and replacement.
const HOOKS: [(usize, *const ()); 6] = [
    (10, get_fog_volume as *const ()),
    (13, draw_world as *const ()),
    (18, draw_translucent as *const ()),
    (33, has_translucent as *const ()),
    (30, set_fog as *const ()),
    (34, touches as *const ()),
];
/// The client's `PruneWorldListInfo`.
static PRUNE: AtomicUsize = AtomicUsize::new(0);
static ORIGINALS: [AtomicUsize; HOOKS.len()] = [const { AtomicUsize::new(0) }; HOOKS.len()];

/// The engine's function that hook `i` replaced.
unsafe fn original<F: Copy>(i: usize) -> F {
    unsafe { std::mem::transmute_copy(&ORIGINALS[i].load(Ordering::Relaxed)) }
}

/// From `IVRenderView::SetFogVolumeState`: the address of the engine's pointer to the world.
/// The function reads the list of waters from it, and a function it calls the textures.
pub(crate) unsafe fn world_pointer_of(set_fog: *const u8) -> Option<usize> {
    use iced_x86::{Code, FlowControl, Register};
    /// What a register holds: an address in the module, or what was read from one.
    enum Value {
        Address(usize),
        ReadFrom(usize),
    }
    let target = |code: &[iced_x86::Instruction], kind| {
        code.iter()
            .find(|i| i.flow_control() == kind)
            .map(|i| i.near_branch_target() as *const u8)
    };
    unsafe {
        let body = target(&decode_at(set_fog, 0x10), FlowControl::UnconditionalBranch)?;
        let code = decode_at(body, 0x80);
        let material_of = decode_at(target(&code, FlowControl::Call)?, 0x80);
        let reads = |offset: usize| {
            material_of
                .iter()
                .any(|i| i.memory_displacement64() as usize == offset)
        };
        if ![
            std::mem::offset_of!(World, water_count),
            std::mem::offset_of!(World, textures),
            std::mem::offset_of!(Texture, material),
        ]
        .into_iter()
        .all(reads)
        {
            return None;
        }
        let mut held = HashMap::<Register, Value>::new();
        for i in &code {
            let at = i.memory_displacement64() as usize;
            let value = match i.code() {
                Code::Lea_r64_m if i.is_ip_rel_memory_operand() => Some(Value::Address(at)),
                Code::Mov_r64_rm64 if i.is_ip_rel_memory_operand() => Some(Value::ReadFrom(at)),
                Code::Mov_r64_rm64 if i.memory_index() == Register::None => {
                    match held.get(&i.memory_base()) {
                        Some(Value::Address(base)) => Some(Value::ReadFrom(base + at)),
                        Some(Value::ReadFrom(world))
                            if at == std::mem::offset_of!(World, waters) =>
                        {
                            return Some(*world)
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            let register = i.op0_register().full_register();
            match value {
                Some(value) => drop(held.insert(register, value)),
                None => drop(held.remove(&register)),
            }
        }
        None
    }
}

/// The water of a view.
pub(crate) struct ViewWater<'a> {
    pub(crate) volume: &'a Volume,
    /// The one height the game's water has. A surface that is not level is as high as its middle, or
    /// from inside as the top of the volume: the whole volume is below it.
    pub(crate) height: f32,
    /// The point of the volume closest to the eye.
    point: [f32; 3],
    pub(crate) inside: bool,
    /// Whether the surface is at that height everywhere.
    pub(crate) level: bool,
}

/// The water of a view from `eye`: the volume the eye is in, else the closest one (from above,
/// the closest surface), which has to be level unless `any`. The tool's preview counts.
pub(crate) fn water_for(volumes: &VolumeList, eye: [f32; 3], any: bool) -> Option<ViewWater<'_>> {
    let lists = || [&volumes.list, &volumes.preview].into_iter();
    let height = |v: &Volume| {
        v.hull.as_ref().map_or((v.max[2], true), |hull| {
            let [x, y, z, dist] = hull.surface;
            let middle = [0, 1].map(|i| f32::midpoint(v.min[i], v.max[i]));
            let at = y.mul_add(-middle[1], x.mul_add(-middle[0], dist)) / z;
            (at.clamp(v.min[2], v.max[2]), z > 0.99999)
        })
    };
    // All the pieces of a volume have to be equally high.
    let is_level = |o: &Volume, h: f32| {
        let (at, level) = height(o);
        level && (at - h).abs() < 0.1
    };
    let closest = |v: &Volume, h: f32| {
        [
            eye[0].clamp(v.min[0], v.max[0]),
            eye[1].clamp(v.min[1], v.max[1]),
            eye[2].clamp(v.min[2].min(h), h),
        ]
    };
    if let Some(volume) = lists().flatten().find(|v| v.contains_point(eye)) {
        volume.materials?;
        let pieces = || volumes.with_id(volume.id).chain([volume]);
        let (mut height, _) = height(volume);
        let level = pieces().all(|o| is_level(o, height));
        if !level {
            height = pieces().fold(height, |top, o| top.max(o.max[2]));
        }
        return Some(ViewWater {
            volume,
            height,
            point: closest(volume, height),
            inside: true,
            level,
        });
    }
    let mut best = None;
    let mut least = f32::INFINITY;
    for (i, volume, list) in
        lists().flat_map(|list| list.iter().enumerate().map(move |(i, v)| (i, v, list)))
    {
        if volume.materials.is_none() {
            continue;
        }
        let (height, _) = height(volume);
        let point = closest(volume, height);
        let away = distance(eye, point);
        if away >= least {
            continue;
        }
        // The pieces of a volume are side by side in the list.
        let same = |o: &&Volume| o.id == volume.id;
        let level = list[i..]
            .iter()
            .take_while(same)
            .all(|o| is_level(o, height))
            && list[..i]
                .iter()
                .rev()
                .take_while(same)
                .all(|o| is_level(o, height));
        if level || any {
            least = away;
            best = Some(ViewWater {
                volume,
                height,
                point,
                inside: false,
                level,
            });
        }
    }
    best
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

impl Lists {
    /// Puts copies of the map's lists in the world, with room for the volume.
    unsafe fn install(world: *mut World) -> Option<Self> {
        unsafe {
            let w = &mut *world;
            let water_count = usize::try_from(w.water_count).ok()?;
            let texture_count = i16::try_from(w.texture_count).ok().filter(|n| *n > 0)?;
            if w.textures.is_null() || (water_count > 0 && w.waters.is_null()) {
                return None;
            }
            let mut waters = Vec::with_capacity(water_count + 1);
            if water_count > 0 {
                waters.extend_from_slice(std::slice::from_raw_parts(w.waters, water_count));
            }
            waters.push(Water {
                height: 0.0,
                lowest: 0.0,
                texture: texture_count,
                leaf: 0,
            });
            let map = std::slice::from_raw_parts(w.textures, texture_count as usize);
            let textures = map.iter().chain(map.first()).copied().collect();
            let mut lists = Self {
                world,
                map_waters: w.waters,
                map_textures: w.textures,
                waters,
                textures,
            };
            // The counts stay: the engine allows an index that is equal to the count.
            w.waters = lists.waters.as_mut_ptr();
            w.textures = lists.textures.as_mut_ptr();
            Some(lists)
        }
    }

    /// Gives the map its own lists back. The copies are not freed: the thread that draws may still
    /// be reading the textures.
    unsafe fn remove(self, world: *mut World) {
        unsafe {
            if world == self.world && (*world).textures.cast_const() == self.textures.as_ptr() {
                (*world).waters = self.map_waters;
                (*world).textures = self.map_textures;
            }
        }
        std::mem::forget(self);
    }
}

impl View {
    /// Makes the volume that `found` may be overruled by the answer, if there is one.
    unsafe fn answer(&mut self, eye: [f32; 3], found: &mut FogVolume) -> Option<Shown> {
        unsafe {
            let volumes = VOLUMES.try_lock().ok()?;
            let apart = APART.load(Ordering::Relaxed);
            let ViewWater {
                volume: v,
                height,
                point: closest,
                inside,
                level,
            } = water_for(&volumes, eye, apart)?;
            let away = distance(eye, closest);
            // The map's own water wins where it can be seen: its surface is drawn with what the
            // view has for the one height.
            if !inside && found.index >= 0 && !apart {
                return None;
            }
            let world = self.world.read();
            if world.is_null() {
                return None;
            }
            let current = self.lists.as_ref().is_some_and(|l| {
                l.world == world && (*world).textures.cast_const() == l.textures.as_ptr()
            });
            if !current {
                // Another map: its world has the old lists no more.
                std::mem::forget(self.lists.take());
                self.lists = Lists::install(world);
            }
            let lists = self.lists.as_mut()?;
            let index = lists.waters.len() - 1;
            lists.waters[index].height = height;
            lists.waters[index].lowest = v.min[2];
            let materials = v.materials?;
            let material = materials[usize::from(inside)];
            // The fog is that of this one.
            lists.textures.last_mut()?.material = material;
            let above = [closest[0], closest[1], height + 1.0];
            *found = FogVolume {
                index: index as i32,
                leaf: engine_brushes::leaf_at(if inside { eye } else { above })
                    .or_else(|| engine_brushes::leaf_at(eye))?,
                eye_inside: inside,
                distance: if inside { 0.0 } else { away },
                height,
                material,
            };
            let dry = inside
                && DRY_VIEW
                    .lock_unpoisoned()
                    .is_some_and(|dry| distance(dry, eye) < 0.1);
            Some(Shown {
                id: v.id,
                inside,
                level,
                fog: !(dry || NO_FOG.load(Ordering::Relaxed)),
            })
        }
    }
}

// The lock is held until the answer is complete.
#[allow(clippy::significant_drop_tightening)]
unsafe extern "C" fn get_fog_volume(this: *mut c_void, eye: *const f32, found: *mut FogVolume) {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void, *const f32, *mut FogVolume) =
            original(GET_FOG_VOLUME);
        original(this, eye, found);
        let mut view = VIEW.lock_unpoisoned();
        let Some(view) = view.as_mut() else { return };
        view.shown = view.answer(eye.cast::<[f32; 3]>().read_unaligned(), &mut *found);
        SHOWN.store(view.shown.is_some(), Ordering::Relaxed);
        OUTSIDE.store(view.shown.is_some_and(|s| !s.inside), Ordering::Relaxed);
        CLEAR.store(view.shown.is_some_and(|s| !s.fog), Ordering::Relaxed);
        CROSSING.store(false, Ordering::Relaxed);
    }
}

/// The world below the water with that above it, for a volume's view.
fn with_all_of_the_world(flags: u32) -> u32 {
    if flags & UNDER != 0 && SHOWN.load(Ordering::Relaxed) {
        flags | ABOVE
    } else {
        flags
    }
}

unsafe extern "C" fn draw_world(
    this: *mut c_void,
    list: *mut c_void,
    flags: u32,
    water_adjust: f32,
    context: *mut c_void,
) {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, f32, *mut c_void) =
            original(DRAW_WORLD);
        ABOVE_ONLY.store(flags & (ABOVE | UNDER) == ABOVE, Ordering::Relaxed);
        if flags & (ABOVE | REFLECTION) == ABOVE {
            CROSSING.store(OUTSIDE.load(Ordering::Relaxed), Ordering::Relaxed);
        }
        original(
            this,
            list,
            with_all_of_the_world(flags),
            water_adjust,
            context,
        );
    }
}

unsafe extern "C" fn draw_translucent(
    this: *mut c_void,
    list: *mut c_void,
    leaf: i32,
    flags: u32,
    shadow: bool,
    context: *mut c_void,
) {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, u32, bool, *mut c_void) =
            original(DRAW_TRANSLUCENT);
        original(
            this,
            list,
            leaf,
            with_all_of_the_world(flags),
            shadow,
            context,
        );
    }
}

unsafe extern "C" fn has_translucent(
    this: *mut c_void,
    list: *mut c_void,
    leaf: i32,
    flags: u32,
) -> bool {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, u32) -> bool =
            original(HAS_TRANSLUCENT);
        original(this, list, leaf, with_all_of_the_world(flags))
    }
}

unsafe extern "C" fn set_fog(this: *mut c_void, index: i32, by_height: bool) {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void, i32, bool) = original(SET_FOG);
        let none = CLEAR.load(Ordering::Relaxed) || CROSSING.load(Ordering::Relaxed);
        // There is no water -1: the engine turns the fog off.
        original(this, if none { -1 } else { index }, by_height);
    }
}

/// Whether a box touches the water `index`. The client asks it of the view's near plane: across the
/// surface both the world above and the world below are drawn.
unsafe extern "C" fn touches(
    this: *mut c_void,
    min: *const f32,
    max: *const f32,
    index: i32,
) -> bool {
    unsafe {
        // No lock for the map's own water.
        let shown = if SHOWN.load(Ordering::Relaxed) {
            VIEW.lock_unpoisoned().as_ref().and_then(|view| {
                let ours = view.lists.as_ref()?.waters.len() - 1;
                view.shown.filter(|_| index as usize == ours)
            })
        } else {
            None
        };
        let Some(shown) = shown else {
            let original: unsafe extern "C" fn(*mut c_void, *const f32, *const f32, i32) -> bool =
                original(TOUCHES);
            return original(this, min, max, index);
        };
        let [min, max] = [min, max].map(|p| p.cast::<[f32; 3]>().read_unaligned());
        let found = VOLUMES
            .lock_unpoisoned()
            .with_id(shown.id)
            .any(|v| (0..3).all(|i| min[i] <= v.max[i] && max[i] >= v.min[i]));
        found
    }
}

/// Called instead of `CRendering3dView::PruneWorldListInfo`, which leaves out the parts of the map
/// that are not on the side of the water that a pass draws, going by the map's water.
unsafe extern "C" fn prune(view: *mut c_void) {
    /// The view's flags, where `PRUNE_SIG` reads them, and the two sides.
    const FLAGS: usize = 0xe8;
    const SIDES: u32 = 0x30;
    unsafe {
        let sides = view.byte_add(FLAGS).cast::<u32>().read() & SIDES;
        // Nothing of the world is drawn for neither side.
        if sides != 0 && SHOWN.load(Ordering::Relaxed) {
            return;
        }
        let original: unsafe extern "C" fn(*mut c_void) =
            std::mem::transmute(PRUNE.load(Ordering::Relaxed));
        original(view);
    }
}

/// The client's calls of the function that `sig` (`PRUNE_SIG`) finds, and the function.
pub(crate) unsafe fn prune_calls(
    client: *const u8,
    sig: &str,
) -> Result<(Vec<*const u8>, usize), &'static str> {
    unsafe {
        let function = scan_sig(client, sig)? as usize;
        let mut calls = Vec::new();
        for (va, size) in executable_regions(client)? {
            let code = std::slice::from_raw_parts(client.add(va), size);
            calls.extend(code.windows(5).filter_map(|w| {
                let offset = i32::from_le_bytes([w[1], w[2], w[3], w[4]]) as isize;
                let to = w.as_ptr().wrapping_add(5).wrapping_offset(offset);
                (w[0] == 0xE8 && to as usize == function).then_some(w.as_ptr())
            }));
        }
        if calls.is_empty() {
            return Err("the calls that choose the visible parts of the map were not found");
        }
        Ok((calls, function))
    }
}

/// Replaces the functions of the engine's `view` (`VEngineRenderView014`), and the calls in `client`.
pub(crate) unsafe fn install_view(
    client: *const u8,
    view: *mut c_void,
) -> Result<(), &'static str> {
    unsafe {
        let mut installed = VIEW.lock_unpoisoned();
        if installed.is_some() {
            return Ok(());
        }
        let vtable = view.cast::<*mut usize>().read();
        let set_fog = vtable.add(HOOKS[SET_FOG].0).read() as *const u8;
        let world = world_pointer_of(set_fog).ok_or("the engine's water list was not found")?;
        let (calls, function) = prune_calls(client, PRUNE_SIG)?;
        PRUNE.store(function, Ordering::Relaxed);
        let prune = calls
            .into_iter()
            .map(|call| {
                let jump = near_jump(call, prune as *const ())?;
                Ok((jump.redirect(call)?, jump))
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        for (patch, _) in &prune {
            patch.write(true)?;
        }
        *installed = Some(View {
            interface: view,
            vtable,
            world: world as *const *mut World,
            lists: None,
            shown: None,
            prune,
        });
        for ((slot, hook), original) in HOOKS.iter().zip(&ORIGINALS) {
            let at = vtable.add(*slot);
            original.store(at.read(), Ordering::Relaxed);
            write_entry(at, *hook as usize)?;
        }
        drop(installed);
        Ok(())
    }
}

/// Gives the engine its functions and lists back.
pub(crate) unsafe fn remove_view() {
    unsafe {
        let Some(view) = VIEW.lock_unpoisoned().take() else {
            return;
        };
        SHOWN.store(false, Ordering::Relaxed);
        CLEAR.store(false, Ordering::Relaxed);
        OUTSIDE.store(false, Ordering::Relaxed);
        for (patch, _) in &view.prune {
            let _ = patch.write(false);
        }
        for ((slot, hook), original) in HOOKS.iter().zip(&ORIGINALS) {
            let at = view.vtable.add(*slot);
            let original = original.load(Ordering::Relaxed);
            if original != 0 && at.read() == *hook as usize {
                let _ = write_entry(at, original);
            }
        }
        if let Some(lists) = view.lists {
            let world = view.world.read();
            lists.remove(world);
        }
    }
}

/// The `IMaterial` at stack index `idx`.
unsafe fn material_at(l: State, idx: i32) -> Option<usize> {
    unsafe {
        // GMod userdata block: { void *data; u8 type }, IMaterial is type 21.
        let ud = l.to_userdata(idx) as *const *mut c_void;
        (!ud.is_null() && ud.add(1).cast::<u8>().read() == 21)
            .then(|| ud.read() as usize)
            .filter(|m| *m != 0)
    }
}

/// `waterlevelercore.SetVolumeWater(id [, above, below])` -> bool: draws the volume as the
/// game's own water, with these materials (Lua has to keep them). Without them it is not.
/// False if there is no such volume or this is not possible here.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_volume_water(l: State) -> i32 {
    unsafe {
        let materials = material_at(l, 2).zip(material_at(l, 3));
        let known = VIEW.lock_unpoisoned().is_some()
            && volumes().set_materials(l.to_number(1) as u32, materials.map(Into::into));
        l.push_boolean(known);
        1
    }
}

/// `waterlevelercore.SetWaterFog(on)`: whether volumes drawn as the game's own water have fog.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_water_fog(l: State) -> i32 {
    unsafe {
        NO_FOG.store(!l.get_boolean(1), Ordering::Relaxed);
        0
    }
}

/// `waterlevelercore.SetMainView(x, y, z, dry)` -> id, level: where the player's own view is from, and
/// whether the player is not submerged: then it has no fog from inside a volume. Gives the closest volume
/// if it will not be the view's water: where that will be the map's own, or if its surface is not level.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_main_view(l: State) -> i32 {
    unsafe {
        let eye = [1, 2, 3].map(|i| l.to_number(i) as f32);
        *DRY_VIEW.lock_unpoisoned() = l.get_boolean(4).then_some(eye);
        let Some(view) = VIEW.lock_unpoisoned().as_ref().map(|v| v.interface) else {
            return 0;
        };
        let Some((id, level)) = water_for(&VOLUMES.lock_unpoisoned(), eye, true)
            .and_then(|w| (!w.inside).then_some((w.volume.id, w.level)))
        else {
            return 0;
        };
        let original: unsafe extern "C" fn(*mut c_void, *const f32, *mut FogVolume) =
            original(GET_FOG_VOLUME);
        let mut found = std::mem::zeroed::<FogVolume>();
        original(view, eye.as_ptr(), &raw mut found);
        if level && found.index < 0 {
            return 0;
        }
        l.push_number(f64::from(id));
        l.push_boolean(level);
        2
    }
}

/// `waterlevelercore.SetApart(on)`: whether volumes come before the map's own water in the views that
/// follow.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_apart(l: State) -> i32 {
    unsafe {
        APART.store(l.get_boolean(1), Ordering::Relaxed);
        0
    }
}

/// `waterlevelercore.ViewWater()` -> id, inside, through, fog, level: the volume that is the water of the
/// view that is being drawn, whether the view is from inside, whether it is what shows through the
/// surface from there, whether it has fog, and whether its surface is level. Nothing if there is none.
#[gmod::lua_function]
pub(crate) unsafe fn l_view_water(l: State) -> i32 {
    unsafe {
        let shown = VIEW.lock_unpoisoned().as_ref().and_then(|v| v.shown);
        shown.map_or(0, |shown| {
            l.push_number(f64::from(shown.id));
            l.push_boolean(shown.inside);
            l.push_boolean(shown.inside && ABOVE_ONLY.load(Ordering::Relaxed));
            l.push_boolean(shown.fog);
            l.push_boolean(shown.level);
            5
        })
    }
}
