// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Effects the game only has in singleplayer, or never sends to the player who caused them.
//! Off until `SetMPEffects(true)`.
//!
//! - Underwater bullets make bubbles only when `maxClients == 1` and player 1 is fully
//!   submerged. The check (`ShouldDrawUnderwaterBulletBubbles`) is inlined twice
//!   (`CBaseEntity::FireBullets` and `HandleShotImpactingWater`), except on the Linux x86-64
//!   branch, which calls it; each copy is patched to test the shooter instead, which the
//!   detour on `FireBullets` remembers.
//! - Temp entities skip the player whose command is running, because the client is expected
//!   to predict them. It never predicts these bubbles, so prediction filtering is off while
//!   they are sent (what `CDisablePredictionFiltering` does). The player's own water entry,
//!   exit and melee splashes are predicted by the addon instead
//!   (`autorun/client/waterleveler_splashes.lua`).

use crate::*;
use detour::RawDetour;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The entity whose `FireBullets` is running while the effects are on, else 0. The patched
/// checks read it.
pub(crate) static SHOOTER: AtomicUsize = AtomicUsize::new(0);

/// The address of the engine's `te` pointer, or 0.
pub(crate) static TE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static FIRE_BULLETS_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

/// `IPredictionSystem::m_nStatusPushed` in `CTempEntsSystem`: above 0, nothing is filtered.
const TE_STATUS_PUSHED: usize = 0x18;

struct Effects {
    gates: Vec<CodePatch>,
    on: bool,
    _fire_bullets: RawDetour,
}

static EFFECTS: Mutex<Option<Effects>> = Mutex::new(None);

/// Bytes of the engine's code and what to put there instead.
#[derive(Debug)]
pub(crate) struct CodePatch {
    at: usize,
    original: Vec<u8>,
    patched: Vec<u8>,
}

impl CodePatch {
    /// # Safety
    /// `at` must be readable for as many bytes as `patched` has.
    unsafe fn new(at: *const u8, patched: Vec<u8>) -> Self {
        let original = unsafe { std::slice::from_raw_parts(at, patched.len()) }.to_vec();
        Self {
            at: at as usize,
            original,
            patched,
        }
    }

    pub(crate) unsafe fn write(&self, on: bool) -> Result<(), &'static str> {
        let bytes = if on { &self.patched } else { &self.original };
        let p = self.at as *mut u8;
        unsafe {
            let Some(old) = (PLATFORM.make_writable)(p, bytes.len()) else {
                return Err("could not make the server library writable");
            };
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            (PLATFORM.restore_protect)(p, bytes.len(), old);
        }
        Ok(())
    }
}

/// `mov rax, [address]` (the 64-bit absolute form), padded with NOPs to `len` bytes.
fn load_rax(address: usize, len: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0xA1];
    code.extend_from_slice(&(address as u64).to_le_bytes());
    code.resize(len, 0x90);
    code
}

/// Windows: `maxClients == 1 && (player = UTIL_GetLocalPlayer())` becomes `player = shooter`.
/// The `test rax, rax` and water level check that follow stay. `jcc` is the first byte of
/// the `maxClients` jump.
#[cfg(any(windows, test))]
pub(crate) fn windows_gate_code(jcc: u8, shooter: usize) -> Vec<u8> {
    // mov rax,[gpGlobals] (7), cmp (4), jne (2 or 6), xor edx,edx; xor ecx,ecx (4), call (5)
    let jcc_len = if jcc == 0x75 { 2 } else { 6 };
    load_rax(shooter, 7 + 4 + jcc_len + 4 + 5)
}

/// Linux: the `maxClients == 1` block is out of line, behind the `je` that ends the matched
/// 20 bytes. Load the shooter instead and jump past the block's `UTIL_GetLocalPlayer(0, 0)`
/// call (9 bytes) to its `test rax, rax`.
#[cfg(target_os = "linux")]
pub(crate) fn linux_gate_code(je_rel: i32, shooter: usize) -> Vec<u8> {
    let mut code = load_rax(shooter, 15);
    code.push(0xE9);
    code.extend_from_slice(&je_rel.wrapping_add(9).to_le_bytes());
    code
}

/// Linux x86-64 branch, the whole function: load the shooter, set up the frame its
/// `pop rbp` expects, and fall into its `test rax, rax`.
#[cfg(target_os = "linux")]
pub(crate) fn linux_gate_fn_code(shooter: usize) -> Vec<u8> {
    let mut code = load_rax(shooter, 10);
    // push rbp; mov rbp, rsp
    code.extend_from_slice(&[0x55, 0x48, 0x89, 0xE5]);
    // up to the `test`: 24 bytes to the `push`, then push, xor, xor, mov (8), call (5)
    code.resize(24 + 8 + 5, 0x90);
    code
}

#[cfg(any(windows, test))]
pub(crate) unsafe fn windows_gates(
    base: *const u8,
    shooter: usize,
) -> Result<Vec<CodePatch>, &'static str> {
    unsafe {
        let gate = |sig| -> Result<CodePatch, &'static str> {
            let at = scan_sig(base, sig)?;
            Ok(CodePatch::new(at, windows_gate_code(*at.add(11), shooter)))
        };
        WATER_GATE_SIGS.into_iter().map(gate).collect()
    }
}

