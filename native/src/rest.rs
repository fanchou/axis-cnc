//! Indexed rest milling. A design surface can constrain cutter location, but
//! only uncut stock intervals activate a pass. Preview never edits the job.
use crate::{
    audit,
    cam::Target,
    contact,
    program::{
        Point, Profile, Program, Setup, Tool, MAX_PROGRAM_BYTES, MAX_PROGRAM_LINES,
        MAX_PROGRAM_MOVES,
    },
    sim::Simulation,
    solid,
    stock::Stock,
    sweep::Span,
};
use glam::{dvec3, DMat3, DVec3, Vec2};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fmt::Write;

#[derive(Deserialize)]
struct Settings {
    diameter: f32,
    flute: f32,
    length: f32,
    holder: f32,
    step: f64,
    depth: f64,
    feed: f64,
    rpm: f64,
    angle: f32,
    c: f32,
    #[serde(default)]
    flow: Option<crate::guide::Guide>,
}

impl Settings {
    fn tool(&self, setup: &mut Setup) -> Result<u32, String> {
        if !(1.0..=16.).contains(&self.diameter)
            || self.diameter < 4. * setup.pitch
            || !(0.08..=self.diameter as f64 * 0.5).contains(&self.step)
            || !(0.05..=self.diameter as f64 * 0.5).contains(&self.depth)
            || !(1.0..=30000.).contains(&self.feed)
            || !(1.0..=40000.).contains(&self.rpm)
            || !(-35.0..=35.).contains(&self.angle)
            || !(-360.0..=360.).contains(&self.c)
        {
            return Err(
                "请检查球刀、行距、分层、转速、进给与分度角。行距和分层上限为球刀半径，摆角限 ±35°"
                    .into(),
            );
        }
        if let Some(t) = setup.tools.iter().find(|t| {
            t.ball
                && t.diameter == self.diameter
                && t.flute == self.flute
                && t.length == self.length
                && t.holder == self.holder
        }) {
            return Ok(t.id);
        }
        let id = (1..=9999)
            .find(|&id| setup.tools.iter().all(|t| t.id != id))
            .ok_or("没有可用刀号")?;
        setup.tools.push(Tool {
            id,
            diameter: self.diameter,
            flute: self.flute,
            length: self.length,
            holder: self.holder,
            ball: true,
            profile: Profile::Standard,
            angle: 0.,
            tip: 0.,
            corner: 0.,
            shank: 0.,
            taper: 0.,
            teeth: 2,
        });
        setup.validate()?;
        Ok(id)
    }
}

