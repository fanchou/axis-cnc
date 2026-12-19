use cnc_engine::{cnc_command, cnc_create, cnc_destroy, Renderer};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr};

struct Engine(*mut Renderer);
impl Engine {
    fn new() -> Self {
        Self(cnc_create())
    }
    fn cmd(&self, req: Value) -> Value {
        let bytes = req.to_string().into_bytes();
        let ptr = unsafe { cnc_command(self.0, bytes.as_ptr(), bytes.len()) };
        assert!(!ptr.is_null());
        let text = unsafe { CStr::from_ptr(ptr as *const c_char) }
            .to_str()
            .unwrap()
            .to_owned();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert!(
            v.get("error").is_none(),
            "unexpected engine error: {}",
            v["error"]
        );
        v
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { cnc_destroy(self.0) };
    }
}

#[test]
fn tapered_and_stepped_shank_stiffness_and_cutting() {
    let eng = Engine::new();
    let make_setup = |shank: f64, taper: f64| {
        json!({
            "width": 30.0, "depth": 30.0, "height": 20.0,
            "pitch": 0.5, "jaw": 0.0, "rapid": 6000.0, "accel": 600.0,
            "material": "aluminum", "density": 2.7, "kc": 750.0,
            "round": false, "bonded": true, "parallels": false,
            "precise_arcs": true,
            "tolerance": { "left_mm": 0.05, "over_mm": 0.02, "rough_stock_mm": 0.15 },
            "drive": {
                "rpm_per_second": 4800.0, "change_seconds": 3.0,
                "power_kw": 7.5, "torque_nm": 18.0,
                "a_deg_s": 90.0, "c_deg_s": 90.0,
                "full_tilt": true, "pockets": 16
            },
            "tools": [{
                "id": 1, "diameter": 1.0, "flute": 30.0, "length": 36.0,
                "holder": 18.0, "shank": shank, "taper": taper,
                "ball": true, "profile": "standard", "angle": 0.0, "tip": 0.0, "corner": 0.0, "teeth": 2
            }]
        })
    };
    let code = "G90 G21 G17\nT1 M6\nM3 S12000\nM8\nG0 X-8 Y0 Z5\nG1 Z-1.0 F200\nG1 X8 Y0 Z-1.0 A15 C30 F300\nG0 Z8\nG0 A0 C0\nM9\nM5\nM30\n";

    eng.cmd(json!({ "op": "load", "setup": make_setup(0.0, 0.0), "code": code }));
    let straight = eng.cmd(json!({ "op": "verify" }));
    let flex_straight = straight["process"]["flex_um"].as_f64().unwrap();
    let rem_straight = straight["removed"].as_f64().unwrap();

    eng.cmd(json!({ "op": "load", "setup": make_setup(5.0, 1.8), "code": code }));
    let tapered = eng.cmd(json!({ "op": "verify" }));
    let flex_tapered = tapered["process"]["flex_um"].as_f64().unwrap();
    let rem_tapered = tapered["removed"].as_f64().unwrap();

    assert!(rem_straight > 1.0 && rem_tapered >= rem_straight);
    assert!(
        flex_tapered * 10.0 < flex_straight,
        "expected >=10x lower flex: straight={flex_straight} tapered={flex_tapered}"
    );
}

#[test]
fn sixteen_pocket_atc_exchange_succeeds() {
    let eng = Engine::new();
    let mut tools = Vec::new();
    for id in 1..=12u32 {
        tools.push(json!({
            "id": id, "diameter": 4.0, "flute": 12.0, "length": 20.0,
            "holder": 18.0, "shank": 6.0, "taper": 0.0,
            "ball": false, "profile": "standard", "angle": 0.0, "tip": 0.0, "corner": 0.0, "teeth": 3
        }));
    }
    let setup = json!({
        "width": 30.0, "depth": 30.0, "height": 12.0,
        "pitch": 0.5, "jaw": 0.0, "rapid": 6000.0, "accel": 600.0,
        "material": "aluminum", "density": 2.7, "kc": 750.0,
        "round": false, "bonded": true, "parallels": false,
        "precise_arcs": true,
        "tolerance": { "left_mm": 0.05, "over_mm": 0.02, "rough_stock_mm": 0.15 },
        "drive": {
            "rpm_per_second": 4800.0, "change_seconds": 3.0,
            "power_kw": 7.5, "torque_nm": 18.0,
            "a_deg_s": 90.0, "c_deg_s": 90.0,
            "full_tilt": false, "pockets": 16
        },
        "tools": tools
    });
    let code = "G90 G21 G17\nT1 M6\nM3 S6000\nG0 X0 Y0 Z5\nG1 Z-1 F200\nG0 Z15\nT12 M6\nM3 S6000\nG0 X4 Y0 Z5\nG1 Z-1 F200\nG0 Z15\nM5\nM30\n";
    let loaded = eng.cmd(json!({ "op": "load", "setup": setup, "code": code }));
    assert_eq!(loaded["changes"].as_array().unwrap().len(), 1);
    let v = eng.cmd(json!({ "op": "verify" }));
    assert!(v["alarm"].is_null());
}

#[test]
fn optimize_air_preserves_geometry_and_cuts_air_time() {
    let eng = Engine::new();
    let setup = json!({
        "width": 40.0, "depth": 40.0, "height": 12.0,
        "pitch": 0.5, "jaw": 0.0, "rapid": 8000.0, "accel": 600.0,
        "material": "aluminum", "density": 2.7, "kc": 750.0,
        "round": false, "bonded": true, "parallels": false,
        "precise_arcs": true,
        "tolerance": { "left_mm": 0.05, "over_mm": 0.02, "rough_stock_mm": 0.15 },
        "drive": {
            "rpm_per_second": 4800.0, "change_seconds": 3.0,
            "power_kw": 7.5, "torque_nm": 18.0,
            "a_deg_s": 90.0, "c_deg_s": 90.0,
            "full_tilt": false, "pockets": 8
        },
        "tools": [{
            "id": 1, "diameter": 4.0, "flute": 12.0, "length": 20.0,
            "holder": 18.0, "shank": 0.0, "taper": 0.0,
            "ball": false, "profile": "standard", "angle": 0.0, "tip": 0.0, "corner": 0.0, "teeth": 3
        }]
    });
    let code = concat!(
        "G90 G21 G17\nT1 M6\nM3 S8000\nM8\n",
        "G0 X-15 Y0 Z6\nG1 Z-2 F120\nG1 X15 F300\nG0 Z6\n",
        "G1 X-15 Y0 Z4 F60\nG1 X15 Y0 Z4 F60\nG1 X-15 Y0 Z4 F60\n",
        "G0 Z15\nM9\nM5\nM30\n"
    );
    eng.cmd(json!({ "op": "load", "setup": setup, "code": code }));
    let opt = eng.cmd(json!({
        "op": "optimize_air",
        "air_feed": 4000.0,
        "pad_lines": 0,
        "drop_empty": false,
        "fine_check": false
    }));
    assert!(opt["saved_seconds"].as_f64().unwrap() > 20.0);
    assert!(opt["coarse_delta_mm3"].as_f64().unwrap().abs() < 1e-9);
    assert!(opt["boosted_lines"].as_u64().unwrap() >= 3);
}

#[test]
fn embedded_523_workpieces_load_without_error() {
    let eng = Engine::new();
    for key in ["rose", "rocker", "gear", "barrel", "yoke", "impeller"] {
        let j = eng.cmd(json!({ "op": "workpiece", "key": key, "optimized": true }));
        assert!(j["segments"].as_u64().unwrap() > 1000, "{key}");
    }
}
