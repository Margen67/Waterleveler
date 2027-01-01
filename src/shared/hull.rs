// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Convex hull volumes: what a Hammer brush made with the Vertex tool can be.

use super::brush::{brush_sides, BrushSide};
use std::sync::{Arc, OnceLock};

/// A Hammer brush has at most this many faces.
pub(crate) const MAX_HULL_FACES: usize = 128;

/// At most this many input points (a 128 face brush has at most 252 vertices).
pub(crate) const MAX_HULL_POINTS: usize = 256;

/// Points this close (in units) to a plane are on it.
const ON_PLANE: f64 = 1e-3;

#[cfg(any(feature = "server", test))]
/// A face whose normal points up by more than this is a candidate for the water's surface.
const UP_MIN: f32 = 1e-3;

#[cfg(any(feature = "server", test))]
/// Corners of a piece of a hull this close (in units) are one.
const PIECE_SLACK: f64 = 0.05;

/// A convex volume as the planes of its faces. Planes face outward: `p` is inside when
/// `normal . p <= dist` for every plane.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hull {
    /// `[nx, ny, nz, dist]` per face.
    pub(crate) planes: Vec<[f32; 4]>,
    /// The face the engine treats as the water surface: the most upward-facing one
    /// (vbsp's `BuildWaterLeaf`), with a flat plane at the top when no face points up.
    pub(crate) surface: [f32; 4],
    /// The corners of each face (same order as `planes`), counter-clockwise seen from outside.
    pub(crate) faces: Vec<Vec<[f32; 3]>>,
    /// The sides of its brush, once they were needed.
    sides: OnceLock<Vec<BrushSide>>,
    /// The hull this one is a copy of, and how far it was moved (not turned) from there.
    pub(crate) moved: Option<(Arc<Self>, [f32; 3])>,
}

/// Whether the box from `lo` to `hi` has a volume.
pub(crate) fn has_volume(lo: [f32; 3], hi: [f32; 3]) -> bool {
    (0..3).all(|k| f64::from(hi[k]) - f64::from(lo[k]) > ON_PLANE)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[2].mul_add(b[2], a[1].mul_add(b[1], a[0] * b[0]))
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1].mul_add(b[2], -(a[2] * b[1])),
        a[2].mul_add(b[0], -(a[0] * b[2])),
        a[0].mul_add(b[1], -(a[1] * b[0])),
    ]
}

fn dot32(n: &[f32; 4], p: [f32; 3]) -> f32 {
    n[2].mul_add(p[2], n[1].mul_add(p[1], n[0] * p[0]))
}

/// The box around a set of corners as (min, max).
fn corner_bounds<'a>(corners: impl IntoIterator<Item = &'a [f32; 3]>) -> ([f32; 3], [f32; 3]) {
    corners.into_iter().fold(
        ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |(lo, hi), c| {
            (
                [0, 1, 2].map(|k| lo[k].min(c[k])),
                [0, 1, 2].map(|k| hi[k].max(c[k])),
            )
        },
    )
}

/// True if two boxes are further apart than the clipping tolerances (`CUT_SLACK` and the 0.05
/// of a flush face), so neither can clip the other.
fn apart(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])) -> bool {
    const GAP: f32 = 0.1;
    (0..3).any(|k| a.1[k] + GAP < b.0[k] || b.1[k] + GAP < a.0[k])
}

/// The corners of the face on the plane `normal . p = dist`: the points on it, without
/// repeats, in counter-clockwise order seen from outside (along `-normal`).
fn polygon(points: &[[f64; 3]], normal: [f64; 3], dist: f64) -> Vec<[f32; 3]> {
    let mut corners: Vec<[f64; 3]> = Vec::new();
    for p in points {
        let on_plane = (dot(normal, *p) - dist).abs() <= ON_PLANE;
        if on_plane
            && !corners.iter().any(|c| {
                let gap = sub(*c, *p);
                dot(gap, gap) < ON_PLANE * ON_PLANE
            })
        {
            corners.push(*p);
        }
    }
    let count = corners.len() as f64;
    let centre = corners.iter().fold([0.0; 3], |sum, c| {
        [
            sum[0] + c[0] / count,
            sum[1] + c[1] / count,
            sum[2] + c[2] / count,
        ]
    });
    // Two axes in the plane, so the corners can be sorted by angle.
    let helper = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let across = [
        normal[1].mul_add(helper[2], -(normal[2] * helper[1])),
        normal[2].mul_add(helper[0], -(normal[0] * helper[2])),
        normal[0].mul_add(helper[1], -(normal[1] * helper[0])),
    ];
    let len = dot(across, across).sqrt();
    let u = across.map(|c| c / len);
    let w = [
        normal[1].mul_add(u[2], -(normal[2] * u[1])),
        normal[2].mul_add(u[0], -(normal[0] * u[2])),
        normal[0].mul_add(u[1], -(normal[1] * u[0])),
    ];
    let angle = |c: &[f64; 3]| {
        let from_centre = sub(*c, centre);
        dot(from_centre, w).atan2(dot(from_centre, u))
    };
    corners.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    corners.iter().map(|c| c.map(|v| v as f32)).collect()
}

