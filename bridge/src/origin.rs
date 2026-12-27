//! Welke websites mogen het programma gebruiken? Zelfde regels als `matchOrigin` in core/protocol.ts.

use crate::error::{EidError, Result};
use regex_lite::Regex;
use std::sync::LazyLock;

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
