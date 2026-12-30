//! Optional proposal for the offline planner. A zero on the coarse stock
//! alone says nothing about contact with a 0.18 mm ball.
use crate::{program::Program, sim::Simulation};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fmt::Write};

const LINK_FEED: f32 = 120.;
// Key by original line, interpolation count and direction. The earlier
// rotary moves need not have the same number of steps on the two grids.
type Runs = BTreeMap<(usize, usize, bool), usize>;

fn clear_run(n: usize, down: bool, touches: impl Fn(usize) -> bool) -> usize {
    // Always leave a full slow interpolation between the fast approach
    // and the first contact, even if contact is on the next NC line.
    (0..n)
        .take_while(|&j| !touches(if down { j } else { n - 1 - j }))
        .count()
        .saturating_sub(1)
}

pub(crate) fn runs(sim: &Simulation, first: usize, local: Option<&[f64]>) -> Value {
    let moves = &sim.program.moves;
    if !moves.segmented()
        || sim.blocked.is_some()
        || sim.next != moves.len()
        || sim.volumes.len() != sim.next + 1
        || first >= sim.next
        || !sim.setup.tools.iter().any(|t| t.is_micro())
        || local.is_some_and(|v| v.len() != sim.next - first)
    {
        return Value::Null;
    }
    let mut rows = Vec::new();
    let mut i = first;
    while i < sim.next {
        let start = i;
        let m = &moves[start];
        i += 1;
        while i < sim.next && moves[i].line == m.line {
            i += 1;
        }
        let n = i - start;
        if !(2..=64).contains(&n)
            || !sim.setup.tools[m.tool].is_micro()
            || m.kind != 1
            || m.feed >= LINK_FEED
        {
            continue;
        }
        let from = m.from;
        let to = moves[i - 1].to;
        if from.pos.z.max(to.pos.z) < 5.
            || from.pos.z.min(to.pos.z) >= 0.
            || (to.pos - from.pos).cross(from.axis()).length() > 0.002
            || !moves.range(start..i).all(|x| {
                x.kind == 1
                    && x.feed == m.feed
                    && x.tool == m.tool
                    && x.to.a == from.a
                    && x.to.c == from.c
            })
        {
            continue;
        }
        let down = from.pos.z > to.pos.z;
        let free = clear_run(n, down, |j| {
            let k = start + j;
            let dv = sim.volumes[k + 1] - sim.volumes[k];
            dv != 0. || local.is_some_and(|v| v[k - first] != 0.)
        });
        if free > 0 {
            rows.push(((m.line, n, down), free));
        }
    }
    json!(rows)
}

fn intersect(a: Value, b: Value) -> Runs {
    let parse =
        |v| serde_json::from_value::<Vec<((usize, usize, bool), usize)>>(v).unwrap_or_default();
    let fine: Runs = parse(b).into_iter().collect();
    parse(a)
        .into_iter()
        .filter_map(|(k, n)| {
            let count = n.min(*fine.get(&k)?);
            (count > 0 && count < k.1).then_some((k, count))
        })
        .collect()
}

