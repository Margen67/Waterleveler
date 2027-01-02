// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::{AtomicU64, AtomicUsize};

pub(crate) static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static HITS: AtomicU64 = AtomicU64::new(0);

/// The middle of `CBaseEntity::SetWaterLevel` on every build: `if (m_nWaterLevel != level) {
/// NetworkStateChanged(&m_nWaterLevel); m_nWaterLevel = level; }`, a virtual call.
const SET_WATER_LEVEL_SIG: &str = "74 ?? 48 8B ?? 48 8D ?? ?? ?? 00 00 FF 90 ?? ?? 00 00 \
    ?? 88 ?? ?? ?? 00 00";

/// `and dword ptr [entity+x], ~EFL_TOUCHING_FLUID`, without its prefix. A few functions have
/// one; `fluid_layout` tells them apart.
const CLEAR_TOUCHING_FLUID_SIG: &str = "81 ?? ?? ?? 00 00 FF FF F7 FF";

/// The start of vphysics' buoyancy solver on every build, from where it makes a zero to where it
/// compares it with the fluid's density. `density_check` reads the rest.
const DENSITY_CHECK_SIG: &str = "0F EF C0 0F 2F 47 ?? 0F 83 \
    | 0F 57 C0 48 89 E5 41 56 41 55 41 54 53 48 89 FB 0F 2F 47 ?? 0F 83 \
    | 0F 57 C0 ?? 8B ?? 0F 2F 41 ?? | 0F 57 C0 33 C0 0F 2F 41 ??";

/// How far `density_check` reads.
const DENSITY_CHECK_LEN: usize = 128;

/// `or dword ptr [entity+x], EFL_TOUCHING_FLUID`, without its prefix.
const SET_TOUCHING_FLUID_SIG: &str = "81 ?? ?? ?? 00 00 00 00 08 00";

/// In `CCollisionEvent::ShouldCollide` on every build: whether either of the two entities is in
/// `COLLISION_GROUP_WORLD`, which collides with nothing but the world.
const SHOULD_COLLIDE_SIG: &str = "83 ?? ?? ?? 00 00 14 74 ?? 41 83 ?? ?? ?? 00 00 14 75 \
    | 83 ?? ?? ?? 00 00 14 0F 84 ?? ?? 00 00 41 83 ?? ?? ?? 00 00 14 0F 84 \
    | 83 ?? ?? ?? 00 00 14 0F 84 ?? ?? 00 00 48 8B 45 ?? 83 ?? ?? ?? 00 00 14 0F 84";

/// How far `fluid_layout` reads.
const END_TOUCH_TAIL: usize = 64;

/// The only item of `found`.
pub(crate) fn only<T>(found: impl IntoIterator<Item = T>) -> Result<T, &'static str> {
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (None, _) => Err("not found (different game build?)"),
        _ => Err("found more than once"),
    }
}

/// `CBaseEntity::SetWaterLevel` in the server module at `base`.
pub(crate) unsafe fn find_set_water_level(base: *const u8) -> Result<*mut u8, &'static str> {
    unsafe {
        let matches = scan_sig_all(base, SET_WATER_LEVEL_SIG)?;
        let at = only(matches.into_iter().filter(|at| {
            let code = at.cast::<[u8; 25]>().read();
            // The field it announces is the one it writes, and the jump skips just that.
            code[8..12] == code[21..25] && usize::from(code[1]) + 2 == code.len()
        }))?;
        function_start(base, at)
    }
}

/// `CBaseEntity::m_pPev`'s offset, from the game's own `IServerGameEnts::BaseEntityToEdict`.
pub(crate) unsafe fn find_edict() -> Result<usize, &'static str> {
    unsafe {
        let ents = interface!(SERVER, c"ServerGameEnts001")?;
        let convert: *const u8 = vfn(ents, BASE_ENTITY_TO_EDICT_SLOT);
        edict_field(&decode_at(convert, 32), ENTITY_ARGUMENT)
            .ok_or("the entity's index was not found (different game build?)")
    }
}

/// `CCollisionEvent::FluidEndTouch` in the server module at `base`, the offset of
/// `CBaseEntity::m_iEFlags`, and `CBaseEntity::OnEntityEvent`'s vtable slot.
pub(crate) unsafe fn find_fluid_end_touch(
    base: *const u8,
) -> Result<(*mut u8, usize, usize), &'static str> {
    unsafe {
        let matches = scan_sig_all(base, CLEAR_TOUCHING_FLUID_SIG)?;
        let (at, (flags, event)) = only(
            matches
                .into_iter()
                .filter_map(|at| Some((at, fluid_layout(&decode_at(at, END_TOUCH_TAIL))?))),
        )?;
        Ok((function_start(base, at)?, flags, event))
    }
}

/// `CCollisionEvent::FluidStartTouch` in the server module at `base`: what sets the flag in
/// `CBaseEntity::m_iEFlags`, which is at `flags`.
pub(crate) unsafe fn find_fluid_start_touch(
    base: *const u8,
    flags: usize,
) -> Result<*mut u8, &'static str> {
    unsafe {
        let matches = scan_sig_all(base, SET_TOUCHING_FLUID_SIG)?;
        let at = only(
            matches
                .into_iter()
                .filter(|&at| touching_fluid_set(&decode_at(at, 10)) == Some(flags)),
        )?;
        function_start(base, at)
    }
}

/// `CCollisionEvent::ShouldCollide` in the server module at `base`.
pub(crate) unsafe fn find_should_collide(base: *const u8) -> Result<*mut u8, &'static str> {
    unsafe { function_start(base, scan_sig(base, SHOULD_COLLIDE_SIG)?) }
}

/// Lets a fluid have a negative density. vphysics' solver returns at once `if (density <= 0)`; with
/// this only if it is 0 (or no number): `jae` becomes `je`, one byte. All fluids share the code.
pub(crate) unsafe fn find_density_patch(base: *const u8) -> Result<CodePatch, &'static str> {
    unsafe {
        let matches = scan_sig_all(base, DENSITY_CHECK_SIG)?;
        let jump = only(
            matches
                .into_iter()
                .filter_map(|at| density_check(&decode_at(at, DENSITY_CHECK_LEN))),
        )?;
        Ok(CodePatch::new((jump as *const u8).add(1), vec![0x84]))
    }
}

/// `CBaseEntity::FireBullets` in the server module at `base`.
pub(crate) unsafe fn find_fire_bullets(
    base: *const u8,
    sig: &str,
) -> Result<*mut u8, &'static str> {
    unsafe { function_start(base, scan_sig(base, sig)?) }
}
