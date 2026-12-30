//! Local independent Z dexel replays. Each window starts at the physical
//! blank. CAD only selects windows and supplies the acceptance intervals.
use crate::{
    cam::{self, Target},
    metrology,
    program::Tolerance,
    sim::Simulation,
    solid,
    stock::{Column, Stock},
    sweep::Span,
};
use glam::{dvec2, Vec2, Vec3};
use rayon::prelude::*;
use serde_json::{json, Value};

const BLOCK: usize = 16;
mod micro;
pub(crate) use micro::micro;
const MAX_RAYS: usize = 1_600_000;
type Face = [Vec3; 3];

#[derive(Default)]
struct Region {
    score: usize,
    moves: Vec<usize>,
    cuts: Vec<u32>,
    faces: Vec<u32>,
    coarse: f64,
    missing: f64,
}

#[derive(Default)]
struct Measure {
    rays: usize,
    before: Option<Box<Measure>>,
    removed: Vec<(usize, f64)>,
    high: usize,
    deep: usize,
    out_high: usize,
    out_deep: usize,
    left: f64,
    over: f64,
    peak_left: (f64, Vec3),
    examples: Vec<[f32; 3]>,
    peak_over: (f64, Vec3),
}
fn design(ray: &cam::Ray) -> Column {
    ray.chunks_exact(2).map(|a| Span::new(a[0], a[1])).collect()
}
fn rays(grid: &Stock, triangles: &[Face]) -> Result<Vec<cam::Ray>, String> {
    cam::intervals(
        triangles,
        grid,
        Vec3::ZERO,
        -grid.floor,
        dvec2(1.793e-8, 2.371e-8) / grid.exact_step,
    )
}
impl Measure {
    fn add(&mut self, grid: &Stock, target: &[cam::Ray], faces: &[Face], tol: &Tolerance) {
        let area = grid.exact_step.x * grid.exact_step.y;
        let limits = [tol.left_mm as f64, tol.over_mm as f64];
        let mut local_idx: Option<crate::ball_cam::BallIndex> = None;
        for (i, r) in target.iter().enumerate() {
            let (x, y) = (i % grid.cols, i / grid.cols);
            let stock = grid.cell(x, y);
            let shape = design(r);
            let (a, z) = solid::difference(stock, &shape);
            let (b, w) = solid::difference(&shape, stock);
            self.rays += 1;
            let f_hi = a > limits[0];
            let f_lo = b > limits[1];
            self.high += usize::from(f_hi);
            self.deep += usize::from(f_lo);
            if f_hi || f_lo {
                let idx = local_idx.get_or_insert_with(|| crate::ball_cam::BallIndex::build(faces));
                let out =
                    solid::outside_band(idx, grid.center(x, y).as_dvec2(), stock, &shape, limits);
                if out[0] && self.examples.len() < 256 {
                    self.examples.push(grid.center(x, y).extend(z).to_array());
                }
                self.out_high += usize::from(out[0]);
                self.out_deep += usize::from(out[1]);
            }
            self.left += a * area;
            self.over += b * area;
            if a > self.peak_left.0 {
                self.peak_left = (a, grid.center(x, y).extend(z));
            }
            if b > self.peak_over.0 {
                self.peak_over = (b, grid.center(x, y).extend(w));
            }
        }
    }
}

pub(crate) fn report(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
) -> Result<Value, String> {
    let cuts = metrology::executed_cuts(sim);
    report_with_cuts(sim, target, stl, &cuts)
}
pub(crate) fn report_with_cuts(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    cuts: &[crate::sweep::Sweep],
) -> Result<Value, String> {
    replay::<4>(sim, target, stl, cuts, None)
}

