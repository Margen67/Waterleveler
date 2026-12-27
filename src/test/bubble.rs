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

#[test]
pub(crate) fn bubble_trail_clip_math() {
    let v = [water(1, [0.0; 3], [128.0; 3])];
    // Fully inside, or nowhere near: unchanged.
    assert_eq!(
        clip_bubble_trail_by(&v, [10.0; 3], [90.0, 90.0, 90.0]),
        BubbleClip::Keep
    );
    assert_eq!(
        clip_bubble_trail_by(&v, [500.0; 3], [100.0, 100.0, 100.0]),
        BubbleClip::Keep
    );
    assert_eq!(
        clip_bubble_trail_by(&v, [5.0, 5.0, 5.0], [0.0, 0.0, 0.0]),
        BubbleClip::Keep
    );

    // Out through a side wall: 64 inside, 1000 units of flight.
    let BubbleClip::Clipped(a, b, frac) =
        clip_bubble_trail_by(&v, [64.0, 64.0, 64.0], [1000.0, 0.0, 0.0])
    else {
        panic!("expected a clip");
    };
    assert_eq!(a, [64.0, 64.0, 64.0]);
    assert!(
        (b[0] - 127.5).abs() < 1e-3,
        "{b:?}: exit point nudged 0.5 inside"
    );
    assert!((frac - 63.5 / 1000.0).abs() < 1e-5, "{frac}");

    // From outside through the box: clipped at both walls.
    let BubbleClip::Clipped(a, b, frac) =
        clip_bubble_trail_by(&v, [-100.0, 64.0, 64.0], [400.0, 0.0, 0.0])
    else {
        panic!("expected a clip");
    };
    assert!((a[0] - 0.5).abs() < 1e-3 && (b[0] - 127.5).abs() < 1e-3);
    assert!((frac - 127.0 / 400.0).abs() < 1e-5);

    // Grazing the wall leaves less than the nudge: nothing to draw.
    assert_eq!(
        clip_bubble_trail_by(&v, [127.9, 64.0, 64.0], [872.1, 0.0, 0.0]),
        BubbleClip::Skip
    );

    // Two volumes: the one the trail starts in wins.
    let two = [
        water(1, [200.0, 0.0, 0.0], [328.0, 128.0, 128.0]),
        water(2, [0.0; 3], [128.0; 3]),
    ];
    let BubbleClip::Clipped(_, b, _) =
        clip_bubble_trail_by(&two, [64.0, 64.0, 64.0], [936.0, 0.0, 0.0])
    else {
        panic!("expected a clip");
    };
    assert!((b[0] - 127.5).abs() < 1e-3);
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
        volumes().clear();
        volumes().push(water(1, [0.0; 3], [128.0; 3]));

        let from = [64.0f32, 64.0, 64.0];
        let to = [1064.0f32, 64.0, 64.0];
        hook_bubble_trail(from.as_ptr(), to.as_ptr(), 125);
        {
            let calls = BUBBLE_CALLS.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert!((calls[0].1[0] - 127.5).abs() < 1e-3);
            assert_eq!(calls[0].2, 8, "ceil(125 * 0.0635)");
            drop(calls);
        }
        assert_eq!(BUBBLE_CLIPS.load(Ordering::Relaxed), clips + 1);

        // Inside the volume the original must be able to take the writers' lock, which
        // edits hold. (The fake just proves the lock is free at call time.)
        unsafe extern "win64" fn lock_probe(_: *const f32, _: *const f32, _: c_int) {
            assert!(
                VOLUMES.try_lock().is_ok(),
                "the volumes are locked across the original call"
            );
        }
        BUBBLE_TRAMPOLINE.store(lock_probe as *const () as usize, Ordering::SeqCst);
        hook_bubble_trail(from.as_ptr(), to.as_ptr(), 125);

        // Unrelated trail: passed through untouched.
        BUBBLE_TRAMPOLINE.store(fake_bubble_trail as *const () as usize, Ordering::SeqCst);
        BUBBLE_CALLS.lock().unwrap().clear();
        let a = [500.0f32, 0.0, 0.0];
        let b = [900.0f32, 0.0, 0.0];
        hook_bubble_trail(a.as_ptr(), b.as_ptr(), 50);
        assert_eq!(BUBBLE_CALLS.lock().unwrap()[0], (a, b, 50));

        // Skip: grazing trail makes no call at all.
        BUBBLE_CALLS.lock().unwrap().clear();
        let g = [127.9f32, 64.0, 64.0];
        hook_bubble_trail(g.as_ptr(), to.as_ptr(), 50);
        assert!(BUBBLE_CALLS.lock().unwrap().is_empty());

        volumes().clear();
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