// X runs across rows, Y is the feed axis. Rotation is about the current
// work datum, so translation by fixture height must not enter the NC.
struct Raster {
    axes: DMat3,
    radius: f64,
    rows: Vec<f64>,
    first: f64,
    step: f64,
    samples: Vec<Vec<(f32, f32)>>,
}
impl Raster {
    fn new(target: &Target, opts: &Settings) -> Result<Self, String> {
        let axis = Point {
            a: opts.angle,
            c: opts.c,
            ..Point::default()
        }
        .axis()
        .as_dvec3()
        .normalize();
        let (sin, cos) = (opts.c as f64).to_radians().sin_cos();
        let y = axis.cross(dvec3(cos, -sin, 0.)).normalize();
        let axes = DMat3::from_cols(y.cross(axis), y, axis);
        let inverse = axes.transpose();
        let triangles = target
            .facets
            .iter()
            .map(|tri| tri.map(|p| (inverse * p.as_dvec3()).as_vec3()))
            .collect::<Vec<_>>();
        let (lo, hi) = triangles.iter().flatten().fold(
            (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
            |(l, h), &p| (l.min(p.as_dvec3()), h.max(p.as_dvec3())),
        );
        let radius = opts.diameter as f64 * 0.5;
        let step = opts.step.min(0.36);
        let nx = ((hi.x - lo.x + 2. * radius) / opts.step).ceil() as usize + 1;
        let ny = ((hi.y - lo.y + 2. * radius) / step).ceil() as usize + 1;
        if nx * ny > 1_800_000 {
            return Err("补切候选点过多，请增大行距".into());
        }
        let rows = (0..nx)
            .map(|j| lo.x - radius + opts.step * j as f64)
            .collect::<Vec<_>>();
        let first = lo.y - radius;
        let mut samples = vec![vec![(f32::NEG_INFINITY, f32::NEG_INFINITY); ny]; nx];
        // Protect the whole interpolated segment, not just its endpoints.
        contact::protect_lines(
            &triangles,
            &rows,
            first,
            step,
            &mut samples,
            opts.diameter * 0.5,
            0.002,
        )?;
        Ok(Self {
            axes,
            radius,
            rows,
            first,
            step,
            samples,
        })
    }

    /// Project an entire vertical stock interval, including its interior
    /// extremum. For a fixed raster X the sphere becomes a disk in YZ.
    /// The highest contacting centre maximises z*cos(A)+sqrt(r²-y(z)²).
    fn project(&mut self, gaps: Vec<(Vec2, Span)>) -> Result<(), String> {
        let (s, c) = (-self.axes.y_axis.z, self.axes.z_axis.z);
        let mut work = 0u64;
        for (xy, span) in gaps {
            let p = self.axes.transpose() * xy.as_dvec2().extend(0.);
            let (z0, z1) = (span.lo as f64, span.hi as f64);
            let begin = self.rows.partition_point(|x| *x < p.x - self.radius);
            let end = self.rows.partition_point(|x| *x <= p.x + self.radius);
            let (a, b) = (p.y - s * z0, p.y - s * z1);
            for j in begin..end {
                let rr = (self.radius.powi(2) - (p.x - self.rows[j]).powi(2)).max(0.);
                let r = rr.sqrt();
                let row = &mut self.samples[j];
                let left = ((a.min(b) - r - self.first) / self.step).ceil().max(0.) as usize;
                let right = (((a.max(b) + r - self.first) / self.step).floor() as isize + 1)
                    .clamp(0, row.len() as isize) as usize;
                if left >= right {
                    continue;
                }
                work += (right - left) as u64;
                if work > 210_000_000 {
                    return Err("余料投影规模过大，请改用较小球刀或增大行距".into());
                }
                for (i, (bound, raw)) in row.iter_mut().enumerate().take(right).skip(left) {
                    if !bound.is_finite() {
                        continue;
                    }
                    let d = self.first + i as f64 * self.step - p.y;
                    let z = if s.abs() < 1e-10 {
                        z1
                    } else {
                        ((s.signum() * c * r - d) / s).clamp(z0, z1)
                    };
                    let sq = rr - (d + s * z).powi(2);
                    if sq >= 0. {
                        *raw = raw.max((p.z + c * z + sq.sqrt() - self.radius) as f32);
                    }
                }
            }
        }
        Ok(())
    }
    fn point(&self, j: usize, i: usize, height: f64) -> DVec3 {
        self.axes * dvec3(self.rows[j], self.first + i as f64 * self.step, height)
    }
}

// A stroke always enters and leaves along the indexed spindle axis.
// Each deeper pass is preceded by the corresponding shallower cuts.
struct Stroke {
    row: usize,
    first: usize,
    last: usize,
    score: f64,
    layers: usize,
    peak: f64,
}
impl Raster {
    fn strokes(&mut self, stock: &Stock, opts: &Settings) -> Vec<Stroke> {
        let mut strokes = Vec::new();
        let min_cut = 0.014f32;
        let cap = opts.depth * 12.;
        let n = self.axes.z_axis;
        // Even the tilted ball must stay above the fixture. The full
        // holder and machine geometry are checked during the dry run.
        let floor = stock.floor as f64 + 0.025 + self.radius * (1. - n.z);
        for j in 0..self.samples.len() {
            let count = self.samples[j].len();
            for i in 0..count {
                let (limit, raw) = self.samples[j][i];
                if !raw.is_finite() || !limit.is_finite() {
                    continue;
                }
                let z = self.point(j, i, limit as f64).z;
                if z < floor {
                    self.samples[j][i].1 = f32::NEG_INFINITY;
                }
            }
            let row = &self.samples[j];
            let height = |i: usize| row[i].1 - row[i].0;
            let active = |i: usize| height(i) > min_cut && height(i) as f64 <= cap;
            let mut i = 0;
            while i < count {
                if !active(i) {
                    i += 1;
                    continue;
                }
                let start = i;
                let mut peak = height(i);
                let mut score = peak as f64;
                while i + 1 < count
                    && active(i + 1)
                    && (row[i + 1].0 - row[i].0).abs() <= (3.0 * self.step) as f32
                {
                    i += 1;
                    peak = peak.max(height(i));
                    score += height(i) as f64;
                }
                let layers = (peak as f64 / opts.depth).ceil() as usize;
                if score >= 0.045 {
                    strokes.push(Stroke {
                        row: j,
                        first: start,
                        last: i,
                        layers,
                        peak: peak as f64,
                        score,
                    });
                }
                i += 1;
            }
        }
        strokes
    }
    fn guided(
        &self,
        stroke: &Stroke,
        opts: &Settings,
        index: &crate::ball_cam::BallIndex,
        code: &mut String,
    ) -> Option<usize> {
        use crate::guide::Angles;
        let guide = opts.flow?;
        let j = stroke.row;
        let dir = if j.is_multiple_of(2) { 1. } else { -1. };
        let n = stroke.last - stroke.first + 1;
        if n < 2 {
            return None;
        }
        let mut path = Vec::with_capacity(n);
        for k in 0..n {
            let i = if dir > 0. {
                stroke.first + k
            } else {
                stroke.last - k
            };
            let z = self.samples[j][i].0 as f64;
            let at = |x: usize, y: usize| {
                self.samples
                    .get(x)
                    .and_then(|r| r.get(y))
                    .map(|p| p.0 as f64)
                    .filter(|h| h.is_finite())
                    .unwrap_or(z)
            };
            let gx = (at(j + 1, i) - at(j.wrapping_sub(1), i)) / (2. * opts.step);
            let gy = (at(j, i + 1) - at(j, i.wrapping_sub(1))) / (2. * self.step);
            let normal = self.axes * dvec3(-gx, -gy, 1.).normalize();
            let center = self.point(j, i, z + self.radius + 0.0005);
            path.push((center, guide.direction(normal, self.axes.y_axis * dir)));
        }
        let base = Angles {
            a: opts.angle as f64,
            c: opts.c as f64,
        };
        let angles = guide.follow(index, &path, base, self.radius, false)?;
        let mut count = 0;
        let mut line = |g: &str, i: usize, z: bool, feed: f64| {
            let q = angles[i];
            let axis = q.axis();
            let mut p = path[i].0 - axis * self.radius;
            if z {
                p += axis * ((5. - p.z) / axis.z);
            }
            write!(
                code,
                "{g} X{:.6} Y{:.6} Z{:.6} A{:.5} C{:.5}",
                p.x, p.y, p.z, q.a, q.c
            )
            .unwrap();
            if feed > 0. {
                write!(code, " F{feed:.2}").unwrap();
            }
            code.push('\n');
            count += 1;
        };
        line("G0", 0, true, 0.);
        for i in 0..n {
            line(
                "G1",
                i,
                false,
                if i == 0 {
                    opts.feed * 0.22
                } else if i == 1 {
                    opts.feed
                } else {
                    0.
                },
            );
        }
        line("G1", n - 1, true, (opts.feed * 3.).min(1800.));
        writeln!(code, "G0 A{:.5} C{:.5}", base.a, base.c).unwrap();
        Some(count + 1)
    }
    fn emit(
        &self,
        stroke: &Stroke,
        opts: &Settings,
        code: &mut String,
        index: Option<&crate::ball_cam::BallIndex>,
    ) -> usize {
        let n = self.axes.z_axis;
        let mut lines = 0;
        let j = stroke.row;
        let row = &self.samples[j];
        let retract = |p: DVec3| p + n * ((4. - p.z) / n.z);
        for level in (0..stroke.layers).rev() {
            if level == 0 {
                if let Some(count) = index.and_then(|idx| self.guided(stroke, opts, idx, code)) {
                    lines += count;
                    continue;
                }
            }
            let mut line = |g: &str, p: DVec3, f: f64| {
                write!(code, "{g} X{:.6} Y{:.6} Z{:.6}", p.x, p.y, p.z).unwrap();
                if f > 0. {
                    write!(code, " F{f:.2}").unwrap();
                }
                code.push('\n');
                lines += 1;
            };
            // Reserve part of the stepdown on intermediate layers for
            // simplifying the roughing strokes. The finishing envelope and
            // its chord tolerance are independent of this reserve.
            let separation = stroke.peak / stroke.layers as f64;
            let lift = level as f64 * separation;
            let room = if level > 0 {
                0.5 * (opts.depth - separation).max(0.)
            } else {
                0.
            };
            let at = |i: usize| self.point(j, i, row[i].0 as f64 + lift + room + 0.0005);
            let cutting = |&i: &usize| (row[i].1 - row[i].0) as f64 > lift;
            let range = stroke.first..=stroke.last;
            let Some(left) = range.clone().find(cutting) else {
                continue;
            };
            let right = range.rev().find(cutting).unwrap();
            let (start, end) = if j.is_multiple_of(2) {
                (left, right)
            } else {
                (right, left)
            };
            let entry = at(start);
            line("G0", retract(entry), 0.);
            // A coarse dexel can miss a thin lip near the approach axis.
            // Keep all descents into the blank under feed, including the
            // approach above the predicted first material contact.
            let approach = entry + n * ((row[start].1 - row[start].0) as f64 - lift + 1.2);
            if approach.z < 3.5 {
                line("G1", approach, opts.feed);
            }
            line("G1", entry, opts.feed * 0.22);
            // Compress straight runs with a slope interval. A replacement
            // chord stays above every intervening triangle bound, including
            // on the descending side of a convex crest.
            let idx = |k| if start < end { start + k } else { start - k };
            let mut k = 0;
            while k < right - left {
                let origin = row[idx(k)].0 as f64;
                let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
                let mut stop = k + 1;
                for next in k + 1..=right - left {
                    let d = (next - k) as f64;
                    let dz = row[idx(next)].0 as f64 - origin;
                    if (low..=high).contains(&(dz / d)) {
                        stop = next;
                    }
                    low = low.max((dz - 0.0004 - room) / d);
                    high = high.min((dz + 0.003 + room) / d);
                    // A later chord can fit even if this endpoint cannot.
                    if low > high {
                        break;
                    }
                }
                line("G1", at(idx(stop)), if k == 0 { opts.feed } else { 0. });
                k = stop;
            }
            line("G1", retract(at(end)), (opts.feed * 3.).min(1800.));
        }
        lines
    }
}
fn supported(stock: &Stock, setup: &Setup) -> Result<(), String> {
    let status = audit::support(stock, setup);
    if status["bodies"] != 1 || status["unsupported"] != 0 || status["loose"] != 0 {
        return Err("工件分离或装夹不足，无法补切".into());
    }
    Ok(())
}

fn prefix<'a>(sim: &Simulation, code: &'a str) -> Result<&'a str, String> {
    let text = code.trim_end();
    let (before, last) = text
        .rsplit_once('\n')
        .ok_or("请将 M30 或 M2 单独放在程序末行")?;
    if !(last.trim().eq_ignore_ascii_case("M30") || last.trim().eq_ignore_ascii_case("M2"))
        || sim.program.end_line != text.lines().count()
        || !sim.program.ended
    {
        return Err("请将 M30 或 M2 单独放在程序末行，检查是否提前结束".into());
    }
    let home = sim.program.moves.last().ok_or("请先加载加工程序")?.to;
    if home.pos.z < 3. || home.a.abs() > 0.001 {
        return Err("请先沿刀轴退刀并在程序结束前返回 A0 和 Z≥3 mm".into());
    }
    Ok(&text[..before.len() + 1])
}

