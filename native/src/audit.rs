//! Repeatable diagnostics. No GPU state is required for material, contact,
//! power or refinement checks. A point query replays the programmed sweeps
//! at its own XY position rather than reading a coloured pixel.
use crate::{
    program::Setup,
    sim::Simulation,
    stock::{Column, Stock},
    sweep::{Span, Sweep},
};
use glam::{vec3, Mat4, Vec2};
use serde_json::{json, Value};
use std::collections::VecDeque;

pub fn spindle_load(power: f64, rpm: f64, s: &Setup) -> (f64, f64) {
    let torque = if rpm.abs() > 1e-5 {
        power * 60000. / (std::f64::consts::TAU * rpm.abs())
    } else {
        0.
    };
    (
        torque,
        (power / s.drive.power_kw as f64).max(torque / s.drive.torque_nm as f64),
    )
}

pub(crate) fn static_flex(tool: &crate::program::Tool, nm: f64) -> (f64, f64) {
    let d = tool.diameter as f64;
    let ft = 2000. * nm / d;
    if tool.is_micro() {
        // Exact variable-section compliance. Integrate z²/r(z)^4:
        // sphere: 1/(2R-z)² (finite even at z=0); tangent cone with
        // r=a+bz: primitive (z/r)^3/(3a); then a solid cylindrical shank.
        let r = d / 2.;
        let angle = (tool.taper as f64).to_radians();
        let zt = r * (1. - angle.sin());
        let rt = r * angle.cos();
        let b = angle.tan();
        let a = rt - b * zt;
        let f = tool.flute as f64;
        let l = tool.length as f64;
        let sphere = 1. / (2. * r - zt) - 1. / (2. * r);
        let cone = ((f / (a + b * f)).powi(3) - (zt / rt).powi(3)) / (3. * a);
        let solid = (l.powi(3) - f.powi(3)) / (3. * (tool.shank as f64 / 2.).powi(4));
        let integral = 4. / std::f64::consts::PI * ((sphere + cone) / 0.8_f64.powi(4) + solid);
        return (ft, 1000. * ft * integral / 600_000.);
    }
    if tool.shank <= tool.diameter && tool.taper <= 0. {
        let inertia = std::f64::consts::PI * d.powi(4) / 64.;
        let um = 1000. * ft * (tool.length as f64).powi(3) / (3. * 600_000. * inertia);
        return (ft, um);
    }
    // Variable-section Euler-Bernoulli cantilever beam:
    // delta = (Ft / E) * integral_0^L z^2 / I(z) dz, with an 0.80 effective
    // core-diameter factor across the fluted zone and 1.0 on the solid shank.
    let l = tool.length as f64;
    let flute = tool.flute as f64;
    let n = 64usize;
    let dz = l / n as f64;
    let integrand = |z: f64| -> f64 {
        let core = if z <= flute { 0.80 } else { 1.0 };
        let dz_eff = (2. * tool.radius_at(z as f32) as f64 * core).max(d * 0.5);
        let inertia = std::f64::consts::PI * dz_eff.powi(4) / 64.;
        z * z / inertia
    };
    let mut sum = integrand(0.) + integrand(l);
    for i in 1..n {
        let w = if i % 2 == 1 { 4. } else { 2. };
        sum += w * integrand(i as f64 * dz);
    }
    let um = 1000. * ft * (sum * dz / 3.) / 600_000.;
    (ft, um)
}

impl Simulation {
    /// Maximum load at the end of a cutting block, integrated over a short
    /// trailing window of complete blocks. Limit history to the current cutter.
    pub fn cutting_summary(&self) -> Value {
        self.summary_for(&self.program)
    }

