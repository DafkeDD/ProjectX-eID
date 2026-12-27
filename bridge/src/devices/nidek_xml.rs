//! Metingen van de Nidek Tonoref uit de XML-bestanden die het toestel in een gedeelde map zet.
//!
//! Bron: de interfacehandleiding van de Tonoref II. Per oog (`R` en `L`) staan er losse metingen in
//! (`ARList`, `KMList`, `NTList`, genummerd met `No`) en, vanaf drie metingen, een mediaan of gemiddelde. We nemen
//! dezelfde waarde als via de COM-poort: de mediaan, of anders de laatste meting.

use super::measurement::{number, perpendicular, Eye, Keratometry, Measurement, Meridian, Parsed, Pressure, Refraction};
use roxmltree::{Document, Node};

pub fn parse(text: &str) -> Parsed<Measurement> {
    // Een half geschreven bestand is geen geldige XML en valt hier al af.
    let document = Document::parse(text).map_err(|_| "het XML-bestand is onvolledig of onleesbaar")?;
    let root = document.root_element();
    if !root.has_tag_name("Data") || !child_text(root, "Company").to_uppercase().contains("NIDEK") {
        return Err("dit is geen XML-bestand van een Nidek".into());
    }
    let mut result = Measurement {
        model: Some(child_text(root, "ModelName").to_string()).filter(|m| !m.is_empty()),
        vertex_distance: value(root, "VD")?,
        ..Measurement::default()
    };
    if let Some(distance) = child(root, "PD").and_then(|pd| latest(pd, "PDList")) {
        result.pupil_distance_far = value(distance, "FarPD")?;
        result.pupil_distance_near = value(distance, "NearPD")?;
    }
    for (name, eye) in [("R", &mut result.right), ("L", &mut result.left)] {
        if let Some(node) = child(root, name) {
            *eye = read_eye(node)?;
        }
    }
    result.check()
}

fn read_eye(node: Node) -> Parsed<Eye> {
    let mut eye = Eye::default();
    if let Some(ar) = child(node, "AR").and_then(|ar| child(ar, "ARMedian").or_else(|| latest(ar, "ARList"))) {
        eye.refraction = Refraction { sphere: value(ar, "Sphere")?, cylinder: value(ar, "Cylinder")?, axis: value(ar, "Axis")? };
    }
    // Soms twee keer gemeten, op een andere diameter: de eerste telt, net als via de COM-poort.
    if let Some(km) = children(node, "KM").find_map(|km| child(km, "KMMedian").or_else(|| latest(km, "KMList"))) {
        eye.keratometry = read_keratometry(km)?;
    }
    // Enkel het gemiddelde, net als via de COM-poort.
    if let Some(average) = child(node, "NT").and_then(|nt| child(nt, "NTAverage")) {
        eye.pressure = Pressure { mmhg: value(average, "mmHg")?, kpa: value(average, "kPa")? };
    }
    if let Some(pupil) = child(node, "PS").and_then(|ps| latest(ps, "PSList")) {
        eye.pupil_size = value(pupil, "Size")?;
    }
    Ok(eye)
}

fn read_keratometry(km: Node) -> Parsed<Keratometry> {
    let meridian = |name: &str| match child(km, name) {
        Some(node) => Ok(Meridian { mm: value(node, "Radius")?, diopter: value(node, "Power")?, axis: value(node, "Axis")? }),
        None => Parsed::Ok(Meridian::default()),
    };
    let (r1, mut r2, average) = (meridian("R1")?, meridian("R2")?, meridian("Average")?);
    r2.axis = r2.axis.or(r1.axis.map(perpendicular));
    let cylinder = meridian("KMCylinder")?;
    Ok(Keratometry { r1, r2, average, cylinder: cylinder.diopter, cylinder_axis: cylinder.axis })
}

fn children<'a, 'i: 'a>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |child| child.has_tag_name(name))
}

fn child<'a, 'i: 'a>(node: Node<'a, 'i>, name: &'a str) -> Option<Node<'a, 'i>> {
    children(node, name).next()
}

/// De laatste van een reeks genummerde metingen.
fn latest<'a, 'i: 'a>(node: Node<'a, 'i>, name: &'a str) -> Option<Node<'a, 'i>> {
    children(node, name).max_by_key(|n| n.attribute("No").and_then(|no| no.trim().parse::<u32>().ok()).unwrap_or(0))
}

fn child_text<'a, 'i: 'a>(node: Node<'a, 'i>, name: &'a str) -> &'a str {
    child(node, name).and_then(|n| n.text()).unwrap_or("").trim()
}

/// Een getal, met of zonder eenheid (`12.00 mm`).
fn value(node: Node, name: &str) -> Parsed<Option<f64>> {
    number(child_text(node, name).trim_end_matches(|c: char| c.is_ascii_alphabetic()))
}

#[cfg(test)]
pub mod tests {
    use super::super::{decode, tonoref};
    use super::*;

