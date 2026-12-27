//! Afdrukken zonder venster. Op de eigen pagina kies je per soort document (brief, etiket…) een printer; een
//! website kent alleen de naam van dat soort, nooit de printers van de pc.
//!
//! Wat afgedrukt wordt, zijn vaak medische gegevens: nooit loggen en nooit zelf op schijf zetten.

mod label;
mod virtual_printers;
#[cfg(windows)]
mod windows;

use crate::error::{EidError, Result};
use crate::logbook::Logbook;
use crate::origin::{match_origin, parse_origins};
use crate::util::{lock, read_json_file, write_json_file};
pub use label::Label;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[cfg(all(test, unix))]
pub use virtual_printers::{VirtualPrinters, OFFICE};

/// Tegen een verkeerd ingetikt aantal.
pub const MAX_COPIES: u32 = 50;
const MAX_KINDS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Medium {
    /// Een PDF op gewoon papier.
    Document,
    /// Een etiket met een vaste maat, in mm.
    Label { width: f64, height: f64 },
    /// Een kassaticket: zo lang als nodig.
    Ticket { width: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duplex {
    /// Wat bij de printer zelf is ingesteld.
    Default,
    Off,
    LongEdge,
    ShortEdge,
}

/// Een soort document en waar het uit komt.
#[derive(Debug, Clone, PartialEq)]
pub struct Kind {
    pub name: String,
    pub medium: Medium,
    pub printer: String,
    /// Nummers van het stuurprogramma; `None` = wat bij de printer zelf is ingesteld.
    pub tray: Option<u16>,
    pub paper: Option<u16>,
    pub duplex: Duplex,
}

pub struct Printer {
    pub name: String,
    pub is_default: bool,
}

pub struct Choice {
    pub id: u16,
    pub name: String,
}

pub struct Options {
    pub trays: Vec<Choice>,
    pub papers: Vec<Choice>,
    pub duplex: bool,
}

pub enum Job<'a> {
    Pdf(&'a [u8]),
    Label(&'a Label),
}

/// De printers van het systeem. Fouten: `printer-missing`, `printer-offline`, `print-failed`.
pub trait Spooler: Send + Sync {
    fn printers(&self) -> Result<Vec<Printer>>;
    fn options(&self, printer: &str) -> Result<Options>;
    fn print(&self, kind: &Kind, job: &Job, copies: u32) -> Result<()>;
}

/// Buiten Windows bestaat dit nog niet.
#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl Spooler for Unsupported {
    fn printers(&self) -> Result<Vec<Printer>> {
        Ok(vec![])
    }
    fn options(&self, _: &str) -> Result<Options> {
        Err(EidError::new("printer-missing", "Afdrukken zonder venster kan alleen op Windows"))
    }
    fn print(&self, _: &Kind, _: &Job, _: u32) -> Result<()> {
        Err(EidError::new("printer-missing", "Afdrukken zonder venster kan alleen op Windows"))
    }
}

pub fn spooler(mock: bool) -> Arc<dyn Spooler> {
    if mock {
        return Arc::new(virtual_printers::VirtualPrinters::default());
    }
    #[cfg(windows)]
    return Arc::new(windows::WindowsSpooler);
    #[cfg(not(windows))]
    Arc::new(Unsupported)
}

impl Kind {
    fn from_json(value: &Value) -> Result<Self> {
        let bad = |message: String| EidError::new("bad-request", message);
        let text = |key: &str| value[key].as_str().unwrap_or("").trim().to_string();
        let name = text("name");
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err(bad("Geef het soort document een naam van hoogstens 60 tekens".into()));
        }
        let printer = text("printer");
        if printer.is_empty() || printer.chars().any(char::is_control) {
            return Err(bad(format!("{name}: kies een printer")));
        }
        let size = |key: &str| {
            let size = value[key].as_f64().filter(|mm| (10.0..=300.0).contains(mm));
            size.ok_or_else(|| bad(format!("{name}: geef de maat in mm, tussen 10 en 300")))
        };
        let medium = match value["type"].as_str() {
            Some("document") => Medium::Document,
            Some("label") => Medium::Label { width: size("width")?, height: size("height")? },
            Some("ticket") => Medium::Ticket { width: size("width")? },
            _ => return Err(bad(format!("{name}: kies document, etiket of ticket"))),
        };
        let number = |key: &str| match &value[key] {
            Value::Null => Ok(None),
            n => n
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .map(Some)
                .ok_or_else(|| bad(format!("{name}: kies een lade en papier uit de lijst"))),
        };
        let duplex = match value["duplex"].as_str() {
            None | Some("") => Duplex::Default,
            Some("off") => Duplex::Off,
            Some("long") => Duplex::LongEdge,
            Some("short") => Duplex::ShortEdge,
            _ => return Err(bad(format!("{name}: kies enkel- of dubbelzijdig"))),
        };
        Ok(Self { tray: number("tray")?, paper: number("paper")?, name, medium, printer, duplex })
    }

    fn type_name(&self) -> &'static str {
        match self.medium {
            Medium::Document => "document",
            Medium::Label { .. } => "label",
            Medium::Ticket { .. } => "ticket",
        }
    }

    fn to_json(&self) -> Value {
        let duplex = match self.duplex {
            Duplex::Default => "",
            Duplex::Off => "off",
            Duplex::LongEdge => "long",
            Duplex::ShortEdge => "short",
        };
        let mut json = json!({
            "name": self.name, "type": self.type_name(), "printer": self.printer,
            "tray": self.tray, "paper": self.paper, "duplex": duplex,
        });
        match self.medium {
            Medium::Document => {}
            Medium::Label { width, height } => (json["width"], json["height"]) = (width.into(), height.into()),
            Medium::Ticket { width } => json["width"] = width.into(),
        }
        json
    }
}