    pub(crate) fn summary_for(&self, program: &crate::program::Program) -> Value {
        let s = &self.setup;
        let mut rapid = 0.;
        let mut cutting = 0.;
        let mut air = 0.;
        let mut peak = 0.;
        let mut torque = 0.;
        let mut max_load = 0.;
        let mut flex = 0.;
        let mut flex_line = 0;
        let mut force = 0.;
        let mut flex_tool = 0;
        let mut at = 0;
        let mut since = 0;
        let mut tools = vec![0.; s.tools.len()];
        let mut times = vec![0.; s.tools.len()];
        let moves = &program.moves;
        let flex_per_nm: Vec<(f64, f64)> = s.tools.iter().map(|t| static_flex(t, 1.0)).collect();
        let mut curve = vec![0.0f64; 192];
        for i in 0..self.next {
            let m = &moves[i];
            let dt = m.end - m.start;
            if !(1..=3).contains(&m.kind) || m.rpm <= 0. {
                if m.kind == 0 {
                    rapid += dt;
                }
                since = i + 1;
                continue;
            }
            let volume = self.volumes[i + 1] - self.volumes[i];
            if volume <= 1e-9 {
                air += dt;
                continue;
            }
            tools[m.tool] += volume;
            times[m.tool] += dt;
            cutting += dt;
            while since < i && moves[since].end < m.end - 0.2 {
                since += 1;
            }
            let v = self.volumes[i + 1] - self.volumes[since];
            let kw = v * s.kc as f64 / ((m.end - moves[since].start).max(1e-6) * 1e6);
            let (nm, load) = spindle_load(kw, m.rpm as f64, s);
            // Static reference only: tangential force at nominal radius, a
            // uniform round cantilever and an assumed modulus in N/mm².
            let tool = &s.tools[m.tool];
            let (ft_unit, um_unit) = flex_per_nm[m.tool];
            let (ft, um) = (ft_unit * nm, um_unit * nm);
            if um > flex {
                flex = um;
                flex_line = m.line;
                force = ft;
                flex_tool = tool.id;
            }
            let bin = |time: f64| ((time / program.total * 192.) as usize).min(191);
            for v in &mut curve[bin(m.start)..=bin(m.end)] {
                *v = v.max(load);
            }
            if kw > peak {
                peak = kw;
            }
            if nm > torque {
                torque = nm;
            }
            if load > max_load {
                max_load = load;
                at = m.line;
            }
        }
        let tools: Vec<Value> = s
            .tools
            .iter()
            .enumerate()
            .filter(|(i, _)| tools[*i] > 0.)
            .map(|(i, t)| json!({"id":t.id,"volume":tools[i],"seconds":times[i]}))
            .collect();
        json!({"cut":cutting,"air":air,"rapid":rapid,"peak_kw":peak,"peak_nm":torque,"ratio":max_load,"line":at,"tools":tools,"curve":curve,
         "flex_um":flex,"flex_line":flex_line,"flex_tool":flex_tool,"flex_force_n":force,"modulus_gpa":600.,
         "energy_j":tools.iter().filter_map(|t|t["volume"].as_f64()).sum::<f64>()*s.kc as f64/1000.})
    }

    pub fn probe(&mut self, xy: Vec2, time: f64) -> Result<Value, String> {
        let end = self.seek(time);
        let grid = &self.stock;
        let at = (xy - grid.origin) / grid.step;
        if !xy.is_finite()
            || at.min_element() < 0.
            || at.x >= grid.cols as f32
            || at.y >= grid.rows as f32
        {
            return Err("测点超出毛坯投影".into());
        }
        let (i, j) = (at.x as usize, at.y as usize);
        let mut column = Column::new();
        let setup = &self.setup;
        if self.custom {
            column.extend_from_slice(self.blank().cell(i, j));
        } else if !setup.round || xy.length() <= setup.width * 0.5 {
            column.push(Span::new(-setup.height, 0.));
        }
        if column.is_empty() {
            return Err("测点处没有初始材料".into());
        }
        let mut line = 0;
        let mut local = xy;
        if self.program.flip.is_some_and(|f| self.next > f) {
            local.y = -local.y;
        }
        for m in &self.program.moves {
            if m.start >= end.time || column.is_empty() {
                break;
            }
            if m.kind == crate::program::FLIP_X && m.end <= end.time {
                column.reverse();
                for span in &mut column {
                    *span = Span::new(-setup.height - span.hi, -setup.height - span.lo);
                }
                local = xy;
            }
            if !(1..=3).contains(&m.kind) || m.rpm <= 0. {
                continue;
            }
            let to = if m.end <= end.time {
                m.to
            } else {
                m.sample(end.time, setup.accel).0
            };
            let t = &setup.tools[m.tool];
            let cut = |a, b| Sweep::cutter(a, b, t);
            let mut trace = |s: Sweep| {
                if local.cmplt(s.min.truncate()).any() || local.cmpgt(s.max.truncate()).any() {
                    return;
                }
                if let Some(span) = s.intersect(local) {
                    if Stock::clip(&mut column, span) > 0. {
                        line = m.line;
                    }
                }
            };
            trace(cut(m.from, to));
            if (m.from.axis() - to.axis()).length_squared() > 1e-12 {
                trace(cut(m.from, m.from));
                trace(cut(to, to));
            }
        }
        let spans: Vec<_> = column.iter().map(|p| [p.lo, p.hi]).collect();
        let z = column.last().map(|s| s.hi);
        Ok(
            json!({"xy":xy.to_array(),"z":z,"intervals":spans,"line":line,"grid_z":grid.top(i,j),
          "cell":grid.center(i,j).to_array(),"time":end.time,"custom":self.custom}),
        )
    }
}

