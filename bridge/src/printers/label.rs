//! Een label of ticket: tekst met een barcode of QR-code. Hier wordt berekend waar alles komt, in punten van de
//! printer zelf: een balkje van een barcode is dan altijd een geheel aantal punten en blijft scherp.
//! Past het niet leesbaar, dan is dat een fout: een half label is erger dan geen.

use crate::error::{EidError, Result};
use barcoders::sym::code128::Code128;
use qrcode::QrCode;
use serde_json::Value;

const MAX_LINES: usize = 100;
const MAX_LINE_CHARS: usize = 200;
const MAX_CODE_CHARS: usize = 300;
/// Breedte van een letter tegenover haar hoogte. Bij een lettertype waarin elke letter even breed is, weten we vooraf
/// of een regel past.
const LETTER_RATIO: f64 = 0.55;
const MM_PER_INCH: f64 = 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Qr,
    Code128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub lines: Vec<String>,
    pub code: Option<(CodeKind, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Zwart vlak.
    Bar { x: i32, y: i32, width: i32, height: i32 },
    /// Eén regel tekst met letters van `height` punten hoog.
    Text { x: i32, y: i32, height: i32, text: String },
}

/// Waar alles komt; `height` is hoe hoog het geheel is (een ticket is zo lang als nodig).
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub items: Vec<Item>,
    pub height: i32,
}

/// Beschikbare ruimte in punten. `height: None` = een ticket.
#[derive(Debug, Clone, Copy)]
pub struct Space {
    pub width: i32,
    pub height: Option<i32>,
    pub dpi: i32,
}

fn bad(message: &str) -> EidError {
    EidError::new("bad-request", message)
}