/// A face whose corners are all this close (in units) to a plane of another hull lies on it, and
/// is inside it. Planes cut exactly otherwise, so pieces of a face meet with no gap.
const CUT_SLACK: f64 = 0.01;

/// Smaller polygons than this (square units) are slivers and are dropped.
const MIN_AREA: f64 = 1e-3;

/// The part of the convex polygon `poly` on one side of the plane `normal . p = dist`:
/// the far side (`outside`) or the near side.
fn cut(poly: &[[f64; 3]], normal: [f64; 3], dist: f64, outside: bool) -> Vec<[f64; 3]> {
    let side = |p: &[f64; 3]| {
        let d = dot(normal, *p) - dist;
        // Adjacent hulls store their planes independently as f32. Treat a shared edge
        // as on the plane before splitting, or rounding leaves narrow strips at joints.
        if d.abs() <= CUT_SLACK {
            0.0
        } else if outside {
            d
        } else {
            -d
        }
    };
    let Some(start) = poly.first() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Each corner's side is worked out once: the end of one edge starts the next.
    let first = side(start);
    let mut sa = first;
    for (i, a) in poly.iter().enumerate() {
        let (b, sb) = poly.get(i + 1).map_or((start, first), |b| (b, side(b)));
        if sa >= 0.0 {
            out.push(*a);
        }
        if (sa < 0.0 && sb > 0.0) || (sa > 0.0 && sb < 0.0) {
            let t = sa / (sa - sb);
            out.push([0, 1, 2].map(|k| t.mul_add(b[k] - a[k], a[k])));
        }
        sa = sb;
    }
    out
}

fn area(poly: &[[f64; 3]]) -> f64 {
    let mut sum = [0.0; 3];
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let c = [
            a[1].mul_add(b[2], -(a[2] * b[1])),
            a[2].mul_add(b[0], -(a[0] * b[2])),
            a[0].mul_add(b[1], -(a[1] * b[0])),
        ];
        for k in 0..3 {
            sum[k] += c[k];
        }
    }
    dot(sum, sum).sqrt() * 0.5
}

/// The parts of the convex polygon `poly` that are outside the convex shape of `planes`:
/// one piece for each plane the polygon crosses, cut from what the earlier planes left. A polygon
/// that does not reach into the shape stays whole.
fn outside_of(poly: Vec<[f64; 3]>, planes: &[[f32; 4]]) -> Vec<Vec<[f64; 3]>> {
    // Most often one plane has all of it on the far side, which is quick to see.
    let apart = |plane: &[f32; 4]| {
        let [x, y, z, dist] = plane.map(f64::from);
        let mut beyond = false;
        poly.iter().all(|p| {
            let d = dot([x, y, z], *p) - dist;
            beyond |= d > CUT_SLACK;
            d >= -CUT_SLACK
        }) && beyond
    };
    if planes.iter().any(apart) {
        return vec![poly];
    }
    let mut pieces = Vec::new();
    let mut rest = poly.clone();
    for plane in planes {
        let normal = [
            f64::from(plane[0]),
            f64::from(plane[1]),
            f64::from(plane[2]),
        ];
        let dist = f64::from(plane[3]);
        if rest
            .iter()
            .all(|p| (dot(normal, *p) - dist).abs() <= CUT_SLACK)
        {
            continue;
        }
        let beyond = cut(&rest, normal, dist, true);
        if beyond.len() >= 3 && area(&beyond) > MIN_AREA {
            pieces.push(beyond);
        }
        rest = cut(&rest, normal, dist, false);
        if rest.len() < 3 {
            // Nothing is left inside.
            return vec![poly];
        }
    }
    // What is left is inside every plane: it is inside the shape and is dropped.
    pieces
}

