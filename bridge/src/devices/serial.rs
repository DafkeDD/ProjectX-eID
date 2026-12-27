//! Een toestel op een COM-poort (RS-232, ook via een USB-kabel).

use super::{tonoref, Link, Model, SerialSettings, MAX_MESSAGE_BYTES};
use serialport::{DataBits, ErrorKind, Parity, SerialPort, StopBits};
use std::time::{Duration, Instant};

/// Zo lang stilte = het bericht is af. Werkt voor elk toestel, zonder zijn eindtekens te kennen.
const SILENCE: Duration = Duration::from_millis(300);
/// Van een Tonoref kennen we het einde: hapert de lijn midden in een meting, dan wachten we wat langer.
const SILENCE_UNFINISHED: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(2);

pub fn run(settings: &SerialSettings, link: &Link) {
    while !link.stopped() {
        let problem = match open(settings) {
            Ok(mut port) => {
                link.set_state(Ok(()));
                match listen(&mut *port, link) {
                    Ok(()) => return,
                    Err(e) => format!("verbinding met {} verbroken ({e})", settings.port),
                }
            }
            Err(e) => explain(&settings.port, &e),
        };
        link.set_state(Err(problem));
        link.pause(RETRY);
    }
}

fn open(s: &SerialSettings) -> serialport::Result<Box<dyn SerialPort>> {
    let mut port = serialport::new(&s.port, s.baud)
        .data_bits(if s.data_bits == 7 { DataBits::Seven } else { DataBits::Eight })
        .stop_bits(if s.stop_bits == 2 { StopBits::Two } else { StopBits::One })
        .parity(match s.parity.as_str() {
            "even" => Parity::Even,
            "odd" => Parity::Odd,
            _ => Parity::None,
        })
        .timeout(Duration::from_millis(50))
        .open()?;
    // Niet elke (virtuele) poort heeft deze lijnen; lezen lukt dan ook zonder.
    let _ = port.write_data_terminal_ready(s.ready);
    let _ = port.write_request_to_send(s.ready);
    Ok(port)
}

fn explain(port: &str, error: &serialport::Error) -> String {
    match error.kind() {
        ErrorKind::NoDevice | ErrorKind::Io(std::io::ErrorKind::NotFound) => format!("{port} bestaat niet. Zit de kabel in de pc?"),
        ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => format!("{port} is bezet door een ander programma"),
        _ => format!("{port} openen lukt niet ({error})"),
    }
}

/// Leest tot het toestel weggehaald wordt (`Ok`) of de verbinding wegvalt (`Err`).
fn listen(port: &mut dyn SerialPort, link: &Link) -> std::io::Result<()> {
    let mut received = Vec::new();
    let mut last = Instant::now();
    let mut buffer = [0u8; 1024];
    while !link.stopped() {
        match port.read(&mut buffer) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                received.extend_from_slice(&buffer[..n]);
                last = Instant::now();
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
        let unfinished = link.model == Model::Tonoref && !tonoref::complete(&received);
        let silence = if unfinished { SILENCE_UNFINISHED } else { SILENCE };
        if !received.is_empty() && (last.elapsed() >= silence || received.len() >= MAX_MESSAGE_BYTES) {
            link.message(&received, None);
            received.clear();
        }
    }
    Ok(())
}
