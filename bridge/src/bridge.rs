//! De bridge: een kleine HTTP-server op 127.0.0.1 voor toegelaten websites. Zelfde protocol en
//! dezelfde controles, in dezelfde volgorde, als `packages/eid/src/node/bridge.ts`:
//! - Host moet loopback met onze poort zijn (tegen DNS-rebinding);
//! - Origin moet toegelaten zijn, anders 403 zonder CORS-headers;
//! - zonder Origin: alleen als de browser zegt dat het geen cross-site verzoek is;
//! - optioneel token; Cache-Control: no-store; nooit gegevens of querystring loggen.

use crate::config::Resolved;
use crate::devices::{self, DeviceEvent, Devices};
use crate::eid::card::{check_nonce, valid_pin, PIN_MAX, PIN_MIN};
use crate::eid::diagnose::{diagnose_reader, platform_line};
use crate::eid::reader::{EidReader, ReaderEvent, ReaderInfo};
use crate::error::{EidError, Result};
use crate::logbook::Logbook;
use crate::origin::{assert_pattern, match_origin};
use crate::printers::{Job, Label, Printers};
use crate::util::lock;
use axum::body::{to_bytes, Body, Bytes};
use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use axum::Router;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use zeroize::{Zeroize, Zeroizing};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const TOKEN_HEADER: &str = "x-dafke-eid-token";
const MAX_BODY_BYTES: usize = 4096;
const MAX_JSON_BYTES: usize = 64 * 1024;
/// Een lange brief met foto's past hierin.
const MAX_PDF_BYTES: usize = 20 * 1024 * 1024;
/// De pagina's voor toestellen en printers; bestaan alleen in dit programma, niet in het Node-programma.
const PAGES: [(&str, &str, &str); 6] = [
    ("/toestellen", "text/html; charset=utf-8", include_str!("devices/page/toestellen.html")),
    ("/toestellen.js", "text/javascript; charset=utf-8", include_str!("devices/page/toestellen.js")),
    ("/printers", "text/html; charset=utf-8", include_str!("printers/page/printers.html")),
    ("/printers.js", "text/javascript; charset=utf-8", include_str!("printers/page/printers.js")),
    ("/pagina.css", "text/css; charset=utf-8", include_str!("page/pagina.css")),
    ("/pagina.js", "text/javascript; charset=utf-8", include_str!("page/pagina.js")),
];
const HEARTBEAT: Duration = Duration::from_secs(15);

type CachedCard = Arc<tokio::sync::Mutex<Option<Value>>>;

pub struct Bridge {
    reader: EidReader,
    devices: Arc<Devices>,
    printers: Arc<Printers>,
    config: Resolved,
    port: u16,
    logbook: Arc<Logbook>,
    token_hash: Option<[u8; 32]>,
    /// Uitgelezen kaarten per lezer, tot de kaart eruit gaat.
    cache: Mutex<HashMap<String, CachedCard>>,
    events: broadcast::Sender<ReaderEvent>,
    debug: bool,
}

