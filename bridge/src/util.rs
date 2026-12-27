//! Kleine hulpjes: hex, base64, tijd en de naam van het platform zoals Node die geeft.

use crate::error::{EidError, Result};
use base64::Engine;
use serde_json::Value;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

pub fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Vergrendelt, ook als een andere draad met het slot vastliep: één mislukte aanvraag mag het
/// programma niet onbruikbaar maken.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Leest een instellingenbestand (met of zonder BOM); `None` als het niet bestaat.
pub fn read_json_file(file: &Path) -> Result<Option<Value>> {
    let wrong = |e: &str| EidError::internal(format!("{}: {e}", file.display()));
    let text = match std::fs::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result.map_err(|e| wrong(&e.to_string()))?,
    };
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map(Some).map_err(|_| wrong("geen geldige JSON"))
}

pub fn write_json_file(file: &Path, value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value).unwrap_or_default() + "\n";
    let result = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, text));
    result.map_err(|e| EidError::internal(format!("Kan {} niet schrijven: {e}", file.display())))
}

/// Nu, als `2026-12-27T10:20:14.123Z`.
pub fn now_iso() -> String {
    iso_time(SystemTime::now())
}

pub fn iso_time(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    iso(since.as_secs(), since.subsec_millis())
}

fn iso(secs: u64, millis: u32) -> String {
    // Dagen → datum (algoritme van Howard Hinnant, civil_from_days).
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let s = secs % 86_400;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z", s / 3600, s / 60 % 60, s % 60)
}

pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

pub fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_datums() {
        assert_eq!(iso(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(951_782_400, 7), "2000-02-29T00:00:00.007Z");
        assert_eq!(iso(1_798_366_814, 123), "2026-12-27T10:20:14.123Z");
    }

    #[test]
    fn hex_heen_en_terug() {
        assert_eq!(from_hex("00ff3b"), Some(vec![0, 255, 0x3b]));
        assert_eq!(hex(&[0, 255, 0x3b]), "00ff3b");
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("zz"), None);
    }
}