fn parse_kinds(value: &Value) -> Result<Vec<Kind>> {
    let list = value.as_array().ok_or_else(|| EidError::new("bad-request", "Verwacht een lijst van soorten documenten"))?;
    if list.len() > MAX_KINDS {
        return Err(EidError::new("bad-request", format!("Hoogstens {MAX_KINDS} soorten documenten")));
    }
    let kinds = list.iter().map(Kind::from_json).collect::<Result<Vec<_>>>()?;
    for (i, kind) in kinds.iter().enumerate() {
        if kinds[..i].iter().any(|k| k.name.to_lowercase() == kind.name.to_lowercase()) {
            return Err(EidError::new("bad-request", format!("Er is al een soort document met de naam {}", kind.name)));
        }
    }
    Ok(kinds)
}

#[derive(Default, Clone)]
struct Settings {
    kinds: Vec<Kind>,
    origins: Vec<String>,
}

pub struct Printers {
    /// `printers.json` naast config.json; `None` = niet bewaren.
    file: Option<PathBuf>,
    settings: Mutex<Settings>,
    spooler: Arc<dyn Spooler>,
    /// Eén opdracht tegelijk, in de volgorde waarin ze binnenkomen.
    printing: Mutex<()>,
    logbook: Arc<Logbook>,
}

impl Printers {
    /// Start met de bewaarde instellingen. Een kapot bestand houdt het programma niet tegen.
    pub fn start(file: Option<PathBuf>, spooler: Arc<dyn Spooler>, logbook: Arc<Logbook>) -> Arc<Self> {
        let settings = file.as_deref().map_or(Ok(None), read_json_file).and_then(|saved| {
            let Some(saved) = saved else { return Ok(Settings::default()) };
            let origins = saved.get("origins").map_or(Ok(vec![]), parse_origins)?;
            Ok(Settings { kinds: parse_kinds(&saved["kinds"])?, origins })
        });
        let settings = settings.unwrap_or_else(|e| {
            logbook.error(&format!("Instellingen van de printers: {}", e.message));
            Settings::default()
        });
        Arc::new(Self { file, settings: Mutex::new(settings), spooler, printing: Mutex::default(), logbook })
    }

    /// Vervangt de soorten (`kinds`) en/of websites (`origins`) en bewaart ze; wat ontbreekt, blijft.
    pub fn set(&self, request: &Value) -> Result<()> {
        let mut settings = lock(&self.settings);
        let mut new = settings.clone();
        if !request["origins"].is_null() {
            new.origins = parse_origins(&request["origins"])?;
        }
        if !request["kinds"].is_null() || request["origins"].is_null() {
            new.kinds = parse_kinds(&request["kinds"])?;
        }
        if let Some(file) = &self.file {
            let kinds: Vec<Value> = new.kinds.iter().map(Kind::to_json).collect();
            write_json_file(file, &json!({ "kinds": kinds, "origins": new.origins }))?;
        }
        *settings = new;
        Ok(())
    }

    /// Mag deze website afdrukken?
    pub fn allows(&self, origin: &str) -> bool {
        match_origin(origin, &lock(&self.settings).origins)
    }

    pub fn to_json(&self) -> Value {
        let settings = lock(&self.settings);
        let kinds: Vec<Value> = settings.kinds.iter().map(Kind::to_json).collect();
        json!({ "kinds": kinds, "origins": settings.origins, "saved": self.file.is_some() })
    }

    /// Wat een website mag weten: geen printers, geen lades.
    pub fn shared_json(&self) -> Value {
        let kinds: Vec<Value> = lock(&self.settings).kinds.iter().map(|k| json!({ "name": k.name, "type": k.type_name() })).collect();
        json!({ "kinds": kinds })
    }