/// Mouse picking in work coordinates. Intersect the visible stock columns
/// with the inverse clip ray. The spindle, path overlays and fixture are ignored.
pub fn pick(grid: &Stock, inverse: Mat4, u: f32, v: f32) -> Result<Vec2, String> {
    let project = |t: f32| inverse.project_point3(vec3(2. * u - 1., 1. - 2. * v, t));
    let origin = project(0.);
    let dir = (project(0.98) - origin).normalize_or_zero();
    let r = dir.map(|a| if a.abs() < 1e-10 { 1e12 } else { 1. / a });
    let mut dist = f32::INFINITY;
    for j in 0..grid.rows {
        let a = grid.origin.y + j as f32 * grid.step.y;
        let y0 = (a - origin.y) * r.y;
        let y1 = (a + grid.step.y - origin.y) * r.y;
        let lo = y0.min(y1).max(0.);
        let hi = y0.max(y1).min(dist);
        if hi < lo {
            continue;
        }
        for i in 0..grid.cols {
            let a = grid.origin.x + i as f32 * grid.step.x;
            let x0 = (a - origin.x) * r.x;
            let x1 = (a + grid.step.x - origin.x) * r.x;
            let near = x0.min(x1).max(lo);
            let far = x0.max(x1).min(hi).min(dist);
            if far < near {
                continue;
            }
            for s in grid.cell(i, j) {
                let z0 = (s.lo - origin.z) * r.z;
                let z1 = (s.hi - origin.z) * r.z;
                let hit = near.max(z0.min(z1));
                if hit <= far.min(z0.max(z1)) {
                    dist = dist.min(hit);
                }
            }
        }
    }
    if !dist.is_finite() {
        return Err("请点选工件表面".into());
    }
    Ok((origin + dir * (dist + 0.00001)).truncate())
}

/// Shared by the support audit and the in-process seating overlay. A void
/// above the bottom face must not hide a remaining bottom interval.
pub(crate) fn seated(grid: &Stock, s: &Setup, x: usize, y: usize, z: f32) -> bool {
    z <= grid.floor + 1e-5 && (!s.parallels || grid.center(x, y).y.abs() >= s.depth * 0.5 - 5.)
}

