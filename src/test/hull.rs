// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// The tests write vector math and sample loops in plain form.
#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::suboptimal_flops
)]
use super::*;

/// A small deterministic generator (xorshift), so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        self.next().mul_add(hi - lo, lo)
    }

    fn point(&mut self, lo: f32, hi: f32) -> [f32; 3] {
        [self.range(lo, hi), self.range(lo, hi), self.range(lo, hi)]
    }
}

fn corners(lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 3]> {
    (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ]
        })
        .collect()
}

pub(super) fn hull_volume(id: u32, points: &[[f32; 3]]) -> Volume {
    let (hull, min, max) = Hull::from_points(points).unwrap();
    Volume {
        hull: Some(Arc::new(hull)),
        ..water(id, min, max)
    }
}

fn near(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

#[test]
fn box_hull_has_six_faces_and_a_flat_surface() {
    let (hull, lo, hi) = Hull::from_points(&corners([0.0; 3], [64.0, 32.0, 16.0])).unwrap();
    assert_eq!(hull.planes.len(), 6);
    assert_eq!((lo, hi), ([0.0; 3], [64.0, 32.0, 16.0]));
    assert_eq!(hull.surface, [0.0, 0.0, 1.0, 16.0]);
}

/// A random hull from `n` points; the points are inside a 100 unit box.
fn random_hull(rng: &mut Rng, n: usize) -> (Vec<[f32; 3]>, Hull) {
    loop {
        let points: Vec<_> = (0..n).map(|_| rng.point(-100.0, 100.0)).collect();
        if let Ok((hull, _, _)) = Hull::from_points(&points) {
            return (points, hull);
        }
    }
}

#[test]
fn random_hulls_hold_their_points_and_every_plane_is_a_face() {
    let mut rng = Rng(12345);
    for _ in 0..60 {
        let n = 4 + (rng.next() * 12.0) as usize;
        let (points, hull) = random_hull(&mut rng, n);
        for pl in &hull.planes {
            let len = (pl[0] * pl[0] + pl[1] * pl[1] + pl[2] * pl[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-4);
            let mut on = 0;
            for p in &points {
                let s = pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2] - pl[3];
                assert!(s <= 0.01, "point outside its own hull");
                on += usize::from(s.abs() <= 0.01);
            }
            assert!(on >= 3, "a face with fewer than 3 points");
        }
        for p in &points {
            assert!(hull.contains_point(*p) || points.len() > 3);
        }
        // The average of the points is inside; a point far away is not.
        let c = points
            .iter()
            .fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
        let c = c.map(|v| v / points.len() as f32);
        assert!(hull.contains_point(c));
        assert!(!hull.contains_point([1000.0, 0.0, 0.0]));
    }
}

#[test]
fn a_slanted_face_bounds_the_volume() {
    let tri = hull_volume(
        1,
        &[
            [0.0, 0.0, 0.0],
            [64.0, 0.0, 0.0],
            [0.0, 64.0, 0.0],
            [0.0, 0.0, 64.0],
            [64.0, 0.0, 64.0],
            [0.0, 64.0, 64.0],
        ],
    );
    // A point just outside the slanted face is not inside, one just inside is.
    assert!(!tri.contains_point([33.0, 33.0, 10.0]));
    assert!(tri.contains_point([31.0, 31.0, 10.0]));
}

#[test]
fn surface_is_the_most_upward_face_and_groups_share_the_best() {
    let n = std::f32::consts::FRAC_1_SQRT_2;
    let r = n * 64.0;
    let diamond = Hull::from_points(&[
        [0.0, -r, 0.0],
        [0.0, r, 0.0],
        [0.0, 0.0, -r],
        [0.0, 0.0, r],
        [128.0, -r, 0.0],
        [128.0, r, 0.0],
        [128.0, 0.0, -r],
        [128.0, 0.0, r],
    ])
    .unwrap()
    .0;
    // Two top faces with the same slope: the higher plane wins; both are at z = 45.25.
    assert!((diamond.surface[2] - n).abs() < 1e-5);
    let flat = Hull::from_points(&corners([0.0; 3], [8.0, 8.0, 8.0]))
        .unwrap()
        .0;
    assert_eq!(Hull::group_surface([&diamond, &flat]), Some(flat.surface));
    assert_eq!(Hull::group_surface([]), None);
    // A wedge with no upward face (a pyramid pointing down) gets a flat plane at the top.
    let cone = Hull::from_points(&[
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 20.0],
        [-10.0, 0.0, 20.0],
        [0.0, 10.0, 20.0],
        [0.0, -10.0, 20.0],
    ])
    .unwrap()
    .0;
    assert_eq!(cone.surface[2], 1.0);
    assert_eq!(cone.surface[3], 20.0);
}

