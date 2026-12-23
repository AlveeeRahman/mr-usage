//! Similarweb data credits.
//!
//! Verified 2026-12-23 against <https://developers.similarweb.com/docs/check-capabilities>:
//! `GET https://api.similarweb.com/capabilities?api_key=<key>`. 200 body
//! `{remaining_hits, web_desktop_data, ...}`, where `remaining_hits` is
//! "Remaining data credits at the account level" and the rest lists the
//! countries and dates the account covers. No total is given.
//!
//! The key travels in the query string, as for SerpApi, because this page
//! documents nothing else. `net::Http` never lets the URL reach an error or a
//! log.
//!
//! The key: Similarweb describes no way to limit one. An admin can cap the
//! credits of the user who owns it
//! (<https://support.similarweb.com/hc/en-us/articles/22469174026397>).
//!
//! Cost: "There is no cost in terms of data credits for querying this endpoint."
//!
//! Errors (<https://developers.similarweb.com/docs/error-codes-rest>): 403 is
//! both a wrong key and an account with no credits left, and 429 too many
//! requests. No error body is published.
//!
//! Fixture: `similarweb_200.json` is the page's shortened example, closed off
//! with one country.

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

const ENDPOINT: &str = "https://api.similarweb.com/capabilities";
const HOST: &str = "api.similarweb.com";

#[derive(Deserialize)]
struct Body {
    remaining_hits: Option<f64>,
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
        "https://developers.similarweb.com/docs/check-capabilities"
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
            "Shows the data credits left for the whole account. Similarweb has no key that can only read this, so the key can also pull reports, which uses credits. Make a separate one just for Mr. Usage.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let auth = Auth::Query {
            name: "api_key",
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
            // Not taken for a rejected key, which would stop polling for good
            // on an account that is only waiting for new credits.
            StatusCode::FORBIDDEN => ProviderError::Vendor(
                "Similarweb refused the request. It gives the same answer for a wrong key and for an account with no data credits left."
                    .into(),
            ),
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited {
                retry_after,
                message: error_message(body),
            },
            s => ProviderError::Vendor(error_message(body).unwrap_or_else(|| http_status_message(s))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(count(parsed.remaining_hits.map(|n| n.max(0.0))).ok_or_else(malformed)?);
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
        assert_eq!((s.remaining, s.limit), (Some(24_763_083), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn a_403_keeps_polling_and_names_both_causes() {
        let Err(ProviderError::Vendor(m)) = run(StatusCode::FORBIDDEN, "") else {
            panic!("a 403 must not stop polling");
        };
        assert!(m.contains("wrong key") && m.contains("no data credits"), "{m}");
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
        for body in ["not json", "{}", r#"{"remaining_hits":"many"}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
