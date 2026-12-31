// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::shared::engine_brushes;
use crate::*;
use gmod::lua::{State, LUA_TNIL, LUA_TNONE, LUA_TNUMBER, LUA_TSTRING, LUA_TTABLE, LUA_TUSERDATA};
use std::borrow::Cow;
use std::ffi::CStr;
use std::sync::{Arc, Mutex};

pub(crate) static HOOK_STATUS: Mutex<String> = Mutex::new(String::new());

/// Pushes `nil, msg` and returns the number of results.
pub(crate) unsafe fn fail(l: State, msg: &str) -> i32 {
    unsafe {
        l.push_nil();
        l.push_string(msg);
        2
    }
}

#[cfg(feature = "server")]
/// Pushes a C string (the Lua stack takes it by length, so a `CStr` needs no conversion).
pub(crate) unsafe fn push_cstr(l: State, s: &CStr) {
    unsafe { l.push_binary_string(s.to_bytes()) }
}

/// The value of the `developer` convar (0 when it cannot be read).
pub(crate) unsafe fn developer_level(l: State) -> f64 {
    unsafe {
        let base = l.get_top();
        let mut level = 0.0;
        l.get_global(c"GetConVar".as_ptr());
        l.push_string("developer");
        // The convar object is a userdata; its GetInt is looked up on its metatable.
        if l.pcall(1, 1, 0) == 0 && l.lua_type(-1) == LUA_TUSERDATA {
            l.get_field(-1, c"GetInt".as_ptr());
            l.push_value(-2);
            if l.pcall(1, 1, 0) == 0 {
                level = l.to_number(-1);
            }
        }

        l.set_top(base);
        level
    }
}

/// How serious a message is: only `Success` is held back unless `developer` is above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LogLevel {
    Success,
    Warning,
    Error,
}

/// A status text and how serious it is. Joining reports keeps the worst level.
pub(crate) struct Report {
    pub text: String,
    pub level: LogLevel,
}

impl Report {
    pub(crate) fn new(level: LogLevel, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level,
        }
    }

    pub(crate) fn success(text: impl Into<String>) -> Self {
        Self::new(LogLevel::Success, text)
    }

    #[cfg(feature = "server")]
    pub(crate) fn warning(text: impl Into<String>) -> Self {
        Self::new(LogLevel::Warning, text)
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self::new(LogLevel::Error, text)
    }

    #[cfg(feature = "server")]
    /// Appends `part`'s text; the level becomes the worse of the two.
    pub(crate) fn join(mut self, part: &Self) -> Self {
        self.text.push_str(&part.text);
        self.level = self.level.max(part.level);
        self
    }
}

/// Prints a message to the console: errors and warnings always, a success only when
/// `developer` is above 0.
pub(crate) unsafe fn log(l: State, level: LogLevel, msg: &str) {
    unsafe {
        if level != LogLevel::Success || developer_level(l) > 0.0 {
            lua_print(l, msg);
        }
    }
}

pub(crate) unsafe fn lua_print(l: State, msg: &str) {
    unsafe {
        let base = l.get_top();
        l.get_global(c"print".as_ptr());
        l.push_string(msg);
        let _ = l.pcall(1, 0, 0);
        l.set_top(base);
    }
}

/// `waterleveler.HookStatus()`
#[gmod::lua_function]
pub(crate) unsafe fn l_hook_status(l: State) -> i32 {
    // The short commit hash: shows which build is really loaded.
    let build = env!("WL_BUILD");
    let mut status = format!("{} [build {build}]", *HOOK_STATUS.lock_unpoisoned());
    let problem = engine_brushes::problem();
    if !problem.is_empty() {
        status = format!("{status} ({problem})");
    }
    unsafe { l.push_string(&status) };
    1
}