fn trial(
    stock: &Stock,
    s: &Setup,
    program: &Program,
    first: usize,
    last: usize,
) -> Result<Stock, String> {
    let a = program.moves.partition_point(|m| m.line < first);
    let b = program.moves.partition_point(|m| m.line < last);
    let mut result = stock.clone();
    for m in program.moves.range(a..b) {
        result.execute(s, m, m.to)?;
    }
    Ok(result)
}

fn checked_end<'a>(
    stock: &Stock,
    blank: &Stock,
    s: &Setup,
    target: &Target,
    tail: impl Iterator<Item = &'a crate::program::Motion>,
    before: &Value,
) -> Result<Value, String> {
    let mut result = stock.clone();
    for m in tail {
        result.execute(s, m, m.to).map_err(|e| {
            format!(
                "补切预演第 {} 行中止，{}。请调整刀具伸出或分度角",
                m.line, e
            )
        })?;
    }
    supported(&result, s)?;
    let after = solid::report(target, &result, blank, &s.tolerance);
    if after["available"] != true
        || after["deep"] != 0
        || after["missing_mm3"].as_f64().unwrap_or(f64::INFINITY)
            > before["missing_mm3"].as_f64().unwrap() + 1e-6
    {
        return Err(format!(
            "补切预演发现新增缺料，未更改原程序。缺料体积 {} → {} mm³，超差 {} 列，位置 {}",
            before["missing_mm3"], after["missing_mm3"], after["deep"], after["over_at"]
        ));
    }
    Ok(after)
}

