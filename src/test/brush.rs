// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
#![allow(clippy::suboptimal_flops)]
use super::*;
use crate::shared::brush::{box_sides, brush_sides, BrushSide};

fn hull(points: &[[f32; 3]]) -> Hull {
    Hull::from_points(points).unwrap().0
}

fn dot(n: [f32; 3], p: [f32; 3]) -> f32 {
    n[0] * p[0] + n[1] * p[1] + n[2] * p[2]
}

/// True if a box of half-size `ext` at `at` overlaps the brush, the way the engine tests it.
fn in_brush(sides: &[BrushSide], at: [f32; 3], ext: [f32; 3]) -> bool {
    sides.iter().all(|s| {
        let [x, y, z, dist] = s.plane;
        dot([x, y, z], at) <= dist + x.abs() * ext[0] + y.abs() * ext[1] + z.abs() * ext[2]
    })
}

/// How far apart the box and the hull are along the best separating axis (negative: they
/// overlap), from the separating axis theorem: it does not use `brush_sides`.
fn separation(h: &Hull, at: [f32; 3], ext: [f32; 3]) -> f32 {
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut tests: Vec<[f32; 3]> = axes.to_vec();
    tests.extend(h.planes.iter().map(|p| [p[0], p[1], p[2]]));
    for face in &h.faces {
        for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            for x in axes {
                let n = [
                    e[1] * x[2] - e[2] * x[1],
                    e[2] * x[0] - e[0] * x[2],
                    e[0] * x[1] - e[1] * x[0],
                ];
                let len = dot(n, n).sqrt();
                if len > 1e-3 {
                    tests.push(n.map(|v| v / len));
                }
            }
        }
    }
    let mut best = f32::NEG_INFINITY;
    for n in tests {
        let (lo, hi) = h
            .faces
            .iter()
            .flatten()
            .map(|c| dot(n, *c))
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| {
                (lo.min(d), hi.max(d))
            });
        let reach = n[0].abs() * ext[0] + n[1].abs() * ext[1] + n[2].abs() * ext[2];
        let centre = dot(n, at);
        best = best.max((centre - reach - hi).max(lo - centre - reach));
    }
    best
}

#[test]
fn a_box_has_only_its_six_faces() {
    let points: Vec<[f32; 3]> = (0..8u8)
        .map(|i| [0, 1, 2].map(|k| f32::from((i >> k) & 1) * 64.0))
        .collect();
    let sides = brush_sides(&hull(&points));
    assert_eq!(sides.len(), 6);
    assert!(sides.iter().all(|s| !s.bevel));
}

#[test]
fn a_brush_matches_the_hull_for_boxes_of_any_size() {
    // A tetrahedron, a ramp and a skewed block: all have sharp or slanted edges.
    let shapes: [&[[f32; 3]]; 3] = [
        &[[0., 0., 0.], [96., 8., 0.], [20., 80., 4.], [40., 30., 90.]],
        &[
            [0., 0., 0.],
            [128., 0., 0.],
            [0., 64., 0.],
            [128., 64., 0.],
            [128., 0., 64.],
            [128., 64., 64.],
        ],
        &[
            [0., 0., 0.],
            [64., 16., 0.],
            [-16., 64., 0.],
            [48., 80., 0.],
            [32., 24., 72.],
            [96., 40., 72.],
            [16., 88., 72.],
            [80., 104., 72.],
        ],
    ];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |lo: f32, hi: f32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        lo + (seed >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    };
    for points in shapes {
        let h = hull(points);
        let sides = brush_sides(&h);
        for _ in 0..20_000 {
            let at = [0; 3].map(|_| random(-100.0, 220.0));
            let ext = [0; 3].map(|_| random(0.0, 48.0));
            let apart = separation(&h, at, ext);
            // Too close to touching to call either way.
            if apart.abs() > 0.2 {
                assert_eq!(
                    in_brush(&sides, at, ext),
                    apart < 0.0,
                    "box {ext:?} at {at:?}"
                );
            }
        }
    }
}

#[test]
fn a_box_has_the_sides_of_its_hull() {
    for (lo, hi) in [
        ([0.0; 3], [8.0, 16.0, 32.0]),
        ([-5.5; 3], [-1.0, 0.0, 2.25]),
    ] {
        let hull = Hull::from_box(lo, hi).unwrap();
        assert_eq!(box_sides(lo, hi).unwrap()[..], brush_sides(&hull));
    }
    assert!(box_sides([0.0; 3], [8.0, 0.0, 8.0]).is_none());
}
