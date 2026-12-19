//! Exercise stationary refinement over the same FFI that Flutter calls.
use cnc_engine::{cnc_command, cnc_create, cnc_data, cnc_destroy, cnc_frame};
use serde_json::{json, Value};
use std::ffi::CStr;
const SHIFT: u32 = 23;

#[test]
#[ignore = "requires a wgpu adapter"]
fn stationary_samples_change_coverage_without_advancing_or_ghosting() {
    let ptr = cnc_create();
    assert!(!ptr.is_null());
    let command = |v: Value| {
        let bytes = serde_json::to_vec(&v).unwrap();
        let result =
            unsafe { CStr::from_ptr(cnc_command(ptr, bytes.as_ptr(), bytes.len()).cast()) };
        let reply: Value = serde_json::from_slice(result.to_bytes()).unwrap();
        assert!(reply.get("error").is_none());
        reply
    };
    let job = command(json!({"op":"workpiece","key":"rocker"}));
    let t = job["total"].as_f64().unwrap();
    let frame = |w: u32, h: u32, at: f64, angle: f32, flags: u32, stage: u32| unsafe {
        let p = cnc_frame(ptr, w, h, at, angle, 0.73, 1., flags | (stage << SHIFT));
        assert!(!p.is_null());
        let pixels = std::slice::from_raw_parts(p, (w * (h + 216) * 4) as usize).to_vec();
        (*cnc_data(ptr).cast::<[f64; 48]>(), pixels)
    };
    let draw = |stage| frame(896, 648, t, 0.48, 532, stage);
    let live = 1 << 26;
    let high = frame(1792, 1296, t, 0.48, 532, 0).1;
    let reduced = frame(896, 648, t, 0.48, 532 | live, 0).1;
    for y in 0..648usize {
        for x in 0..896usize {
            let i = 4 * (y * 2 * 1792 + x * 2);
            for k in 0..4 {
                let total: u16 = [0, 4, 1792 * 4, 1792 * 4 + 4]
                    .iter()
                    .map(|&offset| high[i + k + offset] as u16)
                    .sum();
                assert_eq!(
                    reduced[4 * (y * 896 + x) + k],
                    ((total + 2) / 4) as u8,
                    "SSAA at {x}, {y}"
                );
            }
        }
        if y < 216 {
            let first = (1296 + y) * 1792 * 4;
            let second = (648 + y) * 896 * 4;
            assert!(reduced[second..second + 896 * 4] == high[first..first + 896 * 4]);
        }
    }
    let (state, base) = draw(0);
    let mut old = base.clone();
    for stage in 1..=4 {
        let (next, pic) = draw(stage);
        assert_eq!(state[..21], next[..21]);
        assert_eq!(state[22..30], next[22..30]);
        assert_eq!(state[32..], next[32..]);
        let n = 896 * 648 * 4;
        let diff = old[..n]
            .iter()
            .zip(&pic[..n])
            .filter(|(a, b)| a.abs_diff(**b) >= 2)
            .count();
        assert!(diff > 5000, "stage {stage} changed just {diff} channels");
        assert!(pic[n..] == base[n..], "tool inset should stay fixed");
        old = pic;
    }
    assert!(draw(0).1 == base);
    for stage in 1..=4 {
        let (_, p) = draw(stage);
        if stage == 4 {
            assert!(p == old);
        }
    }
    // A skipped prefix or a different camera must start a fresh sequence.
    let shifted = frame(896, 648, t, 0.59, 532, 3);
    assert!(shifted.1 == frame(896, 648, t, 0.59, 532, 1).1);
    let raw = 532 | (1 << 22);
    assert!(frame(896, 648, t, 0.48, raw, 0).1 == frame(896, 648, t, 0.48, raw, 2).1);
    let before = frame(1728, 810, t - 2., 0.31, 32, 0);
    assert!(frame(1728, 810, t - 2., 0.31, 32 | live, 0).1 == before.1);
    assert!(frame(896, 648, t, 0.48, raw | live, 0).1 == frame(896, 648, t, 0.48, raw, 0).1);
    let large = frame(1728, 810, t - 2., 0.31, 32, 1);
    assert!(before.1 != large.1);
    assert_eq!(&before.0[32..], &large.0[32..]);
    assert!(frame(1728, 810, t - 2., 0.31, 32, 0).1 == before.1);
    unsafe { cnc_destroy(ptr) };
}
