//! End-to-end CAD to NC to material checks with the unmodified curved targets.
use cnc_engine::{cnc_command, cnc_create, cnc_destroy};
use serde_json::{json, Value};
use std::ffi::CStr;
use std::path::PathBuf;

struct Session(*mut cnc_engine::Renderer);
impl Session {
    fn run(&self, input: Value) -> Value {
        let bytes = serde_json::to_vec(&input).unwrap();
        let ptr = unsafe { cnc_command(self.0, bytes.as_ptr(), bytes.len()) };
        let reply: Value =
            serde_json::from_slice(unsafe { CStr::from_ptr(ptr.cast()) }.to_bytes()).unwrap();
        assert!(reply.get("error").is_none(), "{}", reply["error"]);
        reply
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { cnc_destroy(self.0) }
    }
}
fn imported(key: &str, finish: Value) -> (Session, Value) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut original: Value = serde_json::from_slice(
        &std::fs::read(root.join(format!("cad/advanced/validation/{key}.axis"))).unwrap(),
    )
    .unwrap();
    let base = original["code"]
        .as_str()
        .unwrap()
        .split("(BALL SURFACE")
        .next()
        .unwrap()
        .to_owned()
        + "M30\n";
    original["setup"]["tools"].as_array_mut().unwrap().pop();
    let run = Session(cnc_create());
    let folder = if key == "saddle" {
        "axis516"
    } else {
        "axis519"
    };
    let stl = root.join(format!("reports/{folder}/import/{key}/{key}.stl"));
    let job=run.run(json!({"op":"solid_cam","path":stl,"setup":original["setup"],"code":base,"ball_finish":finish}));
    (run, job)
}
#[test]
#[ignore = "needs a wgpu adapter and CAD assets"]
fn straight_generators_are_cut_along_the_extrusion() {
    let (a, j) = imported(
        "saddle",
        json!({"diameter":4.,"step":0.20,"tilt":22.,"precision":true,"polish":true}),
    );
    assert!(j["code"].as_str().unwrap().contains("RULED FINISH"));
    assert!(j["segments"].as_u64().unwrap() < 15000);
    let v = a.run(json!({"op":"inspect_all"}));
    assert_eq!(v["qualified"], true);
    assert_eq!(v["solid"]["missing_mm3"], 0.);
    assert!(v["solid"]["residual_mm3"].as_f64().unwrap() < 0.8);
}
#[test]
#[ignore = "needs a wgpu adapter and CAD assets"]
fn sphere_keeps_joint_cut_and_crosses_the_fine_pass() {
    let (a, j) = imported(
        "bowl",
        json!({"diameter":3.,"step":0.24,"tilt":24.,"precision":true,"polish":true,
        "flow":{"lead":5.0,"lean":3.,"max_tilt":24.,"scallop":0.004}}),
    );
    assert!(j["code"].as_str().unwrap().contains("CROSS FINISH"));
    assert!(j["timeline"]["joint_segments"].as_u64().unwrap() > 10000);
    let v = a.run(json!({"op":"inspect_all"}));
    assert!(v["rotary"]["joint_removed_mm3"].as_f64().unwrap() > 60.);
    for axis in ["x", "y"] {
        let s = &v["lateral"][axis];
        assert_eq!(
            s["passed"],
            true,
            "{axis} {} {} {} {} / {:?} {:?}",
            s["high"],
            s["deep"],
            s["refined"]["high"],
            s["refined"]["deep"],
            s["left_at"],
            s["over_at"]
        );
    }
    assert_eq!(v["qualified"], true);
    assert!(v["solid"]["residual_mm3"].as_f64().unwrap() < 0.05);
}

#[test]
#[ignore = "needs a wgpu adapter"]
fn six_wall_and_surface_jobs_keep_their_actual_mesh_and_cut_less_excess() {
    let a = Session(cnc_create());
    for (key, limit) in [
        ("rocker", 13.),
        ("rose", 17.),
        ("gear", 46.),
        ("yoke", 365.),
        ("barrel", 292.),
        ("impeller", 1140.),
    ] {
        a.run(json!({"op":"workpiece","key":key,"optimized":false}));
        let mesh = a.run(json!({"op":"geometry"}));
        let j = a.run(json!({"op":"workpiece","key":key,"optimized":true}));
        assert_eq!(a.run(json!({"op":"geometry"})), mesh, "{key}");
        assert_eq!(j["optimized"], true, "{key}");
        let report = a.run(json!({"op":"verify"}));
        assert!(report["alarm"].is_null(), "{key}: {}", report["alarm"]);
        assert!(
            report["solid"]["residual_mm3"].as_f64().unwrap() < limit,
            "{key}"
        );
        assert_eq!(report["solid"]["deep"], 0, "{key}");
        if key == "impeller" {
            assert_eq!(report["solid"]["missing_mm3"], 0.);
            assert!(report["process"]["flex_um"].as_f64().unwrap() < 50.);
            assert!(j["code"].as_str().unwrap().contains("BLADE ROOT FINISH"));
            let routes = &report["routing"];
            assert_eq!(routes["sweep"]["passed"], true);
            assert_eq!(routes["sweep"]["blocked"], 0);
            assert!(routes["joint_cuts"].as_u64().unwrap() > 0);
            assert!(routes["removed"].as_f64().unwrap() > 340.);
            let first = &routes["stages"][0];
            assert_eq!(first["selected"], 8);
            assert_eq!(first["options"].as_array().unwrap().len(), 2);
            for item in first["options"].as_array().unwrap() {
                assert!(item["flex_um"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|v| v.as_f64().unwrap() <= 48.));
            }
        }
    }
}
