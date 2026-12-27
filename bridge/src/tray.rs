//! Icoontje naast de klok (Windows): laat zien dat het programma draait en opent de testpagina's.
//! Alleen een kijkvenster: lukt het icoontje niet, dan blijft de rest gewoon werken.
//!
//! Wat erin staat (`Status`) en hoe het eruitziet (`icon`) is gewone code, overal te testen.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::bridge::VERSION;
use crate::eid::reader::ReaderInfo;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Regels bovenaan het menu.
    pub lines: Vec<String>,
    /// Een ingesteld toestel is niet verbonden.
    pub problem: bool,
}

impl Status {
    /// `devices` is wat de toestellenpagina ook krijgt (`Devices::to_json`).
    pub fn new(readers: &[ReaderInfo], devices: &Value) -> Self {
        let readers: Vec<(&str, bool)> = readers.iter().map(|r| (r.name.as_str(), r.card_present())).collect();
        Self::describe(&readers, devices)
    }

    fn describe(readers: &[(&str, bool)], devices: &Value) -> Self {
        let mut lines = vec![format!("DafkeDD eID {VERSION} draait")];
        if readers.is_empty() {
            lines.push("Geen kaartlezer aangesloten".into());
        }
        lines.extend(readers.iter().map(|(name, card)| format!("{name}: {}", if *card { "kaart erin" } else { "geen kaart" })));
        let mut problem = false;
        for device in devices["devices"].as_array().into_iter().flatten() {
            let connected = device["connected"] == true;
            problem |= !connected;
            let name = device["name"].as_str().unwrap_or("?");
            lines.push(format!("{name}: {}", if connected { "verbonden" } else { "niet verbonden" }));
        }
        Self { lines, problem }
    }

    /// Tekst als je de muis erboven houdt (Windows toont hoogstens 127 tekens).
    fn tooltip(&self) -> &'static str {
        if self.problem {
            "DafkeDD eID draait, maar een toestel is niet verbonden"
        } else {
            "DafkeDD eID draait"
        }
    }
}

const ICON_SIZE: u32 = 32;