struct Fine {
    setup: Setup,
    program: Program,
    first: usize,
    blank: Stock,
    target: Target,
    initial: Stock,
    stock: Stock,
    before: Value,
}

impl Fine {
    fn new(setup: &Setup, stl: &[u8], source: &str, code: &str) -> Result<Self, String> {
        let setup = audit::finer(setup)?;
        let mut run = Simulation::refined(setup.clone(), source, None)?;
        if let Some(a) = run.seek(f64::MAX).alarm {
            return Err(format!("原程序加密复算第 {} 行干涉，{}", a.line, a.reason));
        }
        let first = run.program.moves.len();
        let target = Target::read(stl, &setup, &run.stock)?;
        let before = solid::inspect(&target, &run);
        if before["available"] != true || before["deep"] != 0 {
            return Err("原程序加密后存在缺料超差或目标网格无效".into());
        }
        supported(&run.stock, &setup)?;
        let blank = run.blank().clone();
        let initial = run.stock.clone();
        drop(run);
        let program = Program::refined(code, &setup)?;
        Ok(Self {
            setup,
            first,
            blank,
            stock: initial.clone(),
            initial,
            target,
            before,
            program,
        })
    }
    fn finish(self, code: &str, reparse: bool) -> Result<Value, String> {
        let program = if reparse {
            drop(self.program);
            Program::refined(code, &self.setup)?
        } else {
            self.program
        };
        let after = checked_end(
            &self.initial,
            &self.blank,
            &self.setup,
            &self.target,
            program.moves.range(self.first..program.moves.len()),
            &self.before,
        )
        .map_err(|e| format!("加密网格 · {e}"))?;
        Ok(
            json!({"pitch":self.setup.pitch,"before":self.before,"after":after,"segments":program.moves.len()}),
        )
    }
}

pub(crate) fn preview(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    source: &str,
    input: &Value,
) -> Result<Value, String> {
    preview_with_stock(sim, target, stl, source, input, None)
}

