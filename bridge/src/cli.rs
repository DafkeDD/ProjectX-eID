//! De opdrachtregel. Zelfde commando's, uitvoer en exitcodes als `packages/eid/src/node/cli.ts`.
//!
//! Zonder commando: `serve`. Uitzondering: draait het programma niet vanuit de installatiemap, dan
//! installeert het zichzelf (dubbelklikken = installeren).

use crate::bridge::VERSION;
use crate::config::{split_list, Config, Resolved};
use crate::eid::diagnose::diagnose;
use crate::eid::mock::{MockBackend, MOCK_READER};
use crate::eid::parse::{check_national_number, format_partial_date};
use crate::eid::pcsc::{Backend, NativeBackend};
use crate::eid::reader::EidReader;
use crate::error::{EidError, Result};
use crate::install::{self, ConfigChange, Paths, System, Uninstalled};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Default)]
pub struct Args {
    command: Option<String>,
    reader: Option<String>,
    full: bool,
    json: bool,
    no_photo: bool,
    pub mock: bool,
    pub debug: bool,
    config: Config,
    change: ConfigChange,
    log_file: Option<String>,
    config_file: Option<String>,
    silent: bool,
    from_setup: bool,
    keep_files: bool,
    version: bool,
    help: bool,
}

/// Wat het programma moet doen na het ontleden van de opdrachtregel.
pub enum Outcome {
    /// Klaar: uitvoer tonen en stoppen (na `hold`, bij dubbelklikken).
    Exit {
        code: u8,
        stdout: String,
        stderr: String,
        hold: Duration,
    },
    Serve(Serve),
}

pub struct Serve {
    pub config: Resolved,
    pub log_file: Option<PathBuf>,
    /// Ingestelde printers, naast config.json; `None` = niet bewaren.
    pub printers_file: Option<PathBuf>,
    /// Ingestelde toestellen, naast config.json; `None` = niet bewaren.
    pub devices_file: Option<PathBuf>,
    pub mock: bool,
    pub debug: bool,
    /// Draait vanuit de installatiemap: dan hoort er een icoontje naast de klok.
    pub installed: bool,
}

fn exit(code: u8, stdout: impl Into<String>, stderr: impl Into<String>) -> Outcome {
    Outcome::Exit { code, stdout: stdout.into(), stderr: stderr.into(), hold: Duration::ZERO }
}

pub fn error_text(error: &EidError) -> String {
    format!("Fout ({}): {}\n", error.code, error.message)
}

fn help() -> String {
    include_str!("../gedeeld/hulp.txt").replace("{VERSIE}", VERSION)
}

fn parse_args(argv: &[String]) -> std::result::Result<Args, String> {
    let mut args = Args::default();
    let mut rest = argv.iter();
    while let Some(arg) = rest.next() {
        let mut value = |what: &str| match rest.next() {
            Some(value) if !value.starts_with("--") => Ok(value.clone()),
            _ => Err(format!("{arg} verwacht {what}")),
        };
        match arg.as_str() {
            "-v" | "--version" => args.version = true,
            "-h" | "--help" => args.help = true,
            "--full" => args.full = true,
            "--json" => args.json = true,
            "--no-photo" => args.no_photo = true,
            "--mock" => args.mock = true,
            "--debug" => args.debug = true,
            "--no-testpage" => args.config.testpage = Some(false),
            "--silent" => args.silent = true,
            "--from-setup" => args.from_setup = true,
            "--keep-files" => args.keep_files = true,
            "--force" => {}
            "--log-file" => args.log_file = Some(value("een pad")?),
            "--config" => args.config_file = Some(value("een pad")?),
            "--dir" => drop(value("een pad")?),
            "--reader" => args.reader = Some(value("een naam")?),
            "--token" => args.config.token = Some(value("een waarde")?),
            "--port" => {
                let what = "een getal tussen 0 en 65535";
                args.config.port = Some(value(what)?.parse().map_err(|_| format!("--port verwacht {what}"))?);
            }
            "--origin" => args.config.origins.get_or_insert_default().extend(split_list(&value("een patroon")?)),
            "--auth-origin" => args.config.auth_origins.get_or_insert_default().extend(split_list(&value("een patroon")?)),
            "--add-origin" => args.change.add_origins.extend(split_list(&value("een patroon")?)),
            "--remove-origin" => args.change.remove_origins.extend(split_list(&value("een patroon")?)),
            "--add-auth-origin" => args.change.add_auth_origins.extend(split_list(&value("een patroon")?)),
            "--remove-auth-origin" => args.change.remove_auth_origins.extend(split_list(&value("een patroon")?)),
            option if option.starts_with('-') => return Err(format!("Onbekende optie: {option}")),
            command if args.command.is_none() => args.command = Some(command.into()),
            extra => return Err(format!("Onverwacht argument: {extra}")),
        }
    }
    // `--origin ","` telt als niet opgegeven.
    args.config.origins = args.config.origins.filter(|o| !o.is_empty());
    args.config.auth_origins = args.config.auth_origins.filter(|o| !o.is_empty());
    Ok(args)
}

