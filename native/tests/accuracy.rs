use cnc_engine::{audit, parts, program::*, sim::Simulation, stock::Stock, sweep::Span};
use glam::vec2;

#[test]
fn refinement_retains_guard_and_pitch_when_rotary_subdivision_exceeds_playback_limit() {
    let mut setup = Setup {
        width: 16.,
        depth: 16.,
        height: 10.,
        pitch: 0.25,
        jaw: 0.,
        ..Setup::default()
    };
    setup.tools[0].length = 100.;
    let code = "G0 Z-3\nZ5\nA30\nC35000\nC0\nC35000\nC0\nC35000\nC0\nM30";
    let mut sim = Simulation::new(setup.clone(), code).unwrap();
    assert_eq!(sim.seek(f64::MAX).alarm.unwrap().line, 1);
    setup.pitch = 0.125;
    assert!(Program::parse(code, &setup)
        .unwrap_err()
        .contains(&format!("{} 万", MAX_PROGRAM_MOVES / 10000)));
    let result = audit::refine(&sim, code).unwrap();
    assert_eq!(result["fine"], 0.125);
    assert_eq!(result["alarm"]["line"], 1);
    assert_eq!(result["volume"], 0.);
}

#[test]
fn check_catalog() {
    let mut fail = vec![];
    for (i, (name, _, _, expect, _)) in parts::CATALOG.iter().enumerate() {
        let (s, g) = parts::example(i);
        let mut job = Simulation::new(s, &g).unwrap_or_else(|e| panic!("{name} {e}"));
        let end = job.seek(f64::MAX);
        let support = audit::support(&job.stock, &job.setup);
        let drive = job.cutting_summary();
        let outcome = if end.alarm.is_some() {
            "collision"
        } else if support["loose"].as_u64().unwrap() > 0 {
            "loose"
        } else if drive["ratio"].as_f64().unwrap() > 1. {
            "overload"
        } else {
            "clear"
        };
        eprintln!(
            "{name} {outcome} blocks {} load {:.3} vol {:.2} alarm {:?}",
            job.program.moves.len(),
            drive["ratio"].as_f64().unwrap(),
            job.stock.removed,
            end.alarm.map(|a| (a.reason, a.line))
        );
        if outcome != *expect {
            fail.push(*name);
        }
        let volume = job.stock.removed;
        job.seek(0.);
        job.seek(job.program.total * 0.42);
        job.seek(f64::MAX);
        assert!((job.stock.removed - volume).abs() < 1e-5, "{name}");
    }
    assert!(fail.is_empty(), "{fail:?}");
}
#[test]
fn phase_and_change_share_a_fixed_gauge_plane() {
    let s = Setup::default();
    let p = Program::parse("M3 S7200\nG4 P1.25\nM5\nT2 M6\nM30", &s).unwrap();
    assert_eq!(p.moves[0].kind, 7);
    assert_eq!(p.moves[0].spindle(0.75), (3600., 22.5));
    let idx = p.moves.iter().position(|m| m.kind == 6).unwrap();
    let a = p.moves[idx - 1];
    let b = p.moves[idx];
    assert_eq!(
        a.to.pos.z + s.height + s.tools[a.tool].length,
        b.from.pos.z + s.height + s.tools[b.tool].length
    );
    assert!(p.moves.iter().all(|m| m.kind != 6 || m.rpm == 0.));
    assert!((b.end - b.start - 3.).abs() < 1e-7);
}
#[test]
fn floating_blank_and_a_free_overhang_are_rejected() {
    let mut s = Setup {
        round: false,
        width: 30.,
        depth: 14.,
        height: 15.,
        jaw: 0.,
        ..Default::default()
    };
    s.tools[0].diameter = 4.;
    let mut g = Stock::new(&s);
    assert!(g
        .fill(|_, _, c| {
            c.push(Span::new(-4., 0.));
            Ok(())
        })
        .is_err());
    g.fill(|x, _, c| {
        c.push(Span::new(if x < 55 { -15. } else { -4. }, 0.));
        Ok(())
    })
    .unwrap();
    let mut job = Simulation::with_stock(
        s,
        "G0 X0 Y-10 Z1\nM3 S8000\nG1 Z-6 F200\nY10 F500\nM30",
        Some(g),
    )
    .unwrap();
    let a = job.seek(f64::MAX).alarm.unwrap();
    assert_eq!(a.line, 4);
    assert!(a.reason.contains("支撑"));
    let volume = job.stock.removed;
    job.seek(0.);
    assert!(job.seek(f64::MAX).alarm.is_some());
    assert!((job.stock.removed - volume).abs() < 0.0001);
}
#[test]
fn analytic_slot_probe_and_refinement() {
    let (s, g) = parts::example(10);
    let mut cut = Simulation::new(s, &g).unwrap();
    cut.seek(f64::MAX);
    let probe = cut.probe(vec2(0., 2.999), f64::MAX).unwrap();
    assert_eq!(probe["z"], -3.);
    assert_eq!(probe["line"], 6);
    assert_eq!(cut.probe(vec2(0., 3.001), f64::MAX).unwrap()["z"], 0.);
    let v = (24. * 6. + 9. * std::f64::consts::PI) * 3.;
    let finer = audit::refine(&cut, &g).unwrap();
    assert!((finer["volume"].as_f64().unwrap() / v - 1.).abs() < 0.001);
    assert!(finer["fine"].as_f64().unwrap() < 0.051);
}
#[test]
fn exact_probe_on_a_ball_cut() {
    let mut cut = Simulation::new(Setup::default(), "T2 M6\nM3 S8000\nG1 Z-3 F120\nM30").unwrap();
    for x in [0.1_f32, 1.9, 2.8, 2.999] {
        let p = cut.probe(vec2(x, 0.), f64::MAX).unwrap();
        let h = p["z"].as_f64().unwrap();
        assert!(
            (h + (9. - (x as f64).powi(2)).sqrt()).abs() < 0.000015,
            "{h}"
        );
    }
}