/// The optional liquid argument at stack index `idx`: "water" (default, also nil or
/// none) or "slime".
pub(crate) unsafe fn parse_liquid(l: State, idx: i32) -> Result<Contents, &'static str> {
    const BAD: &str = "liquid must be \"water\" or \"slime\"";
    unsafe {
        match l.lua_type(idx) {
            LUA_TNONE | LUA_TNIL => Ok(Contents::WATER),
            LUA_TSTRING => match l.get_binary_string(idx) {
                Some(name) if name.eq_ignore_ascii_case(b"water") => Ok(Contents::WATER),
                Some(name) if name.eq_ignore_ascii_case(b"slime") => Ok(Contents::SLIME),
                _ => Err(BAD),
            },
            _ => Err(BAD),
        }
    }
}

/// waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, liquid]) -> id | nil, err
/// Adds a world-space box in which the engine sees water, or slime when `liquid` is
/// "slime" ("water" is the default).
#[gmod::lua_function]
pub(crate) unsafe fn l_add_volume(l: State) -> i32 {
    unsafe {
        let mut v = [0f64; 6];
        for (i, slot) in v.iter_mut().enumerate() {
            let idx = i as i32 + 1;
            if l.lua_type(idx) != LUA_TNUMBER {
                return fail(l, "AddVolume needs 6 numbers: x1, y1, z1, x2, y2, z2");
            }
            *slot = l.to_number(idx);
            if !slot.is_finite() {
                return fail(l, "AddVolume coordinates must be finite");
            }
        }
        let contents = match parse_liquid(l, 7) {
            Ok(c) => c,
            Err(msg) => return fail(l, msg),
        };
        let min = [
            v[0].min(v[3]) as f32,
            v[1].min(v[4]) as f32,
            v[2].min(v[5]) as f32,
        ];
        let max = [
            v[0].max(v[3]) as f32,
            v[1].max(v[4]) as f32,
            v[2].max(v[5]) as f32,
        ];
        insert_volume(min, max, contents, None).map_or_else(
            || fail(l, TOO_MANY),
            |id| {
                l.push_number(f64::from(id));
                1
            },
        )
    }
}

const TOO_MANY: &str = "too many volumes (limit 256)";

/// Adds a volume and returns its id, `None` when the list is full.
fn insert_volume(
    min: [f32; 3],
    max: [f32; 3],
    contents: Contents,
    hull: Option<Arc<Hull>>,
) -> Option<u32> {
    let mut vols = volumes();
    let id = (vols.len() + vols.dormant.len() < MAX_VOLUMES).then(|| {
        let id = NEXT_VOLUME_ID.fetch_add(1, Ordering::Relaxed) + 1;
        vols.push(Volume {
            id,
            min,
            max,
            contents,
            hull,
            rest: None,
            current: [0.0; 3],
            flow: [0.0; 3],
        });
        id
    });
    drop(vols);
    id
}

/// Reads the flat table of numbers at `idx` (x1, y1, z1, x2, ...) as points.
unsafe fn read_points(l: State, idx: i32, what: &str) -> Result<Vec<[f32; 3]>, String> {
    unsafe {
        if l.lua_type(idx) != LUA_TTABLE {
            return Err(format!(
                "{what} needs a table of numbers: x1, y1, z1, x2, ..."
            ));
        }
        let count = l.len(idx).max(0);
        if count % 3 != 0 || count > 3 * MAX_HULL_POINTS as i32 {
            return Err(format!(
                "{what} needs 3 numbers per point (at most 256 points)"
            ));
        }
        let mut points = Vec::with_capacity(count as usize / 3);
        let mut point = [0f32; 3];
        for i in 0..count {
            l.raw_geti(idx, i + 1);
            let ok = l.lua_type(-1) == LUA_TNUMBER;
            point[i as usize % 3] = l.to_number(-1) as f32;
            l.set_top(-2);
            if !ok {
                return Err(format!("{what} points must be numbers"));
            }
            if i % 3 == 2 {
                points.push(point);
            }
        }
        Ok(points)
    }
}

