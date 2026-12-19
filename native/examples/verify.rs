//! Headless G-code/AXIS verifier. Exit codes 0: clear, 1: load/export error, 2: interference, 3: process risk, 4: regression failure.
use base64::Engine;
use cnc_engine::{cam::Target, export_stl, parts, program::Setup, sim::Simulation, stock::Stock};
use serde_json::Value;
use std::{fs, path::Path, time::Instant};

fn run() -> Result<u8, Box<dyn std::error::Error>> {
    let now = Instant::now();
    let mut args = std::env::args().skip(1).peekable();
    let refine = args.next_if(|s| s == "--refine").is_some();
    let mut geometry = Value::Null;
    let (setup, code): (Setup, String) = match args.next() {
        Some(path) if path == "--suite" => {
            let report = cnc_engine::audit::suite()?;
            let ok = report["cases"]
                .as_array()
                .unwrap()
                .iter()
                .all(|case| case["ok"] == true);
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(if ok { 0 } else { 4 });
        }
        Some(path) if path.to_lowercase().ends_with(".axis") => {
            let mut job: Value = serde_json::from_slice(&fs::read(&path)?)?;
            geometry = job["geometry"].take();
            (
                serde_json::from_value(job["setup"].take())?,
                serde_json::from_value(job["code"].take())?,
            )
        }
        Some(path) => {
            let setup = match args.next() {
                Some(file) => serde_json::from_slice(&fs::read(file)?)?,
                None => Setup::default(),
            };
            (setup, fs::read_to_string(path)?)
        }
        None => parts::example(0),
    };
    setup.validate()?;
    let blank = geometry["blank"]
        .as_str()
        .map(|b| Stock::decode(&setup, b))
        .transpose()?;
    let mut sim = Simulation::with_stock(setup, &code, blank)?;
    let target = if let Some(surface) = geometry["surface"].as_str() {
        Some(Target::decode(
            &sim.stock,
            surface,
            serde_json::from_value(geometry["size"].clone())?,
            sim.setup.height,
        )?)
    } else {
        None
    };
    let result = sim.seek(f64::MAX);
    let raw = geometry["stl"]
        .as_str()
        .map(|s| base64::engine::general_purpose::STANDARD.decode(s))
        .transpose()?;
    let step = if let Some(bytes) = &raw {
        let check = Target::read(bytes, &sim.setup, &sim.stock)?;
        if target
            .as_ref()
            .is_none_or(|t| t.heights != check.heights || t.size != check.size)
        {
            return Err("工程目标与嵌入几何不匹配".into());
        }
        cnc_engine::cad::gauges(&mut sim, bytes)?
    } else {
        None
    };
    let step_bad = step.as_ref().is_some_and(|v| v["failed"] != 0);
    if refine {
        let mut report = cnc_engine::audit::refine_target(&sim, &code, raw.as_deref())?;
        report["step"] = serde_json::to_value(&step)?;
        report["original_alarm"] = serde_json::to_value(&result.alarm)?;
        report["original_support"] = cnc_engine::audit::support(&sim.stock, &sim.setup);
        report["original_load"] = sim.cutting_summary()["ratio"].clone();
        if let Some(t) = &target {
            let d = t.check(&sim.stock, &sim.setup.tolerance);
            report["original_surface"] = serde_json::json!({"rms":d.rms,"points":d.count,"deep":d.too_deep,
                "high":d.too_high,"over":d.values.0.abs(),"left":d.values.1});
        }
        let risk =
            |k: &str| report[k]["bodies"] == 0 || report[k]["loose"].as_u64().unwrap_or(0) > 0;
        let overload = |k: &str| report[k].as_f64().unwrap_or(0.) > 1.;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(if result.alarm.is_some() || !report["alarm"].is_null() {
            2
        } else if step_bad
            || report["profile"]["points"] != report["profile"]["within"]
            || report["original_surface"]["deep"].as_u64().unwrap_or(0) > 0
            || report["original_surface"]["high"].as_u64().unwrap_or(0) > 0
            || risk("original_support")
            || risk("support")
            || overload("original_load")
            || overload("peak_load")
        {
            3
        } else {
            0
        });
    }
    println!(
        "{} 段，{:.2} mm，{:.3}/{:.3} s，去除 {:.3} mm³，用时 {:?}",
        sim.program.moves.len(),
        sim.program.length,
        result.time,
        sim.program.total,
        sim.stock.removed,
        now.elapsed()
    );
    if let Some(alarm) = result.alarm {
        println!(
            "第 {} 行，{} {:?} {}",
            alarm.line,
            alarm.reason,
            alarm.xyz,
            code.lines().nth(alarm.line - 1).unwrap_or_default()
        );
        return Ok(2);
    }
    let mut out_of_spec = false;
    if let Some(target) = target {
        let check = target.check(&sim.stock, &sim.setup.tolerance);
        let (over, left, extra) = check.values;
        out_of_spec = check.too_deep + check.too_high > 0;
        println!(
            "Z 偏差 RMS {:.6} mm，超出过切公差 {} 点，超出欠切公差 {} 点，共 {} 点",
            check.rms, check.too_deep, check.too_high, check.count
        );
        println!(
            "最大过切 {:.6} mm，最大欠切 {left:.6} mm，上表面多余体积 {extra:.3} mm³",
            over.abs()
        );
    }
    if let Some(c) = step {
        out_of_spec |= step_bad;
        println!(
            "STEP 测点 {}，超差 {}，实体体积偏差 {:.5} mm³",
            c["count"],
            c["failed"],
            c["delta_mm3"].as_f64().unwrap()
        );
    }
    if let Some(path) = args.next() {
        if !path.to_lowercase().ends_with(".stl") || Path::new(&path).exists() {
            return Err("输出路径必须是尚不存在的 .stl 文件".into());
        }
        let n = export_stl(&sim.stock, Path::new(&path))?;
        println!("导出 {n} 个三角面至 {path}");
    }
    let check = cnc_engine::audit::support(&sim.stock, &sim.setup);
    let load = sim.cutting_summary();
    let ratio = load["ratio"].as_f64().unwrap();
    let loose = check["loose"].as_u64().unwrap();
    println!(
        "连通体 {}，夹爪接触 {}/{}，未对夹 {}，估算峰值 {:.3} kW / {:.3} N·m，负载 {:.1}%（行 {}）",
        check["bodies"],
        check["jaw_contacts"],
        check["jaws"],
        loose,
        load["peak_kw"].as_f64().unwrap(),
        load["peak_nm"].as_f64().unwrap(),
        ratio * 100.,
        load["line"]
    );
    Ok(
        if loose > 0 || check["bodies"] == 0 || ratio > 1. || out_of_spec {
            3
        } else {
            0
        },
    )
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::ExitCode::from(code),
        Err(e) => {
            eprintln!("校验失败，{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
