// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::bubble::fake_engine_trace;
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The fleck patch: the signature is `CreateWaterEffects`' water level check, and its last two
/// bytes are the `jae` that skips the early return (`mov byte ptr [rcx+disp32], 1; ... ret`).
#[test]
pub(crate) fn fleck_signature_matches_once_and_ends_in_the_jae() {
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let (_, _, _, text_raw, text_size, _) =
        pe.sections.iter().find(|s| s.0 == ".text").unwrap().clone();
    let text = &d[text_raw..text_raw + text_size];
    let (sig, len) = FLECK_SIGS[0];
    let at = find_all(text, &parse_sig(sig));
    assert_eq!(at.len(), 1);
    let jae = at[0] + sig.split_whitespace().count() - len;
    assert_eq!(text[jae], 0x73);
    // It jumps over `mov byte ptr [rcx+disp32], 1` (7 bytes) and `add rsp, imm32; pop rdi; ret`.
    let skip = usize::from(text[jae + 1]);
    assert_eq!(&text[jae + 2..jae + 4], [0xC6, 0x81]);
    assert_eq!(text[jae + 2 + skip - 1], 0xC3, "ends in ret");
}

/// Both functions can be hooked, and are whole again afterwards.
pub(crate) unsafe fn detours_round_trip(targets: [*const u8; 2]) {
    unsafe {
        let slot = AtomicUsize::new(0);
        for at in targets {
            let before = std::slice::from_raw_parts(at, 32).to_vec();
            let detour =
                install_detour(at.cast_mut(), hook_add_particle as *const (), &slot).unwrap();
            drop(detour);
            assert_eq!(std::slice::from_raw_parts(at, 32), &before[..]);
        }
    }
}

/// The enhanced flecks: `AddParticle` is found through `CreateWaterEffects`' call to it.
#[test]
pub(crate) fn fleck_spawn_call_is_found_in_client_dll() {
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    unsafe {
        let base = map_image_exec(&d, &pe);
        let check = scan_sig(base, FLECK_SIGS[0].0).expect("the check");
        let start = function_start(check).expect("the function");
        assert_eq!(start, check.cast_const());
        let add = add_particle_of(start).expect("the call");
        // `push rbx; sub rsp, 0x20; add rcx, 0x10`
        assert_eq!(
            std::slice::from_raw_parts(add, 10),
            [0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x83, 0xC1, 0x10]
        );
        detours_round_trip([start, add]);
    }
}

/// The hook drops a speck only while one is being spawned out of water.
#[test]
pub(crate) fn fleck_filter_keeps_specks_in_water() {
    unsafe extern "C" fn add(
        _: *mut c_void,
        _: u32,
        _: *const c_void,
        _: *const f32,
    ) -> *mut c_void {
        std::ptr::without_provenance_mut(1)
    }
    let _g = TEST_LOCK.lock_unpoisoned();
    PARTICLE_TRAMPOLINE.store(add as *const () as usize, Ordering::SeqCst);
    ENGINE_TRACE.store(fake_engine_trace(), Ordering::SeqCst);
    ENHANCED.store(true, Ordering::SeqCst);
    let spawn = |x: f32| unsafe {
        let point = [x, 64.0, 64.0];
        !hook_add_particle(std::ptr::null_mut(), 0x50, std::ptr::null(), point.as_ptr()).is_null()
    };
    SPAWNING.set(true);
    assert!(spawn(64.0));
    assert!(!spawn(300.0));
    SPAWNING.set(false);
    assert!(spawn(300.0), "other particles are left alone");
    ENHANCED.store(false, Ordering::SeqCst);
    ENGINE_TRACE.store(0, Ordering::SeqCst);
}

#[test]
pub(crate) fn signature_matcher_handles_wildcards() {
    let pat = parse_sig("01 ?? 03");
    assert_eq!(find_all(&[9, 1, 7, 3, 1, 8, 3, 1], &pat), vec![1, 4]);
    assert_eq!(find_all(&[1, 2], &pat), Vec::<usize>::new());
}

/// RVA of the one place SIG matches in the file's executable sections.
pub(crate) fn sig_rva(d: &[u8], pe: &Pe) -> usize {
    let pat = parse_sig(SIG);
    let mut total = Vec::new();
    for (_, rva, _, raw, rawsz, chars) in &pe.sections {
        if chars & 0x2000_0000 != 0 {
            for off in find_all(&d[*raw..*raw + *rawsz], &pat) {
                total.push(rva + off);
            }
        }
    }
    assert_eq!(
        total.len(),
        1,
        "SetWaterLevel signature must match exactly once: {total:x?}"
    );
    total[0]
}

