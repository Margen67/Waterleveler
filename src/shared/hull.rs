// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Convex hull volumes: what a Hammer brush made with the Vertex tool can be.

/// A Hammer brush has at most this many faces.
pub(crate) const MAX_HULL_FACES: usize = 128;

/// At most this many input points (a 128 face brush has at most 252 vertices).
pub(crate) const MAX_HULL_POINTS: usize = 256;

/// Points this close (in units) to a plane are on it.
const ON_PLANE: f64 = 1e-3;

/// A convex volume as the planes of its faces. Planes face outward: `p` is inside when
/// `normal . p <= dist` for every plane.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hull {
    /// `[nx, ny, nz, dist]` per face.
    pub(crate) planes: Vec<[f32; 4]>,
    /// The face the engine treats as the water surface: the most upward-facing one
    /// (vbsp's `BuildWaterLeaf`), with a flat plane at the top when no face points up.
    pub(crate) surface: [f32; 4],
}

/// Where a segment crosses a hull: the fractions at which it enters and leaves (not
/// clamped to 0..1) and the face it enters through (`normal` is zero when it starts inside).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HullClip {
    pub(crate) enter: f32,
    pub(crate) exit: f32,
    pub(crate) normal: [f32; 3],
    pub(crate) dist: f32,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[2].mul_add(b[2], a[1].mul_add(b[1], a[0] * b[0]))
}

fn dot32(n: &[f32; 4], p: [f32; 3]) -> f32 {
    n[2].mul_add(p[2], n[1].mul_add(p[1], n[0] * p[0]))
}

/// How far a box of half-size `ext` reaches along `plane`'s normal.
fn reach(plane: &[f32; 4], ext: [f32; 3]) -> f32 {
    plane[2].abs().mul_add(
        ext[2],
        plane[1].abs().mul_add(ext[1], plane[0].abs() * ext[0]),
    )
}

impl Hull {
    /// The hull of `points`, with the box around them. Fails for fewer than four points,
    /// non-finite or flat input, and for more than `MAX_HULL_FACES` faces.
    #[cfg_attr(not(test), allow(dead_code))] // the Lua API builds hulls in the next stage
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
        let mut planes: Vec<([f64; 3], f64)> = Vec::new();
        for i in 0..pts.len() {
            for j in i + 1..pts.len() {
                for k in j + 1..pts.len() {
                    let (u, w) = (sub(pts[j], pts[i]), sub(pts[k], pts[i]));
                    let cross = [
                        u[1].mul_add(w[2], -(u[2] * w[1])),
                        u[2].mul_add(w[0], -(u[0] * w[2])),
                        u[0].mul_add(w[1], -(u[1] * w[0])),
                    ];
                    let len = dot(cross, cross).sqrt();
                    if len < 1e-9 {
                        continue; // collinear
                    }
                    let unit = cross.map(|c| c / len);
                    let offset = dot(unit, pts[i]);
                    let (mut above, mut below) = (false, false);
                    for point in &pts {
                        let side = dot(unit, *point) - offset;
                        above |= side > ON_PLANE;
                        below |= side < -ON_PLANE;
                        if above && below {
                            break;
                        }
                    }
                    if above && below {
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
        let surface = Self::surface_of(&planes).unwrap_or([0.0, 0.0, 1.0, hi[2]]);
        Ok((Self { planes, surface }, lo, hi))
    }

    /// The most upward-facing plane (highest `normal.z`, above zero), the higher one on a tie.
    fn surface_of(planes: &[[f32; 4]]) -> Option<[f32; 4]> {
        planes
            .iter()
            .filter(|p| p[2] > 0.0)
            .copied()
            .reduce(|best, p| {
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
    #[cfg_attr(not(test), allow(dead_code))] // used with groups in a later stage
    pub(crate) fn group_surface<'a>(hulls: impl IntoIterator<Item = &'a Self>) -> Option<[f32; 4]> {
        let planes: Vec<[f32; 4]> = hulls.into_iter().map(|h| h.surface).collect();
        Self::surface_of(&planes)
    }

    /// True if `p` is inside, or touching, the hull grown by a box of half-size `ext`.
    pub(crate) fn contains(&self, p: [f32; 3], ext: [f32; 3]) -> bool {
        self.planes
            .iter()
            .all(|pl| dot32(pl, p) - pl[3] <= reach(pl, ext))
    }

    /// Where the segment `s + t*d` crosses the hull grown by `ext`, `None` if it never does.
    pub(crate) fn clip(&self, s: [f32; 3], d: [f32; 3], ext: [f32; 3]) -> Option<HullClip> {
        let mut clip = HullClip {
            enter: f32::NEG_INFINITY,
            exit: f32::INFINITY,
            normal: [0.0; 3],
            dist: 0.0,
        };
        for pl in &self.planes {
            let dist = dot32(pl, s) - pl[3] - reach(pl, ext);
            let slope = dot32(pl, d);
            if slope.abs() < 1e-9 {
                if dist > 0.0 {
                    return None;
                }
                continue;
            }
            let t = -dist / slope;
            if slope < 0.0 {
                if t > clip.enter {
                    clip.enter = t;
                    clip.normal = [pl[0], pl[1], pl[2]];
                    clip.dist = pl[3];
                }
            } else {
                clip.exit = clip.exit.min(t);
            }
            if clip.enter > clip.exit {
                return None;
            }
        }
        Some(clip)
    }
}
