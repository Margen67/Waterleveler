// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! The floating specks underwater are `fleck_cement` particles that
//! `C_BasePlayer::CreateWaterEffects` spawns every frame while the player's water level is
//! 3. The function starts with `if (GetWaterLevel() < 3) { m_bResampleWaterSurface = true;
//! return; }`. Making that branch always taken stops the specks, and the emitter state is
//! resampled when the option is switched back on. How the compiler laid the check out
//! differs per build (`FLECK_SIG`, which ends with its jump):
//! - 2 bytes, `jae`/`jg` over the early return: two NOPs fall into it;
//! - 6 bytes, `jbe rel32` to the early return: `nop; jmp rel32` (same displacement) takes it.
//!
//! The specks are spawned in a cube around the player and only kept below the water surface,
//! so beside a wall of water they show up outside it. The "enhanced" mode drops those: the
//! function's own call of `CParticleEffect::AddParticle` goes to `spawn_speck`, which returns null
//! for a point that is not in water. The caller already handles that. Nothing else that makes
//! particles is touched.

use crate::*;
use gmod::lua::State;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOP: u8 = 0x90;
const JMP_REL32: u8 = 0xE9;

/// How many bytes of `CreateWaterEffects` are searched for its `AddParticle` call.
const FUNCTION_LEN: usize = 0x500;
/// `sizeof(SimpleParticle)`, the size argument `AddParticle` is called with:
/// `mov edx, 0x50` on Windows, `mov esi, 0x50` on Linux.
const PARTICLE_SIZE_ARG: [[u8; 5]; 2] = [[0xBA, 0x50, 0, 0, 0], [0xBE, 0x50, 0, 0, 0]];

/// What `set_flecks` draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flecks {
    Off,
    On,
    /// Only in water.
    Enhanced,
}

struct Patch {
    /// Skips the function's work.
    off: CodePatch,
    /// Sends its `AddParticle` call to `spawn_speck`, by way of the code after it. Made when the
    /// enhanced mode is first wanted.
    enhanced: Option<(CodePatch, NearCode)>,
    /// The signature's match.
    check: usize,
}

static PATCH: Mutex<Option<Patch>> = Mutex::new(None);
/// The game's `AddParticle`.
pub(crate) static ADD_PARTICLE: AtomicUsize = AtomicUsize::new(0);

/// The patch that stops the specks: the jump at the end of a match of `sig` (`FLECK_SIG`).
pub(crate) unsafe fn find_fleck_patch(
    base: *const u8,
    sig: &str,
) -> Result<(*const u8, CodePatch), &'static str> {
    unsafe {
        if base.is_null() {
            return Err("the client library is not loaded");
        }
        let check = scan_sig(base, sig)?.cast_const();
        // The alternative that matched ends in a jump of its own length.
        let (end, long) = alternatives(sig)
            .map(parse_sig)
            .find(|sig| {
                sig.iter()
                    .enumerate()
                    .all(|(i, b)| b.is_none_or(|b| b == *check.add(i)))
            })
            .map(|sig| {
                (
                    sig.len(),
                    sig[sig.len() - 6..][..2] == [Some(0x0F), Some(0x86)],
                )
            })
            .ok_or("signature not found")?;
        let patch = if long {
            CodePatch::new(check.add(end - 6), vec![NOP, JMP_REL32])
        } else {
            CodePatch::new(check.add(end - 2), vec![NOP; 2])
        };
        Ok((check, patch))
    }
}

/// Finds the check in client.dll / client.so. Does not change anything.
pub(crate) unsafe fn install_fleck_patch(base: *const u8) -> Result<(), &'static str> {
    let (check, off) = unsafe { find_fleck_patch(base, FLECK_SIG) }?;
    *PATCH.lock_unpoisoned() = Some(Patch {
        off,
        enhanced: None,
        check: check as usize,
    });
    Ok(())
}

