//! Render the same camera passes and interpolated tool poses as the desktop app.
//! The first two arguments are the output size; stdout is packed RGBA8.
use cnc_engine::Renderer;
use std::io::{self, Write};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let w: u32 = args[0].parse().unwrap();
    let h: u32 = args[1].parse().unwrap();
    let mut r = Renderer::new().expect("GPU initialization");
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut active = None;
    for spec in &args[2..] {
        // example, NC fraction, flags, yaw, elevation, zoom
        // [, frame count, end fraction, benchmark only, end yaw, end elevation, end zoom]
        let t: Vec<f64> = spec.split(',').map(|n| n.parse().unwrap()).collect();
        let id = t[0] as usize;
        if active != Some(id) {
            r.command(&serde_json::json!({"op":"example","id":id}))
                .unwrap();
            active = Some(id);
        }
        let total = r.sim.program.total;
        let count = t.get(6).copied().unwrap_or(1.) as usize;
        let finish = t.get(7).copied().unwrap_or(t[1]);
        let mut ms = vec![];
        for j in 0..count {
            let u = j as f64 / (count.max(2) - 1) as f64;
            let pos = t[1] + u * (finish - t[1]);
            let ease = u * u * (3. - 2. * u);
            let camera =
                |i: usize| (t[i] + ease * (t.get(i + 6).copied().unwrap_or(t[i]) - t[i])) as f32;
            let pix = r.render(
                w,
                h,
                total * pos,
                camera(3),
                camera(4),
                camera(5),
                t[2] as u32,
            );
            if t.get(8) != Some(&1.) {
                out.write_all(&pix[..(w * h * 4) as usize]).unwrap();
            }
            ms.push(r.data[31]);
        }
        ms.sort_by(f64::total_cmp);
        eprintln!("id={id} t={:.2}/{total:.2} A{:.2} C{:.2} removed={:.2}mm3 alarm={} median={:.2}ms p95={:.2}ms",r.data[10],r.data[3],r.data[4],r.data[16],r.data[22],ms[count/2],ms[count*95/100]);
    }
}
