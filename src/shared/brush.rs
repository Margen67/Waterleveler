// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// A hull as the sides of a collision brush, the way vbsp's `AddBrushBevels` builds them.
use super::hull::{has_volume, Hull};
use std::collections::HashSet;

/// One side of a collision brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BrushSide {
    /// `[nx, ny, nz, dist]`, facing outward.
    pub(crate) plane: [f32; 4],
    /// Added only so box traces are right: not a face of the hull.
    pub(crate) bevel: bool,
}

/// What `brush_sides` gives for the box from `lo` to `hi`; `None` if it has no volume.
pub(crate) fn box_sides(lo: [f32; 3], hi: [f32; 3]) -> Option<[BrushSide; 6]> {
    has_volume(lo, hi).then(|| {
        std::array::from_fn(|i| {
            let (axis, sign) = (i / 2, if i % 2 == 0 { -1.0 } else { 1.0 });
            let mut plane = [0.0, 0.0, 0.0, sign * [lo, hi][i % 2][axis]];
            plane[axis] = sign;
            BrushSide {
                plane,
                bevel: false,
            }
        })
    })
}

/// The sides of the brush for `hull`. The engine traces a box by moving each plane out by how
/// far the box reaches along it, which is too far past sharp edges unless there are extra
/// planes there. The first six sides are the axial ones (-x, +x, -y, +y, -z, +z), then the
/// other faces, then the edge bevels.
pub(crate) fn brush_sides(hull: &Hull) -> Vec<BrushSide> {
    // Faces that meet share corners to the bit: each corner once.
    let mut corners: Vec<[f32; 3]> = hull.faces.concat();
    corners.sort_unstable_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    });
    corners.dedup();
    let mut sides = Vec::with_capacity(hull.planes.len() + 6);
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let mut normal = [0.0; 3];
            normal[axis] = sign;
            let face = hull
                .planes
                .iter()
                .find(|p| p[axis] * sign > 1.0 - 1e-6)
                .map(|p| p[3]);
            let dist = face.unwrap_or_else(|| {
                corners
                    .iter()
                    .map(|c| c[axis] * sign)
                    .fold(f32::NEG_INFINITY, f32::max)
            });
            sides.push(BrushSide {
                plane: [normal[0], normal[1], normal[2], dist],
                bevel: face.is_none(),
            });
        }
    }
    for &plane in &hull.planes {
        if !plane[..3].iter().any(|n| n.abs() > 1.0 - 1e-6) {
            sides.push(BrushSide {
                plane,
                bevel: false,
            });
        }
    }
    // The corner that ruled the last plane out: it often rules out the next one too.
    let mut last = 0;
    let mut seen = HashSet::new();
    for face in &hull.faces {
        for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
            // The face on the other side most often has the same edge the other way round.
            let [from, to] = [a, b].map(|p| p.map(f32::to_bits));
            if seen.contains(&(to, from)) {
                continue;
            }
            seen.insert((from, to));
            let edge = [0, 1, 2].map(|k| b[k] - a[k]);
            let len = edge[0].hypot(edge[1]).hypot(edge[2]);
            // An edge along an axis only leads to axial planes, which are all there.
            if len < 0.5 || edge.iter().any(|e| (e / len).abs() > 1.0 - 1e-5) {
                continue;
            }
            for axis in 0..3 {
                for sign in [-1.0f32, 1.0] {
                    // The plane through the edge and parallel to the axis.
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut normal = [0.0; 3];
                    normal[u] = edge[v] * sign;
                    normal[v] = -edge[u] * sign;
                    let across = normal[u].hypot(normal[v]);
                    if across < 1e-4 * len {
                        continue;
                    }
                    let normal = normal.map(|n: f32| n / across);
                    let along = |p: &[f32; 3]| {
                        normal[2].mul_add(p[2], normal[1].mul_add(p[1], normal[0] * p[0]))
                    };
                    let dist = along(a);
                    // It is a side of the brush only if the whole hull is behind it.
                    let beyond = |c: &[f32; 3]| along(c) - dist > 0.1;
                    if beyond(&corners[last]) {
                        continue;
                    }
                    let known = sides.iter().any(|s| {
                        (s.plane[3] - dist).abs() < 0.01
                            && (0..3).all(|k| (s.plane[k] - normal[k]).abs() < 1e-4)
                    });
                    if known {
                        continue;
                    }
                    if let Some(at) = corners.iter().position(beyond) {
                        last = at;
                    } else {
                        sides.push(BrushSide {
                            plane: [normal[0], normal[1], normal[2], dist],
                            bevel: true,
                        });
                    }
                }
            }
        }
    }
    sides
}
