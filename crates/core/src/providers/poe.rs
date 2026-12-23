//! Poe point balance.
//!
//! Verified 2026-12-23 against
//! <https://creator.poe.com/api-reference/getCurrentBalance>:
//! `GET https://api.poe.com/usage/current_balance`, `Authorization: Bearer
//! <key>`. 200 body `{"current_point_balance": 295932027}`, which the page
//! describes as plan points and add-on points together.
//!
//! Cost: the page states no price and recommends the call for monitoring.
//!
//! Errors: 401 `authentication_error` is the only one documented for this path,
//! with no example body.
//!
//! Fixture: `poe_200.json` is the page's example verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Poe;

const ENDPOINT: &str = "https://api.poe.com/usage/current_balance";
const HOST: &str = "api.poe.com";

#[derive(Deserialize)]
struct Body {
    current_point_balance: Option<f64>,
}

#[async_trait]
impl Provider for Poe {
    fn id(&self) -> &'static str {
        "poe"
    }

    fn display_name(&self) -> &'static str {
        "Poe"
    }

    fn docs_url(&self) -> &'static str {
        "https://creator.poe.com/api-reference/getCurrentBalance"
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
        Category::Llm
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Poe describes no limited key. Any key can also spend your points and, until January 10, 2027, change or delete API bots you made, so make a separate one just for Mr. Usage. Counts plan points and add-on points together.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(ENDPOINT, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(ProviderError::Unauthorized),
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
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(count(parsed.current_point_balance).ok_or_else(malformed)?);
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/poe_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(295_932_027), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn errors_map() {
        let bad = r#"{"error":{"type":"authentication_error","message":"Invalid API key"}}"#;
        assert_eq!(run(StatusCode::UNAUTHORIZED, bad), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 500.".into()))
        );
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"current_point_balance":"many"}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
