//! Full-depth inspection. A column may have any number of solid intervals.
//! No stock, cut or motion is synthesized from the reference geometry.
use crate::{
    cam::{self, Target},
    program::Tolerance,
    stock::Stock,
    sweep::Span,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rayon::prelude::*;
use serde_json::{json, Value};

pub(crate) fn closed(target: &Target) -> Result<(), String> {
    if target.facets.is_empty() {
        return Err("旧工程仅有高度图，请重新导入封闭 STL".into());
    }
    if target.facets.len() > 750_000 {
        return Err("超过实体拓扑核查上限 75 万面，请简化 STL".into());
    }
    // Every directed edge needs exactly one opposite edge. Sort canonicalized
    // undirected edge pairs in parallel instead of building a huge HashSet.
    let mut edges: Vec<([u32; 3], [u32; 3], bool)> = Vec::with_capacity(target.facets.len() * 3);
    for t in &target.facets {
        let [a, b, c] = t.map(|p| p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() }));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u == v {
                return Err("STL 含退化或重复边，无法验收实体".into());
            }
            if u < v {
                edges.push((u, v, false));
            } else {
                edges.push((v, u, true));
            }
        }
    }
    if !edges.len().is_multiple_of(2) {
        return Err("目标曲面未闭合或面朝向不一致".into());
    }
    edges.par_sort_unstable();
    for pair in edges.chunks_exact(2) {
        if pair[0].0 != pair[1].0 || pair[0].1 != pair[1].1 {
            return Err("目标曲面未闭合或面朝向不一致".into());
        }
        if pair[0].2 == pair[1].2 {
            return Err("STL 含退化或重复边，无法验收实体".into());
        }
    }
    for k in (2..edges.len()).step_by(2) {
        if edges[k - 2].0 == edges[k].0 && edges[k - 2].1 == edges[k].1 {
            return Err("STL 含退化或重复边，无法验收实体".into());
        }
    }
    Ok(())
}

// Return A \ B length, and the centre of its largest contiguous interval.
pub(crate) fn difference(a: &[Span], b: &[Span]) -> (f64, f32) {
    let (mut total, mut worst, mut at) = (0., 0., 0.);
    for_gap(a, b, |lo: f32, hi: f32| {
        let dz = (hi - lo).max(0.);
        total += dz as f64;
        if dz > worst {
            worst = dz;
            at = (lo + hi) * 0.5;
        }
    });
    (total, at)
}

fn for_gap(a: &[Span], b: &[Span], mut gap: impl FnMut(f32, f32)) {
    for u in a {
        let mut z = u.lo;
        for v in b {
            if z >= u.hi {
                break;
            }
            if v.hi <= z {
                continue;
            }
            if v.lo > z {
                gap(z, v.lo.min(u.hi));
            }
            z = z.max(v.hi);
        }
        if u.hi > z {
            gap(z, u.hi);
        }
    }
}

fn sampling_offset(stock: &Stock) -> glam::DVec2 {
    glam::dvec2(1.793e-8, 2.371e-8) / stock.exact_step
}

/// Positive stock differences in the same datum as the acceptance report.
/// Keep disjoint intervals separate, including those underneath a roof.
pub(crate) fn excess(target: &Target, stock: &Stock) -> Result<Vec<(glam::Vec2, Span)>, String> {
    let rays = cam::intervals(
        &target.facets,
        stock,
        glam::Vec3::ZERO,
        target.size.z,
        sampling_offset(stock),
    )?;
    let mut out = Vec::new();
    let mut design = crate::stock::Column::new();
    for (i, ray) in rays.iter().enumerate() {
        let (x, y) = (i % stock.cols, i / stock.cols);
        design.clear();
        design.extend(ray.chunks_exact(2).map(|e| Span::new(e[0], e[1])));
        for_gap(stock.cell(x, y), &design, |lo, hi| {
            if hi > lo {
                out.push((stock.center(x, y), Span::new(lo, hi)));
            }
        });
        if out.len() > 2_000_000 {
            return Err("余料分层过多，请简化模型".into());
        }
    }
    Ok(out)
}

