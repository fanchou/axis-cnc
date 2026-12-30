//! Continuous 5-axis collision-free tool-axis solver.
//! For each curve of surface contact points (p, n), computes the collision-free
//! orientation cone (checking full ball/tapered flute, stepped shank, holder,
//! spindle, and machine travel/table limits) and uses dynamic programming to
//! extract smooth, continuous collision-certified 5-axis trajectories.
use super::{guard, BallIndex};
use crate::{
    cam::Target,
    program::{Point, Profile, Setup, Tool},
    sweep,
};
use glam::DVec3;
use rayon::prelude::*;
use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct CandidateDir {
    a: f64,
    c: f64,
    axis: DVec3,
}

fn dir_axis(a_deg: f64, c_deg: f64) -> DVec3 {
    let (sa, ca) = a_deg.to_radians().sin_cos();
    let (sc, cc) = c_deg.to_radians().sin_cos();
    DVec3::new(sa * sc, sa * cc, ca)
}

fn build_sphere_grid(max_tilt: f64, a_step: f64) -> Vec<CandidateDir> {
    let mut dirs = vec![CandidateDir {
        a: 0.,
        c: 0.,
        axis: DVec3::Z,
    }];
    let rings = (max_tilt / a_step).ceil().max(1.) as usize;
    for r in 1..=rings {
        let a = (r as f64 * a_step).min(max_tilt);
        let sin_a = a.to_radians().sin();
        let n_c = ((360. * sin_a / a_step).round() as usize).clamp(12, 72);
        for k in 0..n_c {
            let c = -180. + 360. * (k as f64 / n_c as f64);
            dirs.push(CandidateDir {
                a,
                c,
                axis: dir_axis(a, c),
            });
        }
    }
    dirs
}

fn unwrap_near(c: f64, reference: f64) -> f64 {
    let mut diff = (c - reference) % 360.;
    if diff > 180. {
        diff -= 360.;
    } else if diff < -180. {
        diff += 360.;
    }
    reference + diff
}

fn mechanical_ok(setup: &Setup, tool_idx: usize, p: [f64; 5]) -> bool {
    let pt = Point {
        pos: glam::vec3(p[0] as f32, p[1] as f32, p[2] as f32),
        a: p[3] as f32,
        c: p[4] as f32,
    };
    let parts = sweep::bodies_at(setup, pt, pt, tool_idx);
    sweep::mechanical(setup, pt, pt, &parts, setup.tools[tool_idx].length).is_ok()
}

struct SolverOpts<'a> {
    idx: &'a BallIndex,
    setup: &'a Setup,
    tool_idx: usize,
    tool: &'a Tool,
    dirs: &'a [CandidateDir],
    gap: f64,
    allowance: f64,
    min_dot: f64,
    max_da: f64,
    max_step_deg: f64,
}

