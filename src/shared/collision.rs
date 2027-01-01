// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Adds a brush to the engine's loaded collision BSP (the layout is in docs/NOTES.md).

use super::{brush::BrushSide, Volume};
use std::borrow::Cow;
use std::collections::{hash_map::Entry, BTreeMap, HashMap};

/// How much of `IEngineTrace::GetPointContents` and `CM_PointContents` is read.
pub(crate) const POINT_CONTENTS_LEN: usize = 0x60;

/// Where the 32-bit displacement at `code[at..]` points, for an instruction that ends with it.
fn rip_target(code: &[u8], at: usize) -> Option<usize> {
    let rel = i32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?);
    Some((code.as_ptr() as usize + at + 4).wrapping_add_signed(rel as isize))
}

/// `CM_PointContents(point, 0)`, from the code of `IEngineTrace::GetPointContents`, which calls
/// it first and then tests the result for currents (`test eax, 0xfc0000`).
pub(crate) fn point_contents_of(code: &[u8]) -> Option<usize> {
    let test = memchr::memmem::find(code, &[0xA9, 0, 0, 0xFC, 0])?;
    let call = (test.checked_sub(16)?..=test.checked_sub(5)?).find(|&i| code[i] == 0xE8)?;
    rip_target(code, call + 1)
}

/// The engine's collision data, from the code of `CM_PointContents`: its address, or that of the
/// GOT slot with its address (true). The function hands it to the BSP walk (`lea`, or `mov`
/// from the GOT), after testing `nodes.count` and before indexing `leafs.data` in it.
pub(crate) fn collision_data_of(code: &[u8]) -> Result<(usize, bool), &'static str> {
    const NODES: usize = std::mem::offset_of!(CollisionData, nodes);
    const LEAFS: usize =
        std::mem::offset_of!(CollisionData, leafs) + std::mem::offset_of!(Array<u8>, data);
    // Whether an instruction of the function has this displacement, counted from its own end
    // (`add r64, [rip+x]`) or from the data (`add r64, [r64+x]`).
    let adds = |data: usize, via_got: bool| {
        code.windows(3).enumerate().any(|(i, w)| {
            if w[0] & 0xF8 != 0x48 || w[1] != 0x03 {
                return false;
            }
            // A base of r12 takes one more byte.
            let sib = usize::from(via_got && w[2] & 7 == 4);
            if via_got {
                let field = code.get(i + 3 + sib..i + 7 + sib);
                w[2] >> 6 == 2 && field == Some(&(LEAFS as u32).to_le_bytes()[..])
            } else {
                w[2] & 0xC7 == 5 && rip_target(code, i + 3) == Some(data + LEAFS)
            }
        })
    };
    let tests_nodes = |data: usize, via_got: bool| {
        (0..code.len()).any(|i| {
            if via_got {
                code.get(i..i + 4) == Some(&(NODES as u32).to_le_bytes()[..])
            } else {
                // `cmp [rip+x], 0` has a byte after the displacement, `mov r32, [rip+x]` none.
                rip_target(code, i).is_some_and(|x| x == data + NODES || x + 1 == data + NODES)
            }
        })
    };
    let mut found = code.windows(3).enumerate().filter_map(|(i, w)| {
        let via_got = match w[1] {
            0x8D => false,
            0x8B => true,
            _ => return None,
        };
        // A REX.W prefix, and a RIP-relative operand.
        let data = (w[0] & 0xF8 == 0x48 && w[2] & 0xC7 == 5)
            .then(|| rip_target(code, i + 3))
            .flatten()?;
        (adds(data, via_got) && tests_nodes(data, via_got)).then_some((data, via_got))
    });
    match (found.next(), found.next()) {
        (Some(data), None) => Ok(data),
        _ => Err("the collision data is laid out differently in this build"),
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

    /// A copy with room for `more`.
    ///
    /// # Safety
    /// As for `as_slice`.
    unsafe fn copy(self, more: usize) -> Vec<T>
    where
        T: Copy,
    {
        let values = unsafe { self.as_slice() };
        let mut copy = Vec::with_capacity(values.len() + more);
        copy.extend_from_slice(values);
        copy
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
    /// The first leaf brush and the count of each leaf that changed, as they were.
    leafs: Vec<(usize, u16, u16)>,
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

/// The leaf of the world that `p` is in, unless that is the solid leaf 0.
#[cfg(feature = "client")]
#[allow(clippy::suboptimal_flops)]
pub(crate) unsafe fn leaf_at(data: &CollisionData, p: [f32; 3]) -> Option<i32> {
    let nodes = unsafe { data.nodes.as_slice() };
    let mut at = 0;
    for _ in 0..nodes.len() {
        let node = nodes.get(usize::try_from(at).ok()?)?;
        let plane = unsafe { &*node.plane };
        let n = plane.normal;
        let behind = n[0] * p[0] + n[1] * p[1] + n[2] * p[2] < plane.dist;
        at = node.children[usize::from(behind)];
        if at < 0 {
            return (at != -1).then_some(-1 - at);
        }
    }
    None
}

/// A list of leaf brushes, and the places in it (first and count) of the leaves that change.
type Layout = (Vec<u16>, Vec<(usize, u16, u16)>);

/// The map's leaf brushes with those added to each leaf below brush `end`. The leaves that get
/// some have their brushes written out again after the map's own list; with `compact`, every leaf's
/// are, and that list is left out. Leaves with the same brushes share one run, so a volume costs
/// about one entry for each leaf it touches. `None` if the list would be too long: a leaf's
/// first entry is a 16-bit index.
fn lay_out(
    leafs: &[Leaf],
    old_list: &[u16],
    in_leaf: &BTreeMap<usize, Vec<u16>>,
    end: usize,
    compact: bool,
) -> Result<Option<Layout>, &'static str> {
    let mut list = if compact {
        Vec::new()
    } else {
        old_list.to_vec()
    };
    let mut places = Vec::new();
    let mut runs = HashMap::<Cow<'_, [u16]>, u16>::new();
    let changed: &mut dyn Iterator<Item = usize> = if compact {
        &mut (0..leafs.len())
    } else {
        &mut in_leaf.keys().copied()
    };
    for index in changed {
        let leaf = leafs[index];
        let (start, len) = (usize::from(leaf.first_brush), usize::from(leaf.num_brushes));
        let mut run: Cow<'_, [u16]> = Cow::Borrowed(if len == 0 {
            &[]
        } else {
            old_list
                .get(start..start + len)
                .ok_or("a leaf's brushes are out of range")?
        });
        if let Some(added) = in_leaf
            .get(&index)
            .filter(|added| usize::from(added[0]) < end)
        {
            run.to_mut()
                .extend(added.iter().filter(|&&brush| usize::from(brush) < end));
        }
        if run.is_empty() {
            places.push((index, 0, 0));
            continue;
        }
        let Ok(count) = u16::try_from(run.len()) else {
            return Ok(None);
        };
        let first = match runs.entry(run) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(new) => {
                let Ok(first) = u16::try_from(list.len()) else {
                    return Ok(None);
                };
                list.extend_from_slice(new.key());
                *new.insert(first)
            }
        };
        places.push((index, first, count));
    }
    Ok((list.len() <= 0x1_0000).then_some((list, places)))
}

