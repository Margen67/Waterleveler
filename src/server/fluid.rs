// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    OnceLock,
};

/// `IPhysics::GetActiveEnvironmentByIndex`, and the `IPhysics` to call it on.
type GetEnvironment = (usize, engine_fn!((*mut c_void, c_int) -> *mut c_void));

/// vphysics stays loaded and has one `IPhysics`, so this is found once. The environments come and
/// go with the map, so they are always asked for.
static GET_ENVIRONMENT: OnceLock<GetEnvironment> = OnceLock::new();

unsafe fn find_get_environment() -> Result<GetEnvironment, &'static str> {
    unsafe {
        let physics = interface!(VPHYSICS, c"VPhysics031")?;
        // Slot 7, or 11 on the x86-64 branch, whose interfaces begin with four more functions.
        let get = only(
            [7, 11]
                .map(|slot| vfn::<_, *const u8>(physics, slot))
                .into_iter()
                .filter(|&f| indexes_a_list(&decode_at(f, 40))),
        )
        .map_err(|_| "the physics engine is not the expected one (different game build?)")?;
        let get: engine_fn!((*mut c_void, c_int) -> *mut c_void) = std::mem::transmute(get);
        Ok((physics as usize, get))
    }
}

/// The physics environments that exist now: the server's, and in a game that also runs a client
/// the one it predicts with.
unsafe fn environments() -> Result<impl Iterator<Item = *mut c_void>, &'static str> {
    let &(physics, get) = if let Some(known) = GET_ENVIRONMENT.get() {
        known
    } else {
        let found = unsafe { find_get_environment() }?;
        GET_ENVIRONMENT.get_or_init(|| found)
    };
    Ok((0..).map_while(move |i| {
        let env = unsafe { get(physics as *mut c_void, i) };
        (!env.is_null()).then_some(env)
    }))
}

/// The physics environment that `object` is in.
pub(crate) unsafe fn environment_of(object: *mut c_void) -> Result<*mut c_void, &'static str> {
    unsafe {
        environments()?
            .find(|&env| objects_in(env).contains(&object))
            .ok_or("the object is in no physics environment")
    }
}

/// The objects of a physics environment. It changes the list whenever it adds or removes one.
pub(crate) unsafe fn objects_in<'a>(env: *mut c_void) -> &'a [*mut c_void] {
    unsafe {
        let get: engine_fn!((*mut c_void, *mut c_int) -> *const *mut c_void) =
            vfn(env, GET_OBJECT_LIST_SLOT);
        let mut count = 0;
        let list = get(env, &raw mut count);
        if list.is_null() || count <= 0 {
            return &[];
        }
        std::slice::from_raw_parts(list, count as usize)
    }
}

/// Whether the environment still exists.
pub(crate) unsafe fn environment_exists(env: *mut c_void) -> bool {
    unsafe { environments().is_ok_and(|mut all| all.any(|e| e == env)) }
}

/// `fluidparams_t` (x64 layout).
#[repr(C)]
pub(crate) struct FluidParams {
    pub surface_plane: [f32; 4],
    pub current_velocity: [f32; 3],
    pub damping: f32,
    pub torque_factor: f32,
    pub viscosity_factor: f32,
    pub game_data: *mut c_void,
    pub use_aerodynamics: u8,
    pub contents: i32,
}

pub(crate) type CreateFluidFn =
    engine_fn!((*mut c_void, *mut c_void, *const FluidParams) -> *mut c_void);

pub(crate) type DestroyFluidFn = engine_fn!((*mut c_void, *mut c_void));

pub(crate) unsafe fn create_fluid(
    env: *mut c_void,
    object: *mut c_void,
    params: &FluidParams,
) -> *mut c_void {
    unsafe {
        let f: CreateFluidFn = vfn(env, CREATE_FLUID_SLOT);
        f(env, object, params)
    }
}

/// The engine ORs this into the world water object before creating its
/// fluid controller (`CALLBACK_GLOBAL_TOUCH_STATIC`, unconfirmed name).
pub(crate) const FLUID_OBJECT_CALLBACK_FLAG: u16 = 0x200;

