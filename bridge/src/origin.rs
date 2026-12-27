//! Welke websites mogen het programma gebruiken? Zelfde regels als `matchOrigin` in core/protocol.ts.

use crate::config::origin_key;
use crate::error::{EidError, Result};
use regex_lite::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const MAX_ORIGINS: usize = 50;

static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(https?)://(\*\.)?([a-z0-9-]+(?:\.[a-z0-9-]+)*|\[[0-9a-f:.]+\])(?::(\d{1,5}|\*))?$").expect("vaste regex")
});
static ORIGIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(https?)://([a-z0-9-]+(?:\.[a-z0-9-]+)*|\[[0-9a-f:.]+\])(?::(\d{1,5}))?$").expect("vaste regex"));

fn default_port(scheme: &str) -> &'static str {
    if scheme == "http" {
        "80"
    } else {
        "443"
    }
}

/// Weigert ongeldige patronen, en `*` alleen.
pub fn assert_pattern(pattern: &str) -> Result<()> {
    if PATTERN.is_match(&pattern.trim().to_lowercase()) {
        return Ok(());
    }
    Err(EidError::internal(format!(
        "Ongeldig origin-patroon: \"{pattern}\". Voorbeelden: https://app.voorbeeld.be, http://localhost:*, https://*.voorbeeld.be"
    )))
}

/// Past een Origin-header (altijd `schema://host[:poort]`) bij één van de patronen?
pub fn match_origin(origin: &str, patterns: &[String]) -> bool {
    let origin = origin.to_lowercase();
    let Some(o) = ORIGIN.captures(&origin) else { return false };
    let (scheme, host) = (&o[1], &o[2]);
    let port = o.get(3).map_or(default_port(scheme), |p| p.as_str());
    patterns.iter().any(|raw| {
        let raw = raw.trim().to_lowercase();
        let Some(p) = PATTERN.captures(&raw) else { return false };
        let host_ok = if p.get(2).is_some() { host.strip_suffix(&p[3]).is_some_and(|rest| rest.ends_with('.')) } else { host == &p[3] };
        let pattern_port = p.get(4).map_or(default_port(scheme), |p| p.as_str());
        &p[1] == scheme && host_ok && (pattern_port == "*" || pattern_port == port)
    })
}

/// Ontleedt en controleert een lijst van websites die de gebruiker op een eigen pagina toelaat.
pub fn parse_origins(value: &Value) -> Result<Vec<String>> {
    let bad = |message: String| EidError::new("bad-request", message);
    let list = value.as_array().ok_or_else(|| bad("Verwacht een lijst van websites".into()))?;
    if list.len() > MAX_ORIGINS {
        return Err(bad(format!("Hoogstens {MAX_ORIGINS} websites")));
    }
    let mut origins = Vec::new();
    for origin in list {
        let origin = origin_key(origin.as_str().unwrap_or(""));
        assert_pattern(&origin).map_err(|_| bad(format!("Geen geldige website: \"{origin}\". Voorbeeld: https://app.voorbeeld.be")))?;
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    Ok(origins)
}
