//! Verified IPW-aware air-cut optimizer.
//! Replays the program on coarse (and optionally fine) stock grids, identifies
//! pure-air strokes and pure-air G1 transit segments with zero material removal
//! on both grids, drops redundant air-only strokes, and accelerates verified
//! pure-air G1 moves while preserving engagement feeds and final stock volume.
use crate::{
    audit,
    program::{words, Program, FLIP_X},
    sim::Simulation,
};
use serde_json::{json, Value};

fn set_feed(line: &str, feed: f32) -> String {
    let mut out = format!("F{feed} ");
    let mut comment = false;
    let mut skip = false;
    for (i, c) in line.char_indices() {
        if c == '(' {
            comment = true;
        }
        if !comment {
            if c == ';' {
                out.push_str(&line[i..]);
                break;
            }
            if c.is_ascii_alphabetic() {
                skip = c.eq_ignore_ascii_case(&'F');
            }
            if skip && !c.is_whitespace() {
                continue;
            }
        }
        out.push(c);
        if c == ')' {
            comment = false;
        }
    }
    out
}

fn collect_line_removal(sim: &Simulation, n_lines: usize) -> Vec<f64> {
    let mut removed = vec![0.0_f64; n_lines + 1];
    for (i, m) in sim.program.moves.iter().enumerate() {
        if m.line <= n_lines {
            let dv = sim.volumes[i + 1] - sim.volumes[i];
            if dv > 0. {
                removed[m.line] += dv;
            }
        }
    }
    removed
}

