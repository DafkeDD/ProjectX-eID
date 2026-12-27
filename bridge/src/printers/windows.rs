//! Afdrukken via het stuurprogramma van Windows, zodat elk merk werkt. Een PDF wordt in het geheugen getekend met
//! de PDF-lezer van Windows zelf; er komt niets op schijf (Windows wist zijn wachtrij na het afdrukken).

use super::label::{to_dots, Item, Label, Space};
use super::{Choice, Duplex, Job, Kind, Medium, Options, Printer, Spooler};
use crate::error::{EidError, Result};
use std::ffi::c_void;
use std::path::Path;
use windows::core::{Error, GUID, PCWSTR, PWSTR};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{ERROR_INVALID_PRINTER_NAME, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::Storage::Xps::*;

/// Scherp genoeg voor kleine letters, en een A4 blijft onder 70 MB geheugen.
const MAX_PDF_DPI: i32 = 400;
/// `PdfPage.Size` telt in 1/96 inch.
const PDF_UNITS_PER_INCH: f64 = 96.0;
/// `BitmapEncoder.BmpEncoderId`.
const BMP: GUID = GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);
const BMP_FILE_HEADER: usize = 14;
/// Elke letter is even breed, zoals `label.rs` verwacht; staat op elke Windows.
const FONT: &str = "Consolas";
/// Naam in de wachtrij van Windows: zegt niets over de inhoud.
const JOB_NAME: &str = "Dafke eID";

pub struct WindowsSpooler;

impl Spooler for WindowsSpooler {
    fn printers(&self) -> Result<Vec<Printer>> {
        let failed = |e: Error| EidError::internal(format!("Kan de printers niet opvragen: {}", e.message()));
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut needed, mut count) = (0, 0);
        // De eerste oproep geeft alleen de nodige grootte.
        let first = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut needed, &mut count) };
        if needed == 0 {
            return first.map(|()| vec![]).map_err(failed);
        }
        let mut buffer = Buffer::new(needed);
        unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, Some(buffer.bytes()), &mut needed, &mut count) }.map_err(failed)?;
        let default = default_printer();
        let infos = unsafe { std::slice::from_raw_parts(buffer.0.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize) };
        let names = infos.iter().filter_map(|info| unsafe { info.pPrinterName.to_string() }.ok());
        Ok(names.map(|name| Printer { is_default: default.as_deref() == Some(&name), name }).collect())
    }

    fn options(&self, printer: &str) -> Result<Options> {
        let printer = Opened::open(printer)?;
        Ok(Options {
            trays: printer.choices(DC_BINS, DC_BINNAMES, 24),
            papers: printer.choices(DC_PAPERS, DC_PAPERNAMES, 64),
            duplex: unsafe { DeviceCapabilitiesW(printer.name(), PCWSTR::null(), DC_DUPLEX, None, None) } == 1,
        })
    }

    fn print(&self, kind: &Kind, job: &Job, copies: u32) -> Result<()> {
        print_to(kind, job, copies, None)
    }
}

/// `output`: naar een bestand in plaats van naar de poort van de printer; alleen voor de tests.
fn print_to(kind: &Kind, job: &Job, copies: u32, output: Option<&Path>) -> Result<()> {
    let printer = Opened::open(&kind.printer)?;
    printer.check_ready()?;
    match (job, kind.medium) {
        (Job::Pdf(data), _) => print_pdf(&printer, kind, data, copies, output),
        (Job::Label(label), Medium::Label { width, height }) => {
            let mut mode = printer.mode(kind, Some((width, height)))?;
            let dc = printer.start(&mut mode)?;
            let (dpi_x, dpi_y) = dc.dpi();
            let (needed_x, needed_y) = (to_dots(width - 1.0, dpi_x), to_dots(height - 1.0, dpi_y));
            if dc.caps(PHYSICALWIDTH) < needed_x || dc.caps(PHYSICALHEIGHT) < needed_y {
                return Err(failed("het papier dat bij de printer is ingesteld, is kleiner dan het etiket"));
            }
            let space = Space { width: to_dots(width, dpi_x), height: Some(to_dots(height, dpi_y)), dpi: dpi_x };
            print_label(&dc, label, space, (dc.caps(PHYSICALOFFSETX), dc.caps(PHYSICALOFFSETY)), copies, output)
        }
        (Job::Label(label), Medium::Ticket { width }) => {
            // Eerst de lengte berekenen, dan pas het papier kiezen.
            let mut mode = printer.mode(kind, None)?;
            let dc = printer.start(&mut mode)?;
            let dpi = dc.dpi().0;
            let space = Space { width: to_dots(width, dpi).min(dc.caps(HORZRES)), height: None, dpi };
            let length = f64::from(label.layout(space)?.height) * 25.4 / f64::from(dpi);
            drop(dc);
            let mut mode = printer.mode(kind, Some((width, length)))?;
            let dc = printer.start(&mut mode)?;
            let space = Space { width: space.width.min(dc.caps(HORZRES)), ..space };
            print_label(&dc, label, space, (0, 0), copies, output)
        }
        (Job::Label(_), Medium::Document) => Err(EidError::internal("Verkeerd soort opdracht")),
    }
}