impl Hull {
    /// The sides of the collision brush for this hull.
    pub(crate) fn sides(&self) -> &[BrushSide] {
        self.sides.get_or_init(|| {
            let Some((from, by)) = &self.moved else {
                return brush_sides(self);
            };
            let mut sides = from.sides().to_vec();
            for side in &mut sides {
                side.plane[3] += dot32(&side.plane, *by);
            }
            sides
        })
    }

    /// This hull cut off below the height `cut`: what is left of it above, with a new bottom
    /// face there. `None` when nothing is left or it is not worth cutting (nothing is below).
    pub(crate) fn trimmed(&self, cut: f32) -> Option<Self> {
        let mut points: Vec<[f32; 3]> = Vec::new();
        let mut below = false;
        for face in &self.faces {
            for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
                below |= a[2] < cut;
                if a[2] >= cut {
                    points.push(*a);
                }
                if (a[2] >= cut) != (b[2] >= cut) {
                    let t = (cut - a[2]) / (b[2] - a[2]);
                    points.push([0, 1, 2].map(|k| t.mul_add(b[k] - a[k], a[k])));
                }
            }
        }
        if !below {
            return None;
        }
        points.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        points.dedup_by(|p, q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-4));
        Self::from_points(&points).ok().map(|(hull, _, _)| hull)
    }

    /// The hull of `points`, with the box around them. Fails for fewer than four points,
    /// non-finite or flat input, and for more than `MAX_HULL_FACES` faces.
    pub(crate) fn from_points(
        points: &[[f32; 3]],
    ) -> Result<(Self, [f32; 3], [f32; 3]), &'static str> {
        if points.len() < 4 {
            return Err("a hull needs at least 4 points");
        }
        if points.len() > MAX_HULL_POINTS {
            return Err("too many points for a hull (limit 256)");
        }
        if points.iter().flatten().any(|c| !c.is_finite()) {
            return Err("hull points must be finite");
        }
        let pts: Vec<[f64; 3]> = points.iter().map(|p| p.map(f64::from)).collect();
        // The points in the order they are tried against a plane. One that ruled a plane out moves
        // forward, as it is likely to rule out the next one too.
        let mut tried = pts.clone();
        let mut planes: Vec<([f64; 3], f64)> = Vec::new();
        for i in 0..pts.len() {
            for j in i + 1..pts.len() {
                let u = sub(pts[j], pts[i]);
                for k in j + 1..pts.len() {
                    let cross = cross(u, sub(pts[k], pts[i]));
                    let len = dot(cross, cross).sqrt();
                    if len < 1e-9 {
                        continue; // collinear
                    }
                    let unit = cross.map(|c| c / len);
                    let offset = dot(unit, pts[i]);
                    let (mut above, mut below) = (false, false);
                    let beyond = tried.iter().position(|point| {
                        let side = dot(unit, *point) - offset;
                        above |= side > ON_PLANE;
                        below |= side < -ON_PLANE;
                        above && below
                    });
                    if let Some(at) = beyond {
                        tried.swap(at, at / 2);
                        continue; // points on both sides: not a face
                    }
                    if !above && !below {
                        return Err("hull points are flat");
                    }
                    // Facing outward: every point is on the inner side.
                    let (normal, dist) = if above {
                        (unit.map(|c| -c), -offset)
                    } else {
                        (unit, offset)
                    };
                    let same = |(other, other_dist): &([f64; 3], f64)| {
                        dot(*other, normal) > 1.0 - 1e-9 && (other_dist - dist).abs() < ON_PLANE
                    };
                    if !planes.iter().any(same) {
                        if planes.len() == MAX_HULL_FACES {
                            return Err("a hull has at most 128 faces");
                        }
                        planes.push((normal, dist));
                    }
                }
            }
        }
        if planes.len() < 4 {
            return Err("hull points are flat");
        }
        let faces = planes
            .iter()
            .map(|(normal, dist)| polygon(&pts, *normal, *dist))
            .collect();
        let planes: Vec<[f32; 4]> = planes
            .iter()
            .map(|(n, d)| [n[0] as f32, n[1] as f32, n[2] as f32, *d as f32])
            .collect();
        let mut lo = points[0];
        let mut hi = points[0];
        for p in points {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let surface = Self::surface_of(planes.iter().copied()).unwrap_or([0.0, 0.0, 1.0, hi[2]]);
        Ok((
            Self {
                planes,
                surface,
                faces,
                sides: OnceLock::new(),
                moved: None,
            },
            lo,
            hi,
        ))
    }

    /// The box from `lo` to `hi` as a hull; `None` if it has no volume.
    pub(crate) fn from_box(lo: [f32; 3], hi: [f32; 3]) -> Option<Self> {
        if !has_volume(lo, hi) {
            return None;
        }
        let (mut planes, mut faces) = (Vec::with_capacity(6), Vec::with_capacity(6));
        for axis in 0..3 {
            for (sign, at) in [(-1.0, lo[axis]), (1.0, hi[axis])] {
                let mut plane = [0.0, 0.0, 0.0, sign * at];
                plane[axis] = sign;
                planes.push(plane);
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut face: Vec<_> = [
                    (lo[u], lo[v]),
                    (hi[u], lo[v]),
                    (hi[u], hi[v]),
                    (lo[u], hi[v]),
                ]
                .map(|(across, up)| {
                    let mut corner = [at; 3];
                    (corner[u], corner[v]) = (across, up);
                    corner
                })
                .into();
                if sign < 0.0 {
                    face.reverse();
                }
                faces.push(face);
            }
        }
        Some(Self {
            planes,
            surface: [0.0, 0.0, 1.0, hi[2]],
            faces,
            sides: OnceLock::new(),
            moved: None,
        })
    }

    /// This hull rotated and then moved by `m`, a 3x4 matrix in rows (`p' = R p + t`), and the
    /// box around the result.
    pub(crate) fn transformed(&self, m: &[f32; 12]) -> (Self, [f32; 3], [f32; 3]) {
        let turn = |p: [f32; 3]| {
            [0, 4, 8].map(|r| m[r + 2].mul_add(p[2], m[r + 1].mul_add(p[1], m[r] * p[0])))
        };
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let faces: Vec<Vec<[f32; 3]>> = self
            .faces
            .iter()
            .map(|face| {
                face.iter()
                    .map(|&c| {
                        let turned = turn(c);
                        let p = [0, 1, 2].map(|k| turned[k] + m[k * 4 + 3]);
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                        p
                    })
                    .collect()
            })
            .collect();
        let planes: Vec<[f32; 4]> = self
            .planes
            .iter()
            .map(|&[x, y, z, d]| {
                let n = turn([x, y, z]);
                let shift = n[2].mul_add(m[11], n[1].mul_add(m[7], n[0] * m[3]));
                [n[0], n[1], n[2], d + shift]
            })
            .collect();
        let surface = Self::surface_of(planes.iter().copied()).unwrap_or([0.0, 0.0, 1.0, hi[2]]);
        let hull = Self {
            planes,
            surface,
            faces,
            sides: OnceLock::new(),
            moved: None,
        };
        (hull, lo, hi)
    }

    /// The most upward-facing plane (highest `normal.z`, above zero), the higher one on a tie.
    fn surface_of(planes: impl IntoIterator<Item = [f32; 4]>) -> Option<[f32; 4]> {
        planes.into_iter().filter(|p| p[2] > 0.0).reduce(|best, p| {
            let tie = (p[2] - best[2]).abs() < 1e-6;
            if p[2] > best[2] + 1e-6 || (tie && p[3] > best[3]) {
                p
            } else {
                best
            }
        })
    }

    /// The most upward-facing plane of a group of hulls: one connected body of water has
    /// one surface plane.
    pub(crate) fn group_surface<'a>(hulls: impl IntoIterator<Item = &'a Self>) -> Option<[f32; 4]> {
        Self::surface_of(hulls.into_iter().map(|h| h.surface))
    }

    /// The faces of a group of hulls that make up one body (an L is two boxes) as seen from
    /// outside: a face, or the part of it, that lies inside another hull of the group is left
    /// out, so the joint between two hulls is not drawn. Where two hulls share a face plane
    /// facing the same way (flush tops that overlap), the earlier hull keeps it. Each face may
    /// come back as several convex polygons.
    pub(crate) fn group_faces(hulls: &[&Self]) -> Vec<Vec<[f32; 3]>> {
        let bounds: Vec<_> = hulls
            .iter()
            .map(|h| corner_bounds(h.faces.iter().flatten()))
            .collect();
        let mut out = Vec::new();
        for (i, hull) in hulls.iter().enumerate() {
            for (face, plane) in hull.faces.iter().zip(&hull.planes) {
                let face_bounds = corner_bounds(face);
                // The hulls that can clip this face: near enough to touch it, and not flush
                // with it (flush with one of the other's faces and facing the same way: the
                // earlier hull keeps the face, so both are not removed).
                let mut clippers = hulls.iter().enumerate().filter_map(|(j, other)| {
                    (i != j
                        && !apart(face_bounds, bounds[j])
                        && !(j > i
                            && other.planes.iter().any(|q| {
                                dot32(&[q[0], q[1], q[2], 0.0], [plane[0], plane[1], plane[2]])
                                    > 0.999
                                    && (q[3] - plane[3]).abs() < 0.05
                            })))
                    .then_some(other)
                });
                // Nothing clips it: it goes out as it is.
                let Some(first) = clippers.next() else {
                    out.push(face.clone());
                    continue;
                };
                let mut parts = outside_of(
                    face.iter().map(|c| c.map(f64::from)).collect(),
                    &first.planes,
                );
                // Fully hidden by the hulls so far: the rest cannot bring it back.
                while !parts.is_empty() {
                    let Some(other) = clippers.next() else { break };
                    parts = parts
                        .into_iter()
                        .flat_map(|part| outside_of(part, &other.planes))
                        .collect();
                }
                out.extend(parts.iter().map(|part| {
                    part.iter()
                        .map(|c| c.map(|v| v as f32))
                        .collect::<Vec<[f32; 3]>>()
                }));
            }
        }
        out
    }

    #[cfg(any(feature = "server", test))]
    /// The hull split into pieces that each have one upward-facing face, so one surface plane
    /// is the water's surface everywhere in the piece: the part of the hull straight below each
    /// upward-facing face. Each piece is its corners and its surface plane. A hull with one
    /// upward-facing face (or none) is its own single piece.
    pub(crate) fn pieces(&self) -> Vec<(Vec<[f32; 3]>, [f32; 4])> {
        let up: Vec<usize> = (0..self.planes.len())
            .filter(|&i| self.planes[i][2] > UP_MIN)
            .collect();
        if up.len() < 2 {
            let mut corners: Vec<[f32; 3]> = Vec::new();
            for c in self.faces.iter().flatten() {
                if !corners.contains(c) {
                    corners.push(*c);
                }
            }
            return vec![(corners, self.surface)];
        }
        let faces: Vec<Vec<[f64; 3]>> = self
            .faces
            .iter()
            .map(|face| face.iter().map(|c| c.map(f64::from)).collect())
            .collect();
        let mut pieces = Vec::new();
        for i in up {
            // The column over the face has a vertical wall along each edge, as seen from above.
            let top = &faces[i];
            let flat: Vec<_> = top.iter().map(|c| [c[0], c[1], 0.0]).collect();
            let around: f64 = flat
                .iter()
                .zip(flat.iter().cycle().skip(1))
                .map(|(a, b)| dot(sub(*b, *a), sub(*b, *a)).sqrt())
                .sum();
            // A sliver (a nearly vertical face) is not a body: it is skipped.
            if area(&flat) < PIECE_SLACK * around {
                continue;
            }
            let walls: Vec<([f64; 3], f64)> = top
                .iter()
                .zip(top.iter().cycle().skip(1))
                .filter_map(|(a, b)| {
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let len = dx.hypot(dy);
                    let n = [dy / len, -dx / len, 0.0];
                    (len >= 1e-4).then(|| (n, dot(n, *a)))
                })
                .collect();
            // No three walls meet in a point, so every corner of the piece is on a face of the hull.
            let mut corners: Vec<[f64; 3]> = Vec::new();
            for face in &faces {
                let mut part = face.clone();
                for &(n, dist) in &walls {
                    part = cut(&part, n, dist, false);
                }
                for p in part {
                    let repeat = corners.iter().any(|c| {
                        let gap = sub(*c, p);
                        dot(gap, gap) < PIECE_SLACK * PIECE_SLACK
                    });
                    if !repeat {
                        corners.push(p);
                    }
                }
            }
            // Nor is a face with nothing below it.
            let plane = self.planes[i].map(f64::from);
            let below =
                |c: &[f64; 3]| dot([plane[0], plane[1], plane[2]], *c) < plane[3] - PIECE_SLACK;
            if corners.iter().any(below) {
                let corners = corners.iter().map(|c| c.map(|v| v as f32)).collect();
                pieces.push((corners, self.planes[i]));
            }
        }
        pieces
    }

    /// True if `p` is inside, or touching, the hull.
    pub(crate) fn contains_point(&self, p: [f32; 3]) -> bool {
        self.planes.iter().all(|pl| dot32(pl, p) - pl[3] <= 0.0)
    }
}