fn preview_with_stock(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    source: &str,
    input: &Value,
    refined: Option<(&Simulation, &Target, &Value)>,
) -> Result<Value, String> {
    let mut opts: Settings = serde_json::from_value(input.clone()).map_err(|_| "补切参数不完整")?;
    if let Some(flow) = opts.flow {
        opts.step = flow.step(opts.diameter as f64 * 0.5, opts.step)?;
        if flow.max_tilt < (opts.angle as f64).abs() {
            return Err("最大摆角不能小于初始 A 角".into());
        }
    }
    let mut setup = sim.setup.clone();
    let tool = opts.tool(&mut setup)?;
    let base = prefix(sim, source)?;
    // A caller may have moved the timeline after opening the report.
    // Do not seek or detach checkpoints in the user's running simulation.
    let mut replay;
    let current = if sim.next == sim.program.moves.len() {
        sim
    } else {
        replay = Simulation::with_stock(
            sim.setup.clone(),
            source,
            sim.custom.then(|| sim.blank().clone()),
        )?;
        if let Some(a) = replay.seek(f64::MAX).alarm {
            return Err(format!(
                "原程序第 {} 行干涉，已取消补切：{}",
                a.line, a.reason
            ));
        }
        &replay
    };
    let before = solid::inspect(target, current);
    if before["available"] != true {
        return Err("需要封闭三维目标，请检查模型和装夹".into());
    }
    if before["deep"] != 0 {
        return Err("原程序缺料超差，请先检查过切位置".into());
    }
    if before["high"] == 0 {
        return Err("当前网格没有超差余料，无需补切".into());
    }
    supported(&current.stock, &setup)?;
    let gaps = solid::excess(target, &current.stock)?;
    let mut raster = Raster::new(target, &opts)?;
    raster.project(gaps)?;
    let mut runs = raster.strokes(&current.stock, &opts);
    let candidates = runs.len();
    // Fit whole depth sequences into the remaining controller budget.
    // Prefer the highest projected engagement per line on very large jobs.
    let mut space = (MAX_PROGRAM_LINES.saturating_sub(sim.program.end_line + 30))
        .min(MAX_PROGRAM_BYTES.saturating_sub(base.len() + 2_000) / 57)
        .min(MAX_PROGRAM_MOVES.saturating_sub(sim.program.moves.len() + 10_000) / 2);
    if space < 10 {
        return Err("剩余程序容量不足，请分段加工".into());
    }
    let cost =
        |s: &Stroke| (s.layers * (s.last - s.first + 5)) * if opts.flow.is_some() { 3 } else { 1 };
    runs.sort_by(|a, b| (b.score / cost(b) as f64).total_cmp(&(a.score / cost(a) as f64)));
    runs.retain(|s| {
        if cost(s) > space {
            return false;
        }
        space -= cost(s);
        true
    });
    runs.sort_by_key(|s| {
        (
            s.row,
            if s.row.is_multiple_of(2) {
                s.first
            } else {
                usize::MAX - s.last
            },
        )
    });
    if runs.is_empty() {
        return Err("该刀具与角度没有可达的超差余料，请改变分度、行距或球刀直径".into());
    }
    let mut code = base.to_owned();
    writeln!(code,"(AXIS REST BALL T{tool})\nG90 G21 G17 G94 G80\nM9 M5\nG0 Z25\nG0 X0 Y0\nG0 C0\nT{tool} M6\nG0 Z8\nG0 C{}\nG0 A{}\nM3 S{:.1}\nM8",opts.c,opts.angle,opts.rpm).unwrap();
    let index = opts
        .flow
        .map(|_| crate::ball_cam::BallIndex::build(&target.facets));
    if index.is_some() {
        code.push_str("(AXIS SURFACE FOLLOW FINISH)\n");
    }
    let mut next_line = code.lines().count() + 1;
    let mut boundaries = vec![(next_line, code.len())];
    for stroke in &runs {
        next_line += raster.emit(stroke, &opts, &mut code, index.as_ref());
        boundaries.push((next_line, code.len()));
    }
    code.push_str("G0 X0 Y0 Z8\nG0 A0\nG0 C0\nG0 Z25\nM9\nM5\nM30\n");
    let mut program = Program::parse(&code, &setup)?;
    // M5 above performs any ramp-down that the old M30 used to perform.
    // Start at the original terminal stock. Verify prefix poses and cutter
    // indices before reusing it, even if the new code changes lookahead.
    let old = &sim.program.moves;
    if program.moves.len() <= old.len()
        || old.iter().zip(&program.moves).any(|(m, t)| {
            m.kind != t.kind
                || m.to.pos != t.to.pos
                || m.to.a != t.to.a
                || m.to.c != t.to.c
                || m.tool != t.tool
                || m.rpm != t.rpm
        })
    {
        return Err("程序结束状态不兼容，原刀路保持不变".into());
    }
    let mut scratch = current.stock.clone();
    // Reuse the previous stage's independently replayed fine stock. Filter
    // each stroke on both lattices, then recheck the changed rapid links.
    let mut fine = if let Some((last, shape, status)) = refined {
        let mut tight = last.setup.clone();
        tight.tools.clone_from(&setup.tools);
        let parsed = Program::refined(&code, &tight)?;
        if parsed.moves.len() <= last.next {
            return Err("加密程序缺少增量刀段".into());
        }
        Some(Fine {
            setup: tight,
            program: parsed,
            first: last.next,
            blank: last.blank().clone(),
            target: shape.clone(),
            initial: last.stock.clone(),
            stock: last.stock.clone(),
            before: status.clone(),
        })
    } else if input["refine"] == true || opts.flow.is_some() {
        if sim.custom {
            return Err("自定义毛坯请重新导入加密网格，或取消双网格预演".into());
        }
        Some(Fine::new(
            &setup,
            stl.ok_or("加密复算需要原始 STL")?,
            source,
            &code,
        )?)
    } else {
        None
    };
    let mut filtered = code[..boundaries[0].1].to_owned();
    let mut blocked = 0usize;
    let mut light = 0usize;
    let mut reason = None;
    for pair in boundaries.windows(2) {
        let [(first, begin), (last, end)] = pair else {
            unreachable!()
        };
        let tentative = match trial(&scratch, &setup, &program, *first, *last) {
            Ok(next) => next,
            Err(problem) => {
                blocked += 1;
                reason.get_or_insert(problem);
                continue;
            }
        };
        if tentative.removed - scratch.removed < 0.003 {
            light += 1;
            continue;
        }
        if let Some(f) = &mut fine {
            match trial(&f.stock, &f.setup, &f.program, *first, *last) {
                Ok(next) => f.stock = next,
                Err(problem) => {
                    blocked += 1;
                    reason.get_or_insert_with(|| format!("加密网格 · {problem}"));
                    continue;
                }
            }
        }
        scratch = tentative;
        filtered.push_str(&code[*begin..*end]);
    }
    let kept = runs.len() - blocked - light;
    if kept == 0 {
        return Err(match reason {
            Some(r) => format!("补切路径均不可用，{r}。请调整刀长或分度角"),
            None => "该方向没有可进一步清理的余料".into(),
        });
    }
    if kept < runs.len() {
        filtered.push_str(&code[boundaries.last().unwrap().1..]);
        code = filtered;
        drop(program);
        program = Program::parse(&code, &setup)?;
    }
    // Filtering changes the rapid spans between independent strokes.
    // Run every link again from the unmodified terminal stock.
    drop(scratch);
    let extra = program.moves.range(old.len()..program.moves.len());
    let after = checked_end(
        &current.stock,
        current.blank(),
        &setup,
        target,
        program.moves.range(old.len()..program.moves.len()),
        &before,
    )?;
    let fine = fine
        .map(|f| f.finish(&code, kept < runs.len()))
        .transpose()?;
    let gain = before["residual_mm3"].as_f64().unwrap() - after["residual_mm3"].as_f64().unwrap();
    if gain < 0.001 {
        return Err("该方向没有可进一步清理的余料".into());
    }
    let flow=opts.flow.map(|g|{
        let mut counts=[0usize;3];
        for m in program.moves.range(old.len()..program.moves.len()).filter(|m| (1..=3).contains(&m.kind)&&m.from.pos!=m.to.pos) {
            let a=m.from.a!=m.to.a;let c=m.from.c!=m.to.c;
            counts[usize::from(a)+usize::from(c)]+=1;
        }
        json!({"step":opts.step,"scallop":g.scallop,"lead":g.lead,"lean":g.lean,"joint":counts[2],"single":counts[1],"fixed":counts[0]})
    });
    Ok(
        json!({"flow":flow,"tool":tool,"setup":setup,"code":code,"start":program.moves[old.len()].start,"seconds":program.total-sim.program.total,
        "before":before,"after":after,"gain":gain,"strokes":kept,"omitted":candidates-runs.len(),
        "blocked":blocked,"reason":reason,"light":light,"fine":fine,
        "segments":extra.len(),"cycles":program.changes.len()-sim.program.changes.len()}),
    )
}

