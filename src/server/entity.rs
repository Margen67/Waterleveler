// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `CBaseEntity::m_pPev`'s offset, from `find_edict`.
pub(crate) static EDICT: AtomicUsize = AtomicUsize::new(0);

/// The index of a `CBaseEntity`, read as the engine's `ENTINDEX` does: from the edict that
/// `m_pPev` points at.
unsafe fn entity_index(this: *const u8) -> Option<i32> {
    const EDICT_INDEX: usize = 6;
    unsafe {
        let pev = this
            .add(EDICT.load(Ordering::Relaxed))
            .cast::<*const u8>()
            .read();
        (!pev.is_null()).then(|| i32::from(pev.add(EDICT_INDEX).cast::<i16>().read()))
    }
}

engine_abi_item! {
/// The replacement for `CBaseEntity::SetWaterLevel`, in the engine's calling
/// convention (see `engine_fn!`).
pub(crate) unsafe fn hook_set_water_level(this: *mut c_void, level: c_int) {
    unsafe {
        let original: engine_fn!((*mut c_void, c_int)) =
            std::mem::transmute(TRAMPOLINE.load(Ordering::Relaxed));
        let mut level = level;
        if !this.is_null() {
            if let Some(idx) = entity_index(this as *const u8) {
                // A lock-free table lookup: never blocks inside an engine callback.
                if let Some(o) = override_get(idx) {
                    level = c_int::from(o);
                    bump(&HITS);
                }
            }
        }
        original(this, level);
    }
}
}
