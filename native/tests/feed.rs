//! End-to-end feed scheduling using the same FFI commands as the desktop app.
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
#[test]
#[ignore = "requires a wgpu adapter"]
fn feed_plan_is_reversible_and_preserves_cut_endpoints_and_stock() {
    let mut e = Engine::new();
    let j = e.ok(json!({"op":"workpiece","key":"rocker"}));
    let v = e.ok(json!({"op":"verify"}));
    let before = v["process"]["flex_um"].as_f64().unwrap();
    assert!(before > 1.);
    let p = e.ok(json!({"op":"feed_plan","limit_um":before*0.42}));
    assert!(p["changed"].as_u64().unwrap() > 0);
    assert_eq!(p["setup"], j["setup"]);
    assert!(p["new_seconds"].as_f64().unwrap() > j["total"].as_f64().unwrap());
    assert!(p["after_um"].as_f64().unwrap() <= before * 0.42);
    assert_eq!(e.ok(json!({"op":"verify"}))["process"], v["process"]);
    let after = e.ok(
        json!({"op":"load","code":p["code"],"setup":j["setup"],"retain":true,"keep_target":true}),
    );
    assert_eq!(after["segments"], j["segments"]);
    let v2 = e.ok(json!({"op":"verify"}));
    for key in ["solid", "removed", "normal", "support", "alarm"] {
        assert_eq!(v2[key], v[key], "{key}");
    }
    assert_eq!(v2["process"]["flex_um"], p["after_um"]);
    assert!(e.send(json!({"op":"feed_plan","limit_um":-2.}))["error"].is_string());
}
