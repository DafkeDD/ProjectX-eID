//! Metingen van de Nidek Tonoref II en III via een COM-poort, in de stand `NCP10`.
//!
//! Bron: de interfacehandleiding van de Tonoref II. Een bericht bestaat uit blokken
//! `SOH type STX veld ETB veld ETB … EOT`, gevolgd door een controlegetal van vier hexadecimale cijfers: de som
//! van alle bytes van SOH tot en met EOT. Een CR na ETB of op het einde is een instelling van het toestel en telt
//! niet mee. Van elke soort staat de beste waarde (mediaan, anders de laatste meting) vooraan.
//!
//! Klopt er iets niet, dan wordt het hele bericht geweigerd: een halve of foute meting is gevaarlijker dan geen.

use super::measurement::{number, perpendicular, Eye, Measurement, Parsed, Pressure, Refraction};

const SOH: u8 = 0x01;
const STX: char = '\x02';
const EOT: u8 = 0x04;
const CR: u8 = 0x0d;
const ETB: char = '\x17';

/// Eindigt het bericht op EOT en een controlegetal? Anders kan er nog iets komen.
pub fn complete(data: &[u8]) -> bool {
    let tail: Vec<u8> = data.iter().rev().copied().filter(|b| *b != CR).take(5).collect();
    tail.len() == 5 && tail[4] == EOT && tail[..4].iter().all(u8::is_ascii_hexdigit)
}

pub fn parse(data: &[u8]) -> Parsed<Measurement> {
    let bytes: Vec<u8> = data.iter().copied().filter(|b| *b != CR).collect();
    let mut rest = &bytes[..];
    let mut result = Measurement::default();
    while !rest.is_empty() {
        if rest[0] != SOH {
            return Err("het begin van de meting ontbreekt".into());
        }
        let end = rest.iter().position(|b| *b == EOT).ok_or("de meting is afgebroken")? + 1;
        let (frame, after) = rest.split_at(end);
        let given = after.get(..4).filter(|c| c.iter().all(u8::is_ascii_hexdigit)).and_then(|c| std::str::from_utf8(c).ok());
        let given = given.ok_or("het controlegetal ontbreekt. Zet I/F MODE op het toestel op NCP10")?;
        let sum = frame.iter().fold(0u16, |sum, b| sum.wrapping_add(u16::from(*b)));
        if u16::from_str_radix(given, 16) != Ok(sum) {
            return Err("het controlegetal klopt niet".into());
        }
        // Elke byte wordt één teken, zodat de vaste kolommen kloppen, wat er ook in een naam staat.
        let text: String = frame[1..end - 1].iter().map(|b| char::from(*b)).collect();
        for block in text.split(char::from(SOH)) {
            read_block(&mut result, block)?;
        }
        rest = &after[4..];
    }
    result.check()
}

