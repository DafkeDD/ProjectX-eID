//! De gegevens op de kaart ontleden: TLV, identiteit, adres, datums, rijksregisternummer, en genoeg
//! DER om het authenticatiecertificaat af te knippen en het sleuteltype te bepalen.
//! Zelfde uitkomsten als `packages/eid/src/core` (bewezen met gedeeld/vectoren.json).

use crate::error::{EidError, Result};
use crate::util::hex;
use regex_lite::Regex;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

// --- TLV ---

type Record<'a> = (u8, &'a [u8]);

/// Eén byte tag, lengte in basis-128, waarde. Na het laatste veld kan opvulling met nullen volgen.
fn parse_tlv(data: &[u8]) -> Result<Vec<Record<'_>>> {
    let mut records = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0 && !records.is_empty() && data[i..].iter().all(|b| *b == 0) {
            break;
        }
        let tag = data[i];
        i += 1;
        let mut length = 0usize;
        for count in 1.. {
            let byte = *data.get(i).ok_or_else(|| EidError::invalid(format!("TLV: lengte ontbreekt voor tag 0x{tag:x}")))?;
            if count > 4 {
                return Err(EidError::invalid("TLV: lengteveld te lang"));
            }
            i += 1;
            length = length * 128 + usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        let value =
            data.get(i..i + length).ok_or_else(|| EidError::invalid(format!("TLV: waarde van tag 0x{tag:x} loopt voorbij het einde")))?;
        records.push((tag, value));
        i += length;
    }
    Ok(records)
}

fn field<'a>(records: &[Record<'a>], tag: u8) -> &'a [u8] {
    records.iter().find(|(t, _)| *t == tag).map_or(&[], |(_, value)| value)
}

fn text(records: &[Record], tag: u8) -> String {
    String::from_utf8_lossy(field(records, tag)).trim_end_matches('\0').trim().to_string()
}

/// Tags die we niet kennen, als hex, zodat nieuwere kaartversies niets verliezen.
fn unknown_fields(records: &[Record], last_known: u8) -> Value {
    let mut out = Map::new();
    for (tag, value) in records.iter().filter(|(tag, _)| *tag > last_known) {
        out.entry(format!("{tag:02x}")).or_insert_with(|| hex(value).into());
    }
    Value::Object(out)
}

// --- datums ---

fn valid_date(year: u32, month: Option<u32>, day: Option<u32>) -> bool {
    if !(1800..=2200).contains(&year) {
        return false;
    }
    let Some(month) = month else { return day.is_none() };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    day.is_none_or(|d| (1..=days).contains(&d))
}

/// Maandafkortingen in NL, FR en DE, zonder accenten en in hoofdletters.
fn month_number(token: &str) -> Option<u32> {
    Some(match token {
        "JAN" | "JANV" | "JANVIER" => 1,
        "FEB" | "FEV" | "FEVR" => 2,
        "MAAR" | "MARS" | "MAR" | "MAER" => 3,
        "APR" | "AVR" | "AVRIL" => 4,
        "MEI" | "MAI" => 5,
        "JUN" | "JUIN" | "JUNI" => 6,
        "JUL" | "JUIL" | "JULI" => 7,
        "AUG" | "AOUT" => 8,
        "SEP" | "SEPT" => 9,
        "OKT" | "OCT" => 10,
        "NOV" => 11,
        "DEC" | "DEZ" => 12,
        _ => return None,
    })
}

fn strip_accents(text: &str) -> String {
    text.chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'À'..='Å' => 'A',
            'È'..='Ë' => 'E',
            'Ì'..='Ï' => 'I',
            'Ò'..='Ö' => 'O',
            'Ù'..='Ü' => 'U',
            other => other,
        })
        .collect()
}

fn digits(token: &str, min: usize, max: usize) -> Option<u32> {
    ((min..=max).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_digit())).then(|| token.parse().ok())?
}

