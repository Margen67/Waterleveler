// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const ENTITY_EVENT_SLOT: usize = 0x2e8 / 8;
const ENTITY_EFLAGS_OFFSET: usize = 0x198;

pub(crate) static END_TOUCH_ORIGINAL_CALLS: AtomicUsize = AtomicUsize::new(0);

pub(crate) static UNTOUCH_EVENTS: AtomicUsize = AtomicUsize::new(0);

pub(crate) static UNTOUCH_CONTENTS: AtomicUsize = AtomicUsize::new(0);

pub(crate) unsafe extern "win64" fn fake_end_touch(_: *mut c_void, _: *mut c_void, _: *mut c_void) {
    END_TOUCH_ORIGINAL_CALLS.fetch_add(1, Ordering::SeqCst);
}

#[allow(clippy::missing_const_for_fn)] // a stand-in for an engine function
pub(crate) unsafe extern "win64" fn fake_get_game_data(object: *mut c_void) -> *mut u8 {
    unsafe { *(object as *const *mut u8).add(1) }
}

pub(crate) unsafe extern "win64" fn fake_on_entity_event(
    _: *mut u8,
    event: c_int,
    data: *mut c_void,
) {
    assert_eq!(event, ENTITY_EVENT_WATER_UNTOUCH);
    UNTOUCH_EVENTS.fetch_add(1, Ordering::SeqCst);
    UNTOUCH_CONTENTS.store(data as usize, Ordering::SeqCst);
}

static IS_STATIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe extern "win64" fn fake_is_static(_: *mut c_void) -> bool {
    IS_STATIC.load(Ordering::SeqCst)
}