/// waterleveler.AddHull(points [, liquid]) -> id, nx, ny, nz, dist | nil, err
/// Adds a convex volume: the hull of `points`, a flat table of numbers (x1, y1, z1, x2, ...).
/// It has at most 128 faces, like a Hammer brush. Returns the id and the surface plane (the
/// most upward-facing face: normal and distance), which a fluid controller takes.
#[gmod::lua_function]
pub(crate) unsafe fn l_add_hull(l: State) -> i32 {
    unsafe {
        let points = match read_points(l, 1, "AddHull") {
            Ok(points) => points,
            Err(msg) => return fail(l, &msg),
        };
        let contents = match parse_liquid(l, 2) {
            Ok(c) => c,
            Err(msg) => return fail(l, msg),
        };
        let (hull, min, max) = match Hull::from_points(&points) {
            Ok(built) => built,
            Err(msg) => return fail(l, msg),
        };
        let surface = hull.surface;
        insert_volume(min, max, contents, Some(Arc::new(hull))).map_or_else(
            || fail(l, TOO_MANY),
            |id| {
                l.push_number(f64::from(id));
                for c in surface {
                    l.push_number(f64::from(c));
                }
                5
            },
        )
    }
}

/// A group has at most this many hulls.
const MAX_GROUP_HULLS: usize = 32;

/// waterleveler.AddHullGroup({points, points, ...} [, liquid]) -> id, nx, ny, nz, dist | nil, err
/// Adds one volume made of several convex hulls (each a flat table of numbers, as for `AddHull`):
/// a shape that is not convex, like an L. The hulls may touch or overlap. They share the id,
/// so removing it removes them all. Returns the id and the surface plane of the group (its
/// most upward-facing face).
#[gmod::lua_function]
pub(crate) unsafe fn l_add_hull_group(l: State) -> i32 {
    unsafe {
        if l.lua_type(1) != LUA_TTABLE {
            return fail(l, "AddHullGroup needs a table of tables of numbers");
        }
        let count = l.len(1).max(0) as usize;
        if count == 0 || count > MAX_GROUP_HULLS {
            return fail(l, "a group has 1 to 32 hulls");
        }
        let contents = match parse_liquid(l, 2) {
            Ok(c) => c,
            Err(msg) => return fail(l, msg),
        };
        let mut built = Vec::with_capacity(count);
        for i in 0..count {
            l.raw_geti(1, i as i32 + 1);
            let points = read_points(l, -1, "AddHullGroup");
            l.set_top(-2);
            let points = match points {
                Ok(points) => points,
                Err(msg) => return fail(l, &msg),
            };
            match Hull::from_points(&points) {
                Ok(hull) => built.push(hull),
                Err(msg) => return fail(l, &format!("hull {}: {msg}", i + 1)),
            }
        }
        let surface =
            Hull::group_surface(built.iter().map(|(h, _, _)| h)).unwrap_or(built[0].0.surface);
        let id = {
            let mut vols = volumes();
            let id = (vols.len() + vols.dormant.len() + built.len() <= MAX_VOLUMES).then(|| {
                let id = NEXT_VOLUME_ID.fetch_add(1, Ordering::Relaxed) + 1;
                vols.extend(built.into_iter().map(|(hull, min, max)| Volume {
                    id,
                    min,
                    max,
                    contents,
                    hull: Some(Arc::new(hull)),
                    rest: None,
                    current: [0.0; 3],
                    flow: [0.0; 3],
                }));
                id
            });
            drop(vols);
            id
        };
        let Some(id) = id else {
            return fail(l, TOO_MANY);
        };
        l.push_number(f64::from(id));
        for c in surface {
            l.push_number(f64::from(c));
        }
        5
    }
}