    /// De printers die op deze pc geïnstalleerd zijn.
    pub fn installed(&self) -> Result<Value> {
        let printers: Vec<Value> =
            self.spooler.printers()?.into_iter().map(|p| json!({ "name": p.name, "default": p.is_default })).collect();
        Ok(json!({ "printers": printers }))
    }

    pub fn options(&self, printer: &str) -> Result<Value> {
        let options = self.spooler.options(printer)?;
        let list = |choices: Vec<Choice>| choices.into_iter().map(|c| json!({ "id": c.id, "name": c.name })).collect::<Vec<_>>();
        Ok(json!({ "trays": list(options.trays), "papers": list(options.papers), "duplex": options.duplex }))
    }

    /// Drukt af zonder venster. Lukt het niet, dan zegt de fout waarom, zonder naam van de printer.
    pub fn print(&self, kind_name: &str, job: &Job, copies: u32) -> Result<()> {
        let kind = lock(&self.settings).kinds.iter().find(|k| k.name == kind_name).cloned();
        let kind = kind.ok_or_else(|| EidError::new("print-unknown-kind", format!("Er is geen soort document met de naam {kind_name}")))?;
        if copies == 0 || copies > MAX_COPIES {
            return Err(EidError::new("bad-request", format!("Druk 1 tot {MAX_COPIES} exemplaren af")));
        }
        match (kind.medium, job) {
            (Medium::Document, Job::Pdf(data)) => {
                if !data[..data.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
                    return Err(EidError::new("bad-request", "Dit is geen PDF"));
                }
            }
            (Medium::Label { .. } | Medium::Ticket { .. }, Job::Label(_)) => {}
            (Medium::Document, _) => return Err(EidError::new("bad-request", format!("{kind_name} verwacht een PDF"))),
            _ => return Err(EidError::new("bad-request", format!("{kind_name} verwacht een label, geen PDF"))),
        }
        let _one_at_a_time = lock(&self.printing);
        let result = self.spooler.print(&kind, job, copies);
        match &result {
            Ok(()) => self.logbook.info(&format!("\"{}\" afgedrukt ({copies}x)", kind.name)),
            Err(e) => self.logbook.warn(&format!("\"{}\" afdrukken mislukt: {}", kind.name, e.message)),
        }
        result
    }

    /// Een testpagina of testetiket, om printer, lade en maat na te kijken.
    pub fn print_test(&self, kind_name: &str) -> Result<()> {
        let is_document = lock(&self.settings).kinds.iter().any(|k| k.name == kind_name && k.medium == Medium::Document);
        if is_document {
            return self.print(kind_name, &Job::Pdf(&test_pdf(kind_name)), 1);
        }
        let label = Label::from_json(&json!({ "lines": ["DafkeDD test"], "code": { "type": "qr", "value": "DAFKEDD-TEST" } }))?;
        self.print(kind_name, &Job::Label(&label), 1)
    }
}

