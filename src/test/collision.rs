// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use crate::shared::collision::*;

const NONE: Side = Side {
    plane: std::ptr::null(),
    surface: 0xffff,
    bevel: 0,
};

fn array<T>(values: Vec<T>) -> Array<T> {
    Array {
        count: values.len() as i32,
        data: Box::leak(values.into_boxed_slice()).as_mut_ptr(),
    }
}

const fn leaf(contents: i32, first_brush: u16, num_brushes: u16) -> Leaf {
    Leaf {
        contents,
        cluster: 0,
        area_flags: 0,
        first_brush,
        num_brushes,
        disp_start: 0,
        disp_count: 0,
    }
}

/// A map of two empty leaves split at x = 0 (leaf 1 in front), after the solid leaf 0.
/// Fills `data` the way the engine's loader would.
fn fill(data: &mut CollisionData) {
    let planes = array(vec![Plane {
        normal: [1.0, 0.0, 0.0],
        dist: 0.0,
        kind: 0,
        signbits: 0,
    }]);
    data.nodes = array(vec![Node {
        plane: planes.data,
        children: [-2, -3],
    }]);
    data.root = data.nodes.data;
    data.planes = planes;
    data.leafs = array(vec![leaf(1, 0, 0), leaf(0, 0, 1), leaf(0, 1, 0)]);
    // One brush already in leaf 1, with no sides and no contents.
    data.brushes = array(vec![Brush {
        contents: 0,
        sides: 0,
        first_side: 0,
    }]);
    data.leaf_brushes = array(vec![0]);
    data.sides = array(vec![NONE]);
}

const fn empty() -> CollisionData {
    // SAFETY: integers, and null pointers.
    unsafe { std::mem::zeroed() }
}

fn water_box(lo: [f32; 3], hi: [f32; 3]) -> Hull {
    let points: Vec<[f32; 3]> = (0..8u8)
        .map(|i| [0, 1, 2].map(|k| if (i >> k) & 1 == 0 { lo[k] } else { hi[k] }))
        .collect();
    Hull::from_points(&points).unwrap().0
}