/// Detect separate bodies still sitting on the table, including loose slugs.
/// Count possible jaw contacts, without assuming a holding force.
pub fn support(grid: &Stock, s: &Setup) -> Value {
    let w = grid.cols;
    let mut base = vec![0usize; w * grid.rows + 1];
    for i in 0..w * grid.rows {
        base[i + 1] = base[i] + grid.cell(i % w, i / w).len();
    }
    let mut seen = vec![false; *base.last().unwrap()];
    let mut count = 0;
    let mut free = 0;
    let mut unsupported = 0;
    let mut largest = 0.0_f64;
    let mut pending = VecDeque::new();
    let jaws = s.jaws();
    let mut seats = 0usize;
    let mut contacts = 0;
    for i in 0..w * grid.rows {
        for j in 0..base[i + 1] - base[i] {
            if seen[base[i] + j] {
                continue;
            }
            count += 1;
            pending.push_back((i, j));
            seen[base[i] + j] = true;
            let mut length = 0.;
            let mut mask = 0u32;
            let mut rests = false;
            while let Some((n, k)) = pending.pop_front() {
                let (x, y) = (n % w, n / w);
                let span = grid.cell(x, y)[k];
                if seated(grid, s, x, y, span.lo) {
                    rests = true;
                    seats += 1;
                }
                length += span.length() as f64;
                if span.lo < -s.height + s.jaw
                    && (x == 0 || y == 0 || x + 1 == w || y + 1 == grid.rows)
                {
                    let p = grid.center(x, y);
                    for (q, (c, size)) in jaws.iter().enumerate() {
                        if ((p - c.truncate()).abs() - size.truncate() * 0.5 - grid.step * 0.501)
                            .max_element()
                            <= 1e-5
                        {
                            mask |= 1 << q;
                        }
                    }
                }
                for (a, b) in [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ] {
                    for (id, other) in grid.cell(a, b).iter().enumerate() {
                        let t = b * w + a;
                        if !seen[base[t] + id] && span.overlap(*other) > 0. {
                            pending.push_back((t, id));
                            seen[base[t] + id] = true;
                        }
                    }
                }
            }
            contacts |= mask;
            // Setup::jaws() emits -Y, -X, +Y, +X around a disc and
            // -Y, +Y around a block. Adjacent contacts are not opposing.
            let opposed = if s.round {
                mask & 5 == 5 || mask & 10 == 10
            } else {
                mask & 3 == 3
            };
            if !rests {
                unsupported += 1
            }
            if !(opposed || s.bonded && rests) {
                free += 1;
                largest = largest.max(length);
            }
        }
    }
    json!({"bodies":count,"unsupported":unsupported,"jaw_contacts":contacts.count_ones(),"jaws":jaws.len(),"loose":free,"largest_loose":largest*(grid.step.x*grid.step.y) as f64,
        "fixture":s.workholding(),"fasteners":if s.bonded{6}else{jaws.len()},
        "bonded":s.bonded,"seated_mm2":seats as f64*grid.step.x as f64*grid.step.y as f64})
}

pub fn refine(sim: &Simulation, source: &str) -> Result<Value, String> {
    refine_target(sim, source, None)
}
pub fn refine_target(sim: &Simulation, source: &str, stl: Option<&[u8]>) -> Result<Value, String> {
    if sim.custom && !crate::workpieces::is_plate(sim, stl) {
        return Err("自定义毛坯已按原网格采样。请用更细间距重新导入原始 STL".into());
    }
    let pitch = sim.setup.pitch;
    let s = finer(&sim.setup)?;
    let blank = sim
        .custom
        .then(|| crate::workpieces::plate_blank(&s))
        .transpose()?;
    let mut check = sim.replay_fine(s.clone(), source, blank)?;
    check.disable_checkpoints();
    let end = check.seek(f64::MAX);
    // Sample the actual triangles again; interpolating the old height map
    // would leave the original discretisation error invisible.
    let mut solid = None;
    let mut surface_band = Value::Null;
    let profile = if let Some(file) = stl {
        let reference = crate::cam::Target::read(file, &s, &check.stock)?;
        let report = crate::solid::inspect(&reference, &check);
        surface_band = crate::solid::band_review(&reference, &check.stock, &s.tolerance, &report);
        solid = Some(report);
        let d = reference.check(&check.stock, &s.tolerance);
        Some(
            json!({"rms":d.rms, "points":d.count,"deep":d.too_deep, "high":d.too_high,
        "within":d.count-d.too_deep-d.too_high,"over":d.values.0.abs(),"left":d.values.1,
        "over_at":d.low,"left_at":d.high,"limits":&s.tolerance}),
        )
    } else {
        None
    };
    let grip = support(&check.stock, &s);
    let process = check.cutting_summary();
    let v0 = sim.stock.removed;
    let v1 = check.stock.removed;
    Ok(
        json!({"link_runs":crate::links::runs(&check,0,None),"execution":check.execution(),"coarse":pitch,"fine":s.pitch,"volume":v1,"old_volume":v0,
       "total":check.program.total,"ended":check.program.ended,
       "delta":v1-v0,"pct":(v1-v0).abs()*100./v1.max(1e-9),"time":end.time,"alarm":end.alarm,
       "profile":profile,"solid":solid,"surface_band":surface_band,"support":grip,"peak_load":process["ratio"],"nodes":check.stock.cols*check.stock.rows}),
    )
}

