// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub(crate) static BUBBLE_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static BUBBLE_CLIPS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq)]
pub(crate) enum BubbleClip {
    /// Call the engine function unchanged.
    Keep,
    /// Nothing worth drawing: skip the call.
    Skip,
    /// Call it with these end points and the count scaled by the fraction.
    Clipped([f32; 3], [f32; 3], f32),
}

/// What to do with a bubble trail from `from` by `d` (`to - from`): keep its first stretch
/// through water.
pub(crate) fn clip_bubble_trail_by(
    water: impl Fn([f32; 3]) -> bool,
    from: [f32; 3],
    d: [f32; 3],
) -> BubbleClip {
    let len = d[2].mul_add(d[2], d[1].mul_add(d[1], d[0] * d[0])).sqrt();
    if !len.is_finite() || len <= 1e-3 {
        return BubbleClip::Keep;
    }
    let at = |t: f32| {
        [
            d[0].mul_add(t, from[0]),
            d[1].mul_add(t, from[1]),
            d[2].mul_add(t, from[2]),
        ]
    };
    // Steps of 16 units, longer on very long trails to bound the engine calls.
    let steps = (len / 16.0).ceil().min(1024.0) as u32;
    let t_of = |i: u32| i as f32 / steps as f32;
    // The surface between a point in water and one that is not, from the water's side.
    let surface = |mut wet: f32, mut dry: f32| {
        for _ in 0..10 {
            let mid = f32::midpoint(wet, dry);
            if water(at(mid)) {
                wet = mid;
            } else {
                dry = mid;
            }
        }
        wet
    };
    let Some(first) = (0..=steps).find(|&i| water(at(t_of(i)))) else {
        return BubbleClip::Keep; // no water found: the engine's own rules apply
    };
    let a = if first == 0 {
        0.0
    } else {
        surface(t_of(first), t_of(first - 1))
    };
    let b = (first + 1..=steps)
        .find(|&i| !water(at(t_of(i))))
        .map_or(1.0, |i| surface(t_of(i - 1), t_of(i)));
    if a <= 0.0 && b >= 1.0 {
        BubbleClip::Keep
    } else if (b - a) * len < 1.0 {
        BubbleClip::Skip
    } else {
        BubbleClip::Clipped(at(a), at(b), b - a)
    }
}

/// A `Vector` the engine passes by pointer.
///
/// # Safety
/// `at` must be valid for reads of three floats.
pub(crate) const unsafe fn read_vec3(at: *const f32) -> [f32; 3] {
    unsafe { at.cast::<[f32; 3]>().read_unaligned() }
}

engine_abi_item! {
/// Replacement for `UTIL_BubbleTrail` (the engine's calling convention).
pub(crate) unsafe fn hook_bubble_trail(
    from: *const f32,
    to: *const f32,
    count: c_int,
) {
    unsafe {
        let original: engine_fn!((*const f32, *const f32, c_int)) =
            std::mem::transmute(BUBBLE_TRAMPOLINE.load(Ordering::Relaxed));
        let mut action = BubbleClip::Keep;
        if !from.is_null() && !to.is_null() {
            let f = read_vec3(from);
            let t = read_vec3(to);
            let d = [t[0] - f[0], t[1] - f[1], t[2] - f[2]];
            if let Some(water) = water_test() {
                action = clip_bubble_trail_by(water, f, d);
            }
        }
        // A shot's bubbles are not predicted, so its shooter has to be sent them.
        let original = |from, to, count| {
            if SHOOTER.load(Ordering::Relaxed) == 0 {
                original(from, to, count);
            } else {
                unsuppressed(|| original(from, to, count));
            }
        };
        match action {
            BubbleClip::Keep => original(from, to, count),
            BubbleClip::Skip => {
                bump(&BUBBLE_CLIPS);
            }
            BubbleClip::Clipped(a, b, frac) => {
                bump(&BUBBLE_CLIPS);
                let n = if count > 0 {
                    ((count as f32 * frac).ceil() as c_int).max(1)
                } else {
                    count
                };
                original(a.as_ptr(), b.as_ptr(), n);
            }
        }
    }
}
}