// A continuation reuses only the fully executed prefix. Re-parse every
// proposed program: retract links, tool changes and rotary limits may change.
// The two pitches have different micro-segment counts and different stocks.
fn continuation(
    last: &Simulation,
    setup: Setup,
    nc: &str,
    fine: bool,
) -> Result<Simulation, String> {
    let mut next = if fine {
        Simulation::refined(setup, nc, None)?
    } else {
        Simulation::new(setup, nc)?
    };
    if last.next != last.program.moves.len()
        || next.program.moves.len() <= last.next
        || last
            .program
            .moves
            .iter()
            .zip(&next.program.moves)
            .any(|(a, b)| {
                a.kind != b.kind
                    || a.to.pos != b.to.pos
                    || a.to.a != b.to.a
                    || a.to.c != b.to.c
                    || a.tool != b.tool
                    || a.rpm != b.rpm
            })
    {
        return Err("补切改变了前序运动，已丢弃候选".into());
    }
    next.stock = last.stock.clone();
    next.next = last.next;
    next.volumes.clone_from(&last.volumes);
    if let Some(a) = next.seek(f64::MAX).alarm {
        return Err(format!("第 {} 行干涉，{}", a.line, a.reason));
    }
    supported(&next.stock, &next.setup)?;
    Ok(next)
}

fn metric(s: &Value, k: &str) -> f64 {
    s[k].as_f64().unwrap_or(f64::INFINITY)
}
fn no_shortage(s: &Value, base: &Value) -> bool {
    s["available"] == true
        && s["deep"] == 0
        && metric(s, "missing_mm3") <= metric(base, "missing_mm3") + 1e-6
}

