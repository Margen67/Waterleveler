// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Adds a brush to the engine's loaded collision BSP (the layout is in docs/NOTES.md).

use super::brush::brush_sides;
use super::{Contents, Hull};
use std::collections::{BTreeMap, HashMap};

/// `int CM_PointContents(const Vector&, int headnode)` in the Windows x64 `engine.dll`. It
/// names the collision data twice: `numnodes` in the `cmp` (displacement at +8, the next
/// instruction at +13) and the data itself in the `lea` (displacement at +34, next at +38).
#[cfg(any(windows, test))]
pub(crate) const COLLISION_DATA_SIG: &str = "40 55 48 83 EC 40 83 3D ?? ?? ?? ?? 00 48 8B E9 \
     75 ?? 33 C0 48 83 C4 40 5D C3 48 89 74 24 ?? 48 8D 0D ?? ?? ?? ??";

/// What a match of `linux_sigs::COLLISION_DATA_SIG` names: the collision data itself (dev
/// branch), or the GOT slot holding its address (x86-64 branch), for `resolve_global`.
///
/// # Safety
/// `at` must be a match of the signature.
#[cfg(target_os = "linux")]
pub(crate) unsafe fn linux_collision_slot(at: *const u8) -> Result<usize, &'static str> {
    unsafe {
        let rip = |disp: usize, next: usize| {
            (at as usize + next)
                .wrapping_add_signed(at.add(disp).cast::<i32>().read_unaligned() as isize)
        };
        let slot = rip(3, 7);
        // The `lea` form's second load is rip-relative too, so its offset is checked here.
        if *at == 0x4c
            && rip(31, 35)
                != slot
                    + std::mem::offset_of!(CollisionData, submodels)
                    + std::mem::offset_of!(Array<u8>, data)
        {
            return Err("the collision data is laid out differently in this build");
        }
        Ok(slot)
    }
}

#[repr(C)]
#[derive(Debug)]
pub(crate) struct Array<T> {
    pub(crate) count: i32,
    pub(crate) data: *mut T,
}

impl<T> Clone for Array<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Array<T> {}

impl<T> Array<T> {
    /// # Safety
    /// `data` must point at `count` values.
    unsafe fn as_slice<'a>(self) -> &'a [T] {
        match usize::try_from(self.count) {
            Ok(n) if n > 0 && !self.data.is_null() => unsafe {
                std::slice::from_raw_parts(self.data, n)
            },
            _ => &[],
        }
    }