/// Localize the *excess* half of outside_band without changing its verdict.
/// The final report still needs every direction and the original blank.
pub(crate) fn rest_regions(
    target: &Target,
    stock: &Stock,
    tol: &Tolerance,
) -> Result<Value, String> {
    closed(target)?;
    let idx = crate::ball_cam::BallIndex::build(&target.facets);
    let gaps = excess(target, stock)?;
    let limit = tol.left_mm as f64;
    let mut regions = Vec::new();
    let mut columns = 0;
    let mut i = 0;
    while i < gaps.len() {
        let xy = gaps[i].0;
        let begin = i;
        let mut length = 0.;
        while i < gaps.len() && gaps[i].0 == xy {
            length += (gaps[i].1.hi - gaps[i].1.lo) as f64;
            i += 1;
        }
        if length <= limit {
            continue;
        }
        let band = idx.band(xy.x as f64, xy.y as f64, limit);
        let previous = regions.len();
        for (_, span) in &gaps[begin..i] {
            let mut bottom = span.lo as f64;
            let top = span.hi as f64;
            for &(lo, hi) in &band {
                if lo > bottom && top > bottom {
                    regions.push([xy.x as f64, xy.y as f64, bottom, lo.min(top)]);
                }
                bottom = bottom.max(hi);
            }
            if bottom < top {
                regions.push([xy.x as f64, xy.y as f64, bottom, top]);
            }
        }
        if regions.len() > 200_000 {
            return Err("带外余料区间过多，请缩小任务范围".into());
        }
        columns += usize::from(previous != regions.len());
    }
    Ok(json!({"columns":columns,"spans":regions,"left_mm":limit}))
}

/// Vertical plane through the centres of one row or column of the Z stock.
/// Report the stock itself and both signed differences, including cavities.
/// Each strip has a horizontal cell index and two Z boundaries, in mm.
pub(crate) fn section(
    target: &Target,
    stock: &Stock,
    plane: &str,
    index: usize,
) -> Result<Value, String> {
    let (xs, ys, dim) = match plane {
        "xz" if index < stock.rows => (0..stock.cols, index..index + 1, 0),
        "yz" if index < stock.cols => (index..index + 1, 0..stock.rows, 1),
        _ => return Err("剖面方向或位置无效".into()),
    };
    if target.facets.is_empty() {
        return Err("需要三维设计模型".into());
    }
    let rays = cam::interval_region(
        &target.facets,
        stock,
        glam::Vec3::ZERO,
        target.size.z,
        sampling_offset(stock),
        xs.clone(),
        ys.clone(),
    )?;
    let mut columns = Vec::with_capacity(rays.len());
    let (mut extra, mut missing) = (0., 0.);
    let mut design = crate::stock::Column::new();
    for (i, ray) in rays.iter().enumerate() {
        let (x, y) = (xs.start + i % xs.len(), ys.start + i / xs.len());
        let cut = stock.cell(x, y);
        design.clear();
        design.extend(ray.chunks_exact(2).map(|s| Span::new(s[0], s[1])));
        let mut surplus = Vec::new();
        let mut short = Vec::new();
        for_gap(cut, &design, |a, b| {
            surplus.push([a, b]);
            extra += (b - a) as f64;
        });
        for_gap(&design, cut, |a, b| {
            short.push([a, b]);
            missing += (b - a) as f64;
        });
        let actual = cut.iter().map(|s| [s.lo, s.hi]).collect::<Vec<_>>();
        columns.push(json!([actual, surplus, short]));
    }
    let step = stock.exact_step[dim];
    Ok(
        json!({"plane":plane,"index":index,"position":stock.center(xs.start,ys.start)[1-dim],
        "origin":stock.origin[dim],"pitch":step,"floor":stock.floor,"columns":columns,
        "extra_mm2":extra*step,"missing_mm2":missing*step}),
    )
}

pub fn inspect(target: &Target, sim: &crate::sim::Simulation) -> Value {
    if sim.program.flip.is_some_and(|i| sim.next <= i) {
        return json!({"available":false,"passed":false,"reason":"未完成翻面，工件尚在背面坐标系"});
    }
    report(target, &sim.stock, sim.blank(), &sim.setup.tolerance)
}

