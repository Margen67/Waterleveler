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

fn hull_volume(id: u32, points: &[[f32; 3]]) -> Volume {
    let (hull, min, max) = Hull::from_points(points).unwrap();
    Volume {
        hull: Some(Arc::new(hull)),
        ..water(id, min, max)
    }
}

fn near(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

fn same_outcome(a: Option<TraceOutcome>, b: Option<TraceOutcome>) -> bool {
    use TraceOutcome::*;
    match (a, b) {
        (None, None) => true,
        (Some(Inside { origin: a, .. }), Some(Inside { origin: b, .. })) => near(a, b, 1e-3),
        (Some(Leaves { left_at: a }), Some(Leaves { left_at: b })) => match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-4,
            (None, None) => true,
            _ => false,
        },
        (
            Some(Enters {
                end: e1,
                fraction: f1,
                normal: n1,
                plane_dist: d1,
                ..
            }),
            Some(Enters {
                end: e2,
                fraction: f2,
                normal: n2,
                plane_dist: d2,
                ..
            }),
        ) => {
            near(e1, e2, 1e-2)
                && (f1 - f2).abs() < 1e-4
                && near(n1, n2, 1e-4)
                && (d1 - d2).abs() < 1e-2
        }
        _ => false,
    }
}

#[test]
fn box_hull_matches_box_path() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..4000 {
        let a = rng.point(-300.0, 300.0);
        let b = rng.point(-300.0, 300.0);
        let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
        let hi = [
            a[0].max(b[0]) + 4.0,
            a[1].max(b[1]) + 4.0,
            a[2].max(b[2]) + 4.0,
        ];
        let boxed = [water(1, lo, hi)];
        let hulled = [hull_volume(1, &corners(lo, hi))];
        let start = rng.point(-500.0, 500.0);
        let end = rng.point(-500.0, 500.0);
        let ext = if round % 3 == 0 {
            [
                rng.range(0.0, 20.0),
                rng.range(0.0, 20.0),
                rng.range(0.0, 20.0),
            ]
        } else {
            [0.0; 3]
        };
        let ray = RayFields {
            start,
            delta: [end[0] - start[0], end[1] - start[1], end[2] - start[2]],
            offset: [0.0; 3],
            extents: ext,
        };
        let current = if round % 2 == 0 {
            1.0
        } else {
            rng.range(0.05, 1.0)
        };
        assert!(
            same_outcome(
                plan_trace_in(
                    &boxed,
                    &ray,
                    segment_span(ray.start, ray.delta),
                    current,
                    Contents::WATER
                ),
                plan_trace_in(
                    &hulled,
                    &ray,
                    segment_span(ray.start, ray.delta),
                    current,
                    Contents::WATER
                ),
            ),
            "round {round}: {ray:?} current {current}"
        );
        let p = rng.point(-500.0, 500.0);
        assert_eq!(boxed[0].contains_point(p), hulled[0].contains_point(p));
    }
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
            assert!(hull.contains(*p, [0.0; 3]) || points.len() > 3);
        }
        // The average of the points is inside; a point far away is not.
        let c = points
            .iter()
            .fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
        let c = c.map(|v| v / points.len() as f32);
        assert!(hull.contains(c, [0.0; 3]));
        assert!(!hull.contains([1000.0, 0.0, 0.0], [0.0; 3]));
    }
}

#[test]
fn segment_clip_agrees_with_point_samples() {
    let mut rng = Rng(777);
    for _ in 0..40 {
        let (_, hull) = random_hull(&mut rng, 10);
        for _ in 0..50 {
            let s = rng.point(-200.0, 200.0);
            let e = rng.point(-200.0, 200.0);
            let d = [e[0] - s[0], e[1] - s[1], e[2] - s[2]];
            let ext = if rng.next() < 0.5 {
                [0.0; 3]
            } else {
                [3.0, 3.0, 5.0]
            };
            let clip = hull.clip(s, d, ext);
            for k in 0..=200 {
                let t = k as f32 / 200.0;
                let p = [s[0] + d[0] * t, s[1] + d[1] * t, s[2] + d[2] * t];
                let inside = hull.contains(p, ext);
                let predicted = clip.is_some_and(|c| t >= c.enter && t <= c.exit);
                // Samples within a hair of a boundary may land either side.
                if inside != predicted {
                    let c = clip.unwrap_or(HullClip {
                        enter: f32::NAN,
                        exit: f32::NAN,
                        normal: [0.0; 3],
                        dist: 0.0,
                    });
                    let edge = (t - c.enter).abs().min((t - c.exit).abs());
                    assert!(edge < 1e-3, "t {t}: inside {inside}, clip {clip:?}");
                }
            }
        }
    }
}