    /// Dezelfde verzonnen meting als `tonoref::tests::SAMPLE`, in de opbouw van de handleiding.
    pub const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<?xml-stylesheet type="text/xsl" href="NIDEK_Tonoref_Stylesheet.xsl"?>
<Data>
  <Company>NIDEK</Company><ModelName>TONOREF3</ModelName><ROMVersion>1.00</ROMVersion><Version>1.02</Version>
  <Date>2026/12/27</Date><Time>10:20:00</Time><Patient><No.>0002</No.><ID></ID></Patient>
  <VD>12.00 mm</VD><WorkingDistance>40 cm</WorkingDistance><CylinderMode>-</CylinderMode>
  <R>
    <AR><ARList No="1"><Sphere>+1.25</Sphere><Cylinder>-0.75</Cylinder><Axis>170</Axis></ARList>
      <ARList No="2"><Sphere>+1.00</Sphere><Cylinder>-0.50</Cylinder><Axis>177</Axis></ARList></AR>
    <KM condition="3.3"><KMMedian><R1><Radius>8.01</Radius><Power>42.13</Power><Axis>5</Axis></R1>
      <R2><Radius>7.85</Radius><Power>43.00</Power><Axis>95</Axis></R2>
      <Average><Radius>7.93</Radius><Power>42.57</Power></Average><KMCylinder><Power>-0.87</Power><Axis>5</Axis></KMCylinder></KMMedian></KM>
    <PS><PSList No="1"><Size>5.5</Size><Lamp>OFF</Lamp></PSList></PS>
    <NT><NTList No="1"><mmHg>16</mmHg><kPa>2.1</kPa></NTList><NTAverage><mmHg>16.0</mmHg><kPa>2.13</kPa></NTAverage></NT>
  </R>
  <L>
    <AR><ARList No="1"><Sphere>-9.00</Sphere><Cylinder>-9.00</Cylinder><Axis>9</Axis></ARList>
      <ARMedian><Sphere>-5.25</Sphere><Cylinder>-0.75</Cylinder><Axis>109</Axis><SE>-5.50</SE></ARMedian></AR>
    <KM condition="3.3"><KMMedian><R1><Radius>7.95</Radius><Power>42.45</Power><Axis>176</Axis></R1>
      <R2><Radius>7.71</Radius><Power>43.77</Power><Axis>86</Axis></R2>
      <Average><Radius>7.83</Radius><Power>43.11</Power></Average><KMCylinder><Power>-1.32</Power><Axis>176</Axis></KMCylinder></KMMedian></KM>
    <PS><PSList No="1"><Size>6.0</Size><Lamp>OFF</Lamp></PSList></PS>
    <NT><NTAverage><mmHg>14.0</mmHg><kPa>1.87</kPa></NTAverage></NT>
  </L>
  <PD><PDList No="1"><FarPD>64</FarPD><RPD>??</RPD><LPD>??</LPD><NearPD>62</NearPD></PDList></PD>
</Data>"#;

    pub fn utf16(text: &str) -> Vec<u8> {
        [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn zelfde_waarden_als_via_de_com_poort() {
        let serial = tonoref::parse(&tonoref::tests::with_checksum(tonoref::tests::SAMPLE)).unwrap();
        assert_eq!(parse(&decode(&utf16(SAMPLE))).unwrap(), serial);
    }

    #[test]
    fn afgebroken_bestand_wordt_geweigerd() {
        let end = SAMPLE.len();
        for length in (0..end).step_by(7).chain([end - 1]) {
            assert!(parse(&SAMPLE[..length]).is_err(), "na {length} tekens");
        }
        for other in ["<Data/>", "<html><Company>NIDEK</Company></html>", "geen xml", "<Data><Company>NIDEK</Company></Data>"] {
            assert!(parse(other).is_err(), "{other}");
        }
        // Geen verwijzingen naar andere bestanden of netwerken via een DTD.
        let dtd = SAMPLE.replace("<Data>", "<!DOCTYPE Data [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><Data>");
        assert!(parse(&dtd).is_err());
        assert!(parse(&SAMPLE.replace("-5.25", "-5,2x")).unwrap_err().contains("onleesbaar"));
        assert!(parse(&SAMPLE.replace("109", "909")).unwrap_err().contains("onmogelijke"));
    }

    #[test]
    fn ontbrekende_waarden_blijven_leeg() {
        let text = SAMPLE.replace("<Axis>109</Axis>", "<Axis></Axis>").replace("<NearPD>62</NearPD>", "<NearPD>??</NearPD>");
        let text = text.replace("<mmHg>14.0</mmHg><kPa>1.87</kPa>", "<mmHg>ERR</mmHg>").replace("<Size>6.0</Size>", "");
        let m = parse(&text).unwrap();
        assert_eq!((m.left.refraction.sphere, m.left.refraction.axis), (Some(-5.25), None));
        assert_eq!((m.pupil_distance_near, m.left.pressure, m.left.pupil_size), (None, Pressure::default(), None));
    }
}
