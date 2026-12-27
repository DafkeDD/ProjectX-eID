//! Praten met de eID: bestanden lezen, PIN controleren en ondertekenen (Web eID-token).
//! Zelfde kaartcommando's als `packages/eid/src/core` (eid.ts, filesystem.ts en auth.ts).

use crate::eid::parse::{applet_version, certificate_key, parse_address, parse_card_data, parse_identity, trim_der, KeyType};
use crate::error::{EidError, Result};
use crate::util::{base64, from_hex, hex};
use serde_json::{json, Map, Value};
use sha2::Digest;
use zeroize::Zeroizing;

/// Een verbonden kaart; de aanroeper zorgt voor exclusieve toegang (PC/SC-transactie).
pub trait Card {
    fn transmit(&self, command: &[u8]) -> Result<Vec<u8>>;
    /// Actief protocol: 1 = T=0, 2 = T=1.
    fn protocol(&self) -> u32;
}

pub const FILE_IDENTITY: [u8; 4] = [0xdf, 0x01, 0x40, 0x31];
const FILE_ADDRESS: [u8; 4] = [0xdf, 0x01, 0x40, 0x33];
const FILE_PHOTO: [u8; 4] = [0xdf, 0x01, 0x40, 0x35];
const FILE_AUTH_CERT: [u8; 4] = [0xdf, 0x00, 0x50, 0x38];

/// 240 werkt op alle lezers en kaartversies.
const READ_BLOCK_SIZE: usize = 240;
const MAX_FILE_SIZE: usize = 32 * 1024;

const SW_OK: u16 = 0x9000;

pub struct Response {
    pub data: Vec<u8>,
    pub sw: u16,
}

pub fn transmit_once(card: &dyn Card, command: &[u8]) -> Result<Response> {
    let mut data = card.transmit(command)?;
    let n = data.len();
    if n < 2 {
        return Err(EidError::internal(format!("Antwoord van de kaart is te kort ({n} bytes)")));
    }
    let sw = u16::from_be_bytes([data[n - 2], data[n - 1]]);
    data.truncate(n - 2);
    Ok(Response { data, sw })
}

/// Stuurt een commando en handelt `6Cxx` (opnieuw met Le = xx) en `61xx` (GET RESPONSE) af.
fn send(card: &dyn Card, command: &[u8]) -> Result<Response> {
    let mut response = transmit_once(card, command)?;
    if response.sw >> 8 == 0x6c {
        let mut again = Zeroizing::new(command.to_vec());
        if let Some(last) = again.last_mut() {
            *last = response.sw as u8;
        }
        response = transmit_once(card, &again)?;
    }
    let mut rounds = 0;
    while response.sw >> 8 == 0x61 {
        rounds += 1;
        if rounds > 64 {
            return Err(EidError::new("read-failed", "Te veel GET RESPONSE-rondes"));
        }
        let next = transmit_once(card, &[0x00, 0xc0, 0x00, 0x00, response.sw as u8])?;
        response.data.extend(next.data);
        response.sw = next.sw;
    }
    Ok(response)
}

pub fn select_command(path: &[u8; 4]) -> [u8; 9] {
    [0x00, 0xa4, 0x08, 0x0c, 4, path[0], path[1], path[2], path[3]]
}

pub const GET_CARD_DATA: [u8; 5] = [0x80, 0xe4, 0x00, 0x00, 0x1c];

fn select(card: &dyn Card, path: &[u8; 4]) -> Result<()> {
    let name = || hex(path).to_uppercase();
    match send(card, &select_command(path))?.sw {
        SW_OK => Ok(()),
        0x6a82 => Err(EidError::new("read-failed", format!("Bestand {} niet gevonden", name()))),
        sw => Err(EidError::new("read-failed", format!("SELECT {} mislukt (SW {sw:04X})", name()))),
    }
}

