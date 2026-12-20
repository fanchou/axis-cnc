use cnc_engine::{audit, parts, sim::Simulation};
use glam::Vec2;
use std::f32::consts::TAU;

// A playback boundary inside a pass must give the same result as a direct seek.
#[test]
fn playback_through_passage_breakout() {
    let (s, code) = parts::example(25);
    let mut sim = Simulation::new(s, &code).unwrap();
    let feeds: Vec<_> = sim
        .program
        .moves
        .windows(2)
        .filter(|p| p[0].kind != 1 && p[1].kind == 1 && p[1].tool == 3)
        .map(|p| p[1].start)
        .collect();
    assert_eq!(feeds.len(), 48);
    let [first, second] = [feeds[0], feeds[1]];
    for i in 0..=78 {
        let sample = first + (second - first) * i as f64 / 78.;
        let at = sim.seek(sample);
        assert!(at.alarm.is_none(), "at {sample} {:?}", at.alarm);
    }
    assert_eq!(audit::support(&sim.stock, &sim.setup)["unsupported"], 0);
}

// Probe the machined interval field, independently of both CAD and display.
#[test]
fn blisk_back_seat_bores_and_twisted_airfoils_survive_flip() {
    assert_eq!(parts::CATALOG.get(25).map(|c| c.0), Some("twist-blisk"));
    let (setup, code) = parts::example(25);
    setup.validate().unwrap();
    assert_eq!(setup.lift(), 36.);
    let mut short = serde_json::to_value(&setup).unwrap();
    short["drive"]["riser_26"] = false.into();
    let mut unraised = Simulation::new(serde_json::from_value(short).unwrap(), &code).unwrap();
    assert_eq!(unraised.setup.lift(), 10.);
    assert!(unraised
        .seek(f64::MAX)
        .alarm
        .unwrap()
        .reason
        .contains("工作台"));
    drop(unraised);
    let mut unparked =
        Simulation::new(setup.clone(), &code.replace("Y-100\nM9", "Y0\nM9")).unwrap();
    assert!(unparked
        .seek(f64::MAX)
        .alarm
        .unwrap()
        .reason
        .contains("翻面"));
    drop(unparked);
    let mut sim = Simulation::new(setup, &code).unwrap();
    assert!(sim.program.ended && sim.program.flip.is_some());
    assert_eq!(sim.program.changes.len(), 3);
    let flip = sim.program.moves[sim.program.flip.unwrap()];
    assert!(flip.from.pos.y.abs() > 95.);
    let end = sim.seek(f64::MAX);
    if let Some(a) = end.alarm {
        panic!(
            "L{} @ {:.2}s {:?} {} | {}",
            a.line,
            a.time,
            a.xyz,
            a.reason,
            code.lines().nth(a.line - 1).unwrap_or_default()
        );
    }
    let stock = &sim.stock;
    let support = audit::support(stock, &sim.setup);
    assert_eq!(support["bodies"], 1);
    assert_eq!(support["loose"], 0);
    assert_eq!(support["unsupported"], 0);
    let cut = sim.cutting_summary();
    eprintln!(
        "time {:.1}s, removed {:.3}, load {}, flex {} at L{} T{} | tools {}",
        sim.program.total,
        stock.removed,
        cut["ratio"],
        cut["flex_um"],
        cut["flex_line"],
        cut["flex_tool"],
        cut["tools"]
    );
    let solid = |r: f32, q: f32, z: f32| {
        let ij = ((Vec2::from_angle(q) * r - stock.origin) / stock.step)
            .floor()
            .as_uvec2();
        stock
            .cell(ij.x as usize, ij.y as usize)
            .iter()
            .any(|s| z > s.lo && z < s.hi)
    };
    for k in 0..8 {
        let a = k as f32 * TAU / 8.;
        assert!(!solid(0., a, -65.9) && !solid(16., a, -65.9));
        assert!(!solid(19.45, a, -1.) && solid(19.45, a, -5.));
        assert!(solid(20.5, a, -61.) && !solid(21.5, a, -61.));
        assert!(solid(23.5, a, -47.) && !solid(24.5, a, -47.));
    }
    for r in [37., 45., 55., 59.] {
        let mut last = None;
        let mut twist = 0.;
        for d in (10..=38).step_by(2) {
            let mut previous = solid(r, 0., -d as f32);
            let mut centers = Vec2::ZERO;
            let mut vanes = 0;
            for i in 1..=1440 {
                let a = TAU * i as f32 / 1440.;
                let inside = solid(r, a, -d as f32);
                if inside && !previous {
                    vanes += 1;
                }
                if inside {
                    centers += Vec2::from_angle(12. * a);
                }
                previous = inside;
            }
            assert_eq!(vanes, 12, "blade count at R{r} depth {d}");
            let phase = centers.normalize();
            if let Some(prev) = last {
                let angle = Vec2::angle_to(prev, phase) / 12.;
                assert!(
                    angle > 0.01 && angle < 0.11,
                    "twist at R{r} depth {d}: {angle}"
                );
                twist += angle;
            }
            last = Some(phase);
        }
        assert!(twist > 0.48 && twist < 1.1, "total twist at R{r}: {twist}");
    }
    assert!(stock.removed / stock.initial > 0.75);
    assert!(cut["ratio"].as_f64().unwrap() < 1.);
    assert!(cut["flex_um"].as_f64().unwrap() < 20.);
}

// A 0.2 mm wide cantilever breaks free as the cutter crosses x=10.
// The next 0.3 mm of feed either consumes it or leaves it unrestrained.
#[test]
fn breakout_requires_sub_cell_volume_and_continuous_sweep_coverage() {
    use cnc_engine::{program::Setup, stock::Stock, sweep::Span};
    let mut s = Setup {
        width: 30.,
        depth: 14.,
        height: 15.,
        round: false,
        jaw: 0.,
        pitch: 0.2,
        ..Setup::default()
    };
    s.tools[0].diameter = 4.;
    s.tools[0].ball = true;
    for (thick, continuation, stops) in [
        (0.08, "G1 X10.3", false),
        (0.08, "G1 X10.05", true),
        (0.08, "G1 X10.3 F300", true),
        (0.08, "G0 X10.3", true),
        (0.24, "G1 X10.3", true),
    ] {
        let mut blank = Stock::new(&s);
        blank
            .fill(|x, y, c| {
                if y == 35 {
                    if x == 134 {
                        c.push(Span::new(-15., -3.5));
                    }
                    if x == 135 {
                        c.push(Span::new(-4., -4. + thick));
                    }
                }
                Ok(())
            })
            .unwrap();
        let code = format!("G0 X9.7 Y0.1 Z2\nM3 S8000\nG0 Z-7\nG1 X10 F200\n{continuation}\nM30");
        let mut sim = Simulation::with_stock(s.clone(), &code, Some(blank)).unwrap();
        let state = sim.seek(f64::MAX);
        if stops {
            let alarm = state
                .alarm
                .unwrap_or_else(|| panic!("unguarded: {thick} {continuation}"));
            assert!(alarm.reason.contains("支撑"), "{alarm:?}");
            assert_eq!(alarm.line, 4);
        } else {
            assert!(state.alarm.is_none(), "{:?}", state.alarm);
            assert!(sim.stock.cell(135, 35).is_empty());
        }
        assert_eq!(audit::support(&sim.stock, &sim.setup)["unsupported"], 0);
    }
}
