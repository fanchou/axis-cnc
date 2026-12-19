use cnc_engine::{program::*, sim::Simulation, sweep::*};
use glam::{vec2, vec3};
fn run(g: &str) -> Simulation {
    let mut sim = Simulation::new(Setup::default(), g).unwrap();
    sim.seek(f64::MAX);
    sim
}
#[test]
fn pocket_volume_and_modal_units() {
    let sim = run("G21 G90 G17\nG0 X-20 Z3\nM3 S7500\nG1 Z-5 F500\nG91 X40\nG90 G0 Z5\nM30\nG41");
    assert!(sim.blocked.is_none(), "{:?}", sim.blocked);
    let analytic = (40. * 10. + 25. * std::f64::consts::PI) * 5.;
    assert!(
        (sim.stock.removed / analytic - 1.).abs() < 0.005,
        "{}",
        sim.stock.removed
    );
    let p = Program::parse("G20 G0 X1\nG91 G1 X.5 F25", &Setup::default()).unwrap();
    assert!((p.moves.last().unwrap().to.pos.x - 38.1).abs() < 1e-4);
}
#[test]
fn ball_plunge() {
    let sim = run("T2 M6\nM3 S10000\nG1 Z-3 F120\nG0 Z10");
    assert!(sim.blocked.is_none(), "{:?}", sim.blocked);
    assert!((sim.stock.removed / (18. * std::f64::consts::PI) - 1.).abs() < 0.005);
}
#[test]
fn retract_and_peck() {
    let s = run("S12000 M3\nG98 G83 Z-12 R2 Q3 X-12 F250\nX12\nG80\nM5 M30");
    assert!(s.blocked.is_none(), "{:?}", s.blocked);
    assert!((s.stock.removed / (600. * std::f64::consts::PI) - 1.).abs() < 0.01)
}
#[test]
fn rapids_and_missing_spindle_stop_at_surface() {
    for g in ["G0 Z-25", "G1 Z-15 F200", "M4 S3000\nG1 Z-5 F300"] {
        let mut sim = run(g);
        let hit = sim.blocked.clone().unwrap();
        assert!((0.0..0.001).contains(&hit.xyz[2]));
        assert_eq!(sim.stock.removed, 0.);
        assert!(sim.seek(0.).alarm.is_none());
        assert!(sim.seek(sim.program.total).alarm.is_some());
    }
}
#[test]
fn crash_mid_segment_cannot_be_skipped() {
    let sim = run("M3 S6000\nG0 X-90\nZ-4\nX90");
    let hit = sim.blocked.unwrap();
    assert_eq!(hit.line, 4);
    assert!((hit.xyz[0] + 67.).abs() < 0.3);
    assert_eq!(sim.stock.removed, 0.);
}
#[test]
fn shank_holder_limit_bed_and_jaws() {
    for (g, reason) in [
        ("G1 Z-31 F400", "刀杆"),
        ("G0 X155", "行程"),
        ("G0 X68\nZ-28", "夹爪"),
        ("G0 X98\nZ-40", "工作台"),
        ("G0 A60", "摆角"),
    ] {
        let sim = run(&format!("M3 S5000\n{g}"));
        assert!(
            sim.blocked
                .as_ref()
                .is_some_and(|a| a.reason.contains(reason)),
            "{g} {:?}",
            sim.blocked
        );
    }
    let mut setup = Setup::default();
    setup.tools[0].flute = 10.;
    setup.tools[0].length = 10.;
    let mut s = Simulation::new(setup, "M3 S7000\nG1 Z-22 F400").unwrap();
    assert!(s.seek(100.).alarm.unwrap().reason.contains("刀柄"));
}
#[test]
fn helix_and_rewind_are_deterministic() {
    let g = "G21 G90\nG0 X15 Z1\nM3 S5500\nG3 I-15 J0 Z-5 F750\nG2 X-15 R15\nG2 X15 I15\nG0 Z10";
    let mut sim = run(g);
    assert!(sim.blocked.is_none(), "{:?}", sim.blocked);
    let vol = sim.stock.removed;
    let time = sim.program.total;
    for i in 0..80 {
        sim.seek(time * i as f64 / 79.);
    }
    assert!((sim.stock.removed - vol).abs() < 1e-5);
    sim.seek(0.);
    assert_eq!(sim.stock.removed, 0.);
    sim.seek(time);
    assert_eq!(sim.stock.removed, vol);
}
#[test]
fn bad_blocks_fail_closed() {
    for line in [
        "G41",
        "G90 G91",
        "G2 X10 R1 F50",
        "G43 H1",
        "G1 X12",
        "G1 X10 F8 X5",
        "M99",
        "T77 M6",
        "G17 G3 X1 K0 F100",
        "G0 X#1",
        "G1 X1.2.3 F100",
    ] {
        assert!(
            Program::parse(&format!("G0 Z20\n{line}"), &Setup::default())
                .unwrap_err()
                .contains("第 2 行"),
            "{line}"
        )
    }
}
#[test]
fn tilted_sweep_is_continuous() {
    let p = Point {
        pos: vec3(-20., 0., -4.),
        a: 30.,
        c: 0.,
    };
    let mut q = p;
    q.pos.x = 20.;
    let s = Sweep::new(p, q, 0., 20., 5., false);
    let at = s.intersect(vec2(0., 0.)).unwrap();
    assert!((at.lo + 4.).abs() < 0.001);
    assert!((at.hi - 6.).abs() < 0.001);
    let v = run("G0 A15 C25\nS8000 M3\nG1 Z-6 F200\nX15 A20 C40 F500\nG1 Z10\nG0 A0 C0");
    assert!(v.blocked.is_none(), "{:?}", v.blocked);
    assert!(v.stock.removed > 100.);
}
#[test]
fn lookahead_respects_speed_and_acceleration() {
    let p = Program::parse("G1 X100 F600", &Setup::default()).unwrap();
    assert!((p.total - 10. - 10. / 650.).abs() < 0.001);
    let p = Program::parse("G1 X10 F600\nG4 P2\nX20", &Setup::default()).unwrap();
    assert!((p.total - 4. - 20. / 650.).abs() < 0.001);
}
#[test]
fn short_tool_head_must_clear_fixed_bearings() {
    let mut s = Setup::default();
    s.tools[0].flute = 6.;
    s.tools[0].length = 8.;
    let mut job = Simulation::new(s, "G0 X120\nG0 Z-31").unwrap();
    let end = job.seek(f64::MAX);
    assert!(end.alarm.unwrap().reason.contains("转台支座"));
    assert!(end.point.pos.z > -31.);
}
