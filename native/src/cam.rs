//! Three-axis drop-cutter for STL reliefs. All input is centred in XY, highest point at Z0.
//! Only the upper surface is reachable in this operation. Keep a backing thickness under it.
use crate::{program::Setup, stock::Stock};
use glam::{vec2, Vec2, Vec3};
use rayon::prelude::*;
use std::fmt::Write;

/// Trim a triangle's candidate range on this scan line. Long thin faces
/// around holes can otherwise require millions of empty point tests.
fn row_range(
    p: [glam::DVec2; 3],
    y: usize,
    x0: usize,
    x1: usize,
) -> std::ops::RangeInclusive<usize> {
    if x1 <= x0 + 10 {
        return x0..=x1;
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let y = y as f64;
    for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
        if y < a.y.min(b.y) || y > a.y.max(b.y) {
            continue;
        }
        if a.y == b.y {
            return x0..=x1;
        }
        let x = a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y));
        lo = lo.min(x);
        hi = hi.max(x);
    }
    if lo > hi {
        return x0..=x1;
    }
    x0.max(lo.floor() as usize)..=x1.min(hi.ceil() as usize)
}

fn triangles(data: &[u8]) -> Result<Vec<[Vec3; 3]>, String> {
    if data.len() >= 84 {
        let count = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        if count > 0 && data.len() == 84 + count * 50 {
            return Ok(data[84..]
                .chunks_exact(50)
                .map(|chunk| {
                    std::array::from_fn(|i| {
                        Vec3::from_array(std::array::from_fn(|j| {
                            let k = 12 + 12 * i + 4 * j;
                            f32::from_le_bytes(chunk[k..k + 4].try_into().unwrap())
                        }))
                    })
                })
                .collect());
        }
    }
    let text = std::str::from_utf8(data).map_err(|_| "STL 无效或长度不符")?;
    let mut vertices = vec![];
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if !words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("vertex"))
        {
            continue;
        }
        let mut number = || {
            words
                .next()
                .and_then(|v| v.parse::<f32>().ok())
                .ok_or("STL 顶点坐标无效")
        };
        vertices.push(Vec3::new(number()?, number()?, number()?));
    }
    if vertices.is_empty() || !vertices.len().is_multiple_of(3) {
        return Err("STL 三角形不完整".into());
    }
    Ok(vertices
        .chunks_exact(3)
        .map(|v| [v[0], v[1], v[2]])
        .collect())
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct Pass {
    pub tool: usize,
    pub stepover: f32,
    pub stepdown: f32,
    pub feed: f32,
    pub rpm: f32,
}