#[cfg(target_os = "linux")]
pub(crate) unsafe fn linux_gates(
    base: *const u8,
    shooter: usize,
) -> Result<Vec<CodePatch>, &'static str> {
    unsafe {
        if let Ok(at) = scan_sig(base, linux_sigs::WATER_GATE_FN_SIG) {
            return Ok(vec![CodePatch::new(at, linux_gate_fn_code(shooter))]);
        }
        let target_sig = parse_sig(linux_sigs::WATER_GATE_TARGET_SIG);
        let mut gates = Vec::new();
        for at in scan_sig_all(base, linux_sigs::WATER_GATE_SIG)? {
            let je_rel = at.add(16).cast::<i32>().read_unaligned();
            let target = at.wrapping_add(20).wrapping_offset(je_rel as isize);
            // Other `maxClients == 1` checks look alike; only these two go on to test a
            // player's water level. Compared byte by byte, stopping at the first mismatch.
            if target_sig
                .iter()
                .enumerate()
                .all(|(i, b)| b.is_none_or(|b| *target.add(i) == b))
            {
                gates.push(CodePatch::new(at, linux_gate_code(je_rel, shooter)));
            }
        }
        if gates.len() != 2 {
            return Err("the underwater bubble checks were not found (different game build?)");
        }
        Ok(gates)
    }
}

/// The `te` variable, from a match of `DISPATCH_EFFECT_SIG`.
pub(crate) unsafe fn te_from(at: *const u8, sig: &str) -> Result<usize, &'static str> {
    unsafe { last_global(&decode_match(at, sig)) }
}

engine_abi_item! {
/// Replacement for `CBaseEntity::FireBullets`.
pub(crate) unsafe fn hook_fire_bullets(this: *mut c_void, info: *const c_void) {
    unsafe {
        let original: engine_fn!((*mut c_void, *const c_void)) =
            std::mem::transmute(FIRE_BULLETS_TRAMPOLINE.load(Ordering::Relaxed));
        let on = EFFECTS
            .try_lock()
            .is_ok_and(|e| e.as_ref().is_some_and(|e| e.on));
        // Nested calls (a bullet that makes more bullets) restore the outer shooter.
        let outer = SHOOTER.swap(if on { this as usize } else { 0 }, Ordering::Relaxed);
        original(this, info);
        SHOOTER.store(outer, Ordering::Relaxed);
    }
}
}

/// Runs `send` with temp-entity prediction filtering off, so the player whose command is
/// running gets the effect too.
pub(crate) unsafe fn unsuppressed(send: impl FnOnce()) {
    unsafe {
        let global = TE.load(Ordering::Relaxed) as *const *mut u8;
        let te = if global.is_null() {
            std::ptr::null_mut()
        } else {
            global.read()
        };
        if te.is_null() {
            send();
            return;
        }
        let pushed = te.add(TE_STATUS_PUSHED).cast::<i32>();
        pushed.write(pushed.read() + 1);
        send();
        pushed.write(pushed.read() - 1);
    }
}

unsafe fn install() -> Result<Effects, &'static str> {
    unsafe {
        let base = os::server_base();
        if base.is_null() {
            return Err("the server module is not loaded");
        }
        // Find everything before changing anything.
        let shooter = SHOOTER.as_ptr() as usize;
        #[cfg(any(windows, test))]
        let gates = windows_gates(base, shooter)?;
        #[cfg(not(any(windows, test)))]
        let gates = linux_gates(base, shooter)?;
        let fire = scan_sig(base, FIRE_BULLETS_SIG)?;
        let dispatch = scan_sig(base, DISPATCH_EFFECT_SIG)?;
        let te = os::resolve_global(te_from(dispatch, DISPATCH_EFFECT_SIG)?);
        TE.store(te, Ordering::Relaxed);
        let fire_bullets = install_detour(
            fire,
            hook_fire_bullets as *const (),
            &FIRE_BULLETS_TRAMPOLINE,
        )?;
        Ok(Effects {
            gates,
            on: false,
            _fire_bullets: fire_bullets,
        })
    }
}

/// Turns the effects on or off. The hooks go in the first time they are wanted.
pub(crate) unsafe fn set_effects(on: bool) -> Result<(), &'static str> {
    unsafe {
        let mut effects = EFFECTS.lock_unpoisoned();
        if effects.is_none() {
            if !on {
                return Ok(());
            }
            if hook_state::BUBBLE.lock_unpoisoned().is_none() {
                return Err("UTIL_BubbleTrail is not hooked");
            }
            *effects = Some(install()?);
        }
        let Some(e) = effects.as_mut() else {
            return Ok(());
        };
        if e.on != on {
            for (i, gate) in e.gates.iter().enumerate() {
                if let Err(why) = gate.write(on) {
                    for done in &e.gates[..i] {
                        let _ = done.write(!on);
                    }
                    return Err(why);
                }
            }
            e.on = on;
        }
        drop(effects);
        Ok(())
    }
}

/// Restores the code and removes the hooks.
pub(crate) unsafe fn remove_effects() {
    unsafe {
        let _ = set_effects(false);
        drop(EFFECTS.lock_unpoisoned().take());
        TE.store(0, Ordering::Relaxed);
    }
}

/// `waterlevelercore.SetMPEffects(on)` -> true | nil, err
#[gmod::lua_function]
pub(crate) unsafe fn l_set_mp_effects(l: gmod::lua::State) -> i32 {
    unsafe {
        match set_effects(l.get_boolean(1)) {
            Ok(()) => {
                l.push_boolean(true);
                1
            }
            Err(why) => fail(l, why),
        }
    }
}