/// Intersect at the probe location, independent of cell-centre sampling.
pub fn column(target: &Target, mut xy: glam::Vec2, floor: f32, rear: bool) -> Value {
    if target.facets.is_empty() {
        return Value::Null;
    }
    if rear {
        xy.y = -xy.y;
    }
    let at = xy.as_dvec2() + glam::dvec2(1.793e-8, 2.371e-8);
    let mut ray = cam::Ray::new();
    let mut walls = Vec::new();
    for t in &target.facets {
        let [a, b, c] = t.map(|p| p.as_dvec3());
        let (v, w) = (b - a, c - a);
        let det = v.truncate().perp_dot(w.truncate());
        if det.abs() < 1e-15 {
            if let Some((lo, hi)) = cam::wall_span([a, b, c], xy.as_dvec2()) {
                walls.push(if rear {
                    (floor - hi, floor - lo)
                } else {
                    (lo, hi)
                });
            }
            continue;
        }
        let p = at - a.truncate();
        let l = p.perp_dot(w.truncate()) / det;
        let r = v.truncate().perp_dot(p) / det;
        if l >= 0. && r >= 0. && l + r <= 1. {
            let z = (a.z + l * v.z + r * w.z) as f32;
            ray.push(if rear { floor - z } else { z });
        }
    }
    cam::pair_hits(&mut ray);
    if ray.len() > 64 || !ray.len().is_multiple_of(2) {
        return Value::Null;
    }
    for (lo, hi) in walls {
        cam::trim_wall(&mut ray, lo, hi);
    }
    json!(ray.chunks_exact(2).collect::<Vec<_>>())
}

pub fn report(target: &Target, stock: &Stock, blank: &Stock, limits: &Tolerance) -> Value {
    let jitter = sampling_offset(stock);
    let rays = match closed(target).and_then(|_| {
        cam::intervals(
            &target.facets,
            stock,
            glam::Vec3::ZERO,
            target.size.z,
            jitter,
        )
    }) {
        Ok(r) => r,
        Err(error) => return json!({"available":false,"reason":error,"passed":false}),
    };
    let (mut high, mut deep, mut layers, mut actual_layers) = (0, 0, 0, 0);
    let (mut extra, mut missing, mut shortage, mut wanted, mut actual) = (0., 0., 0., 0., 0.);
    let (mut most, mut least) = (0., 0.);
    // Partition excess by vertical line of sight. An open ray need not
    // admit the cutter or its holder.
    let (mut top, mut bottom, mut open, mut enclosed) = (0., 0., 0., 0.);
    let mut hidden_at = None;
    let mut hidden_peak = 0.;
    let (mut left_at, mut over_at) = (None, None);
    let (w, h) = (stock.cols, stock.rows);
    let stride = w.max(h).div_ceil(220);
    let (mw, mh) = (w.div_ceil(stride), h.div_ceil(stride));
    // Per-tile OR keeps even a single out-of-spec point visible when reduced.
    let mut map = vec![0u8; mw * mh];
    let mut design = crate::stock::Column::new();
    for (i, ray) in rays.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        design.clear();
        design.extend(ray.chunks_exact(2).map(|s| Span::new(s[0], s[1])));
        let cut = stock.cell(x, y);
        let start = blank.cell(x, y);
        if design.is_empty() && start.is_empty() && cut.is_empty() {
            continue;
        }
        wanted += design.iter().map(|s| s.length() as f64).sum::<f64>();
        actual += cut.iter().map(|s| s.length() as f64).sum::<f64>();
        layers = layers.max(design.len());
        actual_layers = actual_layers.max(cut.len());
        let (left, left_z) = difference(cut, &design);
        if left > 0. {
            if let (Some(a), Some(b)) = (design.first(), design.last()) {
                let lo = cut
                    .iter()
                    .map(|q| (q.hi.min(a.lo) - q.lo).max(0.) as f64)
                    .sum::<f64>();
                let hi = cut
                    .iter()
                    .map(|q| (q.hi - q.lo.max(b.hi)).max(0.) as f64)
                    .sum::<f64>();
                bottom += lo;
                top += hi;
                let hidden = (left - hi - lo).max(0.);
                enclosed += hidden;
                if hidden > hidden_peak {
                    hidden_peak = hidden;
                    let mut interior = crate::stock::Column::new();
                    interior.extend(
                        cut.iter()
                            .map(|p| Span::new(p.lo.max(a.lo), p.hi.min(b.hi)))
                            .filter(|p| p.lo < p.hi),
                    );
                    hidden_at = Some(
                        stock
                            .center(x, y)
                            .extend(difference(&interior, &design).1)
                            .to_array(),
                    );
                }
            } else {
                open += left;
            }
        }
        let (over, over_z) = difference(&design, cut);
        shortage += difference(&design, start).0;
        extra += left;
        missing += over;
        let bin = &mut map[(mh - 1 - y / stride) * mw + x / stride];
        *bin |= if design.is_empty() { 1 } else { 2 };
        if left > limits.left_mm as f64 {
            high += 1;
            *bin |= 4;
        }
        if over > limits.over_mm as f64 {
            deep += 1;
            *bin |= 8;
        }
        if left > most {
            most = left;
            left_at = Some(stock.center(x, y).extend(left_z).to_array());
        }
        if over > least {
            least = over;
            over_at = Some(stock.center(x, y).extend(over_z).to_array());
        }
    }
    let area = stock.step.x as f64 * stock.step.y as f64;
    if wanted <= 0. {
        return json!({"available":false,"passed":false,"reason":"未采到目标实体区间，请加密网格"});
    }
    let good = (stock.removed - (missing - shortage).max(0.) * area).max(0.);
    let needed = good + extra * area;
    let coverage = if needed > 1e-9 {
        100. * good / needed
    } else {
        100.
    };
    json!({"available":true,"passed":high==0 && deep==0,"high":high,"deep":deep,
        "columns":w*h,"layers":layers,"stock_layers":actual_layers,"step":stock.step.to_array(),
        "target_mm3":wanted*area,"stock_mm3":actual*area,
        "access":{"top_mm3":top*area,"bottom_mm3":bottom*area,"open_mm3":open*area,"enclosed_mm3":enclosed*area,"hidden_at":hidden_at,"hidden_peak":hidden_peak},
        "residual_mm3":extra*area,"missing_mm3":missing*area,"blank_shortfall_mm3":shortage*area,
        "coverage_pct":coverage,"max_left":most,"max_over":least,"left_at":left_at,"over_at":over_at,
        "map":{"width":mw,"height":mh,"values":STANDARD.encode(map)}})
}

