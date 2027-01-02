// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Every function of the module at `base` that looks like `WaterMove`, with the base velocity's
/// offset. The game's own vtable is empty in a file, so all functions with the subtraction are tried.
unsafe fn water_moves(base: *const u8, size: usize) -> Vec<(usize, usize)> {
    unsafe {
        let mut starts: Vec<usize> = ["F3 0F 5C ?? ?? ?? 00 00", "F3 ?? 0F 5C ?? ?? ?? 00 00"]
            .iter()
            .flat_map(|sig| scan_sig_all(base, sig).unwrap())
            .filter_map(|at| function_start(base, at).ok())
            .map(|f| f as usize)
            .collect();
        starts.sort_unstable();
        starts.dedup();
        let end = base as usize + size;
        let read = |at: usize| {
            (base as usize..end - 4)
                .contains(&at)
                .then(|| (at as *const f32).read_unaligned())
        };
        starts
            .iter()
            .enumerate()
            .filter_map(|(i, &f)| {
                let next = starts.get(i + 1).copied().unwrap_or(end);
                find_water_move(&[f], next, read)
                    .ok()
                    .map(|(_, base)| (f, base))
            })
            .collect()
    }
}

#[test]
fn water_move_is_found_in_every_module() {
    let mut images = Vec::new();
    for (name, d) in [("server.dll", server_dll()), ("client.dll", client_dll())] {
        if let Some(d) = d {
            let pe = parse_pe(&d);
            images.push((name, unsafe { map_image_exec(&d, &pe) }, pe.size_of_image));
        }
    }
    for build in &BUILDS {
        for (name, d) in [("server.so", build.server()), ("client.so", build.client())] {
            if let Some(d) = d {
                let (base, size) = unsafe { map_elf_sized(&d) };
                images.push((name, base, size));
            }
        }
    }
    for (name, base, size) in images {
        let want = match name {
            "server.dll" => 0x2d0,
            "client.dll" => 0x1d8,
            "server.so" => 0x2f8,
            _ => 0x1c8,
        };
        let found = unsafe { water_moves(base, size) };
        assert_eq!(found.len(), 1, "{name}: {found:x?}");
        assert_eq!(found[0].1, want, "{name}");
    }
}

fn flowing(id: u32, min: [f32; 3], max: [f32; 3], current: [f32; 3]) -> Volume {
    Volume {
        current,
        flow: current,
        ..water(id, min, max)
    }
}

#[test]
fn overlapping_currents_do_not_add_up() {
    let mut list = VolumeList::new();
    list.list
        .push(flowing(1, [0.0; 3], [100.0; 3], [50.0, -20.0, 0.0]));
    list.list.push(flowing(
        2,
        [50.0, 0.0, 0.0],
        [150.0, 100.0, 100.0],
        [30.0, 40.0, -10.0],
    ));
    list.list.push(water(3, [0.0; 3], [200.0; 3]));
    let at = |x: f32| list.flow_at(&[[x, 50.0, 50.0]]);
    assert_eq!(at(25.0), [50.0, -20.0, 0.0]);
    assert_eq!(at(75.0), [50.0, 20.0, -10.0]);
    assert_eq!(at(125.0), [30.0, 40.0, -10.0]);
    assert_eq!(at(175.0), [0.0; 3], "still water");
    assert_eq!(at(500.0), [0.0; 3]);
    // The first point that is in a current decides.
    assert_eq!(list.flow_at(&[[500.0; 3], [25.0; 3]]), [50.0, -20.0, 0.0]);
}

/// `WaterMove` as far as the hook is concerned: friction halves the velocity, and the player moves
/// by it and the base velocity.
#[repr(C)]
struct FakeMovement {
    vtable: usize,
    player: *mut FakePlayer,
    mv: *mut FakeMove,
}
#[repr(C)]
struct FakePlayer {
    unrelated: [f32; 8],
    base_velocity: [f32; 3],
}
#[repr(C)]
struct FakeMove {
    unrelated: [u8; 0x40],
    velocity: [f32; 3],
    more: [u8; 0x4c],
    origin: [f32; 3],
}

static WATER_MOVES: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn fake_water_move(this: *mut u8) {
    WATER_MOVES.fetch_add(1, Ordering::SeqCst);
    unsafe {
        let this = &*this.cast::<FakeMovement>();
        for i in 0..3 {
            (*this.mv).velocity[i] *= 0.5;
            (*this.mv).origin[i] += (*this.mv).velocity[i] + (*this.player).base_velocity[i];
        }
    }
}

