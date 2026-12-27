//! Toestellen (bv. een autorefractor) die metingen sturen via een COM-poort of als bestand in een map.
//! Staat los van de eID: elk toestel heeft een eigen draad, en een toestel dat hapert raakt niets anders.
//!
//! Metingen zijn medische gegevens: ze gaan alleen naar wie op dat moment luistert: de eigen testpagina
//! en de websites die op deze pc voor toestellen zijn toegelaten (`origins`). NOOIT loggen of
//! bewaren, ook geen bestandsnamen (daar kan een patiënt in staan).

mod explorer;
mod folder;
mod measurement;
mod nidek_xml;
mod serial;
mod tonoref;

use crate::config::origin_key;
use crate::error::{EidError, Result};
use crate::logbook::Logbook;
use crate::origin::{assert_pattern, match_origin};
use crate::util::{base64, lock, now_iso};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::broadcast;

/// Groter is geen meting van een toestel.
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
const MAX_DEVICES: usize = 20;
const MAX_ORIGINS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialSettings {
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    /// `none`, `even` of `odd`.
    pub parity: String,
    pub stop_bits: u8,
    /// Meldt het toestel dat de pc klaarstaat (DTR en RTS aan).
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSettings {
    pub path: PathBuf,
    /// Alleen bestanden met deze extensie, zonder punt; leeg = alle bestanden.
    pub extension: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Serial(SerialSettings),
    Folder(FolderSettings),
}

/// Welk toestel is het? Van een bekend toestel lezen we de waarden, van een ander geven we de tekst door.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Other,
    Tonoref,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub model: Model,
    pub source: Source,
}

impl Device {
    fn from_json(value: &Value) -> Result<Self> {
        let bad = |message: String| EidError::new("bad-request", message);
        let text = |key: &str| value[key].as_str().unwrap_or("").trim().to_string();
        let number = |key: &str, default: u64| match &value[key] {
            Value::Null => Some(default),
            value => value.as_u64(),
        };
        let name = text("name");
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err(bad("Geef het toestel een naam van hoogstens 60 tekens".into()));
        }
        let source = match value["type"].as_str() {
            Some("serial") => {
                let port = text("port");
                if port.is_empty() || port.chars().any(char::is_control) {
                    return Err(bad(format!("{name}: kies een COM-poort")));
                }
                let baud = number("baud", 9600).and_then(|n| u32::try_from(n).ok()).filter(|n| (300..=921_600).contains(n));
                let data_bits = number("dataBits", 8).filter(|n| matches!(n, 7 | 8));
                let stop_bits = number("stopBits", 1).filter(|n| matches!(n, 1 | 2));
                let parity = value["parity"].as_str().unwrap_or("none");
                match (baud, data_bits, stop_bits) {
                    (Some(baud), Some(data_bits), Some(stop_bits)) if ["none", "even", "odd"].contains(&parity) => {
                        Source::Serial(SerialSettings {
                            port,
                            baud,
                            data_bits: data_bits as u8,
                            parity: parity.into(),
                            stop_bits: stop_bits as u8,
                            ready: value["ready"].as_bool().unwrap_or(true),
                        })
                    }
                    _ => return Err(bad(format!("{name}: de instellingen van de COM-poort kloppen niet"))),
                }
            }
            Some("folder") => {
                let path = PathBuf::from(text("path"));
                if !path.is_absolute() {
                    return Err(bad(format!("{name}: geef het volledige pad van de map")));
                }
                let extension = value["extension"].as_str().unwrap_or("xml").trim().trim_start_matches("*.").trim_start_matches('.');
                if !extension.chars().all(char::is_alphanumeric) {
                    return Err(bad(format!("{name}: geef een extensie zoals xml")));
                }
                Source::Folder(FolderSettings { path, extension: extension.to_lowercase() })
            }
            _ => return Err(bad(format!("{name}: kies COM-poort of map"))),
        };
        let model = match value["model"].as_str() {
            None | Some("") => Model::Other,
            Some("tonoref") => Model::Tonoref,
            _ => return Err(bad(format!("{name}: dit soort toestel is niet gekend"))),
        };
        Ok(Self { name, model, source })
    }

    fn to_json(&self) -> Value {
        let mut json = match &self.source {
            Source::Serial(s) => json!({
                "name": self.name, "type": "serial", "port": s.port, "baud": s.baud, "dataBits": s.data_bits,
                "parity": s.parity, "stopBits": s.stop_bits, "ready": s.ready,
            }),
            Source::Folder(f) => json!({
                "name": self.name, "type": "folder", "path": f.path.display().to_string(), "extension": f.extension,
            }),
        };
        if self.model == Model::Tonoref {
            json["model"] = "tonoref".into();
        }
        json
    }
}