pub(crate) fn optimize(live: &Simulation, src: &str, input: &Value) -> Result<Value, String> {
    let air_feed = input["air_feed"]
        .as_f64()
        .unwrap_or(3600.)
        .clamp(300., (live.setup.rapid as f64 * 0.85).max(300.)) as f32;
    let pad = input["pad_lines"].as_u64().unwrap_or(1).min(4) as usize;
    let fine_check = input["fine_check"].as_bool().unwrap_or(!live.custom);
    let drop_empty = input["drop_empty"].as_bool().unwrap_or(true);

    let mut coarse_replay;
    let sim = if live.next == live.program.moves.len() && live.blocked.is_none() {
        live
    } else {
        coarse_replay = Simulation::with_stock(
            live.setup.clone(),
            src,
            live.custom.then(|| live.blank().clone()),
        )?;
        if coarse_replay.seek(f64::MAX).alarm.is_some() {
            return Err("原程序存在报警，无法执行空切优化".into());
        }
        &coarse_replay
    };

    let lines: Vec<&str> = src.trim_start_matches('\u{feff}').lines().collect();
    let n_lines = lines.len();
    let mut removed = collect_line_removal(sim, n_lines);

    let fine_setup = if fine_check {
        Some(audit::finer(&sim.setup)?)
    } else {
        None
    };
    let fine_removed_before = if let Some(ref fs) = fine_setup {
        let mut fsim = Simulation::refined(fs.clone(), src, None)?;
        if fsim.seek(f64::MAX).alarm.is_some() {
            return Err("细网格原程序存在报警，无法执行空切优化".into());
        }
        let fine_line = collect_line_removal(&fsim, n_lines);
        for i in 0..=n_lines {
            removed[i] = removed[i].max(fine_line[i]);
        }
        Some(fsim.stock.removed)
    } else {
        None
    };

    // Per-line move metadata from the parsed program.
    let mut is_cut_line = vec![false; n_lines + 1];
    let mut is_rapid_line = vec![false; n_lines + 1];
    let mut is_special_line = vec![false; n_lines + 1];
    let mut orig_feed = vec![0.0_f32; n_lines + 1];
    let mut line_z_min = vec![f32::INFINITY; n_lines + 1];
    let mut line_z_max = vec![f32::NEG_INFINITY; n_lines + 1];
    let mut line_a_zero = vec![true; n_lines + 1];

    for m in &sim.program.moves {
        let ln = m.line;
        if ln == 0 || ln > n_lines {
            continue;
        }
        if (1..=3).contains(&m.kind) {
            is_cut_line[ln] = true;
            orig_feed[ln] = m.feed;
        } else if m.kind == 0 {
            is_rapid_line[ln] = true;
        } else {
            is_special_line[ln] = true;
        }
        line_z_min[ln] = line_z_min[ln].min(m.from.pos.z).min(m.to.pos.z);
        line_z_max[ln] = line_z_max[ln].max(m.from.pos.z).max(m.to.pos.z);
        if m.from.a.abs() > 1e-4 || m.to.a.abs() > 1e-4 {
            line_a_zero[ln] = false;
        }
        if m.kind == FLIP_X {
            is_special_line[ln] = true;
        }
    }

    // Mark lines that contain non-motion modal / control commands as protected.
    let mut protected = vec![false; n_lines + 1];
    for (idx, line) in lines.iter().enumerate() {
        let ln = idx + 1;
        let trimmed = line.trim();
        if ln > sim.program.end_line || trimmed == "AXIS_FLIP_X" || is_special_line[ln] {
            protected[ln] = true;
            continue;
        }
        let Ok(toks) = words(line) else {
            protected[ln] = true;
            continue;
        };
        for &(c, n) in &toks {
            if matches!(c, 'M' | 'T' | 'S' | 'H' | 'D' | 'L' | 'P' | 'Q' | 'R')
                || (c == 'G' && !matches!(n as i32, 0..=3))
            {
                protected[ln] = true;
            }
        }
    }

    // Identify pure-air strokes bounded by safe G0 retracts (Z >= 3.0) with
    // zero removal on coarse & fine grids and no protected modal/control lines.
    let mut drop_line = vec![false; n_lines + 1];
    let mut dropped_strokes = 0usize;
    if drop_empty {
        let mut i = 1usize;
        while i <= sim.program.end_line.min(n_lines) {
            if is_rapid_line[i] && !protected[i] && line_z_max[i] >= 3.0 {
                // Find the next safe rapid retract after at least one G1/G2/G3 line.
                let mut j = i + 1;
                let mut has_cut = false;
                let mut any_removed = false;
                let mut safe = true;
                while j <= sim.program.end_line.min(n_lines) {
                    if protected[j] {
                        safe = false;
                        break;
                    }
                    if is_rapid_line[j] {
                        if has_cut {
                            if line_z_max[j] < 3.0 {
                                safe = false;
                            }
                            break;
                        } else {
                            // Consecutive positioning rapids before plunge: advance start.
                            if line_z_max[j] >= 3.0 {
                                i = j;
                            }
                            j += 1;
                            continue;
                        }
                    }
                    if is_cut_line[j] {
                        has_cut = true;
                        if removed[j] > 1e-12 {
                            any_removed = true;
                            break;
                        }
                    }
                    j += 1;
                }
                if safe
                    && has_cut
                    && !any_removed
                    && j <= sim.program.end_line.min(n_lines)
                    && is_rapid_line[j]
                {
                    // Only drop if the G0 at `j` explicitly restores a safe Z (retract).
                    // Keep the positioning rapid `i` only if needed; actually drop `(i+1)..j`
                    // (the air plunge + air cut + air retract), and if `j` is just `G0 Z3`/`G0 Z6`
                    // while `i` is already at safe Z, drop `(i+1)..=j`? Keep `j` so modal G0 and
                    // safe Z are guaranteed before the next XY rapid!
                    // Check if any line in `(i+1)..j` contains an explicit G0/G1 modal change we need.
                    // Since `j` is an explicit rapid (`G0 ...`), the next block sees modal G0 safely.
                    let j_has_z = words(lines[j - 1])
                        .map(|t| t.iter().any(|&(c, _)| c == 'Z'))
                        .unwrap_or(false);
                    let j_has_g0 = words(lines[j - 1])
                        .map(|t| t.iter().any(|&(c, n)| c == 'G' && n == 0.))
                        .unwrap_or(false);
                    if j_has_z && j_has_g0 {
                        for k in (i + 1)..j {
                            if is_cut_line[k] {
                                drop_line[k] = true;
                            }
                        }
                        dropped_strokes += 1;
                    }
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
    }

    // Build engagement mask with ±pad_lines safety margin around any cutting line.
    let mut near_cut = vec![false; n_lines + 1];
    for (ln, &vol) in removed.iter().enumerate().take(n_lines + 1).skip(1) {
        if vol > 1e-12 {
            let lo = ln.saturating_sub(pad).max(1);
            let hi = (ln + pad).min(n_lines);
            for flag in &mut near_cut[lo..=hi] {
                *flag = true;
            }
        }
    }

    // Rewrite NC: drop empty-stroke cutting lines and accelerate pure-air G1 lines.
    // Always restore exact original modal F on any cutting / near-cut line.
    let mut code = String::with_capacity(src.len());
    let mut modal: Option<f32> = None;
    let mut unit = 1.0_f32;
    let mut boosted = 0usize;
    let mut dropped_lines = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        let ln = idx + 1;
        if drop_line[ln] {
            dropped_lines += 1;
            continue;
        }
        if ln > sim.program.end_line || line.trim() == "AXIS_FLIP_X" {
            code.push_str(line);
            code.push('\n');
            continue;
        }
        let tokens = words(line)?;
        let mut line_has_f = false;
        for &(c, n) in &tokens {
            if c == 'G' && (n == 20. || n == 21.) {
                unit = if n == 20. { 25.4 } else { 1. };
            }
            if c == 'F' {
                line_has_f = true;
                modal = None;
            }
        }
        let orig = orig_feed[ln];
        if is_cut_line[ln] && !protected[ln] && orig > 0. {
            let desired = if !near_cut[ln] && orig < air_feed {
                air_feed
            } else {
                orig
            };
            if desired > orig {
                boosted += 1;
                if modal != Some(desired) || line_has_f {
                    code.push_str(&set_feed(line, desired / unit));
                    modal = Some(desired);
                } else {
                    code.push_str(line);
                }
            } else if modal.is_some_and(|m| (m - orig).abs() > 1e-4) {
                code.push_str(&set_feed(line, orig / unit));
                modal = None;
            } else {
                code.push_str(line);
                if line_has_f {
                    modal = None;
                }
            }
        } else {
            code.push_str(line);
        }
        code.push('\n');
    }

    let before_proc = sim.cutting_summary();
    let before_flex = before_proc["flex_um"].as_f64().unwrap_or(0.);
    let p = Program::parse(&code, &sim.setup)?;

    // Fast exact verification path when only modal F words changed (zero lines
    // dropped): prove every move has identical pose/tool/kind/rpm/coolant, which
    // mathematically guarantees bit-for-bit identical swept volumes on both grids.
    let same_pt = |a: crate::program::Point, b: crate::program::Point| {
        a.pos == b.pos && a.a == b.a && a.c == b.c
    };
    let identical_geometry = dropped_lines == 0
        && p.moves.len() == sim.program.moves.len()
        && p.moves.iter().zip(&sim.program.moves).all(|(a, b)| {
            a.line == b.line
                && a.tool == b.tool
                && a.kind == b.kind
                && a.rpm == b.rpm
                && a.coolant == b.coolant
                && same_pt(a.from, b.from)
                && same_pt(a.to, b.to)
        });

    let (coarse_delta, fine_delta, after_proc) = if identical_geometry {
        let after_proc = sim.summary_for(&p);
        let after_flex = after_proc["flex_um"].as_f64().unwrap_or(0.);
        if after_flex > before_flex + 0.05 {
            return Err(format!(
                "空切优化后静挠度由 {before_flex:.2} 升至 {after_flex:.2} μm，已拒绝"
            ));
        }
        (0.0, 0.0, after_proc)
    } else {
        // Full replay verification when strokes were dropped.
        let mut check = Simulation::with_stock(
            sim.setup.clone(),
            &code,
            sim.custom.then(|| sim.blank().clone()),
        )?;
        if let Some(alarm) = check.seek(f64::MAX).alarm {
            return Err(format!(
                "空切优化后粗网格第 {} 行报警：{}",
                alarm.line, alarm.reason
            ));
        }
        let coarse_delta = (check.stock.removed - sim.stock.removed).abs();
        if coarse_delta > 1e-4 {
            return Err(format!(
                "空切优化后粗网格去料量变化 {coarse_delta:.6} mm³，已拒绝"
            ));
        }
        let after_proc = check.cutting_summary();
        let after_flex = after_proc["flex_um"].as_f64().unwrap_or(0.);
        if after_flex > before_flex + 0.05 {
            return Err(format!(
                "空切优化后静挠度由 {before_flex:.2} 升至 {after_flex:.2} μm，已拒绝"
            ));
        }
        let mut fine_delta = 0.0_f64;
        if let (Some(fs), Some(before_fine)) = (fine_setup, fine_removed_before) {
            let mut fcheck = Simulation::refined(fs, &code, None)?;
            if let Some(alarm) = fcheck.seek(f64::MAX).alarm {
                return Err(format!(
                    "空切优化后细网格第 {} 行报警：{}",
                    alarm.line, alarm.reason
                ));
            }
            fine_delta = (fcheck.stock.removed - before_fine).abs();
            if fine_delta > 1e-4 {
                return Err(format!(
                    "空切优化后细网格去料量变化 {fine_delta:.6} mm³，已拒绝"
                ));
            }
        }
        (coarse_delta, fine_delta, after_proc)
    };
    let after_flex = after_proc["flex_um"].as_f64().unwrap_or(0.);
    Ok(json!({
        "code": code,
        "old_seconds": sim.program.total,
        "new_seconds": p.total,
        "saved_seconds": sim.program.total - p.total,
        "old_air_seconds": before_proc["air"],
        "new_air_seconds": after_proc["air"],
        "old_segments": sim.program.moves.len(),
        "new_segments": p.moves.len(),
        "boosted_lines": boosted,
        "dropped_strokes": dropped_strokes,
        "dropped_lines": dropped_lines,
        "coarse_delta_mm3": coarse_delta,
        "fine_delta_mm3": fine_delta,
        "before_flex_um": before_flex,
        "after_flex_um": after_flex,
    }))
}