fn print_pdf(printer: &Opened, kind: &Kind, data: &[u8], copies: u32, output: Option<&Path>) -> Result<()> {
    let pdf = open_pdf(data).map_err(|_| EidError::new("bad-request", "De PDF is beschadigd of beveiligd"))?;
    let render_failed = |e: Error| failed(&format!("de PDF kan niet getekend worden ({})", e.message()));
    let pages = pdf.PageCount().map_err(render_failed)?;
    if pages == 0 {
        return Err(EidError::new("bad-request", "De PDF heeft geen pagina's"));
    }
    let mut mode = printer.mode(kind, None)?;
    let dc = printer.start(&mut mode)?;
    dc.document(output, || {
        for _ in 0..copies {
            for index in 0..pages {
                let page = pdf.GetPage(index).map_err(render_failed)?;
                let size = page.Size().map_err(render_failed)?;
                let (width, height) = (f64::from(size.Width) / PDF_UNITS_PER_INCH, f64::from(size.Height) / PDF_UNITS_PER_INCH);
                mode.set_landscape(width > height);
                if unsafe { ResetDCW(dc.0, mode.as_ptr()) }.is_invalid() {
                    return Err(failed("de printer weigert de instellingen"));
                }
                let (dpi_x, dpi_y) = dc.dpi();
                let paper = (dc.caps(PHYSICALWIDTH), dc.caps(PHYSICALHEIGHT));
                let full = (width * f64::from(dpi_x), height * f64::from(dpi_y));
                // Op ware grootte, en alleen kleiner als het papier kleiner is.
                let scale = (f64::from(paper.0) / full.0).min(f64::from(paper.1) / full.1).min(1.0);
                let target = ((full.0 * scale).round() as i32, (full.1 * scale).round() as i32);
                let options = PdfPageRenderOptions::new().map_err(render_failed)?;
                let sharpness = f64::from(dpi_x.min(MAX_PDF_DPI)) * scale;
                let bitmap = (|| {
                    options.SetBitmapEncoderId(BMP)?;
                    options.SetDestinationWidth((width * sharpness).round().max(1.0) as u32)?;
                    options.SetDestinationHeight((height * sharpness).round().max(1.0) as u32)?;
                    options.SetIsIgnoringHighContrast(true)?;
                    let stream = InMemoryRandomAccessStream::new()?;
                    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
                    read_all(&stream)
                })()
                .map_err(render_failed)?;
                let (x, y) = ((paper.0 - target.0) / 2 - dc.caps(PHYSICALOFFSETX), (paper.1 - target.1) / 2 - dc.caps(PHYSICALOFFSETY));
                dc.page(|| dc.bitmap(&bitmap, x, y, target))?;
            }
        }
        Ok(())
    })
}

fn print_label(dc: &Dc, label: &Label, space: Space, offset: (i32, i32), copies: u32, output: Option<&Path>) -> Result<()> {
    let layout = label.layout(space)?;
    dc.document(output, || {
        for _ in 0..copies {
            dc.page(|| layout.items.iter().try_for_each(|item| dc.item(item, offset)))?;
        }
        Ok(())
    })
}

