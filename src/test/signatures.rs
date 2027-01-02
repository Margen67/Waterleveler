// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::bubble::fake_engine_trace;
use super::hull::hull_volume;
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Both fleck patches fit the client module at `base` and leave no trace; `add_particle` is how the
/// function that spawns a speck starts.
pub(crate) unsafe fn fleck_patches_round_trip(base: *const u8, sig: &str, add_particle: &[u8]) {
    unsafe {
        let (check, off) = find_fleck_patch(base, sig).expect("the check");
        let (call, add) = add_particle_of(check).expect("the call");
        assert_eq!(
            std::slice::from_raw_parts(add, add_particle.len()),
            add_particle
        );
        let code = std::slice::from_raw_parts(check, 0x500);
        let before = code.to_vec();
        let (enhanced, _jump) = redirect_specks(check).expect("the redirected call");
        assert_eq!(ADD_PARTICLE.load(Ordering::SeqCst), add as usize);
        off.write(true).unwrap();
        // A conditional jump became a fall through or an unconditional jump, two bytes in both.
        let changed = (0..code.len()).filter(|&i| code[i] != before[i]).count();
        assert_eq!(changed, 2);
        off.write(false).unwrap();
        enhanced.write(true).unwrap();
        // The call goes to `jmp [rip+0]` with our function's address, and nothing else changes.
        let to = call
            .add(5)
            .offset(call.add(1).cast::<i32>().read_unaligned() as isize);
        assert_eq!(std::slice::from_raw_parts(to, 6), [0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(
            to.add(6).cast::<usize>().read_unaligned(),
            spawn_speck as *const () as usize
        );
        let at = call as usize - check as usize;
        assert_eq!(
            (&code[..=at], &code[at + 5..]),
            (&before[..=at], &before[at + 5..])
        );
        enhanced.write(false).unwrap();
        assert_eq!(code, before);
    }
}

#[test]
pub(crate) fn fleck_patches_go_in_and_out_of_client_dll() {
    let _g = TEST_LOCK.lock_unpoisoned();
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    // `push rbx; sub rsp, 0x20; add rcx, 0x10`
    let add = [0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x83, 0xC1, 0x10];
    unsafe { fleck_patches_round_trip(map_image_exec(&d, &parse_pe(&d)), FLECK_SIG, &add) };
}

/// Every switch between the three modes, and the modes that cannot be had.
#[test]
pub(crate) fn fleck_modes_switch_and_fall_back_to_the_games_own() {
    let _g = TEST_LOCK.lock_unpoisoned();
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    unsafe {
        assert!(set_flecks(Flecks::Enhanced).is_err(), "nothing installed");
        let base = map_image_exec(&d, &parse_pe(&d));
        let (check, _) = find_fleck_patch(base, FLECK_SIG).unwrap();
        install_fleck_patch(base).unwrap();
        let code = std::slice::from_raw_parts(check, 0x500);
        let own = code.to_vec();
        set_flecks(Flecks::Off).unwrap();
        // Without the engine's traces there is no enhanced mode: the specks are the game's own.
        ENGINE_TRACE.store(0, Ordering::SeqCst);
        assert!(set_flecks(Flecks::Enhanced).is_err());
        assert_eq!(code, own);
        ENGINE_TRACE.store(fake_engine_trace(), Ordering::SeqCst);
        let modes = [Flecks::Off, Flecks::On, Flecks::Enhanced];
        let [off, _, enhanced] = modes.map(|mode| {
            set_flecks(mode).unwrap();
            code.to_vec()
        });
        assert!(off != own && enhanced != own && off != enhanced);
        for from in modes {
            for (to, bytes) in modes.iter().zip([&off, &own, &enhanced]) {
                set_flecks(from).unwrap();
                set_flecks(*to).unwrap();
                assert_eq!(code, bytes, "{from:?} to {to:?}");
            }
        }
        remove_fleck_patch();
        assert_eq!(code, own);
        ENGINE_TRACE.store(0, Ordering::SeqCst);
    }
}

/// A speck is only made in water.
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
    ADD_PARTICLE.store(add as *const () as usize, Ordering::SeqCst);
    ENGINE_TRACE.store(fake_engine_trace(), Ordering::SeqCst);
    let spawn = |x: f32| unsafe {
        let point = [x, 64.0, 64.0];
        !spawn_speck(std::ptr::null_mut(), 0x50, std::ptr::null(), point.as_ptr()).is_null()
    };
    assert!(spawn(64.0));
    assert!(!spawn(300.0));
    ENGINE_TRACE.store(0, Ordering::SeqCst);
}

#[test]
pub(crate) fn signature_matcher_handles_wildcards() {
    let pat = parse_sig("01 ?? 03");
    assert_eq!(find_all(&[9, 1, 7, 3, 1, 8, 3, 1], &pat), vec![1, 4]);
    assert_eq!(find_all(&[1, 2], &pat), Vec::<usize>::new());
}

/// Matches inside a function lead to its start, on the real modules.
#[test]
pub(crate) fn hooked_functions_are_found_in_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let img = map_image(&d, &parse_pe(&d));
    let base = img.as_ptr();
    unsafe {
        let set = find_set_water_level(base).expect("SetWaterLevel");
        edict_lookup_is_in(&img, EDICT_LOOKUPS[0].0);
        // mov [rsp+8], rbx
        assert_eq!(
            std::slice::from_raw_parts(set, 5),
            [0x48, 0x89, 0x5C, 0x24, 8]
        );
        let (touch, flags, event) = find_fluid_end_touch(base).expect("FluidEndTouch");
        assert_eq!((flags, event), (0x198, 0x2e8 / 8));
        let bubble = scan_sig(base, BUBBLE_TRAIL_SIG).expect("UTIL_BubbleTrail");
        let start = find_fluid_start_touch(base, flags).expect("FluidStartTouch");
        assert!(find_fluid_start_touch(base, flags + 4).is_err());
        let collide = find_should_collide(base).expect("ShouldCollide");
        for f in [set, touch, start, bubble, collide] {
            assert_eq!(function_start(base, f), Ok(f));
            assert_eq!(function_start(base, f.add(16)), Ok(f));
        }
        // Padding between functions is in none.
        assert!(function_start(base, base).is_err());
    }
}

