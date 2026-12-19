use cnc_engine::{machine::Pose, program::Setup, sim::Simulation};

#[test]
fn startup_machine_exchanges_the_flat_cutter_for_the_ball() {
    let (s, code) = cnc_engine::parts::example(21);
    let mut sim = Simulation::new(s, &code).unwrap();
    assert_eq!(sim.program.changes.len(), 1);
    let c = &sim.program.changes[0];
    assert_eq!(c.start, 0.);
    let t = c.end;
    assert!(!sim.setup.tools[c.old].ball && sim.setup.tools[c.new].ball);
    assert_eq!(sim.seek(t).spindle_tool(), Some(1));
    assert_eq!(sim.stock.removed, 0.);
}

#[test]
fn unsafe_m6_and_an_overbooked_magazine_are_rejected_before_playback() {
    use cnc_engine::program::Program;
    let mut s = Setup::default();
    for block in [
        "G0 A0.0009\nT2 M6",
        "G0 Z9.999\nT2 M6",
        "T2 M6 X0",
        "G1 T2 M6 F150",
    ] {
        assert!(Program::parse(block, &s).is_err(), "{block}");
    }
    for id in 3..=10 {
        let mut tool = s.tools[0].clone();
        tool.id = id;
        s.tools.push(tool);
    }
    let p = Program::parse("T10\nG4 P1\nM6\nT10 M6\nT1 M6", &s).unwrap();
    assert_eq!(p.changes.len(), 2);
    assert_eq!(p.changes[0].old, 0);
    assert_eq!(p.changes[0].new, 9);
    assert_eq!(p.magazine[1], 9);
    assert!(
        Program::parse("T2 M6\nT3 M6\nT4 M6\nT5 M6\nT6 M6\nT7 M6\nT8 M6\nT9 M6", &s)
            .unwrap_err()
            .contains("刀位")
    );
}

#[test]
fn transfer_never_indexes_with_a_seated_holder_or_runs_above_axis_speed() {
    let mut s = Setup::default();
    s.drive.change_seconds = 0.1;
    s.accel = 110.;
    s.rapid = 1500.;
    let mut sim = Simulation::new(s, "T2 M6\nM30").unwrap();
    let c = sim.program.changes[0].clone();
    let dt = (c.edges[4] - c.edges[3]) / 100.;
    let mut last = -1.;
    for i in 0..=100 {
        let t = c.edges[3] + dt * i as f64;
        let state = sim.seek(t);
        let z = state.changer.unwrap().gauge_z;
        if i > 0 {
            assert!((z - last) / dt as f32 <= 25.02);
        }
        if i == 50 {
            assert!(state.speed > 1. && state.speed <= 1500.01);
        }
        last = z;
    }
    for i in 0..=100 {
        let state = sim.seek(c.edges[4] + (c.edges[5] - c.edges[4]) * i as f64 / 100.);
        assert_eq!(state.spindle_tool(), None);
        assert_eq!(state.changer.unwrap().gauge_z, 230.);
    }
}

#[test]
fn unclamped_spindle_is_empty_until_pickup_and_seek_is_reversible() {
    let mut sim = Simulation::new(Setup::default(), "T2 M6\nT1 M6\nM30").unwrap();
    let cycles: Vec<_> = sim
        .program
        .moves
        .iter()
        .filter(|m| m.kind == 6)
        .copied()
        .collect();
    assert_eq!(cycles.len(), 2);
    for i in [0, 1, 0] {
        let m = cycles[i];
        for (at, tool) in [
            (0., Some(i)),
            (0.5, None),
            (0.99, Some(1 - i)),
            (0.5, None),
            (0., Some(i)),
        ] {
            let state = sim.seek(m.start + (m.end - m.start) * at);
            assert_eq!(state.spindle_tool(), tool);
            let atc = state.changer.unwrap();
            if tool.is_none() {
                assert_eq!(atc.gauge_z, 230.);
                assert_eq!(atc.slide, 1.);
            }
            assert!(state.alarm.is_none() && state.mrr == 0.);
        }
    }
}

#[test]
fn m6_docks_with_old_holder_and_returns_to_the_programmed_tcp() {
    let mut setup = Setup::default();
    setup.tools[1].length = 82.;
    let mut sim =
        Simulation::new(setup, "G0 X22 Y-13 C90\nS6000 M3 M8\nT2 M6\nG4 P1\nM30").unwrap();
    let m = *sim.program.moves.iter().find(|m| m.kind == 6).unwrap();
    let dock = sim.seek(m.start);
    assert_eq!(
        dock.movement.tool, 0,
        "old tool must stay clamped until the fork arrives"
    );
    assert_eq!(dock.movement.rpm, 0.);
    assert!(!dock.movement.coolant);
    let p = Pose::new(&sim.setup, dock.point);
    assert!((p.tip.x + 112.).abs() < 1e-4);
    assert!((p.tip.z + 44. - 218.).abs() < 1e-4);
    let done = sim.seek(f64::MAX);
    assert!(done.alarm.is_none(), "{:?}", done.alarm);
    assert_eq!(done.movement.tool, 1);
    assert_eq!(done.point.pos.to_array(), [22., -13., 25.]);
    assert_eq!(done.point.c, 90.);
    assert_eq!(sim.stock.removed, 0.);
}
