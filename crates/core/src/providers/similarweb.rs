//! Similarweb data credits.
//!
//! Verified 2026-12-23 against <https://developers.similarweb.com/reference/get-credits>:
//! `GET https://api.similarweb.com/v3/batch/credits`, header `api-key: <key>`.
//! 200 body `{"credits": <integer>}`, "the current amount of remaining data
//! credits for the entire account". No total is given.
//!
//! `GET /capabilities` gives the same number, but its page documents the key only
//! in the address, and it lists every country and date the account covers. One
//! key works for both APIs
//! (<https://support.similarweb.com/hc/en-us/articles/22469174026397>).
//!
//! The key: Similarweb describes no way to limit one. An admin can cap the
//! credits of the user who owns it (same article). This call does not show that
//! cap.
//!
//! Cost: "These endpoints are free of charge and will not consume your quota!"
//! (<https://developers.similarweb.com/docs/api-discovery-endpoints>).
//!
//! Errors (<https://developers.similarweb.com/docs/error-codes-batch>): 400, 401
//! for a wrong key or an inactive account, 429 and 500. No error body is
//! published.
//!
//! Fixture: `similarweb_200.json` is the page's example.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Similarweb;

const ENDPOINT: &str = "https://api.similarweb.com/v3/batch/credits";
const HOST: &str = "api.similarweb.com";

#[derive(Deserialize)]
struct Body {
    credits: Option<f64>,
}

#[async_trait]
impl Provider for Similarweb {
    fn id(&self) -> &'static str {
        "similarweb"
    }

    fn display_name(&self) -> &'static str {
        "Similarweb"
    }

    fn docs_url(&self) -> &'static str {
        "https://developers.similarweb.com/reference/get-credits"
    }

    fn endpoint(&self) -> &'static str {
        ENDPOINT
    }

    fn allowed_host(&self) -> &'static str {
        HOST
    }

    fn unit(&self) -> Unit {
        Unit::Credits
    }

    fn category(&self) -> Category {
        Category::Seo
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Shows the data credits left for the whole account, not a cap set on one user. Similarweb has no key that can only read this, so the key can also pull reports, which uses credits. Make a separate one just for Mr. Usage.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let auth = Auth::Header {
            name: "api-key",
            prefix: "",
            value: key,
        };
        let response = http.get(ENDPOINT, HOST, auth).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        return Err(match status {
            StatusCode::UNAUTHORIZED => ProviderError::Unauthorized,
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited {
                retry_after,
                message: error_message(body),
            },
            s => ProviderError::Vendor(error_message(body).unwrap_or_else(|| http_status_message(s))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(count(parsed.credits.map(|n| n.max(0.0))).ok_or_else(malformed)?);
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/similarweb_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(1234), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, ""), Err(ProviderError::Unauthorized));
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
        assert_eq!(
            run(StatusCode::BAD_GATEWAY, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 502.".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"credits":"many"}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