/// waterleveler.GroupFaces({points, points, ...} [, cutZ]) -> { {x1, y1, z1, x2, ...}, ... } | nil, err
/// The outer faces of a group of hulls (see `AddHullGroup`) without adding anything: what the
/// tool's preview draws.
#[gmod::lua_function]
pub(crate) unsafe fn l_group_faces(l: State) -> i32 {
    unsafe {
        if l.lua_type(1) != LUA_TTABLE {
            return fail(l, "GroupFaces needs a table of tables of numbers");
        }
        let count = l.len(1).max(0) as usize;
        if count == 0 || count > MAX_GROUP_HULLS {
            return fail(l, "a group has 1 to 32 hulls");
        }
        let mut built = Vec::with_capacity(count);
        for i in 0..count {
            l.raw_geti(1, i as i32 + 1);
            let points = read_points(l, -1, "GroupFaces");
            l.set_top(-2);
            let points = match points {
                Ok(points) => points,
                Err(msg) => return fail(l, &msg),
            };
            match Hull::from_points(&points) {
                Ok((hull, _, _)) => built.push(hull),
                Err(msg) => return fail(l, msg),
            }
        }
        let faces = faces_of(&built.iter().collect::<Vec<_>>(), cut_arg(l, 2));
        push_faces(l, &faces);
        1
    }
}

/// The hulls of the volume entries with this id (one for a hull volume, several for a group).
fn hulls_of(id: u32) -> Vec<Arc<Hull>> {
    volumes()
        .with_id(id)
        .filter_map(|v| v.hull.clone())
        .collect()
}

/// The optional number at `idx`: the height to cut the hulls off below.
unsafe fn cut_arg(l: State, idx: i32) -> Option<f32> {
    unsafe {
        (l.lua_type(idx) == LUA_TNUMBER)
            .then(|| l.to_number(idx) as f32)
            .filter(|z| z.is_finite())
    }
}

/// The outer faces of `hulls` (several: a group, the joints between them left out), with the
/// hulls cut off below `cut` first when it is given: the drawn bottom of a volume starts a
/// little above what it rests on.
fn faces_of<'a>(hulls: &[&'a Hull], cut: Option<f32>) -> Cow<'a, [Vec<[f32; 3]>]> {
    // One hull: its own faces (borrowed), or those of its trimmed copy (moved out of it).
    if let [hull] = hulls {
        return match cut.and_then(|z| hull.trimmed(z)) {
            Some(trimmed) => Cow::Owned(trimmed.faces),
            None => Cow::Borrowed(&hull.faces),
        };
    }
    let Some(z) = cut else {
        return Cow::Owned(Hull::group_faces(hulls));
    };
    // A hull that lies wholly below the cut has nothing left above it: it is left out. (Used
    // uncut it would stick out below the new bottom, and its joint walls with the other hulls,
    // which are cut off there, would show as walls inside the volume.)
    // The lowest and highest corner of a hull.
    let range = |h: &Hull| {
        h.faces
            .iter()
            .flatten()
            .map(|c| c[2])
            .fold((f32::MAX, f32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)))
    };
    // A hull wholly above the cut needs no trimming, and its faces are used as they are.
    let trim = |h: &Hull| (range(h).0 < z).then(|| h.trimmed(z)).flatten();
    let mut kept: Vec<(&Hull, Option<Hull>)> = hulls
        .iter()
        .copied()
        .filter(|h| range(h).1 > z + 1e-3)
        .map(|h| (h, trim(h)))
        .collect();
    if kept.is_empty() {
        kept = hulls.iter().copied().map(|h| (h, trim(h))).collect();
    }
    // One survivor: its faces as they are, or moved out of its trimmed copy.
    if kept.len() == 1 {
        return match kept.swap_remove(0) {
            (_, Some(trimmed)) => Cow::Owned(trimmed.faces),
            (hull, None) => Cow::Borrowed(&hull.faces),
        };
    }
    let used: Vec<&Hull> = kept
        .iter()
        .map(|(h, cut_hull)| cut_hull.as_ref().unwrap_or(h))
        .collect();
    Cow::Owned(Hull::group_faces(&used))
}

