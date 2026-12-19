//! Offline process plans. The material-removal engine sees only the blank,
//! tool library and NC. The imported CAD solids are independent comparators.
use crate::program::{Profile, Setup, Tool};
use std::fmt::Write;
pub const FIRST: usize = 16;

pub struct Design {
    pub mesh: &'static [u8],
    pub inspection: &'static str,
}
macro_rules! design {
    ($dir:literal) => {
        Design {
            mesh: include_bytes!(concat!("../../cad/models/", $dir, "/target.stl")),
            inspection: include_str!(concat!("../../cad/models/", $dir, "/inspection.json")),
        }
    };
}
// Keep a single definition even when the library is split into codegen units.
static DESIGNS: [Design; 5] = [
    design!("jig"),
    design!("vee"),
    design!("cradle"),
    design!("seal"),
    design!("manifold"),
];
pub fn design_ids() -> std::ops::Range<usize> {
    FIRST..FIRST + DESIGNS.len()
}
pub fn design(id: usize) -> Option<&'static Design> {
    DESIGNS.get(id.checked_sub(FIRST)?)
}

fn mill(d: f32) -> Tool {
    Tool {
        id: 1,
        diameter: d,
        flute: 22.,
        length: 38.,
        holder: 24.,
        teeth: 3,
        ball: false,
        profile: Profile::Standard,
        angle: 0.,
        corner: 0.,
        tip: 0.,
        shank: 0.,
        taper: 0.,
    }
}
fn drill(d: f32) -> Tool {
    Tool {
        profile: Profile::Drill,
        teeth: 2,
        angle: 118.,
        flute: 26.,
        length: 44.,
        ..mill(d)
    }
}
fn bevel(angle: f32, tip: f32) -> Tool {
    Tool {
        profile: Profile::V,
        teeth: 2,
        angle,
        tip,
        flute: 12.,
        length: 32.,
        ..mill(10.)
    }
}
fn ball(d: f32) -> Tool {
    Tool {
        ball: true,
        teeth: 2,
        ..mill(d)
    }
}
fn select(code: &mut String, n: usize, rpm: u32, label: &str) {
    if n > 1 {
        code.push_str("G0 Z25\nM9\nM5\n");
    }
    writeln!(code, "({label})\nT{n} M6\nS{rpm} M3\nM8").unwrap();
}
fn peck(code: &mut String, points: &[(i32, i32)], depth: f64) {
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            writeln!(code, "G99 G83 X{x} Y{y} Z-{depth:.6} R2 Q3 F180").unwrap()
        } else {
            writeln!(code, "X{x} Y{y}").unwrap()
        }
    }
    code.push_str("G80\n");
}
fn slot(code: &mut String, y: i32, half: i32, depths: &[i32]) {
    writeln!(code, "G0 X-{half} Y{y}\nG0 Z2").unwrap();
    for (i, z) in depths.iter().enumerate() {
        let end = if i % 2 == 0 { half } else { -half };
        writeln!(code, "G1 Z-{z} F120\nG1 X{end} F460").unwrap();
    }
    code.push_str("G0 Z5\n");
}
fn open_groove(code: &mut String, y: i32, depth: i32) {
    // Both ends extend beyond the stock. Never rapids sideways within a groove.
    for d in 1..=depth {
        writeln!(code, "G0 X-42 Y{y}\nG0 Z-{d}\nG1 X42 F390\nG0 Z5").unwrap()
    }
}
fn pocket(code: &mut String, x: i32, z: f32, rings: &[i32]) {
    writeln!(code, "G0 X{x} Y0\nG0 Z1\nG1 Z-{z} F130").unwrap();
    for r in rings {
        writeln!(code, "G1 X{} F350\nG3 I-{r} J0 F560", x + r).unwrap();
    }
    code.push_str("G0 Z4\n");
}
pub fn plan(id: usize) -> (Setup, String) {
    let mut code = format!(
        "({} · 仅供仿真)\nG21 G17 G90 G94\n",
        crate::parts::CATALOG[id].1
    );
    let g = &mut code;
    let bolts = [(-30, -15), (30, -15), (30, 15), (-30, 15)];
    let mut tools = match id {
        16 => {
            select(g, 1, 4400, "Ø6 麻花钻 · 118° · 四孔钻穿");
            peck(g, &bolts, 16.3);
            select(g, 2, 5800, "Ø10 平底铣刀 · 沉台");
            for (x, y) in bolts {
                writeln!(g, "G0 X{x} Y{y}\nG0 Z2\nG1 Z-4 F95\nG0 Z4").unwrap()
            }
            select(g, 3, 6500, "Ø8 中心切削 · 中槽");
            slot(g, 0, 18, &[2, 4, 5]);
            select(g, 4, 7600, "Ø6 中心切削 · 两侧定位槽");
            for y in [-11, 11] {
                slot(g, y, 14, &[1, 2]);
            }
            vec![drill(6.), mill(10.), mill(8.), mill(6.)]
        }
        17 => {
            select(g, 1, 5400, "Ø4 麻花钻 · 啄钻");
            peck(g, &[(-24, 0), (-8, 0), (8, 0), (24, 0)], 15.7);
            select(g, 2, 6100, "90° 尖底 V 刀 · 光轴槽和沉头");
            open_groove(g, -10, 4);
            for x in [-24, -8, 8, 24] {
                writeln!(g, "G0 X{x} Y0\nG0 Z1\nG1 Z-4 F100\nG0 Z4").unwrap()
            }
            select(g, 3, 6800, "60° V 刀 · 1 mm 平尖");
            open_groove(g, 10, 4);
            vec![drill(4.), bevel(90., 0.), bevel(60., 1.)]
        }
        18 => {
            select(g, 1, 5400, "Ø4 麻花钻 · 定位销孔");
            peck(g, &[(-24, -8), (24, -8)], 17.7);
            for (n, y, r) in [(2, -14, 3), (3, 0, 4), (4, 14, 6)] {
                select(
                    g,
                    n,
                    9000 - 400 * r as u32,
                    &format!("R{r} 球刀 · 管路支承槽"),
                );
                open_groove(g, y, r);
            }
            vec![drill(4.), ball(6.), ball(8.), ball(12.)]
        }
        19 => {
            select(g, 1, 5400, "Ø10 平底铣刀 · 中央沉台");
            for z in [2., 4.] {
                pocket(g, 0, z, &[4, 7]);
            }
            select(g, 2, 8200, "Ø5 中心切削 · 六等分平底孔");
            for i in 0..6 {
                let (y, x) = (std::f64::consts::TAU * i as f64 / 6.).sin_cos();
                writeln!(
                    g,
                    "G0 X{:.6} Y{:.6}\nG0 Z2\nG1 Z-3 F100\nG0 Z1\nG1 Z-6 F100\nG0 Z4",
                    28. * x,
                    28. * y
                )
                .unwrap();
            }
            select(g, 3, 6700, "Ø6 R1 圆鼻刀 · 分层密封环槽");
            g.push_str("G0 X21 Y0\nG0 Z1\n");
            for z in 1..=3 {
                writeln!(g, "G1 Z-{z} F80\nG3 I-21 J0 F450").unwrap()
            }
            vec![
                mill(10.),
                mill(5.),
                Tool {
                    profile: Profile::Bull,
                    corner: 1.,
                    ..mill(6.)
                },
            ]
        }
        20 => {
            select(g, 1, 6800, "Ø6 中心切削 · 双腔、沉台和连通槽");
            for x in [-17, 17] {
                for z in [1.5, 3.] {
                    pocket(g, x, z, &[3, 5, 8]);
                }
                for z in [5., 7., 8.] {
                    pocket(g, x, z, &[3, 5]);
                }
            }
            slot(g, 0, 17, &[2, 4]);
            select(g, 2, 4700, "Ø5 麻花钻 · 直壁 10 mm 另加尖高");
            peck(
                g,
                &[
                    (-28, -16),
                    (0, -16),
                    (28, -16),
                    (28, 16),
                    (0, 16),
                    (-28, 16),
                ],
                10. + 2.5 / 59_f64.to_radians().tan(),
            );
            select(g, 3, 5800, "90° 倒角 · 孔口 0.5 × 45°");
            for y in [-16, 16] {
                for x in [-28, 0, 28] {
                    writeln!(g, "G0 X{x} Y{y}\nG0 Z1\nG1 Z-3 F100\nG0 Z3").unwrap()
                }
            }
            vec![mill(6.), drill(5.), bevel(90., 0.)]
        }
        _ => unreachable!(),
    };
    for (i, t) in tools.iter_mut().enumerate() {
        t.id = i as u32 + 1;
    }
    code.push_str("G0 Z25\nM9\nM5\nM30");
    let meta: serde_json::Value = serde_json::from_str(design(id).unwrap().inspection).unwrap();
    let [width, depth, height]: [f32; 3] = serde_json::from_value(meta["size"].clone()).unwrap();
    let s = Setup {
        width,
        depth,
        height,
        round: id == 19,
        parallels: id <= 18,
        jaw: 4.,
        pitch: 0.125,
        precise_arcs: true,
        tools,
        ..Setup::default()
    };
    (s, code)
}

