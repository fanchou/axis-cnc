use cnc_engine::Renderer;
use std::io::{self, Write};
// The preview changes playback speed and camera only. All material removal
// runs through Simulation::seek(), including the intervals between video frames.
fn shot(seconds: f64, total: f64) -> (f64, f32, f32, f32, u32) {
    if seconds < 3. {
        let t = seconds as f32 / 3.;
        return (
            seconds,
            0.48 - 0.6 * t,
            0.24 + 0.1 * t,
            0.91 + 0.16 * t,
            132,
        );
    }
    // Video seconds, program seconds, azimuth, elevation, relative zoom.
    let keys = [
        (3., 3., 0.42, 0.66, 1.05),
        (6., 10., 0.60, 0.90, 1.34),
        (12., 482., 0.80, 0.87, 1.08),
        (16., 486., 0.96, 0.79, 1.20),
        (25., 1588.3, 0.81, 0.86, 1.02),
        (29., 1592.3, 0.63, 0.81, 1.17),
        (33., 1775.4, 0.94, 0.66, 1.18),
        (38., 1780.4, 1.14, 0.70, 1.25),
        (41., total, 1.05, 0.78, 1.12),
        (46., total, 0.12, 0.90, 1.30),
    ];
    let i = keys
        .partition_point(|a| a.0 <= seconds)
        .clamp(1, keys.len() - 1);
    let a = keys[i - 1];
    let b = keys[i];
    let u = (seconds - a.0) / (b.0 - a.0);
    let ease = u * u * (3. - 2. * u);
    let f = if b.1 - a.1 > 8. { ease } else { u };
    let lerp = |x: f32, y: f32| x + (y - x) * ease as f32;
    let flags = if seconds >= 41. {
        36
    } else if (12.0..16.).contains(&seconds) || (25.0..38.).contains(&seconds) {
        6
    } else {
        4
    };
    (
        a.1 + (b.1 - a.1) * f,
        lerp(a.2, b.2),
        lerp(a.3, b.3),
        lerp(a.4, b.4),
        flags,
    )
}
fn main() {
    let mut r = Renderer::new().expect("GPU initialization");
    let mut out = io::BufWriter::new(io::stdout().lock());
    let args: Vec<_> = std::env::args().skip(1).collect();
    let total = r.sim.program.total;
    if args.first().is_some_and(|s| s == "catalog") {
        for (i, (_, _, _, outcome, _)) in cnc_engine::parts::CATALOG.iter().enumerate() {
            r.command(&serde_json::json!({"op":"example","id":i}))
                .unwrap();
            let flags = if *outcome == "collision" { 4 } else { 32 };
            let total = r.sim.program.total;
            let pixels = r.render(640, 400, total, 0.42, 0.85, 1.16, flags);
            out.write_all(&pixels[..640 * 400 * 4]).unwrap();
        }
        return;
    }
    if args.first().is_some_and(|s| s == "inspect") {
        for (u, yaw, el, zoom, flags) in [
            (0., 0.29, 0.28, 1., 132),
            (0.33, -0.64, 0.38, 1.07, 132),
            (0.64, 0.0, 0.08, 1.06, 132),
            (0.86, 0.73, 0.73, 1., 6),
            (0.97, 0.4, 0.52, 1.1, 4),
            (1., 0.71, 0.8, 1.16, 36),
        ] {
            let pixels = r.render(1152, 864, u * total, yaw, el, zoom, flags);
            out.write_all(&pixels[..1152 * 864 * 4]).unwrap();
        }
        return;
    }
    let bench = args.first().is_some_and(|s| s == "bench");
    let movie = args.is_empty() || args[0] == "movie";
    let times: Vec<f64> = if bench {
        (0..180).map(|i| 0.28 + i as f64 / 1800.).collect()
    } else if movie {
        (0..46 * 60).map(|i| i as f64 / 60.).collect()
    } else {
        args.iter().map(|t| t.parse().unwrap()).collect()
    };
    let mut ms = vec![];
    let mut cpu = vec![];
    for u in times {
        let (time, yaw, el, zoom, flags) = if movie {
            shot(u, total)
        } else {
            (
                total * u,
                0.,
                0.,
                1.,
                if bench {
                    23
                } else if u > 0.999 {
                    37
                } else {
                    7
                },
            )
        };
        let pix = r.render(1152, 864, time, yaw, el, zoom, flags);
        if !bench {
            out.write_all(&pix[..1152 * 864 * 4]).unwrap();
        }
        ms.push(r.data[31]);
        cpu.push(r.data[30]);
    }
    ms.sort_by(f64::total_cmp);
    cpu.sort_by(f64::total_cmp);
    eprintln!(
        "{} frames CPU median {:.2}ms, render incl. readback median {:.2}ms / p95 {:.2}ms",
        ms.len(),
        cpu[ms.len() / 2],
        ms[ms.len() / 2],
        ms[ms.len() * 95 / 100]
    );
}