fn solve_curve(opts: &SolverOpts<'_>, curve: &[[f64; 6]]) -> (Vec<Vec<[f64; 5]>>, usize, usize) {
    let SolverOpts {
        idx,
        setup,
        tool_idx,
        tool,
        dirs,
        gap,
        allowance,
        min_dot,
        max_da,
        max_step_deg,
    } = *opts;
    let n = curve.len();
    if n < 2 {
        return (vec![], 0, n);
    }
    // V curves supply a programmed tip and a preferred direction, not a ball contact.
    let r = if tool.profile == Profile::V {
        0.
    } else {
        tool.diameter as f64 * 0.5
    };
    let taper_sin = if tool.taper > 0. {
        (tool.taper as f64).to_radians().sin()
    } else {
        0.
    };
    let req_dot = min_dot.max(taper_sin + 0.03);

    // Step 1: For every station, compute all collision-free poses in the visibility cone.
    let feasible: Vec<Vec<(usize, [f64; 5])>> = curve
        .par_iter()
        .map(|row| {
            let p = DVec3::new(row[0], row[1], row[2]);
            let norm = DVec3::new(row[3], row[4], row[5]).normalize_or_zero();
            if norm.length_squared() < 0.5 {
                return vec![];
            }
            let center = p + norm * (r + allowance);
            let mut ok = Vec::new();
            for (k, d) in dirs.iter().enumerate() {
                if d.axis.dot(norm) < req_dot {
                    continue;
                }
                let tip = center - d.axis * r;
                if tip.z < -(setup.height as f64) + 0.005 {
                    continue;
                }
                let pose = [tip.x, tip.y, tip.z, d.a, d.c];
                if !mechanical_ok(setup, tool_idx, pose) {
                    continue;
                }
                if guard::pose_clear(idx, pose, tool, gap) {
                    ok.push((k, pose));
                }
            }
            ok
        })
        .collect();

    let covered = feasible.iter().filter(|v| !v.is_empty()).count();
    let blocked = n - covered;

    // Step 2: Run DP over each contiguous covered stretch to find the smoothest
    // continuous collision-free axis trajectory.
    let mut raw_paths: Vec<Vec<[f64; 5]>> = Vec::new();
    let mut i = 0;
    while i < n {
        if feasible[i].is_empty() {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !feasible[i].is_empty() {
            i += 1;
        }
        let end = i;
        if end - start < 2 {
            continue;
        }
        let len = end - start;
        let mut dp: Vec<Vec<(f64, usize, f64)>> = Vec::with_capacity(len);
        // (cost, prev_idx, unwrapped_c)
        let first: Vec<_> = feasible[start]
            .iter()
            .map(|&(k, _)| {
                let d = dirs[k];
                (0.05 * d.a, usize::MAX, d.c)
            })
            .collect();
        dp.push(first);

        let mut split_points = vec![0usize];
        for s in 1..len {
            let prev_states = &feasible[start + s - 1];
            let cur_states = &feasible[start + s];
            let prev_dp = &dp[s - 1];
            let mut cur_dp = vec![(f64::INFINITY, usize::MAX, 0.); cur_states.len()];
            let mut any_linked = false;
            for (ci, &(ck, _)) in cur_states.iter().enumerate() {
                let cd = dirs[ck];
                let mut best_cost = f64::INFINITY;
                let mut best_prev = usize::MAX;
                let mut best_c = cd.c;
                for (pi, &(pk, _)) in prev_states.iter().enumerate() {
                    let (pc, _, prev_c) = prev_dp[pi];
                    if !pc.is_finite() {
                        continue;
                    }
                    let pd = dirs[pk];
                    let da = (cd.a - pd.a).abs();
                    if da > max_da {
                        continue;
                    }
                    let uc = if cd.a < 1e-4 {
                        prev_c
                    } else {
                        unwrap_near(cd.c, prev_c)
                    };
                    let dc = (uc - prev_c).abs();
                    let mid_sin = ((cd.a + pd.a) * 0.5).to_radians().sin();
                    let sphere_step = da.hypot(dc * mid_sin);
                    if sphere_step > max_step_deg {
                        continue;
                    }
                    let step_cost = pc + 1.5 * sphere_step + 0.08 * dc + 0.03 * cd.a;
                    if step_cost < best_cost {
                        best_cost = step_cost;
                        best_prev = pi;
                        best_c = uc;
                    }
                }
                if best_prev != usize::MAX {
                    any_linked = true;
                    cur_dp[ci] = (best_cost, best_prev, best_c);
                }
            }
            if !any_linked {
                // Start a fresh sub-chain here if orientation cones are disjoint.
                split_points.push(s);
                for (ci, &(ck, _)) in cur_states.iter().enumerate() {
                    let cd = dirs[ck];
                    cur_dp[ci] = (0.05 * cd.a, usize::MAX, cd.c);
                }
            }
            dp.push(cur_dp);
        }
        split_points.push(len);

        for seg in split_points.windows(2) {
            let (a0, a1) = (seg[0], seg[1]);
            if a1 - a0 < 2 {
                continue;
            }
            let last_dp = &dp[a1 - 1];
            let Some((mut cur, _)) = last_dp
                .iter()
                .enumerate()
                .filter(|(_, v)| v.0.is_finite())
                .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
            else {
                continue;
            };
            let mut chain = Vec::with_capacity(a1 - a0);
            for s in (a0..a1).rev() {
                let (_, mut pose) = feasible[start + s][cur];
                pose[4] = dp[s][cur].2;
                chain.push(pose);
                cur = dp[s][cur].1;
                if s > a0 && cur == usize::MAX {
                    break;
                }
            }
            chain.reverse();
            // Step 3: Certify every continuous segment with guard::segment_clear,
            // splitting only if a swept transition clips a thin obstacle.
            let mut current = Vec::new();
            for pose in chain {
                if let Some(&prev) = current.last() {
                    if !guard::segment_clear(idx, prev, pose, tool, gap) {
                        if current.len() >= 2 {
                            raw_paths.push(std::mem::take(&mut current));
                        } else {
                            current.clear();
                        }
                    }
                }
                current.push(pose);
            }
            if current.len() >= 2 {
                raw_paths.push(current);
            }
        }
    }

    (raw_paths, covered, blocked)
}

pub(crate) fn solve(setup: &Setup, target: &Target, input: &Value) -> Result<Value, String> {
    if target.facets.is_empty() {
        return Err("需要封闭三维目标模型".into());
    }
    let tool_id = input["tool"].as_u64().ok_or("缺少刀号")? as u32;
    let tool_idx = setup
        .tools
        .iter()
        .position(|t| t.id == tool_id)
        .ok_or("未找到指定刀号")?;
    let tool = &setup.tools[tool_idx];
    if !tool.ball && !(tool.profile == Profile::V && input["tip_curve"] == true) {
        return Err("连续五轴刀轴求解器需要球刀或显式指定刀尖轨迹的 V 刀".into());
    }
    let gap = input["gap"].as_f64().unwrap_or(0.003).clamp(0.0005, 1.0);
    let allowance = input["allowance"].as_f64().unwrap_or(0.008).clamp(0.0, 2.0);
    let limit_tilt = if setup.drive.full_tilt { 85.0 } else { 38.0 };
    let max_tilt = input["max_tilt"]
        .as_f64()
        .unwrap_or(limit_tilt)
        .clamp(0.0, limit_tilt);
    let a_step = input["a_step"].as_f64().unwrap_or(6.0).clamp(2.5, 15.0);
    let min_dot = input["min_dot"].as_f64().unwrap_or(0.02).clamp(0.001, 0.9);
    let max_da = input["max_da"].as_f64().unwrap_or(14.0).clamp(3.0, 45.0);
    let max_step_deg = input["max_step_deg"]
        .as_f64()
        .unwrap_or(18.0)
        .clamp(4.0, 45.0);
    let curves: Vec<Vec<[f64; 6]>> =
        serde_json::from_value(input["curves"].clone()).map_err(|_| "曲线测点格式无效")?;
    if curves.is_empty() || curves.iter().map(Vec::len).sum::<usize>() > 200_000 {
        return Err("曲线数量或采样点数超限".into());
    }

    let idx = BallIndex::build(&target.facets);
    let dirs = build_sphere_grid(max_tilt, a_step);
    let opts = SolverOpts {
        idx: &idx,
        setup,
        tool_idx,
        tool,
        dirs: &dirs,
        gap,
        allowance,
        min_dot,
        max_da,
        max_step_deg,
    };
    let mut paths = Vec::new();
    let mut total_covered = 0usize;
    let mut total_blocked = 0usize;
    for curve in &curves {
        let (mut solved, cov, blk) = solve_curve(&opts, curve);
        total_covered += cov;
        total_blocked += blk;
        paths.append(&mut solved);
    }
    Ok(json!({
        "tool": tool_id,
        "directions": dirs.len(),
        "covered": total_covered,
        "blocked": total_blocked,
        "paths": paths,
    }))
}
