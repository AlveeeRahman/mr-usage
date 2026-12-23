//! OpenUncensored prepaid balance.
//!
//! Verified 2026-12-23 against <https://openuncensored.com/docs>:
//! `GET https://api.openuncensored.com/v1/credits`, `Authorization: Bearer
//! <key>`, with the same key that runs inference. 200 body `{object: "credits",
//! data: {remaining_usd, balance_usd, pending_usage_usd, currency,
//! top_up_url}}`. `remaining_usd` is the balance less usage not billed yet, and
//! the page says it can go slightly below zero.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{"error": {"message", "type", "param", "code", "metadata"}}` with
//! 401 `invalid_api_key`, 402 `insufficient_quota`, 429 `concurrency_limit` or
//! `rate_limit_exceeded` with `Retry-After`, 500 `internal_error` and 503
//! `not_ready` documented. No example error body is published, so the tests
//! build one from that schema.
//!
//! Fixture: `openuncensored_200.json` is the page's example verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct OpenUncensored;

const ENDPOINT: &str = "https://api.openuncensored.com/v1/credits";
const HOST: &str = "api.openuncensored.com";

#[derive(Deserialize)]
struct Body {
    data: Option<Data>,
}

/// `top_up_url` is left out: the app opens no vendor links.
#[derive(Deserialize)]
struct Data {
    remaining_usd: Option<f64>,
    pending_usage_usd: Option<f64>,
    currency: Option<String>,
}

#[async_trait]
impl Provider for OpenUncensored {
    fn id(&self) -> &'static str {
        "openuncensored"
    }

    fn display_name(&self) -> &'static str {
        "OpenUncensored"
    }

    fn docs_url(&self) -> &'static str {
        "https://openuncensored.com/docs"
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
    let data = parsed.data.ok_or_else(malformed)?;
    if data.currency.is_some_and(|c| !c.eq_ignore_ascii_case("usd")) {
        return Err(malformed());
    }
    let (left, owed) = data.remaining_usd.and_then(signed_cents).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(left);
    if owed > 0 {
        snapshot.extra.push(("Owed".to_owned(), dollars(owed)));
    }
    if let Some((pending, _)) = data.pending_usage_usd.and_then(signed_cents).filter(|(p, _)| *p > 0) {
        snapshot.extra.push(("Usage not billed yet".to_owned(), dollars(pending)));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/openuncensored_200.json");
    /// Built from the documented error schema. The page shows no example.
    const BAD_KEY: &str =
        r#"{"error":{"message":"Invalid API key.","type":"authentication_error","param":null,"code":"invalid_api_key","metadata":null}}"#;

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses_in_cents() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!(s.remaining, Some(418));
        assert_eq!((s.limit, s.spent, s.unit), (None, None, None));
        assert_eq!(s.extra, vec![("Usage not billed yet".to_owned(), "$0.02".to_owned())]);
    }

    #[test]
    fn a_balance_below_zero_shows_what_is_owed() {
        let s = run(StatusCode::OK, &OK.replace("4.18", "-0.31")).unwrap();
        assert_eq!(s.remaining, Some(0));
        assert_eq!(s.extra[0], ("Owed".to_owned(), "$0.31".to_owned()));
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, BAD_KEY), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::PAYMENT_REQUIRED, &BAD_KEY.replace("Invalid API key.", "Out of credit.")),
            Err(ProviderError::Vendor("Out of credit.".into()))
        );
        assert_eq!(
            run(StatusCode::SERVICE_UNAVAILABLE, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 503.".into()))
        );
        assert_eq!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(3)),
                BAD_KEY.replace("Invalid API key.", "Slow down.").as_bytes(),
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(Duration::from_secs(3)),
                message: Some("Slow down.".into())
            })
        );
    }

    #[test]
    fn unparseable_200_and_other_currencies_are_malformed() {
        for body in ["not json", "{}", r#"{"data":{}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
        assert_eq!(run(StatusCode::OK, &OK.replace("\"usd\"", "\"eur\"")), Err(malformed()));
    }
}
