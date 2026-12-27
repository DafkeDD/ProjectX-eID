//! `dafke-eid`: lokale brug tussen de eID-kaartlezer en toegelaten websites (zie bridge/README.md).

mod bridge;
mod cli;
mod config;
mod devices;
mod eid;
mod error;
mod install;
mod logbook;
mod origin;
mod printers;
mod tray;
mod util;

use bridge::{Bridge, VERSION};
use cli::{Outcome, Serve};
use devices::Devices;
use eid::reader::EidReader;
use logbook::Logbook;
use printers::Printers;
use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match cli::run(&argv, &install::RealSystem) {
        Outcome::Exit { code, stdout, stderr, hold } => {
            // Een gesloten uitvoer (bv. `| head`) is geen reden om te crashen.
            let _ = std::io::stdout().write_all(stdout.as_bytes()).and_then(|()| std::io::stdout().flush());
            let _ = std::io::stderr().write_all(stderr.as_bytes());
            std::thread::sleep(hold);
            ExitCode::from(code)
        }
        Outcome::Serve(options) => {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let result = match runtime {
                Ok(runtime) => runtime.block_on(serve(options)),
                Err(e) => Err(error::EidError::internal(e.to_string())),
            };
            // Meteen stoppen: draden die op de kaartlezer wachten, hoeven we niet af te wachten.
            std::process::exit(match result {
                Ok(()) => 0,
                Err(e) => {
                    let _ = std::io::stderr().write_all(cli::error_text(&e).as_bytes());
                    2
                }
            })
        }
    }
}

async fn serve(options: Serve) -> error::Result<()> {
    let Serve { config, log_file, devices_file, printers_file, mock, debug, installed } = options;
    let logbook = Arc::new(Logbook::new(log_file));
    let errors = logbook.clone();
    let on_error = Box::new(move |message: &str| {
        errors.error(&format!("Kaartlezer: {message}"));
        if debug {
            eprintln!("[debug] {message}");
        }
    });
    let reader = EidReader::start(cli::backend(mock), Duration::from_secs(1), on_error);
    let devices = Devices::start(devices_file, logbook.clone());
    let printers = Printers::start(printers_file, printers::spooler(mock), logbook.clone());
    let (port, server) = Bridge::start(reader.clone(), devices.clone(), printers, config.clone(), logbook.clone(), debug).await?;

    let url = format!("http://127.0.0.1:{port}");
    let names: Vec<String> = reader.readers().into_iter().map(|r| r.name).collect();
    let mut text = format!("dafke-eid {VERSION} luistert op {url}{}\n", if mock { " (virtuele lezer)" } else { "" });
    text += &format!("Toegelaten websites: {}\n", config.origins.join(", "));
    if !config.auth_origins.is_empty() {
        text += &format!("Aanmelden met PIN: {}\n", config.auth_origins.join(", "));
    }
    if config.token.is_some() {
        text += "Token: vereist\n";
    }
    if config.testpage {
        text += &format!("Testpagina: {url}/\n");
    }
    if let Some(file) = &logbook.file {
        text += &format!("Logbestand: {}\n", file.display());
    }
    text += &format!("Kaartlezers: {}\n", if names.is_empty() { "(nog geen)".into() } else { names.join(", ") });
    text += "Stoppen met Ctrl+C.\n";
    let _ = std::io::stdout().write_all(text.as_bytes()).and_then(|()| std::io::stdout().flush());

    #[cfg(windows)]
    if installed {
        let status = move || tray::Status::new(&reader.readers(), &devices.to_json());
        tray::start(status, config.testpage.then_some(url), logbook.clone());
    }
    #[cfg(not(windows))]
    let _ = installed;

    tokio::select! {
        () = server => {}
        () = stop_signal() => {}
    }
    logbook.info("dafke-eid gestopt");
    Ok(())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await; // geen console (gestart zonder venster): gewoon blijven draaien
    }
}