/// Check whether any excess or missing span on a single ray falls outside the
/// exact 3D tolerance ball of the target triangle shell.
pub(crate) fn outside_band(
    idx: &crate::ball_cam::BallIndex,
    xy: glam::DVec2,
    cut: &[Span],
    shape: &[Span],
    limits: [f64; 2],
) -> [bool; 2] {
    let mut out = [false; 2];
    for (k, (a, b)) in [(cut, shape), (shape, cut)].into_iter().enumerate() {
        if difference(a, b).0 <= limits[k] {
            continue;
        }
        let band = idx.band(xy.x, xy.y, limits[k]);
        for_gap(a, b, |lo, hi| {
            if !band.iter().any(|&(p, q)| p <= lo as f64 && q >= hi as f64) {
                out[k] = true;
            }
        });
    }
    out
}

/// Recheck flagged main-grid spans against the actual triangular surface.
/// Retains the original directional counts alongside the 3D surface-band verdict.
pub(crate) fn band_review(
    target: &Target,
    stock: &Stock,
    tol: &Tolerance,
    original: &Value,
) -> Value {
    let idx = crate::ball_cam::BallIndex::build(&target.facets);
    band_review_with_index(target, &idx, stock, tol, original)
}

pub(crate) fn band_review_with_index(
    target: &Target,
    idx: &crate::ball_cam::BallIndex,
    stock: &Stock,
    tol: &Tolerance,
    original: &Value,
) -> Value {
    use rayon::prelude::*;
    let counts = ["high", "deep"].map(|name| original[name].as_u64().unwrap_or(0));
    let result = |outside: [u64; 2], unresolved: [u64; 2]| {
        json!({
            "rays":counts, "outside":outside, "unresolved":unresolved,
            "inside":[counts[0].saturating_sub(outside[0]+unresolved[0]),counts[1].saturating_sub(outside[1]+unresolved[1])],
            "passed":outside==[0,0] && unresolved==[0,0]
        })
    };
    if counts == [0, 0] {
        return result([0, 0], [0, 0]);
    }
    let Ok(rays) = cam::intervals(
        &target.facets,
        stock,
        glam::Vec3::ZERO,
        target.size.z,
        sampling_offset(stock),
    ) else {
        return result([0, 0], counts);
    };
    let limits = [tol.left_mm as f64, tol.over_mm as f64];
    let stats = rays
        .par_iter()
        .enumerate()
        .map(|(i, ray)| {
            let (x, y) = (i % stock.cols, i / stock.cols);
            let shape: crate::stock::Column =
                ray.chunks_exact(2).map(|v| Span::new(v[0], v[1])).collect();
            let cut = stock.cell(x, y);
            let mut n = [0u64; 4];
            let flagged = [
                difference(cut, shape.as_slice()).0 > limits[0],
                difference(shape.as_slice(), cut).0 > limits[1],
            ];
            if flagged[0] || flagged[1] {
                n[0] = u64::from(flagged[0]);
                n[1] = u64::from(flagged[1]);
                let out = outside_band(idx, stock.center(x, y).as_dvec2(), cut, &shape, limits);
                n[2] = u64::from(out[0]);
                n[3] = u64::from(out[1]);
            }
            n
        })
        .reduce(|| [0; 4], |u, v| std::array::from_fn(|i| u[i] + v[i]));
    if stats[..2] != counts {
        return result([0, 0], counts);
    }
    result([stats[2], stats[3]], [0, 0])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_regions_do_not_cancel() {
        let a = [Span::new(-10., -8.), Span::new(-4., 0.)];
        let b = [Span::new(-10., -6.), Span::new(-2., 0.)];
        assert_eq!(difference(&a, &b), (2., -3.));
        assert_eq!(difference(&b, &a), (2., -7.));
        assert_eq!(difference(&a, &a).0, 0.);
        assert_eq!(difference(&a, &[]).0, 6.);
    }
    #[test]
    fn blind_cavities_are_distinguished_from_open_stock() {
        // A floating test box leaves one mm accessible at each external face.
        let setup = crate::program::Setup {
            width: 10.,
            depth: 10.,
            height: 8.,
            round: false,
            ..Default::default()
        };
        let grid = Stock::new(&setup);
        let mut facets = Vec::new();
        for (lo, hi) in [(-7., -6.), (-3., -1.)] {
            let corners: [glam::Vec3; 8] = std::array::from_fn(|i| {
                glam::vec3(
                    if i & 1 == 0 { -5. } else { 5. },
                    if i & 2 == 0 { -5. } else { 5. },
                    if i < 4 { lo } else { hi },
                )
            });
            for [a, b, c, d] in [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [1, 3, 7, 5],
                [3, 2, 6, 7],
                [2, 0, 4, 6],
            ] {
                facets.push([corners[a], corners[b], corners[c]]);
                facets.push([corners[a], corners[c], corners[d]]);
            }
        }
        let target = Target {
            facets,
            heights: vec![],
            size: glam::vec3(10., 10., 8.),
        };
        let v = report(&target, &grid, &grid, &setup.tolerance);
        assert_eq!(v["residual_mm3"], 500.);
        assert_eq!(v["access"]["enclosed_mm3"], 300.);
        assert_eq!(v["access"]["top_mm3"], 100.);
        assert_eq!(v["access"]["bottom_mm3"], 100.);
        for plane in ["xz", "yz"] {
            let section = section(&target, &grid, plane, 1).unwrap();
            assert_eq!(
                section["columns"][0],
                json!([[[-8., 0.]], [[-8., -7.], [-6., -3.], [-1., 0.]], []])
            );
            assert_eq!(section["extra_mm2"], 50.);
            assert_eq!(section["missing_mm2"], 0.);
        }
        assert!(section(&target, &grid, "xz", grid.rows).is_err());
        assert!(section(&target, &grid, "zz", 0).is_err());
    }
}