/// Ontleedt en controleert een lijst toestellen.
fn parse_list(value: &Value) -> Result<Vec<Device>> {
    let list = value.as_array().ok_or_else(|| EidError::new("bad-request", "Verwacht een lijst van toestellen"))?;
    if list.len() > MAX_DEVICES {
        return Err(EidError::new("bad-request", format!("Hoogstens {MAX_DEVICES} toestellen")));
    }
    let devices = list.iter().map(Device::from_json).collect::<Result<Vec<_>>>()?;
    for (i, device) in devices.iter().enumerate() {
        if devices[..i].iter().any(|d| d.name.to_lowercase() == device.name.to_lowercase()) {
            return Err(EidError::new("bad-request", format!("Er is al een toestel met de naam {}", device.name)));
        }
    }
    Ok(devices)
}

/// Ontleedt en controleert de websites die metingen mogen krijgen.
fn parse_origins(value: &Value) -> Result<Vec<String>> {
    let bad = |message: String| EidError::new("bad-request", message);
    let list = value.as_array().ok_or_else(|| bad("Verwacht een lijst van websites".into()))?;
    if list.len() > MAX_ORIGINS {
        return Err(bad(format!("Hoogstens {MAX_ORIGINS} websites")));
    }
    let mut origins = Vec::new();
    for origin in list {
        let origin = origin_key(origin.as_str().unwrap_or(""));
        assert_pattern(&origin).map_err(|_| bad(format!("Geen geldige website: \"{origin}\". Voorbeeld: https://app.voorbeeld.be")))?;
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    Ok(origins)
}

#[derive(Debug, Clone)]
pub enum DeviceEvent {
    /// De toestand van een toestel veranderde.
    Status,
    /// `shared` = mag naar toegelaten websites; anders alleen naar de eigen testpagina.
    Message { json: Arc<Value>, shared: bool },
}

/// Wat de draad van een toestel nodig heeft.
struct Link {
    name: String,
    model: Model,
    stop: AtomicBool,
    /// `Ok` = verbonden, `Err` = waarom niet.
    state: Mutex<std::result::Result<(), String>>,
    revision: Arc<AtomicU64>,
    events: broadcast::Sender<DeviceEvent>,
    logbook: Arc<Logbook>,
}

impl Link {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Wacht, maar stopt meteen als het toestel weggehaald wordt.
    fn pause(&self, total: Duration) {
        let step = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        while waited < total && !self.stopped() {
            std::thread::sleep(step);
            waited += step;
        }
    }

    fn set_state(&self, new: std::result::Result<(), String>) {
        let mut state = lock(&self.state);
        if *state == new {
            return;
        }
        match &new {
            Ok(()) => self.logbook.info(&format!("Toestel \"{}\" verbonden", self.name)),
            Err(reason) => self.logbook.warn(&format!("Toestel \"{}\": {reason}", self.name)),
        }
        *state = new;
        drop(state);
        self.revision.fetch_add(1, Ordering::SeqCst);
        let _ = self.events.send(DeviceEvent::Status);
    }

    fn message(&self, data: &[u8], file: Option<&str>) {
        self.logbook.info(&format!("Toestel \"{}\": {} bytes ontvangen", self.name, data.len()));
        let event = message(&self.name, self.model, data, file, false);
        if let DeviceEvent::Message { json, .. } = &event {
            if let Some(problem) = json["problem"].as_str() {
                self.logbook.warn(&format!("Toestel \"{}\": meting geweigerd, {problem}", self.name));
            }
        }
        let _ = self.events.send(event);
    }
}

fn message(device: &str, model: Model, data: &[u8], file: Option<&str>, simulated: bool) -> DeviceEvent {
    let mut json = json!({
        "device": device, "receivedAt": now_iso(), "simulated": simulated, "file": file,
        "text": decode(data), "data": base64(data),
    });
    add_values(&mut json, model, data, file.is_some());
    // Nagebootste metingen horen nooit in een dossier.
    DeviceEvent::Message { json: Arc::new(json), shared: !simulated }
}

/// Van een bekend toestel: de waarden (`measurement`), of waarom ze geweigerd zijn (`problem`).
fn add_values(json: &mut Value, model: Model, data: &[u8], from_file: bool) {
    let result = match (model, from_file) {
        (Model::Other, _) => return,
        (Model::Tonoref, false) => tonoref::parse(data),
        (Model::Tonoref, true) => nidek_xml::parse(&decode(data)),
    };
    match result {
        Ok(measurement) => json["measurement"] = measurement.to_json(),
        Err(problem) => json["problem"] = problem.into(),
    }
}

/// Toestellen sturen ASCII, UTF-8, UTF-16 met BOM (XML van Nidek) of een oudere westerse tekenset.
fn decode(data: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data[2..].as_chunks::<2>().0.iter().map(|c| unit(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match data {
        [0xff, 0xfe, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] => utf16(u16::from_be_bytes),
        _ => match std::str::from_utf8(data) {
            Ok(text) => text.trim_start_matches('\u{feff}').into(),
            Err(_) => data.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

struct Running {
    device: Device,
    link: Arc<Link>,
    thread: Option<JoinHandle<()>>,
}

pub struct Devices {
    /// Eigen bestand naast config.json, zodat het Node-programma het nooit overschrijft.
    file: Option<PathBuf>,
    running: Mutex<Vec<Running>>,
    /// Websites die metingen mogen krijgen. Staat los van de websites die de eID mogen lezen.
    origins: Mutex<Vec<String>>,
    /// Telt elke wijziging, zodat de pagina een ouder antwoord dat later aankomt kan negeren.
    revision: Arc<AtomicU64>,
    pub events: broadcast::Sender<DeviceEvent>,
    logbook: Arc<Logbook>,
}

impl Devices {
    /// Start met de bewaarde toestellen. Een kapot bestand houdt het programma niet tegen.
    pub fn start(file: Option<PathBuf>, logbook: Arc<Logbook>) -> Arc<Self> {
        let devices = Arc::new(Self {
            file,
            running: Mutex::default(),
            origins: Mutex::default(),
            revision: Arc::default(),
            events: broadcast::channel(64).0,
            logbook,
        });
        match devices.file.as_deref().map(load).transpose() {
            Ok(saved) => {
                let (list, origins) = saved.unwrap_or_default();
                *lock(&devices.origins) = origins;
                devices.replace(&mut lock(&devices.running), list);
            }
            Err(e) => devices.logbook.error(&e.message),
        }
        devices
    }

    /// Vervangt alle toestellen (`devices`) en/of websites (`origins`) en bewaart ze; wat ontbreekt, blijft.
    /// Blokkeert tot de oude toestellen gestopt zijn.
    pub fn set(&self, request: &Value) -> Result<()> {
        let given = |key: &str| Some(&request[key]).filter(|value| !value.is_null());
        let new_origins = given("origins").map(parse_origins).transpose()?;
        let new_list = match given("devices") {
            None if new_origins.is_some() => None,
            _ => Some(parse_list(&request["devices"])?),
        };
        let mut running = lock(&self.running);
        let origins = new_origins.unwrap_or_else(|| lock(&self.origins).clone());
        let list = new_list.unwrap_or_else(|| running.iter().map(|r| r.device.clone()).collect());
        if let Some(file) = &self.file {
            let mut content = Map::new();
            content.insert("devices".into(), list.iter().map(Device::to_json).collect());
            if !origins.is_empty() {
                content.insert("origins".into(), json!(origins));
            }
            let text = serde_json::to_string_pretty(&content).unwrap_or_default() + "\n";
            let result = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, text));
            result.map_err(|e| EidError::internal(format!("Kan {} niet schrijven: {e}", file.display())))?;
        }
        *lock(&self.origins) = origins;
        self.replace(&mut running, list);
        self.revision.fetch_add(1, Ordering::SeqCst);
        drop(running);
        let _ = self.events.send(DeviceEvent::Status);
        Ok(())
    }

    /// Mag deze website metingen krijgen?
    pub fn allows(&self, origin: &str) -> bool {
        match_origin(origin, &lock(&self.origins))
    }

    fn replace(&self, running: &mut Vec<Running>, list: Vec<Device>) {
        // Wat niet verandert, blijft gewoon lopen. De rest eerst stoppen: een COM-poort kan maar één keer open.
        let (mut keep, mut old): (Vec<_>, Vec<_>) = running.drain(..).partition(|r| list.contains(&r.device));
        old.iter().for_each(|r| r.link.stop.store(true, Ordering::Relaxed));
        for thread in old.iter_mut().filter_map(|r| r.thread.take()) {
            let _ = thread.join();
        }
        for device in list {
            let existing = keep.iter().position(|r| r.device == device).map(|i| keep.swap_remove(i));
            running.push(existing.unwrap_or_else(|| self.spawn(device)));
        }
    }

    fn spawn(&self, device: Device) -> Running {
        let link = Arc::new(Link {
            name: device.name.clone(),
            model: device.model,
            stop: AtomicBool::new(false),
            state: Mutex::new(Err("Verbinden…".into())),
            revision: self.revision.clone(),
            events: self.events.clone(),
            logbook: self.logbook.clone(),
        });
        let (source, thread_link) = (device.source.clone(), link.clone());
        let thread = std::thread::spawn(move || match source {
            Source::Serial(settings) => serial::run(&settings, &thread_link),
            Source::Folder(settings) => folder::run(&settings, &thread_link),
        });
        Running { device, link, thread: Some(thread) }
    }

    pub fn to_json(&self) -> Value {
        let list = lock(&self.running);
        let revision = self.revision.load(Ordering::SeqCst); // vóór de toestanden: dan is ze nooit te nieuw
        let devices = list.iter().map(|r| {
            let mut json = r.device.to_json();
            let state = lock(&r.link.state).clone();
            json["connected"] = state.is_ok().into();
            json["problem"] = state.err().into();
            json
        });
        json!({
            "devices": devices.collect::<Vec<_>>(), "origins": *lock(&self.origins),
            "saved": self.file.is_some(), "revision": revision,
        })
    }

    /// Wat een website mag weten: naam, soort verbinding en of ze werkt. Nooit de poort, het pad of een foutmelding.
    pub fn shared_json(&self) -> Value {
        let list = lock(&self.running);
        let devices = list.iter().map(|r| {
            let kind = if matches!(r.device.source, Source::Folder(_)) { "folder" } else { "serial" };
            json!({ "name": r.device.name, "type": kind, "connected": lock(&r.link.state).is_ok() })
        });
        json!({ "devices": devices.collect::<Vec<_>>() })
    }

    /// De map van een ingesteld toestel, met wat nodig is om er een bestand als meting uit door te geven.
    fn folder(&self, name: &str) -> Result<(PathBuf, Arc<Link>)> {
        let running = lock(&self.running);
        let found = running.iter().find(|r| r.device.name == name);
        match found.map(|r| (&r.device.source, &r.link)) {
            Some((Source::Folder(folder), link)) => Ok((folder.path.clone(), link.clone())),
            _ => Err(EidError::new("bad-request", format!("Geen map met de naam {name}"))),
        }
    }

    pub fn browse(&self, path: &str) -> Result<Value> {
        explorer::browse(path)
    }

    /// De bestanden in de map van dit toestel.
    pub fn files(&self, device: &str) -> Result<Value> {
        explorer::files(&self.folder(device)?.0)
    }

    pub fn view_file(&self, device: &str, file: &str) -> Result<Value> {
        let (path, link) = self.folder(device)?;
        explorer::view(&path, file, link.model)
    }

    /// Geeft een bestand dat er al stond alsnog door als meting.
    pub fn fetch_file(&self, device: &str, file: &str) -> Result<()> {
        let (path, link) = self.folder(device)?;
        link.message(&explorer::read(&path, file)?, Some(file));
        Ok(())
    }

    pub fn open_folder(&self, device: &str) -> Result<()> {
        explorer::open(&self.folder(device)?.0)
    }

    /// Bootst een meting na, om te testen zonder toestel.
    pub fn simulate(&self, name: &str, text: &str) -> Result<()> {
        let model = lock(&self.running).iter().find(|r| r.device.name == name).map(|r| r.device.model);
        let model = model.ok_or_else(|| EidError::new("bad-request", format!("Geen toestel met de naam {name}")))?;
        let _ = self.events.send(message(name, model, text.as_bytes(), None, true));
        Ok(())
    }
}

fn load(file: &Path) -> Result<(Vec<Device>, Vec<String>)> {
    let wrong = |e: String| EidError::internal(format!("{}: {e}", file.display()));
    let text = match std::fs::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        result => result.map_err(|e| wrong(e.to_string()))?,
    };
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| wrong("geen geldige JSON".into()))?;
    let origins = value.get("origins").map_or(Ok(vec![]), parse_origins).map_err(|e| wrong(e.message))?;
    Ok((parse_list(&value["devices"]).map_err(|e| wrong(e.message))?, origins))
}

/// Namen van de COM-poorten op deze pc, met een omschrijving als die er is.
pub fn ports() -> Value {
    let ports = serialport::available_ports().unwrap_or_default().into_iter().map(|p| {
        let description = match p.port_type {
            serialport::SerialPortType::UsbPort(usb) => usb.product.or(usb.manufacturer).unwrap_or_else(|| "USB".into()),
            serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
            _ => String::new(),
        };
        json!({ "name": p.port_name, "description": description })
    });
    json!({ "ports": ports.collect::<Vec<_>>() })
}

#[cfg(all(test, unix))]
pub fn tonoref_xml_sample() -> Vec<u8> {
    nidek_xml::tests::utf16(nidek_xml::tests::SAMPLE)
}

#[cfg(all(test, unix))]
pub fn tonoref_sample() -> Vec<u8> {
    tonoref::tests::with_checksum(tonoref::tests::SAMPLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &Path) -> Value {
        json!({ "devices": [{ "name": "Tonoref XML", "type": "folder", "path": path.display().to_string() }] })
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dafke-eid-toestel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Wacht op de volgende meting, hoogstens `ms`.
    fn next(events: &mut broadcast::Receiver<DeviceEvent>, ms: u64) -> Option<Arc<Value>> {
        for _ in 0..ms / 10 {
            match events.try_recv() {
                Ok(DeviceEvent::Message { json, .. }) => return Some(json),
                Ok(DeviceEvent::Status) => continue,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        None
    }

    fn wait_connected(devices: &Devices, connected: bool) {
        for _ in 0..500 {
            if devices.to_json()["devices"][0]["connected"] == connected {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("verwacht connected={connected}: {}", devices.to_json());
    }

    #[test]
    fn weigert_foute_toestellen() {
        for (value, part) in [
            (json!({}), "lijst"),
            (json!([{ "type": "serial", "port": "COM1" }]), "naam"),
            (json!([{ "name": "a", "type": "x" }]), "kies"),
            (json!([{ "name": "a", "type": "serial" }]), "COM-poort"),
            (json!([{ "name": "a", "type": "serial", "port": "COM1", "baud": 1 }]), "instellingen"),
            (json!([{ "name": "a", "type": "serial", "port": "COM1", "baud": "x" }]), "instellingen"),
            (json!([{ "name": "a", "type": "serial", "port": "COM1", "parity": "mark" }]), "instellingen"),
            (json!([{ "name": "a", "type": "serial", "port": "COM1", "model": "x" }]), "niet gekend"),
            (json!([{ "name": "a", "type": "folder", "path": "metingen" }]), "pad"),
            (
                json!([{ "name": "a", "type": "serial", "port": "COM1" }, { "name": "A", "type": "serial", "port": "COM2" }]),
                "al een toestel",
            ),
        ] {
            let error = parse_list(&value).unwrap_err();
            assert!(error.code == "bad-request" && error.message.contains(part), "{value}: {}", error.message);
        }
    }

    #[test]
    fn leest_utf16_utf8_en_latin1() {
        assert_eq!(decode(&[0xff, 0xfe, b'<', 0, 0xeb, 0]), "<ë");
        assert_eq!(decode(&[0xfe, 0xff, 0, b'<']), "<");
        assert_eq!(decode("\u{feff}Zoë".as_bytes()), "Zoë");
        assert_eq!(decode(&[0x01, b'Z', 0xeb]), "\u{1}Zë");
    }

    #[test]
    fn map_geeft_alleen_nieuwe_volledige_bestanden_door() {
        let dir = temp("map");
        std::fs::write(dir.join("oud.xml"), "oud").unwrap();
        let logbook = Arc::new(Logbook::new(None));
        let settings = dir.join("instellingen").join("toestellen.json");
        let devices = Devices::start(Some(settings.clone()), logbook.clone());
        devices.set(&folder(&dir)).unwrap();
        let mut events = devices.events.subscribe();
        wait_connected(&devices, true);

        std::fs::write(dir.join("nota.txt"), "niet voor ons").unwrap();
        std::fs::write(dir.join("Janssens.XML"), [0xff, 0xfe, b'<', 0, b'a', 0]).unwrap();
        let received = next(&mut events, 5000).expect("nieuw bestand");
        assert_eq!((&received["text"], &received["file"]), (&json!("<a"), &json!("Janssens.XML")));
        assert!(next(&mut events, 1500).is_none(), "oude en andere bestanden niet doorgeven, en elk bestand één keer");

        // Hetzelfde bestand opnieuw geschreven = een nieuwe meting.
        std::fs::write(dir.join("Janssens.XML"), "tweede").unwrap();
        assert_eq!(next(&mut events, 5000).unwrap()["text"], "tweede");

        // Een bestand dat nog groeit, komt pas door als het klaar is.
        let growing = dir.join("groeit.xml");
        for n in 1..=6 {
            std::fs::write(&growing, "x".repeat(n * 10)).unwrap();
            std::thread::sleep(Duration::from_millis(300));
        }
        assert_eq!(next(&mut events, 5000).unwrap()["text"].as_str().unwrap().len(), 60);
        assert!(next(&mut events, 1000).is_none());

        let log = logbook.to_json().to_string();
        assert!(!log.contains("Janssens") && !log.contains("tweede"), "{log}");

        // Bewaard: een nieuwe start kent het toestel nog. Weg uit de lijst = gestopt.
        let again = Devices::start(Some(settings), logbook);
        assert_eq!(again.to_json()["devices"][0]["name"], "Tonoref XML");
        again.set(&json!({ "devices": [] })).unwrap();
        assert_eq!(again.to_json()["devices"], json!([]));
    }

    #[test]
    fn map_die_ontbreekt_wordt_gemeld_en_later_opgepikt() {
        let dir = temp("weg").join("later");
        let devices = Devices::start(None, Arc::new(Logbook::new(None)));
        devices.set(&folder(&dir)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(devices.to_json()["devices"][0]["problem"].as_str().unwrap().contains("bestaat niet"));
        std::fs::create_dir(&dir).unwrap();
        wait_connected(&devices, true);
    }

    #[test]
    fn kapot_bestand_houdt_het_programma_niet_tegen() {
        let file = temp("kapot").join("toestellen.json");
        std::fs::write(&file, "{").unwrap();
        let logbook = Arc::new(Logbook::new(None));
        assert_eq!(Devices::start(Some(file), logbook.clone()).to_json()["devices"], json!([]));
        assert!(logbook.to_json().to_string().contains("geen geldige JSON"));
    }

    #[test]
    fn websites_apart_van_toestellen_bewaren() {
        let file = temp("websites").join("toestellen.json");
        let devices = Devices::start(Some(file.clone()), Arc::new(Logbook::new(None)));
        devices.set(&folder(&temp("websites-map"))).unwrap();
        assert!(!devices.allows("https://app.be"), "zonder instelling krijgt niemand metingen");
        devices.set(&json!({ "origins": ["https://App.be/", "https://app.be", "http://localhost:*"] })).unwrap();
        for value in [json!(["*"]), json!(["app.be"]), json!([1]), json!("https://app.be"), json!(vec!["https://a.be"; 51])] {
            assert_eq!(devices.set(&json!({ "origins": value })).unwrap_err().code, "bad-request");
        }
        assert!(devices.set(&json!({})).is_err());

        let again = Devices::start(Some(file), Arc::new(Logbook::new(None)));
        let json = again.to_json();
        assert_eq!(
            (&json["origins"], &json["devices"][0]["name"]),
            (&json!(["https://app.be", "http://localhost:*"]), &json!("Tonoref XML"))
        );
        assert!(again.allows("https://app.be") && again.allows("http://localhost:3000") && !again.allows("https://evil.be"));
        let shared = again.shared_json();
        assert_eq!((&shared["devices"][0]["name"], &shared["devices"][0]["type"]), (&json!("Tonoref XML"), &json!("folder")));
        assert!(!shared.to_string().contains("websites-map"), "een website krijgt het pad nooit te zien");
    }

    #[test]
    fn nabootsen_kan_alleen_voor_een_ingesteld_toestel() {
        let devices = Devices::start(None, Arc::new(Logbook::new(None)));
        devices.set(&folder(&temp("nep"))).unwrap();
        let mut events = devices.events.subscribe();
        assert!(devices.simulate("X", "a").is_err());
        devices.simulate("Tonoref XML", "\u{1}a").unwrap();
        let received = next(&mut events, 1000).unwrap();
        assert_eq!((&received["text"], &received["simulated"]), (&json!("\u{1}a"), &json!(true)));
    }

    #[cfg(unix)]
    #[test]
    fn com_poort_leest_berichten_en_verbindt_opnieuw() {
        use serialport::{SerialPort, TTYPort};
        use std::io::Write;
        // Een pseudo-terminal doet het toestel na; de symlink is de "kabel" die we uittrekken.
        let cable = temp("com").join("ttyNEP");
        let plug_in = || {
            let (device, pc) = TTYPort::pair().unwrap();
            let _ = std::fs::remove_file(&cable);
            std::os::unix::fs::symlink(pc.name().unwrap(), &cable).unwrap();
            (device, pc)
        };
        let (mut device, pc) = plug_in();
        drop(pc);
        let logbook = Arc::new(Logbook::new(None));
        let devices = Devices::start(None, logbook.clone());
        devices.set(&json!({ "devices": [{ "name": "Tonoref", "type": "serial", "port": cable.display().to_string() }] })).unwrap();
        let mut events = devices.events.subscribe();
        wait_connected(&devices, true);

        // In stukjes, zoals een trage lijn: toch één bericht.
        for part in [&b"\x01DRK"[..], b"\x02R 1.25", b"\x04"] {
            device.write_all(part).unwrap();
            std::thread::sleep(Duration::from_millis(60));
        }
        assert_eq!(next(&mut events, 3000).unwrap()["text"], "\u{1}DRK\u{2}R 1.25\u{4}");
        device.write_all(b"tweede\r\n").unwrap();
        assert_eq!(next(&mut events, 3000).unwrap()["text"], "tweede\r\n");

        drop(device);
        std::fs::remove_file(&cable).unwrap();
        wait_connected(&devices, false);
        let (mut device, pc) = plug_in();
        drop(pc);
        wait_connected(&devices, true);
        device.write_all(b"derde").unwrap();
        assert_eq!(next(&mut events, 3000).unwrap()["text"], "derde");
        let log = logbook.to_json().to_string();
        assert!(!log.contains("tweede") && !log.contains("1.25"));
    }
}