/// Geboortedatum (bv. `15 MAAR 1985`, `15.MÄR.1985`, `1985`) → `{ year, month?, day? }`, of null.
pub fn parse_birth_date(raw: &str) -> Value {
    fn inner(raw: &str) -> Option<Value> {
        let clean = strip_accents(&raw.trim().to_uppercase());
        let tokens: Vec<&str> =
            clean.split(|c: char| c.is_whitespace() || matches!(c, '.' | '-' | '/')).filter(|t| !t.is_empty()).collect();
        let (year, month, day) = match tokens[..] {
            [y] => (y, None, None),
            [m, y] => (y, Some(m), None),
            [d, m, y] => (y, Some(m), Some(d)),
            _ => return None,
        };
        let year = digits(year, 4, 4)?;
        let month = match month {
            Some(m) => Some(digits(m, 1, 2).or_else(|| month_number(m))?).filter(|m| *m != 0),
            None => None,
        };
        let day = match day {
            Some(d) => Some(digits(d, 1, 2)?).filter(|d| *d != 0),
            None => None,
        };
        if !valid_date(year, month, day) {
            return None;
        }
        let mut out = Map::new();
        out.insert("year".into(), year.into());
        month.map(|m| out.insert("month".into(), m.into()));
        day.map(|d| out.insert("day".into(), d.into()));
        Some(Value::Object(out))
    }
    inner(raw).unwrap_or(Value::Null)
}

/// `DD.MM.YYYY` → ISO `YYYY-MM-DD`.
pub fn parse_card_date(raw: &str) -> Result<String> {
    let parts: Vec<&str> = raw.trim().split('.').collect();
    if let [d, m, y] = parts[..] {
        if let (Some(day), Some(month), Some(year)) = (digits(d, 2, 2), digits(m, 2, 2), digits(y, 4, 4)) {
            if valid_date(year, Some(month), Some(day)) {
                return Ok(format!("{y}-{m}-{d}"));
            }
        }
    }
    Err(EidError::invalid(format!("Ongeldige datum op de kaart: \"{raw}\"")))
}

/// `{ year, month?, day? }` → `1985-03-15`, `1985-03` of `1985`.
pub fn format_partial_date(date: &Value) -> String {
    let mut out = format!("{:04}", date["year"].as_u64().unwrap_or(0));
    if let Some(month) = date["month"].as_u64() {
        out += &format!("-{month:02}");
        if let Some(day) = date["day"].as_u64() {
            out += &format!("-{day:02}");
        }
    }
    out
}

// --- rijksregisternummer ---

pub struct NationalNumber {
    pub valid: bool,
    /// Alleen gebruikt om met de TypeScript-versie te vergelijken.
    #[cfg_attr(not(test), allow(dead_code))]
    pub century: Option<u32>,
    pub formatted: String,
}

/// `CC = 97 − (JJMMDDVVV mod 97)`; vanaf 2000 met een 2 ervoor.
pub fn check_national_number(input: &str) -> NationalNumber {
    let d: String = input.chars().filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-')).collect();
    if d.len() != 11 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return NationalNumber { valid: false, century: None, formatted: input.into() };
    }
    let base: u64 = d[..9].parse().unwrap_or(0);
    let check: u64 = d[9..].parse().unwrap_or(0);
    let century = if 97 - base % 97 == check {
        Some(1900)
    } else if 97 - (2_000_000_000 + base) % 97 == check {
        Some(2000)
    } else {
        None
    };
    let formatted = format!("{}.{}.{}-{}.{}", &d[..2], &d[2..4], &d[4..6], &d[6..9], &d[9..]);
    NationalNumber { valid: century.is_some(), century, formatted }
}

// --- identiteit, adres, kaartinfo ---

pub fn parse_identity(data: &[u8]) -> Result<Value> {
    let records = parse_tlv(data)?;
    let t = |tag| text(&records, tag);
    let national_number: String = t(0x06).chars().filter(char::is_ascii_digit).collect();
    if national_number.len() != 11 {
        return Err(EidError::invalid("Identiteitsbestand bevat geen geldig rijksregisternummer"));
    }
    let gender = match t(0x0d).to_uppercase().as_str() {
        "M" => "male",
        "F" | "V" | "W" => "female",
        _ => "unknown",
    };
    Ok(json!({
        "cardNumber": t(0x01),
        "chipNumber": hex(field(&records, 0x02)).to_uppercase(),
        "validFrom": parse_card_date(&t(0x03))?,
        "validUntil": parse_card_date(&t(0x04))?,
        "issuingMunicipality": t(0x05),
        "nationalNumber": national_number,
        "lastName": t(0x07),
        "firstNames": t(0x08),
        "thirdNameInitial": t(0x09),
        "nationality": t(0x0a),
        "placeOfBirth": t(0x0b),
        "dateOfBirth": parse_birth_date(&t(0x0c)),
        "dateOfBirthRaw": t(0x0c),
        "gender": gender,
        "genderCode": t(0x0d),
        "nobleCondition": t(0x0e),
        "documentType": t(0x0f),
        "specialStatus": t(0x10),
        "photoHash": hex(field(&records, 0x11)),
        "duplicate": t(0x12),
        "specialOrganisation": t(0x13),
        "memberOfFamily": t(0x14),
        "dateAndCountryOfProtection": t(0x15),
        "unknownFields": unknown_fields(&records, 0x15),
    }))
}