#[test]
fn bad_input_is_rejected() {
    let flat = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    assert!(Hull::from_points(&flat).is_err());
    assert!(Hull::from_points(&flat[..3]).is_err());
    let line = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
    assert!(Hull::from_points(&line).is_err());
    let mut bad = corners([0.0; 3], [1.0; 3]);
    bad[3][1] = f32::NAN;
    assert!(Hull::from_points(&bad).is_err());
    assert!(Hull::from_points(&vec![[0.0; 3]; MAX_HULL_POINTS + 1]).is_err());
}

#[test]
fn more_than_128_faces_is_rejected_and_128_or_fewer_is_not() {
    let mut rng = Rng(99);
    // Points on a sphere are all vertices: n points make 2n - 4 triangles.
    let sphere = |rng: &mut Rng, n: usize| -> Vec<[f32; 3]> {
        (0..n)
            .map(|_| loop {
                let p = rng.point(-1.0, 1.0);
                let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
                if len > 0.1 && len < 1.0 {
                    break p.map(|c| c / len * 100.0);
                }
            })
            .collect()
    };
    assert!(Hull::from_points(&sphere(&mut rng, 100)).is_err());
    let (hull, _, _) = Hull::from_points(&sphere(&mut rng, 60)).unwrap();
    assert_eq!(hull.planes.len(), 116);
    // A prism with a 63 sided base has 65 faces.
    let ring: Vec<[f32; 3]> = (0..63)
        .flat_map(|i| {
            let a = i as f32 / 63.0 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            [[c * 50.0, s * 50.0, 0.0], [c * 50.0, s * 50.0, 32.0]]
        })
        .collect();
    assert_eq!(Hull::from_points(&ring).unwrap().0.planes.len(), 65);
}

