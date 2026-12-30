//! Preflight complete candidate passes against both interval stocks. Only
//! successful transactions change the stock used by later passes.
use crate::{
    audit,
    ball_cam::{guard, BallIndex},
    cam::Target,
    program::{Program, Setup},
    sim::Simulation,
    stock::Stock,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write;
type Pose = [f64; 5];
const HOME: &str = "G0 Z6\n";
const END: &str = "G0 A0 C0\nG0 Z25\nM9\nM5\nG0 X0 Y0\nM30\n";
const GAP: f64 = 0.002;
#[derive(Deserialize)]
struct Candidate {
    tool: u32,
    paths: Vec<Vec<Pose>>,
}
#[derive(Default, Serialize)]
struct Tally {
    tried: usize,
    accepted: usize,
    split: usize,
    reversed: usize,
    air: usize,
    blocked: usize,
    interlock: usize,
    fine_interlock: usize,
    first_block: Option<String>,
    first_alarm: Option<String>,
}
struct Trial<'a> {
    idx: &'a BallIndex,
    setups: &'a [Setup; 2],
    stock: [Stock; 2],
    tally: Tally,
    prefix: String,
    prev: String,
    code: String,
    micro: bool,
    gap: f64,
    feed: u32,
    threshold: f64,
}
fn pose([x, y, z, a, c]: Pose) -> String {
    format!("X{x:.4} Y{y:.4} Z{z:.4} A{a:.4} C{c:.4}")
}
fn lift(s: &Setup, [x, y, z, a, c]: Pose) -> String {
    let rad = a.to_radians();
    let (sa, ca) = rad.sin_cos();
    let (u, v) = c.to_radians().sin_cos();
    let (nx, ny, nz) = (sa * u, sa * v, ca);
    let mut t = if nz > 0.35 {
        ((6. - z) / nz).max(2.)
    } else {
        let bound = (s.width.hypot(s.depth) as f64) * 0.5 + 8.;
        let r_xy = x.hypot(y);
        ((bound - r_xy).max(4.) / sa.max(0.25)).min(85.)
    };
    if z + t * nz < 6. && nz > 0.05 {
        let tz = (6. - z) / nz;
        if (x + tz * nx).abs() < 120. && (y + tz * ny).abs() < 130. {
            t = tz;
        }
    }
    pose([x + t * nx, y + t * ny, z + t * nz, a, c])
}
enum Issue {
    Block(String),
    Alarm(usize, String),
    Air,
}
impl Trial<'_> {
    fn attempt(&mut self, path: &[Pose], rev: bool) -> Result<(), Issue> {
        self.tally.tried += 1;
        let pt = |i| path[if rev { path.len() - 1 - i } else { i }];
        let first_pose = pt(0);
        let last_pose = pt(path.len() - 1);
        let entry = lift(&self.setups[0], first_pose);
        let last = lift(&self.setups[0], last_pose);
        let mut part = format!("G0 {entry}\n");
        for i in 0..path.len() {
            let _ = write!(part, "G1 {}", pose(pt(i)));
            if i == 0 {
                if self.micro {
                    let _ = write!(part, " F{}", self.feed);
                } else {
                    part.push_str(" F650")
                }
            } else if i == 1 {
                let _ = write!(part, " F{}", self.feed);
            }
            part.push('\n');
        }
        let exit = if self.micro { self.feed } else { 1100 };
        let _ = writeln!(part, "G1 {last} F{exit}");
        // Reparse rounded NC including the link from the previous accepted
        // stroke. Prefix only restores controller state for the local test.
        let nc = format!("{}{}{}M30\n", self.prefix, self.prev, part);
        let skip = self.prefix.lines().count() + 1;
        let mut trial = self.stock.clone();
        for (k, (s, cut)) in self.setups.iter().zip(&mut trial).enumerate() {
            let prog = Program::parse(&nc, s).map_err(|e| Issue::Alarm(k, e))?;
            for m in prog.moves.iter().filter(|m| m.line > skip) {
                if k == 0 {
                    if let Some(name) = guard::collision(self.idx, m, &s.tools[m.tool], self.gap) {
                        return Err(Issue::Block(name.into()));
                    }
                }
                cut.execute(s, m, m.to).map_err(|e| Issue::Alarm(k, e))?;
            }
            if cut.removed - self.stock[k].removed < self.threshold {
                return Err(Issue::Air);
            }
        }
        self.stock = trial;
        self.prev = format!("G0 {last}\n");
        self.code += &part;
        self.tally.accepted += 1;
        self.tally.reversed += usize::from(rev);
        Ok(())
    }
    fn route(&mut self, path: &[Pose], depth: usize) {
        for rev in [false, true] {
            match self.attempt(path, rev) {
                Ok(()) => return,
                Err(Issue::Air) => {
                    self.tally.air += 1;
                    return;
                }
                Err(Issue::Block(msg)) => {
                    self.tally.blocked += 1;
                    self.tally.first_block.get_or_insert(msg);
                    break;
                }
                Err(Issue::Alarm(k, msg)) => {
                    self.tally.interlock += 1;
                    self.tally.fine_interlock += k;
                    self.tally.first_alarm.get_or_insert(msg);
                }
            }
        }
        if depth > 0 && path.len() >= 4 {
            let (l, r) = path.split_at(path.len() / 2);
            self.tally.split += 1;
            self.route(l, depth - 1);
            self.route(r, depth - 1);
        }
    }
}
pub(crate) fn plan(sim: &Simulation, target: &Target, input: &Value) -> Result<Value, String> {
    if target.facets.is_empty() || !sim.custom {
        return Err("需要三维设计和转序后的余料".into());
    }
    let setups = [sim.setup.clone(), audit::finer(&sim.setup)?];
    let fine = Stock::decode(
        &setups[1],
        input["fine_blank"].as_str().ok_or("缺少细网格余料")?,
    )?;
    let seed = [sim.blank().clone(), fine];
    let opts: Vec<Candidate> =
        serde_json::from_value(input["options"].clone()).map_err(|_| "刀路格式无效")?;
    let feed = input["feed"].as_u64().unwrap_or(120);
    let threshold = input["min_mm3"].as_f64().unwrap_or(0.002);
    let depth = input["split"].as_u64().unwrap_or(2);
    if opts.is_empty()
        || opts.len() > 16
        || depth > 4
        || !(1..=2400).contains(&feed)
        || !(0.000001..=100.).contains(&threshold)
        || opts
            .iter()
            .flat_map(|o| &o.paths)
            .map(Vec::len)
            .sum::<usize>()
            > 240000
    {
        return Err("候选规模、进给或去料门槛超限".into());
    }
    let idx = BallIndex::build(&target.facets);
    let mut best = 0.;
    let mut selected = None;
    let mut output = String::new();
    let mut stats = vec![];
    for opt in opts {
        let id = opt.tool;
        let t = sim
            .setup
            .tools
            .iter()
            .find(|t| {
                t.id == id && (t.profile == crate::program::Profile::Standard || t.is_micro())
            })
            .ok_or("应使用已安装的球刀或平底刀")?;
        let prefix = format!("(HUB REST T{id})\nG90 G21 G17\nT{id} M6\nM3 S10500\nM8\n");
        let gap = match input.get("reserve_mm") {
            None => GAP,
            Some(v) if t.is_micro() => v
                .as_f64()
                .filter(|x| (GAP..=0.02).contains(x))
                .ok_or("微刀预留间隙无效")?,
            _ => return Err("预留间隙仅允许微刀追加".into()),
        };
        let mut trial = Trial {
            gap,
            idx: &idx,
            setups: &setups,
            stock: seed.clone(),
            micro: t.is_micro(),
            feed: feed as u32,
            threshold,
            code: format!("{prefix}{HOME}"),
            prefix,
            prev: HOME.into(),
            tally: Tally::default(),
        };
        let count = opt.paths.len();
        let max_a = if sim.setup.drive.full_tilt { 90. } else { 40. };
        for path in opt.paths {
            if path.is_empty()
                || path.len() > 8192
                || path.iter().any(|p| {
                    p.iter().any(|v| !v.is_finite() || v.abs() > 1500.)
                        || p[3].abs() > max_a
                        || p[2] > 3.
                })
            {
                return Err("无效的候选刀位".into());
            }
            trial.route(&path, depth as usize);
        }
        let mut gain = [0.; 2];
        let mut seconds = 0.;
        let mut segments = 0;
        let mut sweep = Value::Null;
        let mut reject = None;
        let mut code = trial.code + END;
        let mut flex = [0.; 2];
        let mut raw_flex = [0.; 2];
        let mut adjustments = 0;
        let mut minimum = feed as f64;
        // Reserve most of the setback for the loaded, fine-window guard.
        // Preview remains provisional until the independent whole-stock audit.
        let limit = if t.is_micro() { 1.15 } else { 48. };
        if trial.tally.accepted > 0 {
            // Each retiming only decreases feeds and preserves the
            // controller poses. Re-evaluate both grids after the last edit.
            for pass in 0..=1 {
                let before = adjustments;
                for k in 0..2 {
                    let mut check =
                        Simulation::with_stock(setups[k].clone(), &code, Some(seed[k].clone()))?;
                    if let Some(a) = check.seek(f64::MAX).alarm {
                        reject = Some(format!("完整复算第 {} 行报警", a.line));
                        break;
                    }
                    gain[k] = check.stock.removed - seed[k].removed;
                    if (check.stock.removed - trial.stock[k].removed).abs() > 1e-6 {
                        reject = Some("转序体积不一致".into());
                        break;
                    }
                    flex[k] = check.cutting_summary()["flex_um"]
                        .as_f64()
                        .ok_or("无法复核挠度")?;
                    if pass == 0 {
                        raw_flex[k] = flex[k];
                        let guard = guard::audit(&check, target, 1, gap)?;
                        if k == 0 {
                            sweep = guard.clone()
                        }
                        if guard["passed"] != true {
                            reject = Some("连续扫掠未通过".to_string());
                            break;
                        }
                    }
                    if k == 0 {
                        seconds = check.program.total;
                        segments = check.program.moves.len();
                    }
                    if flex[k] > limit {
                        if pass > 0 {
                            reject = Some("双网格挠度复核未通过".into());
                            break;
                        }
                        match crate::feed::preview(&check, &code, &json!({"limit_um":limit})) {
                            Ok(p) => {
                                adjustments += p["changed"].as_u64().unwrap_or_default();
                                minimum =
                                    minimum.min(p["min_feed"].as_f64().ok_or("缺少限速结果")?);
                                code = p["code"].as_str().ok_or("缺少限速程序")?.into();
                            }
                            Err(e) => {
                                reject = Some(e);
                                break;
                            }
                        }
                    }
                }
                if reject.is_some() || adjustments == before {
                    break;
                }
            }
        }
        // Rank by predicted material actually removed on BOTH grids. With
        // equal coverage prefer the shorter complete cycle, including ATC.
        let value = if reject.is_none() {
            gain[0].min(gain[1])
        } else {
            0.
        };
        if value > best
            || (value > 0. && value == best && seconds < selected.map_or(f64::INFINITY, |(_, s)| s))
        {
            best = value;
            selected = Some((id, seconds));
            output = code;
        }
        stats.push(json!({"tool":id,"diameter":t.diameter,"flute":t.flute,"paths":count,"tally":trial.tally,
            "ball":t.ball,"flex_um":flex,"initial_um":raw_flex,"adjustments":adjustments,"min_feed":minimum,"removed":gain,"seconds":seconds,"segments":segments,"sweep":sweep,"reject":reject}));
    }
    Ok(json!({"selected":selected.map(|(id,_)|id),"code":output,"options":stats}))
}

