// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::Ordering;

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