/// Pushes `faces` as a table of flat tables of corners.
unsafe fn push_faces(l: State, faces: &[Vec<[f32; 3]>]) {
    unsafe {
        l.create_table(faces.len() as i32, 0);
        for (n, face) in faces.iter().enumerate() {
            l.create_table(face.len() as i32 * 3, 0);
            for (i, c) in face.iter().flatten().enumerate() {
                l.push_number(f64::from(*c));
                l.raw_seti(-2, i as i32 + 1);
            }
            l.raw_seti(-2, n as i32 + 1);
        }
    }
}

/// waterleveler.HullFaces(id [, cutZ]) -> { {x1, y1, z1, x2, ...}, ... } | nil
/// The faces of a hull volume, each a flat table of its corners, counter-clockwise seen from
/// outside. For a group, the faces of its outer surface (the joints between hulls are left out).
/// With `cutZ`, the volume is cut off below that height (and has a new bottom there).
#[gmod::lua_function]
pub(crate) unsafe fn l_hull_faces(l: State) -> i32 {
    unsafe {
        let hulls = hulls_of(l.to_number(1) as u32);
        if hulls.is_empty() {
            l.push_nil();
            return 1;
        }
        let faces = faces_of(
            &hulls.iter().map(|h| &**h).collect::<Vec<_>>(),
            cut_arg(l, 2),
        );
        push_faces(l, &faces);
        1
    }
}

/// `waterleveler.HullPieces(id)`: a hull volume split into pieces that each have one surface
/// plane, as `{{corners, surface}, ...}`: `corners` is a flat table of coordinates and
/// `surface` is `{nx, ny, nz, dist}`. A group gives the pieces of every hull in it. A volume
/// that is not a hull gives nil.
#[cfg(feature = "server")]
#[gmod::lua_function]
pub(crate) unsafe fn l_hull_pieces(l: State) -> i32 {
    unsafe {
        let hulls = hulls_of(l.to_number(1) as u32);
        if hulls.is_empty() {
            l.push_nil();
            return 1;
        }
        let pieces: Vec<_> = hulls.iter().flat_map(|h| h.pieces()).collect();
        l.create_table(pieces.len() as i32, 0);
        for (n, (corners, surface)) in pieces.iter().enumerate() {
            l.create_table(2, 0);
            l.create_table(corners.len() as i32 * 3, 0);
            for (i, c) in corners.iter().flatten().enumerate() {
                l.push_number(f64::from(*c));
                l.raw_seti(-2, i as i32 + 1);
            }
            l.raw_seti(-2, 1);
            l.create_table(4, 0);
            for (i, c) in surface.iter().enumerate() {
                l.push_number(f64::from(*c));
                l.raw_seti(-2, i as i32 + 1);
            }
            l.raw_seti(-2, 2);
            l.raw_seti(-2, n as i32 + 1);
        }
        1
    }
}

/// waterleveler.RemoveVolume(id) -> bool
#[gmod::lua_function]
pub(crate) unsafe fn l_remove_volume(l: State) -> i32 {
    unsafe {
        let id = l.to_number(1) as u32;
        let removed = {
            let mut vols = volumes();
            // Look through the shared reference first: a mutable one rebuilds the brushes.
            let known = vols.with_id(id).next().is_some();
            if known {
                vols.retain(|v| v.id != id);
            }
            known
        };
        l.push_boolean(removed);
        1
    }
}

/// waterleveler.SetVolumeActive(id, active) -> bool
/// Switches a volume off (`false`: the engine and the point queries no longer see
/// it, but it keeps its id) or on again. Returns false if there is no such volume or it
/// already was so.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_volume_active(l: State) -> i32 {
    unsafe {
        let id = l.to_number(1) as u32;
        let active = l.get_boolean(2);
        let moved = {
            let mut vols = volumes();
            // Look through the shared reference first: a mutable one rebuilds the brushes.
            let pending = if active {
                vols.dormant.iter().any(|v| v.id == id)
            } else {
                vols.list.iter().any(|v| v.id == id)
            };
            pending && vols.set_active(id, active)
        };
        l.push_boolean(moved);
        1
    }
}

