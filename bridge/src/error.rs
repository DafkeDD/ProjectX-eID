//! Vaste foutcodes, dezelfde als in `packages/eid/src/core/errors.ts` (publiek bridge-protocol:
//! nooit hernoemen), en de vertaling van PC/SC-fouten.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidError {
    pub code: &'static str,
    pub message: String,
    /// Bij `pin-incorrect` en `pin-blocked`: resterende pogingen.
    pub tries_left: Option<u8>,
}

pub type Result<T> = std::result::Result<T, EidError>;

impl EidError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), tries_left: None }
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid-data", message)
    }
    pub fn tries(mut self, tries: u8) -> Self {
        self.tries_left = Some(tries);
        self
    }
}

impl fmt::Display for EidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// PC/SC-foutcodes (als unsigned 32-bit getal), gelijk op elk platform.
pub mod scard {
    pub const E_CANCELLED: u32 = 0x8010_0002;
    pub const E_INVALID_HANDLE: u32 = 0x8010_0003;
    pub const E_UNKNOWN_READER: u32 = 0x8010_0009;
    pub const E_TIMEOUT: u32 = 0x8010_000a;
    pub const E_SHARING_VIOLATION: u32 = 0x8010_000b;
    pub const E_NO_SMARTCARD: u32 = 0x8010_000c;
    pub const E_PROTO_MISMATCH: u32 = 0x8010_000f;
    pub const E_SYSTEM_CANCELLED: u32 = 0x8010_0012;
    pub const E_READER_UNAVAILABLE: u32 = 0x8010_0017;
    pub const E_NO_SERVICE: u32 = 0x8010_001d;
    pub const E_SERVICE_STOPPED: u32 = 0x8010_001e;
    pub const E_NO_READERS_AVAILABLE: u32 = 0x8010_002e;
    pub const W_UNRESPONSIVE_CARD: u32 = 0x8010_0066;
    pub const W_UNPOWERED_CARD: u32 = 0x8010_0067;
    pub const W_RESET_CARD: u32 = 0x8010_0068;
    pub const W_REMOVED_CARD: u32 = 0x8010_0069;
}
use scard::*;

const NAMES: &[(u32, &str)] = &[
    (0x8010_0001, "F_INTERNAL_ERROR"),
    (E_CANCELLED, "E_CANCELLED"),
    (E_INVALID_HANDLE, "E_INVALID_HANDLE"),
    (0x8010_0004, "E_INVALID_PARAMETER"),
    (0x8010_0006, "E_NO_MEMORY"),
    (0x8010_0008, "E_INSUFFICIENT_BUFFER"),
    (E_UNKNOWN_READER, "E_UNKNOWN_READER"),
    (E_TIMEOUT, "E_TIMEOUT"),
    (E_SHARING_VIOLATION, "E_SHARING_VIOLATION"),
    (E_NO_SMARTCARD, "E_NO_SMARTCARD"),
    (E_PROTO_MISMATCH, "E_PROTO_MISMATCH"),
    (0x8010_0010, "E_NOT_READY"),
    (0x8010_0011, "E_INVALID_VALUE"),
    (E_SYSTEM_CANCELLED, "E_SYSTEM_CANCELLED"),
    (0x8010_0013, "F_COMM_ERROR"),
    (E_READER_UNAVAILABLE, "E_READER_UNAVAILABLE"),
    (E_NO_SERVICE, "E_NO_SERVICE"),
    (E_SERVICE_STOPPED, "E_SERVICE_STOPPED"),
    (E_NO_READERS_AVAILABLE, "E_NO_READERS_AVAILABLE"),
    (W_UNRESPONSIVE_CARD, "W_UNRESPONSIVE_CARD"),
    (W_UNPOWERED_CARD, "W_UNPOWERED_CARD"),
    (W_RESET_CARD, "W_RESET_CARD"),
    (W_REMOVED_CARD, "W_REMOVED_CARD"),
];

/// Fout van een PC/SC-functie, met de originele code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcscError {
    pub function: &'static str,
    pub code: u32,
}

impl PcscError {
    pub fn new(function: &'static str, code: u32) -> Self {
        Self { function, code }
    }
    /// De dienst is weg (Windows stopt "Smart Card" als de laatste lezer verdwijnt): opnieuw verbinden.
    pub fn service_gone(&self) -> bool {
        [E_NO_SERVICE, E_SERVICE_STOPPED, E_INVALID_HANDLE, E_SYSTEM_CANCELLED].contains(&self.code)
    }
}

impl fmt::Display for PcscError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = NAMES.iter().find(|(code, _)| *code == self.code).map_or("UNKNOWN", |(_, name)| name);
        write!(f, "{} mislukt: SCARD_{name} (0x{:08x})", self.function, self.code)
    }
}

impl From<PcscError> for EidError {
    fn from(error: PcscError) -> Self {
        let code = match error.code {
            E_NO_SMARTCARD => "no-card",
            W_REMOVED_CARD | W_RESET_CARD => "card-removed",
            E_SHARING_VIOLATION => "card-busy",
            E_NO_READERS_AVAILABLE | E_UNKNOWN_READER | E_READER_UNAVAILABLE | E_NO_SERVICE | E_SERVICE_STOPPED => "no-reader",
            W_UNRESPONSIVE_CARD | W_UNPOWERED_CARD | E_PROTO_MISMATCH => "read-failed",
            E_TIMEOUT => "timeout",
            E_CANCELLED => "aborted",
            _ => "internal",
        };
        EidError::new(code, error.to_string())
    }
}
