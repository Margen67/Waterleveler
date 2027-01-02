// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::shared::engine_brushes;
use crate::*;
use gmod::lua::{
    LuaFunction, State, LUA_TNIL, LUA_TNONE, LUA_TNUMBER, LUA_TSTRING, LUA_TTABLE, LUA_TUSERDATA,
};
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

/// The results of `body`, or of `fail` with its error.
pub(crate) unsafe fn or_fail(
    l: State,
    body: impl FnOnce() -> Result<i32, Cow<'static, str>>,
) -> i32 {
    body().unwrap_or_else(|why| unsafe { fail(l, &why) })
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

/// waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, liquid [, preview]]) -> id | nil, err
/// Adds a world-space box in which the engine sees water, or slime when `liquid` is
/// "slime" ("water" is the default). With `preview` it only replaces the last preview, which the
/// client can draw as the game's own water: nothing else sees it, and it is not one of the 256.
#[gmod::lua_function]
pub(crate) unsafe fn l_add_volume(l: State) -> i32 {
    unsafe {
        or_fail(l, || {
            let mut v = [0f64; 6];
            for (idx, slot) in (1..).zip(&mut v) {
                if l.lua_type(idx) != LUA_TNUMBER {
                    return Err("AddVolume needs 6 numbers: x1, y1, z1, x2, y2, z2".into());
                }
                *slot = l.to_number(idx);
                if !slot.is_finite() {
                    return Err("AddVolume coordinates must be finite".into());
                }
            }
            let contents = parse_liquid(l, 7)?;
            let min = [0, 1, 2].map(|k| v[k].min(v[k + 3]) as f32);
            let max = [0, 1, 2].map(|k| v[k].max(v[k + 3]) as f32);
            l.push_number(f64::from(insert(
                [(None, min, max)],
                contents,
                l.get_boolean(8),
            )?));
            Ok(1)
        })
    }
}

/// Adds the shapes (each with the box around it) as one volume and returns its id.
fn insert(
    shapes: impl IntoIterator<
        Item = (Option<Arc<Hull>>, [f32; 3], [f32; 3]),
        IntoIter: ExactSizeIterator,
    >,
    contents: Contents,
    preview: bool,
) -> Result<u32, &'static str> {
    let shapes = shapes.into_iter();
    let mut vols = volumes();
    if !preview && vols.len() + vols.dormant.len() + shapes.len() > MAX_VOLUMES {
        return Err("too many volumes (limit 256)");
    }
    let id = NEXT_VOLUME_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let shapes = shapes.map(|(hull, min, max)| Volume {
        id,
        min,
        max,
        contents,
        hull,
        ..Volume::default()
    });
    if preview {
        vols.set_preview(shapes);
    } else {
        vols.extend(shapes);
    }
    drop(vols);
    Ok(id)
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
        or_fail(l, || {
            let points = read_points(l, 1, "AddHull")?;
            let contents = parse_liquid(l, 2)?;
            add_hulls(l, vec![Hull::from_points(&points)?], contents, false)
        })
    }
}

/// A hull and the box around it.
type Built = (Hull, [f32; 3], [f32; 3]);

/// Adds the hulls as one volume, and pushes its id and surface plane.
unsafe fn add_hulls(
    l: State,
    hulls: Vec<Built>,
    contents: Contents,
    preview: bool,
) -> Result<i32, Cow<'static, str>> {
    let surface = Hull::group_surface(hulls.iter().map(|(h, ..)| h)).unwrap_or(hulls[0].0.surface);
    let hulls = hulls
        .into_iter()
        .map(|(h, min, max)| (Some(Arc::new(h)), min, max));
    let id = insert(hulls, contents, preview)?;
    unsafe {
        l.push_number(f64::from(id));
        for c in surface {
            l.push_number(f64::from(c));
        }
    }
    Ok(5)
}

/// A group has at most this many hulls.
const MAX_GROUP_HULLS: i32 = 32;

