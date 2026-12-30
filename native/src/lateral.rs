//! Independent lateral dexel replays. Do not reslice the Z stock: reconstruct
//! the original blank, transform the accepted cutter sweeps and intersect the
//! original target triangles in each transverse coordinate system.
use crate::{
    cam::{self, Target},
    sim::Simulation,
    solid,
    stock::Stock,
    sweep::{Span, Sweep},
};
use glam::{vec3, Vec3};
use serde_json::{json, Value};

struct Frame {
    along_x: bool,
    shift: Vec3,
}
impl Frame {
    fn dir(&self, p: Vec3) -> Vec3 {
        if self.along_x {
            vec3(p.y, p.z, p.x)
        } else {
            vec3(p.x, p.z, p.y)
        }
    }
    fn point(&self, p: Vec3) -> Vec3 {
        self.dir(p) + self.shift
    }
    fn world(&self, p: Vec3) -> Vec3 {
        let q = p - self.shift;
        if self.along_x {
            vec3(q.z, q.x, q.y)
        } else {
            vec3(q.x, q.z, q.y)
        }
    }
    fn rotated(&self, src: &Target) -> Target {
        Target {
            facets: src
                .facets
                .iter()
                .map(|face| face.map(|p| self.point(p)))
                .collect(),
            heights: vec![],
            size: vec3(
                self.dir(src.size).x,
                self.dir(src.size).y,
                -2. * self.shift.z,
            ),
        }
    }
    fn sweep(&self, s: &Sweep) -> Sweep {
        Sweep {
            axis: self.dir(s.axis),
            start: self.point(s.start),
            delta: self.dir(s.delta),
            min: self.point(s.min),
            max: self.point(s.max),
            ..*s
        }
    }
}

