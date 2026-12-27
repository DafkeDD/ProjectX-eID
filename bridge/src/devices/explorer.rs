//! De verkenner op de toestellenpagina: door mappen bladeren om een pick-upmap te kiezen, en de bestanden
//! van een ingestelde map bekijken of alsnog ophalen. Alleen lezen: er wordt nooit iets gewijzigd,
//! verwijderd of gestart. Bestandsnamen nooit loggen (daar kan een patiënt in staan).

use super::{decode, folder, Model, MAX_MESSAGE_BYTES};
use crate::error::{EidError, Result};
use crate::util::iso_time;
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Meer tonen heeft geen zin; de nieuwste staan vooraan.
const MAX_FILES: usize = 500;
const MAX_FOLDERS: usize = 2000;

/// Waarom een map niet te lezen is, in gewone woorden.
pub fn explain(path: &Path, error: &io::Error) -> String {
    let path = path.display();
    match error.kind() {
        io::ErrorKind::NotFound => format!("de map {path} bestaat niet"),
        io::ErrorKind::PermissionDenied => format!("geen toegang tot de map {path}"),
        io::ErrorKind::NotADirectory => format!("{path} is geen map"),
        _ => format!("de map {path} lezen lukt niet. Is de schijf of het netwerk nog verbonden? ({error})"),
    }
}

fn failed(path: &Path, error: &io::Error) -> EidError {
    let text = explain(path, error);
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    EidError::new("folder-unreadable", first + chars.as_str())
}

/// De mappen in `path`; zonder pad de schijven en de eigen map van de gebruiker.
pub fn browse(path: &str) -> Result<Value> {
    if path.trim().is_empty() {
        let folders: Vec<Value> = start_places().into_iter().map(|p| json!({ "name": p.display().to_string(), "path": p })).collect();
        return Ok(json!({ "path": null, "parent": null, "folders": folders }));
    }
    let path = PathBuf::from(path.trim());
    if !path.is_absolute() {
        return Err(EidError::new("bad-request", "Geef een volledig pad"));
    }
    let entries = fs::read_dir(&path).map_err(|e| failed(&path, &e))?;
    let mut folders: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && entry.path().is_dir())))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))
        .filter(|(name, _)| !name.starts_with(['.', '$']))
        .collect();
    folders.sort_by_key(|(name, _)| name.to_lowercase());
    folders.truncate(MAX_FOLDERS);
    let folders: Vec<Value> = folders.into_iter().map(|(name, path)| json!({ "name": name, "path": path.display().to_string() })).collect();
    Ok(json!({ "path": path.display().to_string(), "parent": path.parent().map(|p| p.display().to_string()), "folders": folders }))
}

#[cfg(windows)]
fn start_places() -> Vec<PathBuf> {
    // Vraagt enkel welke letters er zijn: een weggevallen netwerkschijf laat ons dan niet wachten.
    // SAFETY: geen argumenten en geen geheugen dat we moeten beheren.
    let letters = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    let drives = (0..26u8).filter(|i| letters & (1 << i) != 0).map(|i| PathBuf::from(format!("{}:\\", char::from(b'A' + i))));
    std::env::var_os("USERPROFILE").map(PathBuf::from).into_iter().chain(drives).collect()
}

#[cfg(not(windows))]
fn start_places() -> Vec<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).into_iter().chain([PathBuf::from("/")]).collect()
}

/// Alle bestanden in een ingestelde map, nieuwste eerst.
pub fn files(folder: &Path) -> Result<Value> {
    let mut files = folder::list(folder).map_err(|e| failed(folder, &e))?;
    files.sort_by(|(a_name, a), (b_name, b)| b.1.cmp(&a.1).then_with(|| a_name.cmp(b_name)));
    let total = files.len();
    let files: Vec<Value> = files
        .into_iter()
        .take(MAX_FILES)
        .map(|(name, (size, modified))| {
            json!({ "name": name.to_string_lossy(), "extension": folder::extension(name.as_ref()), "size": size, "modified": modified.map(iso_time) })
        })
        .collect();
    Ok(json!({ "files": files, "total": total }))
}