pub(crate) type GetFlagsFn = engine_fn!((*mut c_void) -> u16);

pub(crate) type SetFlagsFn = engine_fn!((*mut c_void, u16));

/// Mirrors the engine's setup of a water object. Returns the old flags.
pub(crate) unsafe fn add_fluid_callback_flag(object: *mut c_void) -> u16 {
    unsafe {
        let get: GetFlagsFn = vfn(object, OBJ_GET_CALLBACK_FLAGS_SLOT);
        let set: SetFlagsFn = vfn(object, OBJ_SET_CALLBACK_FLAGS_SLOT);
        let old = get(object);
        set(object, old | FLUID_OBJECT_CALLBACK_FLAG);
        old
    }
}

/// The entity an `IPhysicsObject` belongs to.
pub(crate) unsafe fn game_data(object: *mut c_void) -> *mut u8 {
    unsafe {
        let get: engine_fn!((*mut c_void) -> *mut u8) = vfn(object, OBJ_GET_GAME_DATA_SLOT);
        get(object)
    }
}

/// What vphysics really works with: `IVP_Template_Buoyancy`, but for its last 40 bytes, the
/// settings of an interpolation that no code uses (docs/NOTES.md has all of it).
/// `CreateFluidController` ignores `fluidparams_t`'s torque, viscosity and aerodynamics and fills
/// this in with constants, and takes the density from the object's surface material. The solver
/// reads all of it again for each object in each step, and every controller has its own.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FluidTemplate {
    /// Nonzero: drag is a pressure along each face's normal, not a force against the motion.
    pub aerodynamics: u32,
    /// Written afresh for each object: the fluid's density times the object's buoyancy ratio.
    pub density: f32,
    /// Drag on the faces that meet the flow, with the density and the square of the speed.
    pub damping: f32,
    /// The same on every wet face, by its whole area.
    pub friction: f32,
    /// The part of the drag's turning force that is applied.
    pub torque: f32,
    /// Areas, volumes and squared speeds up to this count as none.
    pub epsilon: f32,
    /// Slows the spin of objects that are true spheres; nothing else.
    pub ball_damping: f32,
    /// How fast the fluid that an object drags along comes to rest again, per second.
    pub viscosity: f32,
    /// How fast that fluid takes on the object's motion, per second.
    pub viscosity_input: f32,
}

impl FluidTemplate {
    /// As `CreateFluidController` leaves it.
    pub(crate) const fn fresh(density: f32, damping: f32) -> Self {
        Self {
            aerodynamics: 0,
            density,
            damping,
            friction: 0.05,
            torque: 0.01,
            epsilon: 1e-10,
            ball_damping: 0.01,
            viscosity: 0.0,
            viscosity_input: 0.1,
        }
    }
}

/// `IPhysicsFluidController::GetDensity`'s code is this long at most.
const GET_DENSITY_LEN: usize = 32;

/// Gives a new controller the settings vphysics does not take from us. Its fields are found
/// by what they hold (`FluidTemplate::fresh`), so another vphysics fails here instead of
/// having something else overwritten.
pub(crate) unsafe fn tune_fluid(
    controller: *mut c_void,
    fluid: &FluidSettings,
) -> Result<(), &'static str> {
    unsafe {
        let get_density: usize = vfn(controller, GET_DENSITY_SLOT);
        let code = decode_at(get_density as *const u8, GET_DENSITY_LEN);
        let (attacher, density) = density_fields(&code)?;
        let attacher = controller.byte_add(attacher).cast::<*mut u8>().read();
        let density = attacher.add(density).cast::<f32>();
        let fresh = FluidTemplate::fresh(density.read(), fluid.damping);
        // The template is before the density, in the same object.
        let last = (density as usize - attacher as usize)
            .checked_sub(size_of::<FluidTemplate>())
            .ok_or("the fluid's settings were not found")?;
        let mut places = (0..=last)
            .step_by(align_of::<FluidTemplate>())
            .map(|at| attacher.add(at).cast::<FluidTemplate>())
            .filter(|place| place.read() == fresh);
        let (Some(template), None) = (places.next(), places.next()) else {
            return Err("the fluid's settings were not found (different game build?)");
        };
        density.write(fluid.density);
        // The solver multiplies these by the density: with a negative one they would push along.
        let sign = fluid.density.signum();
        template.write(FluidTemplate {
            aerodynamics: u32::from(fluid.aerodynamics),
            density: fluid.density,
            damping: fluid.damping * sign,
            friction: fluid.friction * sign,
            torque: fluid.torque,
            ball_damping: fluid.ball_damping,
            viscosity: fluid.viscosity,
            viscosity_input: fluid.viscosity_input,
            ..fresh
        });
        Ok(())
    }
}

