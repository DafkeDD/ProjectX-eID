//! Een virtuele lezer met de fictieve voorbeeldkaart ("Specimen"), voor `--mock` en de tests.
//! De testsleutel is geen geheim en wordt door geen enkele echte server aanvaard.

use super::card::Card;
use super::pcsc::{state, Backend, PcscResult, ReaderStatus};
use crate::error::{scard, PcscError, Result};
use crate::util::{from_hex, hex, lock};
use p384::ecdsa::signature::hazmat::PrehashSigner;
use p384::ecdsa::{Signature, SigningKey};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const MOCK_READER: &str = "DafkeDD Virtuele Lezer";
const ATR: [u8; 20] =
    [0x3b, 0x7f, 0x96, 0x00, 0x00, 0x80, 0x31, 0x80, 0x65, 0xb0, 0x85, 0x04, 0x01, 0x20, 0x12, 0x0f, 0xff, 0x82, 0x90, 0x00];

struct CardState {
    selected: Option<String>,
    pending: Option<Vec<u8>>,
    pin_verified: bool,
    tries_left: u8,
    key_chosen: bool,
}

pub struct VirtualCard {
    pub files: HashMap<String, Vec<u8>>,
    pub card_data: Vec<u8>,
    /// T=0 nabootsen: antwoorden met data gaan via `61xx` + GET RESPONSE.
    pub t0: bool,
    pin: String,
    key: SigningKey,
    state: Mutex<CardState>,
}

fn with_sw(data: &[u8], sw: u16) -> Vec<u8> {
    [data, &sw.to_be_bytes()].concat()
}

impl VirtualCard {
    pub fn sample() -> Self {
        let json: Value = serde_json::from_str(include_str!("../../gedeeld/voorbeeldkaart.json")).expect("ingebakken JSON");
        let bytes = |v: &Value| v.as_str().and_then(from_hex).expect("ingebakken hex");
        let files = json["bestanden"].as_object().expect("ingebakken bestanden");
        Self {
            files: files.iter().map(|(path, data)| (path.clone(), bytes(data))).collect(),
            card_data: bytes(&json["kaartgegevens"]),
            t0: false,
            pin: json["pin"].as_str().unwrap_or_default().into(),
            key: SigningKey::from_slice(&bytes(&json["testsleutelP384"])).expect("ingebakken testsleutel"),
            state: Mutex::new(CardState { selected: None, pending: None, pin_verified: false, tries_left: 3, key_chosen: false }),
        }
    }

    #[cfg(test)]
    pub fn tries_left(&self) -> u8 {
        lock(&self.state).tries_left
    }

    fn respond(&self, state: &mut CardState, data: Vec<u8>) -> Vec<u8> {
        if self.t0 {
            let sw = 0x6100 | data.len() as u16;
            state.pending = Some(data);
            return with_sw(&[], sw);
        }
        with_sw(&data, 0x9000)
    }

    fn verify(&self, state: &mut CardState, block: &[u8]) -> u16 {
        if state.tries_left == 0 {
            return 0x6983;
        }
        if block.is_empty() {
            return if state.pin_verified { 0x9000 } else { 0x63c0 | u16::from(state.tries_left) };
        }
        state.pin_verified = super::card::pin_block(&self.pin).is_ok_and(|good| good[..] == *block);
        if state.pin_verified {
            state.tries_left = 3;
            return 0x9000;
        }
        state.tries_left -= 1;
        if state.tries_left == 0 {
            0x6983
        } else {
            0x63c0 | u16::from(state.tries_left)
        }
    }
}