#[test]
fn round_blank_requires_an_opposing_pair_not_neighbouring_jaws() {
    let s = Setup {
        width: 40.,
        depth: 40.,
        height: 12.,
        jaw: 3.,
        pitch: 0.2,
        ..Default::default()
    };
    for opposed in [false, true] {
        let mut work = Stock::new(&s);
        let (w, h) = (work.cols, work.rows);
        work.fill(|x, y, c| {
            if (x < w / 2 && y < h / 2 && !opposed) || (opposed && x.abs_diff(w / 2) < 5) {
                c.push(Span::new(-12., 0.));
            }
            Ok(())
        })
        .unwrap();
        let info = audit::support(&work, &s);
        assert_eq!(info["jaw_contacts"], 2);
        assert_eq!(info["loose"], u32::from(!opposed));
    }
}

#[test]
fn rotary_axes_obey_independent_speed_limits_and_brake_on_reversal() {
    let mut setup = Setup::default();
    setup.drive.a_deg_s = 4.;
    setup.drive.c_deg_s = 12.;
    let path = Program::parse("G0 X10 A10 C60\nX20 A0 C120", &setup).unwrap();
    assert!(path.total >= 10.);
    for m in &path.moves {
        let dt = (m.end - m.start) as f32;
        assert!((m.to.a - m.from.a).abs() <= 4. * dt + 1e-5);
        assert!((m.to.c - m.from.c).abs() <= 12. * dt + 1e-5);
    }
    let corner = path.moves.iter().find(|m| m.line == 2).unwrap();
    assert!(corner.sample(corner.start, setup.accel).1 < 0.001);
}

#[test]
fn sampled_surface_report_counts_both_tails_and_missing_columns() {
    use cnc_engine::cam::Target;
    let s = Setup {
        round: false,
        width: 10.,
        depth: 10.,
        height: 5.,
        pitch: 0.5,
        jaw: 0.,
        ..Default::default()
    };
    let mut g = Stock::new(&s);
    g.fill(|x, y, c| {
        if x != 0 || y != 0 {
            c.push(Span::new(-5., if y == 0 { -1.2 } else { -1. }));
        }
        Ok(())
    })
    .unwrap();
    let mut target = Target {
        facets: Vec::new(),
        heights: vec![-1.; 400],
        size: glam::vec3(10., 10., 1.),
    };
    target.heights[399] = -1.1;
    let result = target.check(&g, &s.tolerance);
    assert_eq!(result.too_deep, 20);
    assert_eq!(result.too_high, 1);
    assert_eq!(result.count, 400);
    assert!((result.rms - ((16. + 19. * 0.04 + 0.01) / 400_f64).sqrt()).abs() < 1e-6);
}

#[test]
fn round_corner_miss_and_true_graze_are_distinct() {
    let mut s = Setup::default();
    s.tools[0].flute = 30.;
    // The +X jaw spans X 62..74, Y -9..9. R5 at (+4,+4)
    // clears the corner while (+3,+3) interferes.
    for (xy, expected) in [("X78 Y13", false), ("X77 Y12", true)] {
        let mut job = Simulation::new(s.clone(), &format!("G0 {xy}\nZ-26")).unwrap();
        let end = job.seek(f64::MAX);
        assert_eq!(end.alarm.is_some(), expected, "{:?}", end.alarm);
    }
}

#[test]
fn extended_five_axis_job_keeps_limits_and_last_motion() {
    let s = Setup::default();
    let mut nc = "(unchanged CAD datum and fixture)\n".repeat(500_010);
    nc.push_str("G0 X1 Z25\nM30");
    let j = Program::parse(&nc, &s).unwrap();
    assert_eq!(j.moves.last().unwrap().to.pos.x, 1.);
    assert_eq!(j.moves.last().unwrap().line, 500_011);
    assert!(j.ended);
    assert!(Program::parse(&" ".repeat(MAX_PROGRAM_BYTES + 1), &s).is_err());
    assert!(Program::parse(&format!("{}G0 X1\nM30", "\n".repeat(MAX_PROGRAM_LINES)), &s).is_err());
}

#[test]
fn dense_rotary_program_is_not_decimated_on_load() {
    let mut s = Setup::default();
    s.tools[0].length = 100.;
    s.pitch = 0.125;
    let code = "G0 A30\nC35000\nC0\nC35000\nC0\nC19000\nC0\nM30";
    let j = Program::parse(code, &s).unwrap();
    assert!(j.moves.len() > 1_200_000);
    assert_eq!(j.moves.last().unwrap().to.c, 0.);
    assert!(j.moves.iter().all(|m| (m.to.c - m.from.c).abs() < 0.15));
}

#[test]
fn rotating_ball_preserves_both_programmed_center_points() {
    use cnc_engine::program::Point;
    let center = glam::vec3(5., 3., -2.);
    let mut from = Point {
        a: -0.12,
        c: 80.,
        ..Point::default()
    };
    let mut to = Point {
        a: 0.12,
        c: 80.,
        ..Point::default()
    };
    from.pos = center - from.axis() * 2.;
    to.pos = center - to.axis() * 2.;
    let sweep = cnc_engine::sweep::Sweep::new(from, to, 0., 12., 2., true);
    assert!(
        sweep.start.distance(center) < 1e-6 && sweep.delta.length() < 1e-6,
        "{:?}",
        sweep
    );
    assert!((sweep.intersect(center.truncate()).unwrap().lo + 4.).abs() < 1e-6);
}
