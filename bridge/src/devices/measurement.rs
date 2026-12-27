//! Een meting in leesbare waarden, in dezelfde vorm voor elk toestel en elke verbinding.
//! Wat niet gemeten is, blijft leeg (`null`) en wordt nooit 0.

use serde_json::{json, Value};

/// De fout is een uitleg zonder gegevens uit de meting, want ze komt in het logboek.
pub type Parsed<T> = Result<T, String>;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Refraction {
    pub sphere: Option<f64>,
    pub cylinder: Option<f64>,
    pub axis: Option<f64>,
}

/// Eén meridiaan van het hoornvlies.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Meridian {
    pub mm: Option<f64>,
    pub diopter: Option<f64>,
    pub axis: Option<f64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Keratometry {
    pub r1: Meridian,
    pub r2: Meridian,
    pub average: Meridian,
    pub cylinder: Option<f64>,
    pub cylinder_axis: Option<f64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Pressure {
    pub mmhg: Option<f64>,
    pub kpa: Option<f64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Eye {
    pub refraction: Refraction,
    pub keratometry: Keratometry,
    pub pressure: Pressure,
    pub pupil_size: Option<f64>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Measurement {
    pub model: Option<String>,
    pub vertex_distance: Option<f64>,
    pub pupil_distance_far: Option<f64>,
    pub pupil_distance_near: Option<f64>,
    pub right: Eye,
    pub left: Eye,
}

impl Eye {
    fn to_json(&self) -> Value {
        let (r, k, p) = (&self.refraction, &self.keratometry, &self.pressure);
        let meridian = |m: &Meridian| json!({ "mm": m.mm, "diopter": m.diopter, "axis": m.axis });
        json!({
            "refraction": (*r != Refraction::default()).then(|| json!({ "sphere": r.sphere, "cylinder": r.cylinder, "axis": r.axis })),
            "keratometry": (*k != Keratometry::default()).then(|| json!({
                "r1": meridian(&k.r1), "r2": meridian(&k.r2),
                "average": { "mm": k.average.mm, "diopter": k.average.diopter },
                "cylinder": { "diopter": k.cylinder, "axis": k.cylinder_axis },
            })),
            "pressure": (*p != Pressure::default()).then(|| json!({ "mmHg": p.mmhg, "kPa": p.kpa })),
            "pupilSize": self.pupil_size,
        })
    }
}

impl Measurement {
    /// Weigert een meting zonder waarden en waarden die niet kunnen: dan is ze fout gelezen.
    pub fn check(self) -> Parsed<Self> {
        let eyes = [&self.right, &self.left];
        if eyes.iter().all(|eye| **eye == Eye::default()) && self.pupil_distance_far.is_none() {
            return Err("er staan geen meetwaarden in".into());
        }
        let within = |values: &[Option<f64>], low: f64, high: f64| values.iter().flatten().all(|v| (low..=high).contains(v));
        let possible = eyes.iter().all(|eye| {
            let (r, k) = (&eye.refraction, &eye.keratometry);
            within(&[r.axis, k.r1.axis, k.r2.axis, k.cylinder_axis], 0.0, 180.0)
                && within(&[r.sphere, r.cylinder, k.cylinder], -40.0, 40.0)
                && within(&[k.r1.mm, k.r2.mm, k.average.mm], 3.0, 15.0)
                && within(&[k.r1.diopter, k.r2.diopter, k.average.diopter], 20.0, 115.0)
                && within(&[eye.pressure.mmhg], 0.0, 99.0)
        });
        if possible {
            Ok(self)
        } else {
            Err("er staat een onmogelijke waarde in".into())
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "model": self.model,
            "vertexDistance": self.vertex_distance,
            "pupilDistance": { "far": self.pupil_distance_far, "near": self.pupil_distance_near },
            "right": self.right.to_json(),
            "left": self.left.to_json(),
        })
    }
}

/// Een getal zoals het toestel het schrijft. Leeg, `?` en `ERR` betekenen: niet gemeten.
pub fn number(text: &str) -> Parsed<Option<f64>> {
    let text = text.trim();
    if text.chars().all(|c| c == '?') || text.eq_ignore_ascii_case("ERR") {
        return Ok(None);
    }
    let valid = text.chars().all(|c| c.is_ascii_digit() || "+-.".contains(c));
    // `+ 0.0`: van -0.00 maken we gewoon 0.
    let value = text.parse::<f64>().ok().filter(|_| valid).map(|n| n + 0.0);
    value.map(Some).ok_or_else(|| "een waarde is onleesbaar".into())
}

/// De as die loodrecht op `axis` staat, tussen 1 en 180.
pub fn perpendicular(axis: f64) -> f64 {
    if axis <= 90.0 {
        axis + 90.0
    } else {
        axis - 90.0
    }
}