pub(crate) unsafe fn destroy_fluid(env: *mut c_void, fluid: *mut c_void) {
    unsafe {
        let f: DestroyFluidFn = vfn(env, DESTROY_FLUID_SLOT);
        f(env, fluid);
    }
}

// The entity layout differs between game builds: `find_fluid_end_touch` reads it.
/// `CBaseEntity::m_iEFlags`.
pub(crate) static EFLAGS_OFFSET: AtomicUsize = AtomicUsize::new(0);

/// `CBaseEntity::OnEntityEvent(event, data)`.
pub(crate) static EVENT_SLOT: AtomicUsize = AtomicUsize::new(0);

pub(crate) static FLUID_END_TOUCH_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static FLUID_START_TOUCH_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static SHOULD_COLLIDE_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

/// The entity of the world, known once there is a fluid.
pub(crate) static WORLD: AtomicUsize = AtomicUsize::new(0);

bitflags::bitflags! {
    /// `CBaseEntity::m_iEFlags` bits this module touches; the rest are kept as they are.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct EFlags: u32 {
        const TOUCHING_FLUID = 0x80000;
    }
}

pub(crate) const ENTITY_EVENT_WATER_UNTOUCH: c_int = 1;

/// Controllers destroyed by this module (address to contents) that vphysics objects may still
/// point at. All of them: one tick can destroy any number before the first callback comes. The
/// heap uses the addresses again, so this stays about as long as the most fluids there were.
pub(crate) static DEAD_FLUIDS: Mutex<BTreeMap<usize, c_int>> = Mutex::new(BTreeMap::new());

pub(crate) fn fluid_died(controller: usize, contents: c_int) {
    DEAD_FLUIDS.lock_unpoisoned().insert(controller, contents);
}

/// A new controller may reuse a dead one's address.
pub(crate) fn fluid_born(controller: usize) {
    DEAD_FLUIDS.lock_unpoisoned().remove(&controller);
}

/// The contents of a fluid this module destroyed, if `fluid` is one.
fn dead_fluid(fluid: *mut c_void) -> Option<c_int> {
    // Never block inside an engine callback. Nothing holds the lock across an engine call, and the
    // callbacks come on the same thread, so this does not fail.
    let dead = DEAD_FLUIDS.try_lock().ok()?;
    dead.get(&(fluid as usize)).copied()
}

pub(crate) fn forget_dead_fluids() {
    DEAD_FLUIDS.lock_unpoisoned().clear();
}

/// The entities that carry a fluid, by the address of its object. One of a fluid that is gone does no harm: what is
/// no fluid is not looked for, and a new fluid at the address sets its own.
pub(crate) static CARRIERS: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());

/// Has the fluid of `object` not touch `entity`, if there is one.
pub(crate) fn set_carrier(object: usize, entity: *mut u8) {
    let mut carriers = CARRIERS.lock_unpoisoned();
    if entity.is_null() {
        carriers.remove(&object);
    } else {
        carriers.insert(object, entity as usize);
    }
}

fn is_carried_by(object: *mut c_void, entity: *mut c_void) -> bool {
    // Never block inside an engine callback (see `dead_fluid`).
    CARRIERS
        .try_lock()
        .is_ok_and(|all| all.get(&(object as usize)) == Some(&(entity as usize)))
}