#[derive(Clone)]
pub struct Target {
    pub facets: Vec<[Vec3; 3]>,
    pub heights: Vec<f32>,
    pub size: Vec3,
}
pub struct Inspection {
    pub rms: f64,
    pub count: usize,
    pub too_deep: usize,
    pub too_high: usize,
    pub values: (f32, f32, f64),
    pub low: Option<[f32; 2]>,
    pub high: Option<[f32; 2]>,
}
impl Target {
    pub fn read(data: &[u8], s: &Setup, grid: &Stock) -> Result<Self, String> {
        if data.len() > 100_000_000 {
            return Err("STL 超过 100 MB".into());
        }
        let mut tris = triangles(data)?;
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for tri in &tris {
            for p in tri {
                if !p.is_finite() || p.abs().max_element() > 1e6 {
                    return Err("STL 非法顶点".into());
                }
                min = min.min(*p);
                max = max.max(*p);
            }
        }
        let size = max - min;
        if size.x < 0.01 || size.y < 0.01 || size.z < 0.01 {
            return Err("模型必须有非零长宽高".into());
        }
        if size.x > s.width + 1e-4 || size.y > s.depth + 1e-4 || size.z > s.height + 1e-4 {
            return Err(format!(
                "模型 {:.2} × {:.2} × {:.2} mm 超过毛坯尺寸",
                size.x, size.y, size.z
            ));
        }
        let mut center = Vec3::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5, max.z);
        // A tessellated disc may have an odd vertex count. Its bounding-box
        // centre then differs from its true axis. Use the circumcentre of
        // three widely separated rim vertices only for a verified full disc.
        if s.round && (size.x - s.width).abs() < 0.01 && (size.y - s.depth).abs() < 0.01 {
            let extremum = |dir: Vec2| {
                tris.iter()
                    .flatten()
                    .map(|p| p.truncate())
                    .max_by(|a, b| a.dot(dir).total_cmp(&b.dot(dir)))
                    .unwrap()
                    .as_dvec2()
            };
            let a = extremum(Vec2::X);
            let u = extremum(-Vec2::X) - a;
            let v = extremum(Vec2::Y) - a;
            let d = u.perp_dot(v) * 2.;
            if d.abs() > 1e-9 {
                let origin =
                    a + (u.perp() * v.length_squared() - v.perp() * u.length_squared()) / d;
                let radius = s.width as f64 * 0.5;
                if ((origin - a).length() - radius).abs() < 0.0001
                    && origin.distance(center.truncate().as_dvec2()) < 0.01
                    && tris
                        .iter()
                        .flatten()
                        .all(|p| p.truncate().as_dvec2().distance(origin) <= radius + 0.0001)
                {
                    center = origin.as_vec2().extend(max.z);
                }
            }
        }
        let mut heights = vec![-size.z; grid.rows * grid.cols];
        let mut coverage = false;
        let mut budget = 0u64;
        for tri in &mut tris {
            *tri = tri.map(|p| p - center);
            let [a, b, c] = *tri;
            if s.round
                && [a, b, c]
                    .iter()
                    .any(|p| p.truncate().length() > s.width * 0.5 + 0.0001)
            {
                return Err("模型轮廓超出圆形毛坯".into());
            }
            let [u, v, w] = [a, b, c].map(|p| {
                (p.truncate().as_dvec2() - grid.origin.as_dvec2()) / grid.exact_step - 0.5
            });
            let det = (v - u).perp_dot(w - u);
            if det.abs() < 1e-9 {
                continue;
            }
            let lo = u.min(v).min(w).ceil().max(glam::DVec2::ZERO);
            let hi = u
                .max(v)
                .max(w)
                .floor()
                .min(glam::dvec2(grid.cols as f64 - 1., grid.rows as f64 - 1.));
            let (x0, y0, x1, y1) = (lo.x as usize, lo.y as usize, hi.x as usize, hi.y as usize);
            if x0 > x1 || y0 > y1 {
                continue;
            }
            for y in y0..=y1 {
                let xs = row_range([u, v, w], y, x0, x1);
                budget += xs.size_hint().0 as u64 + 1;
                if budget > 350_000_000 {
                    return Err("STL 投影过密，请简化模型或增大间距".into());
                }
                for x in xs {
                    let p = glam::dvec2(x as f64, y as f64) - u;
                    let l = p.perp_dot(w - u) / det;
                    let r = (v - u).perp_dot(p) / det;
                    if l >= -1e-12 && r >= -1e-12 && l + r <= 1.000000000001 {
                        let index = y * grid.cols + x;
                        heights[index] = heights[index].max(
                            (a.z as f64
                                + l * (b.z as f64 - a.z as f64)
                                + r * (c.z as f64 - a.z as f64)) as f32,
                        );
                        coverage = true;
                    }
                }
            }
        }
        for (i, lo, hi) in wall_samples(&tris, grid, Vec3::ZERO)? {
            if heights[i] <= hi && heights[i] > lo {
                heights[i] = lo;
            }
        }
        if !coverage {
            return Err("投影没有覆盖采样点，请提高分辨率".into());
        }
        Ok(Self {
            heights,
            size,
            facets: tris,
        })
    }
    pub fn generate(
        &self,
        setup: &Setup,
        grid: &Stock,
        rough: Pass,
        finish: Option<Pass>,
    ) -> Result<String, String> {
        if self.size.z > setup.height - setup.jaw.max(0.5) {
            return Err(
                "自动扫面要求在模型下方预留夹持层。全高零件请使用独立编程和模型比对".into(),
            );
        }
        let mut code = String::from("(STL 上表面 · G54 毛坯顶面中心 · 仿真用)\nG21 G17 G90 G94\n");
        let allowance = if finish.is_some() {
            setup.tolerance.rough_stock_mm
        } else {
            0.
        };
        self.scan(setup, grid, rough, false, allowance, &mut code)?;
        if let Some(fine) = finish {
            // A rest pass is planned against the volume left by the same interpreter
            // and swept cutter used by the viewer, including the first tool's radius.
            let mut sim = crate::sim::Simulation::new(setup.clone(), &code)?;
            if let Some(a) = sim.seek(f64::MAX).alarm {
                return Err(format!(
                    "粗加工第 {} 行发生干涉，无法继续精加工。{}",
                    a.line, a.reason
                ));
            }
            self.scan(setup, &sim.stock, fine, true, 0., &mut code)?;
        }
        code.push_str("M30");
        Ok(code)
    }

    fn scan(
        &self,
        setup: &Setup,
        grid: &Stock,
        pass: Pass,
        fine: bool,
        allowance: f32,
        code: &mut String,
    ) -> Result<(), String> {
        let Pass {
            tool,
            stepover,
            stepdown,
            feed,
            rpm,
        } = pass;
        let t = setup.tools.get(tool).ok_or("未选择刀具")?;
        if t.profile == crate::program::Profile::Drill {
            return Err("钻头不能用于扫面，请选择铣刀".into());
        }
        if !(setup.pitch..=t.diameter * 0.7).contains(&stepover)
            || !(0.1..=t.flute).contains(&stepdown)
            || !(1.0..=30000.).contains(&feed)
            || !(1.0..=40000.).contains(&rpm)
        {
            return Err("请检查行距、层深、进给与转速。行距应在一个网格到 70% 刀径之间".into());
        }
        if t.flute < self.size.z + setup.pitch {
            return Err("刀具刃长不足以覆盖模型高度和安全余量".into());
        }
        // Cross the preceding raster on the rest pass.
        let (w, h, step, along) = if fine {
            (grid.rows, grid.cols, vec2(grid.step.y, grid.step.x), "Y")
        } else {
            (grid.cols, grid.rows, grid.step, "X")
        };
        let cell = |i, j| if fine { (j, i) } else { (i, j) };
        let skip = ((stepover / step.y).floor() as usize).max(1);
        let mut rows: Vec<usize> = (0..h).step_by(skip).collect();
        if rows.last() != Some(&(h - 1)) {
            rows.push(h - 1);
        }
        let layers = (self.size.z / stepdown).ceil() as usize;
        if rows.len() * layers * w > 8_000_000 {
            return Err("生成规模太大，请增大分层或行距".into());
        }
        // Enlarge the footprint to bound both the grid error and motion between samples.
        let pad = if fine && t.nose().is_none() {
            0.0002
        } else {
            step.length() * 0.5
        };
        let radius = t.diameter * 0.5;
        let n = ((radius + pad) / step.min_element()).ceil() as i32 + 1;
        if (n as usize).pow(2) * rows.len() * w > 600_000_000 {
            return Err("采样规模过大，请增加间距".into());
        }
        let mut offsets = vec![];
        for dy in -n..=n {
            for dx in -n..=n {
                // Evaluate the closest approach over the entire interval
                // on either side of the cutter centre, including steep walls.
                let dx_min = (dx.abs() - 1).max(0) as f32;
                let d = ((vec2(dx_min, dy as f32) * step).length() - pad).max(0.);
                if d <= radius {
                    offsets.push((
                        dx,
                        dy,
                        if fine && t.ball {
                            ball_clearance(dx, dy, step, radius, pad)
                        } else {
                            t.rise(d)
                        },
                    ));
                }
            }
        }
        let prior = fine.then(|| {
            (0..grid.rows * grid.cols)
                .map(|i| grid.top(i % grid.cols, i / grid.cols).unwrap_or(grid.floor))
                .collect::<Vec<_>>()
        });
        // Leave stock on the part, while clearing the sacrificial backing
        // outside the model to the specified depth with the flat mill.
        let surface: Vec<_> = self
            .heights
            .iter()
            .map(|&v| {
                if v > -self.size.z + 1e-5 {
                    (v + allowance).min(0.)
                } else {
                    v
                }
            })
            .collect();
        let mut paths: Vec<Vec<(f32, f32)>> = rows
            .par_iter()
            .map(|&y| {
                (0..w)
                    .map(|x| {
                        let mut z = -self.size.z;
                        let mut before = grid.floor;
                        for &(dx, dy, drop) in &offsets {
                            let i = (x as i32 + dx) as usize;
                            let j = (y as i32 + dy) as usize;
                            if i < w && j < h {
                                let (u, v) = cell(i, j);
                                let idx = v * grid.cols + u;
                                z = z.max(surface[idx] - drop);
                                if let Some(ref old) = prior {
                                    before = before.max(old[idx] - drop);
                                }
                            }
                        }
                        (z, before)
                    })
                    .collect()
            })
            .collect();
        if fine && t.ball {
            crate::contact::protect(&self.facets, grid, &rows, &mut paths, radius)?;
        }
        let title = if fine {
            "交叉精加工 · 余料再切削"
        } else {
            "分层粗加工"
        };
        writeln!(code, "({title})\nT{} M6\nM3 S{rpm:.0}", t.id).unwrap();
        let mut count = code.lines().count();
        let initial = count;
        // Quantise Z away from the part. Ordinary rounding could move a
        // point up to 0.00005 mm below the sampled surface.
        let safe_z = |z: f32| (z * 10000.).ceil() * 0.0001;
        for layer in 1..=layers {
            let floor = safe_z(-(stepdown * layer as f32).min(self.size.z));
            let previous = -(stepdown * (layer - 1) as f32);
            for (row, &y) in rows.iter().enumerate() {
                let index = |k: usize| if row % 2 == 0 { k } else { w - 1 - k };
                let z = |k| safe_z(paths[row][index(k)].0).max(floor);
                let at = |k| {
                    let (u, v) = cell(index(k), y);
                    grid.center(u, v)
                };
                let cutting = |k| {
                    let (target, before) = paths[row][index(k)];
                    target < previous - 0.00001 && (!fine || before > target.max(floor) + 0.0001)
                };
                let Some(first) = (0..w).find(|&k| cutting(k)) else {
                    continue;
                };
                let last = (first..w).rfind(|&k| cutting(k)).unwrap();
                let first = first.saturating_sub(1);
                let last = (last + 1).min(w - 1);
                let p = at(first);
                writeln!(
                    code,
                    "G0 X{:.4} Y{:.4}\nG0 Z1\nG1 Z{:.4} F{:.1}\nF{feed:.1}",
                    p.x,
                    p.y,
                    z(first),
                    feed * 0.22
                )
                .unwrap();
                count += 5;
                for k in first + 1..=last {
                    if k < last && z(k - 1) == z(k) && z(k) == z(k + 1) {
                        continue;
                    }
                    let p = at(k);
                    writeln!(
                        code,
                        "G1 {along}{:.4} Z{:.4}",
                        if fine { p.y } else { p.x },
                        z(k)
                    )
                    .unwrap();
                    count += 1;
                }
                code.push_str("G0 Z5\n");
                count += 1;
                if count > 440000 {
                    return Err("刀路超过 44 万行，请增大网格间距或行距".into());
                }
            }
            // A flat mill can run tangentially to the outer bounding rectangle.
            // Remove the edge strips left by the step-over without entering the model.
            if !t.ball
                && t.nose().is_none()
                && (self.size.x < setup.width || self.size.y < setup.depth)
            {
                let x = self.size.x * 0.5 + radius + 0.001;
                let y = self.size.y * 0.5 + radius + 0.001;
                writeln!(code,"(外缘清根)\nG0 X-{x:.4} Y-{y:.4}\nG0 Z1\nG1 Z{floor:.4} F{:.1}\nG1 X{x:.4} F{feed:.1}\nY{y:.4}\nX-{x:.4}\nY-{y:.4}\nG0 Z5",feed*0.22).unwrap();
                count += 9;
            }
        }
        if count == initial && !fine {
            return Err("刀具无法进入模型细节，请使用更小直径".into());
        }
        code.push_str("G0 Z25\nM5\n");
        Ok(())
    }
    pub fn deviation(&self, grid: &Stock) -> (f32, f32, f64) {
        self.inspect(grid).values
    }
    pub fn inspect(&self, grid: &Stock) -> Inspection {
        self.check(grid, &crate::program::Tolerance::default())
    }
    pub fn check(&self, grid: &Stock, limits: &crate::program::Tolerance) -> Inspection {
        let mut count = 0;
        let mut sq = 0.;
        let mut too_deep = 0;
        let mut too_high = 0;
        let mut over = 0.0_f32;
        let mut left = 0.0_f32;
        let mut vol = 0.;
        let mut low = None;
        let mut high = None;
        for y in 0..grid.rows {
            for x in 0..grid.cols {
                // A missing column inside the blank is a through cut. Omitting
                // it could make a gouged part appear to have zero overcut.
                if grid.round && grid.center(x, y).length() > -grid.origin.x {
                    continue;
                }
                let d = grid.top(x, y).unwrap_or(grid.floor) - self.heights[y * grid.cols + x];
                count += 1;
                sq += f64::from(d).powi(2);
                too_deep += usize::from(d < -limits.over_mm);
                too_high += usize::from(d > limits.left_mm);
                if d < over {
                    over = d;
                    low = Some(grid.center(x, y).to_array());
                }
                if d > left {
                    left = d;
                    high = Some(grid.center(x, y).to_array());
                }
                vol += d.max(0.) as f64;
            }
        }
        Inspection {
            count,
            too_deep,
            too_high,
            rms: (sq / count.max(1) as f64).sqrt(),
            values: (over, left, vol * (grid.step.x * grid.step.y) as f64),
            low,
            high,
        }
    }
}
/// Odd-even fill of vertical rays against a closed mesh. A tiny deterministic
/// in-cell offset keeps a ray from lying on a shared edge of adjacent facets.
pub fn import_stock(bytes: &[u8], s: &mut Setup) -> Result<Stock, String> {
    let triangles = triangles(bytes)?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for p in triangles.iter().flatten() {
        if !p.is_finite() || p.abs().max_element() > 1e6 {
            return Err("STL 顶点无效".into());
        }
        min = min.min(*p);
        max = max.max(*p);
    }
    let size = max - min;
    s.width = size.x;
    s.depth = size.y;
    s.height = size.z;
    s.round = false;
    s.jaw = 0.;
    s.parallels = false;
    s.validate()?;
    let offset = Vec3::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5, max.z);
    let mut stock = Stock::new(s);
    let rays = intervals(
        &triangles,
        &stock,
        offset,
        size.z,
        glam::dvec2(1.793e-8, 2.371e-8) / stock.exact_step,
    )?;
    let w = stock.cols;
    stock.fill(|x, y, col| {
        for pair in rays[y * w + x].chunks_exact(2) {
            col.push(crate::sweep::Span::new(pair[0], pair[1]));
        }
        Ok(())
    })?;
    Ok(stock)
}