// Resample suspect columns with a new blank and a 4x denser 2-D ray lattice.
// A window is in the *transverse* projection, not an interpolation of Z heights.
fn refine(
    frame: &Frame,
    sim: &Simulation,
    (target, idx): (&Target, &crate::ball_cam::BallIndex),
    preform: Option<&Target>,
    cuts: &[Sweep],
    coarse: &Stock,
    report: &Value,
) -> Result<Value, String> {
    const FACTOR: usize = 4;
    let mut windows = Vec::new();
    let (mut high, mut deep, mut rays) = (0usize, 0usize, 0usize);
    let (mut out_high, mut out_deep) = (0usize, 0usize);
    let pitch = coarse.exact_step / FACTOR as f64;
    let pre = preform.map(|s| frame.rotated(s));
    let limits = [
        sim.setup.tolerance.left_mm as f64,
        sim.setup.tolerance.over_mm as f64,
    ];
    for field in ["left_at", "over_at"] {
        let Ok(coords) = serde_json::from_value::<[f32; 3]>(report[field].clone()) else {
            continue;
        };
        let pos = Vec3::from_array(coords);
        let xy = (pos.truncate() - coarse.origin) / coarse.step;
        let base = |c: f32, n: usize| (c as usize).saturating_sub(8).min(n.saturating_sub(16));
        let (x, y) = (base(xy.x, coarse.cols), base(xy.y, coarse.rows));
        if windows.iter().any(|w: &Value| w["tile"] == json!([x, y])) {
            continue;
        }
        let mut s = sim.setup.clone();
        s.pitch = 1.;
        s.width = (coarse.cols.min(16) * FACTOR) as f32;
        s.depth = (coarse.rows.min(16) * FACTOR) as f32;
        s.height = -coarse.floor;
        let round = s.round;
        s.round = false;
        let mut grid = Stock::new(&s);
        grid.origin = (coarse.origin.as_dvec2()
            + glam::dvec2(x as f64, y as f64) * coarse.exact_step)
            .as_vec2();
        grid.exact_step = pitch;
        grid.step = pitch.as_vec2();
        let (origin, cols) = (grid.origin, grid.cols);
        let sample = |t: &Target, g: &Stock| {
            cam::intervals(
                &t.facets,
                g,
                Vec3::ZERO,
                -g.floor,
                glam::dvec2(1.793e-8, 2.371e-8) / pitch,
            )
        };
        if let Some(t) = &pre {
            let r = sample(t, &grid)?;
            let filled = grid.fill_projection(|u, v, out| {
                out.extend(
                    r[u + v * cols]
                        .chunks_exact(2)
                        .map(|p| Span::new(p[0], p[1])),
                );
                Ok(())
            });
            if grid.initial > 0. {
                filled?;
            }
        } else if round {
            let r = s.height as f64 / 2.;
            grid.fill_projection(|u, _, out| {
                let w = origin.x as f64 + (u as f64 + 0.5) * pitch.x;
                let h = (r * r - w * w).max(0.).sqrt();
                if h > 0. {
                    out.push(Span::new((-r - h) as f32, (-r + h) as f32));
                }
                Ok(())
            })?;
        }
        let end = origin + grid.step * glam::vec2(grid.cols as f32, grid.rows as f32);
        use rayon::prelude::*;
        let local: Vec<Sweep> = cuts
            .par_iter()
            .filter_map(|q| {
                let s = frame.sweep(q);
                (s.min.x <= end.x && s.min.y <= end.y && s.max.x >= origin.x && s.max.y >= origin.y)
                    .then_some(s)
            })
            .collect();
        grid.replay_projection(&local);
        let r = sample(target, &grid)?;
        let mut n_high = 0;
        let mut n_deep = 0;
        let mut n_out_high = 0;
        let mut n_out_deep = 0;
        let mut peaks = [(0., Vec3::ZERO); 2];
        for (i, ray) in r.iter().enumerate() {
            let (x, y) = (i % cols, i / cols);
            let stock = grid.cell(x, y);
            let plan: crate::stock::Column =
                ray.chunks_exact(2).map(|d| Span::new(d[0], d[1])).collect();
            let err = [
                solid::difference(stock, &plan),
                solid::difference(&plan, stock),
            ];
            let f_hi = err[0].0 > limits[0];
            let f_lo = err[1].0 > limits[1];
            n_high += usize::from(f_hi);
            n_deep += usize::from(f_lo);
            if f_hi || f_lo {
                let out =
                    solid::outside_band(idx, grid.center(x, y).as_dvec2(), stock, &plan, limits);
                n_out_high += usize::from(out[0]);
                n_out_deep += usize::from(out[1]);
            }
            for (peak, (d, z)) in peaks.iter_mut().zip(err) {
                if d > peak.0 {
                    *peak = (d, frame.world(grid.center(x, y).extend(z)));
                }
            }
        }
        high += n_high;
        deep += n_deep;
        out_high += n_out_high;
        out_deep += n_out_deep;
        rays += r.len();
        let at = |i: usize| (peaks[i].0 > 0.).then(|| peaks[i].1.to_array());
        windows.push(json!({"tile":[x,y],"at":frame.world(pos).to_array(),"source":field,
          "rays":r.len(),"high":n_high,"deep":n_deep,"outside":[n_out_high,n_out_deep],"max_left":peaks[0].0,"left_at":at(0),"max_over":peaks[1].0,"over_at":at(1)}));
    }
    Ok(
        json!({"factor":FACTOR,"rays":rays,"step":pitch.to_array(),"high":high,"deep":deep,
      "passed":high==0&&deep==0,"outside":[out_high,out_deep],"band_passed":out_high==0&&out_deep==0,"windows":windows}),
    )
}

