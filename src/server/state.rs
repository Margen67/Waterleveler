// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// The settings of a fluid controller (`fluidparams_t`) besides its surface plane.
///
/// The defaults are what a map's water brush gets: damping 0.01 and the liquid's density from
/// the map, and vphysics' own torque factor (0.01), viscosity (0) and no aerodynamics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FluidSettings {
    /// kg/m³.
    pub density: f32,
    pub damping: f32,
    pub current: [f32; 3],
    pub torque: f32,
    pub viscosity: f32,
    pub aerodynamics: bool,
    /// `Contents::WATER` or `Contents::SLIME`.
    pub contents: Contents,
}

impl Default for FluidSettings {
    fn default() -> Self {
        Self {
            density: WATER_DENSITY,
            damping: 0.01,
            current: [0.0; 3],
            torque: 0.01,
            viscosity: 0.0,
            aerodynamics: false,
            contents: Contents::WATER,
        }
    }
}

/// The densities of the game's `water` and `slime` surface materials, in kg/m³.
pub(crate) const WATER_DENSITY: f32 = 1000.0;
pub(crate) const SLIME_DENSITY: f32 = 2000.0;

/// The densities a fluid may have. vphysics' buoyancy becomes unstable (objects are thrown out)
/// when the fluid is about 25 times as dense as the object or more; the game's lightest
/// materials are 150 kg/m³, so 3000 is safe for all of them.
pub(crate) const DENSITIES: std::ops::RangeInclusive<f32> = 1.0..=3000.0;

/// How many entity indices the override table covers: the 14 bits of an entity handle's index
/// (Windows edict indices are far below that).
pub(crate) const MAX_ENTITIES: usize = 1 << 14;

/// Marks an entity without an override.
const NO_OVERRIDE: u8 = u8::MAX;

/// Entity index -> overridden water level (0..=3) or `NO_OVERRIDE`. A dense table of atomics,
/// so the water-level hook (called for every entity) never takes a lock.
static LEVELS: [AtomicU8; MAX_ENTITIES] = [const { AtomicU8::new(NO_OVERRIDE) }; MAX_ENTITIES];

/// How many entities have an override, so clearing them can stop early.
pub(crate) static OVERRIDE_COUNT: AtomicUsize = AtomicUsize::new(0);

fn slot(idx: i32) -> Option<&'static AtomicU8> {
    usize::try_from(idx).ok().and_then(|i| LEVELS.get(i))
}

/// Overrides `idx`'s water level. Returns false if the index is outside the table.
pub(crate) fn override_set(idx: i32, level: u8) -> bool {
    let Some(slot) = slot(idx) else {
        return false;
    };
    if slot.swap(level, Ordering::Relaxed) == NO_OVERRIDE {
        OVERRIDE_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    true
}

pub(crate) fn override_get(idx: i32) -> Option<u8> {
    slot(idx)
        .map(|s| s.load(Ordering::Relaxed))
        .filter(|&l| l != NO_OVERRIDE)
}

/// Returns whether there was an override to remove.
pub(crate) fn override_remove(idx: i32) -> bool {
    let removed = slot(idx).is_some_and(|s| s.swap(NO_OVERRIDE, Ordering::Relaxed) != NO_OVERRIDE);
    if removed {
        OVERRIDE_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    removed
}

pub(crate) fn override_clear() {
    for idx in 0..MAX_ENTITIES {
        if OVERRIDE_COUNT.load(Ordering::Relaxed) == 0 {
            break;
        }
        override_remove(idx as i32);
    }
}
