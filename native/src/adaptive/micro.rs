//! Mandatory independent replay of a terminal micro-tool operation. No tile
//! ranking or subsampling. Starting from a coarse IPW would alias the nose.
use super::*;
use crate::{program::Motion, sweep};
const MAX_MICRO_RAYS: usize = 6_400_000;
pub(super) const BATCH: usize = MAX_MICRO_RAYS / (BLOCK * 10 * BLOCK * 10);
const LIMIT_UM: f64 = 20.;

pub(crate) fn micro(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    cuts: &[sweep::Sweep],
) -> Result<Value, String> {
    let moves = &sim.program.moves;
    let uses = |m: &Motion| sim.setup.tools[m.tool].is_micro();
    let first = moves.iter().position(uses).ok_or("未执行微刀")?;
    if sim.custom
        || sim.program.flip.is_some_and(|k| first <= k)
        || !moves.range(first..moves.len()).all(uses)
    {
        return Err("微刀仅支持原始毛坯、末次翻面后的连续末工序".into());
    }
    // Same ordered filter as the complete metrology replay, including
    // rotating endpoint envelopes. No guess from the count of NC lines.
    let tail = metrology::executed_range(sim, first);
    let prefix = cuts
        .len()
        .checked_sub(tail.len())
        .ok_or("微刀扫掠序列不完整")?;
    if tail.is_empty()
        || !cuts[prefix..].iter().zip(&tail).all(|(a, b)| {
            a.start == b.start && a.axis == b.axis && a.delta == b.delta && a.r == b.r
        })
    {
        return Err("微刀扫掠未匹配".into());
    }
    replay::<10>(sim, target, stl, &cuts[..prefix], Some(first))
}