#[test]
pub(crate) fn signature_is_unique_in_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let pat = parse_sig(SIG);
    let mut total = Vec::new();
    for (name, rva, _, raw, rawsz, chars) in &pe.sections {
        if chars & 0x2000_0000 != 0 {
            for off in find_all(&d[*raw..*raw + *rawsz], &pat) {
                total.push((name.clone(), rva + off));
            }
        }
    }
    assert_eq!(total.len(), 1, "{total:?}");
    assert_eq!(total[0].0, ".text");
}

#[test]
pub(crate) fn scan_image_finds_the_function() {
    let Some(d) = server_dll() else { return };
    let pe = parse_pe(&d);
    let img = map_image(&d, &pe);
    let found = unsafe { scan_image(img.as_ptr()) }.expect("scan failed");
    assert_eq!(found as usize - img.as_ptr() as usize, sig_rva(&d, &pe));
}

#[test]
pub(crate) fn every_hook_target_can_be_detoured_and_restored() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    unsafe {
        let base = map_image_exec(&d, &pe);
        let slot = AtomicUsize::new(0);
        let targets = [
            (
                "SetWaterLevel",
                scan_sig(base, SIG),
                hook_set_water_level as *const (),
            ),
            (
                "UTIL_BubbleTrail",
                scan_sig(base, BUBBLE_TRAIL_SIG),
                hook_bubble_trail as *const (),
            ),
            (
                "FluidEndTouch",
                scan_sig(base, FLUID_END_TOUCH_SIG),
                hook_fluid_end_touch as *const (),
            ),
        ];
        for (name, target, hook) in targets {
            let target = target.unwrap_or_else(|e| panic!("{name}: {e}"));
            let before = std::slice::from_raw_parts(target, 32).to_vec();
            let detour =
                install_detour(target, hook, &slot).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_ne!(slot.load(Ordering::SeqCst), 0, "{name}: trampoline");
            assert_ne!(
                std::slice::from_raw_parts(target, 5),
                &before[..5],
                "{name}"
            );
            drop(detour);
            assert_eq!(
                std::slice::from_raw_parts(target, 32),
                &before[..],
                "{name}"
            );
            slot.store(0, Ordering::SeqCst);
        }
    }
}

/// The straightforward matcher `find_all` replaced, as the reference.
fn find_all_naive(hay: &[u8], pat: &[Option<u8>]) -> Vec<usize> {
    if pat.is_empty() || hay.len() < pat.len() {
        return Vec::new();
    }
    (0..=hay.len() - pat.len())
        .filter(|&i| {
            pat.iter()
                .enumerate()
                .all(|(j, p)| p.is_none_or(|b| hay[i + j] == b))
        })
        .collect()
}

#[test]
pub(crate) fn find_all_agrees_with_the_naive_matcher() {
    // A tiny alphabet makes overlapping matches, matches at both ends and matches next to
    // wildcards common.
    let mut seed = 0x1234_5678_9ABC_DEF0u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize
    };
    for round in 0..4000 {
        let hay: Vec<u8> = (0..next() % 200).map(|_| (next() % 3) as u8).collect();
        let pat: Vec<Option<u8>> = (0..=next() % 8)
            .map(|_| (next() % 4 != 0).then(|| (next() % 3) as u8))
            .collect();
        assert_eq!(
            find_all(&hay, &pat),
            find_all_naive(&hay, &pat),
            "round {round}: {hay:?} / {pat:?}"
        );
    }
}

#[test]
pub(crate) fn find_all_agrees_with_the_naive_matcher_on_the_real_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let (_, _, _, text_raw, text_size, _) =
        pe.sections.iter().find(|s| s.0 == ".text").unwrap().clone();
    let text = &d[text_raw..text_raw + text_size];
    for sig in [
        SIG,
        BUBBLE_TRAIL_SIG,
        FLUID_END_TOUCH_SIG,
        "48 8B ?? ?? ?? FF 15",
        "?? ?? ?? ??",
        "00 00 00 00 00 00 00 00 00 00 00 00",
    ] {
        let pat = parse_sig(sig);
        assert_eq!(find_all(text, &pat), find_all_naive(text, &pat), "{sig}");
    }
}