pub(crate) fn finer(setup: &Setup) -> Result<Setup, String> {
    let mut s = setup.clone();
    let pitch = s.pitch;
    s.pitch = (pitch * 0.5).max(0.025);
    while s.validate().is_err() && s.pitch < pitch {
        s.pitch += 0.001;
    }
    if s.pitch >= pitch * 0.95 {
        return Err("已接近当前毛坯的网格容量上限".into());
    }
    Ok(s)
}

pub fn suite() -> Result<Value, String> {
    use crate::parts;
    let mut results = vec![];
    for (i, (slug, title, _, expected, _)) in parts::CATALOG.iter().enumerate() {
        let start = std::time::Instant::now();
        let (s, code) = parts::example(i);
        let mut sim = Simulation::new(s, &code)?;
        let end = sim.seek(f64::MAX);
        let support = support(&sim.stock, &sim.setup);
        let process = sim.cutting_summary();
        let outcome = if end.alarm.is_some() {
            "collision"
        } else if support["loose"].as_u64().unwrap_or_default() > 0 {
            "loose"
        } else if process["ratio"].as_f64().unwrap_or_default() > 1. {
            "overload"
        } else {
            "clear"
        };
        let old = sim.stock.removed;
        sim.seek(end.time * 0.37);
        let replay = sim.seek(f64::MAX);
        let repeat =
            (old - sim.stock.removed).abs() < 0.00001 && (end.time - replay.time).abs() < 1e-8;
        let fault = match *slug {
            "rapid-stop" => Some((3, "快移")),
            "jaw" => Some((4, "夹爪")),
            "shank" => Some((4, "刀杆")),
            "travel" => Some((3, "行程")),
            _ => None,
        };
        let confirmed = fault.is_none_or(|(line, kind)| {
            [end.alarm.as_ref(), replay.alarm.as_ref()]
                .into_iter()
                .all(|a| a.is_some_and(|a| a.line == line && a.reason.contains(kind)))
        });
        let exact = if *slug == "standard" {
            Some((24. * 6. + 9. * std::f64::consts::PI) * 3.)
        } else {
            None
        };
        let cad = if let Some(design) = crate::cad::design(i) {
            let reference = crate::cam::Target::read(design.mesh, &sim.setup, &sim.stock)?;
            let d = reference.check(&sim.stock, &sim.setup.tolerance);
            let step = crate::cad::gauges(&mut sim, design.mesh)?.ok_or("STEP 检查缺失")?;
            Some(
                json!({"deep":d.too_deep,"high":d.too_high,"rms":d.rms,"points":d.count,
             "gauges":step["count"],"failed":step["failed"],"step_max":step["max_abs_mm"],
             "volume_error":step["delta_mm3"],"pct":step["pct"]}),
            )
        } else {
            None
        };
        let shape_ok = cad.as_ref().is_none_or(|r| {
            r["failed"] == 0
                && r["deep"] == 0
                && r["high"] == 0
                && r["pct"].as_f64().unwrap().abs() < 0.05
                && support["unsupported"] == 0
        });
        results.push(json!({"id":i,"slug":slug,"title":title,"expected":expected,"actual":outcome,"repeat":repeat,
            "cad":cad,"ok":shape_ok && outcome==*expected && confirmed && repeat && exact.is_none_or(|ref_v| (ref_v-old).abs()/ref_v<0.001),
            "removed":old,"exact":exact,"support":support,"peak_load":process["ratio"],"segments":sim.program.moves.len(),"stop":end.alarm,"seconds":end.time,
            "ms":start.elapsed().as_secs_f64()*1000.}));
    }
    Ok(json!({"cases":results}))
}

pub(crate) fn stable(v: &Value) -> bool {
    v["bodies"] == 1 && v["loose"] == 0 && v["unsupported"] == 0
}

