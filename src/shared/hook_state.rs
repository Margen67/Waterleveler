// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// The server's hooks and the buoyancy fluids.
use crate::*;

pub(crate) static WATER_LEVEL_DETOUR: Mutex<Option<detour::RawDetour>> = Mutex::new(None);

/// Where the server module is.
pub(crate) unsafe fn server_base() -> Result<*const u8, &'static str> {
    let base = unsafe { os::module_base(os::SERVER) };
    (!base.is_null())
        .then_some(base)
        .ok_or("the server module is not loaded")
}

/// Detours `CBaseEntity::SetWaterLevel`, the first time an override needs it: until then the
/// function is left alone. Lua only runs outside it (it calls nothing but the entity's
/// `NetworkStateChanged`), and on the thread that calls it, so its code is not in use.
pub(crate) unsafe fn install() -> Result<(), &'static str> {
    unsafe {
        let mut slot = WATER_LEVEL_DETOUR.lock_unpoisoned();
        if slot.is_some() {
            return Ok(());
        }
        let base = server_base()?;
        EDICT.store(find_edict()?, Ordering::Relaxed);
        *slot = Some(install_detour(
            find_set_water_level(base)?,
            hook_set_water_level as *const (),
            &TRAMPOLINE,
        )?);
        drop(slot);
        Ok(())
    }
}

pub(crate) fn uninstall() {
    let taken = WATER_LEVEL_DETOUR.lock_unpoisoned().take();
    // Dropping the detour restores the function's original bytes.
    drop(taken);
}

pub(crate) fn active() -> bool {
    WATER_LEVEL_DETOUR.lock_unpoisoned().is_some()
}

/// The other server hooks: bubble trails, fluids destroyed while props are in them, and fluids that
/// move into the ground.
pub(crate) unsafe fn install_extras() -> Result<Report, &'static str> {
    unsafe {
        let base = server_base()?;
        let keep = |slot: &Mutex<_>, hook: Result<_, &str>, name: &str, lost: &str| match hook {
            Ok(detour) => {
                *slot.lock_unpoisoned() = Some(detour);
                Report::success(format!(", {name}"))
            }
            Err(why) => Report::warning(format!(" ({lost}: {why})")),
        };
        // Bubble trails are clipped to the water they go through.
        let bubble = water_test()
            .ok_or("the engine's traces were not found")
            .and_then(|_| scan_sig(base, BUBBLE_TRAIL_SIG))
            .and_then(|t| install_detour(t, hook_bubble_trail as *const (), &BUBBLE_TRAMPOLINE));
        let bubble = keep(
            &BUBBLE,
            bubble,
            "UTIL_BubbleTrail",
            "bubble-trail clipping inactive",
        );
        // Fluids destroyed while props are in them must not crash FluidEndTouch.
        let end_touch = find_fluid_end_touch(base).and_then(|(t, flags, event)| {
            EFLAGS_OFFSET.store(flags, Ordering::SeqCst);
            EVENT_SLOT.store(event, Ordering::SeqCst);
            install_detour(
                t,
                hook_fluid_end_touch as *const (),
                &FLUID_END_TOUCH_TRAMPOLINE,
            )
        });
        let end_touch = keep(
            &FLUID_END_TOUCH,
            end_touch,
            "FluidEndTouch",
            "removing a volume with props in it may crash",
        );
        // Fluids that move into displacement ground must not crash FluidStartTouch.
        let start_touch = find_fluid_start_touch(base, EFLAGS_OFFSET.load(Ordering::SeqCst))
            .and_then(|t| {
                install_detour(
                    t,
                    hook_fluid_start_touch as *const (),
                    &FLUID_START_TOUCH_TRAMPOLINE,
                )
            });
        let start_touch = keep(
            &FLUID_START_TOUCH,
            start_touch,
            "FluidStartTouch",
            "moving a parented volume into the ground may crash",
        );
        // Props that collide with nothing but the world must float.
        let collide = find_should_collide(base).and_then(|t| {
            install_detour(
                t,
                hook_should_collide as *const (),
                &SHOULD_COLLIDE_TRAMPOLINE,
            )
        });
        let collide = keep(
            &SHOULD_COLLIDE,
            collide,
            "ShouldCollide",
            "props with no collisions sink",
        );
        Ok(bubble.join(&end_touch).join(&start_touch).join(&collide))
    }
}

pub(crate) static BUBBLE: Mutex<Option<detour::RawDetour>> = Mutex::new(None);
pub(crate) static FLUID_START_TOUCH: Mutex<Option<detour::RawDetour>> = Mutex::new(None);
pub(crate) static FLUID_END_TOUCH: Mutex<Option<detour::RawDetour>> = Mutex::new(None);
pub(crate) static SHOULD_COLLIDE: Mutex<Option<detour::RawDetour>> = Mutex::new(None);

