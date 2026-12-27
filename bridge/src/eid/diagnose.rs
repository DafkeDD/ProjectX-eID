//! Technische toestand van de lezers, zonder persoonsgegevens (alleen ATR, statusbits en statuswoorden).

use super::card::{select_command, transmit_once, Card, FILE_IDENTITY, GET_CARD_DATA};
use super::parse::applet_version;
use super::pcsc::{state, Backend};
use super::reader::EidReader;
use crate::error::Result;
use crate::util::{arch, hex, now_iso, platform};
use std::time::Duration;

pub fn platform_line() -> String {
    format!("{} {}, Rust", platform(), arch())
}

const FLAGS: [(u32, &str); 11] = [
    (0x0001, "IGNORE"),
    (0x0002, "CHANGED"),
    (0x0004, "UNKNOWN"),
    (0x0008, "UNAVAILABLE"),
    (0x0010, "EMPTY"),
    (0x0020, "PRESENT"),
    (0x0040, "ATRMATCH"),
    (0x0080, "EXCLUSIVE"),
    (0x0100, "INUSE"),
    (0x0200, "MUTE"),
    (0x0400, "UNPOWERED"),
];

fn describe_state(state: u32) -> String {
    let flags: Vec<&str> = FLAGS.iter().filter(|(bit, _)| state & bit != 0).map(|(_, name)| *name).collect();
    let flags = if flags.is_empty() { "UNAWARE".into() } else { flags.join(" ") };
    let counter = if state >> 16 != 0 { format!(" teller={}", state >> 16) } else { String::new() };
    format!("0x{state:08x} [{flags}]{counter}")
}

/// `dafke-eid diag`: de ruwe PC/SC-toestand.
pub fn diagnose(backend: &dyn Backend) -> String {
    let mut out = format!("Platform: {}\n", platform_line());
    let readers = match backend.list_readers() {
        Ok(readers) => readers,
        Err(e) => return out + &format!("listReaders: FOUT {e}\n"),
    };
    let names: Vec<String> = readers.iter().map(|r| serde_json::Value::from(r.as_str()).to_string()).collect();
    out += &format!("Lezers ({}): {}\n", readers.len(), if names.is_empty() { "geen".into() } else { names.join(", ") });

    for reader in readers {
        out += &format!("\n== {reader}\n");
        for (label, ms) in [("direct (0 ms)", 0), ("na wachten (500 ms)", 500)] {
            let result = backend.wait_for_change(&[(reader.clone(), state::UNAWARE)], Duration::from_millis(ms));
            out += &format!("getStatusChange {label}: ");
            out += &match result.map(|r| r.and_then(|r| r.into_iter().next())) {
                Ok(None) => "time-out (null)\n".into(),
                Ok(Some(r)) => {
                    let atr = if r.atr.is_empty() { "-".into() } else { hex(&r.atr) };
                    format!("{} atr={atr}\n", describe_state(r.state))
                }
                Err(e) => format!("FOUT {e}\n"),
            };
        }
        let mut lines = String::new();
        let result = backend.with_card(&reader, false, &mut |card| {
            lines += &format!("connect: ok, protocol T{} ({})\n", card.protocol() - 1, card.protocol());
            if let Err(e) = probe(card, &mut lines) {
                lines += &format!("transmit: FOUT {e}\n");
            }
            Ok(())
        });
        out += &lines;
        if let Err(e) = result {
            out += &format!("connect: FOUT {e}\n");
        }
    }
    out
}

fn probe(card: &dyn Card, out: &mut String) -> Result<()> {
    let data = transmit_once(card, &GET_CARD_DATA)?;
    *out += &format!("GET CARD DATA: SW {:04X}, {} bytes\n", data.sw, data.data.len());
    let select = transmit_once(card, &select_command(&FILE_IDENTITY))?;
    *out += &format!("SELECT identiteit: SW {:04X}\n", select.sw);
    Ok(())
}

/// De diagnose op de testpagina. `lines` komt van de bridge (adres, websites, …).
pub fn diagnose_reader(reader: &EidReader, version: &str, info: &[String]) -> String {
    let mut lines = vec![
        "DafkeDD eID — diagnose".to_string(),
        format!("Versie: {version} (protocol 1)"),
        format!("Platform: {}", platform_line()),
        format!("Tijd: {}", now_iso()),
    ];
    lines.extend_from_slice(info);
    let readers = reader.readers();
    lines.extend([String::new(), format!("Kaartlezers ({}):", readers.len())]);
    if readers.is_empty() {
        lines.push("  (geen)".into());
    }
    for r in readers {
        if !r.card_present() {
            lines.push(format!("- \"{}\": geen kaart", r.name));
            continue;
        }
        lines.push(format!("- \"{}\": kaart aanwezig, ATR {}", r.name, r.atr().unwrap_or("?")));
        let result = reader.with_card(&r.name, |card| {
            let data = transmit_once(card, &GET_CARD_DATA)?;
            let applet = match data.data.get(21) {
                Some(version) if data.sw == 0x9000 => format!(", applet {}", applet_version(*version)),
                _ => String::new(),
            };
            let select = transmit_once(card, &select_command(&FILE_IDENTITY))?;
            let eid = if select.sw == 0x9000 { " (Belgische eID)" } else { "" };
            Ok([
                format!("    protocol T{}", card.protocol() - 1),
                format!("    GET CARD DATA: SW {:04X}{applet}", data.sw),
                format!("    SELECT identiteit: SW {:04X}{eid}", select.sw),
            ])
        });
        match result {
            Ok(found) => lines.extend(found),
            Err(e) => lines.push(format!("    FOUT: {e}")),
        }
    }
    lines.join("\n") + "\n"
}