fn inspect(
    sim: &Simulation,
    target: &Target,
    preform: Option<&Target>,
    cuts: &[Sweep],
    along_x: bool,
) -> Result<Value, String> {
    let s = &sim.setup;
    let (width, length) = if along_x {
        (s.depth, s.width)
    } else {
        (s.width, s.depth)
    };
    let frame = Frame {
        along_x,
        shift: vec3(0., s.height / 2., -length / 2.),
    };
    let mut projection = s.clone();
    projection.width = width;
    projection.depth = s.height;
    projection.height = length;
    projection.round = false;
    while (width / projection.pitch).ceil() * (s.height / projection.pitch).ceil() > 1_600_000. {
        projection.pitch *= 1.01;
    }
    let mut grid = Stock::new(&projection);
    if let Some(pre) = preform {
        let triangles = frame.rotated(pre);
        let rays = cam::intervals(
            &triangles.facets,
            &grid,
            Vec3::ZERO,
            length,
            glam::dvec2(1.793e-8, 2.371e-8) / grid.exact_step,
        )?;
        let cols = grid.cols;
        grid.fill_projection(|x, y, out| {
            out.extend(
                rays[x + y * cols]
                    .chunks_exact(2)
                    .map(|d| Span::new(d[0], d[1])),
            );
            Ok(())
        })?;
    } else if s.round {
        let r = length as f64 / 2.;
        let step = grid.exact_step.x;
        grid.fill_projection(|x, _, out| {
            let u = (x as f64 + 0.5) * step - r;
            let h = (r * r - u * u).max(0.).sqrt();
            if h > 0. {
                out.push(Span::new((-r - h) as f32, (-r + h) as f32));
            }
            Ok(())
        })?;
    }
    let blank = grid.clone();
    {
        use rayon::prelude::*;
        for chunk in cuts.chunks(32768) {
            let batch: Vec<_> = chunk.par_iter().map(|s| frame.sweep(s)).collect();
            grid.replay_projection(&batch);
        }
    }
    let design = frame.rotated(target);
    let mut result = solid::report(&design, &grid, &blank, &s.tolerance);
    if result["available"] != true {
        return Err(result["reason"].as_str().unwrap_or("侧向验收不可用").into());
    }
    let idx = crate::ball_cam::BallIndex::build(&design.facets);
    let fine = refine(&frame, sim, (&design, &idx), preform, cuts, &grid, &result)?;
    if fine["passed"] != true {
        result["passed"] = json!(false);
    }
    result["refined"] = fine;
    let band = solid::band_review_with_index(&design, &idx, &grid, &s.tolerance, &result);
    result["band_passed"] = json!(
        (result["passed"] == true || band["passed"] == true)
            && result["refined"]["band_passed"] == true
    );
    // Diagnostics only. Keep the verdict from band_review_with_index.
    if band["outside"][0].as_u64().unwrap_or(0) > 0 {
        if let Ok(gaps) = solid::rest_regions(&design, &grid, &s.tolerance) {
            let mut examples = vec![];
            if let Some(spans) = gaps["spans"].as_array() {
                for entry in spans.iter().take(256) {
                    if let Ok([u, v, lo, hi]) = serde_json::from_value::<[f32; 4]>(entry.clone()) {
                        examples.push(frame.world(vec3(u, v, (lo + hi) * 0.5)).to_array());
                    }
                }
            }
            result["excess_examples"] = json!(examples);
        }
    }
    result["surface_band"] = band;
    for key in ["left_at", "over_at"] {
        if let Ok(p) = serde_json::from_value::<[f32; 3]>(result[key].clone()) {
            result[key] = json!(frame.world(Vec3::from_array(p)).to_array());
        }
    }
    result.as_object_mut().unwrap().remove("access");
    result["removed_mm3"] = json!(grid.removed);
    result["projection"] = json!(if along_x { "YZ" } else { "XZ" });
    Ok(result)
}
pub fn report(sim: &Simulation, target: &Target, stl: Option<&[u8]>) -> Result<Value, String> {
    let cuts = crate::metrology::executed_cuts(sim);
    report_with_cuts(sim, target, stl, &cuts)
}
pub(crate) fn report_with_cuts(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    cuts: &[Sweep],
) -> Result<Value, String> {
    if sim.blocked.is_some() || sim.next != sim.program.moves.len() {
        return Err("请先完成全程校验".into());
    }
    solid::closed(target)?;
    let time = std::time::Instant::now();
    let preform = if sim.custom {
        if !crate::workpieces::is_plate(sim, stl) {
            return Err("预制坯缺少原始实体，无法侧向复算".into());
        }
        Some(Target::read(
            include_bytes!("../../cad/advanced/models/plate/preform.stl"),
            &sim.setup,
            sim.blank(),
        )?)
    } else {
        None
    };
    let run = |x| inspect(sim, target, preform.as_ref(), cuts, x);
    let (x, y) = rayon::join(|| run(true), || run(false));
    let (x, y) = (x?, y?);
    Ok(
        json!({"x":x,"y":y,"passed":x["passed"]==true && y["passed"]==true,
              "band_passed":x["band_passed"]==true && y["band_passed"]==true,
              "sweeps":cuts.len(),"ms":time.elapsed().as_secs_f64()*1000.}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Setup;
    fn box_model() -> Target {
        let corners: [Vec3; 8] = std::array::from_fn(|i| {
            vec3(
                if i & 1 == 0 { -6. } else { 6. },
                if i & 2 == 0 { -5. } else { 5. },
                if i < 4 { -8. } else { 0. },
            )
        });
        let mut facets = vec![];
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
        Target {
            facets,
            size: vec3(12., 10., 8.),
            heights: vec![],
        }
    }
    fn fixture() -> Setup {
        let mut s = Setup {
            width: 12.,
            depth: 10.,
            height: 8.,
            round: false,
            bonded: true,
            jaw: 0.,
            pitch: 0.25,
            ..Setup::default()
        };
        s.tools[0].diameter = 4.;
        s
    }
    #[test]
    fn transverse_slot_replayed_even_after_vertical_stock_is_reset() {
        let mut sim = Simulation::new(
            fixture(),
            "G0 X-9 Z3\nM3 S6000\nG1 Z-3 F120\nG1 X9\nG0 Z25\nM30",
        )
        .unwrap();
        assert!(sim.seek(f64::MAX).alarm.is_none());
        sim.stock = crate::stock::Stock::new(&sim.setup);
        let q = report(&sim, &box_model(), None).unwrap();
        for k in ["x", "y"] {
            assert_eq!(q[k]["passed"], false, "{q}");
            assert!((q[k]["missing_mm3"].as_f64().unwrap() - 144.).abs() < 0.0001);
            let at = &q[k]["over_at"];
            assert!(at[1].as_f64().unwrap().abs() < 2. && at[2].as_f64().unwrap() > -3.);
        }
        assert_eq!(q["x"]["max_over"], 12.);
        assert_eq!(q["y"]["max_over"], 4.);
    }
    #[test]
    fn a_tangent_chord_does_not_unpair_a_closed_design() {
        let p = crate::workpieces::PARTS
            .iter()
            .find(|p| p.key == "impeller")
            .unwrap();
        let (s, _, _) = crate::workpieces::prepare(p).unwrap();
        let sim = Simulation::new(s, "G0 X1\nM30").unwrap();
        let target = Target::read(p.surface, &sim.setup, &sim.stock).unwrap();
        let result = inspect(&sim, &target, None, &[], false).unwrap();
        assert_eq!(result["available"], true);
        assert!(result["target_mm3"].as_f64().unwrap() > 100_000.);
    }
    #[test]
    fn round_blank_uses_true_chord_and_physical_support_direction() {
        let s = Setup {
            round: true,
            width: 12.,
            depth: 12.,
            ..fixture()
        };
        let mut sim = Simulation::new(s, "G0 X1\nM30").unwrap();
        assert!(sim.seek(f64::MAX).alarm.is_none());
        let q = report(&sim, &box_model(), None).unwrap();
        for axis in ["x", "y"] {
            let volume = q[axis]["stock_mm3"].as_f64().unwrap();
            assert!((volume - 288. * std::f64::consts::PI).abs() < 1.);
        }
    }
    #[test]
    fn reverse_side_cuts_and_ball_cap_survive_transform() {
        let mut s = fixture();
        s.tools[0].ball = true;
        s.pitch = 0.1;
        let mut sim = Simulation::new(
            s,
            "M3 S7000\nG0 X-9 Y2 Z3\nG1 Z-2 F100\nG1 X9\nG0 Z25\nM5\nG0 X0 Y0\nAXIS_FLIP_X\nM30",
        )
        .unwrap();
        let state = sim.seek(f64::MAX);
        assert!(state.alarm.is_none(), "{:?}", state.alarm);
        let q = report(&sim, &box_model(), None).unwrap();
        for k in ["x", "y"] {
            let v = q[k]["missing_mm3"].as_f64().unwrap();
            assert!((v - 24. * std::f64::consts::PI).abs() < 0.8, "{v}");
            let at = &q[k]["over_at"];
            assert!(at[1].as_f64().unwrap() < 0. && at[2].as_f64().unwrap() < -6.);
        }
    }
}
