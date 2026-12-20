use cnc_engine::{parts, sim::Simulation};

// Stress the incremental path independently of the FFI inspection fast-forward.
#[test]
#[ignore = "full interactive playback, 13k feed segments"]
fn incremental_rotor_matches_seek() {
    let (s, code) = parts::example(25);
    let mut sim = Simulation::new(s.clone(), &code).unwrap();
    let mut strokes = 0;
    for i in 0..sim.program.moves.len() {
        let m = sim.program.moves[i];
        if m.kind != 1 || m.tool != 3 {
            continue;
        }
        for t in [(m.start + m.end) * 0.5, m.end] {
            let st = sim.seek(t);
            assert!(st.alarm.is_none(), "{} {:?}", m.line, st.alarm);
        }
        if i + 1 == sim.program.moves.len() || sim.program.moves[i + 1].kind != 1 {
            strokes += 1;
            eprintln!("stroke {strokes} L{} {:.3}", m.line, sim.stock.removed);
        }
    }
    assert_eq!(strokes, 48);
    assert!(sim.seek(f64::MAX).alarm.is_none());
    let mut direct = Simulation::new(s, &code).unwrap();
    assert!(direct.seek(f64::MAX).alarm.is_none());
    assert!((direct.stock.removed - sim.stock.removed).abs() < 0.001);
    for y in 0..sim.stock.rows {
        for x in 0..sim.stock.cols {
            assert_eq!(sim.stock.cell(x, y), direct.stock.cell(x, y), "{x},{y}");
        }
    }
}
