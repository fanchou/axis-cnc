//! Numerical convergence against independent closed-form solids.
//! Run with cargo run --release --example accuracy > accuracy.json
use cnc_engine::{program::Setup, sim::Simulation};
use serde_json::json;
use std::f64::consts::PI;

fn main() {
    let r: f64 = 3.;
    let length = 24.;
    let cases = [
        ("blind_bore", false, "G0 Z2\nG1 Z-5 F200", PI * r * r * 5.),
        (
            "flat_slot",
            false,
            "G0 X-12 Z2\nG1 Z-3 F200\nG1 X12 F600",
            (length * 2. * r + PI * r * r) * 3.,
        ),
        (
            "ball_channel",
            true,
            "G0 X-12 Z2\nG1 Z-3 F200\nG1 X12 F600",
            PI * r * r * length * 0.5 + 2. * PI * r * r * r / 3.,
        ),
        (
            "annulus",
            false,
            "G0 X6 Z2\nG1 Z-3 F200\nG3 I-6 J0 F600",
            2. * PI * 6. * 2. * r * 3.,
        ),
    ];
    let mut results = Vec::new();
    let mut ok = true;
    for (name, ball, path, reference) in cases {
        let mut grid = vec![];
        for pitch in [0.4, 0.2, 0.1, 0.05, 0.025] {
            let mut s = Setup {
                round: false,
                width: 40.,
                depth: 24.,
                height: 12.,
                jaw: 3.,
                pitch,
                ..Setup::default()
            };
            s.tools[0].ball = ball;
            s.tools[0].diameter = 6.;
            s.tools.truncate(1);
            let code = format!("G21 G90 G17 G94\nM3 S4800\n{path}\nG0 Z6\nM5\nM30");
            let mut sim = Simulation::new(s, &code).unwrap();
            let end = sim.seek(f64::MAX);
            assert!(end.alarm.is_none(), "{name} {pitch} {:?}", end.alarm);
            let volume = sim.stock.removed;
            let error = (volume - reference) / reference * 100.;
            let n = sim.stock.rows * sim.stock.cols;
            let mut point_error = 0.0f64;
            for i in [-2.7_f64, -1.314, 0., 1.7, 2.854] {
                let point = match name {
                    "annulus" => glam::vec2(6., i as f32),
                    _ => glam::vec2(0., i as f32),
                };
                let z = sim.probe(point, f64::MAX).unwrap()["z"].as_f64().unwrap();
                let exact = match name {
                    "blind_bore" => -5.,
                    "ball_channel" => -(r * r - i * i).sqrt(),
                    _ => -3.,
                };
                point_error = point_error.max((z - exact).abs());
            }
            ok &= point_error < 0.00001 && (pitch > 0.025 || error.abs() < 0.1);
            grid.push(json!({"pitch_mm":(pitch as f64*1000.).round()/1000.,"columns":n,
                "segments":sim.program.moves.len(),"removed_mm3":volume,"signed_error_percent":error,"max_abs_probe_error_mm":point_error}));
        }
        results.push(json!({"case":name,"reference_mm3":reference,"levels":grid}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"ok":ok,"cases":results})).unwrap()
    );
    if !ok {
        std::process::exit(1)
    }
}
