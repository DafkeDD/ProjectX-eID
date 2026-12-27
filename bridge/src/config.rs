//! Instellingen en waar ze vandaan komen. Volgorde (eerste wint): opdrachtregel, omgevingsvariabelen,
//! config.json, ingebakken bij het bouwen, standaardwaarden. Zelfde config.json als het Node-programma.

use crate::error::{EidError, Result};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const DEFAULT_PORT: u16 = 47820;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub port: Option<u16>,
    pub origins: Option<Vec<String>>,
    pub auth_origins: Option<Vec<String>>,
    pub token: Option<String>,
    pub testpage: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub port: u16,
    pub origins: Vec<String>,
    pub auth_origins: Vec<String>,
    pub token: Option<String>,
    pub testpage: bool,
}

/// Lijst met komma's → opgeschoonde lijst.
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

impl Config {
    pub fn from_json(value: &Value, source: &str) -> Result<Self> {
        let fail = |what: &str| EidError::internal(format!("{source}: {what}"));
        let raw = value.as_object().ok_or_else(|| fail("verwacht een object"))?;
        let list = |key: &str| -> Result<Option<Vec<String>>> {
            let Some(value) = raw.get(key) else { return Ok(None) };
            let wrong = || fail(&format!("\"{key}\" moet een lijst van teksten zijn"));
            let items = value.as_array().ok_or_else(wrong)?;
            let texts: Option<Vec<&str>> = items.iter().map(|i| i.as_str().map(str::trim)).collect();
            Ok(Some(texts.ok_or_else(wrong)?.into_iter().filter(|s| !s.is_empty()).map(String::from).collect()))
        };
        let port = raw.get("port").map(|p| p.as_u64().and_then(|p| u16::try_from(p).ok()));
        let token = raw.get("token").map(|t| t.as_str().ok_or_else(|| fail("\"token\" moet tekst zijn"))).transpose()?;
        let testpage = raw.get("testpage").map(|t| t.as_bool().ok_or_else(|| fail("\"testpage\" moet true of false zijn")));
        Ok(Self {
            port: port.map(|p| p.ok_or_else(|| fail("\"port\" moet een getal tussen 0 en 65535 zijn"))).transpose()?,
            origins: list("origins")?,
            auth_origins: list("authOrigins")?,
            token: token.filter(|t| !t.is_empty()).map(String::from),
            testpage: testpage.transpose()?,
        })
    }

    /// Ontleedt de inhoud van config.json (met of zonder BOM).
    pub fn parse(text: &str, source: &str) -> Result<Self> {
        let value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| EidError::internal(format!("{source}: geen geldige JSON")))?;
        Self::from_json(&value, source)
    }

    /// Leest een bestand; `None` als het niet bestaat.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let source = path.display().to_string();
        match std::fs::read(path) {
            Ok(bytes) => Self::parse(&String::from_utf8_lossy(&bytes), &source).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(EidError::internal(format!("{source}: {e}"))),
        }
    }

    pub fn from_env(env: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |name: &str| env(name).filter(|v| !v.is_empty());
        let list = |name: &str| get(name).map(|v| split_list(&v)).filter(|l| !l.is_empty());
        let port = get("DAFKE_EID_PORT").map(|p| p.trim().parse());
        Ok(Self {
            port: port.transpose().map_err(|_| EidError::internal("DAFKE_EID_PORT is geen geldige poort"))?,
            origins: list("DAFKE_EID_ORIGINS"),
            auth_origins: list("DAFKE_EID_AUTH_ORIGINS"),
            token: get("DAFKE_EID_TOKEN"),
            testpage: get("DAFKE_EID_TESTPAGE").map(|v| !["0", "false", "nee", "no", "off"].contains(&v.to_lowercase().as_str())),
        })
    }

    /// Ingebakken bij het bouwen (scripts/build-bridge.mjs), nooit een token.
    pub fn embedded() -> Self {
        option_env!("DAFKE_EID_EMBEDDED").and_then(|text| Self::parse(text, "ingebakken").ok()).unwrap_or_default()
    }

    /// Per instelling wint `self`, anders `other`.
    pub fn or(self, other: Self) -> Self {
        Self {
            port: self.port.or(other.port),
            origins: self.origins.or(other.origins),
            auth_origins: self.auth_origins.or(other.auth_origins),
            token: self.token.or(other.token),
            testpage: self.testpage.or(other.testpage),
        }
    }

    pub fn resolve(self) -> Resolved {
        let defaults = || vec!["http://localhost:*".into(), "http://127.0.0.1:*".into()];
        Resolved {
            port: self.port.unwrap_or(DEFAULT_PORT),
            origins: self.origins.filter(|o| !o.is_empty()).unwrap_or_else(defaults),
            auth_origins: self.auth_origins.unwrap_or_default(),
            token: self.token,
            testpage: self.testpage.unwrap_or(true),
        }
    }

    /// Inhoud van config.json.
    pub fn to_file(&self) -> String {
        let mut out = Map::new();
        let mut put = |key: &str, value: Option<Value>| value.map(|v| out.insert(key.into(), v));
        put("port", self.port.map(Value::from));
        put("origins", self.origins.as_ref().map(|o| json!(o)));
        put("authOrigins", self.auth_origins.as_ref().map(|o| json!(o)));
        put("token", self.token.as_ref().map(|t| json!(t)));
        put("testpage", self.testpage.map(Value::from));
        serde_json::to_string_pretty(&out).unwrap_or_default() + "\n"
    }
}

