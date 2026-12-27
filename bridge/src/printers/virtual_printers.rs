//! Virtuele printers voor `--mock` en de tests: onthouden wat er afgedrukt werd, zonder papier.

use super::label::{to_dots, Space};
use super::{Choice, Job, Kind, Medium, Options, Printer, Spooler};
use crate::error::{EidError, Result};
use crate::util::lock;
use std::sync::Mutex;

pub const OFFICE: &str = "Virtuele kantoorprinter";
pub const LABELS: &str = "Virtuele labelprinter";
pub const BROKEN: &str = "Virtuele printer die uit staat";
const DPI: i32 = 203;
const MAX_JOBS: usize = 20;

#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Printed {
    pub printer: String,
    pub tray: Option<u16>,
    pub paper: Option<u16>,
    pub copies: u32,
    pub content: Vec<u8>,
}

#[derive(Default)]
pub struct VirtualPrinters {
    jobs: Mutex<Vec<Printed>>,
}

impl VirtualPrinters {
    #[cfg(test)]
    pub fn jobs(&self) -> Vec<Printed> {
        lock(&self.jobs).clone()
    }
}

impl Spooler for VirtualPrinters {
    fn printers(&self) -> Result<Vec<Printer>> {
        Ok([OFFICE, LABELS, BROKEN].into_iter().map(|name| Printer { name: name.into(), is_default: name == OFFICE }).collect())
    }

    fn options(&self, printer: &str) -> Result<Options> {
        let choices = |list: &[(u16, &str)]| list.iter().map(|(id, name)| Choice { id: *id, name: (*name).into() }).collect();
        match printer {
            OFFICE | BROKEN => {
                Ok(Options { trays: choices(&[(1, "Lade 1"), (2, "Lade 2")]), papers: choices(&[(9, "A4"), (11, "A5")]), duplex: true })
            }
            LABELS => Ok(Options { trays: vec![], papers: choices(&[(256, "62 x 29 mm")]), duplex: false }),
            _ => Err(missing()),
        }
    }

    fn print(&self, kind: &Kind, job: &Job, copies: u32) -> Result<()> {
        self.options(&kind.printer)?;
        if kind.printer == BROKEN {
            return Err(EidError::new("printer-offline", "De printer staat uit of is niet verbonden"));
        }
        let content = match (job, kind.medium) {
            (Job::Label(label), Medium::Label { width, height }) => {
                let space = Space { width: to_dots(width, DPI), height: Some(to_dots(height, DPI)), dpi: DPI };
                format!("{:?}", label.layout(space)?).into_bytes()
            }
            (Job::Label(label), Medium::Ticket { width }) => {
                format!("{:?}", label.layout(Space { width: to_dots(width, DPI), height: None, dpi: DPI })?).into_bytes()
            }
            (Job::Pdf(data), _) => data.to_vec(),
            (Job::Label(_), Medium::Document) => return Err(EidError::internal("Verkeerd soort opdracht")),
        };
        let mut jobs = lock(&self.jobs);
        if jobs.len() == MAX_JOBS {
            jobs.remove(0);
        }
        jobs.push(Printed { printer: kind.printer.clone(), tray: kind.tray, paper: kind.paper, copies, content });
        Ok(())
    }
}

fn missing() -> EidError {
    EidError::new("printer-missing", "De ingestelde printer bestaat niet meer op deze pc")
}
