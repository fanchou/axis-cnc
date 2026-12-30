//! Embedded CAD parts. Full 3D surfaces are independent of both the NC and stock.
use crate::{cam, program::Setup, stock::Stock};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Part {
    pub key: &'static str,
    pub title: &'static str,
    pub dimensions: &'static str,
    pub features: &'static str,
    pub operation: &'static str,
    pub complete: bool,
    #[serde(skip)]
    pub surface: &'static [u8],
    pub material: &'static str,
}

macro_rules! part {
    ($id:literal, $name:literal, $size:literal, $features:literal, $pass:literal, $full:literal, $material:expr) => {
        Part {
            key: $id,
            title: $name,
            dimensions: $size,
            features: $features,
            operation: $pass,
            complete: $full,
            surface: include_bytes!(concat!("../../cad/advanced/models/", $id, "/", $id, ".stl")),
            material: $material,
        }
    };
}

pub static PARTS: &[Part] = &[
    part!(
        "rose",
        "初绽 · 黄铜玫瑰",
        "64 × 58.03 × 31",
        "一体花心 · 六瓣开缝 · 收腰花托",
        "背面成形、铣通外轮廓、翻面交叉精铣",
        true,
        "brass"
    ),
    part!(
        "impeller",
        "分流式扭叶叶轮",
        "Ø144 × 39",
        "9 主叶片 · 9 分流叶片 · 锥形轮毂",
        "双面键槽与倒角 · 28° 清根 · 五轴精修叶片两侧和叶顶",
        false,
        "aluminum"
    ),
    part!(
        "gear",
        "腹板式渐开线齿轮",
        "Ø144 × 26",
        "34 齿 · 模数 4 · 双面薄腹板",
        "双面精修腹板倒角 · Ø2 精修齿形与扇窗",
        false,
        "steel"
    ),
    part!(
        "yoke",
        "双耳回转支座",
        "142 × 96 × 79",
        "同轴轴承座 · 端盖沉孔 · 四道加强肋",
        "双面铣削 · 90° 分度镗铣横孔和端盖孔",
        false,
        "iron"
    ),
    part!(
        "plate",
        "蛇形流道冷板",
        "160 × 110 × 18",
        "6 道回弯流道 · 密封槽 · 12 个沉孔",
        "钻孔、沉台、流道和密封槽",
        true,
        "copper"
    ),
    part!(
        "barrel",
        "闭槽圆柱凸轮",
        "Ø120 × 73",
        "三周期曲线槽 · 24 mm 升程 · 分度法兰",
        "双面键槽和倒角 · 90° 回转侧铣三周期闭槽",
        false,
        "stainless"
    ),
    part!(
        "rocker",
        "三支点轻量化摇臂",
        "159 × 108 × 28",
        "阶梯轴座 · 双面减重腔 · 三向筋条",
        "双面加工 · Ø4 精铣凸台外壁 · Ø2.4 成形刀精修根部与上沿",
        false,
        "aluminum"
    ),
];

#[derive(Deserialize)]
struct PlatePlan {
    setup: Setup,
    code: String,
}

/// Keep the same rounded preform and tool table as the validated AXIS project.
/// Importing a custom blank resets jaw/rail settings, so use a separate setup.
fn cold_plate() -> Result<(Setup, String, Option<Stock>), String> {
    let PlatePlan { setup, code } = serde_json::from_str(include_str!(
        "../../cad/advanced/models/plate/plate-plan.json"
    ))
    .map_err(|e| e.to_string())?;
    setup.validate()?;
    let blank = plate_blank(&setup)?;
    Ok((setup, code, Some(blank)))
}

pub(crate) fn plate_blank(setup: &Setup) -> Result<Stock, String> {
    let mut raw = setup.clone();
    let blank = cam::import_stock(
        include_bytes!("../../cad/advanced/models/plate/preform.stl"),
        &mut raw,
    )?;
    if (raw.width, raw.depth, raw.height) != (setup.width, setup.depth, setup.height) {
        return Err("冷板预制坯尺寸与试切工程不符".into());
    }
    Ok(blank)
}

pub(crate) fn is_plate(sim: &crate::sim::Simulation, stl: Option<&[u8]>) -> bool {
    if !sim.custom
        || !stl.is_some_and(|b| {
            b == include_bytes!("../../cad/advanced/models/plate/plate.stl").as_slice()
        })
    {
        return false;
    }
    let Ok(blank) = plate_blank(&sim.setup) else {
        return false;
    };
    (0..blank.rows).all(|y| (0..blank.cols).all(|x| blank.cell(x, y) == sim.blank().cell(x, y)))
}

