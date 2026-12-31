// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Currents for players, through the engine's own swimming code, in the server and in each
//! client's prediction.
//!
//! The engine has currents too, but only six on-off directions (`CONTENTS_CURRENT_*`), which
//! `CGameMovement::CheckWater` adds to the player's base velocity at 50 units/s per water level.
//! It reads them from the last point it sampled, so they do nothing unless the eyes are under
//! water, and it runs more than once a tick, so they add up.
//!
//! `CGameMovement::WaterMove` is where a swimming player moves. It adds the base velocity to the
//! player's own velocity, moves, and takes the same amount off again. Around that call the
//! volume's current is taken off the velocity and put on the base velocity: friction, swimming and
//! sinking then work relative to the moving water, and the player ends up drifting by exactly that
//! vector, on top of any other base velocity. The velocity itself has the current in it, because
//! the player really moves that fast: with it only in the base velocity,
//! `CBasePlayer::VPhysicsShadowUpdate` adds the difference to the velocity again each tick
//! that the player touches a physics object. Out of the water the player keeps that speed, as after
//! a `trigger_push`, until the air or the ground takes it. The function is virtual, on the object
//! behind `GameMovement001`, so its vtable entry is replaced and no code is changed.

use crate::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// `CGameMovement::player` and `CGameMovement::mv`.
const PLAYER: usize = 8;
const MOVE: usize = 0x10;
/// `CMoveData::m_vecAbsOrigin`, which `WaterMove` must be seen using.
const ORIGIN: usize = 0x98;
/// `CMoveData::m_vecVelocity`, which `WaterMove` must be seen writing.
const VELOCITY: usize = 0x40;

/// How much of each function is read, when no other function of the vtable starts sooner.
const FUNCTION_LEN: usize = 0xc00;
/// `CGameMovement`'s vtable has 57 or 58 entries.
const MAX_VTABLE: usize = 96;

/// Whether any active volume has a current, so that the hook costs one load otherwise.
pub(crate) static ANY_CURRENT: AtomicBool = AtomicBool::new(false);
pub(crate) static WATER_MOVE: AtomicUsize = AtomicUsize::new(0);
/// `CBaseEntity::m_vecBaseVelocity`'s offset, read out of `WaterMove`.
pub(crate) static BASE_VELOCITY: AtomicUsize = AtomicUsize::new(0);
/// The vtable entry that was replaced.
pub(crate) static ENTRY: Mutex<Option<usize>> = Mutex::new(None);

/// The offset of the vector that `code` subtracts component by component (`subss xmm, [reg+x]`,
/// then `x + 4` and `x + 8`), if there is exactly one.
fn subtracted_vector(code: &[u8]) -> Option<usize> {
    let mut offsets: Vec<u32> = memchr::memmem::find_iter(code, &[0x0F, 0x5C])
        .filter_map(|at| {
            let modrm = *code.get(at + 2)?;
            // F3, maybe a REX prefix before the opcode; [reg+disp32] with no SIB byte.
            let single = code[at.checked_sub(1)?] == 0xF3
                || at >= 2 && code[at - 1] & 0xF0 == 0x40 && code[at - 2] == 0xF3;
            (single && modrm >> 6 == 2 && modrm & 7 != 4)
                .then(|| {
                    Some(u32::from_le_bytes(
                        code.get(at + 3..at + 7)?.try_into().ok()?,
                    ))
                })
                .flatten()
        })
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut vectors = offsets
        .iter()
        .filter(|&&x| offsets.contains(&(x + 4)) && offsets.contains(&(x + 8)));
    match (vectors.next(), vectors.next()) {
        (Some(&x), None) if (0x100..0x1000).contains(&x) => Some(x as usize),
        _ => None,
    }
}

/// Whether `code` stores all three floats of `VELOCITY` (`movss [reg+x], xmm`).
fn writes_velocity(code: &[u8]) -> bool {
    (0..3).all(|i| {
        memchr::memmem::find_iter(code, &[0x0F, 0x11]).any(|at| {
            matches!(code.get(at + 2..at + 4), Some(&[modrm, x])
                if modrm >> 6 == 1 && modrm & 7 != 4 && usize::from(x) == VELOCITY + 4 * i)
        })
    })
}

/// Whether `code` subtracts the constant 60 (`subss xmm, [rip+x]`): a swimmer with no input
/// sinks at that speed. `read` gives the float at an address, if it can be read.
fn sinks(code: &[u8], read: impl Fn(usize) -> Option<f32>) -> bool {
    memchr::memmem::find_iter(code, &[0x0F, 0x5C]).any(|at| {
        let Some(rel) = code.get(at + 3..at + 7) else {
            return false;
        };
        let rel = i32::from_le_bytes([rel[0], rel[1], rel[2], rel[3]]);
        code[at + 2] & 0xC7 == 5
            && read((code.as_ptr() as usize + at + 7).wrapping_add_signed(rel as isize))
                .is_some_and(|value| value.to_bits() == 60f32.to_bits())
    })
}

