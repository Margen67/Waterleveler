// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Effects the game only has in singleplayer, or never sends to the player who caused them.
//! Off until `SetMPEffects(true)`.
//!
//! - Underwater bullets make bubbles only when `maxClients == 1` and player 1 is fully
//!   submerged. The check (`ShouldDrawUnderwaterBulletBubbles`) is inlined in
//!   `CBaseEntity::FireBullets` and `HandleShotImpactingWater`, except on the Linux x86-64
//!   branch, which calls it. Each copy is patched to act as with one player, and to get the
//!   shooter, which the detour on `FireBullets` remembers, instead of player 1.
//! - Temp entities skip the player whose command is running, because the client is expected
//!   to predict them. It never predicts these bubbles, so prediction filtering is off while
//!   they are sent (what `CDisablePredictionFiltering` does). The player's own water entry,
//!   exit and melee splashes are predicted by the addon instead
//!   (`autorun/client/waterleveler_splashes.lua`).

use crate::*;
use detour::RawDetour;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The entity whose `FireBullets` is running while the effects are on, else 0. The patched
/// checks get it as their player.
pub(crate) static SHOOTER: AtomicUsize = AtomicUsize::new(0);

/// The engine's `CTempEntsSystem` (`te`), or 0.
pub(crate) static TE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static FIRE_BULLETS_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

/// `IPredictionSystem::m_nStatusPushed` in `CTempEntsSystem`: above 0, nothing is filtered.
const TE_STATUS_PUSHED: usize = 0x18;

struct Effects {
    gates: Gates,
    on: bool,
    _fire_bullets: RawDetour,
}

static EFFECTS: Mutex<Option<Effects>> = Mutex::new(None);

/// The patches for the bubble checks, and the function they call.
pub(crate) struct Gates {
    pub(crate) patches: Vec<CodePatch>,
    _get_shooter: NearCode,
}

/// `cmp dword ptr [rax+maxClients], 1`: a few functions of the module have it.
const SINGLEPLAYER_SIG: &str = "83 78 1C 01";

/// The checks in the server module at `base`, with their addresses. The call of
/// `UTIL_GetLocalPlayer` is redirected to code that returns the shooter (`shooter` is the
/// address of the variable), and the `maxClients` test before it always passes.
pub(crate) unsafe fn find_gates(
    base: *const u8,
    shooter: usize,
) -> Result<(Gates, Vec<BubbleGate>), &'static str> {
    unsafe {
        let regions = executable_regions(base)?;
        // How far code can be read from `at`, up to `len` bytes.
        let readable = |at: usize, len: usize| {
            regions
                .iter()
                .map(|&(va, size)| (base as usize + va, base as usize + va + size))
                .find(|&(start, end)| (start..end).contains(&at))
                .map_or(0, |(_, end)| len.min(end - at))
        };
        let gates: Vec<BubbleGate> = scan_sig_all(base, SINGLEPLAYER_SIG)?
            .into_iter()
            .filter_map(|at| {
                let check = decode_at(at, readable(at as usize, 10));
                let (.., block) = equal_branch(&check)?;
                bubble_gate(&check, &decode_at(block as *const u8, readable(block, 48)))
            })
            .collect();
        // Two or more inlined copies, or one function that everything calls.
        let whole = match gates[..] {
            [] => false,
            [only] => {
                let start = function_start(base, only.jump as *const u8)?;
                only.jump - start as usize <= 0x20
            }
            [first, ..] => gates.iter().all(|g| g.water_level == first.water_level),
        };
        if !whole {
            return Err("the underwater bubble checks were not found (different game build?)");
        }
        // mov rax, [shooter]; ret
        let mut code = vec![0x48, 0xA1];
        code.extend_from_slice(&(shooter as u64).to_le_bytes());
        code.push(0xC3);
        let get_shooter = near_code(base, &code)?;
        let mut patches = Vec::with_capacity(2 * gates.len());
        for gate in &gates {
            patches.push(get_shooter.redirect(gate.call as *const u8)?);
            patches.push(CodePatch::new(gate.jump as *const u8, always_equal(gate)));
        }
        let gates_found = Gates {
            patches,
            _get_shooter: get_shooter,
        };
        Ok((gates_found, gates))
    }
}

/// The gate's conditional jump, as if there were one player: `jne` becomes NOPs, `je` a `jmp` of the
/// same length to the same place.
pub(crate) fn always_equal(gate: &BubbleGate) -> Vec<u8> {
    match (gate.taken, gate.jump_len) {
        (false, len) => vec![0x90; len],
        (true, 2) => vec![0xEB],
        // `je rel32` is one byte longer than `jmp rel32`, whose offset counts from the same end.
        (true, _) => vec![0x90, 0xE9],
    }
}

/// `te`, from the interface that the engine and plugins get it by.
unsafe fn temp_ents() -> Result<*mut u8, &'static str> {
    const UNKNOWN: &str = "the temp entity system was not found (different game build?)";
    unsafe {
        let tools = interface!(SERVER, c"VSERVERTOOLS002")?;
        let get: usize = vfn(tools, GET_TEMP_ENTS_SLOT);
        if !returns_global(&decode_at(get as *const u8, 24)) {
            return Err(UNKNOWN);
        }
        let get: engine_fn!((*mut c_void) -> *mut u8) = std::mem::transmute(get);
        let te = get(tools);
        (!te.is_null()).then_some(te).ok_or(UNKNOWN)
    }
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
        let te = TE.load(Ordering::Relaxed) as *mut u8;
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
        let base = os::module_base(os::SERVER);
        if base.is_null() {
            return Err("the server module is not loaded");
        }
        // Find everything before changing anything.
        let (gates, found) = find_gates(base, SHOOTER.as_ptr() as usize)?;
        let fire = find_fire_bullets(base, FIRE_BULLETS_SIG)?;
        // Where the check is inlined, `FireBullets` has a copy.
        if found.len() > 1
            && !found
                .iter()
                .any(|g| function_start(base, g.jump as *const u8) == Ok(fire))
        {
            return Err("FireBullets is not the expected function (different game build?)");
        }
        TE.store(temp_ents()? as usize, Ordering::Relaxed);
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
            let patches = &e.gates.patches;
            for (i, gate) in patches.iter().enumerate() {
                if let Err(why) = gate.write(on) {
                    for done in &patches[..i] {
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