static STREET_AND_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(.*?\S)\s+(\d+[A-Za-z]{0,2}(?:-\d+[A-Za-z]{0,2})?)",
        r"(?:(?:\s*/\s*|\s+(?:bus|bte|bo[îÎ]te|boite|box|b)\.?\s*)([0-9A-Za-z.\-]+))?$"
    ))
    .expect("vaste regex")
});

pub fn parse_address(data: &[u8]) -> Result<Value> {
    let records = parse_tlv(data)?;
    let street_and_number = text(&records, 0x01);
    let input = street_and_number.split_whitespace().collect::<Vec<_>>().join(" ");
    let (street, number, bus) = match STREET_AND_NUMBER.captures(&input) {
        Some(c) => (c[1].to_string(), c[2].to_string(), c.get(3).map_or(String::new(), |m| m.as_str().into())),
        None => (input, String::new(), String::new()),
    };
    Ok(json!({
        "streetAndNumber": street_and_number,
        "street": street,
        "houseNumber": number,
        "box": bus,
        "zipCode": text(&records, 0x02),
        "municipality": text(&records, 0x03),
        "unknownFields": unknown_fields(&records, 0x03),
    }))
}

/// GET CARD DATA: bytes 0–15 = chip-serienummer, byte 21 = appletversie (0x18 = 1.8).
pub fn parse_card_data(data: &[u8]) -> Result<Value> {
    if data.len() < 22 {
        return Err(EidError::invalid(format!("GET CARD DATA: te kort ({} bytes)", data.len())));
    }
    Ok(json!({ "serialNumber": hex(&data[..16]).to_uppercase(), "appletVersion": applet_version(data[21]) }))
}

pub fn applet_version(byte: u8) -> String {
    format!("{}.{}", byte >> 4, byte & 0x0f)
}

// --- DER ---

#[derive(Clone, Copy)]
struct Node {
    tag: u8,
    start: usize,
    end: usize,
}

fn read_der(bytes: &[u8], offset: usize) -> Result<Node> {
    let cut = || EidError::invalid("DER: afgekapt");
    let tag = *bytes.get(offset).ok_or_else(cut)?;
    let first = *bytes.get(offset + 1).ok_or_else(cut)?;
    let mut start = offset + 2;
    let mut length = usize::from(first);
    if first & 0x80 != 0 {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 {
            return Err(EidError::invalid("DER: ongeldige lengte"));
        }
        let size = bytes.get(start..start + count).ok_or_else(cut)?;
        length = size.iter().fold(0usize, |n, b| (n << 8) | usize::from(*b));
        start += count;
    }
    match start.checked_add(length) {
        Some(end) if end <= bytes.len() => Ok(Node { tag, start, end }),
        _ => Err(EidError::invalid("DER: element loopt voorbij het einde")),
    }
}

fn children(bytes: &[u8], node: Node) -> Result<Vec<Node>> {
    let mut out = Vec::new();
    let mut offset = node.start;
    while offset < node.end {
        let child = read_der(bytes, offset)?;
        offset = child.end;
        out.push(child);
    }
    Ok(out)
}