/// Antwoord met alleen vaste headers; `respond` voegt CORS toe.
struct Reply {
    status: StatusCode,
    content_type: Option<&'static str>,
    headers: Vec<(HeaderName, &'static str)>,
    body: Body,
}

impl Reply {
    fn new(status: StatusCode, content_type: &'static str, body: impl Into<Body>) -> Self {
        Self { status, content_type: Some(content_type), headers: vec![], body: body.into() }
    }
    fn json(value: Value) -> Self {
        Self::new(StatusCode::OK, "application/json; charset=utf-8", value.to_string())
    }
    fn empty() -> Self {
        Self { status: StatusCode::NO_CONTENT, content_type: None, headers: vec![], body: Body::empty() }
    }
    fn error(error: &EidError) -> Self {
        let mut body = json!({ "error": { "code": error.code, "message": error.message } });
        if let Some(tries) = error.tries_left {
            body["error"]["triesLeft"] = tries.into();
        }
        Self { status: status_for(error.code), ..Self::json(body) }
    }
}

fn status_for(code: &str) -> StatusCode {
    match code {
        "no-reader" | "no-card" | "not-eid" | "card-removed" | "card-busy" | "aborted" | "pin-incorrect" | "pin-blocked"
        | "pin-cancelled" | "unsupported-card" => StatusCode::CONFLICT,
        "unauthorized" => StatusCode::UNAUTHORIZED,
        "origin-not-allowed" | "auth-not-allowed" => StatusCode::FORBIDDEN,
        "not-found" | "print-unknown-kind" => StatusCode::NOT_FOUND,
        "bad-request" => StatusCode::BAD_REQUEST,
        "folder-unreadable" | "printer-missing" | "printer-offline" => StatusCode::CONFLICT,
        "timeout" => StatusCode::GATEWAY_TIMEOUT,
        "read-failed" | "invalid-data" | "print-failed" => StatusCode::BAD_GATEWAY,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Waarde van een header. Komt ze meermaals voor, dan samengevoegd (en dus nooit toegelaten als Origin of Host).
fn header_text(headers: &HeaderMap, name: impl header::AsHeaderName) -> Option<String> {
    let values: Vec<_> = headers.get_all(name).iter().map(|v| String::from_utf8_lossy(v.as_bytes())).collect();
    (!values.is_empty()).then(|| values.join(", "))
}

fn query_param(query: &str, name: &str) -> Option<String> {
    form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
}

fn hash(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

/// Vergelijkt zonder vroeg te stoppen, zodat de duur niets verraadt.
fn same_hash(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// Blokkerend werk (PC/SC) op een eigen draad.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|_| Err(EidError::internal("Onverwachte fout")))
}

impl Bridge {
    /// Start de server en geeft de poort en een taak die blijft draaien.
    pub async fn start(
        reader: EidReader,
        devices: Arc<Devices>,
        printers: Arc<Printers>,
        config: Resolved,
        logbook: Arc<Logbook>,
        debug: bool,
    ) -> Result<(u16, impl std::future::Future<Output = ()>)> {
        config.origins.iter().chain(&config.auth_origins).try_for_each(|p| assert_pattern(p))?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.port)).await.map_err(|e| {
            EidError::internal(match e.kind() {
                std::io::ErrorKind::AddrInUse => format!("Poort {} is al in gebruik. Draait dafke-eid al?", config.port),
                _ => format!("Kan niet luisteren op poort {}: {e}", config.port),
            })
        })?;
        let port = listener.local_addr().map_err(|e| EidError::internal(e.to_string()))?.port();

        let mut started = format!("dafke-eid {VERSION} gestart op http://127.0.0.1:{port}; toegelaten: {}", config.origins.join(", "));
        if !config.auth_origins.is_empty() {
            started += &format!("; aanmelden: {}", config.auth_origins.join(", "));
        }
        if config.token.is_some() {
            started += "; token vereist";
        }
        logbook.info(&started);

        let bridge = Arc::new(Self {
            token_hash: config.token.as_deref().map(hash),
            reader: reader.clone(),
            devices,
            printers,
            config,
            port,
            logbook,
            cache: Mutex::default(),
            events: broadcast::channel(64).0,
            debug,
        });
        let listening = bridge.clone();
        reader.on_event(move |event| listening.on_reader_event(event));
        let app = Router::new().fallback(move |request: Request| bridge.clone().respond(request));
        Ok((port, async move {
            let _ = axum::serve(listener, app).await;
        }))
    }

    fn on_reader_event(&self, event: &ReaderEvent) {
        let name = event.reader();
        self.logbook.info(&match event {
            ReaderEvent::CardInserted(..) => format!("Kaart ingestoken in \"{name}\""),
            ReaderEvent::CardRemoved(_) => format!("Kaart verwijderd uit \"{name}\""),
            ReaderEvent::ReaderAdded(_) => format!("Kaartlezer aangesloten: \"{name}\""),
            ReaderEvent::ReaderRemoved(_) => format!("Kaartlezer verwijderd: \"{name}\""),
        });
        lock(&self.cache).remove(name);
        let _ = self.events.send(event.clone()); // niemand luistert: ook goed
    }

    async fn respond(self: Arc<Self>, request: Request) -> Response {
        let start = Instant::now();
        let method = request.method().clone();
        let path = request.uri().path().to_string();
        let origin = header_text(request.headers(), header::ORIGIN);

        let mut cors = None;
        let reply = self.handle(request, &mut cors).await.unwrap_or_else(|e| Reply::error(&e));
        let status = reply.status.as_u16();

        let mut response = Response::new(reply.body);
        *response.status_mut() = reply.status;
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        if let Some(content_type) = reply.content_type {
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
        }
        if let Some(allowed) = cors.and_then(|o: String| HeaderValue::from_str(&o).ok()) {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, allowed);
            headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        }
        for (name, value) in reply.headers {
            headers.insert(name, HeaderValue::from_static(value));
        }

        let ms = start.elapsed().as_millis();
        if self.debug {
            eprintln!("[debug] {method} {path} {status} {ms}ms");
        }
        // Bestanden van de testpagina en het logboek zelf niet loggen (ruis).
        if ![
            "/v1/test/log",
            "/testpage.css",
            "/testpage.js",
            "/v1/events",
            "/v1/devices/events",
            "/favicon.ico",
            "/pagina.css",
            "/pagina.js",
            "/toestellen.js",
            "/printers.js",
        ]
        .contains(&path.as_str())
        {
            let level = if status >= 500 {
                "error"
            } else if status >= 400 {
                "warn"
            } else {
                "info"
            };
            let from = origin.map_or(String::new(), |o| format!(" van {o}"));
            self.logbook.add(level, &format!("{method} {path} → {status} ({ms} ms){from}"));
        }
        response
    }

    fn own_hosts(&self) -> [String; 3] {
        ["127.0.0.1", "localhost", "[::1]"].map(|host| format!("{host}:{}", self.port))
    }

    fn token_ok(&self, headers: &HeaderMap, path: &str, query: &str) -> bool {
        let Some(expected) = &self.token_hash else { return true };
        let given = header_text(headers, header::AUTHORIZATION)
            .and_then(|a| a.strip_prefix("Bearer ").map(String::from))
            .or_else(|| header_text(headers, TOKEN_HEADER))
            // EventSource kan geen headers zetten: alleen daar mag het token in de URL.
            .or_else(|| {
                if ["/v1/events", "/v1/test/devices/events", "/v1/devices/events"].contains(&path) {
                    query_param(query, "token")
                } else {
                    None
                }
            });
        given.is_some_and(|token| same_hash(&hash(&token), expected))
    }

    async fn handle(&self, request: Request, cors: &mut Option<String>) -> Result<Reply> {
        let (parts, body) = request.into_parts();
        let (method, headers) = (&parts.method, &parts.headers);
        let (path, query) = (parts.uri.path(), parts.uri.query().unwrap_or(""));
        let origin = header_text(headers, header::ORIGIN);
        let site = header_text(headers, "sec-fetch-site");
        let not_found = |message: String| Err(EidError::new("not-found", message));
        let refuse = |code: &'static str, reason: String, message: &str| {
            self.logbook.warn(&format!("Geweigerd: {reason}"));
            Err(EidError::new(code, message))
        };

        // 1. Host (DNS-rebinding)
        let host = header_text(headers, header::HOST).unwrap_or_default().to_lowercase();
        if !self.own_hosts().contains(&host) {
            return Err(EidError::new("unauthorized", "Ongeldige Host-header"));
        }

        // 2. Origin (lezen: origins; aanmelden: auth_origins)
        let own = self.config.testpage
            && match &origin {
                Some(origin) => self.own_hosts().iter().any(|h| origin.to_lowercase() == format!("http://{h}")),
                None => site.as_deref() == Some("same-origin"),
            };
        let under = |root: &str| path.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        let (for_devices, for_print) = (under("/v1/devices"), under("/v1/print"));
        let mut auth_only = false;
        match &origin {
            // Toestellen en printers hebben elk hun eigen lijst van websites, wat die ook met de eID mogen.
            _ if for_devices || for_print => {
                let allows = |origin: &&String| if for_print { self.printers.allows(origin) } else { self.devices.allows(origin) };
                let what = if for_print { "printers" } else { "toestellen" };
                match origin.as_ref().filter(allows) {
                    Some(origin) => *cors = Some(origin.clone()),
                    None => {
                        let who = origin.as_deref().unwrap_or("(geen origin)");
                        let reason = format!("{who} is niet toegelaten voor {what} ({method} {path})");
                        return refuse("origin-not-allowed", reason, &format!("Deze website mag de {what} niet gebruiken"));
                    }
                }
            }
            Some(origin) if !own => {
                let may_read = match_origin(origin, &self.config.origins);
                auth_only = !may_read && match_origin(origin, &self.config.auth_origins);
                if !may_read && !auth_only {
                    let reason = format!("{origin} staat niet in de lijst van toegelaten websites ({method} {path})");
                    return refuse("origin-not-allowed", reason, "Deze website mag de eID-lezer niet gebruiken");
                }
                *cors = Some(origin.clone());
            }
            None if !matches!(site.as_deref(), None | Some("none" | "same-origin")) => {
                let reason = format!("cross-site verzoek zonder Origin ({method} {path})");
                return refuse("origin-not-allowed", reason, "Cross-site verzoek zonder Origin");
            }
            _ => {}
        }

        // 3. Preflight (CORS + Private Network Access)
        if method == Method::OPTIONS {
            let mut reply = Reply::empty();
            reply.headers = vec![
                (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS"),
                (header::ACCESS_CONTROL_ALLOW_HEADERS, "authorization, content-type, x-dafke-eid-token"),
                (header::ACCESS_CONTROL_MAX_AGE, "600"),
            ];
            if header_text(headers, "access-control-request-private-network").as_deref() == Some("true") {
                reply.headers.push((HeaderName::from_static("access-control-allow-private-network"), "true"));
            }
            return Ok(reply);
        }
        let method_ok = match path {
            "/v1/authenticate"
            | "/v1/test/devices/simulate"
            | "/v1/test/devices/fetch"
            | "/v1/test/devices/open"
            | "/v1/devices/open"
            | "/v1/test/printers/print"
            | "/v1/print/document"
            | "/v1/print/label" => method == Method::POST,
            "/v1/test/devices" | "/v1/test/printers" => method == Method::GET || method == Method::POST,
            _ => method == Method::GET,
        };
        if !method_ok {
            return not_found(format!("Methode {method} niet ondersteund voor {path}"));
        }

        // Testpagina en haar bestanden (geen persoonsgegevens; navigeren stuurt geen Origin).
        let page = match path {
            "/favicon.ico" => return Ok(Reply::empty()),
            "/" => Some(("text/html; charset=utf-8", include_str!("../gedeeld/testpagina.html"))),
            "/testpage.css" => Some(("text/css; charset=utf-8", include_str!("../gedeeld/testpagina.css"))),
            "/testpage.js" => Some(("text/javascript; charset=utf-8", include_str!("../gedeeld/testpagina.js"))),
            _ => PAGES.iter().find(|(p, ..)| *p == path).map(|(_, content_type, content)| (*content_type, *content)),
        };
        if !self.config.testpage && (page.is_some() || path.starts_with("/v1/test/")) {
            return not_found("De testpagina staat uit".into());
        }
        if let Some((content_type, content)) = page {
            let mut reply = Reply::new(StatusCode::OK, content_type, content);
            reply.headers =
                vec![(header::CONTENT_SECURITY_POLICY, include_str!("../gedeeld/testpagina-csp.txt")), (header::X_FRAME_OPTIONS, "DENY")];
            return Ok(reply);
        }
        if under("/v1/test/devices") || under("/v1/test/printers") {
            // Strenger dan de rest van de testpagina: metingen zijn medische gegevens, en wie een
            // toestel kan instellen, kan bestanden van deze pc lezen.
            if !own || (method == Method::POST && origin.is_none()) {
                return refuse("origin-not-allowed", format!("alleen de testpagina mag {path} gebruiken"), "Alleen voor de testpagina");
            }
            if !self.token_ok(headers, path, query) {
                return refuse("unauthorized", format!("token ontbreekt of klopt niet ({method} {path})"), "Token ontbreekt of klopt niet");
            }
            if under("/v1/test/printers") {
                return self.printers_endpoint(path, query, headers, method, body).await;
            }
            return self.devices_endpoint(path, query, headers, method, body).await;
        }
        if let Some(name) = path.strip_prefix("/v1/test/") {
            if !own && (origin.is_some() || site.is_some()) {
                return Err(EidError::new("origin-not-allowed", "Alleen voor de testpagina"));
            }
            return match self.test_endpoint(name, query).await? {
                Some(reply) => Ok(reply),
                None => not_found(format!("Onbekend adres: {path}")),
            };
        }

        // 4. Token (de eigen testpagina hoeft het alleen voor de kaart zelf)
        if !(own && path != "/v1/card" && !for_devices && !for_print) && !self.token_ok(headers, path, query) {
            let from = origin.as_ref().map_or(String::new(), |o| format!(" van {o}"));
            let reason = format!("token ontbreekt of klopt niet ({method} {path}{from})");
            return refuse("unauthorized", reason, "Token ontbreekt of klopt niet");
        }
        // Een website die alleen mag aanmelden, krijgt geen kaartgegevens.
        if auth_only && !["/v1/status", "/v1/readers", "/v1/events", "/v1/authenticate"].contains(&path) {
            let reason = format!("{} mag alleen aanmelden, niet {path}", origin.unwrap_or_default());
            return refuse("origin-not-allowed", reason, "Deze website mag alleen aanmelden");
        }

        // 5. Routes
        match path {
            "/v1/devices" => Ok(Reply::json(self.devices.shared_json())),
            "/v1/devices/open" => {
                // Enkel de naam die de gebruiker aan de map gaf; een pad kan een website niet meegeven.
                let request = read_json(headers, body).await?;
                let devices = self.devices.clone();
                let open = move || devices.open_folder(request["device"].as_str().unwrap_or(""));
                // De uitleg bevat het pad van de map, en dat gaat een website niet aan.
                blocking(open).await.map_err(|e| match e.code {
                    "bad-request" => e,
                    code => EidError::new(code, "De map openen lukt niet. Kijk op de toestellenpagina van het programma waarom"),
                })?;
                Ok(Reply::json(json!({ "ok": true })))
            }
            "/v1/devices/events" => Ok(self.measurement_stream(origin.unwrap_or_default())),
            "/v1/print" => Ok(Reply::json(self.printers.shared_json())),
            "/v1/print/document" | "/v1/print/label" => self.print(path, query, headers, body).await,
            "/v1/status" => Ok(Reply::json(status(&self.reader.readers()))),
            "/v1/readers" => Ok(Reply::json(json!({ "readers": readers_json(&self.reader.readers()) }))),
            "/v1/card" => self.card(query).await,
            "/v1/events" => Ok(self.event_stream()),
            "/v1/authenticate" => {
                let allowed = origin.as_ref().filter(|o| own || match_origin(o, &self.config.auth_origins));
                let Some(origin) = allowed else {
                    let who = origin.as_deref().unwrap_or("(geen origin)");
                    let reason = format!("aanmelden door {who} is niet toegelaten");
                    return refuse("auth-not-allowed", reason, "Deze website mag niet aanmelden met de eID");
                };
                let content_type = header_text(headers, header::CONTENT_TYPE).unwrap_or_default();
                if !content_type.to_lowercase().starts_with("application/json") {
                    return Err(EidError::new("bad-request", "Verwacht Content-Type: application/json"));
                }
                self.authenticate(origin, body).await
            }
            _ => not_found(format!("Onbekend adres: {path}")),
        }
    }

    async fn card(&self, query: &str) -> Result<Reply> {
        let name = self.reader.resolve(query_param(query, "reader").as_deref())?;
        // Gelijktijdige aanvragen wachten op dezelfde uitlezing. Gaat de kaart eruit, dan verdwijnt
        // dit vakje uit de cache en leest de volgende aanvraag opnieuw.
        let slot = lock(&self.cache).entry(name.clone()).or_default().clone();
        let mut cached = slot.lock().await;
        let mut card = match &*cached {
            Some(card) => card.clone(),
            None => {
                let (reader, reader_name) = (self.reader.clone(), name.clone());
                cached.insert(blocking(move || reader.read(&reader_name, true)).await?).clone()
            }
        };
        if matches!(query_param(query, "photo").as_deref(), Some("0" | "false")) {
            card.as_object_mut().map(|c| c.shift_remove("photo"));
        }
        Ok(Reply::json(json!({ "reader": name, "card": card })))
    }

    fn event_stream(&self) -> Reply {
        let (readers, events) = self.reader.snapshot(|| self.events.subscribe());
        let first = format!("retry: 2000\n\nevent: status\ndata: {}\n\n", status(&readers));
        sse(first, events, |event| Some(format!("event: {}\ndata: {}\n\n", event.kind(), event.to_json())))
    }

    /// Metingen voor een toegelaten website. Haal je ze op de pc uit de lijst, dan stopt de stroom meteen.
    fn measurement_stream(&self, origin: String) -> Reply {
        let devices = self.devices.clone();
        let events = devices.events.subscribe();
        let first = format!("retry: 2000\n\nevent: devices\ndata: {}\n\n", devices.shared_json());
        sse(first, events, move |event| {
            devices.allows(&origin).then(|| match event {
                DeviceEvent::Status => format!("event: devices\ndata: {}\n\n", devices.shared_json()),
                DeviceEvent::Message { json, shared: true } => match json.get("problem") {
                    None => format!("event: measurement\ndata: {json}\n\n"),
                    // Een geweigerde meting komt nooit half door: enkel waarom, zodat de gebruiker opnieuw kan verzenden.
                    Some(problem) => {
                        let rejected = json!({ "device": json["device"], "receivedAt": json["receivedAt"], "problem": problem });
                        format!("event: rejected\ndata: {rejected}\n\n")
                    }
                },
                DeviceEvent::Message { shared: false, .. } => String::new(),
            })
        })
    }

    /// De ondertekende origin komt van de browser (Origin-header), nooit uit de body.
    async fn authenticate(&self, origin: &str, body: Body) -> Result<Reply> {
        let bad = |message: String| EidError::new("bad-request", message);
        let bytes = to_bytes(body, MAX_BODY_BYTES).await.map_err(|_| bad("Aanvraag te groot".into()))?;
        let parsed = serde_json::from_slice::<Value>(&bytes);
        if let Ok(mut buffer) = bytes.try_into_mut() {
            buffer.zeroize(); // bevat de PIN
        }
        let mut request = parsed.map_err(|_| bad("Geen geldige JSON".into()))?;
        let fields = request.as_object_mut().ok_or_else(|| bad("Verwacht een JSON-object".into()))?;
        let mut text = |key: &str| match fields.remove(key) {
            Some(Value::String(text)) => Some(text),
            _ => None,
        };
        let pin = Zeroizing::new(text("pin").unwrap_or_default());
        if !valid_pin(&pin) {
            return Err(bad(format!("Een PIN heeft {PIN_MIN} tot {PIN_MAX} cijfers")));
        }
        let nonce = text("nonce").unwrap_or_default();
        check_nonce(&nonce)?;
        let name = self.reader.resolve(text("reader").as_deref())?;

        self.logbook.info(&format!("Aanmelden gevraagd door {origin} op \"{name}\""));
        let (reader, reader_name, signed_origin) = (self.reader.clone(), name.clone(), origin.to_lowercase());
        match blocking(move || reader.authenticate(&reader_name, &pin, &signed_origin, &nonce)).await {
            Ok(token) => {
                self.logbook.info(&format!("Aanmelden gelukt voor {origin} ({})", token["algorithm"].as_str().unwrap_or("?")));
                Ok(Reply::json(json!({ "reader": name, "token": token })))
            }
            Err(e) => {
                let left = e.tries_left.map_or(String::new(), |n| format!(" (nog {n})"));
                self.logbook.warn(&format!("Aanmelden mislukt voor {origin}: {}{left}", e.code));
                Err(e)
            }
        }
    }

    async fn devices_endpoint(&self, path: &str, query: &str, headers: &HeaderMap, method: &Method, body: Body) -> Result<Reply> {
        let devices = self.devices.clone();
        if method == Method::POST {
            let request = read_json(headers, body).await?;
            let path = path.to_string();
            return blocking(move || {
                let text = |key: &str| request[key].as_str().unwrap_or("");
                match path.as_str() {
                    "/v1/test/devices/simulate" => devices.simulate(text("device"), text("text"))?,
                    "/v1/test/devices/fetch" => devices.fetch_file(text("device"), text("file"))?,
                    "/v1/test/devices/open" => devices.open_folder(text("device"))?,
                    _ => return devices.set(&request).map(|()| Reply::json(devices.to_json())),
                }
                Ok(Reply::json(json!({ "ok": true })))
            })
            .await;
        }
        let param = |name: &str| query_param(query, name).unwrap_or_default();
        match path {
            "/v1/test/devices" => Ok(Reply::json(devices.to_json())),
            "/v1/test/devices/browse" => {
                let folder = param("path");
                Ok(Reply::json(blocking(move || devices.browse(&folder)).await?))
            }
            "/v1/test/devices/files" => {
                let device = param("device");
                Ok(Reply::json(blocking(move || devices.files(&device)).await?))
            }
            "/v1/test/devices/file" => {
                let (device, file) = (param("device"), param("file"));
                Ok(Reply::json(blocking(move || devices.view_file(&device, &file)).await?))
            }
            "/v1/test/devices/ports" => Ok(Reply::json(blocking(|| Ok(devices::ports())).await?)),
            "/v1/test/devices/events" => {
                let events = devices.events.subscribe();
                let first = format!("retry: 2000\n\nevent: devices\ndata: {}\n\n", devices.to_json());
                Ok(sse(first, events, move |event| {
                    Some(match event {
                        DeviceEvent::Status => format!("event: devices\ndata: {}\n\n", devices.to_json()),
                        DeviceEvent::Message { json, .. } => format!("event: message\ndata: {json}\n\n"),
                    })
                }))
            }
            _ => Err(EidError::new("not-found", format!("Onbekend adres: {path}"))),
        }
    }

    /// Een opdracht van een website. De inhoud blijft in het geheugen en komt nooit in het logboek.
    async fn print(&self, path: &str, query: &str, headers: &HeaderMap, body: Body) -> Result<Reply> {
        let bad = |message: &str| EidError::new("bad-request", message);
        let printers = self.printers.clone();
        let amount = |n: Option<u64>| n.and_then(|n| u32::try_from(n).ok()).ok_or_else(|| bad("Geen geldig aantal exemplaren"));
        if path == "/v1/print/label" {
            let request = read_json(headers, body).await?;
            let copies = if request["copies"].is_null() { 1 } else { amount(request["copies"].as_u64())? };
            let label = Label::from_json(&request)?;
            blocking(move || printers.print(request["kind"].as_str().unwrap_or(""), &Job::Label(&label), copies)).await?;
        } else {
            if !header_text(headers, header::CONTENT_TYPE).unwrap_or_default().to_lowercase().starts_with("application/pdf") {
                return Err(bad("Verwacht Content-Type: application/pdf"));
            }
            let kind = query_param(query, "kind").unwrap_or_default();
            let copies = query_param(query, "copies").map_or(Ok(1), |n| amount(n.parse().ok()))?;
            let pdf = to_bytes(body, MAX_PDF_BYTES).await.map_err(|_| bad("De PDF is te groot (hoogstens 20 MB)"))?;
            blocking(move || printers.print(&kind, &Job::Pdf(&pdf), copies)).await?;
        }
        Ok(Reply::json(json!({ "ok": true })))
    }

    async fn printers_endpoint(&self, path: &str, query: &str, headers: &HeaderMap, method: &Method, body: Body) -> Result<Reply> {
        let printers = self.printers.clone();
        if method == Method::POST {
            let request = read_json(headers, body).await?;
            let print = path == "/v1/test/printers/print";
            return blocking(move || {
                if print {
                    printers.print_test(request["kind"].as_str().unwrap_or(""))?;
                    return Ok(Reply::json(json!({ "ok": true })));
                }
                printers.set(&request).map(|()| Reply::json(printers.to_json()))
            })
            .await;
        }
        match path {
            "/v1/test/printers" => Ok(Reply::json(printers.to_json())),
            "/v1/test/printers/installed" => Ok(Reply::json(blocking(move || printers.installed()).await?)),
            "/v1/test/printers/options" => {
                let printer = query_param(query, "printer").unwrap_or_default();
                Ok(Reply::json(blocking(move || printers.options(&printer)).await?))
            }
            _ => Err(EidError::new("not-found", format!("Onbekend adres: {path}"))),
        }
    }

    async fn test_endpoint(&self, name: &str, query: &str) -> Result<Option<Reply>> {
        let url = format!("http://127.0.0.1:{}", self.port);
        let log_file = self.logbook.file.as_ref().map(|f| f.display().to_string());
        let c = &self.config;
        Ok(Some(match name {
            "info" => {
                let mut info = json!({
                    "version": VERSION,
                    "protocol": 1,
                    "url": url,
                    "origins": c.origins,
                    "authOrigins": c.auth_origins,
                    "tokenRequired": c.token.is_some(),
                    "platform": platform_line(),
                });
                if let Some(file) = log_file {
                    info["logFile"] = file.into();
                }
                Reply::json(info)
            }
            "log" => Reply::json(json!({ "entries": self.logbook.to_json() })),
            "check-origin" => {
                let candidate = query_param(query, "origin").unwrap_or_default();
                let candidate = candidate.trim().trim_end_matches('/');
                Reply::json(json!({
                    "origin": candidate,
                    "allowed": match_origin(candidate, &c.origins),
                    "authAllowed": match_origin(candidate, &c.auth_origins),
                    "origins": c.origins,
                    "authOrigins": c.auth_origins,
                }))
            }
            "diag" => {
                let mut info = vec![
                    format!("Adres: {url}"),
                    format!("Toegelaten websites: {}", c.origins.join(", ")),
                    format!("Token vereist: {}", if c.token.is_some() { "ja" } else { "nee" }),
                    "Testpagina: aan".to_string(),
                ];
                info.extend(log_file.map(|f| format!("Logbestand: {f}")));
                let reader = self.reader.clone();
                let text = blocking(move || Ok(diagnose_reader(&reader, VERSION, &info))).await?;
                Reply::new(StatusCode::OK, "text/plain; charset=utf-8", text)
            }
            _ => return Ok(None),
        }))
    }
}

/// Server-Sent Events: eerst `first`, dan elke gebeurtenis, met af en toe een teken van leven.
/// Geeft `format` niets terug, dan sluit de verbinding.
fn sse<T: Clone + Send + 'static>(
    first: String,
    events: broadcast::Receiver<T>,
    format: impl Fn(T) -> Option<String> + Send + 'static,
) -> Reply {
    let stream = futures_util::stream::unfold((Some(first), events, format), |(first, mut events, format)| async move {
        let chunk = match first {
            Some(first) => first,
            None => match tokio::time::timeout(HEARTBEAT, events.recv()).await {
                Err(_) => ": ping\n\n".to_string(),
                Ok(Ok(event)) => format(event)?,
                // Te ver achter: sluiten, de browser verbindt opnieuw en krijgt de volledige status.
                Ok(Err(_)) => return None,
            },
        };
        Some((Ok::<_, Infallible>(Bytes::from(chunk)), (None, events, format)))
    });
    Reply::new(StatusCode::OK, "text/event-stream; charset=utf-8", Body::from_stream(stream))
}

