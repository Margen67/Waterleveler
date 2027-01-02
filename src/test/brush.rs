// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
#![allow(clippy::many_single_char_names, clippy::suboptimal_flops)]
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
    for face in h.faces() {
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
            .corners
            .iter()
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
        assert_eq!(box_sides(lo, hi, false)[..], brush_sides(&hull));
    }
    assert!(water(1, [0.0; 3], [8.0, 0.0, 8.0]).sides().is_none());
}

/// The sides at `m`, as a volume that moved there has them and made there at once, against the
/// separating axis test for boxes around the hull.
fn check_pose(volume: &Volume, made: &Hull, m: &[f32; 12], seed: &mut u64) {
    let mut random = |lo: f32, hi: f32| {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        lo + (*seed >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    };
    let (there, lo, hi) = made.transformed(m);
    let (moved, afresh) = (volume.sides().unwrap(), brush_sides(&there));
    for sides in [&moved[..], &afresh] {
        for (i, side) in sides[..6].iter().enumerate() {
            let sign = if i % 2 == 0 { -1.0 } else { 1.0 };
            assert_eq!(side.plane[i / 2], sign, "the axial sides come first");
        }
        // Every side touches the hull: its distance goes with its normal.
        for side in sides {
            let [x, y, z, dist] = side.plane;
            let corners = there.corners.iter();
            let reach = corners.map(|c| dot([x, y, z], *c)).fold(f32::MIN, f32::max);
            assert!((reach - dist).abs() < 0.12, "{side:?} {reach} at {m:?}");
        }
    }
    for i in 0..400 {
        let ext = [0; 3].map(|_| if i % 8 == 0 { 0.0 } else { random(0.0, 40.0) });
        let at = [0, 1, 2].map(|k| random(lo[k] - ext[k] - 4.0, hi[k] + ext[k] + 4.0));
        let apart = separation(&there, at, ext);
        // Too close to touching to call either way.
        if apart.abs() > 0.2 {
            for (path, sides) in [("moved", &moved[..]), ("made there", &afresh)] {
                assert_eq!(
                    in_brush(sides, at, ext),
                    apart < 0.0,
                    "{path}: box {ext:?} at {at:?} is {apart} from the hull at {m:?}"
                );
            }
        }
    }
}

/// The distance of a side has to go with its normal, or it is wrong by the tilt times how far the
/// volume is from the origin, and a volume that moves on takes that along.
#[test]
fn a_slightly_turned_volume_has_the_same_sides_wherever_it_came_from() {
    let corners = |lo: [f32; 3], hi: [f32; 3]| -> Vec<[f32; 3]> {
        (0..8)
            .map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }))
            .collect()
    };
    let roof = [[-900., 64.], [900., 64.]].map(|[x, y]| [[x, -y, 0.], [x, y, 0.], [x, 0., 50.]]);
    let shapes = [
        corners([-32.0; 3], [32.0; 3]),
        corners([-2048.0, -96.0, -4.0], [2048.0, 32.0, 4.0]),
        corners([700.0, -300.0, 20.0], [828.0, -236.0, 52.0]),
        roof.concat(),
    ];
    // Either side of the angle (0.001414) below which a face used to count as axial, and quarter turns.
    let quarter = std::f32::consts::FRAC_PI_2;
    let angles = [
        0.001, -0.001, 0.0001, 0.00141, 0.00142, 0.004, 0.0, quarter, -quarter, 0.5,
    ];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    for points in shapes {
        let (made, min, max) = Hull::from_points(&points).unwrap();
        for axis in 0..3 {
            let mut volume = Volume {
                hull: Some(Arc::new(made.clone())),
                ..water(1, min, max)
            };
            for angle in angles {
                let (s, c) = angle.sin_cos();
                // Far away first, then back, to the other side, and on without turning.
                for at in [8192.0, 0.0, -8192.0, -8190.5, 15000.0, 0.0] {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut m = [0.0; 12];
                    m[axis * 5] = 1.0;
                    (m[u * 4 + u], m[u * 4 + v], m[v * 4 + u], m[v * 4 + v]) = (c, -s, s, c);
                    (m[3], m[7], m[11]) = (at, -at * 0.5, at * 0.25);
                    volume.move_to(&m);
                    check_pose(&volume, &made, &m, &mut seed);
                }
            }
        }
    }
}

/// The case the bug was found with.
#[test]
fn a_box_back_from_far_away_is_where_it_was() {
    let (s, c) = 0.001_f32.sin_cos();
    let pose = |x| [c, -s, 0.0, x, s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    for from in [8192.0, -8192.0] {
        let mut volume = water(1, [-32.0; 3], [32.0; 3]);
        for x in [from, 0.0] {
            volume.move_to(&pose(x));
            let sides = volume.sides().unwrap();
            for y in [-28.0, 28.0] {
                let at = [x, y, 0.0];
                assert!(volume.contains_point(at));
                assert!(in_brush(&sides, at, [0.0; 3]) && in_brush(&sides, at, [1.0; 3]));
                assert!(!in_brush(&sides, [x, y * 1.25, 0.0], [1.0; 3]));
            }
        }
    }
    // A quarter turn, as rounded, still gives a box its six sides.
    let (s, c) = std::f32::consts::FRAC_PI_2.sin_cos();
    let mut volume = water(1, [-32.0; 3], [32.0; 3]);
    volume.move_to(&[c, -s, 0.0, 9000.0, s, c, 0.0, -9000.0, 0.0, 0.0, 1.0, 5.0]);
    let sides = volume.sides().unwrap();
    assert!(
        sides.len() == 6 && sides.iter().all(|side| !side.bevel),
        "{sides:?}"
    );
}

/// Bevels lie almost in the faces of a hull that is turned a little: none may cut a layer off it, or
/// the hulls of a group do not meet (the ring of the live test `water.shapes`).
#[test]
fn a_brush_has_all_of_a_slightly_turned_hull() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |lo: f32, hi: f32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        lo + (seed >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    };
    for round in 0..2000 {
        let [pitch, yaw, roll] = if round == 0 {
            [105.889, -89.841, 0.280]
        } else {
            [0; 3].map(|_| (random(-2.0, 2.99).floor() * 90.0) + random(-0.5, 0.5))
        }
        .map(f32::to_radians);
        let points: Vec<_> = (0..8)
            .map(|i| {
                let [x, y, z] = [[33.333, 100.0], [-26.667, 26.667], [-60.0, 60.0]];
                let (x, y, z) = (x[i & 1], y[i >> 1 & 1], z[i >> 2]);
                let (y, z) = (
                    y * roll.cos() - z * roll.sin(),
                    y * roll.sin() + z * roll.cos(),
                );
                let (x, z) = (
                    x * pitch.cos() + z * pitch.sin(),
                    z * pitch.cos() - x * pitch.sin(),
                );
                let (x, y) = (x * yaw.cos() - y * yaw.sin(), x * yaw.sin() + y * yaw.cos());
                // As the script rounds them.
                let [x, y, z] = [x, y, z].map(|c| (c * 1000.0).round() / 1000.0);
                [x + 3000.0, y + 3000.0, z - 12000.0]
            })
            .collect();
        for side in brush_sides(&hull(&points)) {
            let [x, y, z, dist] = side.plane;
            for p in &points {
                let out = dot([x, y, z], *p) - dist;
                assert!(out < 0.01, "{p:?} is {out} out of {side:?}, round {round}");
            }
        }
    }
}