pub(crate) type Ray = smallvec::SmallVec<[f32; 2]>;
// Do not coalesce a legitimate, very short entry/exit pair at a tangent.
// Projected coordinates may round to the same f32 endpoint. Drop only
// collapsed intervals as a pair. A shared edge can contribute a duplicate
// crossing to an odd list; reject the ray if it still cannot be paired.
pub(crate) fn pair_hits(ray: &mut Ray) {
    ray.sort_by(f32::total_cmp);
    if !ray.len().is_multiple_of(2) {
        ray.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    }
    if !ray.len().is_multiple_of(2) {
        return;
    }
    let mut end = 0;
    for j in (0..ray.len()).step_by(2) {
        let (lo, hi) = (ray[j], ray[j + 1]);
        if lo == hi {
            continue;
        }
        if end > 0 && lo == ray[end - 1] {
            ray[end - 1] = hi;
        } else {
            ray[end] = lo;
            ray[end + 1] = hi;
            end += 2;
        }
    }
    ray.truncate(end);
}
// For an axial ray lying *in* a vertical triangle the coincident segment
// belongs to the boundary, not to the open interior. The cutter removes its
// closed envelope. Subtract only that exact segment from the design, using
// no user tolerance or comparison against the current stock.
pub(crate) fn wall_span(t: [glam::DVec3; 3], xy: glam::DVec2) -> Option<(f32, f32)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let dir = (b - a).truncate();
        if dir.length_squared() < 1e-22 {
            continue;
        }
        let u = ((xy - a.truncate()).dot(dir) / dir.length_squared()).clamp(0., 1.);
        let hit = a + (b - a) * u;
        if (hit.truncate() - xy).length_squared() <= 1e-20 {
            lo = lo.min(hit.z);
            hi = hi.max(hit.z);
        }
    }
    (hi > lo).then_some((lo as f32, hi as f32))
}
fn wall_samples(
    triangles: &[[Vec3; 3]],
    grid: &Stock,
    offset: Vec3,
) -> Result<Vec<(usize, f32, f32)>, String> {
    let mut list = Vec::new();
    let mut tested = 0usize;
    for face in triangles {
        let t = face.map(|p| (p - offset).as_dvec3());
        if (t[1] - t[0]).cross(t[2] - t[0]).z.abs() > 1e-15 {
            continue;
        }
        let pos = t.map(|p| (p.truncate() - grid.origin.as_dvec2()) / grid.exact_step - 0.5);
        let low = pos[0].min(pos[1]).min(pos[2]);
        let high = pos[0].max(pos[1]).max(pos[2]);
        let axis = usize::from(high.y - low.y > high.x - low.x);
        let len = high[axis] - low[axis];
        if len < 1e-10 {
            continue;
        }
        let a = *pos
            .iter()
            .min_by(|a, b| a[axis].total_cmp(&b[axis]))
            .unwrap();
        let b = *pos
            .iter()
            .max_by(|a, b| a[axis].total_cmp(&b[axis]))
            .unwrap();
        for k in (low[axis] - 1e-9).ceil() as usize..=(high[axis] + 1e-9).floor() as usize {
            tested += 1;
            if tested > 32_000_000 || list.len() > 4_000_000 {
                return Err("竖壁投影过密，请简化模型".into());
            }
            let pt = (a + (b - a) * ((k as f64 - low[axis]) / len))
                .round()
                .as_uvec2();
            let (x, y) = (pt.x as usize, pt.y as usize);
            if x >= grid.cols || y >= grid.rows {
                continue;
            }
            let xy = grid.origin.as_dvec2() + (pt.as_dvec2() + 0.5) * grid.exact_step;
            if let Some((lo, hi)) = wall_span(t, xy) {
                list.push((y * grid.cols + x, lo, hi));
            }
        }
    }
    list.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.2.total_cmp(&a.2)));
    Ok(list)
}
pub(crate) fn trim_wall(ray: &mut Ray, lo: f32, hi: f32) {
    for i in (0..ray.len()).step_by(2).rev() {
        let (a, b) = (ray[i], ray[i + 1]);
        if a >= hi || b <= lo {
            continue;
        }
        ray.remove(i + 1);
        ray.remove(i);
        if hi < b {
            ray.insert(i, b);
            ray.insert(i, hi);
        }
        if a < lo {
            ray.insert(i, lo);
            ray.insert(i, a);
        }
    }
}
pub(crate) fn intervals(
    triangles: &[[Vec3; 3]],
    stock: &Stock,
    offset: Vec3,
    height: f32,
    jitter: glam::DVec2,
) -> Result<Vec<Ray>, String> {
    interval_region(
        triangles,
        stock,
        offset,
        height,
        jitter,
        0..stock.cols,
        0..stock.rows,
    )
}

