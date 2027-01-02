// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::shared::brush::{box_sides, BrushSide};
use crate::{has_volume, Hull, LockExt};
use std::borrow::Cow;
use std::ffi::c_int;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Water volumes (platform neutral store)
// ---------------------------------------------------------------------------

bitflags::bitflags! {
    /// The engine's content flags (`CONTENTS_*`). Values read from the engine are converted
    /// with `from_bits_retain`, so bits this module does not name survive a round trip.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct Contents: c_int {
        const SLIME = 0x10;
        const WATER = 0x20;
    }
}

pub(crate) const MAX_VOLUMES: usize = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Volume {
    pub(crate) id: u32,
    /// The box around the volume (the whole volume when `hull` is `None`).
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
    /// What the engine sees inside: `Contents::WATER` or `Contents::SLIME`.
    pub(crate) contents: Contents,
    /// A convex shape inside the box, for volumes that are not boxes.
    pub(crate) hull: Option<Arc<Hull>>,
    /// Kept from the first `move_to`.
    pub(crate) rest: Option<Box<Rest>>,
    /// The current as it was set, and as the volume is turned now (it turns with the volume,
    /// as a fluid controller's does), in units/s.
    pub(crate) current: [f32; 3],
    pub(crate) flow: [f32; 3],
    /// The `IMaterial`s of its surface, from above and from below, if it is to be drawn as the
    /// game's own water.
    #[cfg(feature = "client")]
    pub(crate) materials: Option<[usize; 2]>,
}

/// What a moving volume starts every move from, so that rounding does not add up.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rest {
    /// The shape as it was made.
    made: Arc<Hull>,
    /// The first hull turned the way the volume is now, and the matrix that put it there: the
    /// sides of its brush only have to be moved along until the volume turns again.
    turned: Arc<Hull>,
    at: [f32; 12],
}

/// Whether a current is none at all.
pub(crate) fn is_zero(v: [f32; 3]) -> bool {
    v.iter().all(|c| *c == 0.0)
}

impl Volume {
    /// True if `p` is inside the volume.
    pub(crate) fn contains_point(&self, p: [f32; 3]) -> bool {
        (0..3).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
            && self.hull.as_deref().is_none_or(|h| h.contains_point(p))
    }

    /// The sides of the volume's collision brush; `None` for a box without a volume.
    pub(crate) fn sides(&self) -> Option<Cow<'_, [BrushSide]>> {
        self.hull.as_deref().map_or_else(
            || {
                has_volume(self.min, self.max)
                    .then(|| Cow::Owned(box_sides(self.min, self.max, false).into()))
            },
            |hull| Some(Cow::Borrowed(hull.sides())),
        )
    }

    /// Puts the volume where `m` (a rotation and translation, see `Hull::transformed`) takes
    /// the shape it was made with.
    pub(crate) fn move_to(&mut self, m: &[f32; 12]) {
        if self.rest.is_none() {
            let made = self
                .hull
                .clone()
                .or_else(|| Hull::from_box(self.min, self.max).map(Arc::new));
            self.rest = made.map(|made| {
                Box::new(Rest {
                    turned: made.clone(),
                    made,
                    at: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                })
            });
        }
        let Some(rest) = &mut self.rest else {
            return;
        };
        let (mut hull, min, max) = rest.made.transformed(m);
        let turned = (0..12).any(|i| i % 4 != 3 && m[i].to_bits() != rest.at[i].to_bits());
        if !turned {
            hull.moved = Some((rest.turned.clone(), [3, 7, 11].map(|i| m[i] - rest.at[i])));
        }
        let hull = Arc::new(hull);
        if turned {
            (rest.turned, rest.at) = (hull.clone(), *m);
        }
        (self.min, self.max, self.hull) = (min, max, Some(hull));
        self.flow = std::array::from_fn(|i| (0..3).map(|k| m[4 * i + k] * self.current[k]).sum());
    }
}