/// Selecteert en leest een bestand volledig, blok per blok.
fn read_file(card: &dyn Card, path: &[u8; 4]) -> Result<Vec<u8>> {
    select(card, path)?;
    let mut out = Vec::new();
    loop {
        let offset = out.len();
        if offset >= MAX_FILE_SIZE {
            return Err(EidError::new("read-failed", format!("Bestand {} is te groot", hex(path).to_uppercase())));
        }
        let Response { data, sw } = send(card, &[0x00, 0xb0, (offset >> 8) as u8, offset as u8, READ_BLOCK_SIZE as u8])?;
        match sw {
            0x6b00 => return Ok(out), // bestand was een veelvoud van de blokgrootte
            0x6282 => {
                out.extend(data);
                return Ok(out);
            }
            SW_OK => {
                out.extend(&data);
                if data.len() < READ_BLOCK_SIZE {
                    return Ok(out);
                }
            }
            _ => {
                let reason = if sw >> 8 == 0x69 { "toegang geweigerd" } else { "leesfout" };
                let name = hex(path).to_uppercase();
                return Err(EidError::new("read-failed", format!("READ BINARY {name} @{offset}: {reason} (SW {sw:04X})")));
            }
        }
    }
}

fn photo_matches(photo: &[u8], expected_hex: &str) -> bool {
    let actual = match expected_hex.len() / 2 {
        20 => sha1::Sha1::digest(photo).to_vec(),
        32 => sha2::Sha256::digest(photo).to_vec(),
        48 => sha2::Sha384::digest(photo).to_vec(),
        _ => return false,
    };
    from_hex(expected_hex).is_some_and(|expected| expected == actual)
}

/// Leest identiteit, adres, kaartinfo en (optioneel) de foto, klaar om als JSON te versturen.
pub fn read_eid(card: &dyn Card, with_photo: bool) -> Result<Value> {
    // Het identiteitsbestand selecteren werkt voor alle kaartversies, zonder lijst van ATR's.
    select(card, &FILE_IDENTITY).map_err(|e| match e.code {
        "read-failed" => EidError::new("not-eid", "Deze kaart is geen Belgische eID"),
        _ => e,
    })?;
    let info = send(card, &GET_CARD_DATA)?;
    let info = if info.sw == SW_OK { Some(parse_card_data(&info.data)?) } else { None };

    let mut out = Map::new();
    let identity = parse_identity(&read_file(card, &FILE_IDENTITY)?)?;
    let photo_hash = identity["photoHash"].as_str().unwrap_or("").to_string();
    out.insert("identity".into(), identity);
    out.insert("address".into(), parse_address(&read_file(card, &FILE_ADDRESS)?)?);
    if let Some(info) = info {
        out.insert("cardInfo".into(), info);
    }
    if with_photo {
        let photo = read_file(card, &FILE_PHOTO)?;
        if !photo_matches(&photo, &photo_hash) {
            return Err(EidError::invalid("De foto komt niet overeen met de hash in het identiteitsbestand"));
        }
        out.insert("photo".into(), json!({ "mimeType": "image/jpeg", "data": base64(&photo) }));
    }
    Ok(Value::Object(out))
}

// --- aanmelden met PIN ---

pub const PIN_MIN: usize = 4;
pub const PIN_MAX: usize = 12;
/// Applet 1.1 telt een lege VERIFY als foute PIN.
const MIN_AUTH_APPLET: u8 = 0x17;