impl Label {
    pub fn from_json(value: &Value) -> Result<Self> {
        let lines = match &value["lines"] {
            Value::Null => vec![],
            Value::Array(lines) => {
                let texts: Option<Vec<String>> = lines.iter().map(|l| l.as_str().map(String::from)).collect();
                texts.ok_or_else(|| bad("\"lines\" moet een lijst van teksten zijn"))?
            }
            _ => return Err(bad("\"lines\" moet een lijst van teksten zijn")),
        };
        if lines.len() > MAX_LINES || lines.iter().any(|l| l.chars().count() > MAX_LINE_CHARS || l.chars().any(char::is_control)) {
            return Err(bad("Te veel tekst, of tekens die niet gedrukt kunnen worden"));
        }
        let code = match &value["code"] {
            Value::Null => None,
            code => {
                let kind = match code["type"].as_str() {
                    Some("qr") => CodeKind::Qr,
                    Some("code128") => CodeKind::Code128,
                    _ => return Err(bad("\"code.type\" moet \"qr\" of \"code128\" zijn")),
                };
                let text = code["value"].as_str().unwrap_or("");
                if text.is_empty() || text.chars().count() > MAX_CODE_CHARS {
                    return Err(bad("De waarde van de code is leeg of te lang"));
                }
                if kind == CodeKind::Code128 && !text.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
                    return Err(bad("Een barcode kan alleen gewone letters, cijfers en leestekens bevatten"));
                }
                Some((kind, text.to_string()))
            }
        };
        if code.is_none() && lines.iter().all(|l| l.trim().is_empty()) {
            return Err(bad("Er is niets om af te drukken"));
        }
        Ok(Self { lines, code })
    }

    pub fn layout(&self, space: Space) -> Result<Layout> {
        match space.height {
            Some(height) => self.fixed(space, height),
            None => self.ticket(space),
        }
    }

    /// Een etiket met een vaste maat: QR links van de tekst, barcode eronder.
    fn fixed(&self, space: Space, height: i32) -> Result<Layout> {
        let mm = |mm: f64| to_dots(mm, space.dpi);
        let margin = mm(1.5);
        let mut area = Area { x: margin, y: margin, width: space.width - 2 * margin, height: height - 2 * margin };
        let mut items = vec![];
        let has_text = !self.lines.is_empty();
        match &self.code {
            Some((CodeKind::Qr, text)) => {
                let side = if has_text { area.height.min(area.width / 2) } else { area.height.min(area.width) };
                let x = if has_text { area.x } else { area.x + (area.width - side) / 2 };
                let used = qr(text, x, area.y + (area.height - side) / 2, side, space.dpi, &mut items)?;
                area.x += used + margin;
                area.width -= used + margin;
            }
            Some((CodeKind::Code128, text)) => {
                let bars = if has_text { area.height / 2 } else { area.height };
                barcode(text, Area { y: area.y + area.height - bars, height: bars, ..area }, space.dpi, &mut items)?;
                area.height -= bars + margin;
            }
            None => {}
        }
        if has_text {
            let line_height = (area.height / self.lines.len() as i32).min(mm(6.0));
            let longest = self.lines.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(1);
            let fits = (f64::from(area.width) / (longest as f64 * LETTER_RATIO)) as i32;
            let letter = fits.min(line_height * 85 / 100);
            if letter < mm(1.6) {
                return Err(bad("De tekst past niet leesbaar op dit etiket"));
            }
            let top = area.y + (area.height - line_height * self.lines.len() as i32) / 2;
            for (i, line) in self.lines.iter().enumerate() {
                items.push(Item::Text { x: area.x, y: top + i as i32 * line_height, height: letter, text: line.clone() });
            }
        }
        Ok(Layout { items, height })
    }

    /// Een kassaticket: tekst onder elkaar, lange regels lopen door op de volgende, en de code onderaan.
    fn ticket(&self, space: Space) -> Result<Layout> {
        let mm = |mm: f64| to_dots(mm, space.dpi);
        let margin = mm(2.0);
        let width = space.width - 2 * margin;
        let letter = mm(3.0);
        let per_line = (f64::from(width) / (f64::from(letter) * LETTER_RATIO)) as usize;
        if per_line < 10 {
            return Err(bad("Het ticket is te smal"));
        }
        let mut items = vec![];
        let mut y = margin;
        for line in self.lines.iter().flat_map(|line| wrap(line, per_line)) {
            items.push(Item::Text { x: margin, y, height: letter, text: line });
            y += letter * 125 / 100;
        }
        if let Some((kind, text)) = &self.code {
            y += margin;
            let height = mm(if *kind == CodeKind::Qr { 30.0 } else { 15.0 });
            match kind {
                CodeKind::Qr => drop(qr(text, margin + (width - height.min(width)) / 2, y, height.min(width), space.dpi, &mut items)?),
                CodeKind::Code128 => barcode(text, Area { x: margin, y, width, height }, space.dpi, &mut items)?,
            }
            y += height;
        }
        Ok(Layout { items, height: y + margin })
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

pub fn to_dots(mm: f64, dpi: i32) -> i32 {
    (mm * f64::from(dpi) / MM_PER_INCH).round() as i32
}

/// Breekt een regel op spaties, of midden in een woord als dat langer is dan de regel.
fn wrap(line: &str, width: usize) -> Vec<String> {
    let mut out = vec![];
    let mut rest: Vec<char> = line.chars().collect();
    while rest.len() > width {
        let space = rest[..=width].iter().rposition(|c| *c == ' ').filter(|at| *at > 0);
        let after = rest.split_off(space.unwrap_or(width));
        out.push(rest.into_iter().collect::<String>().trim_end().to_string());
        rest = if space.is_some() { after[1..].to_vec() } else { after };
    }
    out.push(rest.into_iter().collect());
    out
}

/// Tekent een QR-code met haar witte rand binnen `side`; geeft de gebruikte breedte.
fn qr(text: &str, x: i32, y: i32, side: i32, dpi: i32, items: &mut Vec<Item>) -> Result<i32> {
    const QUIET: i32 = 4;
    let code = QrCode::new(text).map_err(|_| bad("De waarde is te lang voor een QR-code"))?;
    let count = code.width() as i32;
    let module = side / (count + 2 * QUIET);
    if module < to_dots(0.25, dpi).max(2) {
        return Err(bad("De QR-code past niet leesbaar op dit etiket"));
    }
    let offset = (side - module * count) / 2;
    let dark: Vec<bool> = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    for (row, modules) in dark.chunks(count as usize).enumerate() {
        bars(modules, |start, length| {
            items.push(Item::Bar {
                x: x + offset + start * module,
                y: y + offset + row as i32 * module,
                width: length * module,
                height: module,
            });
        });
    }
    Ok(side)
}

fn barcode(text: &str, area: Area, dpi: i32, items: &mut Vec<Item>) -> Result<()> {
    const QUIET: i32 = 10;
    // Het pakket wil vooraan een teken dat de tekenset kiest; Ɓ is set B, met alle gewone tekens.
    let code = Code128::new(format!("\u{0181}{text}")).map_err(|_| bad("Deze waarde kan niet in een barcode"))?;
    let modules: Vec<bool> = code.encode().into_iter().map(|b| b == 1).collect();
    let count = modules.len() as i32;
    let module = area.width / (count + 2 * QUIET);
    if module < to_dots(0.19, dpi).max(2) || area.height < to_dots(5.0, dpi) {
        return Err(bad("De barcode past niet leesbaar op dit etiket"));
    }
    let left = area.x + (area.width - module * count) / 2;
    bars(&modules, |start, length| {
        items.push(Item::Bar { x: left + start * module, y: area.y, width: length * module, height: area.height });
    });
    Ok(())
}

/// Voegt donkere vakjes naast elkaar samen: (begin, lengte).
fn bars(modules: &[bool], mut draw: impl FnMut(i32, i32)) {
    let mut start = None;
    for (i, dark) in modules.iter().copied().chain([false]).enumerate() {
        match (dark, start) {
            (true, None) => start = Some(i),
            (false, Some(from)) => {
                draw(from as i32, (i - from) as i32);
                start = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Een etiket van 62 op 29 mm op een labelprinter van 300 punten per duim.
    const SPACE: Space = Space { width: 732, height: Some(343), dpi: 300 };

    fn label(value: Value) -> Label {
        Label::from_json(&value).unwrap()
    }

    fn inside(layout: &Layout, width: i32) {
        for item in &layout.items {
            let (x, y, w, h) = match item {
                Item::Bar { x, y, width, height } => (*x, *y, *width, *height),
                Item::Text { x, y, height, text } => {
                    (*x, *y, (text.chars().count() as f64 * f64::from(*height) * LETTER_RATIO) as i32, *height)
                }
            };
            assert!(x >= 0 && y >= 0 && w > 0 && x + w <= width && y + h <= layout.height, "{item:?}");
        }
    }

    #[test]
    fn alles_past_op_het_etiket() {
        for code in [
            json!(null),
            json!({ "type": "qr", "value": "https://app.voorbeeld.be/p/123" }),
            json!({ "type": "code128", "value": "MONTUUR-12345" }),
        ] {
            for lines in [json!([]), json!(["Montuur 123"]), json!(["Zoë Voorbeeld", "Montuur 123", "€ 199,00"])] {
                if code.is_null() && lines == json!([]) {
                    continue;
                }
                let label = label(json!({ "lines": lines, "code": code }));
                let layout = label.layout(SPACE).unwrap();
                inside(&layout, SPACE.width);
                assert_eq!(layout.items.iter().filter(|i| matches!(i, Item::Text { .. })).count(), lines.as_array().unwrap().len());
                assert_eq!(layout.items.iter().any(|i| matches!(i, Item::Bar { .. })), !code.is_null());
                inside(&label.layout(Space { height: None, width: 576, dpi: 203 }).unwrap(), 576);
            }
        }
    }

    #[test]
    fn balkjes_zijn_hele_punten_en_de_code_klopt() {
        let layout = label(json!({ "code": { "type": "code128", "value": "AB" } })).layout(SPACE).unwrap();
        let bars: Vec<(i32, i32)> =
            layout.items.iter().map(|i| if let Item::Bar { x, width, .. } = i { (*x, *width) } else { panic!() }).collect();
        // Start B (2-1-1-2-1-4), A (1-1-1-3-2-3), B (1-3-1-1-2-3), controle 102, stop (2-3-3-1-1-1-2).
        let module = bars[0].1 / 2;
        let mut widths = vec![];
        for (i, (x, width)) in bars.iter().enumerate() {
            widths.push(width / module);
            if let Some((next, _)) = bars.get(i + 1) {
                widths.push((next - x - width) / module);
            }
            assert_eq!(width % module, 0);
        }
        assert_eq!(widths[..18], [2, 1, 1, 2, 1, 4, 1, 1, 1, 3, 2, 3, 1, 3, 1, 1, 2, 3]);
        assert_eq!(widths[widths.len() - 7..], [2, 3, 3, 1, 1, 1, 2]);
    }

    #[test]
    fn wat_niet_leesbaar_past_wordt_geweigerd() {
        let long = "x".repeat(120);
        for (value, part) in [
            (json!({ "lines": [long] }), "tekst past niet"),
            (json!({ "lines": vec!["regel"; 30] }), "tekst past niet"),
            (json!({ "code": { "type": "code128", "value": long } }), "barcode past niet"),
            (json!({ "lines": ["a"], "code": { "type": "qr", "value": long.repeat(2) } }), "QR-code past niet"),
        ] {
            let error = label(value).layout(Space { height: Some(177), ..SPACE }).unwrap_err();
            assert!(error.message.contains(part), "{}", error.message);
        }
        for value in [
            json!({}),
            json!({ "lines": [" "] }),
            json!({ "lines": "x" }),
            json!({ "lines": [1] }),
            json!({ "lines": ["a\nb"] }),
            json!({ "code": { "type": "ean", "value": "1" } }),
            json!({ "code": { "type": "qr", "value": "" } }),
            json!({ "code": { "type": "code128", "value": "é" } }),
        ] {
            assert_eq!(Label::from_json(&value).unwrap_err().code, "bad-request", "{value}");
        }
    }

    #[test]
    fn ticket_breekt_lange_regels_en_wordt_langer() {
        assert_eq!(wrap("een twee drie", 8), ["een twee", "drie"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4), [""]);
        let space = Space { height: None, width: 576, dpi: 203 };
        let height = |lines: usize| label(json!({ "lines": vec!["Consultatie 45,00"; lines] })).layout(space).unwrap().height;
        assert!(height(20) > height(2) * 4);
    }
}
