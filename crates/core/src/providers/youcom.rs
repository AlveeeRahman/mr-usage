//! You.com API credit balance.
//!
//! Verified 2026-12-23 against
//! <https://you.com/docs/api-reference/billing/get-account-balance>:
//! `GET https://api.you.com/v1/billing/account_balance`, header `X-API-Key`.
//! 200 body `{data: {type: "account", id, attributes: {balance}}}` where
//! `balance` is a number of US cents that can have a fraction. An
//! organization's key reads the organization's shared pool. `id` is a hashed
//! account identifier and is never deserialized.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{"detail": "<text>"}` with 401 (problem with the key), 403 ("API key
//! lacks scope for this path") and 500 documented, with no example body.
//!
//! Fixture: `youcom_200.json` is the page's example verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, detail_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct YouCom;

const ENDPOINT: &str = "https://api.you.com/v1/billing/account_balance";
const HOST: &str = "api.you.com";

#[derive(Deserialize)]
struct Body {
    data: Option<Data>,
}

/// The account identifier is deliberately absent.
#[derive(Deserialize)]
struct Data {
    attributes: Option<Attributes>,
}

#[derive(Deserialize)]
struct Attributes {
    balance: Option<f64>,
}

#[async_trait]
impl Provider for YouCom {
    fn id(&self) -> &'static str {
        "youcom"
    }

    fn display_name(&self) -> &'static str {
        "You.com"
    }

    fn docs_url(&self) -> &'static str {
        "https://you.com/docs/api-reference/billing/get-account-balance"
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
        Category::Search
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some("Make a separate key just for Mr. Usage and set a spending cap on it at You.com.")
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let auth = Auth::Header {
            name: "x-api-key",
            prefix: "",
            value: key,
        };
        let response = http.get(ENDPOINT, HOST, auth).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED => return Err(ProviderError::Unauthorized),
        // The key is real but may not read billing.
        StatusCode::FORBIDDEN => {
            return Err(ProviderError::Unsupported(
                "This key cannot read billing. Create a You.com key that has the billing scope.".into(),
            ));
        }
        StatusCode::TOO_MANY_REQUESTS => {
            return Err(ProviderError::RateLimited {
                retry_after,
                message: detail_message(body),
            });
        }
        s if !s.is_success() => {
            return Err(ProviderError::Vendor(
                detail_message(body).unwrap_or_else(|| http_status_message(s)),
            ));
        }
        _ => {}
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let balance = parsed.data.and_then(|d| d.attributes).and_then(|a| a.balance);
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(count(balance).ok_or_else(malformed)?);
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/youcom_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_is_already_in_cents() {
        let s = run(StatusCode::OK, OK).unwrap();
        // The page: 718924.5 is $7,189.24.
        assert_eq!((s.remaining, s.limit), (Some(718_924), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn the_account_id_does_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        assert!(!dump.contains("e48a0acc"), "{dump}");
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, r#"{"detail":"bad key"}"#),
            Err(ProviderError::Unauthorized)
        );
        assert!(matches!(
            run(StatusCode::FORBIDDEN, r#"{"detail":"no scope"}"#),
            Err(ProviderError::Unsupported(m)) if m.contains("cannot read billing")
        ));
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, r#"{"detail":"auth middleware failed"}"#),
            Err(ProviderError::Vendor("auth middleware failed".into()))
        );
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"data":{"attributes":{}}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