    /// The engine's view of `values`, which must outlive it.
    const fn of(values: &mut [T]) -> Self {
        Self {
            count: values.len() as i32,
            data: values.as_mut_ptr(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    pub(crate) normal: [f32; 3],
    pub(crate) dist: f32,
    /// 0..2: the normal is that positive axis. 3: any normal.
    pub(crate) kind: u8,
    pub(crate) signbits: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub(crate) plane: *const Plane,
    /// In front of the plane, then behind it. Negative: leaf `-1 - child`.
    pub(crate) children: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Leaf {
    pub(crate) contents: i32,
    pub(crate) cluster: i16,
    pub(crate) area_flags: u16,
    pub(crate) first_brush: u16,
    pub(crate) num_brushes: u16,
    pub(crate) disp_start: u16,
    pub(crate) disp_count: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Brush {
    pub(crate) contents: i32,
    /// -1: a box brush, and `first_side` is its index.
    pub(crate) sides: i32,
    pub(crate) first_side: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    pub(crate) plane: *const Plane,
    /// 0xFFFF: no surface.
    pub(crate) surface: u16,
    pub(crate) bevel: u16,
}

/// The start of the engine's collision data.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct CollisionData {
    pub(crate) root: *mut Node,
    pub(crate) unknown0: [u8; 0x60],
    pub(crate) sides: Array<Side>,
    pub(crate) box_brushes: Array<u8>,
    pub(crate) planes: Array<Plane>,
    pub(crate) nodes: Array<Node>,
    pub(crate) leafs: Array<Leaf>,
    pub(crate) unknown1: [u8; 8],
    pub(crate) leaf_brushes: Array<u16>,
    pub(crate) submodels: Array<u8>,
    pub(crate) brushes: Array<Brush>,
}

const _: () = {
    assert!(std::mem::offset_of!(CollisionData, sides) == 0x68);
    assert!(std::mem::offset_of!(CollisionData, planes) == 0x88);
    assert!(std::mem::offset_of!(CollisionData, leafs) == 0xa8);
    assert!(std::mem::offset_of!(CollisionData, leaf_brushes) == 0xc0);
    assert!(std::mem::offset_of!(CollisionData, brushes) == 0xe0);
    assert!(size_of::<Plane>() == 0x14);
    assert!(size_of::<Node>() == 16 && size_of::<Leaf>() == 16 && size_of::<Side>() == 16);
    assert!(size_of::<Brush>() == 12);
};

/// What `add_brushes` changed, to put it back, and the arrays the engine now reads. Another
/// thread may still be reading them after `remove`, so drop it some time later.
#[derive(Debug)]
pub(crate) struct AddedBrushes {
    data: *mut CollisionData,
    old_sides: Array<Side>,
    old_brushes: Array<Brush>,
    old_leaf_brushes: Array<u16>,
    /// Each leaf's first leaf brush and count, as they were.
    leafs: Vec<(u16, u16)>,
    /// How many brushes went in: those that touch no leaf, or do not fit, are left out.
    count: usize,
    brushes: Vec<Brush>,
    // The engine reads these through raw pointers.
    _planes: Vec<Plane>,
    sides: Vec<Side>,
    leaf_brushes: Vec<u16>,
}

// The pointers are to the engine's data and to the arrays owned here.
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Send for AddedBrushes {}

/// The leaves of the world that the box touches, without the solid leaf 0.
#[allow(clippy::suboptimal_flops)]
unsafe fn leafs_in(
    data: &CollisionData,
    lo: [f32; 3],
    hi: [f32; 3],
) -> Result<Vec<usize>, &'static str> {
    let nodes = unsafe { data.nodes.as_slice() };
    let leaf_count = unsafe { data.leafs.as_slice() }.len();
    let mut found = Vec::new();
    let mut stack = vec![0i32];
    let mut visited = 0;
    while let Some(at) = stack.pop() {
        let Ok(node) = usize::try_from(at) else {
            let leaf = (-1 - at) as usize;
            if leaf >= leaf_count {
                return Err("a BSP node names a leaf that does not exist");
            }
            if leaf != 0 {
                found.push(leaf);
            }
            continue;
        };
        visited += 1;
        let Some(node) = nodes.get(node).filter(|_| visited <= nodes.len()) else {
            return Err("the BSP is not a tree");
        };
        let plane = unsafe { &*node.plane };
        let (mut side, mut reach) = (-plane.dist, 1.0);
        for k in 0..3 {
            side += plane.normal[k] * (lo[k] + hi[k]) * 0.5;
            reach += plane.normal[k].abs() * (hi[k] - lo[k]) * 0.5;
        }
        if side + reach >= 0.0 {
            stack.push(node.children[0]);
        }
        if side - reach < 0.0 {
            stack.push(node.children[1]);
        }
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// Every leaf's brushes written out again, with those added to it below brush `end`: the list,
/// and each leaf's place in it. Leaves with the same brushes share one run, so a volume costs
/// about one entry for each leaf it touches. `None` if the list would be too long: a leaf's
/// first entry is a 16-bit index.
#[allow(clippy::type_complexity)]
fn lay_out(
    leafs: &[Leaf],
    old_list: &[u16],
    in_leaf: &BTreeMap<usize, Vec<u16>>,
    end: usize,
) -> Result<Option<(Vec<u16>, Vec<(u16, u16)>)>, &'static str> {
    let mut list = Vec::with_capacity(old_list.len());
    let mut places = Vec::with_capacity(leafs.len());
    let mut runs = HashMap::<Vec<u16>, u16>::new();
    for (index, leaf) in leafs.iter().enumerate() {
        let (start, len) = (usize::from(leaf.first_brush), usize::from(leaf.num_brushes));
        let mut run = if len == 0 {
            Vec::new()
        } else {
            old_list
                .get(start..start + len)
                .ok_or("a leaf's brushes are out of range")?
                .to_vec()
        };
        if let Some(added) = in_leaf.get(&index) {
            run.extend(added.iter().filter(|&&brush| usize::from(brush) < end));
        }
        if run.is_empty() {
            places.push((0, 0));
            continue;
        }
        let Ok(count) = u16::try_from(run.len()) else {
            return Ok(None);
        };
        let first = if let Some(&first) = runs.get(&run) {
            first
        } else {
            let Ok(first) = u16::try_from(list.len()) else {
                return Ok(None);
            };
            list.extend_from_slice(&run);
            runs.insert(run, first);
            first
        };
        places.push((first, count));
    }
    Ok((list.len() <= 0x1_0000).then_some((list, places)))
}

/// Adds each hull to the world as a brush of its contents. Leaf contents are left alone: point
/// queries start from them, so setting water there would fill the whole leaf.
///
/// # Safety
/// `data` must be the engine's loaded collision data, and nothing else may be changing it.
pub(crate) unsafe fn add_brushes(
    data: *mut CollisionData,
    wanted: &[(&Hull, Contents)],
) -> Result<AddedBrushes, &'static str> {
    let d = unsafe { &*data };
    // The new brushes of each leaf that gets any.
    let mut in_leaf = BTreeMap::<usize, Vec<u16>>::new();
    let mut shapes = Vec::with_capacity(wanted.len());
    for &(hull, contents) in wanted {
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for corner in hull.faces.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(corner[k]);
                hi[k] = hi[k].max(corner[k]);
            }
        }
        let touched = unsafe { leafs_in(d, lo, hi) }?;
        if touched.is_empty() {
            continue;
        }
        let brush = u16::try_from(d.brushes.count as usize + shapes.len())
            .map_err(|_| "the map has too many brushes")?;
        for leaf in touched {
            in_leaf.entry(leaf).or_default().push(brush);
        }
        shapes.push((brush_sides(hull), contents));
    }

    // As many of the brushes, oldest first, as the leaf-brush list has room for.
    let old_leafs = unsafe { d.leafs.as_slice() };
    let old_list = unsafe { d.leaf_brushes.as_slice() };
    let first_brush = d.brushes.count as usize;
    let fit = |count: usize| lay_out(old_leafs, old_list, &in_leaf, first_brush + count);
    // Nearly always they all fit, so that is tried first.
    let (fitting, (list, moved)) = if let Some(laid) = fit(shapes.len())? {
        (shapes.len(), laid)
    } else {
        let mut laid = fit(0)?.ok_or("the map's leaf brushes do not fit")?;
        let (mut fitting, mut over) = (0, shapes.len());
        while fitting + 1 < over {
            let middle = usize::midpoint(fitting, over);
            match fit(middle)? {
                Some(found) => (fitting, laid) = (middle, found),
                None => over = middle,
            }
        }
        (fitting, laid)
    };
    shapes.truncate(fitting);

    let mut planes: Vec<Plane> = shapes
        .iter()
        .flat_map(|(shape, _)| shape)
        .map(|side| {
            let [x, y, z, dist] = side.plane;
            let normal = [x, y, z];
            Plane {
                normal,
                dist,
                kind: 3,
                signbits: (0..3).fold(0, |bits, k| bits | u8::from(normal[k] < 0.0) << k),
            }
        })
        .collect();
    let first_plane = planes.as_mut_ptr();
    let mut sides = unsafe { d.sides.as_slice() }.to_vec();
    let mut brushes = unsafe { d.brushes.as_slice() }.to_vec();
    let mut plane = 0;
    for (shape, contents) in &shapes {
        brushes.push(Brush {
            contents: contents.bits(),
            sides: shape.len() as i32,
            first_side: sides.len() as i32,
        });
        for side in shape {
            sides.push(Side {
                // SAFETY: `planes` has one plane for each side of each shape, in order.
                plane: unsafe { first_plane.add(plane) },
                surface: 0xffff,
                bevel: u16::from(side.bevel),
            });
            plane += 1;
        }
    }

    let mut added = AddedBrushes {
        data,
        old_sides: d.sides,
        old_brushes: d.brushes,
        old_leaf_brushes: d.leaf_brushes,
        leafs: old_leafs
            .iter()
            .map(|leaf| (leaf.first_brush, leaf.num_brushes))
            .collect(),
        count: shapes.len(),
        brushes,
        _planes: planes,
        sides,
        leaf_brushes: list,
    };
    unsafe {
        (*data).sides = Array::of(&mut added.sides);
        (*data).brushes = Array::of(&mut added.brushes);
        (*data).leaf_brushes = Array::of(&mut added.leaf_brushes);
        // The leaves last: each one only ever points into a list that holds its entries.
        for (index, (first, count)) in moved.into_iter().enumerate() {
            let leaf = (*data).leafs.data.add(index);
            (*leaf).first_brush = first;
            (*leaf).num_brushes = count;
        }
    }
    Ok(added)
}

impl AddedBrushes {
    /// Puts the engine's arrays back. Does nothing, and returns false, if another map has
    /// loaded since.
    ///
    /// # Safety
    /// As for `add_brushes`.
    pub(crate) unsafe fn remove(&self) -> bool {
        unsafe {
            if (*self.data).brushes.data.cast_const() != self.brushes.as_ptr() {
                return false;
            }
            for (index, &(first, count)) in self.leafs.iter().enumerate() {
                let leaf = (*self.data).leafs.data.add(index);
                (*leaf).first_brush = first;
                (*leaf).num_brushes = count;
            }
            (*self.data).leaf_brushes = self.old_leaf_brushes;
            (*self.data).brushes = self.old_brushes;
            (*self.data).sides = self.old_sides;
            true
        }
    }

    pub(crate) const fn count(&self) -> usize {
        self.count
    }
}