// Keep global cell indices and exactly the same intersection arithmetic for
// interactive sections. Only allocate and intersect columns inside the slice.
pub(crate) fn interval_region(
    triangles: &[[Vec3; 3]],
    stock: &Stock,
    offset: Vec3,
    height: f32,
    jitter: glam::DVec2,
    xs: std::ops::Range<usize>,
    ys: std::ops::Range<usize>,
) -> Result<Vec<Ray>, String> {
    if xs.is_empty() || ys.is_empty() || xs.end > stock.cols || ys.end > stock.rows {
        return Err("剖面超出毛坯网格".into());
    }
    let (w, h) = (xs.len(), ys.len());
    let mut rays = if h >= 32 && triangles.len() >= 256 {
        let strip_h = h.div_ceil(32).max(4);
        let n_strips = h.div_ceil(strip_h);
        // Pre-project triangles once and bin into horizontal row strips.
        struct ProjTri {
            a: glam::DVec3,
            b: glam::DVec3,
            c: glam::DVec3,
            u: glam::DVec2,
            v: glam::DVec2,
            t: glam::DVec2,
            det: f64,
            x0: usize,
            x1: usize,
            y0: usize,
            y1: usize,
        }
        let projected: Vec<ProjTri> = triangles
            .par_iter()
            .filter_map(|tri| {
                let [a, b, c] = tri.map(|p| (p - offset).as_dvec3());
                let [u, v, t] = [a, b, c].map(|p| {
                    (p.truncate() - stock.origin.as_dvec2()) / stock.exact_step
                        - (glam::DVec2::splat(0.5) + jitter)
                });
                let det = (v - u).perp_dot(t - u);
                if det.abs() < 1e-13 {
                    return None;
                }
                let lo = u.min(v).min(t).ceil();
                let hi = u.max(v).max(t).floor();
                let (x0, y0, x1, y1) = (
                    (lo.x as usize).max(xs.start),
                    (lo.y as usize).max(ys.start),
                    (hi.x as usize).min(xs.end - 1),
                    (hi.y as usize).min(ys.end - 1),
                );
                if x0 > x1 || y0 > y1 {
                    return None;
                }
                Some(ProjTri {
                    a,
                    b,
                    c,
                    u,
                    v,
                    t,
                    det,
                    x0,
                    x1,
                    y0,
                    y1,
                })
            })
            .collect();
        let mut bins = vec![Vec::<u32>::new(); n_strips];
        for (ti, pt) in projected.iter().enumerate() {
            let s0 = (pt.y0 - ys.start) / strip_h;
            let s1 = (pt.y1 - ys.start) / strip_h;
            for bin in &mut bins[s0..=s1] {
                bin.push(ti as u32);
            }
        }
        let strip_results: Result<Vec<(Vec<Ray>, u64)>, String> = bins
            .into_par_iter()
            .enumerate()
            .map(|(si, bin)| {
                let sy0 = ys.start + si * strip_h;
                let sy1 = (sy0 + strip_h).min(ys.end);
                let sh = sy1 - sy0;
                let mut local = vec![smallvec::SmallVec::<[f32; 2]>::new(); w * sh];
                let mut local_tests = 0u64;
                for ti in bin {
                    let pt = &projected[ti as usize];
                    let ry0 = pt.y0.max(sy0);
                    let ry1 = pt.y1.min(sy1 - 1);
                    for y in ry0..=ry1 {
                        let scan = row_range([pt.u, pt.v, pt.t], y, pt.x0, pt.x1);
                        local_tests += scan.size_hint().0 as u64 + 1;
                        if local_tests > 320_000_000 {
                            return Err("STL 投影过密，请提高采样间距".into());
                        }
                        let row_off = (y - sy0) * w;
                        for x in scan {
                            let p = glam::dvec2(x as f64, y as f64) - pt.u;
                            let f = p.perp_dot(pt.t - pt.u) / pt.det;
                            let g = (pt.v - pt.u).perp_dot(p) / pt.det;
                            if f >= 0. && g >= 0. && f + g <= 1. {
                                let ray = &mut local[row_off + x - xs.start];
                                if ray.len() >= 64 {
                                    return Err("STL 局部分层超过 32 层".into());
                                }
                                ray.push(
                                    ((pt.a.z + (pt.b.z - pt.a.z) * f + (pt.c.z - pt.a.z) * g)
                                        as f32)
                                        .clamp(-height, 0.),
                                );
                            }
                        }
                    }
                }
                for (i, ray) in local.iter_mut().enumerate() {
                    let (x, y) = (i % w + xs.start, i / w + sy0);
                    pair_hits(ray);
                    if !ray.len().is_multiple_of(2) {
                        return Err(format!(
                            "STL 射线交点未配对，网格 ({x}, {y})。请检查模型是否封闭"
                        ));
                    }
                }
                Ok((local, local_tests))
            })
            .collect();
        let strip_results = strip_results?;
        let total_tests: u64 = strip_results.iter().map(|(_, t)| *t).sum();
        if total_tests > 320_000_000 {
            return Err("STL 投影过密，请提高采样间距".into());
        }
        let mut combined = Vec::with_capacity(w * h);
        for (mut s, _) in strip_results {
            combined.append(&mut s);
        }
        combined
    } else {
        let mut rays = vec![smallvec::SmallVec::<[f32; 2]>::new(); w * h];
        let mut tests = 0u64;
        for tri in triangles {
            let [a, b, c] = tri.map(|p| (p - offset).as_dvec3());
            let [u, v, t] = [a, b, c].map(|p| {
                (p.truncate() - stock.origin.as_dvec2()) / stock.exact_step
                    - (glam::DVec2::splat(0.5) + jitter)
            });
            let det = (v - u).perp_dot(t - u);
            if det.abs() < 1e-13 {
                continue;
            }
            let lo = u.min(v).min(t).ceil();
            let hi = u.max(v).max(t).floor();
            let (x0, y0, x1, y1) = (
                (lo.x as usize).max(xs.start),
                (lo.y as usize).max(ys.start),
                (hi.x as usize).min(xs.end - 1),
                (hi.y as usize).min(ys.end - 1),
            );
            if x0 > x1 || y0 > y1 {
                continue;
            }
            for y in y0..=y1 {
                let scan = row_range([u, v, t], y, x0, x1);
                tests += scan.size_hint().0 as u64 + 1;
                if tests > 320_000_000 {
                    return Err("STL 投影过密，请提高采样间距".into());
                }
                for x in scan {
                    let p = glam::dvec2(x as f64, y as f64) - u;
                    let f = p.perp_dot(t - u) / det;
                    let g = (v - u).perp_dot(p) / det;
                    if f >= 0. && g >= 0. && f + g <= 1. {
                        let ray = &mut rays[(y - ys.start) * w + x - xs.start];
                        if ray.len() >= 64 {
                            return Err("STL 局部分层超过 32 层".into());
                        }
                        ray.push(
                            ((a.z + (b.z - a.z) * f + (c.z - a.z) * g) as f32).clamp(-height, 0.),
                        );
                    }
                }
            }
        }
        for (i, ray) in rays.iter_mut().enumerate() {
            let (x, y) = (i % w + xs.start, i / w + ys.start);
            pair_hits(ray);
            if !ray.len().is_multiple_of(2) {
                return Err(format!(
                    "STL 射线交点未配对，网格 ({x}, {y})。请检查模型是否封闭"
                ));
            }
        }
        rays
    };
    for (i, lo, hi) in wall_samples(triangles, stock, offset)? {
        let (x, y) = (i % stock.cols, i / stock.cols);
        if !xs.contains(&x) || !ys.contains(&y) {
            continue;
        }
        let i = (y - ys.start) * w + x - xs.start;
        trim_wall(&mut rays[i], lo, hi);
        if rays[i].len() > 64 {
            return Err("STL 竖壁区间过多".into());
        }
    }
    Ok(rays)
}
impl Target {
    pub fn encode(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytemuck::cast_slice(&self.heights))
    }
    pub fn decode(stock: &Stock, text: &str, dim: [f32; 3], height: f32) -> Result<Self, String> {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(|_| "目标模型数据损坏")?;
        if bytes.len() != stock.rows * stock.cols * 4 {
            return Err("目标网格不匹配".into());
        }
        let heights: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        if heights.iter().any(|h| !(-height..=0.001).contains(h)) {
            return Err("目标高度异常".into());
        }
        Ok(Self {
            heights,
            size: Vec3::from_array(dim),
            facets: Vec::new(),
        })
    }
}

