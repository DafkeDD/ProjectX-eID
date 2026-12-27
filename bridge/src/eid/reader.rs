//! Volgt de kaartlezers en voert kaartoperaties uit: één tegelijk per lezer, in een PC/SC-transactie.

use super::card::{check_can_authenticate, read_eid, sign_in, Card};
use super::pcsc::{state, Backend, PcscResult};
use crate::error::{scard, EidError, Result};
use crate::util::{hex, lock};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderEvent {
    ReaderAdded(String),
    ReaderRemoved(String),
    CardInserted(String, String),
    CardRemoved(String),
}

impl ReaderEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ReaderAdded(_) => "reader-added",
            Self::ReaderRemoved(_) => "reader-removed",
            Self::CardInserted(..) => "card-inserted",
            Self::CardRemoved(_) => "card-removed",
        }
    }
    pub fn reader(&self) -> &str {
        match self {
            Self::ReaderAdded(r) | Self::ReaderRemoved(r) | Self::CardRemoved(r) | Self::CardInserted(r, _) => r,
        }
    }
    pub fn to_json(&self) -> Value {
        let mut out = json!({ "type": self.kind(), "reader": self.reader() });
        if let Self::CardInserted(_, atr) = self {
            out["atr"] = atr.clone().into();
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct ReaderInfo {
    pub name: String,
    state: u32,
    atr: String,
}

impl ReaderInfo {
    pub fn card_present(&self) -> bool {
        self.state & state::PRESENT != 0
    }
    /// ATR in hex, als er een kaart in zit.
    pub fn atr(&self) -> Option<&str> {
        (self.card_present() && !self.atr.is_empty()).then_some(&self.atr)
    }
    pub fn to_json(&self) -> Value {
        let mut out = json!({ "name": self.name, "cardPresent": self.card_present() });
        if let Some(atr) = self.atr() {
            out["atr"] = atr.into();
        }
        out
    }
}

type Listener = Box<dyn Fn(&ReaderEvent) + Send + Sync>;
type OnError = Box<dyn Fn(&str) + Send + Sync>;

struct Shared {
    backend: Arc<dyn Backend>,
    readers: Mutex<Vec<ReaderInfo>>,
    first_round: (Mutex<bool>, Condvar),
    listeners: Mutex<Vec<Listener>>,
    /// Hoe vaak ging er al een kaart uit deze lezer? Zo herkennen we een kaart die tijdens het lezen verdwijnt.
    removals: Mutex<HashMap<String, u64>>,
    queues: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

#[derive(Clone)]
pub struct EidReader(Arc<Shared>);

impl EidReader {
    /// Start de monitor en wacht tot de lezers en kaarten gekend zijn.
    pub fn start(backend: Arc<dyn Backend>, poll: Duration, on_error: OnError) -> Self {
        let reader = Self(Arc::new(Shared {
            backend,
            readers: Mutex::default(),
            first_round: Default::default(),
            listeners: Mutex::default(),
            removals: Mutex::default(),
            queues: Mutex::default(),
        }));
        let monitor = reader.clone();
        std::thread::spawn(move || monitor.watch(poll, on_error));
        let (done, signal) = &reader.0.first_round;
        let _ready = signal.wait_while(lock(done), |done| !*done);
        drop(_ready);
        reader
    }

    fn watch(&self, poll: Duration, on_error: OnError) {
        loop {
            let result = self.round(poll);
            self.first_round_done();
            match result {
                Ok(()) => {}
                // Lezer net verdwenen tijdens het wachten: de volgende ronde lijst opnieuw.
                Err(e) if [scard::E_CANCELLED, scard::E_UNKNOWN_READER, scard::E_READER_UNAVAILABLE].contains(&e.code) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    on_error(&e.to_string());
                    std::thread::sleep(poll);
                }
            }
        }
    }

    fn first_round_done(&self) {
        *lock(&self.0.first_round.0) = true;
        self.0.first_round.1.notify_all();
    }

    fn emit(&self, event: ReaderEvent) {
        if matches!(event, ReaderEvent::CardRemoved(_) | ReaderEvent::ReaderRemoved(_)) {
            *lock(&self.0.removals).entry(event.reader().into()).or_default() += 1;
        }
        for listener in lock(&self.0.listeners).iter() {
            listener(&event);
        }
    }

    /// Eén ronde: lezers vergelijken, dan wachten op een wijziging. Gebeurtenissen worden gemeld
    /// terwijl `readers` vergrendeld is, zodat snapshot() nooit iets mist.
    fn round(&self, poll: Duration) -> PcscResult<()> {
        let names = self.0.backend.list_readers()?;
        let known: Vec<(String, u32)> = {
            let mut readers = lock(&self.0.readers);
            let (keep, gone) = std::mem::take(&mut *readers).into_iter().partition(|r: &ReaderInfo| names.contains(&r.name));
            *readers = keep;
            for reader in gone {
                if reader.card_present() {
                    self.emit(ReaderEvent::CardRemoved(reader.name.clone()));
                }
                self.emit(ReaderEvent::ReaderRemoved(reader.name));
            }
            for name in names {
                if !readers.iter().any(|r| r.name == name) {
                    readers.push(ReaderInfo { name: name.clone(), state: state::UNAWARE, atr: String::new() });
                    self.emit(ReaderEvent::ReaderAdded(name));
                }
            }
            readers.iter().map(|r| (r.name.clone(), r.state)).collect()
        };
        if known.is_empty() {
            self.first_round_done();
            std::thread::sleep(poll);
            return Ok(());
        }

        // De eerste keer antwoordt PC/SC meteen met de huidige toestand.
        let first_time = known.iter().any(|(_, s)| *s == state::UNAWARE);
        let timeout = if first_time { poll.min(Duration::from_millis(100)) } else { poll };
        let Some(results) = self.0.backend.wait_for_change(&known, timeout)? else { return Ok(()) };

        let mut readers = lock(&self.0.readers);
        for ((name, was), status) in known.into_iter().zip(results) {
            let next = status.state & !state::CHANGED;
            if next & (state::UNKNOWN | state::UNAVAILABLE) != 0 {
                continue; // verdwijnt bij de volgende list_readers
            }
            let Some(reader) = readers.iter_mut().find(|r| r.name == name) else { continue };
            reader.state = next;
            let present = |s: u32| s & state::PRESENT != 0;
            let swapped = present(was) && present(next) && was >> 16 != next >> 16;
            if present(was) && (!present(next) || swapped) {
                reader.atr.clear();
                self.emit(ReaderEvent::CardRemoved(name.clone()));
            }
            if present(next) && (!present(was) || swapped) {
                reader.atr = hex(&status.atr);
                self.emit(ReaderEvent::CardInserted(name, reader.atr.clone()));
            }
        }
        Ok(())
    }

    pub fn readers(&self) -> Vec<ReaderInfo> {
        lock(&self.0.readers).clone()
    }

    /// De lezers van dit moment, en `subscribe` op exact datzelfde moment.
    pub fn snapshot<T>(&self, subscribe: impl FnOnce() -> T) -> (Vec<ReaderInfo>, T) {
        let readers = lock(&self.0.readers);
        (readers.clone(), subscribe())
    }

    pub fn on_event(&self, listener: impl Fn(&ReaderEvent) + Send + Sync + 'static) {
        lock(&self.0.listeners).push(Box::new(listener));
    }

    /// De gevraagde lezer, of de eerste met een kaart.
    pub fn resolve(&self, name: Option<&str>) -> Result<String> {
        let readers = self.readers();
        let no_card = || EidError::new("no-card", "Geen kaart in de lezer");
        if readers.is_empty() {
            return Err(EidError::new("no-reader", "Geen kaartlezer gevonden"));
        }
        let Some(name) = name else {
            return readers.into_iter().find(ReaderInfo::card_present).map(|r| r.name).ok_or_else(no_card);
        };
        match readers.into_iter().find(|r| r.name == name) {
            None => Err(EidError::new("no-reader", format!("Kaartlezer niet gevonden: {name}"))),
            Some(reader) if reader.card_present() => Ok(reader.name),
            Some(_) => Err(no_card()),
        }
    }

    /// Voert `operation` exclusief uit op de kaart, in een transactie. Blokkeert.
    pub fn with_card<T>(&self, name: &str, operation: impl Fn(&dyn Card) -> Result<T>) -> Result<T> {
        let queue = lock(&self.0.queues).entry(name.into()).or_default().clone();
        let _turn = lock(&queue);
        let removals = || lock(&self.0.removals).get(name).copied().unwrap_or(0);
        let before = removals();
        let mut value = None;
        let result = self.0.backend.with_card(name, true, &mut |card| {
            value = Some(operation(card)?);
            Ok(())
        });
        match (result, value) {
            (Ok(()), Some(value)) => Ok(value),
            // Kaart eruit tijdens de operatie: die reden gaat voor.
            (Err(_), _) if removals() != before => Err(EidError::new("card-removed", "De kaart is verwijderd")),
            (Err(e), _) => Err(e),
            (Ok(()), None) => Err(EidError::internal("Geen antwoord van de kaart")),
        }
    }

    pub fn read(&self, name: &str, with_photo: bool) -> Result<Value> {
        self.with_card(name, |card| read_eid(card, with_photo))
    }

    /// Aanmelden met PIN: precies één poging per oproep.
    pub fn authenticate(&self, name: &str, pin: &str, origin: &str, nonce: &str) -> Result<Value> {
        self.with_card(name, check_can_authenticate)?;
        self.with_card(name, |card| sign_in(card, pin, origin, nonce))
    }
}

#[cfg(test)]
mod tests {
    use super::super::mock::MockBackend;
    use super::*;
    use std::sync::mpsc;

    fn start(mock: &Arc<MockBackend>) -> (EidReader, mpsc::Receiver<ReaderEvent>) {
        let reader = EidReader::start(mock.clone(), Duration::from_millis(20), Box::new(|_| {}));
        let (tx, rx) = mpsc::channel();
        reader.on_event(move |e| tx.send(e.clone()).unwrap());
        (reader, rx)
    }

    #[test]
    fn meldt_kaart_uit_en_in_en_een_snelle_wissel() {
        let mock = Arc::new(MockBackend::new(&["A", "B"], true));
        let (reader, events) = start(&mock);
        let next = || events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reader.resolve(None).unwrap(), "A");

        mock.remove();
        assert_eq!(next(), ReaderEvent::CardRemoved("A".into()));
        assert_eq!(reader.resolve(None).unwrap_err().code, "no-card");
        mock.insert("B");
        assert_eq!(next().kind(), "card-inserted");
        assert_eq!(reader.resolve(None).unwrap(), "B");
        mock.insert("B"); // andere kaart, zonder dat we de lege lezer zagen
        assert_eq!((next().kind(), next().kind()), ("card-removed", "card-inserted"));

        mock.set_readers(&[]);
        let rest: Vec<_> = (0..3).map(|_| next().kind()).collect();
        assert_eq!(rest.iter().filter(|k| **k == "reader-removed").count(), 2);
        assert_eq!(reader.resolve(None).unwrap_err().code, "no-reader");
    }

    #[test]
    fn kaart_eruit_tijdens_het_lezen_geeft_card_removed() {
        let mock = Arc::new(MockBackend::new(&["A"], true));
        let (reader, events) = start(&mock);
        let result: Result<()> = reader.with_card("A", |_| {
            mock.remove();
            events.recv_timeout(Duration::from_secs(5)).unwrap();
            Err(EidError::new("read-failed", "leesfout"))
        });
        assert_eq!(result.unwrap_err().code, "card-removed");
    }

    #[test]
    fn een_operatie_tegelijk_per_lezer() {
        let mock = Arc::new(MockBackend::new(&["A"], true));
        let (reader, _events) = start(&mock);
        let busy = Arc::new(Mutex::new(()));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (reader, busy) = (reader.clone(), busy.clone());
                std::thread::spawn(move || {
                    reader.with_card("A", |_| {
                        let _only_one = busy.try_lock().expect("twee operaties tegelijk");
                        std::thread::sleep(Duration::from_millis(10));
                        Ok(())
                    })
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
    }
}