pub fn backend(mock: bool) -> Arc<dyn Backend> {
    if mock {
        Arc::new(MockBackend::new(&[MOCK_READER], true))
    } else {
        Arc::new(NativeBackend::default())
    }
}

/// Alle lagen samen: opdrachtregel > omgeving > config.json > ingebakken > standaard.
fn load_config(args: &Args, sys: &dyn System) -> Result<Serve> {
    let installed = install::running_installed(sys).then(|| Paths::of(sys));
    let config_path = args.config_file.clone().or_else(|| installed.as_ref().map(|p| p.config.clone()));
    let next_to_config = |name: &str| config_path.as_ref().map(|path| PathBuf::from(path).with_file_name(name));
    let (devices_file, printers_file) = (next_to_config("toestellen.json"), next_to_config("printers.json"));
    let file = config_path.map(|path| Config::read(path.as_ref())).transpose()?.flatten().unwrap_or_default();
    let env = Config::from_env(|name| sys.env(name))?;
    Ok(Serve {
        config: args.config.clone().or(env).or(file).or(Config::embedded()).resolve(),
        log_file: args.log_file.clone().or_else(|| installed.as_ref().map(|p| p.log.clone())).map(PathBuf::from),
        devices_file,
        printers_file,
        installed: installed.is_some(),
        mock: args.mock,
        debug: args.debug,
    })
}

pub fn run(argv: &[String], sys: &dyn System) -> Outcome {
    let args = match parse_args(argv) {
        Ok(args) => args,
        Err(message) => return exit(1, "", format!("{message}\n\n{}", help())),
    };
    if args.version {
        return exit(0, format!("{VERSION}\n"), "");
    }
    if args.help {
        return exit(0, help(), "");
    }
    let result = match args.command.as_deref() {
        // Dubbelklikken op het gedownloade programma = installeren.
        None if !args.mock && !install::running_installed(sys) => return install_command(&args, sys, true),
        None | Some("serve") => load_config(&args, sys).map(Outcome::Serve),
        Some("install") => return install_command(&args, sys, false),
        Some("uninstall") => Ok(uninstall_command(&args, sys)),
        Some("test") => test_command(&args, sys),
        Some("config") => config_command(&args, sys),
        Some("skill") => Err(EidError::internal(
            "De skill zit niet in dit programma. Gebruik \"npx dafke-eid skill\" vanuit een project met @dafkedd/eid.",
        )),
        Some("diag") => Ok(exit(0, diagnose(&*backend(args.mock)), "")),
        Some("readers" | "read") => reader_command(&args),
        Some(other) => return exit(1, "", format!("Onbekend commando: {other}\n\n{}", help())),
    };
    result.unwrap_or_else(|e| exit(2, "", error_text(&e)))
}

fn install_command(args: &Args, sys: &dyn System, interactive: bool) -> Outcome {
    let hold = |seconds: u64| Duration::from_secs(if interactive { seconds } else { 0 });
    let result = match install::install(sys, args.config.clone(), Config::embedded(), args.from_setup) {
        Ok(result) => result,
        Err(e) => return Outcome::Exit { code: 2, stdout: String::new(), stderr: error_text(&e), hold: hold(30) },
    };
    let mut stdout = format!(
        "{} (versie {VERSION})\n  Map:        {}\n  Autostart:  aan (start mee met je computer)\n  Testpagina: {}  (snelkoppeling \"DafkeDD eID testen\")\n",
        if result.upgraded { "DafkeDD eID bijgewerkt" } else { "DafkeDD eID geïnstalleerd" },
        result.paths.dir,
        result.url
    );
    if !result.running {
        let stderr =
            "Het programma is geïnstalleerd maar antwoordt (nog) niet. Kijk in het logbestand of open de testpagina later opnieuw.\n";
        return Outcome::Exit { code: 2, stdout, stderr: stderr.into(), hold: hold(30) };
    }
    stdout += "  Status:     draait\n";
    if args.silent {
        return exit(0, stdout, "");
    }
    install::open_url(sys, &result.url);
    stdout += "\nDe testpagina wordt geopend in je browser.\n";
    if interactive {
        stdout += "Dit venster sluit vanzelf.\n";
    }
    Outcome::Exit { code: 0, stdout, stderr: String::new(), hold: hold(8) }
}

