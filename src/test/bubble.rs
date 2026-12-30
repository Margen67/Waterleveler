// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use std::sync::atomic::Ordering;

#[test]
pub(crate) fn bubble_trail_signature_is_unique_in_server_dll() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pat = parse_sig(BUBBLE_TRAIL_SIG);
    let pe = parse_pe(&d);
    let (_, text_rva, _, text_raw, text_size, _) =
        pe.sections.iter().find(|s| s.0 == ".text").unwrap().clone();
    let hits = find_all(&d[text_raw..text_raw + text_size], &pat);
    assert_eq!(hits.len(), 1, "must match exactly once");
    println!("UTIL_BubbleTrail at server.dll+{:#x}", text_rva + hits[0]);
}

/// Water in the box from the origin to (128, 128, 128), and past x = 500 up to x = 600.
fn two_pools(p: [f32; 3]) -> bool {
    let side = |v: f32| (0.0..=128.0).contains(&v);
    (side(p[0]) || (500.0..=600.0).contains(&p[0])) && side(p[1]) && side(p[2])
}

#[test]
pub(crate) fn bubble_trail_clip_math() {
    let clip = |from, d| clip_bubble_trail_by(two_pools, from, d);
    // Fully in water, never in it, or no length: unchanged.
    assert_eq!(clip([10.0; 3], [90.0, 90.0, 90.0]), BubbleClip::Keep);
    assert_eq!(clip([900.0; 3], [100.0, 100.0, 100.0]), BubbleClip::Keep);
    assert_eq!(clip([5.0; 3], [0.0; 3]), BubbleClip::Keep);

    // Out through a side: cut where the first stretch of water ends.
    let BubbleClip::Clipped(a, b, frac) = clip([64.0, 64.0, 64.0], [1000.0, 0.0, 0.0]) else {
        panic!("expected a clip");
    };
    assert_eq!(a, [64.0, 64.0, 64.0]);
    assert!((127.9..=128.0).contains(&b[0]), "{b:?}");
    assert!((frac - 0.064).abs() < 1e-3, "{frac}");

    // From outside through the water: cut at both surfaces.
    let BubbleClip::Clipped(a, b, _) = clip([-100.0, 64.0, 64.0], [400.0, 0.0, 0.0]) else {
        panic!("expected a clip");
    };
    assert!((0.0..=0.1).contains(&a[0]) && (127.9..=128.0).contains(&b[0]));

    // Less than a unit in water: nothing to draw.
    assert_eq!(
        clip([127.9, 64.0, 64.0], [872.1, 0.0, 0.0]),
        BubbleClip::Skip
    );
}

/// A fake `IEngineTrace` whose water is `two_pools`.
pub(crate) fn fake_engine_trace() -> usize {
    unsafe extern "C" fn contents(_: *mut c_void, point: *const f32, _: *mut *mut c_void) -> c_int {
        let point = unsafe { point.cast::<[f32; 3]>().read() };
        if two_pools(point) {
            0x20
        } else {
            0
        }
    }
    // Leaked: a C++ object is a pointer to its table of functions.
    let vtable: &[*const (); 1] = Box::leak(Box::new([contents as *const ()]));
    std::ptr::from_ref(Box::leak(Box::new(vtable.as_ptr()))) as usize
}

pub(crate) type BubbleCall = ([f32; 3], [f32; 3], i32);

pub(crate) static BUBBLE_CALLS: Mutex<Vec<BubbleCall>> = Mutex::new(Vec::new());

pub(crate) unsafe extern "win64" fn fake_bubble_trail(
    from: *const f32,
    to: *const f32,
    count: c_int,
) {
    unsafe {
        BUBBLE_CALLS.lock().unwrap().push((
            [*from, *from.add(1), *from.add(2)],
            [*to, *to.add(1), *to.add(2)],
            count,
        ));
    }
}

#[test]
pub(crate) fn bubble_hook_clips_count_and_releases_the_lock() {
    let _g = TEST_LOCK.lock_unpoisoned();
    unsafe {
        BUBBLE_TRAMPOLINE.store(fake_bubble_trail as *const () as usize, Ordering::SeqCst);
        BUBBLE_CALLS.lock().unwrap().clear();
        let clips = BUBBLE_CLIPS.load(Ordering::Relaxed);
        ENGINE_TRACE.store(fake_engine_trace(), Ordering::SeqCst);

        let from = [64.0f32, 64.0, 64.0];
        let to = [1064.0f32, 64.0, 64.0];
        hook_bubble_trail(from.as_ptr(), to.as_ptr(), 125);
        {
            let calls = BUBBLE_CALLS.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert!((127.9..=128.0).contains(&calls[0].1[0]));
            assert_eq!(calls[0].2, 8, "ceil(125 * 0.064)");
            drop(calls);
        }
        assert_eq!(BUBBLE_CLIPS.load(Ordering::Relaxed), clips + 1);

        // Unrelated trail: passed through untouched.
        BUBBLE_TRAMPOLINE.store(fake_bubble_trail as *const () as usize, Ordering::SeqCst);
        BUBBLE_CALLS.lock().unwrap().clear();
        let a = [700.0f32, 0.0, 0.0];
        let b = [900.0f32, 0.0, 0.0];
        hook_bubble_trail(a.as_ptr(), b.as_ptr(), 50);
        assert_eq!(BUBBLE_CALLS.lock().unwrap()[0], (a, b, 50));

        // Skip: grazing trail makes no call at all.
        BUBBLE_CALLS.lock().unwrap().clear();
        let g = [127.9f32, 64.0, 64.0];
        hook_bubble_trail(g.as_ptr(), to.as_ptr(), 50);
        assert!(BUBBLE_CALLS.lock().unwrap().is_empty());

        ENGINE_TRACE.store(0, Ordering::SeqCst);
    }
}

#[test]
pub(crate) fn read_vec3_needs_no_alignment() {
    let mut buf = [0u8; 16];
    for (i, v) in [1.5f32, -2.5, 3.5].into_iter().enumerate() {
        buf[1 + i * 4..5 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let v = unsafe { read_vec3(buf.as_ptr().add(1).cast::<f32>()) };
    assert_eq!(v, [1.5, -2.5, 3.5]);
}
