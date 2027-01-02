// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Splashes are for the surface of a volume only. A map's water has no other side one could hit, so the
//! game does not look: a crowbar splashes on any side, and a bullet on any that is less than about 72
//! degrees from level. Both send their effect with one function, `DispatchEffect(name, data)`.

use crate::*;
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};

/// `CBaseEntity::HandleShotImpactingWater`, up to its call for the splash.
#[cfg(any(windows, test))]
pub(crate) const SPLASH_SIG: &str = "83 4C 24 ?? 01 48 8D 54 24 ?? 48 8D 0D ?? ?? ?? ?? E8";
#[cfg(not(any(windows, test)))]
pub(crate) const SPLASH_SIG: &str = linux_sigs::SPLASH_SIG;

/// The game's function, or the way to it past the detour.
pub(crate) static DISPATCH_EFFECT: AtomicUsize = AtomicUsize::new(0);

impl VolumeList {
    /// Whether what hit a volume at `p`, just outside of it, hit a side and not its surface: the face
    /// that points up the most.
    pub(crate) fn is_side(&self, p: [f32; 3]) -> bool {
        /// A trace stops 1/32 before a face.
        const NEAR: f32 = 0.1;
        let mut side = false;
        for v in &self.list {
            if (0..3).any(|i| p[i] < v.min[i] - NEAR || p[i] > v.max[i] + NEAR) {
                continue;
            }
            let (out, is_surface) = v.hull.as_ref().map_or_else(
                || {
                    let beside = (0..3)
                        .map(|i| {
                            (v.min[i] - p[i]).max(if i < 2 { p[i] - v.max[i] } else { f32::MIN })
                        })
                        .fold(f32::MIN, f32::max);
                    let above = p[2] - v.max[2];
                    (beside.max(above), above >= beside)
                },
                |hull| {
                    let (out, plane) = hull
                        .planes
                        .iter()
                        .map(|plane| (dot32(plane, p) - plane[3], plane))
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .expect("a hull has faces");
                    (
                        out,
                        dot32(plane, [hull.surface[0], hull.surface[1], hull.surface[2]]) > 0.99999,
                    )
                },
            );
            if out > NEAR {
                continue;
            }
            // Not from outside, like a player's own splash.
            if is_surface || out < 0.0 {
                return false;
            }
            side = true;
        }
        side
    }
}

/// Called instead of `DispatchEffect`. The effect's data starts with its origin.
pub(crate) unsafe extern "C" fn dispatch_effect(name: *const c_char, data: *const [f32; 3]) {
    unsafe {
        let is_splash =
            !name.is_null() && [c"gunshotsplash", c"watersplash"].contains(&CStr::from_ptr(name));
        if is_splash && volumes().is_side(data.read_unaligned()) {
            return;
        }
        let original: unsafe extern "C" fn(*const c_char, *const [f32; 3]) =
            std::mem::transmute(DISPATCH_EFFECT.load(Ordering::Relaxed));
        original(name, data);
    }
}

/// The call that sends the splash of a bullet, and the function it calls. `sig` is the code up to and
/// including the call's first byte; the address of the effect's name is loaded at most 7 bytes before.
pub(crate) unsafe fn find_splash(
    base: *const u8,
    sig: &str,
) -> Result<(*const u8, *mut u8), &'static str> {
    unsafe {
        let target =
            |end: *const u8| end.offset(end.sub(4).cast::<i32>().read_unaligned() as isize);
        let ends = alternatives(sig)
            .flat_map(|sig| {
                let lea = parse_sig(sig);
                // The name's address is the first run of four wildcards at the end of a `lea`.
                let name = lea
                    .windows(7)
                    .rposition(|w| w[1] == Some(0x8D) && w[3..].iter().all(Option::is_none));
                let found = scan_sig_all(base, sig).unwrap_or_default();
                found.into_iter().filter_map(move |at| {
                    let name = target(at.add(name? + 7)).cast::<c_char>();
                    (CStr::from_ptr(name) == c"gunshotsplash").then(|| at.add(lea.len() - 1))
                })
            })
            .collect::<Vec<_>>();
        let [call] = ends[..] else {
            return Err("the call for a bullet's splash was not found (different game build?)");
        };
        Ok((call, target(call.add(5)).cast_mut()))
    }
}
