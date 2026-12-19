use cnc_engine::{audit, cad, cam::Target, parts, program::*, sim::Simulation, sweep::Sweep};
use glam::{vec2, vec3};
fn z(sim: &mut Simulation, x: f32, y: f32) -> Option<f64> {
    sim.probe(vec2(x, y), f64::MAX).unwrap()["z"].as_f64()
}

#[test]
fn drill_tip_depth_and_retract_preserve_a_cone() {
    let (s, _) = parts::example(16);
    let mut drill = Simulation::new(
        s,
        "M3 S4200\nG99 G83 X0 Y0 R2 Z-9 Q3 F150\nG80\nG0 Z25\nM5 M30",
    )
    .unwrap();
    assert!(drill.seek(f64::MAX).alarm.is_none());
    for x in [0., 0.1, 1.2, 2.99] {
        let expected = -9. + x as f64 / 59f64.to_radians().tan();
        assert!((z(&mut drill, x, 0.).unwrap() - expected).abs() < 1e-6);
    }
    assert_eq!(z(&mut drill, 3.01, 0.), Some(0.));
}
#[test]
fn v_flat_and_bull_fillet_are_not_full_diameter_at_the_tip() {
    let (v, _) = parts::example(17);
    let (b, _) = parts::example(19);
    let p = Point {
        pos: vec3(-5., 0., -3.),
        ..Point::default()
    };
    let q = Point {
        pos: vec3(5., 0., -3.),
        ..Point::default()
    };
    let h = |tool: &Tool, d| Sweep::cutter(p, q, tool).intersect(vec2(0., d)).unwrap().lo;
    let tip = &v.tools[2];
    let fillet = &b.tools[2];
    assert_eq!(h(tip, 0.49), -3.);
    assert!((h(tip, 1.5) + 3. - 3f32.sqrt()).abs() < 2e-6);
    assert_eq!(h(fillet, 2.), -3.);
    assert!((h(fillet, 2.6) + 2.8).abs() < 2e-6);
    assert!((h(fillet, 3.) + 2.).abs() < 2e-6);
    for tool in [tip, fillet, &b.tools[0], &v.tools[0]] {
        for d in [0.6, 1., 1.8] {
            assert!((tool.radius_at(tool.rise(d)) - d.max(tool.radius_at(0.))).abs() < 1e-5)
        }
    }
}
#[test]
fn ramp_envelope_and_constant_planes() {
    let a = Point {
        pos: vec3(-4., 0., -3.),
        ..Point::default()
    };
    let mut b = Point {
        pos: vec3(4., 0., -3.),
        ..Point::default()
    };
    for i in 0..6001 {
        assert_eq!(a.lerp(b, i as f32 / 6000.).pos.z, -3.);
    }
    b.pos.z = -7.;
    for id in [17, 19] {
        let t = &parts::example(id).0.tools[2];
        let ramp = Sweep::cutter(a, b, t);
        let point = vec2(0., 1.5);
        let actual = ramp.intersect(point).unwrap().lo;
        let mut expected = f64::INFINITY;
        for j in 0..=60000 {
            let u = j as f64 / 60000.;
            let r = (8. * u - 4.).hypot(1.5);
            if r > t.diameter as f64 / 2. {
                continue;
            }
            let price = if id == 17 {
                (r - 0.5) * 3f64.sqrt()
            } else {
                1. - (1. - (r - 2.).max(0.).powi(2)).sqrt()
            };
            expected = expected.min(-3. - 4. * u + price);
        }
        assert!((actual as f64 - expected).abs() < 3e-6);
    }
}
#[test]
fn cutter_limits_and_fixture_are_enforced_before_removal() {
    let (mut s, _) = parts::example(16);
    let mut fault = Simulation::new(s.clone(), "S4200 M3\nG1 Z-5 F180\nX2\nM30").unwrap();
    let mut safe = Simulation::new(s.clone(), "S4200 M3\nG1 Z-5 F180\nM30").unwrap();
    safe.seek(f64::MAX);
    assert!(fault.seek(f64::MAX).alarm.unwrap().reason.contains("横向"));
    assert_eq!(safe.stock.removed, fault.stock.removed);
    for (y, depth, reason) in [(22, 16, "垫铁"), (0, 23, "工作台"), (28, 14, "夹爪")] {
        let mut sim = Simulation::new(
            s.clone(),
            &format!("G0 Y{y}\nM3 S5000\nG1 Z-{depth} F150\nM30"),
        )
        .unwrap();
        let a = sim.seek(f64::MAX).alarm.unwrap();
        assert!(a.reason.contains(reason), "{a:?}");
    }
    assert!(Program::parse("G0 A2", &s).is_err());
    s.tools[0].angle = 0.;
    assert!(s.validate().is_err());
    let (mut s, _) = parts::example(19);
    s.tools[2].corner = 3.;
    assert!(s.validate().is_err());
    let (mut s, _) = parts::example(17);
    s.tools[2].tip = s.tools[2].diameter;
    assert!(s.validate().is_err());
}
#[test]
fn isolated_plug_cannot_float_between_rails() {
    let (mut s, code) = parts::example(15);
    s.round = false;
    s.parallels = true;
    let mut sim = Simulation::new(s, &code).unwrap();
    let alarm = sim.seek(f64::MAX).alarm.unwrap();
    assert!(alarm.reason.contains("支撑"));
    assert_eq!(audit::support(&sim.stock, &sim.setup)["unsupported"], 0);
}
#[test]
fn cad_mesh_and_independent_step_sections_detect_each_tool_substitution() {
    let mut count = 0;
    for i in cad::design_ids() {
        let (s, code) = parts::example(i);
        let (wrong, same, _) = cad::control(i).unwrap();
        assert_eq!(code, same);
        let design = cad::design(i).unwrap();
        for (setup, should_pass) in [(s, true), (wrong, false)] {
            let mut sim = Simulation::new(setup, &code).unwrap();
            assert!(sim.seek(f64::MAX).alarm.is_none());
            let step = cad::gauges(&mut sim, design.mesh).unwrap().unwrap();
            assert_eq!(step["failed"] == 0, should_pass);
            let target = Target::read(design.mesh, &sim.setup, &sim.stock).unwrap();
            let error = target.check(&sim.stock, &sim.setup.tolerance);
            assert_eq!(error.too_deep + error.too_high == 0, should_pass);
            if should_pass {
                count += step["count"].as_u64().unwrap();
                assert!(step["pct"].as_f64().unwrap().abs() < 0.05);
                assert_eq!(
                    sim.cutting_summary()["tools"].as_array().unwrap().len(),
                    sim.setup.tools.len()
                );
                let fine = audit::refine_target(&sim, &code, Some(design.mesh)).unwrap();
                assert_eq!(fine["profile"]["deep"], 0);
                assert_eq!(fine["profile"]["high"], 0);
                assert_eq!(fine["support"]["unsupported"], 0);
                assert!(fine["alarm"].is_null());
            }
        }
    }
    assert_eq!(count, 168);
}