async fn read_json(headers: &HeaderMap, body: Body) -> Result<Value> {
    let bad = |message: &str| EidError::new("bad-request", message);
    if !header_text(headers, header::CONTENT_TYPE).unwrap_or_default().to_lowercase().starts_with("application/json") {
        return Err(bad("Verwacht Content-Type: application/json"));
    }
    let bytes = to_bytes(body, MAX_JSON_BYTES).await.map_err(|_| bad("Aanvraag te groot"))?;
    serde_json::from_slice(&bytes).map_err(|_| bad("Geen geldige JSON"))
}

fn readers_json(readers: &[ReaderInfo]) -> Value {
    readers.iter().map(ReaderInfo::to_json).collect()
}

fn status(readers: &[ReaderInfo]) -> Value {
    json!({ "name": "dafke-eid", "version": VERSION, "protocol": 1, "readers": readers_json(readers) })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::cli::backend;
    use crate::config::Config;
    use crate::printers::{VirtualPrinters, OFFICE};
    use serialport::{SerialPort, TTYPort};
    use std::io::{Read, Write};
    use std::net::TcpStream;

    const APP: &str = "https://app.be";
    const PRINT_APP: &str = "https://druk.be";

    /// Het programma met een virtuele kaartlezer, een nagebootst toestel en `APP` voor toestellen toegelaten.
    struct Program {
        port: u16,
        device: TTYPort,
        devices: Arc<Devices>,
        printers: Arc<Printers>,
        spooler: Arc<VirtualPrinters>,
        logbook: Arc<Logbook>,
    }

    fn start(token: Option<&str>) -> Program {
        let (device, pc) = TTYPort::pair().unwrap();
        let logbook = Arc::new(Logbook::new(None));
        let devices = Devices::start(None, logbook.clone());
        let list = json!([
            { "name": "Tonoref", "type": "serial", "port": pc.name().unwrap() },
            { "name": "Weg", "type": "serial", "port": "/dev/bestaat-niet" },
        ]);
        devices.set(&json!({ "devices": list, "origins": [APP] })).unwrap();
        drop(pc);
        let spooler = Arc::new(VirtualPrinters::default());
        let printers = Printers::start(None, spooler.clone(), logbook.clone());
        let kinds = json!([
            { "name": "Voorschrift", "type": "document", "printer": OFFICE, "tray": 2 },
            { "name": "Etiket", "type": "label", "printer": OFFICE, "width": 62, "height": 29 },
            { "name": "Oud", "type": "document", "printer": "Weg" },
        ]);
        printers.set(&json!({ "kinds": kinds, "origins": [PRINT_APP] })).unwrap();
        let origins = Some(vec!["https://eid.be".into()]);
        let config = Config { port: Some(0), origins, token: token.map(String::from), ..Config::default() }.resolve();
        let (send, receive) = std::sync::mpsc::channel();
        let (thread_devices, thread_printers, thread_logbook) = (devices.clone(), printers.clone(), logbook.clone());
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let reader = EidReader::start(backend(true), Duration::from_millis(50), Box::new(|_: &str| {}));
                let (port, server) = Bridge::start(reader, thread_devices, thread_printers, config, thread_logbook, false).await.unwrap();
                send.send(port).unwrap();
                server.await;
            });
        });
        let program = Program { port: receive.recv().unwrap(), device, devices, printers, spooler, logbook };
        for _ in 0..500 {
            if program.devices.shared_json()["devices"][0]["connected"] == true {
                return program;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("toestel niet verbonden");
    }

    /// Stopt de toestellen: anders grijpt deze test de kabel van een andere (Linux hergebruikt de nummers).
    impl Drop for Program {
        fn drop(&mut self) {
            let _ = self.devices.set(&json!({ "devices": [] }));
        }
    }

    impl Program {
        fn open(&self, path: &str, headers: &str) -> TcpStream {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n{headers}\r\n", self.port).unwrap();
            stream
        }
        fn post(&self, path: &str, headers: &str, content_type: &str, body: &str) -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let host = format!("Host: 127.0.0.1:{}\r\nConnection: close\r\n", self.port);
            let length = body.len();
            write!(stream, "POST {path} HTTP/1.1\r\n{host}{headers}Content-Type: {content_type}\r\nContent-Length: {length}\r\n\r\n{body}")
                .unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        }
        fn get(&self, path: &str, headers: &str) -> String {
            let mut text = String::new();
            self.open(path, headers).read_to_string(&mut text).unwrap();
            text
        }
    }

    /// Leest een open stroom tot `part` erin staat.
    fn read_until(stream: &mut TcpStream, part: &str) -> String {
        let mut text = String::new();
        let mut buffer = [0; 4096];
        while !text.contains(part) {
            let n = stream.read(&mut buffer).unwrap_or_else(|e| panic!("wacht op {part}: {e}: {text}"));
            assert!(n > 0, "gesloten vóór {part}: {text}");
            text += &String::from_utf8_lossy(&buffer[..n]);
        }
        text
    }

    fn from(origin: &str) -> String {
        format!("Origin: {origin}\r\n")
    }

    #[test]
    fn toegelaten_website_krijgt_een_meting_meteen() {
        let mut program = start(None);
        let list = program.get("/v1/devices", &from(APP));
        assert!(list.starts_with("HTTP/1.1 200") && list.contains("access-control-allow-origin: https://app.be"), "{list}");
        assert!(
            list.contains(
                r#"{"devices":[{"name":"Tonoref","type":"serial","connected":true},{"name":"Weg","type":"serial","connected":false}]}"#
            ),
            "{list}"
        );

        let mut stream = program.open("/v1/devices/events", &from(APP));
        read_until(&mut stream, "event: devices");
        // Een nagebootste meting van de testpagina komt nooit bij een website.
        program.devices.simulate("Tonoref", "NEP").unwrap();
        let start = Instant::now();
        program.device.write_all(b"\x01DRM\x02SECRET\x04").unwrap();
        let text = read_until(&mut stream, "SECRET");
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(text.contains("event: measurement") && text.contains(r#""device":"Tonoref""#) && !text.contains("NEP"), "{text}");

        // De eID werkt gewoon door, ook met een toestel dat bezig is en een dat er niet is.
        program.device.write_all(b"half bericht").unwrap();
        assert!(program.get("/v1/card", &from("https://eid.be")).starts_with("HTTP/1.1 200"));

        // Uit de lijst gehaald: de open stroom stopt, en de volgende meting komt niet meer aan.
        program.devices.set(&json!({ "origins": [] })).unwrap();
        program.device.write_all(b"LATER").unwrap();
        let mut rest = String::new();
        stream.read_to_string(&mut rest).unwrap();
        assert!(!rest.contains("LATER"), "{rest}");
        assert!(program.get("/v1/devices/events", &from(APP)).starts_with("HTTP/1.1 403"));

        let log = program.logbook.to_json().to_string();
        assert!(log.contains("bytes ontvangen") && !["SECRET", "NEP", "LATER", "half"].iter().any(|s| log.contains(s)), "{log}");
    }

    #[test]
    fn meting_van_een_tonoref_komt_leesbaar_aan_of_wordt_geweigerd() {
        use crate::devices::tonoref_sample;
        let mut program = start(None);
        let mut list = program.devices.to_json()["devices"].clone();
        list[0]["model"] = "tonoref".into();
        program.devices.set(&json!({ "devices": list })).unwrap();
        for _ in 0..500 {
            if program.devices.shared_json()["devices"][0]["connected"] == true {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut stream = program.open("/v1/devices/events", &from(APP));
        read_until(&mut stream, "event: devices");
        let sample = tonoref_sample();
        // Een hapering midden in de meting breekt ze niet in twee.
        program.device.write_all(&sample[..100]).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        program.device.write_all(&sample[100..]).unwrap();
        let text = read_until(&mut stream, "pupilSize\":6.0");
        assert!(
            text.contains("event: measurement") && text.contains(r#""refraction":{"sphere":-5.25,"cylinder":-0.75,"axis":109.0}"#),
            "{text}"
        );

        program.device.write_all(&sample[..200]).unwrap();
        let text = read_until(&mut stream, "afgebroken");
        assert!(text.contains("event: rejected") && !text.contains("measurement") && !text.contains("05.25"), "{text}");
        let log = program.logbook.to_json().to_string();
        assert!(log.contains("meting geweigerd, de meting is afgebroken") && !log.contains("5.25"), "{log}");
    }

    #[test]
    fn bestand_uit_een_map_komt_in_dezelfde_vorm_aan() {
        use crate::devices::{tonoref_sample, tonoref_xml_sample};
        let dir = std::env::temp_dir().join(format!("dafke-eid-website-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut program = start(None);
        let mut list = program.devices.to_json()["devices"].clone();
        list[0]["model"] = "tonoref".into();
        list[1] = json!({ "name": "Tonoref XML", "type": "folder", "model": "tonoref", "path": dir.display().to_string() });
        program.devices.set(&json!({ "devices": list })).unwrap();
        for _ in 0..500 {
            if program.devices.shared_json()["devices"].as_array().unwrap().iter().all(|d| d["connected"] == true) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut stream = program.open("/v1/devices/events", &from(APP));
        read_until(&mut stream, "event: devices");
        let mut values = |part: &str| {
            let text = read_until(&mut stream, part);
            let line = text.lines().rev().find_map(|l| l.strip_prefix("data: ")).unwrap().to_string();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        program.device.write_all(&tonoref_sample()).unwrap();
        let serial = values("}}\n\n");
        let start = Instant::now();
        std::fs::write(dir.join("Janssens.xml"), tonoref_xml_sample()).unwrap();
        let file = values("}}\n\n");
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!((&serial["device"], &file["device"]), (&json!("Tonoref"), &json!("Tonoref XML")));
        assert!(serial["measurement"]["right"]["refraction"]["sphere"] == 1.0 && serial["measurement"] == file["measurement"]);

        // Een half bestand komt nooit half door.
        std::fs::write(dir.join("Peeters.xml"), &tonoref_xml_sample()[..2000]).unwrap();
        let rejected = values("onleesbaar\"}\n\n");
        assert!(rejected["problem"].is_string() && rejected.get("text").is_none() && rejected.get("measurement").is_none());

        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "niets gewijzigd of verwijderd");
        let log = program.logbook.to_json().to_string();
        assert!(!["Janssens", "Peeters", "5.25", "TONOREF3"].iter().any(|s| log.contains(s)), "{log}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn website_opent_alleen_een_ingestelde_map_op_naam() {
        let program = start(None);
        let missing = "/tmp/dafke-eid-geheim-pad";
        program
            .devices
            .set(&json!({ "devices": [{ "name": "Map", "type": "folder", "path": missing }, { "name": "Tonoref", "type": "serial", "port": "x" }] }))
            .unwrap();
        let post = |origin: &str, body: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", program.port)).unwrap();
            let head =
                format!("POST /v1/devices/open HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n{}", program.port, from(origin));
            write!(stream, "{head}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        };
        assert!(post("https://eid.be", r#"{"device":"Map"}"#).starts_with("HTTP/1.1 403"));
        for body in [r#"{"device":"/tmp"}"#, r#"{"device":"../tmp"}"#, r#"{"path":"/tmp"}"#, r#"{"device":"Tonoref"}"#, "{}"] {
            assert!(post(APP, body).starts_with("HTTP/1.1 400"), "{body}");
        }
        let reply = post(APP, r#"{"device":"Map"}"#);
        assert!(reply.starts_with("HTTP/1.1 409") && !reply.contains("geheim-pad"), "{reply}");
        assert!(program.get("/v1/devices/open", &from(APP)).starts_with("HTTP/1.1 404"), "enkel met POST");
    }

    #[test]
    fn andere_websites_worden_geweigerd() {
        let program = start(None);
        let own = format!("Origin: http://127.0.0.1:{}\r\n", program.port);
        // De website mag de eID lezen, maar geen toestellen; en omgekeerd.
        for headers in [from("https://eid.be"), from("https://evil.be"), own, "Sec-Fetch-Site: cross-site\r\n".into(), String::new()] {
            for path in ["/v1/devices", "/v1/devices/events"] {
                let reply = program.get(path, &headers);
                assert!(reply.starts_with("HTTP/1.1 403") && !reply.contains("allow-origin"), "{path} {headers}: {reply}");
            }
        }
        for path in ["/v1/card", "/v1/status", "/v1/events", "/v1/test/devices", "/v1/test/log"] {
            assert!(program.get(path, &from(APP)).starts_with("HTTP/1.1 403"), "{path}");
        }
    }

    #[test]
    fn toegelaten_website_drukt_af_zonder_venster() {
        let program = start(None);
        let list = program.get("/v1/print", &from(PRINT_APP));
        assert!(list.starts_with("HTTP/1.1 200") && list.contains("access-control-allow-origin: https://druk.be"), "{list}");
        assert!(list.contains(r#"{"name":"Voorschrift","type":"document"}"#) && !list.contains(OFFICE), "{list}");

        let pdf =
            |query: &str, content: &str| program.post(&format!("/v1/print/document?{query}"), &from(PRINT_APP), "application/pdf", content);
        let label = |body: &str| program.post("/v1/print/label", &from(PRINT_APP), "application/json", body);
        assert!(pdf("kind=Voorschrift&copies=2", "%PDF-1.4 GEHEIM").starts_with("HTTP/1.1 200"));
        let reply = label(r#"{"kind":"Etiket","lines":["GEHEIM"],"code":{"type":"code128","value":"123"},"copies":3}"#);
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        let jobs = program.spooler.jobs();
        assert_eq!((jobs.len(), jobs[0].tray, jobs[0].copies, jobs[1].copies), (2, Some(2), 2, 3));
        assert_eq!(jobs[0].content, b"%PDF-1.4 GEHEIM");

        for (reply, status, code) in [
            (pdf("kind=Oud", "%PDF-1.4"), 409, "printer-missing"),
            (pdf("kind=Onbekend", "%PDF-1.4"), 404, "print-unknown-kind"),
            (pdf("kind=Voorschrift", "GEHEIM"), 400, "bad-request"),
            (pdf("kind=Voorschrift&copies=500", "%PDF-1.4"), 400, "bad-request"),
            (pdf("kind=Voorschrift&copies=x", "%PDF-1.4"), 400, "bad-request"),
            (label(r#"{"kind":"Etiket","lines":["a"],"copies":-1}"#), 400, "bad-request"),
            (label(r#"{"kind":"Etiket","lines":[]}"#), 400, "bad-request"),
            (program.post("/v1/print/document?kind=Voorschrift", &from(PRINT_APP), "text/plain", "%PDF-1.4"), 400, "bad-request"),
        ] {
            assert!(reply.starts_with(&format!("HTTP/1.1 {status}")) && reply.contains(code), "{reply}");
        }
        assert_eq!(program.spooler.jobs().len(), 2);
        let log = program.logbook.to_json().to_string();
        assert!(log.contains("Voorschrift") && !log.contains("GEHEIM"), "{log}");
    }

    #[test]
    fn andere_websites_drukken_niet_af() {
        let program = start(None);
        let own = format!("Origin: http://127.0.0.1:{}\r\n", program.port);
        // Ook niet wie de eID mag lezen of metingen krijgt.
        for headers in
            [from("https://eid.be"), from(APP), from("https://evil.be"), own, "Sec-Fetch-Site: cross-site\r\n".into(), String::new()]
        {
            let list = program.get("/v1/print", &headers);
            let print = program.post("/v1/print/document?kind=Voorschrift", &headers, "application/pdf", "%PDF-1.4");
            for reply in [list, print] {
                assert!(reply.starts_with("HTTP/1.1 403") && !reply.contains("allow-origin"), "{headers}: {reply}");
            }
        }
        for path in ["/v1/card", "/v1/devices", "/v1/test/printers", "/v1/test/printers/installed"] {
            assert!(program.get(path, &from(PRINT_APP)).starts_with("HTTP/1.1 403"), "{path}");
        }
        assert!(program.spooler.jobs().is_empty());
        program.printers.set(&json!({ "origins": [] })).unwrap();
        assert!(program.get("/v1/print", &from(PRINT_APP)).starts_with("HTTP/1.1 403"));
    }

    #[test]
    fn token_geldt_ook_voor_toestellen() {
        let program = start(Some("geheim"));
        assert!(program.get("/v1/devices", &from(APP)).starts_with("HTTP/1.1 401"));
        assert!(program.get("/v1/print", &from(PRINT_APP)).starts_with("HTTP/1.1 401"));
        assert!(program.get("/v1/devices?token=geheim", &from(APP)).starts_with("HTTP/1.1 401"));
        let headers = format!("{}Authorization: Bearer geheim\r\n", from(APP));
        assert!(program.get("/v1/devices", &headers).starts_with("HTTP/1.1 200"));
        let mut stream = program.open("/v1/devices/events?token=geheim", &from(APP));
        assert!(read_until(&mut stream, "event: devices").starts_with("HTTP/1.1 200"));
    }
}
