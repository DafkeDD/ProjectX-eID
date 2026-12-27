//! Een toestel dat zijn metingen als bestand in een map zet (bv. XML over het netwerk).
//! Leest alleen: er wordt nooit iets in de map gewijzigd of verwijderd.

use super::{FolderSettings, Link, MAX_MESSAGE_BYTES};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::time::{Duration, SystemTime};

const INTERVAL: Duration = Duration::from_millis(500);

/// Grootte en tijd van een bestand: verandert één van beide, dan is het opnieuw geschreven.
type Stamp = (u64, Option<SystemTime>);

#[derive(Clone, Copy)]
struct Seen {
    stamp: Stamp,
    done: bool,
}

pub fn run(settings: &FolderSettings, link: &Link) {
    // `None` tot de eerste keer kijken lukt: wat er dan al staat, zijn oude metingen.
    let mut seen: Option<HashMap<OsString, Seen>> = None;
    while !link.stopped() {
        match scan(settings) {
            Ok(files) => {
                seen = Some(match seen {
                    None => files.into_iter().map(|(name, stamp)| (name, Seen { stamp, done: true })).collect(),
                    Some(before) => files.into_iter().map(|(name, stamp)| check(settings, link, &before, name, stamp)).collect(),
                });
                link.set_state(Ok(()));
            }
            Err(e) => link.set_state(Err(match e.kind() {
                io::ErrorKind::NotFound => format!("de map {} bestaat niet", settings.path.display()),
                io::ErrorKind::PermissionDenied => format!("geen toegang tot de map {}", settings.path.display()),
                _ => format!("de map {} lezen lukt niet ({e})", settings.path.display()),
            })),
        }
        link.pause(INTERVAL);
    }
}

fn scan(settings: &FolderSettings) -> io::Result<Vec<(OsString, Stamp)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(&settings.path)? {
        let entry = entry?;
        let extension = entry.path().extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !settings.extension.is_empty() && extension != settings.extension {
            continue;
        }
        // Volgt geen snelkoppelingen: alleen echte bestanden in deze map. Net verwijderd = overslaan.
        if let Some(meta) = entry.metadata().ok().filter(fs::Metadata::is_file) {
            files.push((entry.file_name(), (meta.len(), meta.modified().ok())));
        }
    }
    Ok(files)
}

/// Geeft een bestand door als het twee keer na elkaar hetzelfde is: dan is het toestel klaar met schrijven.
fn check(settings: &FolderSettings, link: &Link, before: &HashMap<OsString, Seen>, name: OsString, stamp: Stamp) -> (OsString, Seen) {
    let stable = before.get(&name).filter(|seen| seen.stamp == stamp);
    let mut done = stable.is_some_and(|seen| seen.done);
    if stable.is_some() && !done && stamp.0 > 0 {
        if stamp.0 > MAX_MESSAGE_BYTES as u64 {
            link.logbook.warn(&format!("Toestel \"{}\": bestand overgeslagen, het is te groot", link.name));
            done = true;
        } else if let Ok(data) = fs::read(settings.path.join(&name)) {
            // Nog vergrendeld door het toestel? Dan lukt lezen niet en proberen we het straks opnieuw.
            link.message(&data, Some(&name.to_string_lossy()));
            done = true;
        }
    }
    (name, Seen { stamp, done })
}