#[derive(Debug, Default)]
pub(crate) struct VolumeList {
    pub(crate) list: Vec<Volume>,
    /// Volumes switched off (`set_active`): kept with their ids, but no query sees them.
    pub(crate) dormant: Vec<Volume>,
    /// The volume the tool is about to make, which only the drawing of a view's water sees. It does
    /// not count towards the limit.
    pub(crate) preview: Vec<Volume>,
    /// How many batches are open. Edits leave the engine's brushes stale until the last one ends.
    pub(crate) batches: usize,
    /// Whether the engine's brushes are behind the list.
    stale: bool,
}

impl VolumeList {
    pub(crate) const fn new() -> Self {
        Self {
            list: Vec::new(),
            dormant: Vec::new(),
            preview: Vec::new(),
            batches: 0,
            stale: false,
        }
    }

    pub(crate) fn extend(&mut self, volumes: impl IntoIterator<Item = Volume>) {
        self.list.extend(volumes);
    }

    pub(crate) fn clear(&mut self) {
        self.list.clear();
        self.dormant.clear();
        self.preview.clear();
    }

    /// The list that the volumes with the id are in, whether they are active, and where the first
    /// is. They were added at once and are switched at once, so they are side by side.
    fn find(&mut self, id: u32) -> Option<(&mut Vec<Volume>, bool, usize)> {
        let lists = [&mut self.list, &mut self.dormant, &mut self.preview];
        lists.into_iter().enumerate().find_map(|(i, list)| {
            let first = list.iter().position(|v| v.id == id)?;
            Some((list, i == 0, first))
        })
    }

    /// Removes every volume with the id. Returns whether they were active, if there were any.
    pub(crate) fn remove(&mut self, id: u32) -> Option<bool> {
        let (list, active, _) = self.find(id)?;
        list.retain(|v| v.id != id);
        Some(active)
    }

    /// Every volume with the id, active or not.
    pub(crate) fn with_id(&self, id: u32) -> impl Iterator<Item = &Volume> {
        let lists = [&self.list, &self.dormant, &self.preview];
        lists.into_iter().flatten().filter(move |v| v.id == id)
    }

    /// Runs `edit` on every volume with the id. Returns whether they are active, if there are any.
    pub(crate) fn edit(&mut self, id: u32, edit: impl FnMut(&mut Volume)) -> Option<bool> {
        let (list, active, first) = self.find(id)?;
        let same = list[first..].iter_mut().take_while(|v| v.id == id);
        same.for_each(edit);
        Some(active)
    }

    /// Switches the volumes with this id on or off: an off volume is in no query (nor in the
    /// count) until it is switched on again. Returns whether anything moved.
    pub(crate) fn set_active(&mut self, id: u32, active: bool) -> bool {
        let (from, to) = if active {
            (&mut self.dormant, &mut self.list)
        } else {
            (&mut self.list, &mut self.dormant)
        };
        let before = from.len();
        to.extend(from.extract_if(.., |v| v.id == id));
        from.len() != before
    }

    /// The current at the first of `points` that is in a volume with one. Where volumes overlap,
    /// each axis takes the strongest flow each way: two volumes with the same current are not twice
    /// as strong, and opposite ones cancel out (what the engine's own current flags do).
    pub(crate) fn flow_at(&self, points: &[[f32; 3]]) -> [f32; 3] {
        let flow = |p: &[f32; 3]| {
            let inside = self
                .list
                .iter()
                .filter(|v| !is_zero(v.flow) && v.contains_point(*p));
            let (mut up, mut down) = ([0f32; 3], [0f32; 3]);
            for v in inside {
                for i in 0..3 {
                    up[i] = up[i].max(v.flow[i]);
                    down[i] = down[i].min(v.flow[i]);
                }
            }
            std::array::from_fn(|i| up[i] + down[i])
        };
        points
            .iter()
            .map(flow)
            .find(|f| !is_zero(*f))
            .unwrap_or_default()
    }

    /// True if `p` is inside any volume, or inside the one with the id `only`.
    pub(crate) fn contains(&self, p: [f32; 3], only: Option<u32>) -> bool {
        self.list
            .iter()
            .any(|v| only.is_none_or(|id| v.id == id) && v.contains_point(p))
    }
}

impl std::ops::Deref for VolumeList {
    type Target = [Volume];

    fn deref(&self) -> &[Volume] {
        &self.list
    }
}

