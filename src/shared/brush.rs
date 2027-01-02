// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// A hull as the sides of a collision brush, the way vbsp's `AddBrushBevels` builds them.
use super::hull::{corner_bounds, dot32, Hull};

/// One side of a collision brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BrushSide {
    /// `[nx, ny, nz, dist]`, facing outward.
    pub(crate) plane: [f32; 4],
    /// Added only so box traces are right: not a face of the hull.
    pub(crate) bevel: bool,
}

/// Lengths (in units) up to this are only rounding: near the edge of the map one step is 0.004.
const ROUNDING: f32 = 0.01;

/// The sides of the box from `lo` to `hi`: -x, +x, -y, +y, -z, +z.
pub(crate) fn box_sides(lo: [f32; 3], hi: [f32; 3], bevel: bool) -> [BrushSide; 6] {
    std::array::from_fn(|i| {
        let (axis, sign) = (i / 2, if i % 2 == 0 { -1.0 } else { 1.0 });
        let mut plane = [0.0, 0.0, 0.0, sign * [lo, hi][i % 2][axis]];
        plane[axis] = sign;
        BrushSide { plane, bevel }
    })
}

/// The sides of the brush for `hull`. The engine traces a box by moving each plane out by how
/// far the box reaches along it, which is too far past sharp edges unless there are extra
/// planes there. The first six sides are those of the box around it, then the other faces, then
/// the edge bevels.
pub(crate) fn brush_sides(hull: &Hull) -> Vec<BrushSide> {
    let corners = &hull.corners;
    let (lo, hi) = corner_bounds(corners);
    let mut sides = box_sides(lo, hi, true).to_vec();
    for (&plane, face) in hull.planes.iter().zip(&hull.shape.faces) {
        // A face is a side of the box only if it is tilted by no more than rounding: otherwise its
        // distance, far from the origin, says nothing about the box.
        let same = |i: &usize| {
            let (side, axis) = (sides[*i].plane, i / 2);
            side[axis] * plane[axis] > 1.0 - 1e-6
                && face
                    .iter()
                    .map(|&c| side[axis] * corners[usize::from(c)][axis])
                    .all(|reach| side[3] - reach <= ROUNDING)
        };
        if let Some(i) = (0..6).find(same) {
            sides[i].bevel = false;
        } else {
            let bevel = false;
            sides.push(BrushSide { plane, bevel });
        }
    }
    // The corner that ruled the last plane out: it often rules out the next one too.
    let mut last = 0;
    for edge in &hull.shape.edges {
        let [a, b] = edge.map(|i| &corners[usize::from(i)]);
        let edge = [0, 1, 2].map(|k| b[k] - a[k]);
        // An edge along an axis only leads to axial planes, which are all there.
        if edge.iter().filter(|e| e.abs() <= ROUNDING).count() > 1 {
            continue;
        }
        let len = edge[0].hypot(edge[1]).hypot(edge[2]);
        if len < 0.5 {
            continue;
        }
        for axis in 0..3 {
            // The planes through the edge and parallel to the axis.
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let across = edge[v].hypot(edge[u]);
            if across < 1e-4 * len {
                continue;
            }
            for sign in [-1.0f32, 1.0] {
                let normal = [edge[v], -edge[u]].map(|e| e / across * sign);
                let along = |p: &[f32; 3]| normal[1].mul_add(p[v], normal[0] * p[u]);
                let edge_dist = along(a);
                // It is a side of the brush only if the whole hull is behind it.
                let beyond = |c: &[f32; 3]| along(c) - edge_dist > 0.1;
                if beyond(&corners[last]) {
                    continue;
                }
                if let Some(at) = corners.iter().position(beyond) {
                    last = at;
                    continue;
                }
                // No corner may stick out at all: next to a face that is turned a little, the plane
                // would cut a layer off it, and the hulls of a group would not meet.
                let dist = corners.iter().map(along).fold(edge_dist, f32::max);
                let mut plane = [0.0, 0.0, 0.0, dist];
                [plane[u], plane[v]] = normal;
                // Compared at the edge: the distances of two planes that differ by less than
                // rounding in their normals can be far apart.
                let known = sides.iter().any(|s| {
                    (0..3).all(|k| (s.plane[k] - plane[k]).abs() < 1e-4)
                        && (dot32(&s.plane, *a) - s.plane[3] - (edge_dist - dist)).abs() < ROUNDING
                });
                if !known {
                    let bevel = true;
                    sides.push(BrushSide { plane, bevel });
                }
            }
        }
    }
    sides
}