fn transfer(sim: &Simulation) -> Result<Value, String> {
    let Some(end) = sim.program.flip else {
        return Ok(Value::Null);
    };
    let mut g = sim.blank().clone();
    let moves = &sim.program.moves;
    let mut pos = 0usize;
    let mut batch_cap = 1024usize;
    let mut batch_cooldown = 0usize;
    let mut vols = Vec::new();
    while pos < end {
        if batch_cooldown == 0 && pos + 32 <= end {
            vols.clear();
            let committed =
                g.execute_batch(&sim.setup, moves.chunk(pos, end), batch_cap, &mut vols);
            if committed > 0 {
                pos += committed;
                if committed >= batch_cap {
                    batch_cap = (batch_cap * 2).min(8192);
                } else if committed < batch_cap / 2 {
                    batch_cap = (committed * 2).clamp(128, 4096);
                }
                continue;
            }
            batch_cooldown = 16;
            batch_cap = (batch_cap / 2).max(128);
        }
        batch_cooldown = batch_cooldown.saturating_sub(1);
        let m = &moves[pos];
        g.execute(&sim.setup, m, m.to)?;
        pos += 1;
    }
    let before = support(&g, &sim.setup);
    let volume = |grid: &Stock| -> f64 {
        (0..grid.cols * grid.rows)
            .map(|i| {
                grid.cell(i % grid.cols, i / grid.cols)
                    .iter()
                    .map(|p| p.length() as f64)
                    .sum::<f64>()
            })
            .sum::<f64>()
            * grid.exact_step.x
            * grid.exact_step.y
    };
    let v = volume(&g);
    g.flip_x(&sim.setup)?;
    let delta = volume(&g) - v;
    let after = support(&g, &sim.setup);
    let preserved = delta.abs() < v * 2e-6 + 1e-5;
    Ok(
        json!({"line":sim.program.moves[end].line,"before":before,"after":after,
        "delta_mm3":delta,"preserved":preserved,"passed":preserved && stable(&before)&&stable(&after)}),
    )
}
pub(crate) fn rotary(sim: &Simulation) -> Value {
    let mut moving = 0;
    let mut simultaneous = 0;
    let mut engaged = 0usize;
    let mut removed = 0.;
    let mut engaged_time = 0.;
    let mut a_range: Option<[f32; 2]> = None;
    let mut c_travel = 0.;
    let mut peak = 0.;
    let mut at = Value::Null;
    let mut high = 0.;
    let mut line = 0;
    for (i, m) in sim.program.moves.iter().take(sim.next).enumerate() {
        if !(1..=3).contains(&m.kind)
            || m.rpm <= 0.
            || (m.from.axis() - m.to.axis()).length_squared() <= 1e-12
        {
            continue;
        }
        moving += 1;
        if m.from.a != m.to.a && m.from.c != m.to.c && m.from.pos != m.to.pos {
            simultaneous += 1;
            let delta = sim.volumes[i + 1] - sim.volumes[i];
            if delta > 1e-9 {
                engaged += 1;
                removed += delta;
                engaged_time += m.end - m.start;
                let angles = a_range.get_or_insert([m.from.a; 2]);
                angles[0] = angles[0].min(m.from.a).min(m.to.a);
                angles[1] = angles[1].max(m.from.a).max(m.to.a);
                c_travel += (f64::from(m.to.c) - f64::from(m.from.c)).abs();
                if delta > peak {
                    peak = delta;
                    at = json!({"line":m.line,"start":m.start,"end":m.end,"mm3":delta});
                }
            }
        }
        let t = &sim.setup.tools[m.tool];
        let bound = crate::sweep::axis_wrap(m.from, m.to) * (t.flute + t.diameter * 0.5);
        if bound > high {
            high = bound;
            line = m.line;
        }
    }
    json!({"moving":moving,"simultaneous":simultaneous,"joint_removed_mm3":removed,
        "a_range_deg":a_range,"c_travel_deg":c_travel,
        "engaged_segments":engaged,"engaged_segment_seconds":engaged_time,"peak":at,"wrap_mm":high,"line":line})
}