fn replay<const FACTOR: usize>(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    cuts: &[crate::sweep::Sweep],
    first: Option<usize>,
) -> Result<Value, String> {
    if sim.blocked.is_some() || sim.next != sim.program.moves.len() {
        return Err("需完成全程校验".into());
    }
    solid::closed(target)?;
    let stock = &sim.stock;
    let setup = &sim.setup;
    let preform = if sim.custom {
        if !crate::workpieces::is_plate(sim, stl) {
            return Err("缺少连续毛坯几何，不能推算子网格".into());
        }
        Some(Target::read(
            include_bytes!("../../cad/advanced/models/plate/preform.stl"),
            setup,
            sim.blank(),
        )?)
    } else {
        None
    };
    let (nx, ny) = (stock.cols.div_ceil(BLOCK), stock.rows.div_ceil(BLOCK));
    let mut regions: Vec<_> = (0..nx * ny).map(|_| Region::default()).collect();
    let tol = &setup.tolerance;
    let (order, hot) = if let Some(start) = first {
        let order = micro::tiles(sim, start, &mut regions, nx, ny, FACTOR)?;
        let hot = order.len();
        (order, hot)
    } else {
        // Score both the acceptance errors and changes in layer count / height.
        // This also selects vertical walls even when coarse columns happen to pass.
        let coarse = rays(stock, &target.facets)?;
        let cell_area = stock.exact_step.x * stock.exact_step.y;
        for (i, ray) in coarse.iter().enumerate() {
            let (x, y) = (i % stock.cols, i / stock.cols);
            let k = y / BLOCK * nx + x / BLOCK;
            let actual = stock.cell(x, y);
            let planned = design(ray);
            let a = solid::difference(actual, &planned).0;
            let b = solid::difference(&planned, actual).0;
            let r = &mut regions[k];
            r.coarse += a * cell_area;
            r.missing += b * cell_area;
            if b > tol.over_mm as f64 {
                r.score += 4096;
            }
            if a > tol.left_mm as f64 {
                r.score += 8;
            }
            if actual.len() > 1 || planned.len() > 1 {
                r.score += 2;
            }
            for (u, v) in [(x.wrapping_sub(1), y), (x, y.wrapping_sub(1))] {
                if u >= stock.cols || v >= stock.rows {
                    continue;
                }
                let neighbour = stock.cell(u, v);
                let other = &coarse[v * stock.cols + u];
                if neighbour.len() != actual.len()
                    || ray.len() != other.len()
                    || neighbour.iter().zip(actual).any(|(p, q)| {
                        (p.lo - q.lo).abs().max((p.hi - q.hi).abs()) > setup.pitch * 0.5
                    })
                    || ray
                        .iter()
                        .zip(other)
                        .any(|(p, q)| (p - q).abs() > setup.pitch * 0.5)
                {
                    regions[k].score += 3;
                    let n = v / BLOCK * nx + u / BLOCK;
                    if n != k {
                        regions[n].score += 3;
                    }
                }
            }
        }
        drop(coarse);
        let mut order: Vec<_> = (0..regions.len()).collect();
        order.sort_by_key(|&k| {
            (
                std::cmp::Reverse(regions[k].score),
                k.wrapping_mul(2654435761) % (nx * ny + 1),
            )
        });
        let hot = regions.iter().filter(|r| r.score > 0).count();
        let cap = MAX_RAYS / (BLOCK * FACTOR).pow(2);
        // A few quiet windows, spread across the workpiece, act as controls.
        if hot > cap * 9 / 10 && hot < order.len() {
            let mut quiet = order.split_off(hot);
            quiet.truncate(cap / 10);
            order.truncate(cap - quiet.len());
            order.extend(quiet);
        }
        order.truncate(cap);
        (order, hot)
    };
    let mut selected = vec![false; nx * ny];
    for &k in &order {
        selected[k] = true;
    }
    let mut refs = 0usize;
    let face_pad = tol.left_mm.max(tol.over_mm) + 0.001;
    let mut index = |lo: Vec2, hi: Vec2, id: usize, face: bool| -> Result<(), String> {
        let extent = stock.step * BLOCK as f32;
        let pad = if face { face_pad } else { 0.0001 };
        let grid = |xy: Vec2| ((xy - stock.origin) / extent).floor().as_uvec2();
        let l = grid(lo - Vec2::splat(pad));
        let h = grid(hi + Vec2::splat(pad));
        for y in l.y as usize..=(h.y as usize).min(ny - 1) {
            for x in l.x as usize..=(h.x as usize).min(nx - 1) {
                let k = y * nx + x;
                if !selected[k] {
                    continue;
                }
                refs += 1;
                if refs > 24_000_000 {
                    return Err("局部加密索引超过容量".into());
                }
                let reg = &mut regions[k];
                if face {
                    reg.faces.push(id as u32);
                } else {
                    reg.cuts.push(id as u32);
                }
            }
        }
        Ok(())
    };
    for (i, &[a, b, c]) in target.facets.iter().enumerate() {
        index(
            a.min(b).min(c).truncate(),
            a.max(b).max(c).truncate(),
            i,
            true,
        )?;
    }
    for (i, s) in cuts.iter().enumerate() {
        index(s.min.truncate(), s.max.truncate(), i, false)?;
    }
    let mut used = vec![false; cuts.len()];
    for &k in &order {
        for &cid in &regions[k].cuts {
            used[cid as usize] = true;
        }
    }
    let prepped: Vec<Option<crate::sweep::PreparedSweep>> = cuts
        .par_iter()
        .zip(&used)
        .map(|(s, &u)| u.then(|| s.prepare()))
        .collect();
    let pitch = stock.exact_step / FACTOR as f64;
    let mut m = Measure::default();
    let mut coarse_left = 0.;
    let mut coarse_over = 0.;
    let mut totals = micro::Totals::default();
    // Compute whole-motion loads only after every disjoint tile contributes.
    let batch = if first.is_some() {
        micro::BATCH
    } else {
        order.len().max(1)
    };
    for keys in order.chunks(batch) {
        let windows: Vec<Measure> = keys
            .par_iter()
            .map(|&k| -> Result<Measure, String> {
                let r = &regions[k];
                let (x0, y0) = (k % nx * BLOCK, k / nx * BLOCK);
                let mut local = setup.clone();
                local.width = ((stock.cols - x0).min(BLOCK) * FACTOR) as f32;
                local.depth = ((stock.rows - y0).min(BLOCK) * FACTOR) as f32;
                local.pitch = 1.;
                local.round = false;
                let mut grid = Stock::new(&local);
                grid.origin = (stock.origin.as_dvec2()
                    + dvec2(x0 as f64, y0 as f64) * stock.exact_step)
                    .as_vec2();
                grid.exact_step = pitch;
                grid.step = pitch.as_vec2();
                let origin = grid.origin.as_dvec2();
                let cols = grid.cols;
                if setup.round || preform.is_some() {
                    let blank = preform
                        .as_ref()
                        .map(|b| rays(&grid, &b.facets))
                        .transpose()?;
                    let filled = grid.fill_projection(|x, y, col| {
                        if let Some(ref model) = blank {
                            *col = design(&model[y * cols + x]);
                        } else if (origin + (dvec2(x as f64, y as f64) + 0.5) * pitch)
                            .as_vec2()
                            .length()
                            <= setup.width * 0.5
                        {
                            col.push(Span::new(-setup.height, 0.));
                        }
                        Ok(())
                    });
                    // Windows outside the circular stock can legitimately be empty.
                    if grid.initial != 0. {
                        filled?;
                    }
                }
                grid.replay_window_prepped(
                    r.cuts
                        .iter()
                        .map(|&i| (&cuts[i as usize], prepped[i as usize].as_ref().unwrap())),
                );
                let faces: Vec<_> = r.faces.iter().map(|&i| target.facets[i as usize]).collect();
                let mut local = Measure::default();
                let design_rays = rays(&grid, &faces)?;
                if let Some(start) = first {
                    let mut before = Measure::default();
                    before.add(&grid, &design_rays, &faces, tol);
                    local.before = Some(Box::new(before));
                    micro::apply(sim, start, r, &mut grid, &mut local)?;
                }
                local.add(&grid, &design_rays, &faces, tol);
                Ok(local)
            })
            .collect::<Result<_, _>>()?;
        if let Some(start) = first {
            totals.add(&windows, sim.program.moves.len() - start)?;
        }
        for (v, k) in windows.iter().zip(keys) {
            coarse_left += regions[*k].coarse;
            coarse_over += regions[*k].missing;
            m.rays += v.rays;
            m.high += v.high;
            m.deep += v.deep;
            let remaining = 256 - m.examples.len();
            m.examples.extend(v.examples.iter().take(remaining));
            m.out_high += v.out_high;
            m.out_deep += v.out_deep;
            m.left += v.left;
            m.over += v.over;
            if v.peak_left.0 > m.peak_left.0 {
                m.peak_left = v.peak_left;
            }
            if v.peak_over.0 > m.peak_over.0 {
                m.peak_over = v.peak_over;
            }
        }
    }
    if let Some(start) = first {
        return micro::finish(sim, target, start, totals, &m, pitch);
    }
    let total = regions.iter().map(|r| r.coarse).sum::<f64>();
    let missing = regions.iter().map(|r| r.missing).sum::<f64>();
    let at = |(d, p): (f64, Vec3)| (d > 0.).then_some(p.to_array());
    Ok(
        json!({"rays":m.rays,"step":pitch.to_array(),"factor":FACTOR,
        "excess_examples":m.examples,"tiles":order.len(),"all_tiles":nx*ny,"hot":hot,
        "hot_checked":order.iter().filter(|&&k|regions[k].score>0).count(),
        "area_pct":100.*m.rays as f64/(stock.cols*stock.rows*FACTOR*FACTOR) as f64,
        "high":m.high,"deep":m.deep,"passed":m.high==0 && m.deep==0,
        "outside":[m.out_high,m.out_deep],"band_passed":m.out_high==0 && m.out_deep==0,
        "max_left":m.peak_left.0,"left_at":at(m.peak_left),"max_over":m.peak_over.0,"over_at":at(m.peak_over),
        "sample_left_mm3":m.left,"sample_missing_mm3":m.over,
        "residual_mm3":(total-coarse_left).max(0.)+m.left,
        "missing_mm3":(missing-coarse_over).max(0.)+m.over}),
    )
}