#[test]
fn hull_volumes_in_a_list_use_the_hull_for_every_point_query() {
    let tri = hull_volume(
        1,
        &[
            [0.0, 0.0, 0.0],
            [64.0, 0.0, 0.0],
            [0.0, 64.0, 0.0],
            [0.0, 0.0, 64.0],
            [64.0, 0.0, 64.0],
            [0.0, 64.0, 64.0],
        ],
    );
    let mut list = VolumeList::new();
    list.list.push(tri);
    list.list.push(water(2, [200.0; 3], [264.0; 3]));
    let outside_hull_inside_box = [50.0, 50.0, 10.0];
    assert!(!list.contains(outside_hull_inside_box));
    assert!(list.contains([10.0, 10.0, 10.0]));
    assert!(list.contains([210.0; 3]));
    // Among many.
    for i in 0..20 {
        let o = 1000.0 + 100.0 * i as f32;
        list.list.push(water(10 + i, [o; 3], [o + 10.0; 3]));
    }
    assert!(!list.contains(outside_hull_inside_box));
    assert!(list.contains([10.0, 10.0, 10.0]));
    assert!(list.contains([1005.0; 3]));
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Twice the area vector of a polygon (its normal times twice its area).
fn area_vector(face: &[[f32; 3]]) -> [f32; 3] {
    let mut sum = [0.0; 3];
    for i in 1..face.len() - 1 {
        let u = [
            face[i][0] - face[0][0],
            face[i][1] - face[0][1],
            face[i][2] - face[0][2],
        ];
        let w = [
            face[i + 1][0] - face[0][0],
            face[i + 1][1] - face[0][1],
            face[i + 1][2] - face[0][2],
        ];
        let c = cross(u, w);
        sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
    }
    sum
}

#[test]
fn faces_are_counter_clockwise_polygons_on_their_planes() {
    let (cube, _, _) = Hull::from_points(&corners([0.0; 3], [64.0, 32.0, 16.0])).unwrap();
    assert!(cube.faces().iter().all(|f| f.len() == 4));
    let mut rng = Rng(4242);
    for _ in 0..40 {
        let n = 4 + (rng.next() * 14.0) as usize;
        let (_, hull) = random_hull(&mut rng, n);
        assert_eq!(hull.faces().len(), hull.planes.len());
        let mut corner_list: Vec<[f32; 3]> = Vec::new();
        let mut edges = 0;
        for (face, pl) in hull.faces().iter().zip(&hull.planes) {
            assert!(face.len() >= 3);
            edges += face.len();
            for c in face {
                let s = pl[0] * c[0] + pl[1] * c[1] + pl[2] * c[2] - pl[3];
                assert!(s.abs() < 0.01);
                if !corner_list.iter().any(|o| near(*o, *c, 0.01)) {
                    corner_list.push(*c);
                }
            }
            // Counter-clockwise from outside: the area vector points the way the plane faces.
            let a = area_vector(face);
            assert!(a[0] * pl[0] + a[1] * pl[1] + a[2] * pl[2] > 0.0);
        }
        // Euler: corners - edges + faces = 2 (every edge is shared by two faces).
        assert_eq!(
            corner_list.len() as i32 - (edges / 2) as i32 + hull.faces().len() as i32,
            2
        );
    }
}

/// A roof: a triangular prism whose ridge runs along y at x = 0, so it has two upward faces.
fn roof() -> Hull {
    let mut pts = Vec::new();
    for y in [0.0, 100.0] {
        pts.push([-50.0, y, 0.0]);
        pts.push([50.0, y, 0.0]);
        pts.push([0.0, y, 40.0]);
    }
    Hull::from_points(&pts).unwrap().0
}

#[test]
fn a_roof_is_two_pieces_with_one_surface_each() {
    let hull = roof();
    let pieces = hull.pieces();
    assert_eq!(pieces.len(), 2);
    let mut rng = Rng(0x5eed);
    for (corners, surface) in &pieces {
        let (piece, _, _) = Hull::from_points(corners).unwrap();
        // The piece has the one upward face, and it is the surface plane it was given.
        assert_eq!(piece.planes.iter().filter(|p| p[2] > 1e-3).count(), 1);
        assert!(near(
            [surface[0], surface[1], surface[2]],
            [piece.surface[0], piece.surface[1], piece.surface[2]],
            1e-3
        ));
        assert!((surface[3] - piece.surface[3]).abs() < 1e-2);
    }
    // Together they are the hull: every point is in the hull when it is in a piece, and in a
    // piece when it is in the hull.
    let parts: Vec<Hull> = pieces
        .iter()
        .map(|(c, _)| Hull::from_points(c).unwrap().0)
        .collect();
    for _ in 0..5000 {
        let p = [
            rng.range(-60.0, 60.0),
            rng.range(-10.0, 110.0),
            rng.range(-10.0, 50.0),
        ];
        let in_hull = hull.contains_point(p);
        let in_piece = parts.iter().any(|h| h.contains_point(p));
        // Points within a hair of a face may go either way.
        let hair = hull
            .planes
            .iter()
            .chain(parts.iter().flat_map(|h| h.planes.iter()))
            .any(|pl| (dot3(pl, p) - pl[3]).abs() < 0.1);
        assert!(in_hull == in_piece || hair, "point {p:?}");
    }
}

/// Of any hull, anywhere: the piece under a face reaches nowhere outside the hull or the column
/// below the face, and has every point that is in both.
#[test]
fn a_piece_is_the_hull_below_its_face() {
    const HAIR: f64 = 0.1;
    let out = |plane: &[f32; 4], p: [f64; 3]| {
        (0..3).map(|k| f64::from(plane[k]) * p[k]).sum::<f64>() - f64::from(plane[3])
    };
    let mut rng = Rng(0xfeed);
    let mut sampled = 0;
    for case in 0..200 {
        let at = rng.point(-32000.0, 32000.0);
        let points: Vec<[f32; 3]> = (0..6 + case % 20)
            .map(|_| {
                let p = rng.point(-300.0, 300.0);
                [0, 1, 2].map(|k| at[k] + p[k])
            })
            .collect();
        let hull = Hull::from_points(&points).unwrap().0;
        let pieces = hull.pieces();
        for (corners, surface) in &pieces {
            let face = hull.planes.iter().position(|p| p == surface).unwrap();
            let top: Vec<[f64; 3]> = hull.faces()[face]
                .iter()
                .map(|c| c.map(f64::from))
                .collect();
            for c in corners.iter().map(|c| c.map(f64::from)) {
                assert!(hull.planes.iter().all(|p| out(p, c) < HAIR), "case {case}");
                // Left of every edge of the face, seen from above.
                for (a, b) in top.iter().zip(top.iter().cycle().skip(1)) {
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let left = dx * (c[1] - a[1]) - dy * (c[0] - a[0]);
                    assert!(left > -HAIR * dx.hypot(dy), "case {case}");
                }
            }
            // A point is in the corners' hull when no direction has all of them on its other side.
            let within = |p: [f64; 3], rng: &mut Rng| {
                hull.planes
                    .iter()
                    .map(|plane| [plane[0], plane[1], plane[2]])
                    .chain(std::iter::repeat_with(|| rng.point(-1.0, 1.0)).take(50))
                    .all(|d| {
                        let along =
                            |q: [f64; 3]| (0..3).map(|k| f64::from(d[k]) * q[k]).sum::<f64>();
                        let far = corners.iter().map(|c| along(c.map(f64::from)));
                        along(p) < far.fold(f64::NEG_INFINITY, f64::max) + HAIR
                    })
            };
            for _ in 0..20 {
                let weights: Vec<f64> = top.iter().map(|_| f64::from(rng.next())).collect();
                let sum: f64 = weights.iter().sum();
                let mut p = [0, 1, 2]
                    .map(|k| top.iter().zip(&weights).map(|(c, w)| c[k] * w).sum::<f64>() / sum);
                p[2] -= f64::from(rng.range(0.0, 600.0));
                if hull.planes.iter().all(|plane| out(plane, p) < 0.0) {
                    sampled += 1;
                    assert!(within(p, &mut rng), "case {case}");
                }
            }
        }
        // Only slivers have no piece: seen from above, no more than 4 units wide across some edge.
        let wide = |face: &Vec<[f32; 3]>| {
            face.iter().zip(face.iter().cycle().skip(1)).all(|(a, b)| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let across = |c: &[f32; 3]| dx * (c[1] - a[1]) - dy * (c[0] - a[0]);
                face.iter().map(across).fold(0.0, f32::max) > 4.0 * dx.hypot(dy)
            })
        };
        let faces = hull.faces();
        let up = hull.planes.iter().zip(&faces);
        let up = up.filter(|(p, face)| p[2] > 0.05 && wide(face)).count();
        assert!(pieces.len() >= up, "case {case}: {} of {up}", pieces.len());
    }
    assert!(sampled > 5_000, "{sampled}");
}