/// Compare pointwise against line/solid sections taken in FreeCAD on a
/// STEP re-import. The probe traces the tool sweeps at the requested XY,
/// independent of both the dexel pitch and the target tessellation.
pub fn gauges(
    sim: &mut crate::sim::Simulation,
    stl: &[u8],
) -> Result<Option<serde_json::Value>, String> {
    use serde_json::{json, Value};
    let Some(d) = design_ids().filter_map(design).find(|d| d.mesh == stl) else {
        return Ok(None);
    };
    let meta: Value = serde_json::from_str(d.inspection).map_err(|e| e.to_string())?;
    let dims: [f32; 3] = serde_json::from_value(meta["size"].clone()).map_err(|e| e.to_string())?;
    let s = &sim.setup;
    if sim.custom || [s.width, s.depth, s.height] != dims || s.round != (meta["slug"] == "seal") {
        return Ok(None);
    }
    let limits = s.tolerance.clone();
    let mut failed = 0;
    let mut max = 0_f64;
    let mut samples = vec![];
    let mut open = 0;
    for p in meta["gauges"].as_array().ok_or("缺少 STEP 检验点")? {
        let xy = glam::vec2(
            p["x"].as_f64().unwrap() as f32,
            p["y"].as_f64().unwrap() as f32,
        );
        let measured = sim.probe(xy, f64::MAX)?;
        let actual = measured["z"].as_f64();
        let expected = p["z"].as_f64();
        open += usize::from(expected.is_none());
        let diff = actual.zip(expected).map(|(a, b)| a - b);
        let ok = if let Some(d) = diff {
            max = max.max(d.abs());
            d >= -f64::from(limits.over_mm) && d <= f64::from(limits.left_mm)
        } else {
            actual == expected
        };
        failed += usize::from(!ok);
        samples.push(json!({"feature":p["feature"],"xy":xy.to_array(),"step_z":expected,"cut_z":actual,"delta":diff,"line":measured["line"],"ok":ok}));
    }
    let nominal = meta["cad_volume"].as_f64().unwrap();
    let volume = sim.stock.initial - sim.stock.removed;
    Ok(Some(
        json!({"samples":samples,"count":samples.len(),"failed":failed,"through":open,"max_abs_mm":max,
        "cad_mm3":nominal,"actual_mm3":volume,"delta_mm3":volume-nominal,"pct":100.*(volume-nominal)/nominal}),
    ))
}

/// Keep NC, setup and CAD fixed. Change exactly one cutter specification.
pub fn control(i: usize) -> Option<(Setup, String, &'static str)> {
    design(i)?;
    let (mut s, code) = plan(i);
    let what = match i {
        16 => {
            s.tools[1].diameter = 8.;
            "沉台用 Ø8 替代 Ø10"
        }
        17 => {
            s.tools[2].angle = 90.;
            "60° V 槽误用 90° 刀"
        }
        18 => {
            s.tools[3].diameter = 8.;
            "R6 托槽误用 R4 球刀"
        }
        19 => {
            s.tools[2].profile = Profile::Standard;
            s.tools[2].corner = 0.;
            "R1 圆鼻误用平底刀"
        }
        20 => {
            s.tools[1].angle = 135.;
            "118° 钻尖误用 135° 钻尖"
        }
        _ => unreachable!(),
    };
    Some((s, code, what))
}
