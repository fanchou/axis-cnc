//! Offline reference values. Keep the visual and load preset in one record.
//! Kc is a constant for our power estimate, not a feed/speed prescription.
use crate::program::Setup;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize)]
pub struct Preset {
    id: &'static str,
    name: &'static str,
    density: f32, // g / cm^3
    kc: f32,      // nominal N / mm^2
    swatch: u32,
    #[serde(skip)]
    finish: [f32; 4], // linear RGB and reflection weight
}

#[allow(
    clippy::approx_constant,
    reason = "0.318 is the titanium blue channel in linear RGB"
)]
pub static PRESETS: &[Preset] = &[
    Preset {
        id: "aluminum",
        name: "铝合金",
        density: 2.70,
        kc: 750.,
        swatch: 0xc4ced7,
        finish: [0.718, 0.748, 0.77, 0.47],
    },
    Preset {
        id: "steel",
        name: "中碳钢",
        density: 7.85,
        kc: 1500.,
        swatch: 0x8394a5,
        finish: [0.31, 0.377, 0.44, 0.36],
    },
    Preset {
        id: "stainless",
        name: "奥氏体不锈钢",
        density: 7.93,
        kc: 2150.,
        swatch: 0xafb8bf,
        finish: [0.50, 0.544, 0.56, 0.60],
    },
    Preset {
        id: "iron",
        name: "灰铸铁",
        density: 7.20,
        kc: 1150.,
        swatch: 0x62676b,
        finish: [0.153, 0.166, 0.177, 0.105],
    },
    Preset {
        id: "brass",
        name: "黄铜",
        density: 8.55,
        kc: 700.,
        swatch: 0xddad51,
        finish: [0.88, 0.63, 0.245, 0.47],
    },
    Preset {
        id: "copper",
        name: "紫铜",
        density: 8.93,
        kc: 700.,
        swatch: 0xd58055,
        finish: [0.87, 0.458, 0.302, 0.52],
    },
    Preset {
        id: "titanium",
        name: "钛合金",
        density: 4.43,
        kc: 2110.,
        swatch: 0x998f85,
        finish: [0.388, 0.353, 0.318, 0.235],
    },
];

impl Setup {
    fn preset(&self) -> Option<&'static Preset> {
        PRESETS.iter().find(|p| p.id == self.material)
    }
    pub fn resolve_material(&mut self) -> Result<(), String> {
        if self.material.is_empty() {
            // Unlabelled legacy projects retain their exact archived numbers.
            self.material = PRESETS
                .iter()
                .find(|p| p.density == self.density && p.kc == self.kc)
                .map_or("custom", |p| p.id)
                .into();
        }
        if let Some(p) = self.preset() {
            self.kc = p.kc;
            self.density = p.density;
        } else if self.material != "custom" {
            return Err("未知的工件材质".into());
        }
        Ok(())
    }
    pub fn finish(&self) -> [f32; 4] {
        self.preset().map_or([0.56, 0.58, 0.60, 0.36], |p| p.finish)
    }
    pub fn change_material(&mut self, input: &Value) -> Result<(), String> {
        let mut draft = self.clone();
        draft.material = input["material"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("请选择材质")?
            .to_owned();
        if draft.material == "custom" {
            draft.kc = input["kc"].as_f64().ok_or("请填写比切削力")? as f32;
            draft.density = input["density"].as_f64().ok_or("请填写密度")? as f32;
        }
        draft.resolve_material()?;
        draft.validate()?;
        *self = draft;
        Ok(())
    }
    pub fn material_summary(&self, initial: f64, removed: f64) -> Value {
        let grams = self.density as f64 * 0.001;
        json!({"id":self.material,"name":self.preset().map_or("自定义",|p|p.name),
            "density":self.density,"kc":self.kc,"initial_g":initial*grams,
            "remaining_g":(initial-removed).max(0.)*grams,"chips_g":removed*grams})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_invalid_custom_are_lossless() {
        let mut s = Setup {
            material: String::new(),
            density: 5.13,
            kc: 1276.,
            ..Setup::default()
        };
        s.resolve_material().unwrap();
        assert_eq!(s.material, "custom");
        assert!(s
            .change_material(&json!({"material":"custom","kc":2000,"density":0}))
            .is_err());
        assert_eq!((s.density, s.kc), (5.13, 1276.));
        for p in PRESETS {
            s.change_material(&json!({"material":p.id})).unwrap();
            assert_eq!((s.density, s.kc), (p.density, p.kc));
            assert_eq!(s.finish(), p.finish);
        }
    }
}
