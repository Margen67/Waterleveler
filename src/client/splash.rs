// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! With the splash of a hit the game draws a ring that lies flat on the water. A map's water has no other
//! side one could hit, so the game does not look whether it is a surface: on the side of a volume the ring
//! stuck out of it. There the splash goes without it.

use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Draws the ring: `FX_WaterRipple(origin, scale, color, lifetime, alpha)`.
type Ripple = unsafe extern "C" fn(*const [f32; 3], f32, *const f32, f32, f32);

/// The game's function.
static RIPPLE: AtomicUsize = AtomicUsize::new(0);
/// The changed call in `FX_GunshotSplash`, and the code it goes to.
static SPLASH: Mutex<Option<(CodePatch, NearCode)>> = Mutex::new(None);

impl VolumeList {
    /// Whether what hit a volume at `p` hit a side and not its surface: the face
    /// that points up the most.
    pub(crate) fn is_side(&self, p: [f32; 3]) -> bool {
        /// A trace stops 1/32 before a face, and the server sends each coordinate in steps of 1/8: on a
        /// slanted face that adds up.
        const NEAR: f32 = 0.25;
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
            // Well inside, like a player's own splash.
            if is_surface || out < -NEAR {
                return false;
            }
            side = true;
        }
        side
    }
}

/// Called instead of `FX_WaterRipple`, by what draws the splash of a hit.
unsafe extern "C" fn ripple(
    origin: *const [f32; 3],
    scale: f32,
    color: *const f32,
    lifetime: f32,
    alpha: f32,
) {
    unsafe {
        if VOLUMES.lock_unpoisoned().is_side(origin.read_unaligned()) {
            return;
        }
        let original: Ripple = std::mem::transmute(RIPPLE.load(Ordering::Relaxed));
        original(origin, scale, color, lifetime, alpha);
    }
}

/// The call for the ring, which is the end of `sig` (`RIPPLE_SIG`), and the function it calls.
pub(crate) unsafe fn find_ripple(
    client: *const u8,
    sig: &str,
) -> Result<(*const u8, *const u8), &'static str> {
    unsafe {
        let found = alternatives(sig)
            .flat_map(|sig| {
                let call = parse_sig(sig).len() - 1;
                let found = scan_sig_all(client, sig).unwrap_or_default();
                found.into_iter().map(move |at| at.add(call).cast_const())
            })
            .collect::<Vec<_>>();
        let [call] = found[..] else {
            return Err("the call for the ring was not found (different game build?)");
        };
        let offset = call.add(1).cast::<i32>().read_unaligned() as isize;
        Ok((call, call.add(5).offset(offset)))
    }
}

pub(crate) unsafe fn install_splash(client: *const u8) -> Result<(), &'static str> {
    unsafe {
        let (call, function) = find_ripple(client, RIPPLE_SIG)?;
        RIPPLE.store(function as usize, Ordering::Relaxed);
        let jump = near_jump(call, ripple as *const ())?;
        let patch = jump.redirect(call)?;
        patch.write(true)?;
        *SPLASH.lock_unpoisoned() = Some((patch, jump));
        Ok(())
    }
}

pub(crate) unsafe fn remove_splash() {
    let splash = SPLASH.lock_unpoisoned().take();
    if let Some((patch, _)) = splash {
        let _ = unsafe { patch.write(false) };
    }
}
