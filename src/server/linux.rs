// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;

/// Linux vtables have two destructor slots, so the later slots are one higher.
pub(crate) const CREATE_FLUID_SLOT: usize = 12;

pub(crate) const DESTROY_FLUID_SLOT: usize = 13;

pub(crate) const BASE_ENTITY_TO_EDICT_SLOT: usize = 5;

pub(crate) const ENTITY_ARGUMENT: iced_x86::Register = iced_x86::Register::RSI;

pub(crate) const GET_OBJECT_LIST_SLOT: usize = 48;

pub(crate) const GET_TEMP_ENTS_SLOT: usize = 33;

pub(crate) const GET_DENSITY_SLOT: usize = 5;

pub(crate) const OBJ_IS_STATIC_SLOT: usize = 2;

pub(crate) const OBJ_SET_CALLBACK_FLAGS_SLOT: usize = 0xb8 / 8;

pub(crate) const OBJ_GET_CALLBACK_FLAGS_SLOT: usize = 0xc0 / 8;

pub(crate) const OBJ_GET_GAME_DATA_SLOT: usize = 0x90 / 8;

pub(crate) const BUBBLE_TRAIL_SIG: &str = linux_sigs::BUBBLE_TRAIL_SIG;

pub(crate) const FIRE_BULLETS_SIG: &str = linux_sigs::FIRE_BULLETS_SIG;