static NEGATIVE_DENSITY: Mutex<Option<CodePatch>> = Mutex::new(None);

/// Patches vphysics the first time a fluid needs it, until the module is unloaded. A game without
/// negative densities keeps the code it had.
unsafe fn allow_negative_density() -> Result<(), &'static str> {
    let mut slot = NEGATIVE_DENSITY.lock_unpoisoned();
    if slot.is_none() {
        let base = unsafe { os::module_base(os::VPHYSICS) };
        if base.is_null() {
            return Err("the physics engine is not loaded");
        }
        let patch = unsafe { find_density_patch(base) }
            .map_err(|_| "a negative density does not work with this version of the game")?;
        unsafe { patch.write(true) }?;
        *slot = Some(patch);
    }
    drop(slot);
    Ok(())
}

/// A fluid this module created.
pub(crate) struct Fluid {
    id: u32,
    controller: usize,
    /// The physics environment it is in.
    env: usize,
    contents: c_int,
}

pub(crate) static FLUIDS: Mutex<Vec<Fluid>> = Mutex::new(Vec::new());
static NEXT_FLUID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) unsafe fn fluid_attach(
    object: usize,
    plane: [f32; 4],
    fluid: &FluidSettings,
    carrier: *mut u8,
) -> Result<u32, &'static str> {
    unsafe {
        if object == 0 {
            return Err("null physics object");
        }
        let env = environment_of(object as *mut _)?;
        if fluid.density < 0.0 {
            allow_negative_density()?;
        }
        let params = FluidParams {
            surface_plane: plane,
            current_velocity: fluid.current,
            damping: fluid.damping,
            torque_factor: fluid.torque,
            viscosity_factor: fluid.viscosity,
            game_data: std::ptr::null_mut(),
            use_aerodynamics: u8::from(fluid.aerodynamics),
            contents: fluid.contents.bits(),
        };
        // First: vphysics looks at once what is in the fluid.
        set_carrier(object, carrier);
        add_fluid_callback_flag(object as *mut _);
        let controller = create_fluid(env, object as *mut _, &params);
        if controller.is_null() {
            return Err("the engine refused to create a fluid controller (object has no physics?)");
        }
        if let Err(why) = tune_fluid(controller, fluid) {
            destroy_fluid(env, controller);
            return Err(why);
        }
        let id = NEXT_FLUID.fetch_add(1, Ordering::Relaxed) + 1;
        FLUIDS.lock_unpoisoned().push(Fluid {
            id,
            controller: controller as usize,
            env: env as usize,
            contents: fluid.contents.bits(),
        });
        fluid_born(controller as usize);
        Ok(id)
    }
}

/// Takes a fluid out of the list with `take`, then destroys it: the engine may call back into
/// this module meanwhile, so the list is not locked by then.
unsafe fn detach(take: impl FnOnce(&mut Vec<Fluid>) -> Option<Fluid>) -> bool {
    unsafe {
        let taken = take(&mut FLUIDS.lock_unpoisoned());
        // An environment takes its fluids with it: after a map change there is nothing left.
        let Some(fluid) = taken.filter(|f| environment_exists(f.env as *mut _)) else {
            return false;
        };
        destroy_fluid(fluid.env as *mut _, fluid.controller as *mut _);
        fluid_died(fluid.controller, fluid.contents);
        true
    }
}

pub(crate) unsafe fn fluid_detach(id: u32) -> bool {
    unsafe {
        detach(|list| {
            let at = list.iter().position(|f| f.id == id)?;
            Some(list.swap_remove(at))
        })
    }
}

pub(crate) unsafe fn fluid_detach_all() {
    for _ in 0..fluid_count() {
        unsafe { detach(Vec::pop) };
    }
}

pub(crate) fn fluid_count() -> usize {
    FLUIDS.lock_unpoisoned().len()
}

pub(crate) fn uninstall_extras() {
    let patch = NEGATIVE_DENSITY.lock_unpoisoned().take();
    if let Some(patch) = patch {
        let _ = unsafe { patch.write(false) };
    }
    drop(SHOULD_COLLIDE.lock_unpoisoned().take());
    WORLD.store(0, Ordering::Relaxed);
    drop(FLUID_START_TOUCH.lock_unpoisoned().take());
    drop(FLUID_END_TOUCH.lock_unpoisoned().take());
    forget_dead_fluids();
    CARRIERS.lock_unpoisoned().clear();
    drop(BUBBLE.lock_unpoisoned().take());
}