fn lists(data: &CollisionData) -> Vec<Vec<u16>> {
    (0..data.leafs.count as usize)
        .map(|i| unsafe {
            let leaf = *data.leafs.data.add(i);
            (0..usize::from(leaf.num_brushes))
                .map(|k| {
                    *data
                        .leaf_brushes
                        .data
                        .add(usize::from(leaf.first_brush) + k)
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_brush_goes_in_the_leaves_it_touches_and_comes_out_again() {
    let mut data = empty();
    fill(&mut data);
    let (brushes, list) = (data.brushes.data, data.leaf_brushes.data);
    for (lo_x, expected) in [
        (-32.0, [vec![], vec![0, 1], vec![1]]),
        (8.0, [vec![], vec![0, 1], vec![]]),
    ] {
        let hull = water_box([lo_x, -32.0, 0.0], [32.0, 32.0, 64.0]);
        let added = unsafe { add_brushes(&raw mut data, &[(&hull, Contents::WATER)]) }.unwrap();
        assert_eq!(lists(&data), expected);
        assert_eq!(added.count(), 1);
        assert_eq!((data.brushes.count, data.sides.count), (2, 7));
        // Water must not be in the leaves' own contents.
        assert!((1..3).all(|i| unsafe { (*data.leafs.data.add(i)).contents } == 0));
        assert!(unsafe { added.remove() });
        assert_eq!(lists(&data), [vec![], vec![0], vec![]]);
        assert_eq!((data.brushes.data, data.leaf_brushes.data), (brushes, list));
    }
}

#[test]
fn several_brushes_go_in_together_and_one_outside_the_map_is_left_out() {
    let mut data = empty();
    fill(&mut data);
    // Leaf 0 is the solid one: a box that only reaches it is in no leaf of the map.
    unsafe { (*data.nodes.data).children = [-2, -1] };
    let front = water_box([8.0, -32.0, 0.0], [32.0, 32.0, 64.0]);
    let outside = water_box([-32.0, -32.0, 0.0], [-8.0, 32.0, 64.0]);
    let above = water_box([8.0, -32.0, 96.0], [32.0, 32.0, 128.0]);
    let added = unsafe {
        add_brushes(
            &raw mut data,
            &[
                (&front, Contents::WATER),
                (&outside, Contents::WATER),
                (&above, Contents::SLIME),
            ],
        )
    }
    .unwrap();
    assert_eq!(added.count(), 2);
    assert_eq!(lists(&data), [vec![], vec![0, 1, 2], vec![]]);
    let brushes = unsafe { std::slice::from_raw_parts(data.brushes.data, 3) };
    assert_eq!(brushes[2].contents, Contents::SLIME.bits());
    assert_eq!(brushes[2].first_side, 7);
    assert_eq!(data.sides.count, 13);
    // The second brush's planes follow the first's: its top is at z = 128.
    let top = unsafe { &*(*data.sides.data.add(7 + 5)).plane };
    assert_eq!((top.normal, top.dist), ([0.0, 0.0, 1.0], 128.0));
    assert!(unsafe { added.remove() });
    assert_eq!(lists(&data), [vec![], vec![0], vec![]]);
}

#[test]
fn leaves_with_the_same_brushes_share_them() {
    let mut data = empty();
    fill(&mut data);
    data.leafs = array(vec![leaf(1, 0, 0), leaf(0, 0, 1), leaf(0, 1, 1)]);
    data.leaf_brushes = array(vec![0, 0]);
    let across = water_box([-32.0, -32.0, 0.0], [32.0, 32.0, 64.0]);
    let added = unsafe { add_brushes(&raw mut data, &[(&across, Contents::WATER)]) }.unwrap();
    assert_eq!(lists(&data), [vec![], vec![0, 1], vec![0, 1]]);
    assert_eq!(
        data.leaf_brushes.count,
        2 + 2,
        "one run, after the map's own"
    );
    assert!(unsafe { added.remove() });
    assert_eq!(lists(&data), [vec![], vec![0], vec![0]]);
}

#[test]
fn brushes_that_do_not_fit_are_left_out() {
    let mut data = empty();
    fill(&mut data);
    // Leaf 1 already lists all but two of the entries a leaf's 16-bit index can start.
    let full = u16::MAX - 1;
    data.leafs = array(vec![leaf(1, 0, 0), leaf(0, 0, full), leaf(0, 0, 0)]);
    data.leaf_brushes = array(vec![0; usize::from(full)]);
    let front = water_box([8.0, -32.0, 0.0], [32.0, 32.0, 64.0]);
    let back = water_box([-32.0, -32.0, 0.0], [-8.0, 32.0, 64.0]);
    // The third brush makes leaf 1's run so long that leaf 2's would start past the last index.
    let wanted = [
        (&front, Contents::WATER),
        (&back, Contents::WATER),
        (&front, Contents::WATER),
    ];
    let added = unsafe { add_brushes(&raw mut data, &wanted) }.unwrap();
    assert_eq!(added.count(), 2);
    assert_eq!(lists(&data)[2], [2]);
    assert_eq!(
        unsafe { (*data.leafs.data.add(1)).num_brushes },
        u16::MAX,
        "the first brush, after the map's own"
    );
    assert!(unsafe { added.remove() });
    assert_eq!(data.leaf_brushes.count, i32::from(full));
}

#[test]
fn a_brush_is_not_removed_from_another_map() {
    let mut data = empty();
    fill(&mut data);
    let hull = water_box([8.0, 0.0, 0.0], [32.0, 32.0, 64.0]);
    let added = unsafe { add_brushes(&raw mut data, &[(&hull, Contents::WATER)]) }.unwrap();
    fill(&mut data);
    let brushes = data.brushes.data;
    assert!(!unsafe { added.remove() });
    assert_eq!(data.brushes.data, brushes);
}

/// The engine's own `CM_PointContents` over data that `add_brushes` changed.
#[test]
fn the_engine_finds_an_added_brush() {
    let Some(d) = std::env::var("ENGINE_DLL_X64")
        .ok()
        .and_then(|path| std::fs::read(path).ok())
    else {
        eprintln!("ENGINE_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let image = unsafe { map_image_exec(&d, &pe) };
    let code = unsafe { std::slice::from_raw_parts(image, pe.size_of_image) };
    let (at, (data, via_got)) = the_point_contents(code);
    assert!(!via_got);

    // SAFETY: the image is writable and large enough, and the function only reads this data.
    unsafe {
        let data = data as *mut CollisionData;
        fill(&mut *data);
        let point_contents: extern "win64" fn(*const [f32; 3], i32) -> i32 =
            std::mem::transmute(at);
        let ask = |p: [f32; 3]| point_contents(&raw const p, 0);
        let inside = [[-16.0, 0.0, 32.0], [16.0, 0.0, 32.0], [31.0, 31.0, 63.0]];
        let outside = [[48.0, 0.0, 32.0], [-48.0, 0.0, 32.0], [16.0, 0.0, 65.0]];

        let hull = water_box([-32.0, -32.0, 0.0], [32.0, 32.0, 64.0]);
        let added = add_brushes(data, &[(&hull, Contents::WATER)]).unwrap();
        for p in inside {
            assert_eq!(ask(p), Contents::WATER.bits(), "{p:?}");
        }
        for p in outside {
            assert_eq!(ask(p), 0, "{p:?}");
        }
        assert!(added.remove());
        for p in inside {
            assert_eq!(ask(p), 0, "{p:?}");
        }
    }
}

/// `CM_PointContents` and the collision data it names. Every place that calls it and tests the
/// result for currents must give the same (the interface's vtable is empty in a file).
fn the_point_contents(image: &[u8]) -> (usize, (usize, bool)) {
    let mut found: Vec<_> = find_sig(image, "A9 00 00 FC 00")
        .into_iter()
        .filter_map(|test| {
            let walk = point_contents_of(&image[test.checked_sub(64)?..test + 5])?;
            let rva = walk.checked_sub(image.as_ptr() as usize)?;
            let data = collision_data_of(image.get(rva..rva + POINT_CONTENTS_LEN)?).ok()?;
            Some((walk, data))
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    assert_eq!(found.len(), 1, "{found:x?}");
    found[0]
}

/// The Linux engines: `CM_PointContents` names the collision data and finds an added brush in it.
#[test]
fn the_linux_engines_find_an_added_brush() {
    for env in ["ENGINE_SO_X64", "ENGINE_SO_X86_64"] {
        let Some(d) = std::env::var(env)
            .ok()
            .and_then(|path| std::fs::read(path).ok())
        else {
            eprintln!("{env} not set; skipping");
            continue;
        };
        // SAFETY: the mapped image is executable and writable, and the function only reads the
        // data given to it.
        unsafe {
            let (base, size) = map_elf_sized(&d);
            let (at, (slot, via_got)) = the_point_contents(std::slice::from_raw_parts(base, size));
            assert!(elf_is_data(&d, slot - base as usize), "{env}");
            let mut own = empty();
            let data = if via_got {
                (slot as *mut *mut CollisionData).write(&raw mut own);
                &raw mut own
            } else {
                slot as *mut CollisionData
            };
            fill(&mut *data);
            let point_contents: extern "sysv64" fn(*const [f32; 3], i32) -> i32 =
                std::mem::transmute(at);
            let ask = |p: [f32; 3]| point_contents(&raw const p, 0);
            let (inside, outside) = ([16.0, 0.0, 32.0], [48.0, 0.0, 32.0]);
            let hull = water_box([8.0, -32.0, 0.0], [32.0, 32.0, 64.0]);
            let added = add_brushes(data, &[(&hull, Contents::WATER)]).unwrap();
            assert_eq!(ask(inside), Contents::WATER.bits(), "{env}");
            assert_eq!(ask(outside), 0, "{env}");
            assert!(added.remove());
            assert_eq!(ask(inside), 0, "{env}");
        }
    }
}