fn open_pdf(data: &[u8]) -> windows::core::Result<PdfDocument> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(data)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    writer.DetachStream()?;
    PdfDocument::LoadFromStreamAsync(&stream)?.join()
}

fn read_all(stream: &InMemoryRandomAccessStream) -> windows::core::Result<Vec<u8>> {
    let size = stream.Size()?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size as u32)?.join()?;
    let mut data = vec![0; size as usize];
    reader.ReadBytes(&mut data)?;
    Ok(data)
}

fn default_printer() -> Option<String> {
    let mut length = 0;
    unsafe {
        let _ = GetDefaultPrinterW(None, &mut length);
        let mut name = vec![0u16; length as usize + 1];
        GetDefaultPrinterW(Some(PWSTR(name.as_mut_ptr())), &mut length).as_bool().then(|| from_wide(&name))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn from_wide(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}

fn missing() -> EidError {
    EidError::new("printer-missing", "De ingestelde printer bestaat niet meer op deze pc")
}

fn failed(why: &str) -> EidError {
    EidError::new("print-failed", format!("Afdrukken mislukt: {why}"))
}

/// Geheugen voor de lijsten van Windows, uitgelijnd voor de structuren die erin staan.
struct Buffer(Vec<u64>);

impl Buffer {
    fn new(bytes: u32) -> Self {
        Self(vec![0; (bytes as usize).div_ceil(8)])
    }

    fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.0.len() * 8) }
    }
}

/// De instellingen van één opdracht; achter `DEVMODEW` staan nog gegevens van het stuurprogramma zelf.
struct Mode(Buffer);

impl Mode {
    fn as_ptr(&self) -> *const DEVMODEW {
        self.0 .0.as_ptr().cast()
    }

    fn get(&mut self) -> &mut DEVMODEW {
        unsafe { &mut *self.0 .0.as_mut_ptr().cast::<DEVMODEW>() }
    }

    fn set_landscape(&mut self, landscape: bool) {
        let mode = self.get();
        mode.dmFields |= DM_ORIENTATION;
        mode.Anonymous1.Anonymous1.dmOrientation = if landscape { 2 } else { 1 };
    }
}

struct Opened {
    handle: PRINTER_HANDLE,
    name: Vec<u16>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = unsafe { ClosePrinter(self.handle) };
    }
}

impl Opened {
    fn open(name: &str) -> Result<Self> {
        let name = wide(name);
        let mut handle = PRINTER_HANDLE::default();
        unsafe { OpenPrinterW(PCWSTR(name.as_ptr()), &mut handle, None) }.map_err(|e| {
            if e.code() == ERROR_INVALID_PRINTER_NAME.to_hresult() {
                missing()
            } else {
                EidError::new("printer-offline", format!("De printer is niet bereikbaar: {}", e.message()))
            }
        })?;
        Ok(Self { handle, name })
    }

    fn name(&self) -> PCWSTR {
        PCWSTR(self.name.as_ptr())
    }

    /// Anders blijft de opdracht stil in de wachtrij staan en denkt de website dat het gelukt is.
    fn check_ready(&self) -> Result<()> {
        let mut needed = 0;
        let _ = unsafe { GetPrinterW(self.handle, 2, None, &mut needed) };
        let mut buffer = Buffer::new(needed.max(size_of::<PRINTER_INFO_2W>() as u32));
        unsafe { GetPrinterW(self.handle, 2, Some(buffer.bytes()), &mut needed) }.map_err(|e| failed(&e.message()))?;
        let info = unsafe { &*buffer.0.as_ptr().cast::<PRINTER_INFO_2W>() };
        let problem = if info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0
            || info.Status & (PRINTER_STATUS_OFFLINE | PRINTER_STATUS_NOT_AVAILABLE) != 0
        {
            "De printer staat uit of is niet verbonden"
        } else if info.Status & PRINTER_STATUS_PAUSED != 0 {
            "De printer staat op pauze"
        } else if info.Status & PRINTER_STATUS_PAPER_OUT != 0 {
            "Het papier van de printer is op"
        } else if info.Status & (PRINTER_STATUS_PAPER_JAM | PRINTER_STATUS_DOOR_OPEN) != 0 {
            "Er zit papier vast in de printer of de klep staat open"
        } else if info.Status & (PRINTER_STATUS_ERROR | PRINTER_STATUS_USER_INTERVENTION) != 0 {
            "De printer meldt een fout"
        } else {
            return Ok(());
        };
        Err(EidError::new("printer-offline", problem))
    }

