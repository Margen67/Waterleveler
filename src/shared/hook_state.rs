// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// The server's hooks and the buoyancy fluids.
use crate::*;

pub(crate) static WATER_LEVEL_DETOUR: Mutex<Option<detour::RawDetour>> = Mutex::new(None);

pub(crate) unsafe fn install() -> Result<usize, &'static str> {
    unsafe {
        let base = os::server_base();
        if base.is_null() {
            return Err("the server module is not loaded");
        }
        let target = scan_image(base)?;
        let detour = install_detour(target, hook_set_water_level as *const (), &TRAMPOLINE)?;
        *WATER_LEVEL_DETOUR.lock_unpoisoned() = Some(detour);
        Ok(target as usize - base as usize)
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

/// Installs or removes the detour that clips bullet bubble trails to the volume they are in.
pub(crate) unsafe fn set_bubble_clipping(on: bool) -> Result<(), &'static str> {
    unsafe {
        let new = if !on {
            None
        } else if active_bubble() {
            return Ok(());
        } else {
            let base = os::server_base();
            if base.is_null() {
                return Err("the server module is not loaded");
            }
            let target = scan_sig(base, BUBBLE_TRAIL_SIG)?;
            Some(install_detour(
                target,
                hook_bubble_trail as *const (),
                &BUBBLE_TRAMPOLINE,
            )?)
        };
        // Dropping the old detour restores the function's original bytes.
        *BUBBLE.lock_unpoisoned() = new;
        Ok(())
    }
}

fn active_bubble() -> bool {
    BUBBLE.lock_unpoisoned().is_some()
}

/// The two other server hooks: bubble trails, and fluids destroyed while props are in them.
pub(crate) unsafe fn install_extras() -> Result<Report, &'static str> {
    unsafe {
        let base = os::server_base();
        if base.is_null() {
            return Err("the server module is not loaded");
        }
        let bubble = match set_bubble_clipping(true) {
            Ok(()) => Report::success(", UTIL_BubbleTrail"),
            Err(why) => Report::warning(format!(" (bubble-trail clipping inactive: {why})")),
        };
        // Fluids destroyed while props are in them must not crash FluidEndTouch.
        let end_touch = match scan_sig(base, FLUID_END_TOUCH_SIG).and_then(|t| {
            learn_fluid_layout(t)?;
            install_detour(
                t,
                hook_fluid_end_touch as *const (),
                &FLUID_END_TOUCH_TRAMPOLINE,
            )
        }) {
            Ok(detour) => {
                *FLUID_END_TOUCH.lock_unpoisoned() = Some(detour);
                Report::success(", FluidEndTouch")
            }
            Err(why) => Report::warning(format!(
                " (removing a volume with props in it may crash: {why})"
            )),
        };
        Ok(bubble.join(&end_touch))
    }
}

pub(crate) static BUBBLE: Mutex<Option<detour::RawDetour>> = Mutex::new(None);
pub(crate) static FLUID_END_TOUCH: Mutex<Option<detour::RawDetour>> = Mutex::new(None);

/// (id, controller pointer, contents) for every fluid this module created.
pub(crate) static FLUIDS: Mutex<Vec<(u32, usize, c_int)>> = Mutex::new(Vec::new());
static NEXT_FLUID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Where the server keeps its physics environment pointer: found once, as the signature
/// scan reads the whole module and every fluid attach and detach needs it.
static PHYSENV: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

unsafe fn physenv() -> Result<*mut c_void, &'static str> {
    unsafe {
        let global = if let Some(&global) = PHYSENV.get() {
            global
        } else {
            let base = os::server_base();
            if base.is_null() {
                return Err("the server module is not loaded");
            }
            let at = scan_sig(base, PHYSENV_SIG)
                .map_err(|_| "physics environment pointer not found in server.dll")?;
            let global = physenv_global_from(at)? as usize;
            *PHYSENV.get_or_init(|| global)
        };
        let env = (global as *const *mut c_void).read();
        if env.is_null() {
            return Err("the physics environment has not been created yet");
        }
        Ok(env)
    }
}

pub(crate) unsafe fn fluid_attach(
    object: usize,
    plane: [f32; 4],
    fluid: &FluidSettings,
) -> Result<u32, &'static str> {
    unsafe {
        let env = physenv()?;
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
        if object == 0 {
            return Err("null physics object");
        }
        add_fluid_callback_flag(object as *mut _);
        let controller = create_fluid(env, object as *mut _, &params);
        if controller.is_null() {
            return Err("the engine refused to create a fluid controller (object has no physics?)");
        }
        let id = NEXT_FLUID.fetch_add(1, Ordering::Relaxed) + 1;
        FLUIDS
            .lock_unpoisoned()
            .push((id, controller as usize, fluid.contents.bits()));
        fluid_born(controller as usize);
        Ok(id)
    }
}

pub(crate) unsafe fn fluid_detach(id: u32) -> bool {
    unsafe {
        let taken = {
            let mut list = FLUIDS.lock_unpoisoned();
            list.iter().position(|f| f.0 == id).map(|i| list.remove(i))
        };
        let Some((_, fluid, contents)) = taken else {
            return false;
        };
        let Ok(env) = physenv() else {
            return false;
        };
        destroy_fluid(env, fluid as *mut _);
        fluid_died(fluid, contents);
        true
    }
}

pub(crate) unsafe fn fluid_detach_all() {
    unsafe {
        let ids: Vec<u32> = FLUIDS.lock_unpoisoned().iter().map(|f| f.0).collect();
        for id in ids {
            fluid_detach(id);
        }
    }
}

pub(crate) fn fluid_count() -> usize {
    FLUIDS.lock_unpoisoned().len()
}

pub(crate) fn uninstall_extras() {
    drop(FLUID_END_TOUCH.lock_unpoisoned().take());
    forget_dead_fluids();
    drop(BUBBLE.lock_unpoisoned().take());
}
