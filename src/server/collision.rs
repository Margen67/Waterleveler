// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// The experiment on the `collision-brush` branch: one water box that the engine itself sees,
// with no volume behind it, so none of the hooks answer for it.

use crate::shared::collision::{add_brush, AddedBrush, CollisionData};
use crate::*;
use gmod::lua::State;

static ADDED: Mutex<Option<AddedBrush>> = Mutex::new(None);

#[cfg(windows)]
unsafe fn find_collision_data() -> Result<*mut CollisionData, &'static str> {
    use crate::shared::collision::COLLISION_DATA_SIG;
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
    use crate::shared::collision::linux_collision_slot;
    unsafe {
        let base = os::engine_base();
        if base.is_null() {
            return Err("the engine library is not loaded");
        }
        let at = scan_sig(base, linux_sigs::COLLISION_DATA_SIG)?;
        Ok(os::resolve_global(linux_collision_slot(at)?) as *mut CollisionData)
    }
}

unsafe fn collision_data() -> Result<*mut CollisionData, &'static str> {
    unsafe {
        let data = find_collision_data()?;
        if (*data).nodes.count <= 0 || (*data).brushes.count <= 0 {
            return Err("no map is loaded");
        }
        Ok(data)
    }
}

/// Removes the box, if there is one. False if there was none or its map is gone.
pub(crate) fn remove_test_brush() -> bool {
    // SAFETY: only the server's Lua thread changes the collision data.
    ADDED
        .lock_unpoisoned()
        .take()
        .is_some_and(|added| unsafe { added.remove() })
}

unsafe fn add_box(lo: [f32; 3], hi: [f32; 3]) -> Result<usize, &'static str> {
    let points: Vec<[f32; 3]> = (0..8u8)
        .map(|i| [0, 1, 2].map(|k| if (i >> k) & 1 == 0 { lo[k] } else { hi[k] }))
        .collect();
    let (hull, _, _) = Hull::from_points(&points)?;
    remove_test_brush();
    unsafe {
        let added = add_brush(collision_data()?, &hull, Contents::WATER)?;
        let leafs = added.leaf_count();
        *ADDED.lock_unpoisoned() = Some(added);
        Ok(leafs)
    }
}

/// `waterlevelercore.AddBrush(x1, y1, z1, x2, y2, z2)` -> leaves it is in | nil, err
/// Replaces the previous test box.
#[gmod::lua_function]
pub(crate) unsafe fn l_add_brush(l: State) -> i32 {
    unsafe {
        let v: [f32; 6] = std::array::from_fn(|i| l.to_number(i as i32 + 1) as f32);
        if v.iter().any(|c| !c.is_finite()) {
            return fail(l, "AddBrush needs 6 finite numbers: x1, y1, z1, x2, y2, z2");
        }
        let lo = [v[0].min(v[3]), v[1].min(v[4]), v[2].min(v[5])];
        let hi = [v[0].max(v[3]), v[1].max(v[4]), v[2].max(v[5])];
        match add_box(lo, hi) {
            Ok(leafs) => {
                l.push_number(leafs as f64);
                1
            }
            Err(why) => fail(l, why),
        }
    }
}

/// `waterlevelercore.RemoveBrush()` -> whether there was a box to remove
#[gmod::lua_function]
pub(crate) unsafe fn l_remove_brush(l: State) -> i32 {
    unsafe {
        l.push_boolean(remove_test_brush());
        1
    }
}