    /// Lades of papierformaten: nummers en namen (van `length` tekens) in twee gelijke lijsten.
    fn choices(&self, ids: PRINTER_DEVICE_CAPABILITIES, names: PRINTER_DEVICE_CAPABILITIES, length: usize) -> Vec<Choice> {
        let ask = |what, output| unsafe { DeviceCapabilitiesW(self.name(), PCWSTR::null(), what, output, None) };
        let count = ask(ids, None).max(0) as usize;
        if count == 0 || ask(names, None) != count as i32 {
            return vec![];
        }
        let (mut numbers, mut texts) = (vec![0u16; count], vec![0u16; count * length]);
        ask(ids, Some(PWSTR(numbers.as_mut_ptr())));
        ask(names, Some(PWSTR(texts.as_mut_ptr())));
        let choices = numbers.into_iter().zip(texts.chunks(length));
        choices.map(|(id, name)| Choice { id, name: from_wide(name) }).filter(|c| !c.name.is_empty()).collect()
    }

    /// De instellingen van de printer, met die van dit soort document erover. `size` in mm.
    fn mode(&self, kind: &Kind, size: Option<(f64, f64)>) -> Result<Mode> {
        let refused = || failed("de printer weigert de instellingen");
        let ask = |output, input, flags: DEVMODE_FIELD_FLAGS| unsafe {
            DocumentPropertiesW(None, self.handle, self.name(), output, input, flags.0)
        };
        let bytes = u32::try_from(ask(None, None, DEVMODE_FIELD_FLAGS(0))).map_err(|_| refused())?;
        let mut mode = Mode(Buffer::new(bytes.max(size_of::<DEVMODEW>() as u32)));
        if ask(Some(mode.get()), None, DM_OUT_BUFFER) < 0 {
            return Err(refused());
        }
        let settings = mode.get();
        let paper = unsafe { &mut settings.Anonymous1.Anonymous1 };
        if let Some(tray) = kind.tray {
            settings.dmFields |= DM_DEFAULTSOURCE;
            paper.dmDefaultSource = tray as i16;
        }
        if let Some(id) = kind.paper {
            settings.dmFields |= DM_PAPERSIZE;
            settings.dmFields &= !(DM_PAPERLENGTH | DM_PAPERWIDTH);
            paper.dmPaperSize = id as i16;
        } else if let Some((width, height)) = size {
            settings.dmFields |= DM_PAPERSIZE | DM_PAPERLENGTH | DM_PAPERWIDTH | DM_ORIENTATION;
            paper.dmOrientation = 1;
            paper.dmPaperSize = DMPAPER_USER as i16;
            paper.dmPaperWidth = (width * 10.0).round() as i16;
            paper.dmPaperLength = (height * 10.0).ceil().min(f64::from(i16::MAX)) as i16;
        }
        // We drukken de exemplaren zelf na elkaar af; een standaardaantal van de printer mag daar niet bij komen.
        settings.dmFields |= DM_COPIES;
        paper.dmCopies = 1;
        if kind.duplex != Duplex::Default {
            settings.dmFields |= DM_DUPLEX;
            settings.dmDuplex = match kind.duplex {
                Duplex::LongEdge => DMDUP_VERTICAL,
                Duplex::ShortEdge => DMDUP_HORIZONTAL,
                _ => DMDUP_SIMPLEX,
            };
        }
        // Het stuurprogramma kijkt na of alles samen kan.
        let pointer = mode.get() as *mut DEVMODEW;
        if ask(Some(pointer), Some(pointer.cast_const()), DM_IN_BUFFER | DM_OUT_BUFFER) < 0 {
            return Err(refused());
        }
        Ok(mode)
    }