/// Leest één bestand. De naam moet exact in de map staan: `..`, een pad of een snelkoppeling lukt dus nooit.
pub fn read(folder: &Path, name: &str) -> Result<Vec<u8>> {
    let files = folder::list(folder).map_err(|e| failed(folder, &e))?;
    let found = files.into_iter().find(|(file, _)| file.to_string_lossy() == name);
    let (file, (size, _)) = found.ok_or_else(|| EidError::new("not-found", "Dit bestand staat niet meer in de map"))?;
    if size > MAX_MESSAGE_BYTES as u64 {
        return Err(EidError::new("bad-request", "Dit bestand is te groot (meer dan 1 MB)"));
    }
    fs::read(folder.join(file)).map_err(|_| EidError::new("folder-unreadable", "Dit bestand lezen lukt niet. Is het nog in gebruik?"))
}

/// Een bestand als leesbare tekst, met de waarden als we het toestel kennen.
pub fn view(folder: &Path, name: &str, model: Model) -> Result<Value> {
    let data = read(folder, name)?;
    let mut json = json!({ "name": name, "text": decode(&data) });
    super::add_values(&mut json, model, &data, true);
    Ok(json)
}

/// Opent een map in de verkenner van het systeem. Nooit een bestand: dat zou een programma kunnen starten.
pub fn open(folder: &Path) -> Result<()> {
    fs::read_dir(folder).map_err(|e| failed(folder, &e))?;
    if show(folder) {
        Ok(())
    } else {
        Err(EidError::internal("De map openen lukt niet"))
    }
}

#[cfg(windows)]
fn show(folder: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, path) = (wide("explore".as_ref()), wide(folder.as_os_str()));
    // SAFETY: beide teksten eindigen op nul en leven tot na de oproep; de rest mag leeg zijn.
    let result =
        unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    result as usize > 32 // zo meldt ShellExecute dat het gelukt is
}

#[cfg(not(windows))]
fn show(folder: &Path) -> bool {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut command = std::process::Command::new(program);
    command.arg(folder).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.spawn().map(|mut child| std::thread::spawn(move || child.wait())).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dafke-eid-verkenner-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bladert_door_mappen() {
        let dir = temp("bladeren");
        for name in ["b", "A", ".verborgen", "$RECYCLE.BIN"] {
            fs::create_dir(dir.join(name)).unwrap();
        }
        fs::write(dir.join("bestand.xml"), "x").unwrap();
        let result = browse(&dir.display().to_string()).unwrap();
        let names: Vec<&str> = result["folders"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["A", "b"], "alleen mappen");
        assert_eq!(result["parent"], dir.parent().unwrap().display().to_string());
        assert!(!browse("").unwrap()["folders"].as_array().unwrap().is_empty());
        assert_eq!(browse("metingen").unwrap_err().code, "bad-request");
        let error = browse(&dir.join("weg").display().to_string()).unwrap_err();
        assert!(error.code == "folder-unreadable" && error.message.contains("bestaat niet"), "{}", error.message);
    }

    #[test]
    fn leest_alleen_bestanden_uit_de_map_zelf() {
        let root = temp("lezen");
        let dir = root.join("metingen");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(root.join("geheim.xml"), "geheim").unwrap();
        fs::write(dir.join("sub").join("dieper.xml"), "dieper").unwrap();
        fs::write(dir.join("a.xml"), [0xff, 0xfe, b'<', 0, 0xeb, 0]).unwrap();
        fs::write(dir.join("groot.XML"), vec![b'x'; MAX_MESSAGE_BYTES + 1]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("geheim.xml"), dir.join("link.xml")).unwrap();

        assert_eq!(view(&dir, "a.xml", Model::Other).unwrap()["text"], "<ë");
        let absolute = root.join("geheim.xml").display().to_string();
        for name in ["../geheim.xml", "..\\geheim.xml", "sub/dieper.xml", "link.xml", "sub", "", "./a.xml", &absolute] {
            assert_eq!(read(&dir, name).unwrap_err().code, "not-found", "{name}");
        }
        assert!(read(&dir, "groot.XML").unwrap_err().message.contains("te groot"));
        let list = files(&dir).unwrap();
        assert_eq!((&list["total"], list["files"].as_array().unwrap().len()), (&json!(2), 2));
        assert!(list["files"].as_array().unwrap().iter().all(|f| f["extension"] == "xml"));
    }

    #[test]
    fn opent_nooit_een_bestand() {
        let dir = temp("openen");
        fs::write(dir.join("programma.exe"), "x").unwrap();
        assert!(open(&dir.join("programma.exe")).unwrap_err().message.contains("is geen map"));
        assert!(open(&dir.join("weg")).unwrap_err().message.contains("bestaat niet"));
    }
}
