use cnc_engine::{audit, parts, sim::Simulation};

// Dimensional witnesses in the final *raw* stock, independent of the display
// mesh and NC text. At a nominal 3 mm groove, probe on both sides of the root.
// The 0.3 mm bracket covers the nearest 0.2 mm cell, not a part tolerance.
fn check_roots(sim: &Simulation, id: usize) {
    let stock = &sim.stock;
    let solid = |angle: f32, radius: f32, z: f32| {
        let (sin, cos) = angle.to_radians().sin_cos();
        let p = glam::vec2(sin, cos) * radius;
        let ij = ((p - stock.origin) / stock.step).floor().as_uvec2();
        stock
            .cell(ij.x as usize, ij.y as usize)
            .iter()
            .any(|s| z > s.lo && z < s.hi)
    };
    let side = |angle, z, root: f32| {
        assert!(solid(angle, root - 0.3, z), "side gouge: {angle}° z={z}");
        assert!(!solid(angle, root + 0.3, z), "side not cut: {angle}° z={z}");
    };
    let h = sim.setup.height;
    assert!(!solid(0., 0., -h + 0.1));
    assert!(solid(0., 7., -h + 0.1));
    assert!(!solid(0., 7., -1.));
    for k in 0..6 {
        let phase = 60. * k as f32;
        let (a, r) = match id {
            22 => (90., 35.),
            23 => {
                assert!(!solid(phase, 22., -h + 0.1));
                (90., 36.)
            }
            24 => {
                let p = glam::vec2(25., 0.)
                    + 35.
                        * (glam::Vec2::from_angle(-34_f32.to_radians())
                            - glam::Vec2::from_angle(-72_f32.to_radians()));
                (p.x.atan2(p.y).to_degrees(), p.length())
            }
            _ => unreachable!(),
        };
        assert!(!solid(a + phase, r, -h + 0.1));
        assert!(solid(a + phase + 30., r, -h + 0.1));
    }
    match id {
        22 => {
            let arc = 1.5 * std::f32::consts::PI;
            for phase in [0., 180.] {
                for z in 3..=37 {
                    side(
                        phase + 450. * (z as f32 + 6. + arc) / (43. + arc),
                        -(z as f32),
                        18.,
                    );
                }
                assert!(solid(phase, 15., -3.3) && !solid(phase, 15., -2.7));
            }
            for (r, z) in [(21., -44.), (25., -49.), (28., -58.), (30., -67.)] {
                assert!(solid(0., r - 0.3, z) && !solid(0., r + 0.3, z));
            }
        }
        23 => {
            for degree in (0..360).step_by(5) {
                let wave = 7. * (2. * degree as f32).to_radians().cos();
                side(degree as f32, wave - 21., 27.8);
                side(degree as f32, wave - 40., 27.8);
                assert!(
                    solid(degree as f32, 29., wave - 30.5),
                    "web lost: {degree}°"
                );
            }
        }
        24 => {
            for i in 0..6 {
                let phase = 60. * i as f32;
                assert!(!solid(phase + 90., 25., -45.7) && solid(phase + 90., 25., -46.3));
                assert!(solid(phase + 61., 27., -12.3) && !solid(phase + 61., 27., -11.7));
                side(phase + 32.05, -24., 44.);
            }
        }
        _ => unreachable!(),
    }
}

fn check(id: usize) {
    assert!(parts::CATALOG.get(id).is_some(), "missing example {id}");
    let (s, code) = parts::example(id);
    s.validate().unwrap();
    assert!(s.round && s.drive.full_tilt);
    let mut sim = Simulation::new(s, &code).unwrap();
    assert_eq!(
        sim.program.changes.len(),
        3,
        "profile, bore, bolt circle and rotary finishing"
    );
    let mut first = f64::INFINITY;
    let (mut lo, mut hi, mut turn, mut joint) = (90_f32, 0_f32, 0_f32, 0_f64);
    let mut feed = 0.;
    let mut side = 0.;
    let mut face = 0.;
    for i in 0..sim.program.moves.len() {
        let m = sim.program.moves[i];
        let before = sim.stock.removed;
        let state = sim.seek(m.end);
        if let Some(a) = state.alarm {
            panic!(
                "sample {id} line {} @ {:.2}s {:?} {} | {}",
                a.line,
                a.time,
                a.xyz,
                a.reason,
                code.lines().nth(a.line - 1).unwrap_or("")
            );
        }
        let dv = sim.stock.removed - before;
        if dv < 1e-6 {
            continue;
        }
        first = first.min(m.end);
        assert!(m.coolant && (1..=3).contains(&m.kind) && m.rpm > 0.);
        feed += m.end - m.start;
        let xyz = |p| sim.setup.fixture(p).transform_point3(p.pos);
        let d = (xyz(m.to) - xyz(m.from)).abs();
        if (m.to.a - m.from.a).abs() < 1e-5
            || (m.to.c - m.from.c).abs() < 1e-5
            || d.min_element() < 1e-6
        {
            continue;
        }
        joint += m.end - m.start;
        turn += (m.to.c - m.from.c).abs();
        lo = lo.min(m.to.a);
        hi = hi.max(m.to.a);
        if m.to.a > 80. && m.to.pos.z < -5. {
            side += dv;
        }
        if m.to.a < 35. && m.to.pos.truncate().length() < sim.setup.width / 2. - 4. {
            face += dv;
        }
    }
    check_roots(&sim, id);
    let support = audit::support(&sim.stock, &sim.setup);
    let load = sim.cutting_summary()["ratio"].as_f64().unwrap();
    eprintln!("{id} first {first:.2}s joint {joint:.2}s / cutting {feed:.2}s of {:.2}s A {lo:.2}..{hi:.2} C {turn:.1} volume {:.2} side {side:.2} face {face:.2} load {load:.2}", sim.program.total, sim.stock.removed);
    assert!(
        first < 5.
            && joint > 8.
            && sim.stock.removed
                > 0.4
                    * std::f64::consts::PI
                    * (sim.setup.width as f64 / 2.).powi(2)
                    * sim.setup.height as f64
    );
    assert!(hi >= 89.9 && hi - lo > 35. && turn > 275.);
    assert!(side > 50. && (id == 23 || face > 50.));
    assert!(load < 1.);
    let flex = sim.cutting_summary()["flex_um"].as_f64().unwrap();
    assert!(flex < 20., "peak estimated deflection {flex:.2} µm");
    assert_eq!(support["loose"], 0);
    assert_eq!(support["bodies"], 1);
}
#[test]
fn spiral_crosses_the_shoulder() {
    check(22);
}
#[test]
fn barrel_has_a_continuous_side_track() {
    check(23);
}
#[test]
fn crown_blends_the_face_into_its_flanks() {
    check(24);
}