// Call only with masks from the same inspection. No externally supplied
// mask, no automatic promotion. Reparse the entire program, including all
// modal successors, before handing the draft to a second whole simulation.
pub(crate) fn propose(
    sim: &Simulation,
    source: &str,
    report: &mut Value,
    request: &Value,
) -> Result<(), String> {
    let mut take = |key: &str| {
        report
            .get_mut(key)
            .and_then(Value::as_object_mut)
            .and_then(|obj| obj.remove("link_runs"))
            .unwrap_or_default()
    };
    let micro = take("micro");
    let fine = take("refine");
    if request.is_null() {
        return Ok(());
    }
    let first = request
        .as_u64()
        .filter(|&n| n > 0 && n <= crate::program::MAX_PROGRAM_LINES as u64)
        .ok_or("无效的微刀起始行")? as usize;
    if !sim.program.moves.segmented()
        || report["micro"]["safe"] != true
        || report["unavailable"] != json!([])
        || !report["refine"]["alarm"].is_null()
    {
        return Err("微刀空走建议需要完整无干涉的三重复核".into());
    }
    let runs = intersect(micro, fine);
    let moves = &sim.program.moves;
    let mut fast = vec![false; moves.len()];
    let mut draft = String::with_capacity(source.len());
    let mut i = 0;
    let mut changed = 0;
    for (index, raw) in source.split_inclusive('\n').enumerate() {
        let line = index + 1;
        let start = i;
        while i < moves.len() && moves[i].line == line {
            i += 1;
        }
        if line < first
            || i == start
            || !raw.split_whitespace().any(|s| s == "G1")
            || !raw.split_whitespace().all(|w| {
                w == "G1"
                    || w.starts_with(['F', 'X', 'Y', 'Z', 'A', 'C'])
                        && w[1..].parse::<f32>().is_ok()
            })
        {
            draft.push_str(raw);
            continue;
        }
        let m = &moves[start];
        let down = m.from.pos.z > moves[i - 1].to.pos.z;
        let Some(&count) = runs.get(&(line, i - start, down)) else {
            draft.push_str(raw);
            continue;
        };
        // Split at the existing f32 endpoints. Re-grouping several steps
        // into a new long G1 would subtly change the intermediate positions.
        for k in start..i {
            let p = moves[k].to.pos;
            fast[k] = if down {
                k - start < count
            } else {
                i - k <= count
            };
            let f = if fast[k] { LINK_FEED } else { m.feed };
            writeln!(draft, "G1 X{} Y{} Z{} F{}", p.x, p.y, p.z, f).unwrap();
        }
        if !down {
            writeln!(draft, "F{}", m.feed).unwrap();
        }
        changed += 1;
    }
    let old = &sim.program;
    let new = Program::segmented(&draft, &sim.setup)?;
    if old.flip != new.flip
        || old.ended != new.ended
        || old.moves.len() != new.moves.len()
        || old
            .moves
            .iter()
            .zip(new.moves.iter())
            .enumerate()
            .any(|(j, (a, b))| {
                a.to.pos != b.to.pos
                    || a.to.a != b.to.a
                    || a.to.c != b.to.c
                    || a.from.pos != b.from.pos
                    || a.from.a != b.from.a
                    || a.from.c != b.from.c
                    || a.kind != b.kind
                    || a.tool != b.tool
                    || a.rpm != b.rpm
                    || a.start_rpm != b.start_rpm
                    || a.coolant != b.coolant
                    || b.feed != if fast[j] { LINK_FEED } else { a.feed }
            })
    {
        return Err("空走重写改变了轨迹或非空走模态".into());
    }
    let offset = source
        .split_inclusive('\n')
        .take(first - 1)
        .map(str::len)
        .sum::<usize>();
    report["air_plan"] = json!({"suffix":&draft[offset..],"lines":changed,"accelerated":fast.iter().filter(|&&v|v).count(),"feed":LINK_FEED,"moves":moves.len(),"seconds":new.total});
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_contact_and_slow_buffer_are_protected_in_both_directions() {
        assert_eq!(clear_run(8, true, |j| j == 4), 3);
        assert_eq!(clear_run(8, false, |j| j == 4), 2);
        assert_eq!(clear_run(8, true, |j| j == 0), 0);
        assert_eq!(clear_run(8, false, |_| false), 7);
    }
    #[test]
    fn link_masks_require_same_line_interpolation_and_direction() {
        let a = json!([
            [[10, 8, true], 7],
            [[11, 8, false], 6],
            [[12, 8, true], 3],
            [[13, 8, true], 4]
        ]);
        let b = json!([[[10, 8, true], 2], [[11, 8, true], 6], [[12, 7, true], 3]]);
        assert_eq!(intersect(a.clone(), b), Runs::from([((10, 8, true), 2)]));
        assert!(intersect(a, Value::Null).is_empty());
    }
}