fn local_setup(sim: &Simulation) -> crate::program::Setup {
    let mut s = sim.setup.clone();
    s.pitch = 0.025;
    s
}
fn parts(s: &crate::program::Setup, m: &Motion) -> ([(sweep::Sweep, &'static str); 6], bool) {
    let mut bodies = sweep::bodies(s, m, m.to);
    let cut = (1..=3).contains(&m.kind) && m.rpm > 0.;
    if !cut {
        bodies[0].0 = Stock::travel_guard(s, m, m.to, &bodies[0].0);
    }
    (bodies, cut)
}
// A long tilted spindle may have an AABB overlapping most of the table.
// Reject a window only when the entire blank prism and the swept cylinder
// have disjoint projections. The same certificate covers rapid links.
fn separated(s: &sweep::Sweep, center: Vec3, half: Vec3) -> bool {
    let u = s.axis;
    let side = Vec3::new(-u.y, u.x, 0.).normalize_or_zero();
    let radial = u.cross(side);
    let travel_normal = u.cross(s.delta).normalize_or_zero();
    for axis in [u, side, radial, travel_normal] {
        let projection = axis.dot(u);
        let radius = if s.ball {
            s.r
        } else {
            s.r * axis.cross(u).length()
        };
        let start = axis.dot(s.start - center);
        let delta = axis.dot(s.delta);
        let end = projection * s.len;
        let extent = half.dot(axis.abs()) + radius + 0.001;
        if start + delta.min(0.) + end.min(0.) > extent
            || start + delta.max(0.) + end.max(0.) < -extent
        {
            return true;
        }
    }
    false
}

pub(super) fn tiles(
    sim: &Simulation,
    first: usize,
    regions: &mut [Region],
    nx: usize,
    ny: usize,
    factor: usize,
) -> Result<Vec<usize>, String> {
    let stock = &sim.stock;
    let setup = local_setup(sim);
    let extent = stock.step * BLOCK as f32;
    let grid = |xy: Vec2| ((xy - stock.origin) / extent).floor().as_uvec2();
    let mut refs = 0usize;
    for (i, m) in sim
        .program
        .moves
        .range(first..sim.program.moves.len())
        .enumerate()
    {
        let (bodies, cut) = parts(&setup, m);
        let mut mark = |s: &sweep::Sweep| -> Result<(), String> {
            if s.min.z >= 0. || s.max.z < stock.floor {
                return Ok(());
            }
            let lo = grid(s.min.truncate() - Vec2::splat(0.0001));
            let hi = grid(s.max.truncate() + Vec2::splat(0.0001));
            for y in lo.y as usize..=(hi.y as usize).min(ny - 1) {
                for x in lo.x as usize..=(hi.x as usize).min(nx - 1) {
                    let xy = stock.origin + (glam::vec2(x as f32, y as f32) + 0.5) * extent;
                    let half = extent.extend(-stock.floor) * 0.5;
                    let outside = (xy.abs() - half.truncate()).max(Vec2::ZERO);
                    if (setup.round && outside.length() > setup.width * 0.5 + 0.001)
                        || separated(s, xy.extend(stock.floor * 0.5), half)
                    {
                        continue;
                    }
                    let region = &mut regions[y * nx + x];
                    if region.moves.last() != Some(&i) {
                        refs += 1;
                        if refs > 2_000_000 {
                            return Err("微刀区域索引超过容量".into());
                        }
                        region.moves.push(i);
                    }
                }
            }
            Ok(())
        };
        for (body, _) in &bodies {
            mark(body)?;
        }
        if cut && m.from.axis().distance_squared(m.to.axis()) > 1e-12 {
            for p in [m.from, m.to] {
                mark(&sweep::Sweep::cutter(p, p, &setup.tools[m.tool]))?;
            }
        }
    }
    let order: Vec<_> = (0..regions.len())
        .filter(|&k| !regions[k].moves.is_empty())
        .collect();
    if order.is_empty()
        || (!sim.program.moves.segmented()
            && order.len() * (BLOCK * factor).pow(2) > MAX_MICRO_RAYS)
    {
        return Err("微刀窗口为空或全覆盖超过容量，不能降采样".into());
    }
    Ok(order)
}
pub(super) fn apply(
    sim: &Simulation,
    first: usize,
    region: &Region,
    grid: &mut Stock,
    result: &mut Measure,
) -> Result<(), String> {
    let setup = local_setup(sim);

    for &i in &region.moves {
        let m = &sim.program.moves[first + i];
        let (bodies, cut) = parts(&setup, m);
        for (body, name) in &bodies[usize::from(cut)..] {
            if grid.stock_hits(body, 0.00001, false) {
                return Err(format!("微刀局部库存第 {} 行 {} 干涉", m.line, name));
            }
        }
        if !cut {
            continue;
        }
        let before = grid.removed;
        let mut subtract =
            |s: &sweep::Sweep| grid.replay_window_prepped(std::iter::once((s, &s.prepare())));
        subtract(&bodies[0].0);
        if m.from.axis().distance_squared(m.to.axis()) > 1e-12 {
            for p in [m.from, m.to] {
                subtract(&sweep::Sweep::cutter(p, p, &setup.tools[m.tool]));
            }
        }
        if grid.removed > before {
            result.removed.push((i, grid.removed - before));
        }
    }
    Ok(())
}
#[derive(Default)]
pub(super) struct Totals {
    removed: Vec<f64>,
    before: Measure,
    pub batches: Vec<Value>,
    tiles: usize,
}
impl Totals {
    pub(super) fn add(&mut self, windows: &[Measure], count: usize) -> Result<(), String> {
        let rays = windows.iter().map(|w| w.rays).sum::<usize>();
        if rays == 0 || rays > MAX_MICRO_RAYS {
            return Err("微刀窗口批次超过预算".into());
        }
        self.batches
            .push(json!({"start":self.tiles,"tiles":windows.len(),"rays":rays}));
        self.tiles += windows.len();
        self.removed.resize(count, 0.);
        for w in windows {
            let b = w.before.as_ref().ok_or("缺少微刀前置库存")?;
            self.before.out_high += b.out_high;
            self.before.out_deep += b.out_deep;
            self.before.over += b.over;
            self.before.left += b.left;
            for &(i, v) in &w.removed {
                self.removed[i] += v;
            }
        }
        Ok(())
    }
}
pub(super) fn finish(
    sim: &Simulation,
    target: &Target,
    first: usize,
    totals: Totals,
    after: &Measure,
    pitch: glam::DVec2,
) -> Result<Value, String> {
    let tail = sim.program.moves.range(first..sim.program.moves.len());
    let Totals {
        removed,
        before,
        batches,
        tiles,
    } = totals;
    let mut flex = 0_f64;
    let mut load = 0_f64;
    let mut at = 0;
    let mut force = 0.;
    // Diagnostic only. Preserve the hottest interpolation of every loaded
    // NC line so the planner can retime just the new suffix and replay it.
    let mut hot_lines = std::collections::BTreeMap::<usize, f64>::new();
    let mut total = 0.;
    let links = crate::links::runs(sim, first, Some(&removed));
    for (m, volume) in tail.zip(removed) {
        if volume <= 0. {
            continue;
        }
        let dt = m.end - m.start;
        if dt <= 0. || m.rpm <= 0. {
            return Err("微刀切削时间无效".into());
        }
        let (nm, ratio) = crate::audit::spindle_load(
            volume * sim.setup.kc as f64 / (dt * 1e6),
            m.rpm as f64,
            &sim.setup,
        );
        let (n, um) = crate::audit::static_flex(&sim.setup.tools[m.tool], nm);
        if !um.is_finite() || !ratio.is_finite() {
            return Err("微刀载荷无效".into());
        }
        if sim.program.moves.segmented() && um > 1.25 {
            let peak = hot_lines.entry(m.line).or_default();
            *peak = peak.max(um);
        }
        total += volume;
        if um > flex {
            flex = um;
            force = n;
            at = m.line;
        }
        load = load.max(ratio);
    }
    let guard = crate::ball_cam::guard::audit(
        sim,
        target,
        sim.program.moves[first].line,
        0.002 + flex.min(LIMIT_UM) / 1000.,
    )?;
    let safe = total > 0.
        && pitch.max_element() <= 0.02500001
        && flex <= LIMIT_UM
        && load <= 1.
        && guard["passed"] == true
        && after.out_deep == 0
        && after.deep == 0
        && after.over <= before.over + 1e-9
        && after.out_high <= before.out_high;
    Ok(
        json!({"link_runs":links,"tiles":tiles,"batches":batches,"rays":after.rays,"step":pitch.to_array(),"complete":true,"sweep":guard,
       "removed_mm3":total,"peak_force_n":force,"peak_load":load,"peak_um":flex,"peak_line":at,"hot_lines_um":hot_lines,"limit_um":LIMIT_UM,
       "before":[before.out_high,before.out_deep],"outside":[after.out_high,after.out_deep],
       "deep":after.deep,"missing_mm3":after.over,"prior_missing_mm3":before.over,"residual_mm3":after.left,
       "prior_residual_mm3":before.left,"excess_examples":after.examples,"safe":safe,"passed":safe && after.out_high==0}),
    )
}
#[cfg(test)]
pub(crate) fn specimen() -> crate::program::Tool {
    serde_json::from_value(json!({"id":12,"profile":"micro_ball","diameter":0.18,"taper":1.0,"ball":true,"length":41.0,"flute":36.0,"shank":5.0,"holder":18.0,"teeth":2})).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{Profile, Setup};
    #[test]
    fn micro_totals_add_cross_batch_motion_before_computing_load() {
        let mut t = Totals::default();
        let window = |volume| Measure {
            rays: 25600,
            before: Some(Box::default()),
            removed: vec![(1, volume)],
            ..Measure::default()
        };
        t.add(&[window(0.5)], 3).unwrap();
        t.add(&[window(0.25)], 3).unwrap();
        assert_eq!(t.removed, [0., 0.75, 0.]);
        assert_eq!(t.batches[1]["start"], 1);
        assert_eq!(t.tiles, 2);
        let mut big = window(1.);
        big.rays = MAX_MICRO_RAYS + 1;
        assert!(t.add(&[big], 3).is_err());
    }
    #[test]
    fn micro_window_keeps_mid_stroke_contacts_and_rejects_air() {
        use crate::program::Point;
        let point = |x| Point {
            pos: glam::vec3(x, 0., -0.02),
            a: 25.,
            c: -132.,
        };
        let s = sweep::Sweep::cutter(point(-5.), point(5.), &specimen());
        let half = Vec3::splat(0.1);
        assert!(!separated(&s, Vec3::ZERO, half));
        assert!(separated(&s, Vec3::Y * 5., half));
    }
    #[test]
    fn micro_cut_hidden_between_coarse_rays_is_recovered_from_the_blank() {
        use crate::program::Point;
        let t = specimen();
        let tip = Point {
            pos: glam::vec3(0., 0., -0.035),
            a: 0.,
            c: 0.,
        };
        let cut = sweep::Sweep::cutter(tip, tip, &t);
        let volume = |pitch: f32| {
            let setup = Setup {
                width: 6.,
                depth: 6.,
                round: false,
                pitch,
                ..Setup::default()
            };
            let mut grid = Stock::new(&setup);
            grid.replay_window_prepped(std::iter::once((&cut, &cut.prepare())));
            grid.removed
        };
        assert_eq!(volume(0.25), 0.);
        let cap = std::f64::consts::PI * 0.035_f64.powi(2) * (0.09 - 0.035 / 3.);
        assert!((volume(0.025) / cap - 1.).abs() < 0.06);
    }
    #[test]
    fn micro_profile_cannot_relax_standard_limits() {
        let mut s = Setup::default();
        s.tools = vec![specimen()];
        s.validate().unwrap();
        s.tools[0].profile = Profile::Standard;
        assert!(s.validate().is_err());
        s.tools[0] = specimen();
        s.tools[0].shank = 0.;
        assert!(s.validate().is_err());
        s.tools[0] = specimen();
        s.tools[0].taper = 0.;
        assert!(s.validate().is_err());
        s.tools[0] = specimen();
        s.pitch = 0.26;
        assert!(s.validate().is_err());
    }
    #[test]
    fn micro_flex_matches_independent_quadrature() {
        let t = specimen();
        let (force, um) = crate::audit::static_flex(&t, 0.00001);
        let dz = 0.0001;
        let compliance: f64 = (0..410000)
            .map(|i| {
                let z = (i as f64 + 0.5) * dz;
                let r = if z < 36. {
                    0.8 * t.radius_at(z as f32) as f64
                } else {
                    2.5
                };
                dz * z * z * 4. / (std::f64::consts::PI * r.powi(4))
            })
            .sum();
        assert!((um / (force * compliance / 600.) - 1.).abs() < 0.00001);
        assert!(crate::audit::static_flex(&t, 0.001).1 > LIMIT_UM);
    }
    #[test]
    fn micro_continuous_guard_sees_subcell_rib_shoulder_and_minimum_margin() {
        use crate::ball_cam::{guard, BallIndex};
        use glam::vec3;
        let t = specimen();
        let wall = |y: f32, z: f32| {
            BallIndex::build(&[[
                vec3(-0.003, y, z - 0.003),
                vec3(0.003, y, z - 0.003),
                vec3(0., y, z + 0.003),
            ]])
        };
        let a = [-1., 0., 0., 0., 0.];
        let b = [1., 0., 0., 0., 0.];
        let w = wall(0.091, 0.09);
        assert!(guard::pose_clear(&w, a, &t, 0.) && guard::pose_clear(&w, b, &t, 0.));
        assert!(!guard::segment_clear(&w, a, b, &t, 0.));
        assert!(!guard::segment_clear(&wall(2.3, 36.1), a, b, &t, 0.002));
        assert!(guard::segment_clear(&wall(2.6, 36.1), a, b, &t, 0.002));
    }
}