#[derive(Deserialize)]
struct Plan {
    setup: Setup,
    code: String,
    source_id: u64,
}
pub fn prepare(part: &Part) -> Result<(Setup, String, Option<Stock>), String> {
    let text = match part.key {
        "plate" => return cold_plate(),
        "rose" => include_str!("../../cad/advanced/models/rose/cam.json"),
        "impeller" => include_str!("../../cad/advanced/models/impeller/cam.json"),
        "barrel" => include_str!("../../cad/advanced/models/barrel/cam.json"),
        "gear" => include_str!("../../cad/advanced/models/gear/cam.json"),
        "rocker" => include_str!("../../cad/advanced/models/rocker/cam.json"),
        "yoke" => include_str!("../../cad/advanced/models/yoke/cam.json"),
        _ => return Err("未找到零件".into()),
    };
    let p: Plan = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let id = part.surface.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    });
    if id != p.source_id {
        return Err("CAD 几何已变更，请重新生成分层 CAM".into());
    }
    p.setup.validate()?;
    Ok((p.setup, p.code, None))
}
#[derive(Deserialize)]
struct AdditionalPasses {
    source: u64,
    back: String,
    tail: String,
    tools: Vec<crate::program::Tool>,
    replacement: Option<crate::program::Tool>,
}
#[derive(Deserialize)]
struct FinishingPlan {
    source: u64,
    // Byte ranges in the complete, unedited first-stage program.
    edits: Vec<(usize, usize, String)>,
    tools: Vec<crate::program::Tool>,
    #[serde(default)]
    drive: Option<crate::program::Drive>,
}

pub(crate) fn signature(code: &str) -> u64 {
    code.as_bytes().iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    })
}

fn finish(key: &str, setup: &mut Setup, code: &mut String) -> Result<(), String> {
    macro_rules! finish_plan {
        ($key:literal) => {
            include_str!(concat!("../../cad/advanced/process516/", $key, ".json"))
        };
    }
    let text = match key {
        "gear" => finish_plan!("gear"),
        "barrel" => finish_plan!("barrel"),
        "impeller" => finish_plan!("impeller"),
        "yoke" => finish_plan!("yoke"),
        _ => return Ok(()),
    };
    apply_edits(text, setup, code)
}

fn polish(key: &str, setup: &mut Setup, code: &mut String) -> Result<(), String> {
    macro_rules! edits {
        ($file:literal) => {
            include_str!(concat!("../../cad/advanced/process520/", $file, ".json"))
        };
    }
    let text = match key {
        "rocker" => edits!("rocker"),
        "gear" => edits!("gear"),
        "barrel" => edits!("barrel"),
        "yoke" => edits!("yoke"),
        "impeller" => edits!("impeller"),
        "rose" => edits!("rose"),
        _ => return Ok(()),
    };
    apply_edits(text, setup, code)
}

fn apply_edits(text: &str, setup: &mut Setup, code: &mut String) -> Result<(), String> {
    let plan: FinishingPlan = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if signature(code) != plan.source {
        return Err("前序刀路已变更，请重新验证精修工序".into());
    }
    let mut updated = String::with_capacity(code.len() + text.len());
    let mut cursor = 0;
    for (start, end, insert) in plan.edits {
        updated.push_str(code.get(cursor..start).ok_or("精修工序位置无效")?);
        if end < start || !code.is_char_boundary(end) {
            return Err("精修工序范围无效".into());
        }
        updated.push_str(&insert);
        cursor = end;
    }
    updated.push_str(&code[cursor..]);
    *code = updated;
    setup.tools = plan.tools;
    if let Some(drive) = plan.drive {
        setup.drive = drive;
    }
    Ok(())
}

fn apply_523(key: &str, setup: &mut Setup, code: &mut String) -> Result<(), String> {
    macro_rules! edits523 {
        ($file:literal) => {
            include_str!(concat!("../../cad/advanced/process523/", $file, ".json"))
        };
    }
    let text = match key {
        "rose" => edits523!("rose"),
        "rocker" => edits523!("rocker"),
        "gear" => edits523!("gear"),
        "barrel" => edits523!("barrel"),
        "yoke" => edits523!("yoke"),
        "impeller" => edits523!("impeller"),
        _ => return Ok(()),
    };
    apply_edits(text, setup, code)
}

