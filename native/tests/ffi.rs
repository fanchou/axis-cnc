//! Exercise exactly the C ABI used by the Flutter isolate. Requires a graphics device.
use cnc_engine::{cnc_command, cnc_create, cnc_data, cnc_destroy, cnc_frame, program::Setup};
use serde_json::{json, Value};
use std::{ffi::CStr, path::Path};

#[test]
#[ignore = "requires a wgpu adapter"]
fn nc_verification_reports_rotary_travel_only_during_material_removal() {
    let ptr = cnc_create();
    assert!(!ptr.is_null());
    let run = |v: Value| {
        let bytes = serde_json::to_vec(&v).unwrap();
        let p = unsafe { CStr::from_ptr(cnc_command(ptr, bytes.as_ptr(), bytes.len()).cast()) };
        serde_json::from_slice::<Value>(p.to_bytes()).unwrap()
    };
    let job = run(json!({"op":"example", "id":23}));
    assert!(job["model"].is_array() && job["design"] == true);
    let v = run(json!({"op":"verify"}));
    assert!(v["alarm"].is_null());
    let ac = &v["rotary"];
    assert!(ac["joint_removed_mm3"].as_f64().unwrap_or_default() > 5000.);
    assert_eq!(ac["a_range_deg"], json!([54., 90.]));
    // Both closed tracks recut the entry near the seam. Travel without
    // fresh chips must be excluded from the 720 degrees programmed.
    assert!((719.0..720.0).contains(&ac["c_travel_deg"].as_f64().unwrap()));
    assert_eq!(job["timeline"]["ranges"][1], json!([54., 90., 360.]));
    let air = run(
        json!({"op":"load","setup":job["setup"],"code":"S6000 M3\nG1 X2 Y2 Z12 A20 C35 F900\nM30"}),
    );
    assert!(air.get("error").is_none());
    let v = run(json!({"op":"verify"}));
    assert!(v["alarm"].is_null());
    assert_eq!(v["rotary"]["engaged_segments"], 0);
    assert!(v["rotary"]["a_range_deg"].is_null());
    assert_eq!(v["rotary"]["c_travel_deg"], 0.0);
    unsafe { cnc_destroy(ptr) };
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn carousel_frames_and_telemetry_follow_the_same_exchange() {
    let ptr = cnc_create();
    assert!(!ptr.is_null());
    let input = serde_json::to_vec(
        &json!({"op":"load","setup":Setup::default(),"code":"T2 M6\nG4 P1\nM30"}),
    )
    .unwrap();
    let reply = unsafe { CStr::from_ptr(cnc_command(ptr, input.as_ptr(), input.len()).cast()) };
    let job: Value = serde_json::from_slice(reply.to_bytes()).unwrap();
    assert_eq!(job["magazine"], json!([0, 1]));
    let edges = &job["changes"][0]["edges"];
    let frame = |i: usize, j: usize| unsafe {
        let t = (edges[i].as_f64().unwrap() + edges[j].as_f64().unwrap()) / 2.;
        let p = cnc_frame(ptr, 832, 512, t, 0., 0.5, 1., 5);
        assert!(!p.is_null());
        (
            *cnc_data(ptr).cast::<[f64; 48]>(),
            std::slice::from_raw_parts(p, 832 * 512 * 4).to_vec(),
        )
    };
    let (old, a) = frame(0, 1);
    let (free, b) = frame(4, 5);
    let (new, c) = frame(7, 8);
    for (t, pockets) in [
        (old[10], json!([null, 2])),
        (free[10], json!([1, 2])),
        (new[10], json!([1, null])),
    ] {
        let request = serde_json::to_vec(&json!({"op":"tool_station","time":t})).unwrap();
        let reply =
            unsafe { CStr::from_ptr(cnc_command(ptr, request.as_ptr(), request.len()).cast()) };
        let state: Value = serde_json::from_slice(reply.to_bytes()).unwrap();
        assert_eq!(state["pockets"], pockets);
        assert!((state["gauge"][0].as_f64().unwrap() + 112.).abs() < 0.0001);
    }
    assert_eq!([old[12], free[12], new[12]], [0., -1., 1.]);
    assert_eq!(free[29], 230.);
    for r in [old, free, new] {
        for k in [13, 16, 18, 19, 22] {
            assert_eq!(r[k], 0.);
        }
    }
    for other in [a, c] {
        assert!(
            b.iter()
                .zip(other)
                .filter(|(u, v)| u.abs_diff(*v) > 15)
                .count()
                > 16000
        );
    }
    // Some MSAA adapters vary slightly even on back-to-back renders of a
    // stationary tool pocket. Require exact replay of the machine state and
    // measure the local render noise separately, bounded below 0.05% of channels.
    let (replayed, image) = frame(4, 5);
    for i in 0..free.len() {
        if !matches!(i, 21 | 30 | 31) {
            // Dirty tiles and wall-clock timings.
            assert_eq!(replayed[i], free[i], "telemetry channel {i}");
        }
    }
    if image != b {
        let error = |x: &[u8], y: &[u8]| {
            x.iter()
                .zip(y)
                .map(|(u, v)| u.abs_diff(*v) as usize)
                .sum::<usize>()
        };
        let mut noise = 0;
        for _ in 0..6 {
            noise = noise.max(error(&image, &frame(4, 5).1));
        }
        let changed = image.iter().zip(&b).filter(|(u, v)| u != v).count();
        let delta = error(&image, &b);
        assert!(
            noise > 0 && changed * 2048 < b.len() && delta * 512 < b.len(),
            "rewind differs in {changed} channels, total error {delta}, stationary noise {noise}"
        );
    }
    unsafe { cnc_destroy(ptr) };
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn sliding_guard_holds_the_cut_and_restores_live_readings() {
    let ptr = cnc_create();
    assert!(!ptr.is_null());
    let job = br#"{"op":"example","id":21}"#;
    let status = unsafe { CStr::from_ptr(cnc_command(ptr, job.as_ptr(), job.len()).cast()) };
    let decoded: Value = serde_json::from_slice(status.to_bytes()).unwrap();
    let t = decoded["total"].as_f64().unwrap() * 0.325;
    let draw = |flags| unsafe {
        let frame = cnc_frame(ptr, 832, 512, t, -0.2, 0.12, 1., flags);
        assert!(!frame.is_null());
        let pixels = std::slice::from_raw_parts(frame, 832 * 512 * 4).to_vec();
        (*cnc_data(ptr).cast::<[f64; 48]>(), pixels)
    };
    let (run, closed) = draw(644);
    assert!(run[13] > 0. && run[16] > 0. && run[19] == 1. && run[22] == 0.);
    for phase in [0, 92, 255, 115] {
        let (held, view) = draw(644 | (phase << 10) | (1 << 18));
        for i in [0, 1, 2, 3, 4, 10, 11, 12, 16, 22, 23, 27, 28, 29] {
            assert_eq!(held[i], run[i]);
        }
        for i in [13, 14, 18, 19, 24, 25, 26] {
            assert_eq!(held[i], 0.);
        }
        if phase > 0 {
            let changed = closed
                .iter()
                .zip(view.iter())
                .filter(|(x, y)| x.abs_diff(**y) > 12)
                .count();
            assert!(changed > 9000);
        }
    }
    let (resumed, _) = draw(644);
    assert_eq!(resumed[..21], run[..21]);
    assert_eq!(resumed[22..30], run[22..30]);
    unsafe { cnc_destroy(ptr) };
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn cnc_project_roundtrip_and_collision() {
    let ptr = cnc_create();
    assert!(!ptr.is_null());
    let run = |payload: Value| -> Value {
        let bytes = serde_json::to_vec(&payload).unwrap();
        let data = unsafe { CStr::from_ptr(cnc_command(ptr, bytes.as_ptr(), bytes.len()).cast()) };
        serde_json::from_slice(data.to_bytes()).unwrap()
    };
    let draw = |t, flags| {
        let pixels = unsafe { cnc_frame(ptr, 640, 480, t, 0., 0.65, 1., flags) };
        assert!(!pixels.is_null());
        let view = unsafe { std::slice::from_raw_parts(pixels, 640 * 480 * 4) };
        assert!(view.chunks_exact(4).any(|c| c != &view[..4]));
        unsafe { *cnc_data(ptr).cast::<[f64; 32]>() }
    };
    let s = Setup {
        width: 76.,
        depth: 56.,
        round: false,
        height: 20.,
        jaw: 4.,
        pitch: 0.35,
        ..Setup::default()
    };
    let die = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/wave-die.stl");
    let job = run(
        json!({"op":"cam","path":die,"setup":s,"tool":1,"stepover":1.5,"stepdown":3.0,"feed":850.0,"rpm":8500.0}),
    );
    assert!(
        job["segments"].as_u64().unwrap_or_default() > 200,
        "{}",
        job["error"]
    );
    assert!(draw(8., 23)[22] == 0.);
    let expected = run(json!({"op":"verify"}));
    assert!(expected["alarm"].is_null() && expected["deviation"][0].as_f64().unwrap() >= -0.001);
    let geometry = run(json!({"op":"geometry"}));
    let invalid = run(json!({"op":"load","setup":s,"code":"G123 X5"}));
    assert!(invalid["error"].is_string());
    assert_eq!(run(json!({"op":"verify"}))["removed"], expected["removed"]);
    let end = run(json!({"op":"load","setup":s,"code":job["code"],"geometry":geometry}));
    assert_eq!(job["model"], end["model"]);
    assert_eq!(
        run(json!({"op":"verify"}))["deviation"],
        expected["deviation"]
    );
    let t = end["total"].as_f64().unwrap();
    let frame = draw(t, 45);
    assert!((frame[10] - t).abs() < 1e-7);
    assert!(expected["left_at"].is_array());
    assert!(frame[9] > 1. && frame[9] - 1. + 1e-5 >= expected["deviation"][1].as_f64().unwrap());
    let file = std::env::temp_dir().join(format!("铣削-{}.stl", std::process::id()));
    let file_info = run(json!({"op":"export","path":file,"time":t}));
    assert!(file_info["triangles"].as_u64().unwrap() > 100);
    let blank = run(json!({"op":"blank","setup":s,"code":"G0 Z15","path":file}));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(blank["custom"], true, "{}", blank["error"]);
    let snap = run(json!({"op":"geometry"}));
    assert!(snap["blank"].is_string());
    run(json!({"op":"example","id":2}));
    let crash = run(json!({"op":"verify"}));
    assert_eq!(crash["alarm"]["line"], 3);
    let blocked = draw(1e6, 23);
    assert_eq!(blocked[22], 1.);
    assert_eq!(blocked[10], crash["time"].as_f64().unwrap());
    assert_eq!(draw(0., 23)[22], 0.);
    assert_eq!(draw(1e6, 23)[22], 1.);
    assert_eq!(
        run(json!({"op":"load","setup":blank["setup"],"geometry":snap,"code":"G0 Z15"}))["custom"],
        true
    );
    assert_eq!(run(json!({"op":"geometry"})), snap);
    let suite = run(json!({"op":"suite"}));
    let cases = suite["cases"].as_array().unwrap();
    assert_eq!(cases.len(), cnc_engine::parts::CATALOG.len());
    assert!(cases.iter().all(|c| c["ok"] == true));
    let plan = run(json!({"op":"example","id":17}));
    assert!(plan["model"].is_array());
    let good = run(json!({"op":"verify"}));
    assert_eq!(good["step"]["failed"], 0);
    assert_eq!(good["step"]["count"], 34);
    let variant = run(json!({"op":"example","id":17,"control":true}));
    assert_eq!(variant["code"], plan["code"]);
    assert!(variant["control"].is_string());
    let wrong = run(json!({"op":"verify"}));
    assert_eq!(wrong["step"]["failed"], 5);
    assert!(wrong["profile"]["deep"].as_u64().unwrap() > 0);
    assert_eq!(draw(1e6, 40)[22], 0.);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cad/models/vee/target.stl");
    let reload = run(
        json!({"op":"reference","path":file,"setup":plan["setup"],"code":plan["code"],"retain":true}),
    );
    assert_eq!(reload["model"], plan["model"]);
    assert_eq!(run(json!({"op":"verify"}))["step"], good["step"]);
    let geometry = run(json!({"op":"geometry"}));
    assert_eq!(
        run(json!({"op":"load","setup":plan["setup"],"code":plan["code"],"geometry":geometry}))
            ["model"],
        plan["model"]
    );
    assert_eq!(run(json!({"op":"verify"}))["step"]["failed"], 0);
    let standard = run(json!({"op":"example","id":10}));
    assert!(standard["catalog"].is_array());
    let v = run(json!({"op":"verify"}));
    assert_eq!(v["support"]["loose"], 0);
    assert_eq!(v["process"]["curve"].as_array().unwrap().len(), 192);
    assert_eq!(draw(1e6, 132)[22], 0.);
    draw(1e6, 36);
    let inclined = run(json!({"op":"probe","u":0.5,"v":0.5}));
    assert_eq!(inclined["z"], 0.); // perspective centre points at the blank's interior
    unsafe {
        cnc_frame(ptr, 640, 480, 1e6, 0., 1.568, 1., 36);
    }
    for input in [
        json!({"op":"probe","x":0,"y":0}),
        json!({"op":"probe","u":0.5,"v":0.5}),
    ] {
        let z = run(input);
        assert_eq!(z["z"], -3., "{z}");
        assert_eq!(z["line"], 6);
    }
    let fine = run(json!({"op":"refine"}));
    assert!(fine["pct"].as_f64().unwrap() < 0.1);
    assert_eq!(run(json!({"op":"verify"}))["removed"], v["removed"]);
    unsafe { cnc_destroy(ptr) };
}