/// waterleveler.AddHullGroup({points, points, ...} [, liquid [, preview]]) -> id, nx, ny, nz, dist | nil, err
/// Adds one volume made of several convex hulls (each a flat table of numbers, as for `AddHull`):
/// a shape that is not convex, like an L. The hulls may touch or overlap. They share the id,
/// so removing it removes them all. Returns the id and the surface plane of the group (its
/// most upward-facing face). `preview` as for `AddVolume`.
#[gmod::lua_function]
pub(crate) unsafe fn l_add_hull_group(l: State) -> i32 {
    unsafe {
        or_fail(l, || {
            let count = group_size(l, "AddHullGroup")?;
            let contents = parse_liquid(l, 2)?;
            let hulls = read_group(l, count, "AddHullGroup", |i| format!("hull {i}: "))?;
            add_hulls(l, hulls, contents, l.get_boolean(3))
        })
    }
}

/// How many hulls the group at stack index 1 has.
unsafe fn group_size(l: State, what: &str) -> Result<i32, String> {
    unsafe {
        if l.lua_type(1) != LUA_TTABLE {
            return Err(format!("{what} needs a table of tables of numbers"));
        }
        let count = l.len(1);
        if !(1..=MAX_GROUP_HULLS).contains(&count) {
            return Err("a group has 1 to 32 hulls".into());
        }
        Ok(count)
    }
}

/// Reads the `count` hulls of the group at stack index 1. What is wrong with a hull starts with its
/// `name`.
unsafe fn read_group(
    l: State,
    count: i32,
    what: &str,
    name: impl Fn(i32) -> String,
) -> Result<Vec<Built>, String> {
    let hull = |i| {
        let points = unsafe {
            l.raw_geti(1, i);
            let points = read_points(l, -1, what);
            l.set_top(-2);
            points?
        };
        Hull::from_points(&points).map_err(|why| name(i) + why)
    };
    (1..=count).map(hull).collect()
}