impl Card for VirtualCard {
    fn transmit(&self, apdu: &[u8]) -> Result<Vec<u8>> {
        let state = &mut *lock(&self.state);
        let le = apdu.get(4).map_or(256, |le| if *le == 0 { 256 } else { usize::from(*le) });
        Ok(match apdu {
            [0x00, 0xa4, 0x08, 0x0c, _, path @ ..] => {
                let path = hex(path);
                let found = self.files.contains_key(&path);
                if found {
                    state.selected = Some(path);
                }
                with_sw(&[], if found { 0x9000 } else { 0x6a82 })
            }
            [0x00, 0xb0, p1, p2, ..] => {
                let offset = usize::from(u16::from_be_bytes([*p1, *p2]));
                match state.selected.as_ref().and_then(|path| self.files.get(path)) {
                    None => with_sw(&[], 0x6986),
                    Some(file) if offset >= file.len() => with_sw(&[], 0x6b00),
                    Some(file) => with_sw(&file[offset..file.len().min(offset + le)], 0x9000),
                }
            }
            [0x80, 0xe4, ..] if le != self.card_data.len() => with_sw(&[], 0x6c00 | self.card_data.len() as u16),
            [0x80, 0xe4, ..] => self.respond(state, self.card_data.clone()),
            [0x00, 0x20, 0x00, 0x01] => with_sw(&[], self.verify(state, &[])),
            [0x00, 0x20, 0x00, 0x01, 8, block @ ..] => with_sw(&[], self.verify(state, block)),
            [0x00, 0x22, 0x41, 0xb6, 5, 4, 0x80, 0x02, 0x84, 0x82] => {
                state.key_chosen = true;
                with_sw(&[], 0x9000)
            }
            [0x00, 0x2a, 0x9e, 0x9a, 48, rest @ ..] if rest.len() == 49 => {
                if !state.pin_verified {
                    return Ok(with_sw(&[], 0x6982));
                }
                if !state.key_chosen {
                    return Ok(with_sw(&[], 0x6985));
                }
                let signature: Signature = self.key.sign_prehash(&rest[..48]).expect("hash van 48 bytes");
                self.respond(state, signature.to_bytes().to_vec())
            }
            [0x00, 0xc0, ..] => match state.pending.take() {
                Some(data) => with_sw(&data[..data.len().min(le)], 0x9000),
                None => with_sw(&[], 0x6985),
            },
            _ => with_sw(&[], 0x6d00),
        })
    }

    fn protocol(&self) -> u32 {
        2
    }
}

struct Slot {
    readers: Vec<&'static str>,
    /// Lezer met de kaart, en het volgnummer van deze insteekbeurt.
    inserted: Option<(&'static str, u32)>,
    insertions: u32,
}

/// PC/SC in het geheugen. In de tests kan je de kaart insteken en uittrekken.
pub struct MockBackend {
    pub card: VirtualCard,
    slot: Mutex<Slot>,
    changed: Condvar,
}

impl MockBackend {
    pub fn new(readers: &[&'static str], with_card: bool) -> Self {
        let mock = Self {
            card: VirtualCard::sample(),
            slot: Mutex::new(Slot { readers: readers.to_vec(), inserted: None, insertions: 0 }),
            changed: Condvar::new(),
        };
        if let (true, Some(first)) = (with_card, readers.first()) {
            mock.insert(first);
        }
        mock
    }

    pub fn insert(&self, reader: &'static str) {
        let mut slot = lock(&self.slot);
        slot.insertions += 1;
        slot.inserted = Some((reader, slot.insertions));
        self.changed.notify_all();
    }

    #[cfg(test)]
    pub fn remove(&self) {
        lock(&self.slot).inserted = None;
        self.changed.notify_all();
    }

    #[cfg(test)]
    pub fn set_readers(&self, readers: &[&'static str]) {
        lock(&self.slot).readers = readers.to_vec();
        self.changed.notify_all();
    }

    fn state_of(slot: &Slot, reader: &str) -> u32 {
        match slot.inserted {
            _ if !slot.readers.contains(&reader) => state::UNKNOWN | state::UNAVAILABLE,
            Some((name, count)) if name == reader => count << 16 | state::PRESENT,
            _ => 0x0010, // EMPTY
        }
    }
}

impl Backend for MockBackend {
    fn list_readers(&self) -> PcscResult<Vec<String>> {
        Ok(lock(&self.slot).readers.iter().map(|r| r.to_string()).collect())
    }

    fn wait_for_change(&self, known: &[(String, u32)], timeout: Duration) -> PcscResult<Option<Vec<ReaderStatus>>> {
        let deadline = Instant::now() + timeout;
        let mut slot = lock(&self.slot);
        loop {
            let states: Vec<(u32, bool)> = known
                .iter()
                .map(|(name, old)| {
                    let new = Self::state_of(&slot, name);
                    (new, new != old & !state::CHANGED)
                })
                .collect();
            if states.iter().any(|(_, changed)| *changed) {
                let status = |(new, changed): (u32, bool)| ReaderStatus {
                    state: if changed { new | state::CHANGED } else { new },
                    atr: if new & state::PRESENT != 0 { ATR.to_vec() } else { vec![] },
                };
                return Ok(Some(states.into_iter().map(status).collect()));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            slot = self.changed.wait_timeout(slot, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn with_card(&self, reader: &str, _transaction: bool, operation: &mut dyn FnMut(&dyn Card) -> Result<()>) -> Result<()> {
        {
            let slot = lock(&self.slot);
            if !slot.readers.contains(&reader) {
                return Err(PcscError::new("SCardConnect", scard::E_UNKNOWN_READER).into());
            }
            if slot.inserted.is_none_or(|(name, _)| name != reader) {
                return Err(PcscError::new("SCardConnect", scard::E_NO_SMARTCARD).into());
            }
        }
        operation(&self.card)
    }
}
