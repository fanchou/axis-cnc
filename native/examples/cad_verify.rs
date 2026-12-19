//! Run one deliberate tooling error per part and evaluate both grid pitches.
use cnc_engine::{audit, cad, cam::Target, parts, sim::Simulation};
use serde_json::{json, Value};
fn pass(i: usize, scale: f32, wrong: bool) -> Result<Value, String> {
    let design = cad::design(i).unwrap();
    let meta: Value = serde_json::from_str(design.inspection).unwrap();
    let (mut s, code, fault) = if wrong {
        cad::control(i).ok_or("缺少错刀试验")?
    } else {
        let (s, code) = parts::example(i);
        (s, code, "")
    };
    s.pitch *= scale;
    let mut sim = Simulation::new(s.clone(), &code)?;
    let start = std::time::Instant::now();
    let state = sim.seek(f64::MAX);
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let process = sim.cutting_summary();
    let gauges = cad::gauges(&mut sim, design.mesh)?.ok_or("缺少 STEP 检验点")?;
    let grid = &sim.stock;
    let target = Target::read(design.mesh, &s, grid)?;
    if !wrong && scale == 1. {
        if let Some(dir) = std::env::args_os().nth(1) {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            cnc_engine::export_stl(
                grid,
                &std::path::Path::new(&dir).join(format!("{}-cut.stl", parts::CATALOG[i].0)),
            )?;
        }
    }
    let h = target.check(grid, &s.tolerance);
    let v = grid.initial - grid.removed;
    let expected = meta["cad_volume"].as_f64().unwrap();
    let support = audit::support(grid, &s);
    let result = json!({"step_check":gauges,"pitch":s.pitch,"variant":fault,"cycle_s":state.time,"cpu_sim_ms":ms,
        "stop":state.alarm,"program_segments":sim.program.moves.len(),"tools":process["tools"],
        "support":support,"peak_load":process["ratio"],"removed_mm3":grid.removed,
        "cad_mm3":expected,"simulated_mm3":v,"volume_error_mm3":v-expected,"volume_pct":100.*(v-expected)/expected,
        "limits":s.tolerance,"over_mm":-h.values.0,"left_mm":h.values.1,"Z_rms_mm":h.rms,
        "over_xy":h.low,"left_xy":h.high,"too_deep":h.too_deep,"too_high":h.too_high,"samples":h.count});
    eprintln!(
        "{} {} {} alarm {} deep {} left {} max {:.6} {:.6} Zrms {:.6} dv {:.5} mm³ in {:.0}ms",
        meta["slug"],
        s.pitch,
        if wrong { "wrong" } else { "plan" },
        result["stop"],
        h.too_deep,
        h.too_high,
        h.values.0,
        h.values.1,
        h.rms,
        v - expected,
        ms
    );
    Ok(result)
}
fn main() -> Result<(), String> {
    let mut rows = vec![];
    for i in cad::design_ids() {
        let meta: Value = serde_json::from_str(cad::design(i).unwrap().inspection).unwrap();
        let wrong = pass(i, 1., true)?;
        let coarse = pass(i, 1., false)?;
        let fine = pass(i, 0.5, false)?;
        let fits = |r: &Value| {
            r["too_deep"] == 0
                && r["too_high"] == 0
                && r["step_check"]["failed"] == 0
                && r["volume_pct"].as_f64().unwrap().abs() < 0.05
                && r["peak_load"].as_f64().unwrap() < 1.
                && r["support"]["loose"] == 0
                && r["support"]["unsupported"] == 0
                && r["stop"].is_null()
        };
        let ok = fits(&coarse)
            && fits(&fine)
            && wrong["stop"].is_null()
            && wrong["step_check"]["failed"] != 0
            && (wrong["too_deep"] != 0 || wrong["too_high"] != 0);
        rows.push(
            json!({"ok":ok,"cad":meta,"control":wrong,"production_plan":coarse,"refinement":fine}),
        );
    }
    println!("{}", serde_json::to_string_pretty(&rows).unwrap());
    if rows.iter().any(|v| v["ok"] != true) {
        return Err("CAD 检验或错刀对照未通过".into());
    }
    Ok(())
}