/// Whether `object` is the ground or another thing that never moves. The engine's own fluids stand
/// still and never touch those, but a parented volume's moves into them. The splash the engine
/// makes then asks for the object's surface, which displacement ground does not have: it crashes.
unsafe fn is_static(object: *mut c_void) -> bool {
    unsafe {
        !object.is_null() && {
            let get: engine_fn!((*mut c_void) -> bool) = vfn(object, OBJ_IS_STATIC_SLOT);
            get(object)
        }
    }
}

/// Whether `object` is a fluid, this module's or the map's (or the ground, which has the flag too).
unsafe fn is_fluid(object: *mut c_void) -> bool {
    unsafe {
        !object.is_null() && {
            let get: GetFlagsFn = vfn(object, OBJ_GET_CALLBACK_FLAGS_SLOT);
            get(object) & FLUID_OBJECT_CALLBACK_FLAG != 0
        }
    }
}

engine_abi_item! {
/// What carries a volume does not touch its fluid: it would splash in it all the time, and be lifted by it forever.
///
/// What goes through other entities but not through the world has to float all the same, as in the
/// map's water, which is the world's: `COLLISION_GROUP_WORLD`, what the No Collide tool gives. So
/// the game is asked about the world instead of the fluid's entity.
pub(crate) unsafe fn hook_should_collide(
    this: *mut c_void,
    object0: *mut c_void,
    object1: *mut c_void,
    entity0: *mut c_void,
    entity1: *mut c_void,
) -> c_int {
    unsafe {
        let world = WORLD.load(Ordering::Relaxed) as *mut c_void;
        let fluids = (is_fluid(object0), is_fluid(object1));
        if match fluids {
            (true, false) => is_carried_by(object0, entity1),
            (false, true) => is_carried_by(object1, entity0),
            _ => false,
        } {
            return 0;
        }
        let (entity0, entity1) = match fluids {
            _ if world.is_null() => (entity0, entity1),
            (true, false) => (world, entity1),
            (false, true) => (entity0, world),
            _ => (entity0, entity1),
        };
        let original: engine_fn!(
            (*mut c_void, *mut c_void, *mut c_void, *mut c_void, *mut c_void) -> c_int
        ) = std::mem::transmute(SHOULD_COLLIDE_TRAMPOLINE.load(Ordering::Relaxed));
        original(this, object0, object1, entity0, entity1)
    }
}
}

engine_abi_item! {
pub(crate) unsafe fn hook_fluid_start_touch(
    this: *mut c_void,
    object: *mut c_void,
    fluid: *mut c_void,
) {
    unsafe {
        // The object of a destroyed fluid can last another step, and things still enter it then.
        if !is_static(object) && dead_fluid(fluid).is_none() {
            let original: engine_fn!((*mut c_void, *mut c_void, *mut c_void)) =
                std::mem::transmute(FLUID_START_TOUCH_TRAMPOLINE.load(Ordering::Relaxed));
            original(this, object, fluid);
        }
    }
}
}

engine_abi_item! {
pub(crate) unsafe fn hook_fluid_end_touch(
    this: *mut c_void,
    object: *mut c_void,
    fluid: *mut c_void,
) {
    unsafe {
        if is_static(object) {
            return;
        }
        let Some(contents) = dead_fluid(fluid) else {
            let original: engine_fn!((*mut c_void, *mut c_void, *mut c_void)) =
                std::mem::transmute(FLUID_END_TOUCH_TRAMPOLINE.load(Ordering::Relaxed));
            original(this, object, fluid);
            return;
        };
        if object.is_null() {
            return;
        }
        let entity = game_data(object);
        if entity.is_null() {
            return;
        }
        let flags = entity.add(EFLAGS_OFFSET.load(Ordering::Relaxed)).cast::<u32>();
        flags.write_unaligned(
            EFlags::from_bits_retain(flags.read_unaligned())
                .difference(EFlags::TOUCHING_FLUID)
                .bits(),
        );
        let on_event: engine_fn!((*mut u8, c_int, *mut c_void)) =
            vfn(entity, EVENT_SLOT.load(Ordering::Relaxed));
        on_event(
            entity,
            ENTITY_EVENT_WATER_UNTOUCH,
            contents as isize as *mut c_void,
        );
    }
}
}
