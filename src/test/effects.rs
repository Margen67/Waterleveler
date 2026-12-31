// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The check, run for real once patched: the shooter's water level decides, whatever
/// `maxClients` is. Both Linux branches have it as a function of its own.
#[test]
pub(crate) fn the_patched_check_tests_the_shooter() {
    for build in &BUILDS[..2] {
        let Some(d) = build.server() else {
            eprintln!("{}: file not set; skipping", build.name);
            continue;
        };
        unsafe {
            let base = map_elf(&d);
            let shooter: Box<AtomicUsize> = Box::default();
            let (gates, found) = find_gates(base, shooter.as_ptr() as usize).expect(build.name);
            let check = found
                .iter()
                .map(|g| (g, function_start(base, g.jump as *const u8).unwrap()))
                .find(|(g, start)| g.jump - *start as usize <= 0x20)
                .expect("the function");
            // `lea rax, [gpGlobals]` or `mov rax, [&gpGlobals in the GOT]`; 16 players
            let mut globals = [0u32; 16];
            globals[0x1c / 4] = 16;
            let globals = globals.as_ptr();
            let load = &decode_at(check.1, 7)[0];
            let slot = load.ip_rel_memory_address() as *mut usize;
            if load.code() == iced_x86::Code::Lea_r64_m {
                slot.write(globals as usize);
            } else {
                slot.write(&raw const globals as usize);
            }
            let bubbles: extern "sysv64" fn() -> bool = std::mem::transmute(check.1);
            let mut entity = vec![0u8; check.0.water_level + 1];
            shooter.store(entity.as_ptr() as usize, Ordering::SeqCst);
            entity
                .as_mut_ptr()
                .add(check.0.water_level)
                .write_volatile(3);
            assert!(!bubbles(), "{}: more than one player", build.name);
            for patch in &gates.patches {
                patch.write(true).unwrap();
            }
            assert!(bubbles(), "{}: a submerged shooter", build.name);
            entity
                .as_mut_ptr()
                .add(check.0.water_level)
                .write_volatile(2);
            assert!(!bubbles(), "{}: a wading shooter", build.name);
            shooter.store(0, Ordering::SeqCst);
            assert!(!bubbles(), "{}: nobody is shooting", build.name);
        }
    }
}

/// The patches go in and come out, and `FireBullets` can be detoured and restored.
unsafe fn effects_round_trip(base: *mut u8, regions: usize, fire_sig: &str) {
    unsafe {
        let (gates, found) = find_gates(base, 0x1234).expect("the checks");
        assert_eq!(gates.patches.len(), 2 * found.len());
        assert_eq!(found.len(), regions);
        let fire = find_fire_bullets(base, fire_sig).expect("FireBullets");
        if found.len() > 1 {
            let inlined = |g: &BubbleGate| function_start(base, g.jump as *const u8) == Ok(fire);
            assert_eq!(found.iter().filter(|g| inlined(g)).count(), 1);
        }
        for gate in &found {
            let code = std::slice::from_raw_parts(gate.jump as *const u8, 64);
            let before = code.to_vec();
            for patch in &gates.patches {
                patch.write(true).unwrap();
            }
            assert_ne!(code, before);
            for patch in &gates.patches {
                patch.write(false).unwrap();
            }
            assert_eq!(code, before);
        }
        let slot = AtomicUsize::new(0);
        let before = std::slice::from_raw_parts(fire, 32).to_vec();
        let detour = install_detour(fire, hook_fire_bullets as *const (), &slot).unwrap();
        assert_ne!(slot.load(Ordering::SeqCst), 0);
        assert_ne!(std::slice::from_raw_parts(fire, 5), &before[..5]);
        drop(detour);
        assert_eq!(std::slice::from_raw_parts(fire, 32), &before[..]);
    }
}

#[test]
pub(crate) fn effect_patches_fit_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    unsafe { effects_round_trip(map_image_exec(&d, &parse_pe(&d)), 2, FIRE_BULLETS_SIG) };
}

#[test]
pub(crate) fn effect_patches_fit_every_server_so() {
    // The dev branch has the function and two inlined copies, the x86-64 one only the function.
    for (build, checks) in BUILDS.iter().zip([3, 1, 1]) {
        let Some(d) = build.server() else {
            eprintln!("{}: file not set; skipping", build.name);
            continue;
        };
        unsafe { effects_round_trip(map_elf(&d), checks, linux_sigs::FIRE_BULLETS_SIG) };
    }
}

#[test]
pub(crate) fn prediction_filtering_is_off_only_while_sending() {
    let _g = TEST_LOCK.lock_unpoisoned();
    let mut system = [0i32; 8];
    let te: *mut i32 = system.as_mut_ptr();
    TE.store(te as usize, Ordering::SeqCst);
    let pushed = unsafe { te.add(0x18 / 4) };
    unsafe {
        let mut seen = 0;
        unsuppressed(|| seen = pushed.read());
        assert_eq!((seen, pushed.read()), (1, 0));
    }
    TE.store(0, Ordering::SeqCst);
}