/// The call that spawns a speck, in the code from the check on, and its target: the `call`
/// after the particle size is loaded, followed by a null test of its result.
pub(crate) unsafe fn add_particle_of(code: *const u8) -> Option<(*const u8, *const u8)> {
    let code = unsafe { std::slice::from_raw_parts(code, FUNCTION_LEN) };
    let size = code
        .windows(5)
        .position(|w| PARTICLE_SIZE_ARG.iter().any(|arg| w == arg))?;
    (size + 5..size + 32).find_map(|i| {
        let after = code.get(i + 5..i + 17)?;
        // `test rax, rax` soon after: the compiler may put a move or a load before it.
        if code[i] != 0xE8 || !after.windows(3).any(|w| w == [0x48, 0x85, 0xC0]) {
            return None;
        }
        let rel = i32::from_le_bytes(code[i + 1..i + 5].try_into().ok()?);
        let call = code.as_ptr().wrapping_add(i);
        Some((call, call.wrapping_add(5).wrapping_offset(rel as isize)))
    })
}

/// Called instead of `AddParticle` by `CreateWaterEffects`.
pub(crate) unsafe extern "C" fn spawn_speck(
    emitter: *mut c_void,
    size: u32,
    material: *const c_void,
    origin: *const f32,
) -> *mut c_void {
    unsafe {
        type AddParticle =
            unsafe extern "C" fn(*mut c_void, u32, *const c_void, *const f32) -> *mut c_void;
        if !origin.is_null() {
            let point = origin.cast::<[f32; 3]>().read_unaligned();
            if water_test().is_some_and(|water| !water(point)) {
                return std::ptr::null_mut();
            }
        }
        let original: AddParticle = std::mem::transmute(ADD_PARTICLE.load(Ordering::Relaxed));
        original(emitter, size, material, origin)
    }
}

/// The patch for the enhanced mode, and the code its call goes to. `check` is a match of `FLECK_SIG`.
pub(crate) unsafe fn redirect_specks(
    check: *const u8,
) -> Result<(CodePatch, NearCode), &'static str> {
    unsafe {
        let (call, add) = add_particle_of(check).ok_or("the specks' AddParticle call not found")?;
        // jmp [rip+0], then the address
        let mut code = vec![0xFF, 0x25, 0, 0, 0, 0];
        code.extend_from_slice(&(spawn_speck as *const () as u64).to_le_bytes());
        let jump = near_code(call, &code)?;
        ADD_PARTICLE.store(add as usize, Ordering::Relaxed);
        Ok((jump.redirect(call)?, jump))
    }
}

// The lock is held until the patches are in.
#[allow(clippy::significant_drop_tightening)]
/// Which specks are drawn (needs a successful `install_fleck_patch`).
pub(crate) unsafe fn set_flecks(mode: Flecks) -> Result<(), &'static str> {
    unsafe {
        let mut patch = PATCH.lock_unpoisoned();
        let Some(patch) = patch.as_mut() else {
            return Err("the fleck patch is not installed");
        };
        patch.off.write(mode == Flecks::Off)?;
        let enhanced = mode == Flecks::Enhanced;
        if enhanced && patch.enhanced.is_none() {
            if water_test().is_none() {
                return Err("the engine's traces were not found");
            }
            patch.enhanced = Some(redirect_specks(patch.check as *const u8)?);
        }
        if let Some((call, _)) = &patch.enhanced {
            call.write(enhanced)?;
        }
        Ok(())
    }
}

/// Gives the game's code back and forgets it.
pub(crate) unsafe fn remove_fleck_patch() {
    unsafe {
        let _ = set_flecks(Flecks::On);
        *PATCH.lock_unpoisoned() = None;
    }
}

/// `waterlevelercore.SetFlecks(mode)` -> true | nil, err: the specks that float in the water
/// while fully submerged. 0 stops them, 1 is the game's own, 2 keeps them in the water.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_flecks(l: State) -> i32 {
    unsafe {
        let mode = match l.to_number(1) as i32 {
            0 => Flecks::Off,
            2 => Flecks::Enhanced,
            _ => Flecks::On,
        };
        match set_flecks(mode) {
            Ok(()) => {
                l.push_boolean(true);
                1
            }
            Err(why) => fail(l, why),
        }
    }
}