/// Knipt een certificaat in een opgevuld kaartbestand op zijn echte lengte af.
pub fn trim_der(bytes: &[u8]) -> Result<&[u8]> {
    let node = read_der(bytes, 0)?;
    if node.tag != 0x30 {
        return Err(EidError::invalid("Geen DER-SEQUENCE"));
    }
    Ok(&bytes[..node.end])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyType {
    Rsa,
    P256,
    P384,
    P521,
}

/// Type publieke sleutel uit een X.509-certificaat.
pub fn certificate_key(cert: &[u8]) -> Result<KeyType> {
    let missing = |what: &str| EidError::invalid(format!("Certificaat zonder {what}"));
    let tbs = *children(cert, read_der(cert, 0)?)?.first().ok_or_else(|| missing("inhoud"))?;
    let fields = children(cert, tbs)?;
    let offset = usize::from(fields.first().is_some_and(|f| f.tag == 0xa0)); // [0] versie is optioneel
    let spki = *fields.get(offset + 5).ok_or_else(|| missing("publieke sleutel"))?;
    let algorithm = *children(cert, spki)?.first().ok_or_else(|| missing("sleutelalgoritme"))?;
    let parts = children(cert, algorithm)?;
    let value = |i: usize| parts.get(i).map_or(&[][..], |n| &cert[n.start..n.end]);
    if parts.first().map(|n| n.tag) != Some(0x06) {
        return Err(EidError::invalid("Certificaat: ongeldig sleutelalgoritme"));
    }
    match value(0) {
        [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01] => Ok(KeyType::Rsa),
        [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01] => match value(1) {
            [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07] => Ok(KeyType::P256),
            [0x2b, 0x81, 0x04, 0x00, 0x22] => Ok(KeyType::P384),
            [0x2b, 0x81, 0x04, 0x00, 0x23] => Ok(KeyType::P521),
            _ => Err(EidError::new("unsupported-card", "Onbekende elliptische curve in het authenticatiecertificaat")),
        },
        _ => Err(EidError::invalid("Certificaat: onbekend sleuteltype")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eid::card::{pin_block, scheme_for};
    use crate::origin::{assert_pattern, match_origin};
    use crate::util::from_hex;
    use base64::Engine;

    fn vectors() -> Value {
        serde_json::from_str(include_str!("../../gedeeld/vectoren.json")).unwrap()
    }

    /// Vergelijkt elke uitkomst met die van de TypeScript-code.
    fn check(name: &str, run: impl Fn(&str) -> Result<Value>) {
        let all = vectors();
        let cases = all[name].as_array().or_else(|| all[name]["gevallen"].as_array()).unwrap();
        assert!(cases.len() >= 5, "{name}: te weinig gevallen");
        for case in cases {
            let input = case["invoer"].as_str().unwrap();
            let actual = match run(input) {
                Ok(value) => json!({ "ok": value }),
                Err(e) => json!({ "fout": e.code, "bericht": e.message }),
            };
            assert_eq!(actual, case["uitkomst"], "{name}: {input:?}");
        }
    }

    #[test]
    fn zelfde_uitkomst_als_typescript() {
        let patterns: Vec<String> = serde_json::from_value(vectors()["herkomst"]["patronen"].clone()).unwrap();
        check("herkomst", |s| Ok(match_origin(s, &patterns).into()));
        check("patroon", |s| assert_pattern(s).map(|()| Value::Null));
        check("geboortedatum", |s| Ok(parse_birth_date(s)));
        check("kaartdatum", |s| parse_card_date(s).map(Value::from));
        check("rijksregisternummer", |s| {
            let n = check_national_number(s);
            Ok(json!({ "valid": n.valid, "century": n.century, "formatted": n.formatted }))
        });
        check("pinblok", |s| pin_block(s).map(|b| hex(&*b).into()));
        check("adres", |s| parse_address(&from_hex(s).unwrap()));
        check("identiteit", |s| parse_identity(&from_hex(s).unwrap()));
        check("certificaat", |s| {
            let der = base64::engine::general_purpose::STANDARD.decode(s).unwrap();
            let scheme = scheme_for(certificate_key(trim_der(&der)?)?);
            Ok(json!({ "algorithm": scheme.algorithm, "algorithmReference": scheme.reference }))
        });
    }

    #[test]
    fn kapotte_kaartgegevens_geven_een_fout_en_nooit_een_crash() {
        let card: Value = serde_json::from_str(include_str!("../../gedeeld/voorbeeldkaart.json")).unwrap();
        for file in card["bestanden"].as_object().unwrap().values() {
            let good = from_hex(file.as_str().unwrap()).unwrap();
            for i in 0..good.len().min(400) {
                for value in [0x00, 0x7f, 0x80, 0xff] {
                    let mut bad = good.clone();
                    bad[i] = value;
                    for data in [&bad[..], &bad[..i]] {
                        let _ = (parse_identity(data), parse_address(data), parse_card_data(data));
                        let _ = trim_der(data).and_then(certificate_key);
                    }
                }
            }
        }
    }
}