/// Return evidence from the parsed program, including positioning moves.
/// Reuse the same end-of-program checks for routing as for indexed rest.
pub(crate) fn scope(sim: &Simulation, source: &str, input: &Value) -> Result<Value, String> {
    let end = prefix(sim, source)?.lines().count() + 1;
    let from = match input.get("from_line") {
        Some(n) => n.as_u64().ok_or("补切范围无效")? as usize,
        None => end,
    };
    if from == 0 || from > end {
        return Err("补切范围无效".into());
    }
    let moves = &sim.program.moves;
    let first = moves.partition_point(|m| m.line < from);
    let tail = moves.range(first..moves.len());
    let mut tools = std::collections::BTreeSet::new();
    let mut fixed = true;
    for m in tail {
        fixed &= [m.from, m.to].iter().all(|p| p.a == 0. && p.c == 0.);
        if (1..=3).contains(&m.kind) && m.from.pos != m.to.pos {
            tools.insert(sim.setup.tools[m.tool].id);
        }
    }
    let home = moves.last().ok_or("缺少退刀位置")?.to;
    Ok(
        json!({"end_line":end, "moves":moves.len()-first, "tools":tools, "fixed":fixed,
        "home":[home.pos.x,home.pos.y,home.pos.z,home.a,home.c]}),
    )
}

/// A policy may only select distinct indices of the existing native list.
/// Omitting the field preserves the original order and search budget.
fn restrict_directions(input: &Value, all: &[(f32, f32)]) -> Result<Vec<(f32, f32)>, String> {
    let Some(raw) = input.get("hl_directions") else {
        return Ok(all.to_vec());
    };
    let ids = raw.as_array().ok_or("补切方向列表无效")?;
    if ids.is_empty() || ids.len() > all.len() {
        return Err("补切方向数量无效".into());
    }
    let mut result = Vec::new();
    for id in ids {
        let i = id.as_u64().ok_or("补切方向索引无效")?;
        if i >= all.len() as u64 || result.contains(&all[i as usize]) {
            return Err("补切方向越界或重复".into());
        }
        result.push(all[i as usize]);
    }
    Ok(result)
}