/// These NC suffixes were generated by the same dry-run planner as the
/// interactive command. Never substitute a cached mesh for actual execution.
pub(crate) fn enhance(part: &Part, setup: &mut Setup, code: &mut String) -> Result<bool, String> {
    macro_rules! passes {
        ($key:literal) => {
            include_str!(concat!("../../cad/advanced/process/", $key, ".json"))
        };
    }
    let text = match part.key {
        "rose" => {
            polish(part.key, setup, code)?;
            apply_523(part.key, setup, code)?;
            setup.validate()?;
            return Ok(true);
        }
        "rocker" => passes!("rocker"),
        "yoke" => passes!("yoke"),
        "gear" => passes!("gear"),
        "barrel" => passes!("barrel"),
        "impeller" => passes!("impeller"),
        _ => return Ok(false),
    };
    let p: AdditionalPasses = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if signature(code) != p.source {
        return Err("基础程序已变更，请重新预演优化工序".into());
    }
    let (back, front) = code
        .split_once("AXIS_FLIP_X")
        .ok_or("基础程序缺少翻面工序")?;
    let front = front
        .trim_end()
        .strip_suffix("M30")
        .ok_or("基础程序缺少结束指令")?;
    *code = format!("{back}{}AXIS_FLIP_X{front}{}", p.back, p.tail);
    if let Some(replacement) = p.replacement {
        let slot = setup
            .tools
            .iter_mut()
            .find(|t| t.id == replacement.id)
            .ok_or("优化工序中的刀号不存在")?;
        *slot = replacement;
    }
    setup.tools.extend(p.tools);
    finish(part.key, setup, code)?;
    polish(part.key, setup, code)?;
    if part.key == "impeller" {
        apply_edits(
            include_str!("../../cad/advanced/process521/impeller.json"),
            setup,
            code,
        )?;
        apply_edits(
            include_str!("../../cad/advanced/process522/impeller.json"),
            setup,
            code,
        )?;
    }
    apply_523(part.key, setup, code)?;
    setup.validate()?;
    Ok(true)
}

