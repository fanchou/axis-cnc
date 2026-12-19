use cnc_engine::{
    machine::Pose,
    parts,
    program::{Point, Setup},
    sim::Simulation,
};
use glam::{vec3, Vec3};

#[test]
fn spindle_tcp_and_tilt_pivot_stay_registered() {
    let setup = Setup::default();
    for a in [-40., -23., 0., 37., 40.] {
        for c in [-450., 0., 83., 240., 720.] {
            let p = Point {
                pos: vec3(38., -27., -6.),
                a,
                c,
            };
            let pose = Pose::new(&setup, p);
            let relative = setup.fixture(p).transform_point3(p.pos);
            assert!(pose.part.transform_point3(p.pos).distance(pose.tip) < 0.0001);
            assert!((pose.tip.y).abs() < 0.0001);
            assert!((pose.carriage.transform_point3(Vec3::ZERO).y + relative.y).abs() < 0.0001);
            assert!(pose.part.transform_vector3(p.axis()).distance(Vec3::Z) < 0.0001);
            for x in [-151., 151.] {
                let pivot = vec3(x, 0., -27.);
                assert!(
                    pose.cradle
                        .transform_point3(pivot)
                        .distance(pose.carriage.transform_point3(pivot))
                        < 0.0001
                );
            }
            let centre = pose
                .part
                .transform_point3(Vec3::NEG_Z * (setup.height + setup.lift()));
            assert!(pose.cradle.transform_point3(Vec3::ZERO).distance(centre) < 0.0001);
        }
    }
}

#[test]
fn five_axis_cam_cuts_during_simultaneous_motion() {
    let (setup, code) = parts::example(21);
    let mut sim = Simulation::new(setup, &code).unwrap();
    let mut moving = 0;
    for m in &sim.program.moves {
        let d = (m.to.pos - m.from.pos).abs();
        if m.kind == 1
            && m.to.pos.z < -0.5
            && d.min_element() > 0.000001
            && m.to.a != m.from.a
            && m.to.c != m.from.c
            && m.to.a > 24.0
        {
            moving += 1;
        }
    }
    assert!(moving > 100, "only {moving} simultaneous cuts");
    let done = sim.seek(f64::MAX);
    assert!(done.alarm.is_none(), "{:?}", done.alarm);
    assert!(sim.stock.removed > 4000.);
    let vol = sim.stock.removed;
    sim.seek(0.);
    sim.seek(f64::MAX);
    assert!((sim.stock.removed - vol).abs() < 0.001);
}

#[test]
fn covers_meet_their_carriages_at_both_travel_limits() {
    let setup = Setup::default();
    for x in [-134., 0., 134.] {
        for y in [-145., 0., 145.] {
            for z in [-75., 0., 186.] {
                let p = Point {
                    pos: vec3(x, y, z - setup.height),
                    a: 0.,
                    c: 0.,
                };
                let pose = Pose::new(&setup, p);
                let axes = pose.axes(44.);
                for (i, dir, extent, expected) in [
                    (2, Vec3::X, 300., x - 128.),
                    (3, Vec3::X, 300., x + 128.),
                    (4, Vec3::Y, 250., -y - 111.),
                    (5, Vec3::Y, 250., -y + 111.),
                    (6, Vec3::Z, 250., z + 44. + 216.),
                    (7, Vec3::Z, 250., z + 44. + 366.),
                ] {
                    let end = axes[i].transform_point3(dir * extent);
                    assert!((end.dot(dir) - expected).abs() < 0.0001);
                    assert!(axes[i].determinant().abs() > 0.02);
                }
            }
        }
    }
}
use cnc_engine::sweep::Sweep;
use glam::vec2;
fn trial() -> Setup {
    let mut s = Setup {
        width: 84.,
        depth: 80.,
        height: 68.,
        round: false,
        bonded: true,
        jaw: 0.,
        ..Setup::default()
    };
    s.tools[0].length = 104.;
    s.tools[0].flute = 28.;
    s
}
#[test]
fn side_spindle_requires_compatible_trunnion_and_clears_only_outside_table() {
    let s = trial();
    let route = "G0 X59 C90 Z9\nG0 A90\nS2000 M3\nG0 Z-28\nG1 X22 F300\nM30";
    let mut original = Simulation::new(s.clone(), route).unwrap();
    assert!(original
        .seek(f64::MAX)
        .alarm
        .unwrap()
        .reason
        .contains("摆角"));
    let mut data = serde_json::to_value(s).unwrap();
    data["drive"]["full_tilt"] = true.into();
    let s: Setup = serde_json::from_value(data).unwrap();
    let mut side = Simulation::new(s.clone(), route).unwrap();
    assert!(side.seek(f64::MAX).alarm.is_none(), "{:?}", side.blocked);
    assert!((side.stock.removed - 500. * std::f64::consts::PI).abs() < 4.);
    assert_eq!(
        side.probe(vec2(30., 0.), f64::MAX).unwrap()["intervals"],
        serde_json::json!([[-68., -33.], [-23., 0.]])
    );
    let mut crash = Simulation::new(s.clone(), &route.replace("Z-28", "Z-65")).unwrap();
    assert!(crash.seek(f64::MAX).alarm.unwrap().reason.contains("底板"));
    let mut past = Simulation::new(s, &route.replace("A90", "A91")).unwrap();
    assert!(past.seek(f64::MAX).alarm.unwrap().reason.contains("摆角"));
}
#[test]
fn cardinal_side_face_is_exact() {
    let p = cnc_engine::program::Point {
        pos: vec3(21., 0., -35.),
        a: 90.,
        c: 90.,
    };
    let q = Sweep::new(p, p, 0., 25., 3., false);
    assert_eq!(q.axis, glam::Vec3::X);
    assert!(q.intersect(vec2(20.999, 0.)).is_none());
    let hit = q.intersect(vec2(21., 0.)).unwrap();
    assert_eq!((hit.lo, hit.hi), (-38., -32.));
}
