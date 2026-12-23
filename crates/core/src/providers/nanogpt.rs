//! NanoGPT account balance.
//!
//! Verified 2026-12-23 against
//! <https://docs.nano-gpt.com/api-reference/endpoint/check-balance>:
//! `POST https://api.nano-gpt.com/api/check-balance`, header `x-api-key`. The
//! schema lists no request body, so an empty JSON object is sent. 200 body
//! `{usd_balance, nano_balance, nanoDepositAddress}` with both amounts as decimal
//! strings. The deposit address identifies the account's wallet and is never
//! deserialized.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: 400 `{"error": <number>, "message": "<text>"}` is the only one
//! documented.
//!
//! Fixture: the page gives an example per field and no whole body, so
//! `nanogpt_200.json` is those three examples assembled to the schema.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{decimal, dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct NanoGpt;

const ENDPOINT: &str = "https://api.nano-gpt.com/api/check-balance";
const HOST: &str = "api.nano-gpt.com";

/// The wallet's deposit address is deliberately absent.
#[derive(Deserialize)]
struct Body {
    usd_balance: Option<String>,
    nano_balance: Option<String>,
}

#[async_trait]
impl Provider for NanoGpt {
    fn id(&self) -> &'static str {
        "nanogpt"
    }

    fn display_name(&self) -> &'static str {
        "NanoGPT"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.nano-gpt.com/api-reference/endpoint/check-balance"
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
            "NanoGPT has no read-only key for this call. Any key can also spend your balance or give it away in an invitation, so make a separate one just for Mr. Usage.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let auth = Auth::Header {
            name: "x-api-key",
            prefix: "",
            value: key,
        };
        let response = http.post_json(ENDPOINT, HOST, auth, &[], "{}").await?;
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
    let (left, owed) = decimal(parsed.usd_balance.as_deref())
        .and_then(signed_cents)
        .ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(left);
    if owed > 0 {
        snapshot.extra.push(("Owed".to_owned(), dollars(owed)));
    }
    if let Some(nano) = decimal(parsed.nano_balance.as_deref()).filter(|n| *n > 0.0) {
        snapshot.extra.push(("Nano balance".to_owned(), format!("{nano:.4} XNO")));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/nanogpt_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn schema_200_parses_in_cents() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(12947), None));
        assert_eq!(s.extra, vec![("Nano balance".to_owned(), "26.7180 XNO".to_owned())]);
    }

    #[test]
    fn the_deposit_address_does_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        assert!(!dump.contains("nano_1"), "{dump}");
    }

    #[test]
    fn errors_map() {
        // The documented error shape, where `error` is a number.
        let documented = r#"{"error":400,"message":"Unexpected error"}"#;
        assert_eq!(
            run(StatusCode::BAD_REQUEST, documented),
            Err(ProviderError::Vendor("Unexpected error".into()))
        );
        assert_eq!(run(StatusCode::UNAUTHORIZED, documented), Err(ProviderError::Unauthorized));
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"usd_balance":"lots"}"#, r#"{"usd_balance":"NaN"}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
