//! End-to-end rest machining using the same FFI commands as the desktop app.
use cnc_engine::{cnc_command, cnc_create, cnc_destroy};
use serde_json::{json, Value};
use std::ffi::CStr;

struct Engine(*mut cnc_engine::Renderer);
impl Engine {
    fn new() -> Self {
        let p = cnc_create();
        assert!(!p.is_null());
        Self(p)
    }
    fn send(&mut self, input: Value) -> Value {
        let data = serde_json::to_vec(&input).unwrap();
        let response =
            unsafe { CStr::from_ptr(cnc_command(self.0, data.as_ptr(), data.len()).cast()) };
        serde_json::from_slice(response.to_bytes()).unwrap()
    }
    fn ok(&mut self, input: Value) -> Value {
        let answer = self.send(input);
        assert!(answer.get("error").is_none(), "{}", answer["error"]);
        answer
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { cnc_destroy(self.0) };
    }
}
fn die() -> Value {
    let mut job: Value =
        serde_json::from_str(include_str!("../../reports/axis58/die/rough.axis")).unwrap();
    job["op"] = json!("load");
    job
}
fn request() -> Value {
    json!({"op":"rest_plan","diameter":4.0,"flute":18.0,"length":28.0,"holder":18.0,
       "step":0.36, "angle":0.0, "c":0.0, "rpm":8200.0, "feed":380.0, "depth":0.8})
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn stock_guided_pass_roundtrips_and_is_non_destructive_until_accepted() {
    let mut e = Engine::new();
    let job = e.ok(die());
    let base = e.ok(json!({"op":"verify"}));
    let plan = e.ok(request());
    let before = base["solid"]["residual_mm3"].as_f64().unwrap();
    assert!(before > 800.);
    assert_eq!(plan["before"], base["solid"]);
    assert!(plan["after"]["residual_mm3"].as_f64().unwrap() < before * 0.10);
    assert_eq!(plan["after"]["deep"], 0);
    assert_eq!(plan["after"]["missing_mm3"], base["solid"]["missing_mm3"]);
    assert_eq!(plan["tool"], 2);
    assert!(plan["segments"].as_u64().unwrap() < 13000);
    assert_eq!(
        plan["after"]["stock_mm3"],
        e.ok(request())["after"]["stock_mm3"]
    );
    assert_eq!(e.ok(json!({"op":"verify"}))["solid"], base["solid"]);
    let new = e.ok(
        json!({"op":"load","setup":plan["setup"],"code":plan["code"],
        "keep_target":true,"retain":true}),
    );
    assert!(new["total"].as_f64().unwrap() > job["total"].as_f64().unwrap());
    assert_eq!(new["changes"].as_array().unwrap().len(), 1);
    let cut = e.ok(json!({"op":"verify"}));
    assert!(cut["alarm"].is_null());
    assert_eq!(cut["solid"], plan["after"]);
    assert!(cut["removed"].as_f64().unwrap() > base["removed"].as_f64().unwrap() + 720.);
    let t = plan["start"].as_f64().unwrap();
    assert_eq!(
        e.ok(json!({"op":"tool_station","time":t}))["removed"],
        base["removed"]
    );
    assert_eq!(e.ok(json!({"op":"verify"}))["solid"], cut["solid"]);
    let again = e.send(request());
    assert!(
        again["error"].as_str().unwrap_or("").contains("余料"),
        "{}",
        again["error"]
    );
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn indexed_tool_follows_axis_and_preserves_original_geometry() {
    let mut e = Engine::new();
    let src = e.ok(die());
    let mut req = request();
    req["angle"] = json!(20);
    req["c"] = json!(45);
    req["refine"] = json!(true);
    let plan = e.ok(req);
    let nc = plan["code"].as_str().unwrap();
    assert!(nc.starts_with(
        src["code"]
            .as_str()
            .unwrap()
            .trim_end()
            .strip_suffix("M30")
            .unwrap()
    ));
    assert!(nc.contains("A20") && nc.contains("C45"));
    let tail = nc.split_once("(AXIS REST").unwrap().1;
    assert!(
        !tail
            .lines()
            .any(|l| l.starts_with("G0 ") && l.contains(" Z-")),
        "rapid below original blank surface"
    );
    assert!(plan["fine"]["before"]["residual_mm3"].as_f64().unwrap() > 800.);
    assert_eq!(plan["fine"]["after"]["deep"], 0);
    let loaded =
        e.ok(json!({"op":"load","setup":plan["setup"],"code":nc,"retain":true,"keep_target":true}));
    assert_eq!(loaded["model"], src["model"]);
    let cut = e.ok(json!({"op":"verify"}));
    assert!(cut["alarm"].is_null());
    assert_eq!(cut["solid"], plan["after"]);
    assert!(cut["solid"]["residual_mm3"].as_f64().unwrap() < 160.);
    assert_eq!(cut["solid"]["deep"], 0);
    let fine = e.ok(json!({"op":"refine"}));
    assert!(fine["alarm"].is_null());
    assert_eq!(fine["solid"], plan["fine"]["after"]);
    let lateral = e.ok(json!({"op":"lateral"}));
    assert_eq!(lateral["x"]["deep"], 0);
    assert_eq!(lateral["y"]["deep"], 0);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn short_tool_trims_only_reachable_strokes_and_reports_skipped_ones() {
    let mut e = Engine::new();
    e.ok(die());
    let mut req = request();
    req["flute"] = json!(3.0);
    req["length"] = json!(4.);
    let plan = e.ok(req);
    assert!(plan["blocked"].as_u64().unwrap_or(0) > 0);
    assert!(plan["reason"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(plan["gain"].as_f64().unwrap() > 0.);
    e.ok(json!({"op":"load","setup":plan["setup"],"code":plan["code"],"retain":true,"keep_target":true}));
    let cut = e.ok(json!({"op":"verify"}));
    assert!(cut["alarm"].is_null());
    assert_eq!(cut["solid"], plan["after"]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn no_pass_for_finished_block_alarm_missing_geometry_or_invalid_tools() {
    let mut e = Engine::new();
    e.ok(json!({"op":"example","id":0}));
    let mut denied = |r: Value, msg: &str| {
        let v = e.send(r);
        assert!(
            v["error"].as_str().unwrap_or("").contains(msg),
            "{}",
            v["error"]
        );
    };
    denied(request(), "目标");
    let mut clean: Value =
        serde_json::from_str(include_str!("../../cad/advanced/models/rail/both.axis")).unwrap();
    clean["op"] = json!("load");
    e.ok(clean);
    let result = e.send(request());
    assert!(result["error"].as_str().unwrap_or("").contains("余料"));
    let mut blocked = die();
    blocked["code"] = json!("G0 Z-6\nG0 Z25\nM30\n");
    e.ok(blocked);
    assert!(e.send(request())["error"]
        .as_str()
        .unwrap()
        .contains("干涉"));
    let mut ignored = die();
    ignored["code"] = json!("G0 Z15\nM30\nM30\n");
    e.ok(ignored);
    assert!(e.send(request())["error"].as_str().unwrap().contains("M30"));
    e.ok(die());
    for (key, v) in [
        ("step", 0.),
        ("flute", 29.),
        ("angle", 55.),
        ("depth", 0.),
        ("diameter", 0.4),
        ("rpm", 0.),
        ("feed", -1.),
    ] {
        let mut q = request();
        q[key] = json!(v);
        assert!(e.send(q)["error"].is_string(), "{key}");
    }
    assert_eq!(e.ok(json!({"op":"verify"}))["alarm"], Value::Null);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn complete_audit_replays_selected_regions_and_preserves_stock() {
    let mut e = Engine::new();
    e.ok(die());
    let baseline = e.ok(json!({"op":"verify"}));
    let check = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(check["solid"], baseline["solid"]);
    assert_eq!(check["lateral"]["x"], e.ok(json!({"op":"lateral"}))["x"]);
    assert_eq!(
        check["refine"]["solid"],
        e.ok(json!({"op":"refine"}))["solid"]
    );
    let sub = &check["adaptive"];
    assert!(sub["rays"].as_u64().unwrap() > 1000);
    assert!(sub["high"].as_u64().unwrap() > 0);
    assert_eq!(sub["deep"], 0);
    assert_eq!(check["qualified"], false);
    assert!(check["process"]["flex_um"].as_f64().unwrap() > 0.);
    assert_eq!(e.ok(json!({"op":"verify"}))["solid"], baseline["solid"]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn multi_direction_is_sequential_and_full_program_replays_before_acceptance() {
    let mut e = Engine::new();
    e.ok(die());
    let base = e.ok(json!({"op":"verify"}));
    let mut req = request();
    req["op"] = json!("rest_auto");
    req["angle"] = json!(22);
    let plan = e.ok(req);
    assert!(plan["trials"].as_array().unwrap().len() >= 5);
    let stages = plan["stages"].as_array().unwrap();
    assert!(stages.len() >= 2);
    let mut left = base["solid"]["residual_mm3"].as_f64().unwrap();
    for stage in stages {
        assert_eq!(stage["before"], left);
        let next = stage["after"].as_f64().unwrap();
        assert!(next < left);
        left = next;
    }
    assert_eq!(plan["after"]["residual_mm3"], left);
    assert_eq!(e.ok(json!({"op":"verify"}))["solid"], base["solid"]);
    e.ok(json!({"op":"load","setup":plan["setup"],"code":plan["code"],"retain":true,"keep_target":true}));
    let result = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(result["solid"], plan["after"]);
    assert_eq!(result["refine"]["solid"], plan["fine"]["after"]);
    for axis in ["x", "y"] {
        assert_eq!(result["lateral"][axis]["deep"], 0);
    }
    assert_eq!(result["adaptive"], plan["checks"]["adaptive"]);
    assert_eq!(result["alarm"], Value::Null);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn comprehensive_audit_does_not_greenlight_an_alarm_or_an_unverified_target() {
    let mut e = Engine::new();
    e.ok(json!({"op":"example","id":0}));
    let audit = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(audit["qualified"], false);
    let mut spec = die();
    spec["code"] = json!("G0 X0 Y0 Z-4\nM30\n");
    e.ok(spec);
    let stopped = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(stopped["qualified"], false);
    assert!(stopped["alarm"].is_object());
    assert!(stopped["adaptive"].is_null());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn transfer_and_rotary_diagnostics_include_actual_flip() {
    let mut e = Engine::new();
    e.ok(json!({"op":"workpiece","key":"rocker"}));
    let report = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(report["transfer"]["before"]["loose"], 0);
    assert_eq!(report["transfer"]["after"]["loose"], 0);
    assert!(report["transfer"]["after"]["seated_mm2"].as_f64().unwrap() > 0.);
    assert_eq!(report["transfer"]["preserved"], true);
    assert_eq!(report["rotary"]["moving"], 0);
}

#[test]
fn rotary_wrap_covers_the_path_between_coincident_endpoint_axes() {
    use cnc_engine::{
        program::{Point, Setup},
        sim::Simulation,
        sweep::bodies,
    };
    let setup = Setup::default();
    let s = Simulation::new(setup.clone(), "G0 Z12\nM30\n").unwrap();
    let mut m = s.program.moves[0];
    m.from = Point {
        a: -0.2,
        c: 0.,
        ..m.from
    };
    let to = Point {
        a: 0.2,
        c: 180.,
        ..m.from
    };
    let holder = &bodies(&setup, &m, to)[2].0;
    let t = &setup.tools[m.tool];
    let deviation = m.from.axis().distance(m.from.lerp(to, 0.5).axis());
    assert!(holder.r - t.holder * 0.5 - 0.71 * setup.pitch >= t.length * deviation);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn plate_bores_come_from_geometry_and_are_measured_across_depth() {
    let mut e = Engine::new();
    e.ok(json!({"op":"workpiece","key":"plate"}));
    let v = e.ok(json!({"op":"inspect_all"}));
    let rings = v["bores"]["features"]
        .as_array()
        .expect("bore section report");
    assert!(rings.len() >= 12);
    assert_eq!(v["bores"]["unresolved"], 0);
    assert!(rings
        .iter()
        .any(|r| (r["nominal"].as_f64().unwrap() - 5.5).abs() < 0.01));
    for r in rings {
        assert_eq!(r["sections"].as_array().unwrap().len(), 3);
        assert!(r["form_mm"].as_f64().unwrap() < 0.05);
    }
    assert_eq!(v["qualified"], true);
}
#[test]
#[ignore = "requires a wgpu adapter"]
fn library_selects_prevalidated_enhancements_without_replacing_cad() {
    let mut e = Engine::new();
    let base = e.ok(json!({"op":"workpiece","key":"rocker"}));
    let original = e.ok(json!({"op":"geometry"}));
    let improved = e.ok(json!({"op":"workpiece","key":"rocker","optimized":true}));
    assert_eq!(improved["optimized"], true);
    assert_ne!(improved["segments"], base["segments"]);
    assert_eq!(e.ok(json!({"op":"geometry"})), original);
    let v = e.ok(json!({"op":"verify"}));
    assert!(v["alarm"].is_null() && v["solid"]["residual_mm3"].as_f64().unwrap() < 40.);
    assert_eq!(v["solid"]["deep"], 0);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn library_finishing_programs_retain_the_reference_and_tool_pockets() {
    let mut e = Engine::new();
    for (key, marker) in [
        ("gear", "PRECISE INVOLUTE AND WINDOW WALLS"),
        ("yoke", "WEB CROSS AXIS FINISH"),
        ("barrel", "MULTI RADIUS CAM SIDEWALL FINISH"),
        ("impeller", "KEYWAY CORNERS B"),
    ] {
        let base = e.ok(json!({"op":"workpiece","key":key}));
        let geometry = e.ok(json!({"op":"geometry"}));
        let j = e.ok(json!({"op":"workpiece","key":key,"optimized":true}));
        let code = j["code"].as_str().unwrap();
        assert!(code.contains(marker), "missing {key} finishing program");
        assert_eq!(code.matches("AXIS_FLIP_X").count(), 1);
        assert!(code.trim_end().ends_with("M30"));
        assert!(j["setup"]["tools"].as_array().unwrap().len() <= 8);
        assert_eq!(base["setup"]["tolerance"], j["setup"]["tolerance"]);
        assert_eq!(base["setup"]["pitch"], j["setup"]["pitch"]);
        assert_eq!(e.ok(json!({"op":"geometry"})), geometry);
        if key == "impeller" {
            assert!(j["segments"].as_u64().unwrap() > 750_000);
        }
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn rotary_events_keep_indexed_turns_and_joint_feed_distinct() {
    let mut e = Engine::new();
    let mut job = die();
    job["code"] = json!("G0 Z25\nG0 C90\nG0 A15\n(FINISH)\nS5000 M3\nG1 X3 A19 C105 F220\nM5\nM30");
    let result = e.ok(job);
    let stats = &result["timeline"];
    let rows = stats["runs"].as_array().expect("missing rotary metadata");
    assert_eq!(rows.len(), 3);
    for (i, (line, mask, feed)) in [(2, 2, 0), (3, 1, 0), (6, 3, 1)].into_iter().enumerate() {
        assert_eq!(rows[i][2], line);
        assert_eq!(rows[i][4], mask);
        assert_eq!(rows[i][5], feed);
        assert!(rows[i][1].as_f64().unwrap() > rows[i][0].as_f64().unwrap());
    }
    assert_eq!(rows[0][7], 90.0);
    let data = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(stats["joint_segments"], data["rotary"]["simultaneous"]);
    assert_eq!(data["rotary"]["joint_removed_mm3"], 0.0);
    assert_eq!(data["rotary"]["engaged_segments"], 0);
    assert_eq!(stats["phases"][0][1], "finish");
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn independent_side_grids_refine_their_own_extremes() {
    let mut e = Engine::new();
    e.ok(die());
    let report = e.ok(json!({"op":"inspect_all"}));
    for axis in ["x", "y"] {
        let side = &report["lateral"][axis];
        assert!(side["high"].as_u64().unwrap() > 0);
        let sample = &side["refined"];
        assert_eq!(sample["factor"], 4);
        assert!(sample["rays"].as_u64().unwrap() > 0);
        assert_eq!(sample["windows"][0]["at"], side["left_at"]);
        assert!(sample["high"].as_u64().unwrap() > 0);
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn axis_readout_tracks_a_pure_turn_and_tcp_compensation() {
    let mut e = Engine::new();
    let mut job = die();
    job["code"] = json!("G0 Z25\nG0 X10\nG0 C90\nM30");
    let result = e.ok(job);
    let end = result["total"].as_f64().unwrap();
    let start = result["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x[0] == 3)
        .unwrap()[1]
        .as_f64()
        .unwrap();
    let state = |t: f64| unsafe {
        assert!(!cnc_engine::cnc_frame(e.0, 512, 384, t, 0.3, 0.4, 1., 4).is_null());
        (*e.0).data.to_vec()
    };
    let d = state((start + end) * 0.5);
    assert!(d.len() >= 58);
    assert!(d[52] > 0. && d[48] < 0. && d[49] > 0.);
    let omega = d[52].to_radians();
    assert!((d[48] + d[28] * omega).abs() < 0.001);
    assert!((d[53] + d[27] * omega * omega).abs() < 0.01);
    assert!(state(end)[48..58].iter().all(|x| *x == 0.));
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn guided_finish_is_geometry_driven_and_replayable() {
    let mut e = Engine::new();
    e.ok(die());
    let base = e.ok(json!({"op":"verify"}));
    let mut opts = request();
    opts["flow"] = json!({"lead":5.0,"lean":3.,"max_tilt":22.0,"scallop":0.006});
    let p = e.ok(opts);
    let f = &p["flow"];
    assert!(f.is_object(), "no guided finish");
    assert!(f["step"].as_f64().unwrap() < 0.32);
    assert!(f["joint"].as_u64().unwrap() > 10);
    assert!(p["gain"].as_f64().unwrap() > 0.);
    assert_eq!(p["fine"]["after"]["deep"], 0);
    assert_eq!(e.ok(json!({"op":"verify"}))["solid"], base["solid"]);
    let job = e.ok(
        json!({"op":"load","setup":p["setup"],"code":p["code"],"keep_target":true,"retain":true}),
    );
    assert!(job["timeline"]["joint_segments"].as_u64().unwrap() >= f["joint"].as_u64().unwrap());
    let v = e.ok(json!({"op":"inspect_all"}));
    assert_eq!(v["solid"], p["after"]);
    assert!(v["rotary"]["joint_removed_mm3"].as_f64().unwrap() > 0.);
    assert!(v["alarm"].is_null());
    assert_eq!(v["lateral"]["x"]["deep"], 0);
    assert_eq!(v["lateral"]["y"]["deep"], 0);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn invalid_scallop_or_lean_must_not_silently_select_indexing() {
    let mut e = Engine::new();
    e.ok(die());
    for flow in [
        json!({"lead":0,"lean":0,"max_tilt":15,"scallop":-0.1}),
        json!({"lead":0,"lean":70,"max_tilt":22,"scallop":0.01}),
    ] {
        let mut opts = request();
        opts["flow"] = flow;
        assert!(e.send(opts)["error"].is_string());
    }
}
