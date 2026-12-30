// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! The floating specks underwater are `fleck_cement` particles that
//! `C_BasePlayer::CreateWaterEffects` spawns every frame while the player's water level is
//! 3. The function starts with `if (GetWaterLevel() < 3) { m_bResampleWaterSurface = true;
//! return; }`. Making that branch always taken stops the specks, and the emitter state is
//! resampled when the option is switched back on. How the compiler laid the check out
//! differs per build (`FLECK_SIGS`, the jump's length after each signature):
//! - 2 bytes, `jae`/`jg` over the early return: two NOPs fall into it;
//! - 6 bytes, `jbe rel32` to the early return: `nop; jmp rel32` (same displacement) takes it.
//!
//! The specks are spawned in a cube around the player and only kept below the water surface,
//! so beside a wall of water they show up outside it. The "enhanced" mode drops those: the
//! function is detoured to know when it is spawning, and `CParticleEffect::AddParticle`
//! (found through the function's own call to it) returns null for a point that is not in
//! water, which the caller already handles.

use crate::*;
use detour::RawDetour;
use gmod::lua::State;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_JUMP: usize = 6;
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

#[derive(Clone, Copy)]
struct Patch {
    /// The signature's match.
    check: usize,
    jump: usize,
    len: usize,
    original: [u8; MAX_JUMP],
}

static PATCH: Mutex<Option<Patch>> = Mutex::new(None);
static HOOKS: Mutex<Option<[RawDetour; 2]>> = Mutex::new(None);
pub(crate) static ENHANCED: AtomicBool = AtomicBool::new(false);
static EFFECTS_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
pub(crate) static PARTICLE_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set while this thread is in `CreateWaterEffects`.
    pub(crate) static SPAWNING: Cell<bool> = const { Cell::new(false) };
}

/// Finds the check in client.dll / client.so. Does not change anything.
pub(crate) unsafe fn install_fleck_patch(base: *const u8) -> Result<(), &'static str> {
    unsafe {
        if base.is_null() {
            return Err("the client library is not loaded");
        }
        let mut why = "no signature for this platform";
        for &(sig, len) in FLECK_SIGS {
            match scan_sig(base, sig) {
                Ok(start) => {
                    // The signature ends with the jump.
                    let jump = start.add(sig.split_whitespace().count() - len);
                    let mut original = [0u8; MAX_JUMP];
                    std::ptr::copy_nonoverlapping(jump, original.as_mut_ptr(), len);
                    *PATCH.lock_unpoisoned() = Some(Patch {
                        check: start as usize,
                        jump: jump as usize,
                        len,
                        original,
                    });
                    return Ok(());
                }
                Err(e) => why = e,
            }
        }
        Err(why)
    }
}

/// The start of the function `check` (a match of a fleck signature) is in.
pub(crate) unsafe fn function_start(check: *const u8) -> Option<*const u8> {
    // The Windows signature starts the function (`push rdi`); the Linux ones start at its
    // `sub rsp`, after `push rbp; mov rbp, rsp` and the other pushes.
    if unsafe { check.read() } == 0x40 {
        return Some(check);
    }
    (0..32)
        .map(|back| check.wrapping_sub(back))
        .find(|&at| unsafe { std::slice::from_raw_parts(at, 4) == [0x55, 0x48, 0x89, 0xE5] })
}

/// The target of the call that spawns a speck in the function at `code`: the `call` after
/// the particle size is loaded, followed by a null test of its result.
pub(crate) unsafe fn add_particle_of(code: *const u8) -> Option<*const u8> {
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
        Some(
            code.as_ptr()
                .wrapping_add(i + 5)
                .wrapping_offset(rel as isize),
        )
    })
}

unsafe extern "C" fn hook_water_effects(player: *mut c_void) {
    unsafe {
        let original: unsafe extern "C" fn(*mut c_void) =
            std::mem::transmute(EFFECTS_TRAMPOLINE.load(Ordering::Relaxed));
        SPAWNING.set(true);
        original(player);
        SPAWNING.set(false);
    }
}

pub(crate) unsafe extern "C" fn hook_add_particle(
    emitter: *mut c_void,
    size: u32,
    material: *const c_void,
    origin: *const f32,
) -> *mut c_void {
    unsafe {
        type AddParticle =
            unsafe extern "C" fn(*mut c_void, u32, *const c_void, *const f32) -> *mut c_void;
        if SPAWNING.get() && ENHANCED.load(Ordering::Relaxed) && !origin.is_null() {
            let point = origin.cast::<[f32; 3]>().read_unaligned();
            if water_test().is_some_and(|water| !water(point)) {
                return std::ptr::null_mut();
            }
        }
        let original: AddParticle =
            std::mem::transmute(PARTICLE_TRAMPOLINE.load(Ordering::Relaxed));
        original(emitter, size, material, origin)
    }
}

/// Hooks the specks' spawning, the first time the enhanced mode is wanted.
unsafe fn install_fleck_filter(check: usize) -> Result<(), &'static str> {
    unsafe {
        let mut hooks = HOOKS.lock_unpoisoned();
        if hooks.is_some() {
            return Ok(());
        }
        open_engine_trace(c"EngineTraceClient003")?;
        let start =
            function_start(check as *const u8).ok_or("CreateWaterEffects' start not found")?;
        let add = add_particle_of(start).ok_or("the specks' AddParticle call not found")?;
        let particle = install_detour(
            add.cast_mut(),
            hook_add_particle as *const (),
            &PARTICLE_TRAMPOLINE,
        )?;
        let effects = install_detour(
            start.cast_mut(),
            hook_water_effects as *const (),
            &EFFECTS_TRAMPOLINE,
        )?;
        *hooks = Some([effects, particle]);
        drop(hooks);
        Ok(())
    }
}

/// Which specks are drawn (needs a successful `install_fleck_patch`).
pub(crate) unsafe fn set_flecks(mode: Flecks) -> Result<(), &'static str> {
    unsafe {
        let Some(patch) = *PATCH.lock_unpoisoned() else {
            return Err("the fleck patch is not installed");
        };
        let Patch {
            jump,
            len,
            original,
            ..
        } = patch;
        let mut bytes = original;
        if mode == Flecks::Off {
            if len == 6 {
                // jcc rel32 (0F 8x disp32) -> nop; jmp disp32 (one byte shorter, so the
                // displacement stays the same).
                bytes[0] = NOP;
                bytes[1] = JMP_REL32;
            } else {
                bytes[..len].fill(NOP);
            }
        }
        let p = jump as *mut u8;
        let Some(old) = (PLATFORM.make_writable)(p, len) else {
            return Err("could not make the client library writable");
        };
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, len);
        (PLATFORM.restore_protect)(p, len, old);
        ENHANCED.store(mode == Flecks::Enhanced, Ordering::Relaxed);
        if mode == Flecks::Enhanced {
            install_fleck_filter(patch.check)?;
        }
        Ok(())
    }
}

/// Removes the hooks, gives the check back and forgets it.
pub(crate) unsafe fn remove_fleck_patch() {
    unsafe {
        drop(HOOKS.lock_unpoisoned().take());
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
