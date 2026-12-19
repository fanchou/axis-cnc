//! Offline feed reduction. A proposal may only change modal F words. Reuse
//! measured swept volumes only after proving the new motion list is identical.
use crate::{
    audit::{spindle_load, static_flex},
    program::{words, Point, Program},
    sim::Simulation,
};
use serde_json::{json, Value};

fn same(p: Point, q: Point) -> bool {
    p.pos == q.pos && p.a == q.a && p.c == q.c
}

// Retain the source line numbers, comments and other words verbatim. The
// parser permits gaps and comments between the letter and the numeric value.
fn set_feed(line: &str, feed: f32) -> String {
    let mut out = format!("F{feed} ");
    let mut comment = false;
    let mut skip = false;
    for (i, c) in line.char_indices() {
        if c == '(' {
            comment = true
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
            comment = false
        }
    }
    out
}

pub(crate) fn preview(live: &Simulation, src: &str, input: &Value) -> Result<Value, String> {
    let limit = input["limit_um"]
        .as_f64()
        .filter(|n| (0.01..=5000.).contains(n))
        .ok_or("静挠度目标需在 0.01–5000 μm 范围内")?;
    let mut replay;
    let sim = if live.next == live.program.moves.len() && live.blocked.is_none() {
        live
    } else {
        replay = Simulation::with_stock(
            live.setup.clone(),
            src,
            live.custom.then(|| live.blank().clone()),
        )?;
        if replay.seek(f64::MAX).alarm.is_some() {
            return Err("原程序存在报警，不能预演进给".into());
        }
        &replay
    };
    let s = &sim.setup;
    let before = sim.cutting_summary()["flex_um"].as_f64().unwrap_or(0.);
    if before <= limit {
        return Err("静挠度估值已在目标内，无需降速".into());
    }
    let mut original = vec![0f32; src.lines().count() + 1];
    let mut target = vec![f32::INFINITY; original.len()];
    for (i, m) in sim.program.moves.iter().enumerate() {
        if !(1..=3).contains(&m.kind) {
            continue;
        }
        original[m.line] = m.feed;
        let dv = sim.volumes[i + 1] - sim.volumes[i];
        if dv <= 1e-9 || m.rpm <= 0. {
            continue;
        }
        let (nm, _) = spindle_load(dv * s.kc as f64 / 1e6, m.rpm as f64, s);
        let (_, um_seconds) = static_flex(&s.tools[m.tool], nm);
        let mut distance = m.from.pos.distance(m.to.pos);
        if distance == 0. {
            distance = (m.from.a - m.to.a).abs().max((m.from.c - m.to.c).abs())
        }
        if distance <= 0. || um_seconds <= 0. {
            continue;
        }
        // Limit the shortest permissible traversal time of each microsegment,
        // even if lookahead later changes the duration of a neighbouring block.
        let f = (distance as f64 * 60. * limit * 0.98 / um_seconds * 1000.).floor() / 1000.;
        target[m.line] = target[m.line].min(f as f32);
    }
    let mut code = String::with_capacity(src.len());
    let mut modal = None;
    let mut unit = 1.;
    let mut changed = 0;
    let mut minimum = f32::INFINITY;
    let mut first = 0;
    for (i, line) in src.trim_start_matches('\u{feff}').lines().enumerate() {
        let index = i + 1;
        let orig = original[index];
        if index > sim.program.end_line || line.trim() == "AXIS_FLIP_X" {
            code.push_str(line);
            code.push('\n');
            continue;
        }
        let tokens = words(line)?;
        for &(c, n) in &tokens {
            if c == 'G' && (n == 20. || n == 21.) {
                unit = if n == 20. { 25.4 } else { 1. };
            }
            if c == 'F' {
                modal = None
            }
        }
        let f = orig.min(target[index]);
        if orig > 0. && (f < orig || modal.is_some_and(|m| m != f)) {
            if f < 0.01 {
                return Err(format!("第 {index} 行所需进给过低，请减小单次切深"));
            }
            if f < orig {
                changed += 1;
                minimum = minimum.min(f);
                if first == 0 {
                    first = index
                }
            }
            if modal != Some(f) {
                code.push_str(&set_feed(line, f / unit));
                modal = (f < orig).then_some(f);
            } else {
                code.push_str(line)
            }
        } else {
            code.push_str(line)
        }
        code.push('\n');
    }
    if changed == 0 {
        return Err("未找到可降低的进给段".into());
    }
    let p = Program::parse(&code, s)?;
    if p.moves.len() != sim.program.moves.len()
        || p.moves.iter().zip(&sim.program.moves).any(|(a, b)| {
            a.line != b.line
                || a.tool != b.tool
                || a.kind != b.kind
                || a.rpm != b.rpm
                || a.coolant != b.coolant
                || !same(a.from, b.from)
                || !same(a.to, b.to)
                || (1..=3).contains(&a.kind)
                    && (a.feed - b.feed.min(target[a.line])).abs() > 0.00001_f32.max(b.feed * 1e-6)
        })
    {
        return Err("重新解析后的运动与原程序不一致，已拒绝修改".into());
    }
    let after = sim.summary_for(&p)["flex_um"]
        .as_f64()
        .ok_or("无法复算挠度")?;
    if after > limit {
        return Err("限速后仍超过目标，请检查刀具与切深".into());
    }
    Ok(
        json!({"code":code,"setup":s,"feed_plan":true,"start":0.,"first":first,"changed":changed,"min_feed":minimum,
        "before_um":before,"after_um":after,"limit_um":limit,"old_seconds":sim.program.total,"new_seconds":p.total}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_numbers_and_comments_when_replacing_or_adding_f() {
        let s = set_feed("G1X2.5 (F800) f (mm) +100Y-8;F90", 12.);
        assert_eq!(
            words(&s).unwrap(),
            vec![('F', 12.), ('G', 1.), ('X', 2.5), ('Y', -8.)]
        );
        assert!(s.contains("(F800)") && s.contains("(mm)") && s.ends_with(";F90"));
        assert_eq!(
            words(&set_feed("Z-3", 5.)).unwrap(),
            vec![('F', 5.), ('Z', -3.)]
        );
    }
}
