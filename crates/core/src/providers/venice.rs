//! Venice AI balances, read through the rate-limit endpoint.
//!
//! Verified 2026-12-23 against
//! <https://docs.venice.ai/api-reference/endpoint/api_keys/rate_limits> (API
//! version 20261217.123723): `GET https://api.venice.ai/api/v1/api_keys/rate_limits`,
//! `Authorization: Bearer <key>`. The key-types table in
//! <https://docs.venice.ai/api-reference/api-spec> lists this path as usable
//! with either an admin or an inference key. `GET /billing/balance` returns the
//! same balances but needs an admin key, so it is not used.
//!
//! 200 body `{data: {accessPermitted, apiTier: {id, isCharged}, balances: {USD,
//! DIEM, BUNDLED_CREDITS}, keyExpiration, nextEpochBegins, rateLimits: [...]}}`.
//! `USD` and `BUNDLED_CREDITS` are dollars. `DIEM` is Venice's own token balance,
//! renewed each epoch, so it is a line and never added to the dollars. It is
//! the main number only when there are no dollars. None of the three is marked
//! required.
//!
//! Cost: nothing, says
//! <https://docs.venice.ai/guides/getting-started/generating-api-key.md>.
//!
//! Errors: 401 and 500 `{"error": "<text>"}`. 403 is documented for a key
//! restricted to other IP addresses, so its text is shown instead of "rejected".
//!
//! Fixture: the page gives an example per field and no whole body, so
//! `venice_200.json` is those field examples assembled to the schema.
//! `rateLimits` lists every model and is never deserialized. A body over the
//! size cap would be refused. The real size is not documented.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_timestamp};

pub struct Venice;

const ENDPOINT: &str = "https://api.venice.ai/api/v1/api_keys/rate_limits";
const HOST: &str = "api.venice.ai";

#[derive(Deserialize)]
struct Body {
    data: Option<Data>,
}

/// `rateLimits` is deliberately absent: it repeats every model's limits.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    access_permitted: Option<bool>,
    balances: Option<Balances>,
    key_expiration: Option<String>,
    next_epoch_begins: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct Balances {
    usd: Option<f64>,
    diem: Option<f64>,
    bundled_credits: Option<f64>,
}