#[test]
fn clip_reports_the_face_it_enters_through() {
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
    let h = tri.hull.as_deref().unwrap();
    // Straight down onto the top.
    let c = h
        .clip([10.0, 10.0, 200.0], [0.0, 0.0, -200.0], [0.0; 3])
        .unwrap();
    assert_eq!(c.normal, [0.0, 0.0, 1.0]);
    assert!((c.enter - 136.0 / 200.0).abs() < 1e-5);
    // Sideways through the slanted face (x + y = 64): normal (1, 1, 0) / sqrt 2.
    let c = h
        .clip([100.0, 100.0, 30.0], [-100.0, -100.0, 0.0], [0.0; 3])
        .unwrap();
    let r = std::f32::consts::FRAC_1_SQRT_2;
    assert!(near(c.normal, [r, r, 0.0], 1e-6));
    assert!((c.dist - 64.0 * r).abs() < 1e-4);
    // A point just outside the slanted face is not inside, one just inside is.
    assert!(!tri.contains_point([33.0, 33.0, 10.0]));
    assert!(tri.contains_point([31.0, 31.0, 10.0]));
}

#[test]
fn trace_enters_through_a_tilted_face() {
    // A 45 degree cube: its top is two faces tilted away from each other.
    let r = std::f32::consts::FRAC_1_SQRT_2 * 64.0;
    let diamond = hull_volume(
        1,
        &[
            [0.0, -r, 0.0],
            [0.0, r, 0.0],
            [0.0, 0.0, -r],
            [0.0, 0.0, r],
            [128.0, -r, 0.0],
            [128.0, r, 0.0],
            [128.0, 0.0, -r],
            [128.0, 0.0, r],
        ],
    );
    let ray = RayFields {
        start: [64.0, -r - 20.0, 20.0],
        delta: [0.0, 100.0, 0.0],
        offset: [0.0; 3],
        extents: [0.0; 3],
    };
    // y runs towards the diamond's upper left face (normal (0, -1, 1) / sqrt 2).
    let Some(TraceOutcome::Enters {
        normal,
        plane_dist,
        fraction,
        ..
    }) = plan_trace_in(
        &[diamond],
        &ray,
        segment_span(ray.start, ray.delta),
        1.0,
        Contents::WATER,
    )
    else {
        panic!("no entry");
    };
    let n = std::f32::consts::FRAC_1_SQRT_2;
    assert!(near(normal, [0.0, -n, n], 1e-5), "{normal:?}");
    assert!((plane_dist - n * r).abs() < 1e-3);
    assert!(fraction > 0.0 && fraction < 1.0);
    assert_eq!(plane_class([0.0, -n, n]), (4, 0b010));
    assert_eq!(plane_class([0.0, 0.0, 1.0]), (2, 0));
    assert_eq!(plane_class([-1.0, 0.0, 0.0]), (0, 0b001));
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
    list.push(tri);
    list.push(water(2, [200.0; 3], [264.0; 3]));
    let outside_hull_inside_box = [50.0, 50.0, 10.0];
    assert!(!list.contains(outside_hull_inside_box));
    assert_eq!(list.contents_at(outside_hull_inside_box), Contents::empty());
    assert!(list.contains([10.0, 10.0, 10.0]));
    assert_eq!(list.contents_at([210.0; 3]), Contents::WATER);
    assert_eq!(list.surface_z([10.0, 10.0, 10.0]), Some(64.0));
    // Past the list length where the tree takes over.
    for i in 0..20 {
        let o = 1000.0 + 100.0 * i as f32;
        list.push(water(10 + i, [o; 3], [o + 10.0; 3]));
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
    assert!(cube.faces.iter().all(|f| f.len() == 4));
    let mut rng = Rng(4242);
    for _ in 0..40 {
        let n = 4 + (rng.next() * 14.0) as usize;
        let (_, hull) = random_hull(&mut rng, n);
        assert_eq!(hull.faces.len(), hull.planes.len());
        let mut corner_list: Vec<[f32; 3]> = Vec::new();
        let mut edges = 0;
        for (face, pl) in hull.faces.iter().zip(&hull.planes) {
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
            corner_list.len() as i32 - (edges / 2) as i32 + hull.faces.len() as i32,
            2
        );
    }
}

#[test]
fn a_ray_starting_in_the_box_above_a_sloped_face_still_enters() {
    // A wedge: 64 wide, the top slopes from z = 64 at x = 0 down to z = 0 at x = 64.
    let wedge = hull_volume(
        1,
        &[
            [0.0, 0.0, 0.0],
            [64.0, 0.0, 0.0],
            [0.0, 0.0, 64.0],
            [0.0, 64.0, 0.0],
            [64.0, 64.0, 0.0],
            [0.0, 64.0, 64.0],
        ],
    );
    // Starts inside the box (x 60, z 40 is above the slope) and goes straight down.
    let ray = RayFields {
        start: [60.0, 32.0, 40.0],
        delta: [0.0, 0.0, -100.0],
        offset: [0.0; 3],
        extents: [0.0; 3],
    };
    assert!(!wedge.contains_point(ray.start));
    let Some(TraceOutcome::Enters {
        normal, fraction, ..
    }) = plan_trace_in(
        std::slice::from_ref(&wedge),
        &ray,
        segment_span(ray.start, ray.delta),
        1.0,
        Contents::WATER,
    )
    else {
        panic!("no entry");
    };
    let n = std::f32::consts::FRAC_1_SQRT_2;
    assert!(near(normal, [n, 0.0, n], 1e-5));
    assert!((fraction - 0.36).abs() < 0.02, "{fraction}");
    // Sideways from the same spot into the sloped face.
    let ray = RayFields {
        delta: [-100.0, 0.0, 0.0],
        ..ray
    };
    assert!(matches!(
        plan_trace_in(
            &[wedge],
            &ray,
            segment_span(ray.start, ray.delta),
            1.0,
            Contents::WATER
        ),
        Some(TraceOutcome::Enters { .. })
    ));
}

#[test]
fn a_point_a_hair_below_a_volume_counts_as_inside_but_not_beside_or_above_it() {
    let mut list = VolumeList::new();
    list.push(water(1, [0.0; 3], [64.0; 3]));
    list.push(hull_volume(2, &corners([200.0; 3], [264.0; 3])));
    for base in [[32.0, 32.0, 0.0], [232.0, 232.0, 200.0]] {
        let mut below = base;
        below[2] -= 1e-5;
        assert!(list.contents_at(below).is_empty());
        assert_eq!(list.contents_near(below), Contents::WATER, "{below:?}");
        let mut well_below = base;
        well_below[2] -= 0.5;
        assert!(list.contents_near(well_below).is_empty());
    }
    // Beside a side wall or above the top face it does not: a hit there is outside the volume.
    assert!(list.contents_near([64.001, 32.0, 32.0]).is_empty());
    assert!(list.contents_near([32.0, 32.0, 64.001]).is_empty());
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
fn top_is_the_lower_upward_plane_not_the_surface_plane() {
    let hull = roof();
    // Over the ridge the top is 40 and 20 units either side it is 20, whichever slope the
    // surface plane is: a plane alone would put the far side's water above the roof.
    assert!((hull.top_at(0.0, 50.0).unwrap() - 40.0).abs() < 1e-3);
    assert!((hull.top_at(-25.0, 50.0).unwrap() - 20.0).abs() < 1e-3);
    assert!((hull.top_at(25.0, 50.0).unwrap() - 20.0).abs() < 1e-3);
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
        let in_hull = hull.contains(p, [0.0; 3]);
        let in_piece = parts.iter().any(|h| h.contains(p, [0.0; 3]));
        // Points within a hair of a face may go either way.
        let hair = hull
            .planes
            .iter()
            .chain(parts.iter().flat_map(|h| h.planes.iter()))
            .any(|pl| (dot3(pl, p) - pl[3]).abs() < 0.1);
        assert!(in_hull == in_piece || hair, "point {p:?}");
    }
}

fn dot3(pl: &[f32; 4], p: [f32; 3]) -> f32 {
    pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2]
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
    })
    .collect();
    let mut list = VolumeList::new();
    for v in vols {
        list.push(v);
    }
    assert!(list.contains([5.0, 15.0, 5.0]));
    assert!(list.contains([15.0, 5.0, 5.0]));
    // The notch of the L.
    assert!(!list.contains([15.0, 15.0, 5.0]));
    list.retain(|v| v.id != 1);
    assert!(!list.contains([5.0, 15.0, 5.0]));
}