/// `waterleveler.ClearVolumes()`
#[gmod::lua_function]
pub(crate) fn l_clear_volumes(_l: State) {
    volumes().clear();
}

/// `waterleveler.BeginBatch()`: the changes made from now on reach the engine once, at
/// `EndBatch`, instead of one by one. Always follow it with `EndBatch`.
#[gmod::lua_function]
pub(crate) fn l_begin_batch(_l: State) {
    volumes().begin_batch();
}

/// `waterleveler.EndBatch()`: rebuilds the brushes once for what changed since `BeginBatch`.
#[gmod::lua_function]
pub(crate) fn l_end_batch(_l: State) {
    volumes().end_batch();
}

/// `waterleveler.VolumeCount()`
#[gmod::lua_function]
pub(crate) unsafe fn l_volume_count(l: State) -> i32 {
    unsafe {
        let n = volumes().len();
        l.push_number(n as f64);
        1
    }
}

/// waterleveler.PointInVolume(x, y, z) -> bool (pure lookup, no engine needed)
#[gmod::lua_function]
pub(crate) unsafe fn l_point_in_volume(l: State) -> i32 {
    unsafe {
        let p = [
            l.to_number(1) as f32,
            l.to_number(2) as f32,
            l.to_number(3) as f32,
        ];
        let inside = volumes().contains(p);
        l.push_boolean(inside);
        1
    }
}

/// `waterleveler.BrushCount()` - how many volume brushes are in the engine's collision data
#[gmod::lua_function]
pub(crate) unsafe fn l_brush_count(l: State) -> i32 {
    unsafe {
        l.push_number(engine_brushes::count() as f64);
        1
    }
}

/// `waterleveler.HasBrushes()` - whether the engine's collision data was found
#[gmod::lua_function]
pub(crate) unsafe fn l_has_brushes(l: State) -> i32 {
    unsafe {
        l.push_boolean(engine_brushes::available());
        1
    }
}

/// waterleveler.MoveVolume(id, matrix) -> bool
/// Puts a volume where `matrix` takes the shape it was made with: 12 numbers, the top three
/// rows of a `VMatrix` (rotation and translation, no scale). Inside a batch, many volumes move
/// for one rebuild.
#[gmod::lua_function]
pub(crate) unsafe fn l_move_volume(l: State) -> i32 {
    unsafe {
        let id = l.to_number(1) as u32;
        let mut m = [0f32; 12];
        if l.lua_type(2) != LUA_TTABLE {
            l.push_boolean(false);
            return 1;
        }
        for (i, slot) in m.iter_mut().enumerate() {
            l.raw_geti(2, i as i32 + 1);
            *slot = l.to_number(-1) as f32;
            l.set_top(-2);
        }
        let known = {
            let mut vols = volumes();
            let known = m.iter().all(|n| n.is_finite()) && vols.with_id(id).next().is_some();
            if known {
                vols.move_to(id, &m);
            }
            known
        };
        l.push_boolean(known);
        1
    }
}

/// waterleveler.SetVolumeCurrent(id, x, y, z) -> bool | nil, err
/// The current that carries players swimming in the volume, in units/s. It turns with the
/// volume (set it before the volume is moved). Set it in both realms, so that the client predicts what the server does.
#[gmod::lua_function]
pub(crate) unsafe fn l_set_volume_current(l: State) -> i32 {
    unsafe {
        let current = [2, 3, 4].map(|i| l.to_number(i) as f32);
        if !current.iter().all(|c| c.is_finite()) {
            return fail(l, "a current must be finite");
        }
        let known = volumes().set_current(l.to_number(1) as u32, current);
        l.push_boolean(known);
        1
    }
}

/// Sets `table[name] = f` for the table at stack index `table`.
pub(crate) unsafe fn set_fn(l: State, table: i32, name: &CStr, f: gmod::lua::LuaFunction) {
    unsafe {
        l.push_function(f);
        l.set_field(table, name.as_ptr());
    }
}