// For one target point the minimum ball-tip Z is a concave function
// h - r + sqrt(R² - y² - x²). Its midpoint tangent is an upper bound
// throughout an interpolation interval. Impose it on *both* endpoints,
// taking the stricter bound where two intervals share a vertex. For an
// interval crossing the rim, fall back to its maximum instead. Inflate R
// to include XY rounding in the NC output and binary float roundoff.
fn ball_clearance(dx: i32, dy: i32, step: Vec2, r: f32, pad: f32) -> f32 {
    let x = f64::from(dx) * f64::from(step.x);
    let y = f64::from(dy) * f64::from(step.y);
    let c = f64::from(r + pad).powi(2) - y * y;
    let mut bound = f64::NEG_INFINITY;
    for sign in [-1., 1.] {
        let b = x + sign * f64::from(step.x);
        let near = if x * b <= 0. {
            0.
        } else {
            x.abs().min(b.abs())
        };
        if c < near * near {
            continue;
        }
        let f = if c > x * x && c > b * b {
            let mid = (x + b) * 0.5;
            let z = (c - mid * mid).sqrt();
            z + mid * (mid - x) / z
        } else {
            (c - near * near).sqrt()
        };
        bound = bound.max(f);
    }
    (f64::from(r) - bound.max(0.)) as f32
}
