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

use crate::*;
use gmod::lua::State;

const MAX_JUMP: usize = 6;
const NOP: u8 = 0x90;
const JMP_REL32: u8 = 0xE9;

/// Where the jump is and the bytes it had.
static PATCH: Mutex<Option<(usize, usize, [u8; MAX_JUMP])>> = Mutex::new(None);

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
                    *PATCH.lock_unpoisoned() = Some((jump as usize, len, original));
                    return Ok(());
                }
                Err(e) => why = e,
            }
        }
        Err(why)
    }
}

/// `draw` false stops the specks (needs a successful `install_fleck_patch`).
pub(crate) unsafe fn set_flecks(draw: bool) -> Result<(), &'static str> {
    unsafe {
        let Some((at, len, original)) = *PATCH.lock_unpoisoned() else {
            return Err("the fleck patch is not installed");
        };
        let mut bytes = original;
        if !draw {
            if len == 6 {
                // jcc rel32 (0F 8x disp32) -> nop; jmp disp32 (one byte shorter, so the
                // displacement stays the same).
                bytes[0] = NOP;
                bytes[1] = JMP_REL32;
            } else {
                bytes[..len].fill(NOP);
            }
        }
        let p = at as *mut u8;
        let Some(old) = (PLATFORM.make_writable)(p, len) else {
            return Err("could not make the client library writable");
        };
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, len);
        (PLATFORM.restore_protect)(p, len, old);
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
/// client library has no patch for it.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_flecks(l: State) -> i32 {
    unsafe {
        let ok = set_flecks(l.get_boolean(1)).is_ok();
        l.push_boolean(ok);
        1
    }
}
