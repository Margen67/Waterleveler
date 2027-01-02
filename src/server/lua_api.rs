// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::shared::engine_brushes;
use crate::*;
use gmod::lua::{LuaFunction, State, LUA_TNIL, LUA_TNUMBER, LUA_TTABLE, LUA_TUSERDATA};
use std::borrow::Cow;
use std::ffi::{c_void, CStr};

pub(crate) const HOOK_ID: &CStr = c"gmsv_waterlevel";

pub(crate) fn hook_hits() -> u64 {
    HITS.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Lua helpers
// ---------------------------------------------------------------------------

/// Returns the entity index of the Entity userdata at absolute stack index `idx`.
/// Rejects non-userdata, NULL entities and the world.
pub(crate) unsafe fn ent_index(l: State, idx: i32) -> Option<i32> {
    unsafe {
        if l.lua_type(idx) != LUA_TUSERDATA {
            return None;
        }
        let top = l.get_top();
        l.get_field(idx, c"EntIndex".as_ptr());
        l.push_value(idx);
        let ok = l.pcall(1, 1, 0) == 0;
        let n = if ok && l.lua_type(-1) == LUA_TNUMBER {
            Some(l.to_number(-1) as i32)
        } else {
            None
        };
        l.set_top(top);
        n.filter(|&i| i > 0)
    }
}

// ---------------------------------------------------------------------------
// Lua-callable functions
// ---------------------------------------------------------------------------

/// Writes `level` into the datamap of the entity at stack index 1.
unsafe fn write_level(l: State, level: u8) {
    unsafe {
        let top = l.get_top();
        l.get_field(1, c"SetSaveValue".as_ptr());
        l.push_value(1);
        l.push_string("m_nWaterLevel");
        l.push_number(f64::from(level));
        let _ = l.pcall(3, 0, 0); // best effort
        l.set_top(top);
    }
}

/// waterleveler.Set(ent, level) / ent:SetWaterLevelOverride(level)
#[gmod::lua_function]
pub(crate) unsafe fn l_set(l: State) -> i32 {
    unsafe {
        or_fail(l, || {
            let idx = ent_index(l, 1).ok_or("invalid entity")?;
            if l.lua_type(2) != LUA_TNUMBER {
                return Err("level must be a number".into());
            }
            let level = l.to_number(2);
            if level.fract() != 0.0 || !(0.0..=3.0).contains(&level) {
                return Err("level must be an integer from 0 to 3".into());
            }
            let level = level as u8;
            // The hook goes in with the first override.
            hook_state::install()
                .map_err(|why| format!("the engine's water level is not hooked: {why}"))?;
            if !override_set(idx, level) {
                return Err("entity index out of range".into());
            }
            // At once, not only when the engine next sets the level.
            write_level(l, level);
            l.push_boolean(true);
            Ok(1)
        })
    }
}

/// waterleveler.Get(ent) / `ent:GetWaterLevelOverride()`
#[gmod::lua_function]
pub(crate) unsafe fn l_get(l: State) -> i32 {
    unsafe {
        let level = ent_index(l, 1).and_then(override_get);
        match level {
            Some(v) => l.push_number(f64::from(v)),
            None => l.push_nil(),
        }
        1
    }
}

/// waterleveler.Clear(ent) / `ent:ClearWaterLevelOverride()`
#[gmod::lua_function]
pub(crate) unsafe fn l_clear(l: State) -> i32 {
    unsafe {
        let removed = ent_index(l, 1).is_some_and(override_remove);
        l.push_boolean(removed);
        1
    }
}

/// `waterleveler.ClearAll()`
#[gmod::lua_function]
pub(crate) fn l_clear_all(_l: State) {
    override_clear();
}

/// `waterleveler.IsHooked()`: whether an override has hooked `SetWaterLevel` yet
#[gmod::lua_function]
pub(crate) unsafe fn l_is_hooked(l: State) -> i32 {
    unsafe {
        l.push_boolean(hook_state::active());
        1
    }
}

/// `waterleveler.HookHits()`
#[gmod::lua_function]
pub(crate) unsafe fn l_hook_hits(l: State) -> i32 {
    unsafe {
        l.push_number(hook_hits() as f64);
        1
    }
}

/// waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options] [, parent]) -> id | nil, err
/// Makes `physobj` an engine fluid (buoyancy + drag for props inside it).
/// The plane is in world space with the normal pointing out of the fluid;
/// for a water volume that is (0, 0, 1) and the world Z of its top face.
/// `options` is an optional table (it may also be the 6th argument): density (kg/m³), damping,
/// friction, torque, viscosity, viscosityinput, balldamping, aerodynamics (boolean), contents
/// ("water"/"slime"), currentx, currenty, currentz.
/// Without a density it is the liquid's: 1000 for water, 2000 for slime.
/// Defaults are those of a map's water brush (see `FluidSettings`).
/// The entity of `parent`, another `PhysObj`, does not touch the fluid.
#[gmod::lua_function]
pub(crate) unsafe fn l_attach_fluid(l: State) -> i32 {
    unsafe { or_fail(l, || attach_fluid(l)) }
}

/// Reads the options of `AttachFluid` in the table at `idx` into `fluid`.
unsafe fn read_fluid(l: State, idx: i32, fluid: &mut FluidSettings) -> Result<(), String> {
    unsafe {
        l.get_field(idx, c"aerodynamics".as_ptr());
        fluid.aerodynamics = l.get_boolean(-1);
        l.set_top(-2);
        l.get_field(idx, c"contents".as_ptr());
        let liquid = parse_liquid(l, -1);
        l.set_top(-2);
        fluid.contents = liquid?;
        if fluid.contents == Contents::SLIME {
            fluid.density = SLIME_DENSITY;
        }
        let [x, y, z] = &mut fluid.current;
        for (name, slot) in [
            (c"density", &mut fluid.density),
            (c"damping", &mut fluid.damping),
            (c"friction", &mut fluid.friction),
            (c"torque", &mut fluid.torque),
            (c"viscosity", &mut fluid.viscosity),
            (c"viscosityinput", &mut fluid.viscosity_input),
            (c"balldamping", &mut fluid.ball_damping),
            (c"currentx", x),
            (c"currenty", y),
            (c"currentz", z),
        ] {
            l.get_field(idx, name.as_ptr());
            let kind = l.lua_type(-1);
            if kind == LUA_TNUMBER {
                *slot = l.to_number(-1) as f32;
            }
            l.set_top(-2);
            if kind != LUA_TNUMBER && kind != LUA_TNIL {
                return Err(format!("{} must be a number", name.to_string_lossy()));
            }
        }
        Ok(())
    }
}

/// waterleveler.CheckFluid(options) -> true | nil, err: whether `AttachFluid` takes these options.
#[gmod::lua_function]
pub(crate) unsafe fn l_check_fluid(l: State) -> i32 {
    unsafe {
        or_fail(l, || {
            if l.lua_type(1) != LUA_TTABLE {
                return Err("CheckFluid needs a table".into());
            }
            let mut fluid = FluidSettings::default();
            read_fluid(l, 1, &mut fluid)?;
            fluid.check()?;
            l.push_boolean(true);
            Ok(1)
        })
    }
}

/// The `IPhysicsObject` of the `PhysObj` at `idx`, if it is a valid one.
unsafe fn physics_object(l: State, idx: i32) -> Option<*mut c_void> {
    unsafe {
        if l.lua_type(idx) != LUA_TUSERDATA {
            return None;
        }
        // GMod userdata block: { void *data; u8 type }, PhysObj is type 12.
        let ud = l.to_userdata(idx) as *const *mut c_void;
        let found = !ud.is_null() && *ud.add(1).cast::<u8>() == 12;
        found.then(|| ud.read()).filter(|o| !o.is_null())
    }
}

/// The entity that `game.GetWorld():GetPhysicsObject()` belongs to, or null.
unsafe fn world_entity(l: State) -> *mut u8 {
    unsafe {
        let base = l.get_top();
        let mut object = None;
        l.get_global(c"game".as_ptr());
        l.get_field(-1, c"GetWorld".as_ptr());
        if l.pcall(0, 1, 0) == 0 && l.lua_type(-1) == LUA_TUSERDATA {
            l.get_field(-1, c"GetPhysicsObject".as_ptr());
            l.push_value(-2);
            if l.pcall(1, 1, 0) == 0 {
                object = physics_object(l, -1);
            }
        }
        l.set_top(base);
        object.map_or(std::ptr::null_mut(), |o| game_data(o))
    }
}

// The body is a separate function: the `lua_function` macro cannot parse the `c"..."` literals.
unsafe fn attach_fluid(l: State) -> Result<i32, Cow<'static, str>> {
    unsafe {
        let obj = physics_object(l, 1).ok_or("AttachFluid needs a valid PhysObj first")?;
        let mut v = [0f32; 4];
        for (idx, slot) in (2..).zip(&mut v) {
            if l.lua_type(idx) != LUA_TNUMBER {
                return Err(
                    "AttachFluid needs 4 numbers after the PhysObj: nx, ny, nz, dist".into(),
                );
            }
            let n = l.to_number(idx);
            if !n.is_finite() {
                return Err("plane values must be finite".into());
            }
            *slot = n as f32;
        }
        let mut fluid = FluidSettings::default();
        let mut opts = 0;
        match l.lua_type(6) {
            LUA_TNUMBER => fluid.damping = l.to_number(6) as f32,
            LUA_TTABLE => opts = 6,
            _ => {}
        }
        if l.lua_type(7) == LUA_TTABLE {
            opts = 7;
        }
        if opts != 0 {
            read_fluid(l, opts, &mut fluid)?;
        }
        fluid.check()?;
        let parent = (6..=8)
            .find_map(|idx| physics_object(l, idx))
            .map_or(std::ptr::null_mut(), |parent| game_data(parent));
        WORLD.store(world_entity(l) as usize, Ordering::Relaxed);
        let id = hook_state::fluid_attach(obj as usize, v, &fluid, parent)?;
        l.push_number(f64::from(id));
        Ok(1)
    }
}

