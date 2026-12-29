// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::Ordering;

pub(crate) unsafe fn entity_index(this: *const u8) -> Option<i32> {
    unsafe {
        let handle = this
            .add(ENTITY_HANDLE_OFFSET)
            .cast::<u32>()
            .read_unaligned();
        (handle != u32::MAX).then_some((handle & 0x3fff) as i32)
    }
}

pub(crate) const ENTITY_HANDLE_OFFSET: usize = 8;

/// Linux `CBaseEntity::SetWaterLevel`. The offset of `m_nWaterLevel` is wildcarded: it
/// differs between builds.
pub(crate) const SIG: &str = linux_sigs::SIG;

pub(crate) const PHYSENV_SIG: &str = linux_sigs::PHYSENV_SIG;

/// Linux vtables have two destructor slots, so the later slots are one higher.
pub(crate) const CREATE_FLUID_SLOT: usize = 12;

pub(crate) const DESTROY_FLUID_SLOT: usize = 13;

pub(crate) const OBJ_SET_CALLBACK_FLAGS_SLOT: usize = 0xb8 / 8;

pub(crate) const OBJ_GET_CALLBACK_FLAGS_SLOT: usize = 0xc0 / 8;

pub(crate) const FLUID_END_TOUCH_SIG: &str = linux_sigs::FLUID_END_TOUCH_SIG;

pub(crate) const OBJ_GET_GAME_DATA_SLOT: usize = 0x90 / 8;

pub(crate) const ENTITY_EFLAGS_OFFSET: usize = 0x1c0;

pub(crate) const ENTITY_EVENT_SLOT: usize = 0x2f0 / 8;

pub(crate) const BUBBLE_TRAIL_SIG: &str = linux_sigs::BUBBLE_TRAIL_SIG;

pub(crate) const FIRE_BULLETS_SIG: &str = linux_sigs::FIRE_BULLETS_SIG;

pub(crate) const DISPATCH_EFFECT_SIG: &str = linux_sigs::DISPATCH_EFFECT_SIG;

pub(crate) unsafe fn learn_fluid_layout(at: *const u8) -> Result<(), &'static str> {
    unsafe {
        let (flags, event_slot) = fluid_layout_via_load(&decode_match(at, FLUID_END_TOUCH_SIG))?;
        EFLAGS_OFFSET.store(flags, Ordering::SeqCst);
        EVENT_SLOT.store(event_slot, Ordering::SeqCst);
        Ok(())
    }
}