#[test]
fn trimmed_hull_has_a_bottom_at_the_cut() {
    let hull = box_hull([0.0; 3], [10.0; 3]);
    let cut = hull.trimmed(0.25).unwrap();
    let low = cut
        .faces
        .iter()
        .flatten()
        .map(|c| c[2])
        .fold(f32::MAX, f32::min);
    assert!((low - 0.25).abs() < 1e-4);
    // Still closed: 6 faces, 2 x 100 + 4 x 97.5.
    assert_eq!(cut.faces.len(), 6);
    assert!((total_area(&cut.faces) - (200.0 + 390.0)).abs() < 0.1);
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
        .faces
        .iter()
        .flatten()
        .map(|c| c[2])
        .fold(f32::MAX, f32::min);
    assert!((low + 9.75).abs() < 1e-3);
    assert!(cut
        .faces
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

/// A deterministic pseudo-random number generator for the property tests below.
fn rng(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

/// The query `contents_near` is meant to be: the exact test, then one nudged up.
fn contents_near_reference(list: &VolumeList, p: [f32; 3]) -> Contents {
    let exact = list.contents_at(p);
    if !exact.is_empty() {
        return exact;
    }
    let mut nudged = p;
    nudged[2] += POINT_TOLERANCE;
    list.contents_at(nudged)
}

fn random_list(seed: &mut u32, with_hulls: bool) -> (Vec<Volume>, VolumeList) {
    let n = 1 + (rng(seed) * 30.0) as usize;
    let mut vols = Vec::new();
    for i in 0..n {
        let lo = [
            (rng(seed) * 8.0).floor() * 16.0,
            (rng(seed) * 8.0).floor() * 16.0,
            (rng(seed) * 4.0).floor() * 16.0,
        ];
        let size = [
            16.0 * (1.0 + (rng(seed) * 3.0).floor()),
            16.0 * (1.0 + (rng(seed) * 3.0).floor()),
            16.0 * (1.0 + (rng(seed) * 3.0).floor()),
        ];
        let hi = [lo[0] + size[0], lo[1] + size[1], lo[2] + size[2]];
        let mut v = if with_hulls && rng(seed) < 0.4 {
            // A wedge: the box with one top edge sloped down.
            hull_volume(
                i as u32,
                &[
                    lo,
                    [hi[0], lo[1], lo[2]],
                    [lo[0], hi[1], lo[2]],
                    [hi[0], hi[1], lo[2]],
                    [lo[0], lo[1], hi[2]],
                    [hi[0], lo[1], hi[2]],
                ],
            )
        } else {
            water(i as u32, lo, hi)
        };
        if rng(seed) < 0.3 {
            v.contents = Contents::SLIME;
        }
        vols.push(v);
    }
    let mut list = VolumeList::new();
    for v in &vols {
        list.push(v.clone());
    }
    (vols, list)
}

fn random_point(seed: &mut u32, vols: &[Volume]) -> [f32; 3] {
    // Half the points sit on, just inside or just outside a face of some volume.
    let v = &vols[(rng(seed) * vols.len() as f32) as usize % vols.len()];
    let mut p = [0.0; 3];
    for axis in 0..3 {
        p[axis] = v.min[axis] + rng(seed) * (v.max[axis] - v.min[axis]);
    }
    if rng(seed) < 0.5 {
        let axis = (rng(seed) * 3.0) as usize % 3;
        let face = if rng(seed) < 0.5 {
            v.min[axis]
        } else {
            v.max[axis]
        };
        let offsets = [
            0.0,
            POINT_TOLERANCE,
            -POINT_TOLERANCE,
            POINT_TOLERANCE * 0.99,
            POINT_TOLERANCE * 1.01,
            -POINT_TOLERANCE * 1.01,
            POINT_TOLERANCE * 2.0,
            -POINT_TOLERANCE * 2.5,
            1.0,
        ];
        p[axis] = face + offsets[(rng(seed) * offsets.len() as f32) as usize % offsets.len()];
    } else if rng(seed) < 0.3 {
        p = [rng(seed) * 200.0, rng(seed) * 200.0, rng(seed) * 100.0];
    }
    p
}

#[test]
fn point_queries_match_a_plain_scan_for_mixed_box_and_hull_lists() {
    let mut seed = 987_654_321u32;
    for case in 0..400 {
        let (vols, list) = random_list(&mut seed, case % 4 != 0);
        for _ in 0..200 {
            let p = random_point(&mut seed, &vols);
            let scan = vols
                .iter()
                .filter(|v| v.contains_point(p))
                .fold(Contents::empty(), |acc, v| acc | v.contents);
            assert_eq!(list.contents_at(p), scan, "case {case} {p:?}");
            assert_eq!(list.contains(p), vols.iter().any(|v| v.contains_point(p)));
        }
    }
}

#[test]
fn contents_near_matches_the_exact_then_nudged_lookups() {
    let mut seed = 24_681_357u32;
    for case in 0..400 {
        let (vols, list) = random_list(&mut seed, case % 3 != 0);
        for _ in 0..200 {
            let p = random_point(&mut seed, &vols);
            assert_eq!(
                list.contents_near(p),
                contents_near_reference(&list, p),
                "case {case} {p:?}"
            );
        }
    }
}

#[test]
fn contains_point_is_contains_with_no_extents() {
    let mut seed = 13_579_246u32;
    for case in 0..200 {
        let (vols, _) = random_list(&mut seed, true);
        for v in vols.iter().filter(|v| v.hull.is_some()) {
            let hull = v.hull.as_deref().unwrap();
            for _ in 0..100 {
                let p = random_point(&mut seed, &vols);
                assert_eq!(
                    hull.contains_point(p),
                    hull.contains(p, [0.0; 3]),
                    "case {case} {p:?}"
                );
            }
        }
    }
}

#[test]
fn a_batch_indexes_once_and_matches_adding_one_by_one() {
    let boxes: Vec<Volume> = (0..40)
        .map(|i| {
            let x = i as f32 * 100.0;
            water(i, [x, 0.0, 0.0], [x + 64.0, 64.0, 64.0])
        })
        .collect();
    let mut one_by_one = VolumeList::new();
    for v in &boxes {
        one_by_one.push(v.clone());
    }
    let mut batched = VolumeList::new();
    batched.begin_batch();
    for v in &boxes {
        batched.push(v.clone());
    }
    // Mid-batch the index is not built yet: only the list changed.
    assert_eq!(batched.len(), 40);
    assert!(batched.bounds.is_none());
    batched.end_batch();
    assert_eq!(batched.bounds, one_by_one.bounds);
    for x in [-10.0, 10.0, 70.0, 1010.0, 3910.0, 3990.0, 5000.0] {
        let p = [x, 32.0, 32.0];
        assert_eq!(batched.contents_at(p), one_by_one.contents_at(p), "{p:?}");
    }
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