/// Een identiteitskaart met een bolletje rechtsonder: groen = in orde, oranje = kijk even na. RGBA.
fn icon(problem: bool) -> Vec<u8> {
    const SAMPLES: u32 = 4; // per richting, voor gladde randen
    let color = |x: f32, y: f32| -> Option<[u8; 3]> {
        let distance = ((x - 24.5).powi(2) + (y - 23.5).powi(2)).sqrt();
        if distance < 6.5 {
            return Some(if problem { [0xf5, 0x8a, 0x07] } else { [0x22, 0xa8, 0x5b] });
        }
        if distance < 8.0 {
            return None; // doorzichtige rand rond het bolletje
        }
        // Afgeronde kaart van 1..31 bij 5..27.
        let (dx, dy) = ((x - 16.0).abs() - 11.5, (y - 16.0).abs() - 7.5);
        if (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() > 3.5 {
            return None;
        }
        let head = (x - 9.5).powi(2) + (y - 12.5).powi(2) < 7.0;
        let shoulders = (x - 9.5).powi(2) / 20.0 + (y - 22.0).powi(2) / 25.0 < 1.0 && y < 22.0;
        let text = (17.0..27.0).contains(&x) && ((10.0..12.0).contains(&y) || (14.0..16.0).contains(&y));
        Some(if head || shoulders || text { [0xff, 0xff, 0xff] } else { [0x2f, 0x5b, 0xd3] })
    };
    let mut rgba = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let (mut sum, mut hits) = ([0u32; 3], 0);
            for sample in 0..SAMPLES * SAMPLES {
                let offset = |n: u32| (n as f32 + 0.5) / SAMPLES as f32;
                if let Some(c) = color(x as f32 + offset(sample % SAMPLES), y as f32 + offset(sample / SAMPLES)) {
                    hits += 1;
                    (0..3).for_each(|i| sum[i] += u32::from(c[i]));
                }
            }
            rgba.extend(sum.map(|s| s.checked_div(hits).unwrap_or(0) as u8));
            rgba.push((hits * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    rgba
}

#[cfg(windows)]
pub use shell::start;

#[cfg(windows)]
mod shell {
    use super::{icon, Status, ICON_SIZE};
    use crate::install::{open_url, RealSystem};
    use crate::logbook::Logbook;
    use std::sync::Arc;
    use std::time::Duration;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, SetTimer, TranslateMessage, MSG};

    const REFRESH_MS: u32 = 2000;
    const RETRY: Duration = Duration::from_secs(10);

    /// Toont het icoontje op een eigen draad en houdt het bij. `url` is `None` als de testpagina uit staat.
    pub fn start(status: impl Fn() -> Status + Send + 'static, url: Option<String>, logbook: Arc<Logbook>) {
        std::thread::spawn(move || {
            let mut current = status();
            let mut failed = false;
            // Vlak na het aanmelden is de taakbalk er soms nog niet: blijven proberen.
            let tray = loop {
                match build(&current, url.is_some(), logbook.file.is_some()) {
                    Ok(tray) => break tray,
                    Err(e) => {
                        if !failed {
                            logbook.warn(&format!("Icoontje naast de klok tonen lukt nog niet: {e}"));
                        }
                        failed = true;
                        std::thread::sleep(RETRY);
                    }
                }
            };
            logbook.info("Icoontje naast de klok getoond");

            // SAFETY: gewone berichtenlus van Windows op de draad die het icoontje maakte; `message`
            // is van ons en de timer hoort bij deze draad.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            unsafe { SetTimer(std::mem::zeroed(), 0, REFRESH_MS, None) };
            while unsafe { GetMessageW(&mut message, std::mem::zeroed(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                while let Ok(event) = MenuEvent::receiver().try_recv() {
                    let page = |path: &str| url.iter().for_each(|url| open_url(&RealSystem, &format!("{url}{path}")));
                    match event.id.as_ref() {
                        "eid" => page("/"),
                        "toestellen" => page("/toestellen"),
                        "printers" => page("/printers"),
                        "logboek" => logbook.file.iter().for_each(|file| open_url(&RealSystem, &file.display().to_string())),
                        "stoppen" => {
                            logbook.info("dafke-eid gestopt via het icoontje");
                            drop(tray); // anders blijft het icoontje staan
                            std::process::exit(0);
                        }
                        _ => {}
                    }
                }
                let new = status();
                if new != current && update(&tray, &new, url.is_some(), logbook.file.is_some()).is_ok() {
                    current = new;
                }
            }
        });
    }

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn image(problem: bool) -> Result<Icon> {
        Ok(Icon::from_rgba(icon(problem), ICON_SIZE, ICON_SIZE)?)
    }

    fn build(status: &Status, pages: bool, log: bool) -> Result<TrayIcon> {
        let builder = TrayIconBuilder::new().with_tooltip(status.tooltip()).with_icon(image(status.problem)?);
        Ok(builder.with_menu(Box::new(menu(status, pages, log)?)).build()?)
    }

    fn update(tray: &TrayIcon, status: &Status, pages: bool, log: bool) -> Result<()> {
        tray.set_menu(Some(Box::new(menu(status, pages, log)?)));
        tray.set_tooltip(Some(status.tooltip()))?;
        Ok(tray.set_icon(Some(image(status.problem)?))?)
    }

    fn menu(status: &Status, pages: bool, log: bool) -> Result<Menu> {
        let menu = Menu::new();
        for line in &status.lines {
            menu.append(&MenuItem::new(line.replace('&', "&&"), false, None))?;
        }
        menu.append(&PredefinedMenuItem::separator())?;
        for (id, text, shown) in [
            ("eid", "eID testen", pages),
            ("toestellen", "Toestellen testen", pages),
            ("printers", "Printers", pages),
            ("logboek", "Logbestand openen", log),
        ] {
            if shown {
                menu.append(&MenuItem::with_id(id, text, true, None))?;
            }
        }
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&MenuItem::with_id("stoppen", "Stoppen (start weer als je je aanmeldt)", true, None))?;
        Ok(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn toont_lezers_en_toestellen() {
        let none = Status::describe(&[], &json!({ "devices": [] }));
        assert_eq!(none.lines, [format!("DafkeDD eID {VERSION} draait"), "Geen kaartlezer aangesloten".into()]);
        assert!(!none.problem && none.tooltip() == "DafkeDD eID draait");

        let devices =
            json!({ "devices": [{ "name": "Tonoref", "connected": true }, { "name": "XML", "connected": false, "problem": "x" }] });
        let status = Status::describe(&[("ACS", true), ("Cherry", false)], &devices);
        assert_eq!(status.lines[1..], ["ACS: kaart erin", "Cherry: geen kaart", "Tonoref: verbonden", "XML: niet verbonden"]);
        assert!(status.problem && status.tooltip().contains("niet verbonden"));
    }

    #[test]
    fn icoontje_verandert_van_kleur() {
        let (good, bad) = (icon(false), icon(true));
        assert_eq!(good.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        let pixel = |rgba: &[u8], x: usize, y: usize| rgba[(y * 32 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(&good, 24, 23), [0x22, 0xa8, 0x5b, 255]);
        assert_eq!(pixel(&bad, 24, 23), [0xf5, 0x8a, 0x07, 255]);
        assert_eq!(pixel(&good, 0, 0)[3], 0);
        if let Ok(dir) = std::env::var("ICOON_MAP") {
            std::fs::write(format!("{dir}/goed.rgba"), good).unwrap();
            std::fs::write(format!("{dir}/oranje.rgba"), bad).unwrap();
        }
    }
}