pub fn valid_pin(pin: &str) -> bool {
    (PIN_MIN..=PIN_MAX).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// PIN → 2 | lengte | cijfers | F-opvulling (1234 → 24 12 34 FF FF FF FF FF).
pub fn pin_block(pin: &str) -> Result<Zeroizing<[u8; 8]>> {
    if !valid_pin(pin) {
        return Err(EidError::new("bad-request", format!("Een PIN heeft {PIN_MIN} tot {PIN_MAX} cijfers")));
    }
    let mut block = Zeroizing::new([0xff; 8]);
    block[0] = 0x20 | pin.len() as u8;
    for (i, digit) in pin.bytes().map(|b| b - b'0').enumerate() {
        let byte = &mut block[1 + i / 2];
        *byte = if i % 2 == 0 { digit << 4 | 0x0f } else { (*byte & 0xf0) | digit };
    }
    Ok(block)
}

pub fn check_nonce(nonce: &str) -> Result<()> {
    if (44..=256).contains(&nonce.encode_utf16().count()) {
        return Ok(());
    }
    Err(EidError::new("bad-request", "De nonce moet 44 tot 256 tekens lang zijn"))
}

fn pin_error(sw: u16) -> Option<EidError> {
    match sw {
        0x6983 | 0x63c0 => Some(EidError::new("pin-blocked", "De PIN is geblokkeerd").tries(0)),
        0x63c1..=0x63cf => {
            let tries = (sw & 0x0f) as u8;
            Some(EidError::new("pin-incorrect", format!("Verkeerde PIN, nog {tries} poging(en)")).tries(tries))
        }
        _ => None,
    }
}

/// Is aanmelden mogelijk (kaart niet te oud, PIN niet geblokkeerd)? Kost geen poging.
pub fn check_can_authenticate(card: &dyn Card) -> Result<()> {
    let info = send(card, &GET_CARD_DATA)?;
    if info.sw != SW_OK || info.data.len() < 22 {
        return Ok(()); // onbekende applet: geen poging riskeren met een lege VERIFY
    }
    let applet = info.data[21];
    if applet < MIN_AUTH_APPLET {
        let version = applet_version(applet);
        return Err(EidError::new(
            "unsupported-card",
            format!("Deze kaart (applet {version}) is te oud om mee aan te melden; lezen kan wel"),
        ));
    }
    let sw = send(card, &[0x00, 0x20, 0x00, 0x01])?.sw;
    match pin_error(sw) {
        _ if sw == SW_OK => Ok(()),
        Some(e) if e.code == "pin-blocked" => Err(e),
        Some(_) => Ok(()),
        None => Err(EidError::new("read-failed", format!("PIN-status opvragen mislukt (SW {sw:04X})"))),
    }
}

fn verify_pin(card: &dyn Card, pin: &str) -> Result<()> {
    let block = pin_block(pin)?;
    let mut command = Zeroizing::new([0u8; 13]);
    command[..5].copy_from_slice(&[0x00, 0x20, 0x00, 0x01, 8]);
    command[5..].copy_from_slice(&*block);
    // Bewust zonder send(): een commando met een PIN wordt nooit automatisch herhaald.
    match transmit_once(card, &*command)?.sw {
        SW_OK => Ok(()),
        sw => Err(pin_error(sw).unwrap_or_else(|| EidError::new("read-failed", format!("PIN controleren mislukt (SW {sw:04X})")))),
    }
}

type Hash = fn(&[u8]) -> Vec<u8>;

pub struct Scheme {
    pub algorithm: &'static str,
    pub reference: u8,
    hash: Hash,
}

pub fn scheme_for(key: KeyType) -> Scheme {
    let (sha256, sha384, sha512): (Hash, Hash, Hash) =
        (|d| sha2::Sha256::digest(d).to_vec(), |d| sha2::Sha384::digest(d).to_vec(), |d| sha2::Sha512::digest(d).to_vec());
    match key {
        KeyType::Rsa => Scheme { algorithm: "RS256", reference: 0x08, hash: sha256 },
        KeyType::P256 => Scheme { algorithm: "ES256", reference: 0x01, hash: sha256 },
        KeyType::P384 => Scheme { algorithm: "ES384", reference: 0x02, hash: sha384 },
        KeyType::P521 => Scheme { algorithm: "ES512", reference: 0x04, hash: sha512 },
    }
}

/// Controleert de PIN en ondertekent `hash(origin) ‖ hash(nonce)`; geeft een token `web-eid:1.0`.
pub fn sign_in(card: &dyn Card, pin: &str, origin: &str, nonce: &str) -> Result<Value> {
    verify_pin(card, pin)?;
    let file = read_file(card, &FILE_AUTH_CERT)?;
    let certificate = trim_der(&file)?;
    let scheme = scheme_for(certificate_key(certificate)?);
    let signed = [(scheme.hash)(origin.as_bytes()), (scheme.hash)(nonce.as_bytes())].concat();
    let hash = (scheme.hash)(&signed);

    // MSE: SET kiest sleutel en algoritme, PSO: CDS ondertekent de hash.
    let sw = send(card, &[0x00, 0x22, 0x41, 0xb6, 0x05, 0x04, 0x80, scheme.reference, 0x84, 0x82])?.sw;
    if sw != SW_OK {
        return Err(EidError::new("read-failed", format!("Sleutel kiezen mislukt (SW {sw:04X})")));
    }
    let mut command = vec![0x00, 0x2a, 0x9e, 0x9a, hash.len() as u8];
    command.extend(&hash);
    command.push(0x00);
    let signature = send(card, &command)?;
    match signature.sw {
        SW_OK if !signature.data.is_empty() => Ok(json!({
            "unverifiedCertificate": base64(certificate),
            "algorithm": scheme.algorithm,
            "signature": base64(&signature.data),
            "format": "web-eid:1.0",
            "appVersion": "https://github.com/DafkeDD/DafkeDD_EID",
        })),
        0x6982 => Err(EidError::new("pin-incorrect", "De kaart vraagt eerst de PIN")),
        sw => Err(EidError::new("read-failed", format!("Ondertekenen mislukt (SW {sw:04X})"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eid::mock::VirtualCard;

    #[test]
    fn leest_de_voorbeeldkaart_zoals_typescript() {
        let expected: Value = serde_json::from_str(include_str!("../../gedeeld/voorbeeldkaart.json")).unwrap();
        for t0 in [false, true] {
            let mut card = VirtualCard::sample();
            card.t0 = t0;
            assert_eq!(read_eid(&card, true).unwrap(), expected["verwacht"]);
            assert!(read_eid(&card, false).unwrap().get("photo").is_none());
        }
    }

    #[test]
    fn weigert_een_vervalste_foto_en_een_andere_kaart() {
        let mut card = VirtualCard::sample();
        card.files.get_mut(&hex(&FILE_PHOTO)).unwrap()[50] ^= 1;
        assert_eq!(read_eid(&card, true).unwrap_err().code, "invalid-data");
        card.files.clear();
        assert_eq!(read_eid(&card, true).unwrap_err().code, "not-eid");
    }

    #[test]
    fn foute_pin_kost_precies_een_poging_en_blokkeert_na_drie() {
        let card = VirtualCard::sample();
        let nonce = "n".repeat(44);
        let attempt = |pin: &str| {
            check_can_authenticate(&card)?;
            sign_in(&card, pin, "https://a.be", &nonce)
        };
        let error = attempt("0000").unwrap_err();
        assert_eq!((error.code, error.tries_left), ("pin-incorrect", Some(2)));
        assert_eq!(attempt("1234").unwrap()["algorithm"], "ES384"); // zet de teller terug op 3
        for left in [Some(2), Some(1), Some(0)] {
            assert_eq!(attempt("9999").unwrap_err().tries_left, left);
        }
        assert_eq!(attempt("1234").unwrap_err().code, "pin-blocked");
    }

    #[test]
    fn oude_kaart_kan_niet_aanmelden_en_krijgt_geen_verify() {
        let mut card = VirtualCard::sample();
        card.card_data[21] = 0x11;
        assert_eq!(check_can_authenticate(&card).unwrap_err().code, "unsupported-card");
        assert_eq!(card.tries_left(), 3);
    }
}