/// Zelfde website, ongeacht hoofdletters of een slash op het einde.
pub fn origin_key(origin: &str) -> String {
    origin.trim().to_lowercase().trim_end_matches('/').into()
}

/// Lijsten samenvoegen zonder dubbels; de volgorde van de eerste lijst blijft.
pub fn union(first: &[String], second: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for origin in first.iter().chain(second) {
        if !out.iter().any(|o| origin_key(o) == origin_key(origin)) {
            out.push(origin.clone());
        }
    }
    out
}

/// Bij (her)installeren: opgegeven opties winnen, dan de bestaande config.json, dan de ingebakken
/// waarden. Websites uit config.json en ingebakken websites worden samengevoegd, zodat een nieuwe
/// versie met extra websites meteen werkt.
pub fn merge_install(embedded: Config, existing: Option<Config>, given: Config) -> Config {
    let existing = existing.unwrap_or_default();
    let lists = |given: &Option<Vec<String>>, old: &Option<Vec<String>>, new: &Option<Vec<String>>| match (given, old, new) {
        (Some(given), ..) => Some(given.clone()),
        (None, None, None) => None,
        (None, old, new) => Some(union(old.as_deref().unwrap_or_default(), new.as_deref().unwrap_or_default())),
    };
    let origins = lists(&given.origins, &existing.origins, &embedded.origins);
    let auth_origins = lists(&given.auth_origins, &existing.auth_origins, &embedded.auth_origins);
    Config { origins, auth_origins, ..given.or(existing).or(embedded) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Config {
        Config::parse(text, "test").unwrap()
    }

    #[test]
    fn lagen_en_standaardwaarden() {
        let env = |name: &str| (name == "DAFKE_EID_ORIGINS").then(|| "https://env.be, https://b.be".to_string());
        let file = config("\u{feff}{\"port\": 1, \"origins\": [\"https://file.be\"], \"testpage\": false}");
        let r = Config::default().or(Config::from_env(env).unwrap()).or(file).resolve();
        assert_eq!((r.port, r.testpage), (1, false));
        assert_eq!(r.origins, ["https://env.be", "https://b.be"]);
        assert_eq!(config("{\"origins\": []}").resolve().origins.len(), 2);
    }

    #[test]
    fn weigert_foute_instellingen() {
        for text in ["[]", "{", "{\"port\": 70000}", "{\"origins\": \"x\"}", "{\"origins\": [1]}", "{\"token\": 1}", "{\"testpage\": 1}"] {
            assert!(Config::parse(text, "test").is_err(), "{text}");
        }
        assert!(Config::from_env(|n| (n == "DAFKE_EID_PORT").then(|| "abc".into())).is_err());
    }

    #[test]
    fn samenvoegen_bij_een_update() {
        let merged = merge_install(
            config("{\"port\": 5, \"origins\": [\"https://b.be\", \"https://c.be\"], \"authOrigins\": [\"https://x.be\"]}"),
            Some(config("{\"port\": 9, \"origins\": [\"https://a.be\", \"https://B.be/\"], \"token\": \"t\"}")),
            config("{\"authOrigins\": [\"https://z.be\"]}"),
        );
        let expected = "{\"port\": 9, \"origins\": [\"https://a.be\", \"https://B.be/\", \"https://c.be\"], \"authOrigins\": [\"https://z.be\"], \"token\": \"t\"}";
        assert_eq!(merged, config(expected));
        assert_eq!(config(&merged.to_file()), merged);
    }
}