#[test]
pub(crate) fn end_touch_with_a_destroyed_fluid_skips_the_splash_code() {
    let _g = TEST_LOCK.lock_unpoisoned();
    FLUID_END_TOUCH_TRAMPOLINE.store(fake_end_touch as *const () as usize, Ordering::SeqCst);
    END_TOUCH_ORIGINAL_CALLS.store(0, Ordering::SeqCst);
    UNTOUCH_EVENTS.store(0, Ordering::SeqCst);
    EFLAGS_OFFSET.store(ENTITY_EFLAGS_OFFSET, Ordering::SeqCst);
    EVENT_SLOT.store(ENTITY_EVENT_SLOT, Ordering::SeqCst);
    // A fake entity (vtable + eflags) and a fake physics object that returns it.
    let mut entity_vtable = vec![0usize; ENTITY_EVENT_SLOT + 1];
    entity_vtable[ENTITY_EVENT_SLOT] = fake_on_entity_event as *const () as usize;
    let mut entity = vec![0u8; 0x400];
    entity[..8].copy_from_slice(&(entity_vtable.as_ptr() as usize).to_le_bytes());
    entity[ENTITY_EFLAGS_OFFSET..ENTITY_EFLAGS_OFFSET + 4]
        .copy_from_slice(&(EFlags::TOUCHING_FLUID.bits() | 0x4).to_le_bytes());
    let mut object_vtable = [0usize; OBJ_GET_GAME_DATA_SLOT + 1];
    object_vtable[OBJ_GET_GAME_DATA_SLOT] = fake_get_game_data as *const () as usize;
    object_vtable[OBJ_IS_STATIC_SLOT] = fake_is_static as *const () as usize;
    let object = [
        object_vtable.as_ptr() as usize,
        entity.as_mut_ptr() as usize,
    ];
    let live = 0x1000usize;
    let dead = 0x2000usize;
    fluid_died(dead, Contents::SLIME.bits());
    unsafe {
        // A live fluid goes to the engine's own code.
        hook_fluid_end_touch(
            std::ptr::null_mut(),
            object.as_ptr().cast_mut().cast::<c_void>(),
            live as *mut c_void,
        );
        assert_eq!(END_TOUCH_ORIGINAL_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(UNTOUCH_EVENTS.load(Ordering::SeqCst), 0);
        // A destroyed one never reaches it; the entity is released.
        hook_fluid_end_touch(
            std::ptr::null_mut(),
            object.as_ptr().cast_mut().cast::<c_void>(),
            dead as *mut c_void,
        );
    }
    assert_eq!(END_TOUCH_ORIGINAL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(UNTOUCH_EVENTS.load(Ordering::SeqCst), 1);
    assert_eq!(
        UNTOUCH_CONTENTS.load(Ordering::SeqCst),
        Contents::SLIME.bits() as usize
    );
    let flags = u32::from_le_bytes(
        entity[ENTITY_EFLAGS_OFFSET..ENTITY_EFLAGS_OFFSET + 4]
            .try_into()
            .unwrap(),
    );
    assert_eq!(flags, 0x4, "only EFlags::TOUCHING_FLUID is cleared");
    // A new controller at the same address is live again.
    fluid_born(dead);
    unsafe {
        hook_fluid_end_touch(
            std::ptr::null_mut(),
            object.as_ptr().cast_mut().cast::<c_void>(),
            dead as *mut c_void,
        );
    }
    assert_eq!(END_TOUCH_ORIGINAL_CALLS.load(Ordering::SeqCst), 2);
    // The ground is left alone by both, whether the fluid is live or destroyed,
    // and nothing enters a destroyed one.
    FLUID_START_TOUCH_TRAMPOLINE.store(fake_end_touch as *const () as usize, Ordering::SeqCst);
    fluid_died(dead, Contents::SLIME.bits());
    for (ground, calls) in [(true, 2), (false, 3)] {
        IS_STATIC.store(ground, Ordering::SeqCst);
        let object = object.as_ptr().cast_mut().cast::<c_void>();
        unsafe {
            hook_fluid_start_touch(std::ptr::null_mut(), object, live as *mut c_void);
            hook_fluid_start_touch(std::ptr::null_mut(), object, dead as *mut c_void);
            if ground {
                hook_fluid_end_touch(std::ptr::null_mut(), object, live as *mut c_void);
                hook_fluid_end_touch(std::ptr::null_mut(), object, dead as *mut c_void);
            }
        }
        assert_eq!(END_TOUCH_ORIGINAL_CALLS.load(Ordering::SeqCst), calls);
        assert_eq!(UNTOUCH_EVENTS.load(Ordering::SeqCst), 1);
    }
    // One tick can destroy any number of fluids before the first callback comes.
    for other in 0..1000 {
        fluid_died(0x10000 + other * 0x10, Contents::WATER.bits());
    }
    let object = object.as_ptr().cast_mut().cast::<c_void>();
    unsafe { hook_fluid_end_touch(std::ptr::null_mut(), object, dead as *mut c_void) };
    assert_eq!(END_TOUCH_ORIGINAL_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(UNTOUCH_EVENTS.load(Ordering::SeqCst), 2);
    forget_dead_fluids();
}

#[test]
pub(crate) fn fluid_params_layout_matches_the_engine() {
    use std::mem::{offset_of, size_of};
    assert_eq!(offset_of!(FluidParams, surface_plane), 0x00);
    assert_eq!(offset_of!(FluidParams, current_velocity), 0x10);
    assert_eq!(offset_of!(FluidParams, damping), 0x1c); // vphysics reads [params+0x1c]
    assert_eq!(offset_of!(FluidParams, game_data), 0x28); // [params+0x28]
    assert_eq!(offset_of!(FluidParams, contents), 0x34); // [params+0x34]
    assert_eq!(size_of::<FluidParams>(), 0x38);
}

pub(crate) type FluidCall = (&'static str, usize, usize, [f32; 4], f32, i32);

pub(crate) static FLUID_CALLS: Mutex<Vec<FluidCall>> = Mutex::new(Vec::new());

pub(crate) unsafe extern "win64" fn fake_create(
    env: *mut c_void,
    obj: *mut c_void,
    p: *const FluidParams,
) -> *mut c_void {
    unsafe {
        let p = &*p;
        FLUID_CALLS.lock().unwrap().push((
            "create",
            env as usize,
            obj as usize,
            p.surface_plane,
            p.damping,
            p.contents,
        ));
        0x7777 as *mut c_void
    }
}

pub(crate) unsafe extern "win64" fn fake_destroy(env: *mut c_void, fluid: *mut c_void) {
    FLUID_CALLS
        .lock()
        .unwrap()
        .push(("destroy", env as usize, fluid as usize, [0.0; 4], 0.0, 0));
}

pub(crate) static FLAGS: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0x0001);

pub(crate) unsafe extern "win64" fn fake_get_flags(_: *mut c_void) -> u16 {
    FLAGS.load(Ordering::SeqCst)
}

pub(crate) unsafe extern "win64" fn fake_set_flags(_: *mut c_void, f: u16) {
    FLAGS.store(f, Ordering::SeqCst);
}

#[test]
pub(crate) fn fluid_defaults_match_a_map_water_brush() {
    let d = FluidSettings::default();
    assert_eq!(
        (d.density, d.damping, d.aerodynamics, d.current),
        (1000.0, 0.01, false, [0.0; 3])
    );
    // The rest is what vphysics itself starts with.
    let fresh = FluidTemplate::fresh(1000.0, 0.01);
    assert_eq!(
        [d.friction, d.torque, d.viscosity, d.viscosity_input],
        [
            fresh.friction,
            fresh.torque,
            fresh.viscosity,
            fresh.viscosity_input
        ]
    );
    assert_eq!(d.ball_damping, fresh.ball_damping);
    assert_eq!(d.check(), Ok(()));
    assert_eq!(d.contents, Contents::WATER);
}

#[test]
pub(crate) fn fluid_object_gets_callback_flag_via_slots_0xb0_0xb8() {
    let _g = TEST_LOCK.lock_unpoisoned();
    unsafe {
        let mut vtable = [0usize; 32];
        vtable[OBJ_GET_CALLBACK_FLAGS_SLOT] = fake_get_flags as *const () as usize;
        vtable[OBJ_SET_CALLBACK_FLAGS_SLOT] = fake_set_flags as *const () as usize;
        let obj: [*const usize; 1] = [vtable.as_ptr()];
        let old = add_fluid_callback_flag(obj.as_ptr().cast_mut().cast::<c_void>());
        assert_eq!(old, 0x0001);
        assert_eq!(FLAGS.load(Ordering::SeqCst), 0x0201);
    }
}

#[test]
fn a_fluid_collides_as_the_world_does() {
    static ASKED: Mutex<(usize, usize)> = Mutex::new((0, 0));
    unsafe extern "win64" fn fake_should_collide(
        _: *mut c_void,
        _: *mut c_void,
        _: *mut c_void,
        entity0: *mut c_void,
        entity1: *mut c_void,
    ) -> c_int {
        *ASKED.lock_unpoisoned() = (entity0 as usize, entity1 as usize);
        7
    }
    unsafe extern "win64" fn flags_of(object: *mut c_void) -> u16 {
        unsafe { *object.cast::<usize>().add(1) as u16 }
    }
    let _g = TEST_LOCK.lock_unpoisoned();
    SHOULD_COLLIDE_TRAMPOLINE.store(fake_should_collide as *const () as usize, Ordering::SeqCst);
    let mut vtable = [0usize; OBJ_GET_CALLBACK_FLAGS_SLOT + 1];
    vtable[OBJ_GET_CALLBACK_FLAGS_SLOT] = flags_of as *const () as usize;
    let mut fluid = [
        vtable.as_ptr() as usize,
        usize::from(FLUID_OBJECT_CALLBACK_FLAG) | 1,
    ];
    let mut prop = [vtable.as_ptr() as usize, 1];
    let (fluid, prop) = (fluid.as_mut_ptr().cast(), prop.as_mut_ptr().cast());
    let none = std::ptr::null_mut();
    for (world, object0, object1, asked) in [
        (9, fluid, prop, (9, 2)),
        (9, prop, fluid, (1, 9)),
        // Two fluids, or a fluid and the ground, go through each other as before.
        (9, fluid, fluid, (1, 2)),
        (9, prop, prop, (1, 2)),
        (9, none, prop, (1, 2)),
        // The world is not known.
        (0, fluid, prop, (1, 2)),
    ] {
        WORLD.store(world, Ordering::SeqCst);
        let [entity0, entity1] = [1, 2].map(std::ptr::without_provenance_mut);
        let answer = unsafe { hook_should_collide(none, object0, object1, entity0, entity1) };
        assert_eq!((answer, *ASKED.lock_unpoisoned()), (7, asked));
    }
    // What carries the fluid does not touch it, whichever comes first. Everything else does.
    WORLD.store(9, Ordering::SeqCst);
    set_carrier(fluid as usize, std::ptr::without_provenance_mut(2));
    for (object0, object1, entity0, entity1, answer) in [
        (fluid, prop, 1, 2, 0),
        (prop, fluid, 2, 1, 0),
        (fluid, prop, 1, 3, 7),
        (prop, prop, 1, 2, 7),
    ] {
        let [entity0, entity1] = [entity0, entity1].map(std::ptr::without_provenance_mut);
        let got = unsafe { hook_should_collide(none, object0, object1, entity0, entity1) };
        assert_eq!(got, answer);
    }
    set_carrier(fluid as usize, std::ptr::null_mut());
    assert_eq!(
        unsafe { hook_should_collide(none, fluid, prop, none, none) },
        7
    );
    WORLD.store(0, Ordering::SeqCst);
}

#[test]
pub(crate) fn fluid_calls_use_vtable_slots_11_and_12() {
    let _g = TEST_LOCK.lock_unpoisoned();
    unsafe {
        let mut vtable = [0usize; 16];
        vtable[CREATE_FLUID_SLOT] = fake_create as *const () as usize;
        vtable[DESTROY_FLUID_SLOT] = fake_destroy as *const () as usize;
        let env_obj: [*const usize; 1] = [vtable.as_ptr()];
        let env = env_obj.as_ptr().cast_mut().cast::<c_void>();
        FLUID_CALLS.lock().unwrap().clear();
        let params = FluidParams {
            surface_plane: [0.0, 0.0, 1.0, 192.0],
            current_velocity: [0.0; 3],
            damping: 0.01,
            torque_factor: 0.05,
            viscosity_factor: 0.0,
            game_data: std::ptr::null_mut(),
            use_aerodynamics: 0,
            contents: Contents::WATER.bits(),
        };
        let fluid = create_fluid(env, 0x1234 as *mut c_void, &params);
        assert_eq!(fluid as usize, 0x7777);
        destroy_fluid(env, fluid);
        let calls = FLUID_CALLS.lock().unwrap();
        assert_eq!(
            calls[0],
            (
                "create",
                env as usize,
                0x1234,
                [0.0, 0.0, 1.0, 192.0],
                0.01,
                Contents::WATER.bits()
            )
        );
        assert_eq!(calls[1].0, "destroy");
        assert_eq!(calls[1].2, 0x7777);
        drop(calls);
    }
}

/// A controller as vphysics makes it: its density getter, and the settings the solver reads.
#[repr(C)]
struct FakeAttacher {
    unrelated: [f32; 6],
    template: FluidTemplate,
    more: [f32; 3],
    density: f32,
}

#[test]
pub(crate) fn a_new_fluid_gets_its_own_settings() {
    let _g = TEST_LOCK.lock_unpoisoned();
    unsafe {
        // mov rax, [rcx+8]; movss xmm0, [rax+density]; ret
        let mut code = vec![0x48, 0x8B, 0x41, 8, 0xF3, 0x0F, 0x10, 0x80];
        code.extend_from_slice(&(std::mem::offset_of!(FakeAttacher, density) as u32).to_le_bytes());
        code.push(0xC3);
        code.resize(64, 0xCC);
        let mut vtable = [0usize; 16];
        vtable[GET_DENSITY_SLOT] = code.as_ptr() as usize;
        let make = || FakeAttacher {
            unrelated: [0.0; 6],
            template: FluidTemplate::fresh(700.0, 0.25),
            more: [700.0; 3],
            density: 700.0,
        };
        let settings = |density: f32| FluidSettings {
            density,
            damping: 0.25,
            friction: -0.5,
            torque: -2.0,
            viscosity: 3.0,
            viscosity_input: -1.0,
            ball_damping: -0.25,
            aerodynamics: true,
            ..FluidSettings::default()
        };
        let (mut a, mut b) = (make(), make());
        for (attacher, density) in [(&mut a, 1000.0), (&mut b, -2500.0)] {
            let controller = [
                vtable.as_ptr() as usize,
                std::ptr::from_mut(attacher) as usize,
            ];
            tune_fluid(controller.as_ptr().cast_mut().cast(), &settings(density)).unwrap();
        }
        // The solver multiplies the drag by the density, so it takes the density's sign.
        for (attacher, density, sign) in [(&a, 1000.0, 1.0), (&b, -2500.0, -1.0)] {
            let t = attacher.template;
            assert_eq!((attacher.density, t.density), (density, density));
            assert_eq!(
                (t.damping, t.friction, t.torque, t.aerodynamics),
                (0.25 * sign, -0.5 * sign, -2.0, 1)
            );
            assert_eq!(
                (t.viscosity, t.viscosity_input, t.ball_damping, t.epsilon),
                (3.0, -1.0, -0.25, 1e-10)
            );
            assert_eq!(attacher.unrelated, [0.0; 6]);
            assert_eq!(attacher.more, [700.0; 3]);
        }
        // Another layout is left alone.
        let mut other = make();
        other.template.torque = 0.5;
        let controller = [
            vtable.as_ptr() as usize,
            std::ptr::from_mut(&mut other) as usize,
        ];
        assert!(tune_fluid(controller.as_ptr().cast_mut().cast(), &settings(1000.0)).is_err());
        assert_eq!((other.density, other.template.density), (700.0, 700.0));
    }
}

#[test]
pub(crate) fn settings_that_break_vphysics_are_refused() {
    let d = FluidSettings::default();
    let density = |density| FluidSettings { density, ..d }.check().is_ok();
    assert!([
        -3000.0,
        -0.5,
        0.0,
        0.5,
        1.0,
        WATER_DENSITY,
        SLIME_DENSITY,
        3000.0
    ]
    .into_iter()
    .all(density));
    assert!(![-3000.1, 3000.1, f32::NAN, f32::INFINITY]
        .into_iter()
        .any(density));
    let viscous = |(viscosity, viscosity_input)| {
        FluidSettings {
            viscosity,
            viscosity_input,
            ..d
        }
        .check()
        .is_ok()
    };
    assert!([(-0.1, 10.0), (0.0, 0.0), (0.5, -0.5), (10.0, -10.0)]
        .into_iter()
        .all(viscous));
    assert!(![
        (-0.11, 0.1),
        (10.1, 0.1),
        (0.0, -0.01),
        (0.5, -0.6),
        (0.0, 10.1),
        (f32::NAN, 0.1),
        (0.0, f32::NAN),
    ]
    .into_iter()
    .any(viscous));
    // The others may be negative, and only have to be numbers.
    let rest = |n| {
        FluidSettings {
            damping: n,
            friction: n,
            torque: n,
            ball_damping: n,
            current: [n; 3],
            ..d
        }
        .check()
        .is_ok()
    };
    assert!(rest(-10.0) && rest(10.0) && !rest(f32::NAN) && !rest(f32::NEG_INFINITY));
}

/// The solver's start on Windows (dev branch).
const SOLVER: &str = "0F 57 C0 49 8B E9 0F 2F 41 2C 4D 8B F0 48 8B FA 48 8B D9 0F 83 2A 02 00 00 \
    48 89 74 24 60 33 F6 48 89 71 6C 48 89 B1 80 00 00 00 89 B1 88 00 00 00 48 89 B1 90 00 00 00 \
    89 B1 98 00 00 00";

#[test]
pub(crate) fn only_a_field_compared_with_zero_is_the_density_check() {
    let check = |sig: &str| {
        let code: Vec<u8> = parse_sig(sig).into_iter().flatten().collect();
        density_check(&decode_bytes(&code, 0x1000))
    };
    assert_eq!(check(SOLVER), Some(0x1013));
    // `movaps xmm0, xmm1` before the comparison, another jump, and a function that clears nothing.
    assert_eq!(check(&SOLVER.replace("49 8B E9", "0F 28 C1")), None);
    assert_eq!(check(&SOLVER.replace("0F 83", "0F 82")), None);
    assert_eq!(check(&SOLVER[..75]), None);
}

#[test]
pub(crate) fn the_density_patch_changes_one_byte_of_every_vphysics() {
    for name in ["VPHYSICS_DLL_X64", "VPHYSICS_SO_X64", "VPHYSICS_SO_X86_64"] {
        let Some(d) = std::env::var(name)
            .ok()
            .and_then(|path| std::fs::read(path).ok())
        else {
            eprintln!("{name} not set; skipping");
            continue;
        };
        unsafe {
            let (base, size) = if name.contains("DLL") {
                let pe = parse_pe(&d);
                (map_image_exec(&d, &pe), pe.size_of_image)
            } else {
                map_elf_sized(&d)
            };
            let code = std::slice::from_raw_parts(base, size);
            let before = code.to_vec();
            let patch = find_density_patch(base).expect(name);
            patch.write(true).unwrap();
            let changed: Vec<_> = (0..size).filter(|&i| code[i] != before[i]).collect();
            let [at] = changed[..] else {
                panic!("{name}: {changed:x?}");
            };
            assert_eq!((code[at - 1], before[at], code[at]), (0x0F, 0x83, 0x84));
            patch.write(false).unwrap();
            assert!(code == before, "{name}");
        }
    }
}