/// waterleveler.DetachFluid(id) -> bool. Destroy the entity's physics object in the same tick:
/// vphysics leaves the buoyancy solver on a live object, where it reads freed memory.
#[gmod::lua_function]
pub(crate) unsafe fn l_detach_fluid(l: State) -> i32 {
    unsafe {
        let ok = l.lua_type(1) == LUA_TNUMBER && hook_state::fluid_detach(l.to_number(1) as u32);
        l.push_boolean(ok);
        1
    }
}

/// `waterleveler.FluidCount()`
#[gmod::lua_function]
pub(crate) unsafe fn l_fluid_count(l: State) -> i32 {
    unsafe {
        l.push_number(hook_state::fluid_count() as f64);
        1
    }
}

/// `waterleveler.BubbleClips()` - bullet bubble trails clipped to the water
#[gmod::lua_function]
pub(crate) unsafe fn l_bubble_clips(l: State) -> i32 {
    unsafe {
        let n = BUBBLE_CLIPS.load(Ordering::Relaxed);
        l.push_number(n as f64);
        1
    }
}

/// Hook "EntityRemoved"(ent, fullUpdate): forget the override immediately so a
/// new entity reusing the index never inherits it.
#[gmod::lua_function]
pub(crate) unsafe fn l_entity_removed(l: State) {
    unsafe {
        // Entities go all the time, and few ever have one.
        if OVERRIDE_COUNT.load(Ordering::Relaxed) != 0 {
            if let Some(idx) = ent_index(l, 1) {
                override_remove(idx);
            }
        }
    }
}

