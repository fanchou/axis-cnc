//! Rebuild the sample workpieces and standalone program files.
use base64::Engine;
use cnc_engine::{
    cam::{Pass, Target},
    parts,
    stock::Stock,
};
use glam::{vec3, Vec3};
use std::{fs, path::Path};
fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
    let selected = std::env::args().nth(1);
    for (n, (name, _, _, _, _)) in parts::CATALOG.iter().enumerate() {
        if selected.as_deref().is_some_and(|slug| slug != *name) {
            continue;
        }
        let (setup, code) = parts::example(n);
        let mut project = serde_json::json!({"setup":setup,"code":code});
        if let Some(design) = cnc_engine::cad::design(n) {
            let target = Target::read(design.mesh, &setup, &Stock::new(&setup)).unwrap();
            project["geometry"] = serde_json::json!({"surface":target.encode(),"size":target.size.to_array(),
              "stl":base64::engine::general_purpose::STANDARD.encode(design.mesh)});
        }
        fs::write(
            dir.join(format!("{name}.axis")),
            serde_json::to_vec(&project).unwrap(),
        )
        .unwrap();
        fs::write(dir.join(format!("{name}.nc")), code).unwrap();
        fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_string_pretty(&setup).unwrap(),
        )
        .unwrap();
    }
    if let Some(slug) = selected {
        assert!(
            parts::CATALOG.iter().any(|c| c.0 == slug),
            "unknown sample {slug}"
        );
        return;
    }
    // A watertight wavy die with a raised central boss and flat underside.
    let mut tris = vec![];
    let pos = |i: usize, j: usize| {
        let x = i as f32 - 32.;
        let y = j as f32 - 22.;
        vec3(
            x,
            y,
            4. + 1.55 * (x * 0.16).sin() * (y * 0.18).cos() + 6. * (-(x * x + y * y) * 0.004).exp(),
        )
    };
    let base = |p: Vec3| p.truncate().extend(0.);
    let mut quad = |a, b, c, d| {
        tris.push([a, b, c]);
        tris.push([a, c, d]);
    };
    for j in 0..44 {
        for i in 0..64 {
            let [a, b, c, d] = [pos(i, j), pos(i + 1, j), pos(i + 1, j + 1), pos(i, j + 1)];
            quad(a, b, c, d);
            quad(base(d), base(c), base(b), base(a));
            if i == 0 {
                quad(a, d, base(d), base(a));
            }
            if i == 63 {
                quad(c, b, base(b), base(c));
            }
            if j == 0 {
                quad(b, a, base(a), base(b));
            }
            if j == 43 {
                quad(d, c, base(c), base(d));
            }
        }
    }
    let mut bytes = vec![0u8; 80];
    bytes.extend((tris.len() as u32).to_le_bytes());
    for [a, b, c] in tris {
        for p in [(b - a).cross(c - a).normalize(), a, b, c] {
            for v in p.to_array() {
                bytes.extend(v.to_le_bytes());
            }
        }
        bytes.extend([0, 0]);
    }
    fs::write(dir.join("wave-die.stl"), &bytes).unwrap();
    let (setup, _) = parts::example(0);
    let stock = Stock::new(&setup);
    let target = Target::read(&bytes, &setup, &stock).unwrap();
    let rough = Pass {
        tool: 0,
        stepover: 2.,
        stepdown: 2.,
        feed: 900.,
        rpm: 9000.,
    };
    let fine = Pass {
        tool: 1,
        stepover: 0.25,
        stepdown: 2.,
        feed: 750.,
        rpm: 11000.,
    };
    let code = target.generate(&setup, &stock, rough, Some(fine)).unwrap();
    let project = serde_json::json!({"setup":setup,"code":code,"geometry":{"stl":base64::engine::general_purpose::STANDARD.encode(&bytes),"surface":target.encode(),"size":target.size.to_array()}});
    fs::write(
        dir.join("wave-die.axis"),
        serde_json::to_vec(&project).unwrap(),
    )
    .unwrap();
}