/// Een A4 met een kader op 1 cm van de rand en de naam van het soort document.
fn test_pdf(name: &str) -> Vec<u8> {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || " .,-".contains(c) { c } else { '?' }).collect();
    let content = format!(
        "28 28 539 786 re S BT /F 28 Tf 60 740 Td (Testpagina DafkeDD) Tj 0 -40 Td /F 16 Tf (Soort document: {safe}) Tj \
         0 -26 Td (Het kader staat op 1 cm van elke rand van een A4.) Tj ET"
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut table = String::from("0000000000 65535 f \n");
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let count = objects.len() + 1;
    let start = pdf.len();
    pdf += &format!("xref\n0 {count}\n{table}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
    pdf.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::virtual_printers::{VirtualPrinters, BROKEN, LABELS, OFFICE};
    use super::*;

    fn printers(file: Option<PathBuf>) -> (Arc<Printers>, Arc<VirtualPrinters>, Arc<Logbook>) {
        let (spooler, logbook) = (Arc::new(VirtualPrinters::default()), Arc::new(Logbook::new(None)));
        (Printers::start(file, spooler.clone(), logbook.clone()), spooler, logbook)
    }

    fn kinds() -> Value {
        json!({ "kinds": [
            { "name": "Voorschrift", "type": "document", "printer": OFFICE, "tray": 2, "paper": 11, "duplex": "off" },
            { "name": "Etiket", "type": "label", "printer": LABELS, "width": 62, "height": 29 },
            { "name": "Ticket", "type": "ticket", "printer": LABELS, "width": 80 },
            { "name": "Stuk", "type": "document", "printer": BROKEN },
            { "name": "Weg", "type": "document", "printer": "Verwijderde printer" },
        ] })
    }

    #[test]
    fn drukt_af_op_de_ingestelde_printer_en_lade() {
        let (printers, spooler, logbook) = printers(None);
        printers.set(&kinds()).unwrap();
        printers.print("Voorschrift", &Job::Pdf(b"%PDF-1.4 GEHEIM"), 2).unwrap();
        let label = Label::from_json(&json!({ "lines": ["GEHEIM"] })).unwrap();
        printers.print("Etiket", &Job::Label(&label), 1).unwrap();
        printers.print("Ticket", &Job::Label(&label), 1).unwrap();
        let jobs = spooler.jobs();
        assert_eq!((jobs[0].printer.as_str(), jobs[0].tray, jobs[0].paper, jobs[0].copies), (OFFICE, Some(2), Some(11), 2));
        assert_eq!(jobs[0].content, b"%PDF-1.4 GEHEIM");
        assert_eq!((jobs[1].printer.as_str(), jobs.len()), (LABELS, 3));
        let log = logbook.to_json().to_string();
        assert!(log.contains("Voorschrift") && !log.contains("GEHEIM"), "{log}");
    }

    #[test]
    fn duidelijke_fouten_zonder_naam_van_de_printer() {
        let (printers, spooler, _) = printers(None);
        printers.set(&kinds()).unwrap();
        let pdf = Job::Pdf(b"%PDF-1.4");
        let label = Label::from_json(&json!({ "lines": ["a"] })).unwrap();
        for (kind, job, copies, code) in [
            ("Stuk", &pdf, 1, "printer-offline"),
            ("Weg", &pdf, 1, "printer-missing"),
            ("Onbekend", &pdf, 1, "print-unknown-kind"),
            ("Voorschrift", &pdf, 0, "bad-request"),
            ("Voorschrift", &pdf, 51, "bad-request"),
            ("Voorschrift", &Job::Pdf(b"<html>"), 1, "bad-request"),
            ("Voorschrift", &Job::Label(&label), 1, "bad-request"),
            ("Etiket", &pdf, 1, "bad-request"),
        ] {
            let error = printers.print(kind, job, copies).unwrap_err();
            assert_eq!(error.code, code, "{kind}: {}", error.message);
            assert!(![OFFICE, BROKEN, "Verwijderde"].iter().any(|p| error.message.contains(p)), "{}", error.message);
        }
        assert!(spooler.jobs().is_empty());
    }

    #[test]
    fn bewaart_instellingen_en_weigert_foute() {
        let dir = std::env::temp_dir().join(format!("dafke-eid-printers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("printers.json");
        let (first, ..) = printers(Some(file.clone()));
        first.set(&kinds()).unwrap();
        first.set(&json!({ "origins": ["https://App.be/"] })).unwrap();
        let base = json!({ "name": "a", "type": "document", "printer": "p" });
        for (key, value) in [
            ("name", json!("")),
            ("printer", json!(" ")),
            ("type", json!("foto")),
            ("type", json!("label")),
            ("tray", json!("x")),
            ("duplex", json!("x")),
        ] {
            let mut kind = base.clone();
            kind[key] = value;
            assert_eq!(first.set(&json!({ "kinds": [kind] })).unwrap_err().code, "bad-request", "{key}");
        }
        let mut twice = base.clone();
        twice["name"] = "A".into();
        assert!(first.set(&json!({ "kinds": [base, twice] })).is_err() && first.set(&json!({})).is_err());

        let (again, ..) = printers(Some(file.clone()));
        assert_eq!(again.to_json(), first.to_json());
        assert!(again.allows("https://app.be") && !again.allows("https://evil.be"));
        assert_eq!(again.shared_json()["kinds"][0], json!({ "name": "Voorschrift", "type": "document" }));
        assert!(!again.shared_json().to_string().contains(OFFICE));

        std::fs::write(&file, "{").unwrap();
        let (broken, _, logbook) = printers(Some(file));
        assert_eq!(broken.to_json()["kinds"], json!([]));
        assert!(logbook.to_json().to_string().contains("geen geldige JSON"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn testpagina_voor_elk_soort() {
        let (printers, spooler, _) = printers(None);
        printers.set(&kinds()).unwrap();
        for kind in ["Voorschrift", "Etiket", "Ticket"] {
            printers.print_test(kind).unwrap();
        }
        let jobs = spooler.jobs();
        assert!(jobs[0].content.starts_with(b"%PDF-") && jobs.len() == 3);
        // De tabel achteraan moet naar het juiste begin van elk onderdeel wijzen.
        let pdf = String::from_utf8(jobs[0].content.clone()).unwrap();
        for (i, line) in pdf.split("65535 f \n").nth(1).unwrap().lines().take(5).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(pdf[offset..].starts_with(&format!("{} 0 obj", i + 1)));
        }
    }
}