fn uninstall_command(args: &Args, sys: &dyn System) -> Outcome {
    let stdout = match install::uninstall(sys, args.keep_files) {
        Uninstalled::ViaSetup => "DafkeDD eID wordt verwijderd via het verwijderprogramma van de setup.\n".into(),
        Uninstalled::Done { dir, .. } if args.keep_files => {
            format!("Autostart en snelkoppeling van DafkeDD eID verwijderd (bestanden in {dir} blijven staan).\n")
        }
        Uninstalled::Done { dir, deferred } => {
            let later = if deferred { " (de map verdwijnt binnen enkele seconden)" } else { "" };
            format!("DafkeDD eID verwijderd uit {dir}{later}.\n")
        }
    };
    exit(0, stdout, "")
}

fn test_command(args: &Args, sys: &dyn System) -> Result<Outcome> {
    let config = load_config(args, sys)?.config;
    let url = format!("http://127.0.0.1:{}/", config.port);
    if !sys.is_running(config.port) {
        let stderr = format!("dafke-eid draait niet op {url}. Start het programma (of installeer het) en probeer opnieuw.\n");
        return Ok(exit(1, "", stderr));
    }
    if !config.testpage {
        return Ok(exit(1, "", "De testpagina staat uit (--no-testpage).\n"));
    }
    install::open_url(sys, &url);
    Ok(exit(0, format!("Testpagina geopend: {url}\n"), ""))
}

fn line(label: &str, value: &str) -> String {
    format!("{label:<18}{value}\n")
}

fn config_command(args: &Args, sys: &dyn System) -> Result<Outcome> {
    if args.change.is_empty() && (args.config.origins.is_some() || args.config.auth_origins.is_some()) {
        return Ok(exit(1, "", "Gebruik bij config --add-origin/--remove-origin en --add-auth-origin/--remove-auth-origin (of install om de hele lijst te vervangen).\n"));
    }
    let result = install::configure(sys, &args.change, Config::embedded())?;
    let c = &result.effective;
    let auth = if c.auth_origins.is_empty() { "(geen)".into() } else { c.auth_origins.join(", ") };
    let testpage = if c.testpage { format!("aan (http://127.0.0.1:{}/)", c.port) } else { "uit".into() };
    let program = match (result.installed, result.running, result.changed) {
        (false, ..) => "niet geïnstalleerd",
        (true, false, _) => "draait niet",
        (true, true, true) => "herstart, draait",
        (true, true, false) => "draait",
    };
    let mut stdout = String::new();
    if result.changed {
        stdout += "Instellingen aangepast.\n";
    }
    stdout += &format!("Instellingen van DafkeDD eID ({})\n", result.paths.config);
    stdout += &line("  Lezen:", &c.origins.join(", "));
    stdout += &line("  Aanmelden (PIN):", &auth);
    stdout += &line("  Poort:", &c.port.to_string());
    stdout += &line("  Token:", if c.token.is_some() { "vereist" } else { "nee" });
    stdout += &line("  Testpagina:", &testpage);
    stdout += &line("  Programma:", program);
    if result.changed && result.installed && !result.running {
        return Ok(exit(
            2,
            stdout,
            "Het programma antwoordt (nog) niet na het herstarten. Kijk in het logbestand of open de testpagina later opnieuw.\n",
        ));
    }
    if result.changed && !result.installed {
        stdout += "\nHet programma is niet geïnstalleerd: de instellingen gelden bij de volgende installatie.\n";
    }
    Ok(exit(0, stdout, ""))
}