/// Recheck the actual interpolated moves. Historical candidate volumes are
/// shown only with the matching CAD, original blank, tool table and NC.
pub(crate) fn evidence(sim: &Simulation, src: &str, target: &Target, stl: &[u8]) -> Option<Value> {
    if !src.contains("(HUB REST T") || sim.blocked.is_some() || sim.next != sim.program.moves.len()
    {
        return None;
    }
    let first = src.lines().position(|l| l.starts_with("(HUB REST T"))? + 1;
    let sweep = guard::audit(sim, target, first, GAP)
        .unwrap_or_else(|error| json!({"passed":false,"error":error}));
    let mut volume = 0.;
    let mut joint = 0.;
    let mut cutting = 0;
    let mut biggest = 0.;
    let mut peak = Value::Null;
    for (m, v) in sim
        .program
        .moves
        .iter()
        .zip(sim.volumes.windows(2))
        .filter(|(m, _)| m.line >= first)
    {
        let gain = v[1] - v[0];
        volume += gain;
        if gain > 1e-9
            && (1..=3).contains(&m.kind)
            && m.rpm > 0.
            && m.from.pos != m.to.pos
            && m.from.a != m.to.a
            && m.from.c != m.to.c
            && (m.from.axis() - m.to.axis()).length_squared() > 1e-12
        {
            cutting += 1;
            joint += gain;
            if gain > biggest {
                biggest = gain;
                peak = json!({"line":m.line,"start":m.start,"end":m.end,"mm3":gain});
            }
        }
    }
    let mut result = json!({"sweep":sweep,"from_line":first,"removed":volume,"joint_removed":joint,"joint_cuts":cutting,"peak":peak});
    if !sim.custom
        && crate::workpieces::PARTS
            .iter()
            .any(|p| p.key == "impeller" && p.surface == stl)
    {
        let mut cache: Value =
            serde_json::from_str(include_str!("../../cad/advanced/process522/selection.json"))
                .ok()?;
        let reference: Setup = serde_json::from_value(cache["setup"].take()).ok()?;
        if cache["program"].as_u64() == Some(crate::workpieces::signature(src))
            && serde_json::to_value(reference).ok() == serde_json::to_value(&sim.setup).ok()
        {
            result["stages"] = cache["stages"].take();
        }
    }
    Some(result)
}
