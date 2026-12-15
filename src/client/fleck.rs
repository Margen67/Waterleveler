// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! The floating specks underwater are `fleck_cement` particles that
//! `C_BasePlayer::CreateWaterEffects` spawns every frame while the player's water level is
//! 3. The function starts with `if (GetWaterLevel() < 3) { m_bResampleWaterSurface = true;
//! return; }`, compiled as a `jae` over the early return. Turning that `jae` into two NOPs
//! makes every level take the early return: no specks, and the emitter state is resampled
//! when the option is switched back on.

use crate::*;
use gmod::lua::State;

/// Length of the `jae rel8` (`73 xx`) at the end of the signature.
const JAE_LEN: usize = 2;
const JAE_OPCODE: u8 = 0x73;
const NOP: u8 = 0x90;

/// Where the `jae` is and the displacement byte it had.
static PATCH: Mutex<Option<(usize, u8)>> = Mutex::new(None);

/// Finds the check in client.dll. Does not change anything.
pub(crate) unsafe fn install_fleck_patch(base: *const u8) -> Result<(), &'static str> {
    unsafe {
        if base.is_null() {
            return Err("client.dll is not loaded");
        }
        let sig = FLECK_SIG.ok_or("no signature for this platform")?;
        let start = scan_sig(base, sig)?;
        // The signature is the function start up to and including the jae.
        let jae = start.add(sig.split_whitespace().count() - JAE_LEN);
        if *jae != JAE_OPCODE {
            return Err("the check is not a jae");
        }
        *PATCH.lock_unpoisoned() = Some((jae as usize, *jae.add(1)));
        Ok(())
    }
}

/// `draw` false stops the specks (needs a successful `install_fleck_patch`).
pub(crate) unsafe fn set_flecks(draw: bool) -> Result<(), &'static str> {
    unsafe {
        let Some((at, disp)) = *PATCH.lock_unpoisoned() else {
            return Err("the fleck patch is not installed");
        };
        let p = at as *mut u8;
        let bytes = if draw { [JAE_OPCODE, disp] } else { [NOP, NOP] };
        let Some(old) = (PLATFORM.make_writable)(p, JAE_LEN) else {
            return Err("could not make client.dll writable");
        };
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, JAE_LEN);
        (PLATFORM.restore_protect)(p, JAE_LEN, old);
        Ok(())
    }
}

/// Gives the check back and forgets it.
pub(crate) unsafe fn remove_fleck_patch() {
    unsafe {
        let _ = set_flecks(true);
        *PATCH.lock_unpoisoned() = None;
    }
}

/// `waterlevelercore.SetFlecks(draw)` -> bool: false stops the fleck particles that
/// float in the water while fully submerged; true brings them back. False result: this
/// client.dll has no patch for it.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_flecks(l: State) -> i32 {
    unsafe {
        let ok = set_flecks(l.get_boolean(1)).is_ok();
        l.push_boolean(ok);
        1
    }
}
