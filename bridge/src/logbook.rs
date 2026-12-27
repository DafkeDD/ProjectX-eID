//! Logboek: de laatste gebeurtenissen in het geheugen (testpagina) en optioneel in een bestand.
//! NOOIT persoonsgegevens loggen: geen namen, rijksregisternummers, adressen, foto's of PIN.

use crate::util::{lock, now_iso};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const SIZE: usize = 200;
const MAX_FILE_BYTES: u64 = 1_000_000;

struct Entry {
    time: String,
    level: &'static str,
    message: String,
}

pub struct Logbook {
    pub file: Option<PathBuf>,
    entries: Mutex<VecDeque<Entry>>,
}

impl Logbook {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { file, entries: Mutex::default() }
    }

    pub fn add(&self, level: &'static str, message: &str) {
        let message = message.replace(['\r', '\n'], " ");
        let entry = Entry { time: now_iso(), level, message };
        let mut entries = lock(&self.entries);
        // Een logbestand dat niet schrijfbaar is, mag het programma niet stoppen.
        let _ = self.write(&entry);
        entries.push_back(entry);
        if entries.len() > SIZE {
            entries.pop_front();
        }
    }
    pub fn info(&self, message: &str) {
        self.add("info", message);
    }
    pub fn warn(&self, message: &str) {
        self.add("warn", message);
    }
    pub fn error(&self, message: &str) {
        self.add("error", message);
    }

    pub fn to_json(&self) -> Value {
        lock(&self.entries).iter().map(|e| json!({ "time": e.time, "level": e.level, "message": e.message })).collect()
    }

    fn write(&self, entry: &Entry) -> std::io::Result<()> {
        let Some(path) = &self.file else { return Ok(()) };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if fs::metadata(path).is_ok_and(|m| m.len() >= MAX_FILE_BYTES) {
            let mut old = path.clone().into_os_string();
            old.push(".1");
            fs::rename(path, old)?;
        }
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(format!("{} {:<5} {}\n", entry.time, entry.level.to_uppercase(), entry.message).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schrijft_naar_bestand_en_roteert() {
        let dir = std::env::temp_dir().join(format!("dafke-log-{}", std::process::id()));
        let path = dir.join("x").join("dafke-eid.log");
        let log = Logbook::new(Some(path.clone()));
        log.warn("regel\r\ntwee");
        assert!(fs::read_to_string(&path).unwrap().ends_with(" WARN  regel  twee\n"));
        fs::write(&path, vec![b'x'; MAX_FILE_BYTES as usize]).unwrap();
        log.info("nieuw");
        assert!(fs::read_to_string(&path).unwrap().ends_with(" INFO  nieuw\n"));
        assert_eq!(fs::metadata(dir.join("x").join("dafke-eid.log.1")).unwrap().len(), MAX_FILE_BYTES);
        for _ in 0..300 {
            log.info("vol");
        }
        assert_eq!(log.to_json().as_array().unwrap().len(), SIZE);
        fs::remove_dir_all(dir).unwrap();
    }
}