#[test]
fn a_box_is_the_hull_of_its_corners() {
    let key = |h: &Hull| {
        let mut sides: Vec<_> = h
            .planes
            .iter()
            .zip(&h.faces())
            .map(|(plane, face)| {
                // The same loop of corners, from the lowest one.
                let start = (0..face.len())
                    .min_by(|&a, &b| face[a].partial_cmp(&face[b]).unwrap())
                    .unwrap();
                let mut face = face.clone();
                face.rotate_left(start);
                (plane.map(|v| v + 0.0), face)
            })
            .collect();
        sides.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (sides, h.surface)
    };
    for (lo, hi) in [
        ([0.0; 3], [10.0, 20.0, 30.0]),
        ([-32768.0, -5.5, 32700.0], [-32700.0, 0.25, 32768.0]),
    ] {
        let made = Hull::from_box(lo, hi).unwrap();
        assert_eq!(key(&made), key(&box_hull(lo, hi)));
    }
    assert!(Hull::from_box([0.0; 3], [10.0, 0.0, 10.0]).is_none());
    assert!(Hull::from_box([0.0; 3], [10.0, f32::NAN, 10.0]).is_none());
}

fn dot3(pl: &[f32; 4], p: [f32; 3]) -> f32 {
    pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2]
}

/// A box turned so little that a side faces up a bit: the strip of water over that side is too thin
/// for a body. A box that is as thin itself keeps its pieces.
#[test]
fn a_nearly_vertical_side_is_no_piece() {
    let tilted = |size: [f32; 3], degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let points: Vec<_> = corners([0.0; 3], size)
            .iter()
            .map(|p| [p[0] * cos + p[2] * sin, p[1], p[2] * cos - p[0] * sin])
            .collect();
        Hull::from_points(&points).unwrap().0.pieces().len()
    };
    assert_eq!(tilted([100.0, 80.0, 120.0], 0.3), 1);
    assert_eq!(tilted([100.0, 80.0, 120.0], 5.0), 2);
    assert_eq!(tilted([1.0, 1.0, 1.0], 45.0), 2);
}

