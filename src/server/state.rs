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
/// the map, and what vphysics itself gives every fluid for the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FluidSettings {
    /// kg/m³.
    pub density: f32,
    pub damping: f32,
    pub current: [f32; 3],
    pub friction: f32,
    pub torque: f32,
    pub viscosity: f32,
    pub viscosity_input: f32,
    pub ball_damping: f32,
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
            friction: 0.05,
            torque: 0.01,
            viscosity: 0.0,
            viscosity_input: 0.1,
            ball_damping: 0.01,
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
/// materials are 150 kg/m³, so 3000 is safe for all of them. At 0 vphysics leaves the objects in
/// the fluid alone: no buoyancy, drag or current. It does the same below 0, where a negative
/// density would do nothing it says, so that is refused.
const DENSITIES: std::ops::RangeInclusive<f32> = 0.0..=3000.0;

/// An object drags some of the fluid along: `viscosity_input` is how fast that fluid takes on the
/// object's motion, `viscosity` how fast it comes to rest again. With a negative viscosity it
/// speeds up instead, exponentially: at -0.2 vphysics overflowed and crashed within minutes, at
/// -0.1 an hour of moving objects did not get there.
const VISCOSITIES: std::ops::RangeInclusive<f32> = -0.1..=10.0;
const VISCOSITY_INPUTS: std::ops::RangeInclusive<f32> = -10.0..=10.0;

impl FluidSettings {
    /// Refuses what vphysics ignores or what crashes it.
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        // Not a number fails the ranges too.
        if !DENSITIES.contains(&self.density) {
            return Err("density must be from 0 to 3000 kg/m\u{b3}");
        }
        if !VISCOSITIES.contains(&self.viscosity) {
            return Err("viscosity must be from -0.1 to 10");
        }
        if !VISCOSITY_INPUTS.contains(&self.viscosity_input) {
            return Err("viscosity input must be from -10 to 10");
        }
        // The dragged fluid moves against the object then, and must come to rest at least as fast.
        if self.viscosity_input < 0.0 && self.viscosity < -self.viscosity_input {
            return Err("a viscosity input below 0 needs a viscosity at least as large");
        }
        let rest = [self.damping, self.friction, self.torque, self.ball_damping];
        if !rest.iter().chain(&self.current).all(|n| n.is_finite()) {
            return Err("fluid settings must be finite numbers");
        }
        Ok(())
    }
}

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