/// `hook.Add`, or without a function `hook.Remove`.
unsafe fn set_hook(l: State, event: &CStr, f: Option<LuaFunction>) {
    unsafe {
        let base = l.get_top();
        l.get_global(c"hook".as_ptr());
        let method = if f.is_some() { c"Add" } else { c"Remove" };
        l.get_field(-1, method.as_ptr());
        push_cstr(l, event);
        push_cstr(l, HOOK_ID);
        if let Some(f) = f {
            l.push_function(f);
        }
        let _ = l.pcall(2 + i32::from(f.is_some()), 0, 0);
        l.set_top(base);
    }
}

/// Pushes the Entity metatable and returns true, or leaves the stack unchanged.
pub(crate) unsafe fn push_entity_meta(l: State) -> bool {
    unsafe {
        let base = l.get_top();
        l.get_global(c"FindMetaTable".as_ptr());
        l.push_string("Entity");
        if l.pcall(1, 1, 0) == 0 && l.lua_type(base + 1) == LUA_TTABLE {
            true
        } else {
            l.set_top(base);
            false
        }
    }
}

/// The Entity methods.
const OVERRIDES: [(&CStr, LuaFunction); 3] = [
    (c"SetWaterLevelOverride", l_set),
    (c"GetWaterLevelOverride", l_get),
    (c"ClearWaterLevelOverride", l_clear),
];