/// A second copy of the code makes the match ambiguous, and none makes it missing; neither is hooked.
#[test]
pub(crate) fn an_ambiguous_or_missing_function_is_refused() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let mut img = map_image(&d, &pe);
    unsafe {
        let base = img.as_ptr();
        let rva = |at: *mut u8| at as usize - base as usize;
        let set = rva(find_set_water_level(base).unwrap());
        let touch = rva(find_fluid_end_touch(base).unwrap().0);
        let copy = img[set..set + 0x60].to_vec();
        img[touch..touch + 0x60].copy_from_slice(&copy);
        assert!(find_set_water_level(img.as_ptr()).is_err());
        img[set..set + 0x60].fill(0xCC);
        img[touch..touch + 0x60].fill(0xCC);
        img[touch + 0x60..touch + 0x90].fill(0xCC);
        assert!(find_set_water_level(img.as_ptr()).is_err());
        assert!(find_fluid_end_touch(img.as_ptr()).is_err());
    }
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
                find_set_water_level(base),
                hook_set_water_level as *const (),
            ),
            (
                "UTIL_BubbleTrail",
                scan_sig(base, BUBBLE_TRAIL_SIG),
                hook_bubble_trail as *const (),
            ),
            (
                "FluidEndTouch",
                find_fluid_end_touch(base).map(|f| f.0),
                hook_fluid_end_touch as *const (),
            ),
            (
                "FluidStartTouch",
                find_fluid_start_touch(base, 0x198),
                hook_fluid_start_touch as *const (),
            ),
            (
                "ShouldCollide",
                find_should_collide(base),
                hook_should_collide as *const (),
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
        BUBBLE_TRAIL_SIG,
        FIRE_BULLETS_SIG,
        "48 8B ?? ?? ?? FF 15",
        "?? ?? ?? ??",
        "00 00 00 00 00 00 00 00 00 00 00 00",
    ] {
        let pat = parse_sig(sig);
        assert_eq!(find_all(text, &pat), find_all_naive(text, &pat), "{sig}");
    }
}

/// The calls of the client's function that `sig` finds, each followed by its use.
pub(crate) unsafe fn prune_calls_are_found(base: *const u8, sig: &str) {
    unsafe {
        let (calls, function) = prune_calls(base, sig).expect("the calls");
        assert_eq!(calls.len(), 2);
        for call in calls {
            let to = call
                .add(5)
                .offset(call.add(1).cast::<i32>().read_unaligned() as isize);
            assert_eq!(to as usize, function);
        }
    }
}

#[test]
pub(crate) fn prune_calls_are_found_in_client_dll() {
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    unsafe { prune_calls_are_found(map_image_exec(&d, &parse_pe(&d)), PRUNE_SIG) };
}

/// The call for the ring of a splash goes to the start of a function.
pub(crate) unsafe fn ripple_is_found(client: *const u8, sig: &str) {
    unsafe {
        let (call, function) = find_ripple(client, sig).expect("the ring");
        assert_eq!(*call, 0xE8);
        assert_eq!(function_start(client, function), Ok(function.cast_mut()));
    }
}

#[test]
pub(crate) fn the_ring_of_a_splash_is_found_in_client_dll() {
    let Some(d) = client_dll() else {
        eprintln!("CLIENT_DLL_X64 not set; skipping");
        return;
    };
    unsafe { ripple_is_found(map_image_exec(&d, &parse_pe(&d)), RIPPLE_SIG) };
}