pub(crate) static VOLUMES: Mutex<VolumeList> = Mutex::new(VolumeList::new());

pub(crate) static NEXT_VOLUME_ID: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// The volumes, locked for reading or editing. If the list was changed, the engine's brushes
/// are rebuilt when this is released.
pub(crate) struct VolumesGuard {
    pub(crate) guard: std::sync::MutexGuard<'static, VolumeList>,
    pub(crate) changed: bool,
}

impl VolumesGuard {
    /// Starts a batch: edits skip the brush rebuild until its `end_batch`. One can be in another.
    pub(crate) fn begin_batch(&mut self) {
        self.guard.batches += 1;
    }

    pub(crate) fn end_batch(&mut self) {
        self.guard.batches = self.guard.batches.saturating_sub(1);
    }

    /// Makes `volumes` the preview, in place of the last one. No brush is made from it.
    pub(crate) fn set_preview(&mut self, volumes: impl IntoIterator<Item = Volume>) {
        self.guard.preview.clear();
        self.guard.preview.extend(volumes);
    }

    /// Moves the volumes with this id (see `Volume::move_to`). A current stays one however it is
    /// turned, so unlike the other changes this does not look for them. Returns whether there are
    /// any, as the others do.
    pub(crate) fn move_to(&mut self, id: u32, m: &[f32; 12]) -> bool {
        let active = self.guard.edit(id, |v| v.move_to(m));
        // No brush is made from one that is switched off.
        self.guard.stale |= active == Some(true);
        active.is_some()
    }

    /// `VolumeList::remove`. Nothing is rebuilt for one that was switched off.
    pub(crate) fn remove(&mut self, id: u32) -> bool {
        let active = self.guard.remove(id);
        self.changed |= active == Some(true);
        active.is_some()
    }

    /// `VolumeList::set_active`. Nothing is rebuilt for a volume that already was so.
    pub(crate) fn set_active(&mut self, id: u32, active: bool) -> bool {
        let moved = self.guard.set_active(id, active);
        self.changed |= moved;
        moved
    }

    /// Sets the current of the volumes with this id, which the brushes do not depend on.
    pub(crate) fn set_current(&mut self, id: u32, current: [f32; 3]) -> bool {
        let set = |v: &mut Volume| (v.current, v.flow) = (current, current);
        let known = self.guard.edit(id, set).is_some();
        self.note_currents();
        known
    }

    /// Sets the materials of the volumes with this id, which the brushes do not depend on.
    #[cfg(feature = "client")]
    pub(crate) fn set_materials(&mut self, id: u32, materials: Option<[usize; 2]>) -> bool {
        self.guard.edit(id, |v| v.materials = materials).is_some()
    }

    /// Tells the movement hook whether it has anything to do.
    fn note_currents(&self) {
        let any = self.guard.iter().any(|v| !is_zero(v.flow));
        crate::ANY_CURRENT.store(any, std::sync::atomic::Ordering::Relaxed);
    }
}

impl std::ops::Deref for VolumesGuard {
    type Target = VolumeList;

    fn deref(&self) -> &VolumeList {
        &self.guard
    }
}

impl std::ops::DerefMut for VolumesGuard {
    fn deref_mut(&mut self) -> &mut VolumeList {
        self.changed = true;
        &mut self.guard
    }
}

impl Drop for VolumesGuard {
    fn drop(&mut self) {
        if self.changed {
            self.note_currents();
            self.guard.stale = true;
        }
        if self.guard.batches == 0 && std::mem::take(&mut self.guard.stale) {
            crate::shared::engine_brushes::sync(&self.guard);
        }
    }
}

pub(crate) fn volumes() -> VolumesGuard {
    VolumesGuard {
        guard: VOLUMES.lock_unpoisoned(),
        changed: false,
    }
}

#[cfg(feature = "server")]
/// Counts one event. A plain load and store, not an atomic add: these diagnostic counters
/// sit in hot hooks, and a count lost to a race between threads does not matter.
pub(crate) fn bump(counter: &std::sync::atomic::AtomicU64) {
    use std::sync::atomic::Ordering::Relaxed;
    counter.store(counter.load(Relaxed).wrapping_add(1), Relaxed);
}