#[test]
fn a_swimmer_drifts_at_exactly_the_current() {
    let _g = TEST_LOCK.lock_unpoisoned();
    volumes().clear();
    WATER_MOVE.store(fake_water_move as *const () as usize, Ordering::SeqCst);
    BASE_VELOCITY.store(
        std::mem::offset_of!(FakePlayer, base_velocity),
        Ordering::SeqCst,
    );
    // How far a player at `origin` goes in the last of some ticks, and their velocity after it.
    // With `touching`, each tick ends as when a physics object is touched: the velocity is
    // replaced by how the player really moved.
    let swim = |origin: [f32; 3], touching: bool| {
        let push = if touching { 0.0 } else { 5.0 };
        let mut player = FakePlayer {
            unrelated: [0.0; 8],
            base_velocity: [push, 0.0, 0.0],
        };
        let mut mv = FakeMove {
            unrelated: [0; 0x40],
            velocity: [0.0; 3],
            more: [0; 0x4c],
            origin,
        };
        let mut moved = [0.0; 3];
        for _ in 0..40 {
            mv.origin = origin;
            let mut movement = FakeMovement {
                vtable: 0,
                player: &raw mut player,
                mv: &raw mut mv,
            };
            unsafe { hook_water_move((&raw mut movement).cast()) };
            assert_eq!(player.base_velocity, [push, 0.0, 0.0]);
            moved = [0, 1, 2].map(|i| (mv.origin[i] - origin[i]).round());
            if touching {
                mv.velocity = [0, 1, 2].map(|i| mv.origin[i] - origin[i]);
            }
        }
        (moved, mv.velocity.map(f32::round))
    };
    volumes().list.push(water(7, [0.0; 3], [128.0; 3]));
    let inside = [64.0, 64.0, 32.0];
    let still = ([5.0, 0.0, 0.0], [0.0; 3]);
    let current = [10.0, -20.0, 30.0];
    let carried = ([15.0, -20.0, 30.0], current);
    assert_eq!(swim(inside, false), still);
    assert!(volumes().set_current(7, current));
    assert!(!volumes().set_current(8, [1.0; 3]), "no such volume");
    assert_eq!(swim(inside, false), carried);
    assert_eq!(swim(inside, true), (current, current), "no build-up");
    assert_eq!(swim([64.0, 64.0, -30.0], false), carried, "waist in it");
    assert_eq!(swim([640.0, 64.0, 32.0], false), still, "other water");
    // A dormant volume has no water, so no current; it comes back with it.
    volumes().set_active(7, false);
    assert_eq!(swim(inside, false), still);
    volumes().set_active(7, true);
    assert_eq!(swim(inside, false), carried);
    let turn = [0.0, -1.0, 0.0, 9.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    assert!(volumes().move_to(7, &turn) && !volumes().move_to(8, &turn));
    assert!(
        ANY_CURRENT.load(Ordering::SeqCst),
        "it turned, in a batch or not"
    );
    assert!(volumes().set_current(7, [0.0; 3]));
    assert_eq!(swim(inside, false), still);
    volumes().clear();
    assert!(!ANY_CURRENT.load(Ordering::SeqCst));
    assert_eq!(WATER_MOVES.load(Ordering::SeqCst), 8 * 40);
}

/// Only what really changes the volumes has the engine's brushes built again.
#[test]
fn a_miss_rebuilds_nothing() {
    let _g = TEST_LOCK.lock_unpoisoned();
    // Whether `edit` changed anything, and whether the brushes would be built again for it.
    let edit = |edit: &dyn Fn(&mut VolumesGuard) -> bool| {
        let mut vols = volumes();
        (edit(&mut vols), vols.changed)
    };
    let any_current = || ANY_CURRENT.load(Ordering::SeqCst);
    volumes().clear();
    // 1 is a group of two hulls, and the only one with a current.
    volumes().extend([
        water(1, [0.0; 3], [10.0; 3]),
        water(1, [10.0; 3], [20.0; 3]),
        water(2, [0.0; 3], [10.0; 3]),
    ]);
    assert!(volumes().set_current(1, [5.0, 0.0, 0.0]) && any_current());
    assert_eq!(edit(&|v| v.remove(9)), (false, false));
    assert_eq!(edit(&|v| v.set_active(9, false)), (false, false));
    assert_eq!(edit(&|v| v.set_active(1, true)), (false, false), "it was");
    assert_eq!(edit(&|v| v.set_active(1, false)), (true, true));
    assert_eq!((volumes().len(), any_current()), (1, false));
    assert_eq!(edit(&|v| v.set_active(1, false)), (false, false), "it was");
    assert_eq!(edit(&|v| v.set_active(1, true)), (true, true));
    assert_eq!((volumes().len(), any_current()), (3, true));
    // In a batch the currents are right at once, the brushes only after it.
    volumes().begin_batch();
    assert_eq!(edit(&|v| v.set_active(1, false)), (true, true));
    assert!(!any_current());
    assert_eq!(edit(&|v| v.remove(1)), (true, false), "a dormant one");
    assert_eq!(edit(&|v| v.remove(1)), (false, false));
    volumes().end_batch();
    // Neither does a batch without changes.
    volumes().begin_batch();
    let mut end = volumes();
    end.end_batch();
    assert!(!end.changed);
    drop(end);
    // Only the outer end of batches in each other is one, and an end too many is nothing.
    let rebuilt = || {
        let mut vols = volumes();
        vols.end_batch();
        vols.changed = true;
        vols.batches == 0
    };
    (0..3).for_each(|_| volumes().begin_batch());
    assert_eq!(
        [rebuilt(), rebuilt(), rebuilt(), rebuilt()],
        [false, false, true, true]
    );
    assert_eq!(volumes().len(), 1);
    volumes().clear();
}

/// The vtable entry is replaced, and given back unless something else took it.
#[test]
fn the_vtable_entry_is_given_back() {
    let _g = TEST_LOCK.lock_unpoisoned();
    let mut slot = 0x1234usize;
    let at = &raw mut slot;
    unsafe {
        WATER_MOVE.store(0x1234, Ordering::SeqCst);
        write_entry(at, hook_water_move as *const () as usize).unwrap();
        *ENTRY.lock_unpoisoned() = Some(at as usize);
        remove_currents();
        assert_eq!(at.read(), 0x1234);
        *ENTRY.lock_unpoisoned() = Some(at as usize);
        at.write(0x5678);
        remove_currents();
        assert_eq!(at.read(), 0x5678);
    }
}