/// Unavailable tests stay visible. Qualification refers to this simulated
/// geometry and the sampled checks only, never a machine release.
pub(crate) fn complete(
    sim: &Simulation,
    source: &str,
    target: Option<&crate::cam::Target>,
    stl: Option<&[u8]>,
    out: &mut Value,
) {
    let start = std::time::Instant::now();
    out["qualified"] = json!(false);
    out["execution"] = sim.execution();
    if out["rotary"].is_null() {
        out["rotary"] = rotary(sim);
    }
    if sim.blocked.is_some() || sim.next != sim.program.moves.len() {
        return;
    }
    let mut errors = Vec::new();
    if let Some(t) = target.filter(|t| !t.facets.is_empty()) {
        let cuts = crate::metrology::executed_cuts(sim);
        let ((tr_res, (bo_res, sb_val)), ((lat_res, adap_res), ref_res)) = {
            let solid_out = &out["solid"];
            rayon::join(
                || {
                    rayon::join(
                        || transfer(sim),
                        || {
                            rayon::join(
                                || Ok(crate::metrology::bores_with_cuts(sim, t, stl, Some(&cuts))),
                                || {
                                    crate::solid::band_review(
                                        t,
                                        &sim.stock,
                                        &sim.setup.tolerance,
                                        solid_out,
                                    )
                                },
                            )
                        },
                    )
                },
                || {
                    rayon::join(
                        || {
                            rayon::join(
                                || crate::lateral::report_with_cuts(sim, t, stl, &cuts),
                                || crate::adaptive::report_with_cuts(sim, t, stl, &cuts),
                            )
                        },
                        || refine_target(sim, source, stl),
                    )
                },
            )
        };
        let mut record = |key: &str, r: Result<Value, String>| match r {
            Ok(v) => out[key] = v,
            Err(reason) => errors.push(json!({"check":key,"reason":reason})),
        };
        record("transfer", tr_res);
        record("bores", bo_res);
        record("lateral", lat_res);
        record("adaptive", adap_res);
        record("refine", ref_res);
        if sim.setup.tools.iter().any(|t| t.is_micro()) {
            record("micro", crate::adaptive::micro(sim, t, stl, &cuts));
        }
        out["surface_band"] = sb_val;
    } else {
        match transfer(sim) {
            Ok(v) => out["transfer"] = v,
            Err(reason) => errors.push(json!({"check":"transfer","reason":reason})),
        }
        errors.push(json!({"check":"target","reason":"没有闭合的三维目标"}));
    }
    let normal = &out["normal"];
    let fine = &out["refine"];
    let band_ok = |b: &Value| b["outside"] == json!([0, 0]) && b["unresolved"] == json!([0, 0]);
    let profile_ok = |p: &Value, b: &Value| {
        p["points"].as_u64().is_some_and(|n| n > 0)
            && p["deep"] == 0
            && (p["within"] == p["points"] || band_ok(b))
    };
    let pass = errors.is_empty()
        && (!sim.setup.tools.iter().any(|t| t.is_micro()) || out["micro"]["passed"] == true)
        && (out["routing"].is_null() || out["routing"]["sweep"]["passed"] == true)
        && sim.program.ended
        && stable(&out["support"])
        && stable(&fine["support"])
        && (sim.program.flip.is_none() || out["transfer"]["passed"] == true)
        && out["process"]["ratio"].as_f64().is_some_and(|x| x <= 1.)
        && fine["peak_load"].as_f64().is_some_and(|x| x <= 1.)
        && (out["solid"]["passed"] == true || band_ok(&out["surface_band"]))
        && (out["lateral"]["passed"] == true || out["lateral"]["band_passed"] == true)
        && (out["adaptive"]["passed"] == true || out["adaptive"]["band_passed"] == true)
        && fine["alarm"].is_null()
        && (fine["solid"]["passed"] == true || band_ok(&fine["surface_band"]))
        && profile_ok(&out["profile"], &out["surface_band"])
        && profile_ok(&fine["profile"], &fine["surface_band"])
        && normal["measured"].as_u64().is_some_and(|v| v > 0)
        && normal["unresolved"] == 0
        && normal["high"] == 0
        && normal["deep"] == 0
        && out["bores"]["unresolved"] == 0
        && out["bores"]["omitted"] == 0
        && out["bores"]["high"] == 0
        && out["bores"]["deep"] == 0
        && (out["step"].is_null() || out["step"]["failed"] == 0);
    out["qualified"] = json!(pass);
    out["unavailable"] = json!(errors);
    out["extra_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
}