fn reader_command(args: &Args) -> Result<Outcome> {
    let debug = args.debug;
    let on_error = Box::new(move |message: &str| {
        if debug {
            eprintln!("[debug] {message}");
        }
    });
    let reader = EidReader::start(backend(args.mock), Duration::from_secs(1), on_error);
    if args.command.as_deref() == Some("readers") {
        let lines = reader
            .readers()
            .iter()
            .map(|r| format!("{} {}\n", if r.card_present() { "[kaart]" } else { "[leeg] " }, r.name))
            .collect::<String>();
        return Ok(exit(0, if lines.is_empty() { "Geen kaartlezers gevonden.\n".into() } else { lines }, ""));
    }
    let name = reader.resolve(args.reader.as_deref())?;
    let card = reader.read(&name, !args.no_photo)?;
    if args.json {
        let mut out = json!({ "reader": name });
        if let (Some(out), Value::Object(mut card)) = (out.as_object_mut(), card) {
            let info = card.shift_remove("cardInfo");
            out.extend(card);
            out.extend(info.map(|info| ("cardInfo".to_string(), info))); // zelfde volgorde als het Node-programma
        }
        return Ok(exit(0, serde_json::to_string_pretty(&out).unwrap_or_default() + "\n", ""));
    }
    Ok(exit(0, format_card(&name, &card, args.full), ""))
}

/// "Specimen" → "S*******".
fn mask_word(text: &str) -> String {
    let mut first = true;
    text.chars()
        .map(|c| {
            let separator = c.is_whitespace() || c == '-';
            let shown = if separator || first { c } else { '*' };
            first = separator;
            shown
        })
        .collect()
}

fn format_card(reader: &str, card: &Value, full: bool) -> String {
    let id = |key: &str| card["identity"][key].as_str().unwrap_or("").to_string();
    let address = |key: &str| card["address"][key].as_str().unwrap_or("").to_string();
    let nn = check_national_number(&id("nationalNumber"));
    let warning = if nn.valid { "" } else { " (controlegetal klopt niet!)" };
    let birth = &card["identity"]["dateOfBirth"];
    let mut out = line("Kaartlezer:", reader);
    if full {
        let date = if birth.is_null() { id("dateOfBirthRaw") } else { format_partial_date(birth) };
        out += &line("Naam:", format!("{}, {} {}", id("lastName"), id("firstNames"), id("thirdNameInitial")).trim());
        out += &line("Rijksregisternr:", &format!("{}{warning}", nn.formatted));
        out += &line("Geboren:", &format!("{date} in {}", id("placeOfBirth")));
        out += &line("Geslacht:", &id("gender"));
        out += &line("Nationaliteit:", &id("nationality"));
        out += &line("Adres:", &format!("{}, {} {}", address("streetAndNumber"), address("zipCode"), address("municipality")));
        out += &line("Kaartnummer:", &id("cardNumber"));
        out += &line("Geldig:", &format!("{} tot {}", id("validFrom"), id("validUntil")));
        out += &line("Uitgereikt in:", &id("issuingMunicipality"));
    } else {
        let number = id("cardNumber");
        let tail: String = number.chars().skip(number.chars().count().saturating_sub(4)).collect();
        out += &line("Naam:", &format!("{}, {}", mask_word(&id("lastName")), mask_word(&id("firstNames"))));
        out += &line("Rijksregisternr:", &format!("{}-***.**{warning}", nn.formatted.get(..8).unwrap_or("")));
        out += &line("Geboortejaar:", &birth["year"].as_u64().map_or("?".into(), |y| y.to_string()));
        out += &line("Adres:", &format!("***, {} {}", address("zipCode"), address("municipality")));
        out += &line("Kaartnummer:", &format!("********{tail}"));
        out += &line("Geldig tot:", &id("validUntil"));
    }
    if let Some(applet) = card["cardInfo"]["appletVersion"].as_str() {
        out += &line("Applet:", applet);
    }
    let photo = card["photo"]["data"].as_str().map(|data| {
        let padding = data.bytes().rev().take_while(|b| *b == b'=').count();
        format!("{} bytes (hash klopt)", data.len() / 4 * 3 - padding)
    });
    out += &line("Foto:", photo.as_deref().unwrap_or("niet gelezen"));
    if !full {
        out += "\nGebruik --full om alle gegevens te tonen.\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maskeert_woorden() {
        assert_eq!(mask_word("Van der Berghe"), "V** d** B*****");
        assert_eq!(mask_word("Anne-Marie"), "A***-M****");
        assert_eq!(mask_word(""), "");
    }

    #[test]
    fn versie_van_de_setup_kent_alle_opties() {
        let argv: Vec<String> =
            "install --from-setup --silent --origin https://a.be,https://b.be --auth-origin https://c.be --token x --port 5 --no-testpage"
                .split(' ')
                .map(String::from)
                .collect();
        let args = parse_args(&argv).unwrap();
        assert!(args.from_setup && args.silent);
        assert_eq!(args.config.origins.unwrap().len(), 2);
        assert_eq!((args.config.port, args.config.testpage), (Some(5), Some(false)));
    }
}