/// As many of `count` brushes, oldest first, as the leaf-brush list has room for, and how `lay_out`
/// (given how many, and whether to compact) places them.
fn fit(
    count: usize,
    lay_out: impl Fn(usize, bool) -> Result<Option<Layout>, &'static str>,
) -> Result<(usize, Layout), &'static str> {
    // Nearly always they all fit after the map's own list, so that is tried first.
    for compact in [false, true] {
        if let Some(laid) = lay_out(count, compact)? {
            return Ok((count, laid));
        }
    }
    let mut laid = lay_out(0, true)?.ok_or("the map's leaf brushes do not fit")?;
    let (mut fitting, mut over) = (0, count);
    while fitting + 1 < over {
        let middle = usize::midpoint(fitting, over);
        match lay_out(middle, true)? {
            Some(found) => (fitting, laid) = (middle, found),
            None => over = middle,
        }
    }
    Ok((fitting, laid))
}

/// Adds each volume to the world as a brush of its contents. Leaf contents are left alone: point
/// queries start from them, so setting water there would fill the whole leaf.
///
/// # Safety
/// `data` must be the engine's loaded collision data, and nothing else may be changing it.
pub(crate) unsafe fn add_brushes(
    data: *mut CollisionData,
    wanted: &[Volume],
) -> Result<AddedBrushes, &'static str> {
    let d = unsafe { &*data };
    // The new brushes of each leaf that gets any.
    let mut in_leaf = BTreeMap::<usize, Vec<u16>>::new();
    let mut shapes = Vec::<(Cow<'_, [BrushSide]>, i32)>::with_capacity(wanted.len());
    let first_brush = d.brushes.count as usize;
    for volume in wanted {
        let Some(sides) = volume.sides() else {
            continue;
        };
        let touched = unsafe { leafs_in(d, volume.min, volume.max) }?;
        if touched.is_empty() {
            continue;
        }
        let brush = u16::try_from(first_brush + shapes.len())
            .map_err(|_| "the map has too many brushes")?;
        for leaf in touched {
            in_leaf.entry(leaf).or_default().push(brush);
        }
        shapes.push((sides, volume.contents.bits()));
    }

    let old_leafs = unsafe { d.leafs.as_slice() };
    let old_list = unsafe { d.leaf_brushes.as_slice() };
    let (count, (list, moved)) = fit(shapes.len(), |count, compact| {
        lay_out(old_leafs, old_list, &in_leaf, first_brush + count, compact)
    })?;
    shapes.truncate(count);

    let mut planes: Vec<Plane> = shapes
        .iter()
        .flat_map(|(shape, _)| shape.iter())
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
    let mut sides = unsafe { d.sides.copy(planes.len()) };
    let mut brushes = unsafe { d.brushes.copy(count) };
    let mut plane = 0;
    for (shape, contents) in &shapes {
        brushes.push(Brush {
            contents: *contents,
            sides: shape.len() as i32,
            first_side: sides.len() as i32,
        });
        for side in &**shape {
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
        leafs: moved
            .iter()
            .map(|&(index, ..)| {
                (
                    index,
                    old_leafs[index].first_brush,
                    old_leafs[index].num_brushes,
                )
            })
            .collect(),
        count,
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
        for (index, first, count) in moved {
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
            for &(index, first, count) in &self.leafs {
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