/// Loaded as `gmsv_waterlevelercore`: the server's water, the overrides and the fluids.
pub(crate) unsafe fn open_server(l: State) -> i32 {
    unsafe {
        let base = l.get_top();

        set_library(
            l,
            &[
                (c"HullPieces", l_hull_pieces),
                (c"BubbleClips", l_bubble_clips),
                (c"SetMPEffects", l_set_mp_effects),
                (c"AttachFluid", l_attach_fluid),
                (c"CheckFluid", l_check_fluid),
                (c"DetachFluid", l_detach_fluid),
                (c"FluidCount", l_fluid_count),
                (c"Set", l_set),
                (c"Get", l_get),
                (c"Clear", l_clear),
                (c"ClearAll", l_clear_all),
                (c"IsHooked", l_is_hooked),
                (c"HookHits", l_hook_hits),
            ],
        );

        // Entity metatable: methods.
        if push_entity_meta(l) {
            set_fns(l, base + 1, &OVERRIDES);
            l.set_top(base);
        }

        set_hook(l, c"EntityRemoved", Some(l_entity_removed));

        // The server's volumes are brushes whenever the engine's data is found.
        let brushes = engine_brushes::open(c"EngineTraceServer003");
        engine_brushes::enable(brushes.is_ok());
        let extras = hook_state::install_extras();
        // Errors and warnings always print; the all-good status only with `developer` above 0.
        // It is always available from `waterleveler_status`.
        let mut report = match brushes {
            Ok(()) => Report::success("volumes are engine brushes"),
            Err(why) => Report::error(format!("water volumes inactive: {why}")),
        };
        report = report.join(&match extras {
            Ok(extras) => extras,
            Err(why) => Report::warning(format!(" ({why})")),
        });
        let currents = interface!(SERVER, c"GameMovement001")
            .and_then(|m| install_currents(os::module_base(os::SERVER), m));
        report = report.join(&match currents {
            Ok(()) => Report::success(", WaterMove"),
            Err(why) => Report::warning(format!(" (currents do not carry players: {why})")),
        });
        let status = report.text;
        log(l, report.level, &format!("[waterleveler] {status}"));
        *HOOK_STATUS.lock_unpoisoned() = status;

        l.set_top(base);
        0
    }
}

pub(crate) unsafe fn close_server(l: State) -> i32 {
    unsafe {
        let base = l.get_top();

        // Fluid controllers hold engine objects; free them while the module is still loaded.
        hook_state::fluid_detach_all();
        // Remove the detour first so the engine never calls into unloaded code.
        hook_state::uninstall();
        remove_currents();
        remove_effects();
        hook_state::uninstall_extras();
        override_clear();
        volumes().clear();
        engine_brushes::close();

        set_hook(l, c"EntityRemoved", None);

        if push_entity_meta(l) {
            for (name, _) in &OVERRIDES {
                l.push_nil();
                l.set_field(base + 1, name.as_ptr());
            }
            l.set_top(base);
        }

        l.push_nil();
        l.set_global(c"waterlevelercore".as_ptr());

        l.set_top(base);
        0
    }
}