#[test]
fn a_hull_with_one_upward_face_is_its_own_piece() {
    let (hull, _, _) = Hull::from_points(&corners([0.0; 3], [10.0, 20.0, 30.0])).unwrap();
    let pieces = hull.pieces();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].0.len(), 8);
    assert_eq!(pieces[0].1, hull.surface);
}

#[test]
fn a_diamond_is_pieces_that_cover_it() {
    // A square pyramid-ish diamond: four upward faces.
    let pts = [
        [0.0, 0.0, 0.0],
        [100.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [0.0, 100.0, 0.0],
        [50.0, 50.0, 50.0],
    ];
    let hull = Hull::from_points(&pts).unwrap().0;
    let pieces = hull.pieces();
    assert_eq!(pieces.len(), 4);
    for (corners, _) in &pieces {
        assert!(Hull::from_points(corners).is_ok());
    }
}

fn box_hull(lo: [f32; 3], hi: [f32; 3]) -> Hull {
    Hull::from_points(&corners(lo, hi)).unwrap().0
}

fn total_area(faces: &[Vec<[f32; 3]>]) -> f32 {
    faces
        .iter()
        .map(|f| {
            let a = area_vector(f);
            0.5 * (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
        })
        .sum()
}

#[test]
fn an_l_made_of_two_boxes_has_no_joint_faces() {
    // 20 x 10 x 10 and 10 x 10 x 10 beside it, touching along x = 10..: an L seen from above.
    let a = box_hull([0.0, 0.0, 0.0], [10.0, 20.0, 10.0]);
    let b = box_hull([10.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let faces = Hull::group_faces(&[&a, &b]);
    // The L's surface: top and bottom 300 each (an L of 3 squares of 100), the sides are the
    // 8 edges of the outline: perimeter 80 x height 10.
    let expected = 300.0 * 2.0 + 80.0 * 10.0;
    assert!(
        (total_area(&faces) - expected).abs() < 2.0,
        "{} vs {expected}",
        total_area(&faces)
    );
}

#[test]
fn stacked_boxes_with_the_same_footprint_are_one_box() {
    let a = box_hull([0.0; 3], [10.0, 10.0, 10.0]);
    let b = box_hull([0.0, 0.0, 10.0], [10.0, 10.0, 20.0]);
    let faces = Hull::group_faces(&[&a, &b]);
    let expected = 2.0 * 100.0 + 4.0 * 200.0;
    assert!((total_area(&faces) - expected).abs() < 2.0);
}

#[test]
fn overlapping_boxes_keep_the_outside_only() {
    let a = box_hull([0.0; 3], [10.0; 3]);
    let b = box_hull([5.0, 0.0, 0.0], [15.0, 10.0, 10.0]);
    let faces = Hull::group_faces(&[&a, &b]);
    // One 15 x 10 x 10 box.
    let expected = 2.0 * 150.0 + 2.0 * 150.0 + 2.0 * 100.0;
    assert!((total_area(&faces) - expected).abs() < 2.0);
}

#[test]
fn flush_overlapping_tops_are_drawn_once() {
    let a = box_hull([0.0; 3], [10.0; 3]);
    let b = box_hull([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let faces = Hull::group_faces(&[&a, &b]);
    // The same box twice: its six faces once (the earlier hull keeps what it shares).
    assert!(
        (total_area(&faces) - 600.0).abs() < 2.0,
        "{}",
        total_area(&faces)
    );
}

#[test]
fn a_group_is_inside_wherever_any_of_its_hulls_is() {
    let a = box_hull([0.0, 0.0, 0.0], [10.0, 20.0, 10.0]);
    let b = box_hull([10.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let vols: Vec<Volume> = [
        (&a, [0.0, 0.0, 0.0], [10.0, 20.0, 10.0]),
        (&b, [10.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ]
    .iter()
    .map(|(h, min, max)| Volume {
        id: 1,
        min: *min,
        max: *max,
        contents: Contents::WATER,
        hull: Some(Arc::new((*h).clone())),
        rest: None,
        current: [0.0; 3],
        flow: [0.0; 3],
        materials: None,
    })
    .collect();
    let mut list = VolumeList::new();
    for v in vols {
        list.list.push(v);
    }
    assert!(list.contains([5.0, 15.0, 5.0]));
    assert!(list.contains([15.0, 5.0, 5.0]));
    // The notch of the L.
    assert!(!list.contains([15.0, 15.0, 5.0]));
    assert_eq!(list.remove(1), Some(true));
    assert!(!list.contains([5.0, 15.0, 5.0]));
}

#[test]
fn trimmed_hull_has_a_bottom_at_the_cut() {
    let hull = box_hull([0.0; 3], [10.0; 3]);
    let cut = hull.trimmed(0.25).unwrap();
    let low = cut
        .faces()
        .iter()
        .flatten()
        .map(|c| c[2])
        .fold(f32::MAX, f32::min);
    assert!((low - 0.25).abs() < 1e-4);
    // Still closed: 6 faces, 2 x 100 + 4 x 97.5.
    assert_eq!(cut.faces().len(), 6);
    assert!((total_area(&cut.faces()) - (200.0 + 390.0)).abs() < 0.1);
    // Nothing below: no change needed.
    assert!(hull.trimmed(-1.0).is_none());
}

#[test]
fn trimmed_diamond_is_closed_at_its_point() {
    // A diamond pointing down: its lowest point is an edge.
    let points = [
        [0.0, 0.0, -10.0],
        [10.0, 0.0, -10.0],
        [-5.0, 10.0, 0.0],
        [15.0, 10.0, 0.0],
        [0.0, 20.0, -10.0],
        [10.0, 20.0, -10.0],
        [5.0, 10.0, 10.0],
        [5.0, 10.0, -10.0],
    ];
    let (hull, _, _) = Hull::from_points(&points).unwrap();
    let cut = hull.trimmed(-9.75).unwrap();
    let low = cut
        .faces()
        .iter()
        .flatten()
        .map(|c| c[2])
        .fold(f32::MAX, f32::min);
    assert!((low + 9.75).abs() < 1e-3);
    assert!(cut
        .faces()
        .iter()
        .any(|f| f.iter().all(|c| (c[2] + 9.75).abs() < 1e-3)));
}

#[test]
fn staircase_faces_are_not_cut_up_where_hulls_meet_flush() {
    // Three boxes side by side with rising heights: the front face is 3 rectangles, the back
    // too, the joints are 2 steps; no face is split in more pieces than that.
    let a = box_hull([0.0; 3], [10.0, 20.0, 10.0]);
    let b = box_hull([10.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let c = box_hull([20.0, 0.0, 0.0], [30.0, 20.0, 30.0]);
    let faces = Hull::group_faces(&[&a, &b, &c]);
    // 3 fronts, 3 backs, 3 tops, 1 bottom each (3), 2 step walls, 2 end walls (the first
    // box's left, the last box's right): the joints between boxes are 2 walls of the steps
    // (b's left above a, c's left above b).
    assert_eq!(faces.len(), 3 + 3 + 3 + 3 + 2 + 2);
}

#[test]
fn rotated_staircase_has_only_the_exposed_risers_after_trimming() {
    let hulls: Vec<_> = (0..3)
        .map(|step| {
            let mut points = Vec::new();
            for x in [step * 64, (step + 1) * 64] {
                for y in [0, 128] {
                    for z in [0, (step + 1) * 64] {
                        let (x, y) = (x as f32, y as f32);
                        points.push([
                            x * 0.8 - y * 0.6 + 1024.123,
                            x * 0.6 + y * 0.8 - 912.345,
                            z as f32,
                        ]);
                    }
                }
            }
            Hull::from_points(&points).unwrap().0.trimmed(0.25).unwrap()
        })
        .collect();
    let faces = Hull::group_faces(&hulls.iter().collect::<Vec<_>>());
    for (joint, top) in [(64.0, 128.0), (128.0, 192.0)] {
        let risers: Vec<_> = faces
            .iter()
            .filter(|face| {
                face.iter().all(|p| {
                    let x = (p[0] - 1024.123) * 0.8 + (p[1] + 912.345) * 0.6;
                    (x - joint).abs() < 0.01
                })
            })
            .collect();
        assert_eq!(risers.len(), 1, "joint {joint}: {risers:?}");
        assert!(risers[0].iter().all(|p| p[2] == joint || p[2] == top));
    }
}

#[test]
fn group_faces_all_lie_on_the_union_boundary() {
    // Deterministic pseudo-random overlapping / touching boxes.
    let mut seed = 12345u32;
    let mut rnd = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let mut bad = 0;
    for case in 0..300 {
        let n = 2 + rnd(3) as usize;
        let mut boxes = Vec::new();
        for _ in 0..n {
            let x = rnd(4) as f32 * 10.0;
            let y = rnd(3) as f32 * 10.0;
            let z = rnd(2) as f32 * 10.0;
            let w = (1 + rnd(2)) as f32 * 10.0;
            let d = (1 + rnd(2)) as f32 * 10.0;
            let h = (1 + rnd(3)) as f32 * 10.0;
            boxes.push(([x, y, z], [x + w, y + d, z + h]));
        }
        let hulls: Vec<Hull> = boxes.iter().map(|(a, b)| box_hull(*a, *b)).collect();
        let refs: Vec<&Hull> = hulls.iter().collect();
        let inside = |p: [f32; 3]| {
            boxes
                .iter()
                .any(|(a, b)| (0..3).all(|k| p[k] > a[k] && p[k] < b[k]))
        };
        for face in Hull::group_faces(&refs) {
            let m = face.len() as f32;
            let c: [f32; 3] = [0, 1, 2].map(|k| face.iter().map(|p| p[k]).sum::<f32>() / m);
            let mut nv = [0.0f32; 3];
            for (k, p) in face.iter().enumerate() {
                let q = face[(k + 1) % face.len()];
                nv[0] += (p[1] - q[1]) * (p[2] + q[2]);
                nv[1] += (p[2] - q[2]) * (p[0] + q[0]);
                nv[2] += (p[0] - q[0]) * (p[1] + q[1]);
            }
            let l = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt();
            nv = nv.map(|q| q / l * 0.05);
            let out = [c[0] + nv[0], c[1] + nv[1], c[2] + nv[2]];
            let inn = [c[0] - nv[0], c[1] - nv[1], c[2] - nv[2]];
            if inside(out) || !inside(inn) {
                bad += 1;
                if bad < 6 {
                    eprintln!(
                        "case {case} bad face {face:?} out_in={} in_in={} boxes={boxes:?}",
                        inside(out),
                        inside(inn)
                    );
                }
            }
        }
    }
    assert_eq!(bad, 0, "faces not on the union boundary");
}

#[test]
fn group_faces_of_far_apart_hulls_are_each_hulls_own_faces() {
    let boxes = [
        ([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
        ([50.0, 0.0, 0.0], [60.0, 10.0, 10.0]),
        ([0.0, 80.0, 5.0], [10.0, 90.0, 15.0]),
    ];
    let hulls: Vec<Hull> = boxes.iter().map(|(a, b)| box_hull(*a, *b)).collect();
    let all: Vec<&Hull> = hulls.iter().collect();
    let together = Hull::group_faces(&all);
    let alone: Vec<_> = hulls.iter().flat_map(|h| Hull::group_faces(&[h])).collect();
    assert_eq!(together, alone);
    assert_eq!(together.len(), 18);
    // Touching boxes still lose the faces they share.
    let near = [
        box_hull([0.0; 3], [10.0; 3]),
        box_hull([10.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ];
    let refs: Vec<&Hull> = near.iter().collect();
    assert!(Hull::group_faces(&refs).len() < 12);
}

#[test]
fn a_moved_volume_starts_from_its_first_shape_every_time() {
    let mut list = VolumeList::new();
    list.list.push(Volume {
        current: [10.0, 0.0, 3.0],
        flow: [10.0, 0.0, 3.0],
        ..water(1, [0.0; 3], [64.0, 16.0, 8.0])
    });
    // A quarter turn about the z axis, then 100 along x.
    let turn = [
        0.0, -1.0, 0.0, 100.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
    ];
    list.edit(1, |v| v.move_to(&turn));
    list.edit(1, |v| v.move_to(&turn));
    assert!(
        near(list[0].min, [84.0, 0.0, 0.0], 1e-3),
        "{:?}",
        list[0].min
    );
    assert!(
        near(list[0].max, [100.0, 64.0, 8.0], 1e-3),
        "{:?}",
        list[0].max
    );
    assert!(list.contains([92.0, 60.0, 4.0]));
    assert!(!list.contains([32.0, 8.0, 4.0]));
    assert_eq!(list[0].flow, [0.0, 10.0, 3.0], "the current turns with it");
    let surface = list[0].hull.as_deref().unwrap().surface;
    assert!((surface[2] - 1.0).abs() < 1e-5 && (surface[3] - 8.0).abs() < 1e-3);
    // Back where it was.
    let back = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    list.edit(1, |v| v.move_to(&back));
    assert!(list.contains([32.0, 8.0, 4.0]));
    assert!(!list.contains([92.0, 60.0, 4.0]));
    assert_eq!(list[0].flow, [10.0, 0.0, 3.0]);
}

#[test]
fn a_hull_that_only_moves_keeps_the_sides_it_had() {
    let points: Vec<[f32; 3]> = (0..24u8)
        .map(|i| {
            let (z, a) = (1.0 - f32::from(2 * i + 1) / 24.0, f32::from(i) * 2.4);
            let r = (1.0 - z * z).sqrt();
            [50.0 * r * a.cos(), 30.0 * r * a.sin(), 40.0 * z]
        })
        .collect();
    let (hull, lo, hi) = Hull::from_points(&points).unwrap();
    let made = Arc::new(hull);
    let mut volume = Volume {
        hull: Some(made.clone()),
        ..water(1, lo, hi)
    };
    // Moves, turns, moves on, goes back, turns back and stops.
    for (angle, x) in [
        (0.0f32, 90.0),
        (0.7, 100.0),
        (0.7, 900.0),
        (0.7, -900.0),
        (0.0, 5.0),
        (0.0, 5.0),
    ] {
        let (sin, cos) = angle.sin_cos();
        let m = [cos, -sin, 0.0, x, sin, cos, 0.0, -x, 0.0, 0.0, 1.0, 7.0];
        volume.move_to(&m);
        let moved = volume.sides().unwrap();
        let afresh = made.transformed(&m).0;
        assert_eq!(moved.len(), afresh.sides().len());
        for (a, b) in moved.iter().zip(afresh.sides()) {
            assert_eq!(a.bevel, b.bevel);
            let n = [a.plane[0], a.plane[1], a.plane[2]];
            assert!(
                near(n, [b.plane[0], b.plane[1], b.plane[2]], 1e-4),
                "{a:?} {b:?}"
            );
            assert!((a.plane[3] - b.plane[3]).abs() < 0.02, "{a:?} {b:?}");
        }
    }
}
