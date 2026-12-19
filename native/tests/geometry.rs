use cnc_engine::{cam, export_stl, parts, program::Setup, sim::Simulation, stock::Stock};
const DIE: &[u8] = include_bytes!("../../examples/wave-die.stl");
#[test]
fn stl_to_gcode_to_cut_surface() {
    let setup = Setup {
        width: 76.,
        depth: 56.,
        round: false,
        height: 20.,
        jaw: 4.,
        pitch: 0.35,
        ..Setup::default()
    };
    let stock = Stock::new(&setup);
    let target = cam::Target::read(DIE, &setup, &stock).unwrap();
    let code = target
        .generate(
            &setup,
            &stock,
            cam::Pass {
                tool: 1,
                stepover: 1.5,
                stepdown: 3.,
                feed: 850.,
                rpm: 8500.,
            },
            None,
        )
        .unwrap();
    assert!(code.lines().count() > 200);
    let mut job = Simulation::new(setup, &code).unwrap();
    assert!(job.seek(f64::MAX).alarm.is_none());
    let (low, high, volume) = target.deviation(&job.stock);
    assert!(
        low >= -0.001 && high < target.size.z && volume > 0.,
        "{low} {high} {volume}"
    );
    assert!(job.stock.removed > 10000.);
    let restored =
        cam::Target::decode(&stock, &target.encode(), target.size.to_array(), 20.).unwrap();
    assert_eq!(restored.heights, target.heights);
}
#[test]
fn closed_mesh_as_blank_rewinds_and_reloads() {
    let mut s = Setup::default();
    let raw = cam::import_stock(DIE, &mut s).unwrap();
    assert_eq!((s.width, s.depth), (64., 44.));
    assert!(raw.initial > 11000. && raw.initial < 20000.);
    let loaded = Stock::decode(&s, &raw.encode()).unwrap();
    assert_eq!(loaded.initial, raw.initial);
    let mut a = Simulation::with_stock(s, "M3 S3000\nG1 Z-3 F120\nG0 Z10", Some(loaded)).unwrap();
    assert!(a.seek(1e6).alarm.is_none());
    assert!(a.stock.removed > 50.);
    a.seek(0.);
    assert_eq!(a.stock.removed, 0.);
}
#[test]
fn rejects_bad_stl() {
    let mut s = Setup::default();
    assert!(cam::import_stock(b"solid bad\nvertex NaN 0 0\nendsolid", &mut s).is_err());
    assert!(cam::import_stock(&DIE[..DIE.len() - 1], &mut s).is_err());
    let open = b"solid\nvertex 0 0 0\nvertex 20 0 10\nvertex 20 20 5\nendsolid";
    assert!(cam::import_stock(open, &mut s).is_err());
}
#[test]
fn stl_volume_and_mesh_roundtrip() {
    let mut s = Setup {
        width: 28.,
        depth: 24.,
        round: false,
        pitch: 0.5,
        height: 16.,
        jaw: 0.,
        ..Setup::default()
    };
    let mut job = Simulation::new(
        s.clone(),
        "G0 X-5 Z2\nM3 S5000\nG1 Z-2 F200\nG1 X5 Z-6\nG0 Z10",
    )
    .unwrap();
    assert!(job.seek(f64::MAX).alarm.is_none());
    let path = std::env::temp_dir().join(format!("axis-test-{}.stl", std::process::id()));
    let n = export_stl(&job.stock, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(bytes.len(), 84 + n * 50);
    let mut edges = std::collections::HashMap::new();
    let mut volume = 0.;
    for tri in bytes[84..].chunks_exact(50) {
        let v: [glam::Vec3; 3] = std::array::from_fn(|i| {
            glam::Vec3::from_array(bytemuck::pod_read_unaligned(&tri[12 + i * 12..24 + i * 12]))
        });
        volume += v[0].dot(v[1].cross(v[2])) as f64 / 6.;
        for i in 0..3 {
            let p = v[i].to_array().map(f32::to_bits);
            let q = v[(i + 1) % 3].to_array().map(f32::to_bits);
            *edges.entry((p.min(q), p.max(q))).or_insert(0) += 1;
        }
    }
    assert!(edges.values().all(|&n| n == 2));
    let reloaded = cam::import_stock(&bytes, &mut s).unwrap();
    let expected = job.stock.initial - job.stock.removed;
    assert!((expected - volume).abs() < 0.1, "{expected} {volume}");
    assert!((reloaded.initial - expected).abs() < 0.01);
}
#[test]
fn all_samples_match_their_intent() {
    for i in 0..4 {
        let (s, code) = parts::example(i);
        let mut job = Simulation::new(s, &code).unwrap();
        let end = job.seek(f64::MAX);
        assert_eq!(end.alarm.is_some(), i == 2, "{i} {:?}", end.alarm);
        let removed = job.stock.removed;
        if i != 2 {
            assert!(removed > 100.);
        }
        job.seek(job.program.total * 0.31);
        job.seek(f64::MAX);
        assert!((removed - job.stock.removed).abs() < 1e-4);
    }
}
#[test]
fn complete_gouge_is_not_reported_as_zero_deviation() {
    let s = Setup {
        width: 76.,
        depth: 56.,
        round: false,
        height: 20.,
        jaw: 0.,
        pitch: 0.25,
        ..Setup::default()
    };
    let mut sim = Simulation::new(s.clone(), "M3 S4000\nG1 Z-20 F100").unwrap();
    let top = cam::Target::read(DIE, &s, &sim.stock).unwrap();
    assert!(sim.seek(f64::MAX).alarm.is_none());
    assert!(top.deviation(&sim.stock).0 < -19.);
}
#[test]
fn camera_only_frame_does_not_recut_stock() {
    let (s, code) = parts::example(0);
    let mut sim = Simulation::new(s, &code).unwrap();
    let t = sim.program.total * 0.321231;
    sim.seek(t);
    let before = sim.stock.clone();
    sim.seek(t);
    assert!(sim.stock.changed_tiles(Some(&before)).is_empty());
}

#[test]
fn two_tool_rest_milling_reduces_excess_without_gouging() {
    let (s, _) = parts::example(0);
    let grid = Stock::new(&s);
    let target = cam::Target::read(DIE, &s, &grid).unwrap();
    let rough = cam::Pass {
        tool: 0,
        stepover: 2.,
        stepdown: 2.,
        feed: 900.,
        rpm: 9000.,
    };
    let fine = cam::Pass {
        tool: 1,
        stepover: 0.25,
        stepdown: 2.,
        feed: 750.,
        rpm: 11000.,
    };
    let mut left = f64::MAX;
    for finish in [None, Some(fine)] {
        let code = target.generate(&s, &grid, rough, finish).unwrap();
        assert_eq!(code.contains("T2 M6"), finish.is_some());
        let mut sim = Simulation::new(s.clone(), &code).unwrap();
        let end = sim.seek(f64::MAX);
        assert!(end.alarm.is_none(), "{:?}", end.alarm);
        let (over, high, volume) = target.deviation(&sim.stock);
        eprintln!(
            "{} segments, {:.1}s, over={over}, high={high}, residual={volume} mm3",
            sim.program.moves.len(),
            end.time
        );
        assert!(over >= -0.001 && volume < left * 0.75);
        if finish.is_some() {
            assert!(high <= s.tolerance.left_mm && over >= -0.0001);
            let fine = cnc_engine::audit::refine_target(&sim, &code, Some(DIE)).unwrap();
            assert!(fine["alarm"].is_null(), "{fine}");
            assert_eq!(fine["profile"]["points"], 772956);
            assert_eq!(fine["profile"]["high"], 0, "{fine}");
            assert_eq!(fine["profile"]["deep"], 0, "{fine}");
        }
        left = volume;
    }
}