/// Only the face that points up the most has the ring.
#[test]
pub(crate) fn sides_are_told_from_the_surface() {
    let mut volumes = VolumeList::new();
    volumes.extend([water(1, [0.0; 3], [100.0; 3])]);
    assert!(!volumes.is_side([50.0, 50.0, 100.03]));
    assert!(volumes.is_side([50.0, 100.03, 50.0]));
    assert!(volumes.is_side([-0.03, 50.0, 50.0]));
    assert!(volumes.is_side([50.0, 50.0, -0.03]));
    // Rounded to the inside, well inside, and not at a volume at all.
    assert!(volumes.is_side([0.03, 50.0, 50.0]));
    assert!(!volumes.is_side([50.0, 50.0, 0.4]));
    assert!(!volumes.is_side([50.0, 50.0, 101.0]));
    // Turned by 30 degrees.
    let (sin, cos) = 30f32.to_radians().sin_cos();
    let turn = |[x, y, z]: [f32; 3]| [cos.mul_add(x, -sin * z), y, sin.mul_add(x, cos * z)];
    let corners = (0..8)
        .map(|i| turn([0, 1, 2].map(|axis| if i >> axis & 1 == 0 { -50.0 } else { 50.0 })))
        .collect::<Vec<_>>();
    let mut volumes = VolumeList::new();
    volumes.extend([hull_volume(1, &corners)]);
    assert!(!volumes.is_side(turn([0.0, 0.0, 50.03])));
    for p in [
        [50.03, 0.0, 0.0],
        [-50.03, 0.0, 0.0],
        [0.0, 50.03, 0.0],
        [0.0, 0.0, -50.03],
    ] {
        assert!(volumes.is_side(turn(p)), "{p:?}");
        // As the server sends it: in steps of 1/8.
        for i in 0..50 {
            let along = i as f32 * 0.37;
            let at = p.map(|c| if c == 0.0 { along } else { c });
            let sent = turn(at).map(|c| (c * 8.0).trunc() / 8.0);
            assert!(volumes.is_side(sent), "{at:?} sent as {sent:?}");
        }
    }
}

/// A view's water is the volume the eye is in, else the closest one with a level surface, and only
/// volumes with materials count.
#[test]
pub(crate) fn a_view_gets_the_right_water() {
    let pool = |id, x: f32, top: f32, drawn: bool| {
        let mut v = water(id, [x, 0.0, 0.0], [x + 100.0, 100.0, top]);
        v.materials = drawn.then_some([1, 2]);
        v
    };
    let mut volumes = VolumeList::new();
    volumes.extend([
        pool(1, 0.0, 50.0, true),
        pool(2, 200.0, 80.0, true),
        pool(3, 400.0, 50.0, false),
        // Two pieces that are not equally high have no one surface.
        pool(4, 600.0, 50.0, true),
        pool(4, 700.0, 60.0, true),
    ]);
    let seen_in = |volumes: &VolumeList, eye| {
        water_for(volumes, eye, false).map(|w| (w.volume.id, w.height, w.inside))
    };
    let seen = |eye| seen_in(&volumes, eye);
    assert_eq!(seen([50.0, 50.0, 20.0]), Some((1, 50.0, true)));
    assert_eq!(seen([50.0, 50.0, 90.0]), Some((1, 50.0, false)));
    assert_eq!(seen([250.0, 50.0, 90.0]), Some((2, 80.0, false)));
    // Beside a pool it is the closest one, also from below its surface.
    assert_eq!(seen([190.0, 50.0, 70.0]), Some((2, 80.0, false)));
    assert_eq!(seen([110.0, 50.0, 10.0]), Some((1, 50.0, false)));
    assert_eq!(seen([450.0, 50.0, 20.0]), None);
    // From inside, the higher of two pieces.
    assert_eq!(seen([650.0, 50.0, 20.0]), Some((4, 60.0, true)));
    assert_ne!(seen([650.0, 50.0, 90.0]).map(|v| v.0), Some(4));
    let any = water_for(&volumes, [650.0, 50.0, 90.0], true).expect("a volume");
    assert_eq!((any.volume.id, any.height, any.level), (4, 50.0, false));
    // Pieces are compared with the one that is closest, on both sides of it in the list.
    volumes.extend(
        [50.08f32, 50.0, 49.92].map(|top| pool(5, (top - 50.0).mul_add(1300.0, 2500.0), top, true)),
    );
    assert_eq!(
        seen_in(&volumes, [2550.0, 50.0, 90.0]),
        Some((5, 50.0, false))
    );
    assert_eq!(
        seen_in(&volumes, [2400.0, 50.0, 90.0]),
        Some((5, 50.0, false))
    );
    // Nothing but this sees the tool's preview; a switched-off volume is not seen here either.
    volumes.set_active(1, false);
    assert_ne!(seen_in(&volumes, [50.0, 50.0, 20.0]).map(|v| v.0), Some(1));
    let count = volumes.len();
    volumes.preview = vec![pool(6, 0.0, 50.0, true)];
    assert_eq!(seen_in(&volumes, [50.0, 50.0, 20.0]), Some((6, 50.0, true)));
    assert!(!volumes.contains([50.0, 50.0, 20.0]) && volumes.len() == count);
    assert_eq!(volumes.remove(6), Some(false));
    assert_eq!(volumes.preview.len(), 0);
}