/// waterleveler.GroupFaces({points, points, ...} [, cutZ]) -> { {x1, y1, z1, x2, ...}, ... } | nil, err
/// The outer faces of a group of hulls (see `AddHullGroup`) without adding anything: what the
/// tool's preview draws.
#[gmod::lua_function]
pub(crate) unsafe fn l_group_faces(l: State) -> i32 {
    unsafe {
        or_fail(l, || {
            let count = group_size(l, "GroupFaces")?;
            let hulls = read_group(l, count, "GroupFaces", |_| String::new())?;
            push_faces(l, &faces_of(hulls.iter().map(|(h, ..)| h), cut_arg(l, 2)));
            Ok(1)
        })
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
fn faces_of<'a>(hulls: impl Iterator<Item = &'a Hull>, cut: Option<f32>) -> Vec<Vec<[f32; 3]>> {
    let mut hulls: Vec<_> = hulls.map(Cow::Borrowed).collect();
    if let Some(cut) = cut {
        // A hull that lies wholly below the cut has nothing left above it: it is left out. (Used
        // uncut it would stick out below the new bottom, and its joint walls with the other hulls,
        // which are cut off there, would show as walls inside the volume.)
        let above = |h: &Hull| h.corners.iter().any(|c| c[2] > cut + 1e-3);
        if hulls.iter().any(|h| above(h)) {
            hulls.retain(|h| above(h));
        }
        for hull in &mut hulls {
            if let Some(trimmed) = hull.trimmed(cut) {
                *hull = Cow::Owned(trimmed);
            }
        }
    }
    match &hulls[..] {
        [hull] => hull.faces(),
        hulls => Hull::group_faces(&hulls.iter().map(|h| &**h).collect::<Vec<_>>()),
    }
}

/// Pushes a table of the numbers.
unsafe fn push_numbers(l: State, numbers: &[f32]) {
    unsafe {
        l.create_table(numbers.len() as i32, 0);
        for (i, n) in (1..).zip(numbers) {
            l.push_number(f64::from(*n));
            l.raw_seti(-2, i);
        }
    }
}

/// Pushes `faces` as a table of flat tables of corners.
unsafe fn push_faces(l: State, faces: &[Vec<[f32; 3]>]) {
    unsafe {
        l.create_table(faces.len() as i32, 0);
        for (i, face) in (1..).zip(faces) {
            push_numbers(l, face.as_flattened());
            l.raw_seti(-2, i);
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
        } else {
            push_faces(l, &faces_of(hulls.iter().map(|h| &**h), cut_arg(l, 2)));
        }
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
        for (i, (corners, surface)) in (1..).zip(&pieces) {
            l.create_table(2, 0);
            push_numbers(l, corners.as_flattened());
            l.raw_seti(-2, 1);
            push_numbers(l, surface);
            l.raw_seti(-2, 2);
            l.raw_seti(-2, i);
        }
        1
    }
}

/// waterleveler.RemoveVolume(id) -> bool
#[gmod::lua_function]
pub(crate) unsafe fn l_remove_volume(l: State) -> i32 {
    unsafe {
        let removed = volumes().remove(l.to_number(1) as u32);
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
        let moved = volumes().set_active(l.to_number(1) as u32, l.get_boolean(2));
        l.push_boolean(moved);
        1
    }
}

/// `waterleveler.ClearVolumes()`
#[gmod::lua_function]
pub(crate) fn l_clear_volumes(_l: State) {
    volumes().clear();
}

/// `waterleveler.BeginBatch()`: the changes made from now on reach the engine once, at its
/// `EndBatch`, instead of one by one. Always follow it with `EndBatch`. Batches can be nested.
#[gmod::lua_function]
pub(crate) fn l_begin_batch(_l: State) {
    volumes().begin_batch();
}

/// `waterleveler.EndBatch()`: rebuilds the brushes once for what changed, if no other batch is open.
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

/// waterleveler.PointInVolume(x, y, z [, id]) -> bool (pure lookup, no engine needed): in any
/// volume, or in that one
#[gmod::lua_function]
pub(crate) unsafe fn l_point_in_volume(l: State) -> i32 {
    unsafe {
        let only = (l.lua_type(4) == LUA_TNUMBER).then(|| l.to_number(4) as u32);
        let inside = volumes().contains([1, 2, 3].map(|i| l.to_number(i) as f32), only);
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
        let known = m.iter().all(|n| n.is_finite()) && volumes().move_to(id, &m);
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

/// Sets `table[name] = f` for each, in the table at stack index `table`.
pub(crate) unsafe fn set_fns(l: State, table: i32, fns: &[(&CStr, LuaFunction)]) {
    for (name, f) in fns {
        unsafe {
            l.push_function(*f);
            l.set_field(table, name.as_ptr());
        }
    }
}

/// Makes the global `waterlevelercore`, with what both realms have and `own`.
pub(crate) unsafe fn set_library(l: State, own: &[(&CStr, LuaFunction)]) {
    let shared: [(&CStr, LuaFunction); 17] = [
        (c"AddVolume", l_add_volume),
        (c"RemoveVolume", l_remove_volume),
        (c"SetVolumeActive", l_set_volume_active),
        (c"AddHull", l_add_hull),
        (c"AddHullGroup", l_add_hull_group),
        (c"GroupFaces", l_group_faces),
        (c"HullFaces", l_hull_faces),
        (c"ClearVolumes", l_clear_volumes),
        (c"BeginBatch", l_begin_batch),
        (c"EndBatch", l_end_batch),
        (c"VolumeCount", l_volume_count),
        (c"PointInVolume", l_point_in_volume),
        (c"HasBrushes", l_has_brushes),
        (c"MoveVolume", l_move_volume),
        (c"SetVolumeCurrent", l_set_volume_current),
        (c"BrushCount", l_brush_count),
        (c"HookStatus", l_hook_status),
    ];
    unsafe {
        l.create_table(0, (shared.len() + own.len()) as i32);
        let table = l.get_top();
        set_fns(l, table, &shared);
        set_fns(l, table, own);
        l.set_global(c"waterlevelercore".as_ptr());
    }
}