/// Frozen, signature-bound offline candidates. The inspection report alone
/// determines qualification. Keep the parent available for paired replays.
pub(crate) fn repair(part: &Part, setup: &mut Setup, code: &mut String) -> Result<(), String> {
    let plan = match part.key {
        "yoke" => include_str!("../../cad/advanced/hl/repairs/yoke.json"),
        "impeller" => include_str!("../../cad/advanced/hl/repairs/impeller.json"),
        _ => return Ok(()),
    };
    apply_edits(plan, setup, code)?;
    setup.validate()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mesh::design_mesh, sim::Simulation};

    #[test]
    fn bundled_surfaces_and_machining_stages_agree() {
        assert_eq!(PARTS.len(), 7);
        for item in PARTS {
            let (s, nc, blank) = prepare(item).unwrap();
            let mut sim = Simulation::with_stock(s, &nc, blank).unwrap();
            let surface = cam::Target::read(item.surface, &sim.setup, &sim.stock).unwrap();
            let display = design_mesh(&surface.facets, crate::mesh::WORKPIECE_CAD);
            assert_eq!(
                display.indices.len(),
                surface.facets.len() * 3,
                "{}",
                item.key
            );
            assert!(!display.vertices.is_empty());
            assert!(sim.seek(f64::MAX).alarm.is_none(), "{}", item.key);
            let diff = surface.check(&sim.stock, &sim.setup.tolerance);
            assert!(sim.stock.removed > 0.);
            assert_eq!(diff.too_deep, 0, "{}", item.key);
            assert_eq!(diff.too_high == 0, item.complete, "{}", item.key);
            assert_eq!(sim.custom, item.key == "plate");
            let v = crate::solid::report(&surface, &sim.stock, sim.blank(), &sim.setup.tolerance);
            assert_eq!(v["available"], true, "{}", item.key);
            assert_eq!(v["deep"], 0, "{}", item.key);
            let min = match item.key {
                "rocker" => 99.86,
                "gear" => 99.85,
                "yoke" => 99.8,
                "barrel" => 99.7,
                "impeller" => 99.2,
                "plate" => 99.99,
                "rose" => 99.95,
                _ => panic!("missing part baseline"),
            };
            assert!(
                v["coverage_pct"].as_f64().unwrap() > min,
                "{} {}",
                item.key,
                v["coverage_pct"]
            );
            if item.key == "impeller" {
                let moving = sim
                    .program
                    .moves
                    .iter()
                    .filter(|m| {
                        m.kind == 1
                            && sim.setup.tools[m.tool].ball
                            && m.from.pos.z < -5.
                            && (m.from.a - m.to.a).abs() > 0.0001
                            && (m.from.c - m.to.c).abs() > 0.0001
                            && m.from.pos.distance(m.to.pos) > 0.0001
                    })
                    .count();
                assert!(
                    moving > 10_000,
                    "expected simultaneous flank passes, got {moving}"
                );
                assert!(
                    v["access"]["enclosed_mm3"].as_f64().unwrap() < 2200.,
                    "unreached regions between blades: {}",
                    v["access"]["enclosed_mm3"]
                );
                assert!(v["residual_mm3"].as_f64().unwrap() < 3700.);
            }
            if matches!(item.key, "barrel" | "gear" | "impeller") {
                assert!(sim.program.flip.is_some());
                assert!(sim.program.moves.iter().any(|m| m.kind == 1
                    && sim.setup.tools[m.tool].profile == crate::program::Profile::V));
                let limit = match item.key {
                    "gear" => 300.,
                    "barrel" => 950.,
                    _ => 3700.,
                };
                assert!(
                    v["residual_mm3"].as_f64().unwrap() < limit,
                    "{} {}",
                    item.key,
                    v["residual_mm3"]
                );
            }
            if matches!(item.key, "yoke" | "barrel") {
                assert!(sim
                    .program
                    .moves
                    .iter()
                    .any(|m| m.kind == 1 && m.to.a == 90.));
                let (x, y, z) = if item.key == "yoke" {
                    (41., 0., -31.)
                } else {
                    (45., 0., -31.5)
                };
                let i = ((x - sim.stock.origin.x) / sim.stock.step.x) as usize;
                let j = ((y - sim.stock.origin.y) / sim.stock.step.y) as usize;
                assert!(sim.stock.cell(i, j).iter().all(|c| c.lo > z || c.hi < z));
            }
            assert_eq!(v["passed"], item.complete, "{}", item.key);
            let support = crate::audit::support(&sim.stock, &sim.setup);
            assert_eq!(support["bodies"], 1, "{}", item.key);
            assert_eq!(support["loose"], 0, "{}", item.key);
            if item.key == "rose" {
                assert_eq!(sim.setup.material, "brass");
                assert!(sim.setup.round && sim.setup.bonded && sim.program.flip.is_some());
                assert_eq!(sim.setup.tools.len(), 4);
                assert!(sim.stock.removed > 74000.);
                assert_eq!(support["unsupported"], 0);
                assert!(v["max_left"].as_f64().unwrap() <= 0.05);
                assert!(v["max_over"].as_f64().unwrap() <= 0.02);
            }
            assert!(
                (v["stock_mm3"].as_f64().unwrap() + sim.stock.removed - sim.stock.initial).abs()
                    < 0.1
            );
        }
    }

    #[test]
    fn plate_converges_with_reimported_preform() {
        let part = PARTS.iter().find(|p| p.key == "plate").unwrap();
        let (s, code, blank) = prepare(part).unwrap();
        let sim = Simulation::with_stock(s, &code, blank).unwrap();
        let v = crate::audit::refine_target(&sim, &code, Some(part.surface)).unwrap();
        let q = &v["solid"];
        assert_eq!(
            q["passed"], true,
            "{} high {} deep {} missing",
            q["high"], q["deep"], q["missing_mm3"]
        );
        let s = Setup {
            pitch: 0.11,
            ..sim.setup.clone()
        };
        let blank = plate_blank(&s).unwrap();
        let mut other = Simulation::with_stock(s, &code, Some(blank)).unwrap();
        assert!(other.seek(f64::MAX).alarm.is_none());
        let model = cam::Target::read(part.surface, &other.setup, &other.stock).unwrap();
        let q = crate::solid::inspect(&model, &other);
        assert_eq!(
            q["passed"], true,
            "{} high {} deep at {:?}",
            q["high"], q["deep"], q["over_at"]
        );
        assert_eq!(
            model.check(&other.stock, &other.setup.tolerance).too_deep,
            0
        );
    }
    #[test]
    fn reverse_cut_survives_replay_and_is_invisible_to_top_only_check() {
        let s = Setup {
            bonded: true,
            jaw: 0.,
            width: 30.,
            depth: 30.,
            height: 12.,
            round: false,
            ..Setup::default()
        };
        let code = "M3 S2000\nG0 Y7\nG1 Z-3 F100\nG0 Z25\nM5\nAXIS_FLIP_X\nG0 Y0\nM30";
        let mut sim = Simulation::new(s.clone(), code).unwrap();
        let flip = sim
            .program
            .moves
            .iter()
            .find(|m| m.kind == crate::program::FLIP_X)
            .unwrap()
            .end;
        for _ in 0..2 {
            sim.seek(flip - 1.);
            assert_eq!(sim.stock.top(60, 88), Some(-3.));
            let v = sim.stock.removed;
            assert!(sim.seek(flip).alarm.is_none());
            assert_eq!(sim.stock.removed, v);
            assert_eq!(sim.stock.top(60, 31), Some(0.));
            assert_eq!(sim.stock.cell(60, 31)[0].lo, -9.);
            let q = sim.probe(glam::vec2(0., -7.), f64::MAX).unwrap();
            assert_eq!(q["intervals"], serde_json::json!([[-9., 0.]]));
        }
        assert!(Simulation::new(s.clone(), &code.replace("M5\n", "")).is_err());
        let mut crash = Simulation::new(s, "S2000 M3\nG1 Z-12.1 F100\nM30").unwrap();
        assert!(crash
            .seek(f64::MAX)
            .alarm
            .unwrap()
            .reason
            .contains("粘接底板"));
    }
}