    fn start(&self, mode: &mut Mode) -> Result<Dc> {
        let dc = unsafe { CreateDCW(PCWSTR::null(), self.name(), PCWSTR::null(), Some(mode.as_ptr())) };
        if dc.is_invalid() {
            return Err(failed("de printer antwoordt niet"));
        }
        Ok(Dc(dc))
    }
}

/// Het blad waarop we tekenen.
struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

impl Dc {
    fn caps(&self, index: GET_DEVICE_CAPS_INDEX) -> i32 {
        unsafe { GetDeviceCaps(Some(self.0), index) }
    }

    fn dpi(&self) -> (i32, i32) {
        (self.caps(LOGPIXELSX).max(1), self.caps(LOGPIXELSY).max(1))
    }

    /// Eén opdracht in de wachtrij; gaat er iets mis, dan wordt ze in haar geheel geschrapt.
    fn document(&self, output: Option<&Path>, pages: impl FnOnce() -> Result<()>) -> Result<()> {
        let name = wide(JOB_NAME);
        let file = output.map(|path| wide(&path.to_string_lossy()));
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(name.as_ptr()),
            lpszOutput: file.as_ref().map_or(PCWSTR::null(), |file| PCWSTR(file.as_ptr())),
            ..Default::default()
        };
        if unsafe { StartDocW(self.0, &info) } <= 0 {
            return Err(failed("de printer weigert de opdracht"));
        }
        if let Err(e) = pages() {
            unsafe { AbortDoc(self.0) };
            return Err(e);
        }
        if unsafe { EndDoc(self.0) } <= 0 {
            return Err(failed("de printer weigert de opdracht"));
        }
        Ok(())
    }

    fn page(&self, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        if unsafe { StartPage(self.0) } <= 0 {
            return Err(failed("de printer neemt geen blad aan"));
        }
        draw()?;
        if unsafe { EndPage(self.0) } <= 0 {
            return Err(failed("de printer neemt geen blad aan"));
        }
        Ok(())
    }

    /// Tekent een BMP-bestand op ware plaats en grootte.
    fn bitmap(&self, bmp: &[u8], x: i32, y: i32, (width, height): (i32, i32)) -> Result<()> {
        let number = |at: usize| bmp.get(at..at + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let parts = (number(10), number(BMP_FILE_HEADER + 4), number(BMP_FILE_HEADER + 8));
        let (Some(start), Some(source_width), Some(source_height)) = parts else { return Err(failed("lege pagina")) };
        let (Some(header), Some(pixels)) = (bmp.get(BMP_FILE_HEADER..start as usize), bmp.get(start as usize..)) else {
            return Err(failed("lege pagina"));
        };
        // Kopie, omdat Windows de kop op een veelvoud van 4 verwacht.
        let mut info = Buffer::new(header.len().max(size_of::<BITMAPINFO>()) as u32);
        info.bytes()[..header.len()].copy_from_slice(header);
        let drawn = unsafe {
            SetStretchBltMode(self.0, HALFTONE);
            StretchDIBits(
                self.0,
                x,
                y,
                width,
                height,
                0,
                0,
                source_width,
                source_height.abs(),
                Some(pixels.as_ptr().cast::<c_void>()),
                info.0.as_ptr().cast::<BITMAPINFO>(),
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if drawn == 0 {
            return Err(failed("de printer neemt de pagina niet aan"));
        }
        Ok(())
    }

    fn item(&self, item: &Item, (left, top): (i32, i32)) -> Result<()> {
        let ok = match item {
            Item::Bar { x, y, width, height } => {
                let (x, y) = (x - left, y - top);
                let area = RECT { left: x, top: y, right: x + width, bottom: y + height };
                unsafe { FillRect(self.0, &area, HBRUSH(GetStockObject(BLACK_BRUSH).0)) != 0 }
            }
            Item::Text { x, y, height, text } => {
                let (face, text) = (wide(FONT), text.encode_utf16().collect::<Vec<_>>());
                unsafe {
                    let font = CreateFontW(
                        -height,
                        0,
                        0,
                        0,
                        FW_NORMAL.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        DEFAULT_QUALITY,
                        u32::from(FIXED_PITCH.0),
                        PCWSTR(face.as_ptr()),
                    );
                    let previous = SelectObject(self.0, font.into());
                    SetBkMode(self.0, TRANSPARENT);
                    let drawn = text.is_empty() || TextOutW(self.0, x - left, y - top, &text).as_bool();
                    SelectObject(self.0, previous);
                    let _ = DeleteObject(font.into());
                    drawn
                }
            }
        };
        ok.then_some(()).ok_or_else(|| failed("de printer neemt het etiket niet aan"))
    }
}

/// Met de PDF-printer die in Windows zit: het resultaat is een bestand dat we opnieuw kunnen openen.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PDF_PRINTER: &str = "Microsoft Print to PDF";

    fn kind(medium: Medium) -> Kind {
        Kind { name: "Test".into(), medium, printer: PDF_PRINTER.into(), tray: None, paper: Some(9), duplex: Duplex::Default }
    }

    /// Aantal pagina's, grootte van de eerste in mm, en welk deel ervan niet wit is.
    fn inspect(file: &Path) -> (u32, i32, i32, f64) {
        // De PDF-printer schrijft het bestand na het einde van de opdracht.
        let mut opened = None;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            opened = std::fs::read(file).ok().and_then(|data| open_pdf(&data).ok());
            if opened.is_some() {
                break;
            }
        }
        let pdf = opened.expect("geen leesbare PDF gekregen");
        let page = pdf.GetPage(0).unwrap();
        let mm = |size: f32| (f64::from(size) / PDF_UNITS_PER_INCH * 25.4).round() as i32;
        let options = PdfPageRenderOptions::new().unwrap();
        options.SetBitmapEncoderId(BMP).unwrap();
        let stream = InMemoryRandomAccessStream::new().unwrap();
        page.RenderWithOptionsToStreamAsync(&stream, &options).unwrap().join().unwrap();
        let bmp = read_all(&stream).unwrap();
        let start = u32::from_le_bytes(bmp[10..14].try_into().unwrap()) as usize;
        let pixels = bmp[start..].as_chunks::<4>().0;
        let count = pixels.len() as f64;
        let dark = pixels.iter().filter(|p| p[0] < 128).count() as f64;
        let size = page.Size().unwrap();
        (pdf.PageCount().unwrap(), mm(size.Width), mm(size.Height), dark / count)
    }

    #[test]
    fn printer_van_windows() {
        let spooler = WindowsSpooler;
        assert!(spooler.printers().unwrap().iter().any(|p| p.name == PDF_PRINTER), "{PDF_PRINTER} ontbreekt");
        let options = spooler.options(PDF_PRINTER).unwrap();
        assert!(options.papers.iter().any(|p| p.id == 9 && p.name.contains("A4")));
        assert_eq!(spooler.options("Bestaat niet").err().unwrap().code, "printer-missing");

        let dir = std::env::temp_dir().join(format!("dafke-eid-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("document.pdf");
        print_to(&kind(Medium::Document), &Job::Pdf(&super::super::test_pdf("Test")), 2, Some(&file)).unwrap();
        let (pages, width, height, dark) = inspect(&file);
        assert_eq!((pages, width, height), (2, 210, 297));
        assert!(dark > 0.001 && dark < 0.1, "{dark}");

        let label = Label::from_json(&json!({ "lines": ["Montuur 123"], "code": { "type": "qr", "value": "123" } })).unwrap();
        for medium in [Medium::Label { width: 62.0, height: 29.0 }, Medium::Ticket { width: 80.0 }] {
            let file = dir.join(format!("{medium:?}.pdf").replace([' ', ':', '{', '}'], ""));
            print_to(&kind(medium), &Job::Label(&label), 1, Some(&file)).unwrap();
            let (pages, _, _, dark) = inspect(&file);
            assert!(pages == 1 && dark > 0.001 && dark < 0.1, "{medium:?}: {pages} {dark}");
        }

        let broken = print_to(&kind(Medium::Document), &Job::Pdf(b"%PDF-1.4 stuk"), 1, Some(&dir.join("x.pdf")));
        assert_eq!(broken.unwrap_err().code, "bad-request");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
