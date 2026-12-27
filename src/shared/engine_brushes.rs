// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// The volumes as brushes in the engine's own collision data, so that the engine answers point
// queries and traces for them itself. Each realm does this for its own volume list, except the
// client of a listen server's host, which shares the server's collision data.

use super::collision::{add_brushes, AddedBrushes, CollisionData};
use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};

struct Engine {
    data: *mut CollisionData,
    current: Option<AddedBrushes>,
    /// The set before `current`, kept while another thread may still be reading it.
    retired: Option<AddedBrushes>,
}

// The pointer is to the engine's data, which only the Lua thread changes.
unsafe impl Send for Engine {}

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

/// Whether this module's volumes go into the engine.
static ENABLED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
unsafe fn find_collision_data() -> Result<*mut CollisionData, &'static str> {
    use super::collision::COLLISION_DATA_SIG;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
    unsafe {
        let base = GetModuleHandleA(c"engine.dll".as_ptr().cast()) as *const u8;
        if base.is_null() {
            return Err("engine.dll is not loaded");
        }
        let at = scan_sig(base, COLLISION_DATA_SIG)?;
        let rip = |disp: usize, next: usize| {
            at.wrapping_add(next)
                .wrapping_offset(at.add(disp).cast::<i32>().read_unaligned() as isize)
        };
        let data = rip(34, 38).cast::<CollisionData>();
        if rip(8, 13) != std::ptr::addr_of_mut!((*data).nodes.count).cast() {
            return Err("the collision data is laid out differently in this build");
        }
        Ok(data)
    }
}

#[cfg(target_os = "linux")]
unsafe fn find_collision_data() -> Result<*mut CollisionData, &'static str> {
    use super::collision::linux_collision_slot;
    unsafe {
        let base = os::engine_base();
        if base.is_null() {
            return Err("the engine library is not loaded");
        }
        let at = scan_sig(base, linux_sigs::COLLISION_DATA_SIG)?;
        Ok(os::resolve_global(linux_collision_slot(at)?) as *mut CollisionData)
    }
}

/// Finds the engine's collision data. Nothing is added until `enable`.
pub(crate) unsafe fn open() -> Result<(), &'static str> {
    let data = unsafe { find_collision_data() }?;
    *ENGINE.lock_unpoisoned() = Some(Engine {
        data,
        current: None,
        retired: None,
    });
    Ok(())
}

/// Why the last `sync` left volumes out of the engine; empty if it did not.
static PROBLEM: Mutex<String> = Mutex::new(String::new());

pub(crate) fn problem() -> String {
    PROBLEM.lock_unpoisoned().clone()
}

/// Whether the engine's collision data was found.
pub(crate) fn available() -> bool {
    ENGINE.lock_unpoisoned().is_some()
}

/// Whether this module's volumes go into the engine, applied to those it already has.
pub(crate) fn enable(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    let volumes = volumes();
    sync(&volumes);
}

/// Takes the brushes out and forgets the engine.
pub(crate) fn close() {
    enable(false);
    *ENGINE.lock_unpoisoned() = None;
}

/// How many brushes are in the engine now.
pub(crate) fn count() -> usize {
    ENGINE
        .lock_unpoisoned()
        .as_ref()
        .and_then(|engine| engine.current.as_ref())
        .map_or(0, AddedBrushes::count)
}

/// Makes the engine's brushes match `list`. Called for every change to the volumes.
// The lock is held for the whole swap.
#[allow(clippy::significant_drop_tightening)]
pub(crate) fn sync(list: &VolumeList) {
    let mut engine = ENGINE.lock_unpoisoned();
    let Some(engine) = engine.as_mut() else {
        return;
    };
    // SAFETY: the data was found in the loaded engine, and only the Lua thread changes it.
    unsafe {
        if let Some(old) = engine.current.take() {
            old.remove();
            engine.retired = Some(old);
        }
        let d = &*engine.data;
        let map_loaded = d.nodes.count > 0 && d.brushes.count > 0;
        if !ENABLED.load(Ordering::Relaxed) || list.is_empty() || !map_loaded {
            return;
        }
        // A box volume has no hull of its own.
        let boxes: Vec<Option<Hull>> = list
            .iter()
            .map(|v| {
                v.hull
                    .is_none()
                    .then(|| Hull::from_box(v.min, v.max))
                    .flatten()
            })
            .collect();
        let wanted: Vec<(&Hull, Contents)> = list
            .iter()
            .zip(&boxes)
            .filter_map(|(v, made)| Some((v.hull.as_deref().or(made.as_ref())?, v.contents)))
            .collect();
        let problem = &mut *PROBLEM.lock_unpoisoned();
        problem.clear();
        match add_brushes(engine.data, &wanted) {
            Ok(added) => {
                if added.count() < wanted.len() {
                    *problem = format!(
                        "{} of {} volumes are not in the engine (outside the map, or no room)",
                        wanted.len() - added.count(),
                        wanted.len()
                    );
                }
                engine.current = Some(added);
            }
            Err(why) => *problem = format!("volumes not added to the engine: {why}"),
        }
    }
}
