// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
pub(crate) fn gate_code_replaces_exactly_the_check() {
    // Windows: short and near `jne`.
    assert_eq!(windows_gate_code(0x75, 0).len(), 22);
    let code = windows_gate_code(0x0F, 0x1122_3344_5566_7788);
    assert_eq!(code.len(), 26);
    assert_eq!(
        code[..10],
        [0x48, 0xA1, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]
    );
    assert!(code[10..].iter().all(|&b| b == 0x90));
}

#[cfg(target_os = "linux")]
#[test]
pub(crate) fn linux_gate_code_jumps_past_the_call() {
    // Linux: the 20 matched bytes, ending in a jump 9 bytes past the old `je` target.
    let code = linux_gate_code(-0x212B, 0);
    assert_eq!(code.len(), 20);
    assert_eq!(code[15], 0xE9);
    assert_eq!(
        i32::from_le_bytes(code[16..].try_into().unwrap()),
        -0x212B + 9
    );
}

/// The patched x86-64 function, run for real: the shooter's water level decides.
#[cfg(target_os = "linux")]
#[test]
pub(crate) fn linux_gate_function_tests_the_shooter() {
    let Some(d) = BUILDS[1].server() else {
        eprintln!("SERVER_SO_X86_64 not set; skipping");
        return;
    };
    unsafe {
        let base = map_elf(&d);
        let shooter: Box<AtomicUsize> = Box::default();
        let gates = linux_gates(base, shooter.as_ptr() as usize).expect("the check");
        assert_eq!(gates.len(), 1);
        gates[0].write(true).unwrap();
        let at = scan_sig_all(base, "48 A1 ?? ?? ?? ?? ?? ?? ?? ?? 55 48 89 E5 90 90").unwrap();
        assert_eq!(at.len(), 1);
        let bubbles: extern "sysv64" fn() -> bool = std::mem::transmute(at[0]);
        assert!(!bubbles(), "nobody is shooting");
        // `cmp byte ptr [rax+disp32], 3`, after `test rax, rax; je`
        let level = at[0].add(37 + 5 + 2).cast::<u32>().read_unaligned() as usize;
        let mut entity = vec![0u8; level + 1];
        shooter.store(entity.as_ptr() as usize, Ordering::SeqCst);
        assert!(!bubbles(), "a dry shooter");
        entity.as_mut_ptr().add(level).write_volatile(3);
        assert!(bubbles(), "a submerged shooter");
    }
}

/// The patch goes in and comes out, and the hooked functions can be detoured and restored.
unsafe fn patches_round_trip(gates: &[CodePatch], hook: *mut u8) {
    unsafe {
        for gate in gates {
            gate.write(true).unwrap();
            gate.write(false).unwrap();
        }
        let slot = AtomicUsize::new(0);
        let before = std::slice::from_raw_parts(hook, 32).to_vec();
        let detour = install_detour(hook, hook_fire_bullets as *const (), &slot).unwrap();
        assert_ne!(slot.load(Ordering::SeqCst), 0);
        assert_ne!(std::slice::from_raw_parts(hook, 5), &before[..5]);
        drop(detour);
        assert_eq!(std::slice::from_raw_parts(hook, 32), &before[..]);
    }
}

#[test]
pub(crate) fn effect_patches_fit_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    unsafe {
        let base = map_image_exec(&d, &pe);
        let gates = windows_gates(base, 0x1234).expect("both checks");
        let fire = scan_sig(base, FIRE_BULLETS_SIG).expect("FireBullets");
        let dispatch = scan_sig(base, DISPATCH_EFFECT_SIG).expect("DispatchEffect");
        assert!(te_from(dispatch, DISPATCH_EFFECT_SIG).unwrap() > base as usize);
        patches_round_trip(&gates, fire);
    }
}

#[cfg(target_os = "linux")]
#[test]
pub(crate) fn effect_patches_fit_every_server_so() {
    use linux_sigs as l;
    for build in &BUILDS {
        let Some(d) = build.server() else {
            eprintln!("{}: file not set; skipping", build.name);
            continue;
        };
        unsafe {
            let base = map_elf(&d);
            let gates = linux_gates(base, 0x1234).expect(build.name);
            let fire = scan_sig(base, l::FIRE_BULLETS_SIG).expect(build.name);
            let dispatch = scan_sig(base, l::DISPATCH_EFFECT_SIG).expect(build.name);
            assert!(te_from(dispatch, l::DISPATCH_EFFECT_SIG).unwrap() > base as usize);
            patches_round_trip(&gates, fire);
        }
    }
}

#[test]
pub(crate) fn prediction_filtering_is_off_only_while_sending() {
    let _g = TEST_LOCK.lock_unpoisoned();
    let mut system = [0i32; 8];
    let te: *mut i32 = system.as_mut_ptr();
    TE.store(std::ptr::from_ref(&te) as usize, Ordering::SeqCst);
    let pushed = unsafe { te.add(0x18 / 4) };
    unsafe {
        let mut seen = 0;
        unsuppressed(|| seen = pushed.read());
        assert_eq!((seen, pushed.read()), (1, 0));
    }
    TE.store(0, Ordering::SeqCst);
}