#[async_trait]
impl Provider for Venice {
    fn id(&self) -> &'static str {
        "venice"
    }

    fn display_name(&self) -> &'static str {
        "Venice AI"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.venice.ai/api-reference/endpoint/api_keys/rate_limits"
    }

    fn endpoint(&self) -> &'static str {
        ENDPOINT
    }

    fn allowed_host(&self) -> &'static str {
        HOST
    }

    fn unit(&self) -> Unit {
        Unit::Usd
    }

    fn category(&self) -> Category {
        Category::Llm
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make an Inference Only key just for Mr. Usage. An Admin key can also make and delete your other keys. Dollars include bundled plan credits. DIEM is a separate balance.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(ENDPOINT, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED => return Err(ProviderError::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => {
            return Err(ProviderError::RateLimited {
                retry_after,
                message: error_message(body),
            });
        }
        s if !s.is_success() => {
            return Err(ProviderError::Vendor(error_message(body).unwrap_or_else(|| http_status_message(s))));
        }
        _ => {}
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let data = parsed.data.ok_or_else(malformed)?;
    let balances = data.balances.ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    let bundled = balances.bundled_credits.and_then(signed_cents).map(|(left, _)| left);
    let diem = balances.diem.filter(|d| d.is_finite() && *d >= 0.0);
    let (left, owed) = balances.usd.and_then(signed_cents).unwrap_or_default();
    let dollars_left = left.saturating_add(bundled.unwrap_or(0));
    if dollars_left == 0 && diem.is_some_and(|d| d > 0.0) {
        // An account that runs on DIEM alone reads zero dollars.
        snapshot.unit = Some(Unit::Credits);
        snapshot.remaining = count(diem);
    } else if balances.usd.is_some() || bundled.is_some() || diem.is_some() {
        snapshot.remaining = Some(dollars_left);
    } else {
        return Err(malformed());
    }
    if owed > 0 {
        snapshot.extra.push(("Owed".to_owned(), dollars(owed)));
    }
    if let Some(bundled) = bundled.filter(|b| *b > 0) {
        snapshot.extra.push(("Bundled credits".to_owned(), dollars(bundled)));
    }
    if let Some(diem) = diem {
        snapshot.extra.push(("DIEM left".to_owned(), format!("{diem:.2}")));
        if let Some(at) = data.next_epoch_begins.as_deref().and_then(parse_timestamp) {
            snapshot
                .extra
                .push(("DIEM renews".to_owned(), at.strftime("%Y-%m-%d %H:%M UTC").to_string()));
        }
    }
    if let Some(at) = data.key_expiration.as_deref().and_then(parse_timestamp) {
        snapshot.extra.push(("Key expires".to_owned(), at.strftime("%Y-%m-%d").to_string()));
    }
    if data.access_permitted == Some(false) {
        snapshot.extra.push(("Inference".to_owned(), "Not allowed for this key".to_owned()));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/venice_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    fn extra<'a>(s: &'a Snapshot, label: &str) -> Option<&'a str> {
        s.extra.iter().find(|(k, _)| k == label).map(|(_, v)| v.as_str())
    }

    #[test]
    fn schema_200_adds_bundled_credits_and_keeps_diem_apart() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!(s.remaining, Some(7523));
        assert_eq!(s.limit, None);
        assert_eq!(s.unit, None);
        assert_eq!(
            s.extra,
            vec![
                ("Bundled credits".to_owned(), "$25.00".to_owned()),
                ("DIEM left".to_owned(), "100.02".to_owned()),
                ("DIEM renews".to_owned(), "2025-05-07 00:00 UTC".to_owned()),
                ("Key expires".to_owned(), "2025-06-01".to_owned()),
            ]
        );
    }

    #[test]
    fn overdraft_blocked_key_and_diem_only() {
        let s = run(StatusCode::OK, r#"{"data":{"accessPermitted":false,"balances":{"USD":-1.5}}}"#).unwrap();
        assert_eq!(s.remaining, Some(0));
        assert_eq!(extra(&s, "Owed"), Some("$1.50"));
        assert_eq!(extra(&s, "Inference"), Some("Not allowed for this key"));
        let s = run(StatusCode::OK, r#"{"data":{"balances":{"DIEM":12.75}}}"#).unwrap();
        assert_eq!((s.remaining, s.unit), (Some(12), Some(Unit::Credits)));
        assert_eq!(extra(&s, "DIEM left"), Some("12.75"));
        let s = run(StatusCode::OK, r#"{"data":{"balances":{"USD":0,"DIEM":12.75}}}"#).unwrap();
        assert_eq!((s.remaining, s.unit), (Some(12), Some(Unit::Credits)));
        let s = run(StatusCode::OK, r#"{"data":{"balances":{"USD":0,"DIEM":0}}}"#).unwrap();
        assert_eq!((s.remaining, s.unit), (Some(0), None));
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, r#"{"error":"Authentication failed"}"#),
            Err(ProviderError::Unauthorized)
        );
        // Documented 403 text.
        let ip = r#"{"error":"This API key is restricted to configured IP addresses, and this request's source IP is not allowed"}"#;
        assert!(matches!(run(StatusCode::FORBIDDEN, ip), Err(ProviderError::Vendor(m)) if m.contains("restricted to configured IP")));
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, "<html>"),
            Err(ProviderError::Vendor("The vendor returned HTTP 500.".into()))
        );
        assert!(matches!(
            parse(StatusCode::TOO_MANY_REQUESTS, Some(Duration::from_secs(9)), b"", Timestamp::UNIX_EPOCH),
            Err(ProviderError::RateLimited { retry_after: Some(d), message: None }) if d.as_secs() == 9
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"data":{}}"#, r#"{"data":{"balances":{}}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
