use cnc_engine::{audit, program::Setup, sim::Simulation};
use glam::Vec3;

#[test]
fn fixtures_rest_on_the_platter_and_shoes_block_the_cutter() {
    for (round, parallels) in [(true, false), (false, false), (false, true)] {
        let s = Setup {
            round,
            parallels,
            ..Setup::default()
        };
        let bottom = -s.height - s.lift();
        let mut sim = Simulation::new(s.clone(), "G0 Z20\nM30").unwrap();
        assert!(sim.seek(f64::MAX).alarm.is_none());
        let support = audit::support(&sim.stock, &s);
        assert_eq!(support["loose"], 0, "{support}");
        assert_eq!(support["jaw_contacts"], if round { 4 } else { 2 });
        for (jaw, size) in s.jaws() {
            let (base, d) = Setup::shoe(&(jaw, size));
            assert!((jaw.z - size.z * 0.5 - bottom).abs() < 1e-5);
            assert!((base.z - d.z * 0.5 - bottom).abs() < 1e-5);
            assert!((base.z + d.z * 0.5) <= jaw.z + size.z * 0.5);
            let delta = (base - jaw).abs() - (d + size) * 0.5;
            assert!((delta.max_element()).abs() < 1e-5);
            assert!((base.abs() + 0.5 * d).truncate().length() < 143.);
        }
        for (center, size) in s.rails() {
            assert!((center - size * 0.5 - Vec3::Z * bottom).z.abs() < 1e-5);
        }
    }
    let s = Setup::default();
    let mut sim = Simulation::new(s, "G0 Y82 Z5\nM3 S4000\nG1 Z-30 F120\nM30").unwrap();
    let alarm = sim.seek(f64::MAX).alarm.unwrap();
    assert!(alarm.reason.contains("夹爪固定座"), "{alarm:?}");
    assert_eq!(sim.stock.removed, 0.);
}

#[test]
fn bonding_keeps_the_blank_off_the_platter_and_guards_the_film() {
    let s = Setup {
        bonded: true,
        jaw: 0.,
        height: 12.,
        ..Setup::default()
    };
    assert_eq!(s.lift(), 6.);
    assert_eq!(s.jaws().len(), 0);
    let mut sim =
        Simulation::new(s.clone(), "G0 Z5\nM3 S4500\nG1 Z-12 F150\nG1 Z-12.1\nM30").unwrap();
    let alarm = sim.seek(f64::MAX).alarm.unwrap();
    assert!(
        alarm.reason.contains("粘接底板") && alarm.line == 4,
        "{alarm:?}"
    );
    let support = audit::support(&sim.stock, &s);
    assert_eq!(support["fasteners"], 6);
    assert_eq!(support["loose"], 0);
    assert!(support["seated_mm2"].as_f64().unwrap() > 1000.);
    let loose = Setup { bonded: false, ..s };
    assert_eq!(audit::support(&sim.stock, &loose)["loose"], 1);
}