/// Greedy stock-driven indexing. Each accepted orientation consumes the
/// previous candidate's real terminal intervals. No edits on the live job.
pub(crate) fn automatic(
    sim: &Simulation,
    target: &Target,
    stl: &[u8],
    source: &str,
    input: &Value,
) -> Result<Value, String> {
    let opts: Settings = serde_json::from_value(input.clone()).map_err(|_| "补切参数不完整")?;
    opts.tool(&mut sim.setup.clone())?;
    prefix(sim, source)?;
    if sim.custom {
        return Err("预制坯无法独立重建加密毛坯，请使用单方向预演".into());
    }
    let mut replay;
    let first = if sim.next == sim.program.moves.len() {
        sim
    } else {
        replay = Simulation::new(sim.setup.clone(), source)?;
        if let Some(a) = replay.seek(f64::MAX).alarm {
            return Err(format!("原程序第 {} 行干涉，{}", a.line, a.reason));
        }
        &replay
    };
    supported(&first.stock, &first.setup)?;
    let before = solid::inspect(target, first);
    if before["available"] != true || before["deep"] != 0 {
        return Err("原程序存在缺料超差或目标不可用".into());
    }
    if before["high"] == 0 {
        return Err("当前 Z 网格没有超差余料，侧向偏差请单独复核".into());
    }
    let side0 = crate::lateral::report(first, target, Some(stl))?;
    if side0["x"]["deep"] != 0 || side0["y"]["deep"] != 0 {
        return Err("原程序侧向缺料超差，禁止自动补切".into());
    }
    let fs = audit::finer(&first.setup)?;
    let mut fine = Simulation::refined(fs.clone(), source, None)?;
    if let Some(a) = fine.seek(f64::MAX).alarm {
        return Err(format!("原程序加密第 {} 行干涉，{}", a.line, a.reason));
    }
    let ft = Target::read(stl, &fs, &fine.stock)?;
    let fine_before = solid::inspect(&ft, &fine);
    if fine_before["available"] != true || fine_before["deep"] != 0 {
        return Err("原程序加密后缺料超差或目标无效".into());
    }
    supported(&fine.stock, &fine.setup)?;
    let mut fine_last = fine_before.clone();
    let mut staged: Option<Simulation> = None;
    let mut nc = source.to_owned();
    let tilt = if opts.angle.abs() < 0.01 {
        25.
    } else {
        opts.angle
    };
    let c = opts.c;
    let wrap = |v: f32| (v + 180.).rem_euclid(360.) - 180.;
    let mut directions = vec![
        (tilt, wrap(c)),
        (tilt, wrap(c + 180.)),
        (tilt, wrap(c + 90.)),
        (tilt, wrap(c - 90.)),
    ];
    directions.insert(if opts.angle.abs() < 0.01 { 0 } else { 2 }, (0., wrap(c)));
    directions.push((0., wrap(c + 90.)));
    let mut stages = Vec::new();
    let mut trials = Vec::new();
    let mut total = json!({"strokes":0,"omitted":0,"light":0,"blocked":0});
    let mut last = before.clone();
    let mut tool = Value::Null;
    let mut reason = Value::Null;
    for (angle, turn) in restrict_directions(input, &directions)? {
        let current = staged.as_ref().unwrap_or(first);
        let mut option = input.clone();
        option["angle"] = json!(angle);
        option["c"] = json!(turn);
        option["refine"] = json!(false);
        let mut trial = json!({"a":angle,"c":turn});
        let attempt = || -> Result<_, String> {
            let mut p = preview_with_stock(
                current,
                target,
                Some(stl),
                &nc,
                &option,
                Some((&fine, &ft, &fine_last)),
            )?;
            let setup: Setup =
                serde_json::from_value(p["setup"].take()).map_err(|_| "刀具设置无效")?;
            let Value::String(code) = p["code"].take() else {
                return Err("补切程序为空".into());
            };
            let mut new_fs = fs.clone();
            new_fs.tools.clone_from(&setup.tools);
            let f = continuation(&fine, new_fs, &code, true)?;
            let after = solid::inspect(&ft, &f);
            if after != p["fine"]["after"] {
                return Err("加密重放与候选不一致".into());
            }
            if !no_shortage(&after, &fine_last) {
                return Err("加密后新增缺料".into());
            }
            if metric(&fine_last, "residual_mm3") - metric(&after, "residual_mm3") < 0.001 {
                return Err("加密复算没有确认有效去料".into());
            }
            let next = continuation(current, setup, &code, false)?;
            if (next.stock.removed - current.stock.removed - metric(&p, "gain")).abs() > 0.0001 {
                return Err("重放去料与候选不一致".into());
            }
            Ok((p, code, next, f, after))
        };
        match attempt() {
            Err(e) => {
                trial["reason"] = json!(e);
            }
            Ok((p, code, next, f, after)) => {
                trial["gain"] = p["gain"].clone();
                stages.push(json!({"a":angle,"c":turn,"before":last["residual_mm3"],"after":p["after"]["residual_mm3"],
                    "fine_before":fine_last["residual_mm3"],"fine_after":after["residual_mm3"],
                    "gain":p["gain"],"seconds":p["seconds"],"strokes":p["strokes"]}));
                for k in ["strokes", "omitted", "light", "blocked"] {
                    total[k] = json!(total[k].as_u64().unwrap() + p[k].as_u64().unwrap());
                }
                if reason.is_null() {
                    reason = p["reason"].clone();
                }
                tool = p["tool"].clone();
                nc = code;
                last = p["after"].clone();
                fine_last = after;
                staged = Some(next);
                fine = f;
            }
        }
        trials.push(trial);
        if last["high"] == 0 {
            break;
        }
    }
    let Some(candidate) = staged else {
        let mut messages = Vec::new();
        for t in &trials {
            if let Some(reason) = t["reason"].as_str() {
                if !messages.contains(&reason) {
                    messages.push(reason);
                }
            }
        }
        return Err(format!(
            "{} 个方向均未通过预演。{}",
            trials.len(),
            messages.join("。")
        ));
    };
    // Final independent X/Y sweeps share no previous Z columns. Only compare
    // missing volume on identical lattices, never across differing samples.
    let sides = crate::lateral::report(&candidate, target, Some(stl))?;
    for k in ["x", "y"] {
        if !no_shortage(&sides[k], &side0[k]) || sides[k]["refined"]["deep"] != 0 {
            return Err(format!("{} 向复算新增缺料，未更改程序", k.to_uppercase()));
        }
    }
    let local = crate::adaptive::report(&candidate, target, Some(stl))?;
    if local["deep"] != 0 {
        return Err("局部加密检出缺料超差，未更改程序".into());
    }
    let proc = candidate.cutting_summary();
    let fine_proc = fine.cutting_summary();
    if metric(&proc, "ratio") > 1. || metric(&fine_proc, "ratio") > 1. {
        return Err("预演负载超过设定能力，未更改程序".into());
    }
    let pos = first.program.moves.len();
    let extra = candidate
        .program
        .moves
        .range(pos..candidate.program.moves.len());
    let gain = metric(&before, "residual_mm3") - metric(&last, "residual_mm3");
    let mut answer = json!({"tool":tool,"setup":candidate.setup,"start":candidate.program.moves[pos].start,
        "seconds":candidate.program.total-first.program.total,"before":before,"after":last,"gain":gain,
        "reason":reason,"stages":stages,"trials":trials,"segments":extra.len(),"cycles":candidate.program.changes.len()-first.program.changes.len(),
        "fine":{"pitch":fs.pitch,"before":fine_before,"after":fine_last,"segments":fine.program.moves.len()},
        "checks":{"lateral":sides,"adaptive":local,"process":proc,"fine_peak":fine_proc["ratio"],
            "support":audit::support(&candidate.stock,&candidate.setup),"normal":crate::metrology::report(&candidate,target,Some(stl))}});
    answer
        .as_object_mut()
        .unwrap()
        .append(total.as_object_mut().unwrap());
    answer["code"] = Value::String(nc);
    Ok(answer)
}

#[cfg(test)]
mod hl_tests {
    use super::*;

    #[test]
    fn policy_can_only_reorder_or_restrict_native_directions() {
        let all = [(0., 0.), (25., 0.), (25., 90.)];
        assert_eq!(restrict_directions(&json!({}), &all).unwrap(), all);
        assert_eq!(
            restrict_directions(&json!({"hl_directions":[2,0]}), &all).unwrap(),
            [all[2], all[0]]
        );
        for ids in [
            json!([]),
            json!([1, 1]),
            json!([3]),
            json!([-1]),
            json!(null),
        ] {
            assert!(restrict_directions(&json!({"hl_directions":ids}), &all).is_err());
        }
    }
}
