//! PC/SC: de dienst van het besturingssysteem die met kaartlezers praat (WinSCard, PCSC.framework, pcsc-lite).

use super::card::Card;
use crate::error::{scard, EidError, PcscError, Result};
use pcsc::{Context, Disposition, Error, Protocol, Protocols, ReaderState, Scope, ShareMode, State};
use std::ffi::{CStr, CString};
use std::sync::Mutex;
use std::time::Duration;

/// Bits van de toestand van een lezer; de hoge 16 bits zijn een teller van kaartwissels.
pub mod state {
    pub const UNAWARE: u32 = 0x0000;
    pub const CHANGED: u32 = 0x0002;
    pub const UNKNOWN: u32 = 0x0004;
    pub const UNAVAILABLE: u32 = 0x0008;
    pub const PRESENT: u32 = 0x0020;
}

pub type PcscResult<T> = std::result::Result<T, PcscError>;

pub struct ReaderStatus {
    pub state: u32,
    pub atr: Vec<u8>,
}

/// Wat we van PC/SC nodig hebben; ook nagebootst in mock.rs.
pub trait Backend: Send + Sync {
    fn list_readers(&self) -> PcscResult<Vec<String>>;
    /// Wacht tot de toestand van een lezer afwijkt van de opgegeven toestand; `None` = time-out.
    fn wait_for_change(&self, known: &[(String, u32)], timeout: Duration) -> PcscResult<Option<Vec<ReaderStatus>>>;
    /// Verbindt met de kaart en voert `operation` uit, eventueel in een transactie.
    fn with_card(&self, reader: &str, transaction: bool, operation: &mut dyn FnMut(&dyn Card) -> Result<()>) -> Result<()>;
}

/// Twee contexten: de monitor blokkeert op de ene, kaartoperaties gaan via de andere.
#[derive(Default)]
pub struct NativeBackend {
    monitor: Mutex<Option<Context>>,
    card: Mutex<Option<Context>>,
}

fn err(function: &'static str) -> impl Fn(Error) -> PcscError {
    move |error| PcscError::new(function, error as u32)
}

/// Naam van een lezer als tekst. Windows geeft de ANSI-tekenset; tekens buiten ASCII lezen we als Latin-1.
fn display_name(name: &CStr) -> String {
    match name.to_str() {
        Ok(text) => text.into(),
        Err(_) => name.to_bytes().iter().map(|b| char::from(*b)).collect(),
    }
}

/// Zoekt de originele naam (bytes) van een lezer op.
fn native_name(context: &Context, name: &str) -> PcscResult<CString> {
    if name.is_ascii() {
        return CString::new(name).map_err(|_| PcscError::new("SCardConnect", scard::E_UNKNOWN_READER));
    }
    let names = context.list_readers_owned().map_err(err("SCardListReaders"))?;
    names.into_iter().find(|n| display_name(n) == name).ok_or_else(|| PcscError::new("SCardConnect", scard::E_UNKNOWN_READER))
}

/// Voert een operatie uit; is de PC/SC-dienst weg, dan één keer opnieuw met een verse context.
fn with_context<T>(slot: &Mutex<Option<Context>>, operation: impl Fn(&Context) -> PcscResult<T>) -> PcscResult<T> {
    let mut retried = false;
    loop {
        let context = {
            let mut slot = crate::util::lock(slot);
            match &*slot {
                Some(context) => Ok(context.clone()),
                None => Context::establish(Scope::User).map_err(err("SCardEstablishContext")).inspect(|c| *slot = Some(c.clone())),
            }
        };
        match context.and_then(|c| operation(&c)) {
            Err(e) if e.service_gone() && !retried => {
                *crate::util::lock(slot) = None;
                retried = true;
            }
            result => return result,
        }
    }
}

impl Backend for NativeBackend {
    fn list_readers(&self) -> PcscResult<Vec<String>> {
        let result = with_context(&self.card, |c| c.list_readers_owned().map_err(err("SCardListReaders")));
        match result {
            Ok(names) => Ok(names.iter().map(|n| display_name(n)).collect()),
            // Geen lezers, of (Windows) de dienst draait niet omdat er nog nooit een lezer was.
            Err(e) if [scard::E_NO_READERS_AVAILABLE, scard::E_NO_SERVICE, scard::E_SERVICE_STOPPED].contains(&e.code) => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    fn wait_for_change(&self, known: &[(String, u32)], timeout: Duration) -> PcscResult<Option<Vec<ReaderStatus>>> {
        with_context(&self.monitor, |context| {
            let mut states = Vec::new();
            for (name, state) in known {
                // from_bits_retain: de teller in de hoge bits moet mee, anders meldt Windows altijd een wijziging.
                #[allow(clippy::useless_conversion)] // DWORD is op Linux 64 bits, elders 32
                states.push(ReaderState::new(native_name(context, name)?, State::from_bits_retain((*state).into())));
            }
            let full_state = |s: &ReaderState| {
                #[allow(clippy::unnecessary_cast)]
                let bits = s.event_state().bits() as u32;
                (bits & 0xffff) | (s.event_count() << 16)
            };
            match context.get_status_change(timeout, &mut states) {
                Ok(()) => {}
                // Een implementatie kan een time-out geven terwijl er toch iets veranderde.
                Err(Error::Timeout) if states.iter().any(|s| full_state(s) & state::CHANGED != 0) => {}
                Err(Error::Timeout) => return Ok(None),
                Err(e) => return Err(err("SCardGetStatusChange")(e)),
            }
            Ok(Some(states.iter().map(|s| ReaderStatus { state: full_state(s), atr: s.atr().to_vec() }).collect()))
        })
    }

    fn with_card(&self, reader: &str, transaction: bool, operation: &mut dyn FnMut(&dyn Card) -> Result<()>) -> Result<()> {
        let mut card = with_context(&self.card, |context| {
            context.connect(&native_name(context, reader)?, ShareMode::Shared, Protocols::ANY).map_err(err("SCardConnect"))
        })?;
        let protocol = match card.status2_owned().ok().and_then(|s| s.protocol2()) {
            Some(Protocol::T0) => 1,
            _ => 2,
        };
        let result = if transaction {
            match card.transaction() {
                Ok(tx) => {
                    let result = operation(&NativeCard { card: &tx, protocol });
                    let _ = tx.end(Disposition::LeaveCard);
                    result
                }
                Err(e) => Err(err("SCardBeginTransaction")(e).into()),
            }
        } else {
            operation(&NativeCard { card: &card, protocol })
        };
        // Zonder dit zou de kaart gereset worden als `card` uit beeld gaat.
        let _ = card.disconnect(Disposition::LeaveCard);
        result
    }
}

struct NativeCard<'a> {
    card: &'a pcsc::Card,
    protocol: u32,
}

impl Card for NativeCard<'_> {
    fn transmit(&self, command: &[u8]) -> Result<Vec<u8>> {
        let mut buffer = [0u8; 258 + 16];
        let response = self.card.transmit(command, &mut buffer).map_err(err("SCardTransmit"));
        Ok(response.map_err(EidError::from)?.to_vec())
    }
    fn protocol(&self) -> u32 {
        self.protocol
    }
}
