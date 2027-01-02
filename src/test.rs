// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Exact float comparisons are on values the code copies or sets, items sit next to the
// test that uses them.
#![allow(clippy::float_cmp, clippy::items_after_statements)]
use super::*;

mod brush;
mod bubble;
mod collision;
mod decode;
mod effects;
mod fluid;
mod hull;
mod linux;
mod movement;
mod signatures;
mod windows;

/// Tests that touch the shared VOLUMES / hook statics must not interleave.
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// A volume of the given contents.
pub(crate) const fn vol(id: u32, min: [f32; 3], max: [f32; 3], contents: Contents) -> Volume {
    Volume {
        id,
        min,
        max,
        contents,
        hull: None,
        rest: None,
        current: [0.0; 3],
        flow: [0.0; 3],
        materials: None,
    }
}

/// A water volume.
pub(crate) const fn water(id: u32, min: [f32; 3], max: [f32; 3]) -> Volume {
    vol(id, min, max, Contents::WATER)
}

pub(crate) use decode::*;
pub(crate) use linux::*;
pub(crate) use windows::*;