/// Finds `WaterMove` among the functions of a vtable, and the base velocity's offset in it. Its
/// slot is not assumed: it differs between Windows and Linux. Several functions take the base
/// velocity off again, and only this one lets the player sink.
pub(crate) fn find_water_move(
    functions: &[usize],
    code_end: usize,
    read: impl Fn(usize) -> Option<f32>,
) -> Result<(usize, usize), &'static str> {
    let mut found = None;
    for (slot, &start) in functions.iter().enumerate() {
        let end = functions
            .iter()
            .copied()
            .filter(|&other| other > start)
            .fold(code_end.min(start + FUNCTION_LEN), usize::min);
        // SAFETY: the function is in the module's code, which reaches to `code_end`.
        let code = unsafe { std::slice::from_raw_parts(start as *const u8, end - start) };
        let uses_origin = [ORIGIN, ORIGIN + 8]
            .iter()
            .all(|&x| memchr::memmem::find(code, &(x as u32).to_le_bytes()).is_some());
        let Some(base) = subtracted_vector(code).filter(|_| uses_origin && writes_velocity(code))
        else {
            continue;
        };
        if sinks(code, &read) && found.replace((slot, base)).is_some() {
            return Err("more than one function looks like WaterMove");
        }
    }
    found.ok_or("WaterMove was not found (different game build?)")
}

/// The float at `address`, if that memory is mapped and readable.
pub(crate) fn read_float(address: usize) -> Option<f32> {
    let p = address as *const f32;
    region::query(p)
        .is_ok_and(|r| r.is_readable())
        .then(|| unsafe { p.read_unaligned() })
}

/// Hooks the swimming code of the module at `base`, whose `GameMovement001` is `movement`.
pub(crate) unsafe fn install_currents(
    base: *const u8,
    movement: *mut c_void,
) -> Result<(), &'static str> {
    unsafe {
        let mut entry = ENTRY.lock_unpoisoned();
        if entry.is_some() {
            return Ok(());
        }
        let regions = executable_regions(base)?;
        let end_of = |f: usize| {
            regions
                .iter()
                .map(|&(va, size)| (base as usize + va, base as usize + va + size))
                .find(|&(start, end)| (start..end).contains(&f))
                .map(|(_, end)| end)
        };
        let vtable = movement.cast::<*mut usize>().read();
        let functions: Vec<usize> = (0..MAX_VTABLE)
            .map(|i| vtable.add(i).read())
            .take_while(|&f| end_of(f).is_some())
            .collect();
        let end = functions.first().and_then(|&f| end_of(f)).unwrap_or(0);
        let (slot, base_velocity) = find_water_move(&functions, end, read_float)?;
        BASE_VELOCITY.store(base_velocity, Ordering::Relaxed);
        WATER_MOVE.store(functions[slot], Ordering::Relaxed);
        let at = vtable.add(slot);
        write_entry(at, hook_water_move as *const () as usize)?;
        *entry = Some(at as usize);
        drop(entry);
        Ok(())
    }
}

pub(crate) unsafe fn write_entry(at: *mut usize, function: usize) -> Result<(), &'static str> {
    unsafe {
        let Some(old) = (PLATFORM.make_writable)(at.cast(), size_of::<usize>()) else {
            return Err("could not make the vtable writable");
        };
        AtomicUsize::from_ptr(at).store(function, Ordering::SeqCst);
        (PLATFORM.restore_protect)(at.cast(), size_of::<usize>(), old);
        Ok(())
    }
}

/// Puts the vtable entry back, unless something else has replaced it since.
pub(crate) unsafe fn remove_currents() {
    unsafe {
        let entry = ENTRY.lock_unpoisoned().take();
        if let Some(at) = entry {
            let at = at as *mut usize;
            if at.read() == hook_water_move as *const () as usize {
                let _ = write_entry(at, WATER_MOVE.load(Ordering::Relaxed));
            }
        }
    }
}

/// The current where a swimming player whose feet are at `origin` is. The player's waist is in
/// water here: 36 units up, or 18 when ducked; the feet count too, for a shallow volume.
fn current_at(origin: [f32; 3]) -> Option<[f32; 3]> {
    // Never block inside an engine callback.
    let volumes = VOLUMES.try_lock().ok()?;
    let flow = volumes.flow_at(&[36.0, 18.0, 1.0].map(|up| [origin[0], origin[1], origin[2] + up]));
    drop(volumes);
    (!is_zero(flow)).then_some(flow)
}

/// The replacement for `CGameMovement::WaterMove`.
pub(crate) unsafe extern "C" fn hook_water_move(this: *mut u8) {
    unsafe {
        let original: unsafe extern "C" fn(*mut u8) =
            std::mem::transmute(WATER_MOVE.load(Ordering::Relaxed));
        if !ANY_CURRENT.load(Ordering::Relaxed) {
            return original(this);
        }
        let field = |at: usize| this.add(at).cast::<*mut u8>().read();
        let (player, mv) = (field(PLAYER), field(MOVE));
        let current = if player.is_null() || mv.is_null() {
            None
        } else {
            current_at(mv.add(ORIGIN).cast::<[f32; 3]>().read_unaligned())
        };
        let Some(current) = current else {
            return original(this);
        };
        // The engine never sees this value outside the call, so it is not a network change.
        let base = player
            .add(BASE_VELOCITY.load(Ordering::Relaxed))
            .cast::<[f32; 3]>();
        let velocity = mv.add(VELOCITY).cast::<[f32; 3]>();
        let v = velocity.read_unaligned();
        velocity.write_unaligned(std::array::from_fn(|i| v[i] - current[i]));
        let before = base.read_unaligned();
        let during: [f32; 3] = std::array::from_fn(|i| before[i] + current[i]);
        base.write_unaligned(during);
        original(this);
        let v = velocity.read_unaligned();
        velocity.write_unaligned(std::array::from_fn(|i| v[i] + current[i]));
        let after = base.read_unaligned();
        // Exactly what it was, unless something the player touched changed it.
        base.write_unaligned(std::array::from_fn(|i| {
            if after[i].to_bits() == during[i].to_bits() {
                before[i]
            } else {
                after[i] - current[i]
            }
        }));
    }
}