fn read_block(result: &mut Measurement, block: &str) -> Parsed<()> {
    let (kind, fields) = block.split_once(STX).ok_or("de opbouw van de meting klopt niet")?;
    let kind = kind.to_ascii_uppercase();
    for field in fields.split(ETB) {
        let Some((name, value)) = field.split_at_checked(2) else { continue };
        let eye: &mut Eye = if name.ends_with('L') { &mut result.left } else { &mut result.right };
        // De eerste waarde van elke soort telt; wat volgt zijn de losse metingen.
        match (kind.as_str(), name) {
            (_, "ID") => result.model = value.split_once('/').map(|(_, model)| model.trim().to_string()),
            (_, "VD") => result.vertex_distance = number(value)?,
            ("DRM", "OL" | "OR") if eye.refraction == Refraction::default() => {
                let [sphere, cylinder, axis] = columns(value, [6, 6, 3])?;
                eye.refraction = Refraction { sphere, cylinder, axis };
            }
            ("DKM", " L" | " R") if eye.keratometry.r1.mm.is_none() => {
                let [r1, r2, axis, average] = columns(value, [5, 5, 3, 5])?;
                let k = &mut eye.keratometry;
                (k.r1.mm, k.r2.mm, k.average.mm) = (r1, r2, average);
                (k.r1.axis, k.r2.axis) = (axis, axis.map(perpendicular));
            }
            ("DKM", "DL" | "DR") if eye.keratometry.r1.diopter.is_none() => {
                let [d1, d2, axis, average, cylinder] = columns(value, [5, 5, 3, 5, 6])?;
                let k = &mut eye.keratometry;
                (k.r1.diopter, k.r2.diopter, k.average.diopter) = (d1, d2, average);
                (k.cylinder, k.cylinder_axis) = (cylinder, axis);
            }
            ("DNT", " L" | " R") if eye.pressure == Pressure::default() => {
                // Losse metingen, met op het einde het gemiddelde: `… AV14.0/1.87`.
                if let Some((_, average)) = value.rsplit_once("AV") {
                    let (mmhg, kpa) = average.split_once('/').unwrap_or((average, ""));
                    eye.pressure = Pressure { mmhg: number(mmhg)?, kpa: number(kpa)? };
                }
            }
            (_, "PL" | "PR") if eye.pupil_size.is_none() => [eye.pupil_size] = columns(value, [4])?,
            (_, "PD") if result.pupil_distance_far.is_none() => {
                // Ver, de twee helften, en dichtbij; `??` = niet gemeten.
                [result.pupil_distance_far, _, _, result.pupil_distance_near] = columns(value, [2, 2, 2, 2])?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Getallen op vaste plaatsen. Is de tekst te kort, dan zijn de laatste leeg.
fn columns<const N: usize>(text: &str, widths: [usize; N]) -> Parsed<[Option<f64>; N]> {
    let mut chars = text.chars();
    let mut out = [None; N];
    for (value, width) in out.iter_mut().zip(widths) {
        *value = number(&chars.by_ref().take(width).collect::<String>())?;
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// Zet het controlegetal achter een bericht.
    pub fn with_checksum(text: &str) -> Vec<u8> {
        let sum: u32 = text.bytes().filter(|b| *b != CR).map(u32::from).sum();
        format!("{text}{:04X}", sum & 0xffff).into_bytes()
    }

    /// Verzonnen meting in de opbouw van de handleiding: refractie, keratometrie en oogdruk van beide ogen.
    pub const SAMPLE: &str = concat!(
        "\x01DRM\x02IDNIDEK/TONOREF3\x17NO0002\x17DA27/DEC/2026.10:20\x17VD12.00\x17WD40\x17",
        "OL-05.25-00.751099\x17OL-05.50-00.501129\x17OR+01.00-00.501779\x17PD64????62\x17",
        "\x01DKM\x02 L07.9507.7117607.83\x17DL42.4543.7717643.11-01.32\x17 R08.0107.8500507.93\x17DR42.1343.0000542.57-00.87\x17PL06.0F\x17PR05.5F\x17",
        "\x01DNT\x02 L03 14/1.9 13/1.7 15/2.0  AV14.0/1.87\x17 R01 16/2.1  AV16.0/2.13\x17\x04"
    );

    #[test]
    fn leest_beide_ogen() {
        let measurement = parse(&with_checksum(SAMPLE)).unwrap().to_json();
        assert_eq!(
            measurement,
            json!({
                "model": "TONOREF3", "vertexDistance": 12.0, "pupilDistance": { "far": 64.0, "near": 62.0 },
                "right": {
                    "refraction": { "sphere": 1.0, "cylinder": -0.5, "axis": 177.0 },
                    "keratometry": {
                        "r1": { "mm": 8.01, "diopter": 42.13, "axis": 5.0 }, "r2": { "mm": 7.85, "diopter": 43.0, "axis": 95.0 },
                        "average": { "mm": 7.93, "diopter": 42.57 }, "cylinder": { "diopter": -0.87, "axis": 5.0 },
                    },
                    "pressure": { "mmHg": 16.0, "kPa": 2.13 }, "pupilSize": 5.5,
                },
                "left": {
                    "refraction": { "sphere": -5.25, "cylinder": -0.75, "axis": 109.0 },
                    "keratometry": {
                        "r1": { "mm": 7.95, "diopter": 42.45, "axis": 176.0 }, "r2": { "mm": 7.71, "diopter": 43.77, "axis": 86.0 },
                        "average": { "mm": 7.83, "diopter": 43.11 }, "cylinder": { "diopter": -1.32, "axis": 176.0 },
                    },
                    "pressure": { "mmHg": 14.0, "kPa": 1.87 }, "pupilSize": 6.0,
                },
            })
        );
    }

    #[test]
    fn cr_telt_niet_mee_en_meerdere_berichten_na_elkaar() {
        let mut with_cr = with_checksum(&SAMPLE.replace('\x17', "\x17\r"));
        with_cr.push(CR);
        assert!(complete(&with_cr));
        assert_eq!(parse(&with_cr), parse(&with_checksum(SAMPLE)));

        let mut two = with_checksum("\x01DRM\x02OR+00.25+00.00180\x17\x04");
        two.extend(with_checksum("\x01DNT\x02 R01 16/2.1  AV16.0/2.13\x17\x04"));
        let right = parse(&two).unwrap().right;
        assert_eq!((right.refraction.sphere, right.pressure.mmhg), (Some(0.25), Some(16.0)));
    }

    #[test]
    fn elke_fout_onderweg_wordt_geweigerd() {
        let good = with_checksum(SAMPLE);
        // Afgebroken op eender welke plaats.
        for length in 1..good.len() {
            assert!(parse(&good[..length]).is_err() && !complete(&good[..length]), "na {length} bytes");
        }
        // Het begin ontbreekt, of er staat ruis voor.
        assert!(parse(&good[1..]).is_err() && parse(&[b"x", &good[..]].concat()).is_err());
        // Eén foute byte, op eender welke plaats.
        for i in 0..good.len() {
            let mut wrong = good.clone();
            wrong[i] ^= 1;
            assert!(parse(&wrong).is_err(), "byte {i}");
        }
        let error = parse(&good[..good.len() - 4]).unwrap_err();
        assert!(error.contains("NCP10"), "{error}");
    }

    #[test]
    fn ontbrekende_waarden_blijven_leeg() {
        let read = |fields: &str| parse(&with_checksum(&format!("\x01DRM\x02{fields}\x17\x04"))).unwrap();
        let m = read("OR-01.00            \x17PD64??????");
        assert_eq!(m.right.refraction, Refraction { sphere: Some(-1.0), cylinder: None, axis: None });
        assert_eq!((m.pupil_distance_far, m.pupil_distance_near), (Some(64.0), None));
        let json = m.to_json();
        assert!(json["left"]["refraction"].is_null() && json["right"]["pressure"].is_null() && json["vertexDistance"].is_null());
        assert_eq!(read("OR+00.00-00.00000").to_json()["right"]["refraction"], json!({ "sphere": 0.0, "cylinder": 0.0, "axis": 0.0 }));

        let m = parse(&with_checksum("\x01DNT\x02 L01 ERR  AVERR\x17 R01 16/2.1  AV16.0/2.13\x17\x04")).unwrap();
        assert_eq!((m.left.pressure, m.right.pressure.mmhg), (Pressure::default(), Some(16.0)));
        assert!(parse(&with_checksum("\x01DRM\x02IDNIDEK/TONOREF2\x17\x04")).unwrap_err().contains("geen meetwaarden"));
    }

    #[test]
    fn onleesbare_of_onmogelijke_waarden_worden_geweigerd() {
        for value in ["-0X.00-00.50010", "-05.25-00.50999", "-75.25-00.50010", "1e10.0-00.50010"] {
            // Het andere oog is in orde, maar een halve meting geven we niet door.
            let message = with_checksum(&format!("\x01DRM\x02OL+01.00-00.50010\x17OR{value}\x17\x04"));
            let error = parse(&message).unwrap_err();
            assert!(!error.contains("25"), "geen meetwaarden in een foutmelding: {error}");
        }
    }
}
