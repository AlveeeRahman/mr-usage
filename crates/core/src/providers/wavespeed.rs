//! WaveSpeedAI account balance.
//!
//! Verified 2026-12-23 against <https://wavespeed.ai/docs/check-balance>:
//! `GET https://api.wavespeed.ai/api/v3/balance`, `Authorization: Bearer <key>`.
//! 200 body `{code: 200, message: "success", data: {balance: 50.25}}` with the
//! balance a number in US dollars. In a team organization the key's creator must
//! be an Owner, Admin, Developer or Billing member, so a 403 shows the vendor's
//! text instead of "rejected".
//!
//! Cost: the page states no price for this call and suggests it for monitoring.
//!
//! Errors: the page's own sample treats any `code` other than 200 as a failure
//! described by `message`, so that is checked even on HTTP 200. No error status
//! is documented for this call.
//!
//! Fixture: `wavespeed_200.json` is the page's example verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct WaveSpeed;

const ENDPOINT: &str = "https://api.wavespeed.ai/api/v3/balance";
const HOST: &str = "api.wavespeed.ai";

#[derive(Deserialize)]
struct Body {
    code: Option<i64>,
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    balance: Option<f64>,
}

#[async_trait]
impl Provider for WaveSpeed {
    fn id(&self) -> &'static str {
        "wavespeed"
    }

    fn display_name(&self) -> &'static str {
        "WaveSpeedAI"
    }

    fn docs_url(&self) -> &'static str {
        "https://wavespeed.ai/docs/check-balance"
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
        Category::Media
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
    if parsed.code == Some(401) {
        return Err(ProviderError::Unauthorized);
    }
    if parsed.code.is_some_and(|c| c != 200) {
        return Err(error_message(body).map_or_else(malformed, ProviderError::Vendor));
    }
    let balance = parsed.data.and_then(|d| d.balance);
    let (left, owed) = balance.and_then(signed_cents).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(left);
    if owed > 0 {
        snapshot.extra.push(("Owed".to_owned(), dollars(owed)));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/wavespeed_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses_in_cents() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(5025), None));
        assert!(s.extra.is_empty());
        let s = run(StatusCode::OK, &OK.replace("50.25", "-2.5")).unwrap();
        assert_eq!(s.remaining, Some(0));
        assert_eq!(s.extra, vec![("Owed".to_owned(), "$2.50".to_owned())]);
    }

    #[test]
    fn errors_map() {
        let failed = r#"{"code":5000,"message":"Internal Error"}"#;
        assert_eq!(run(StatusCode::OK, failed), Err(ProviderError::Vendor("Internal Error".into())));
        assert_eq!(run(StatusCode::UNAUTHORIZED, failed), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::OK, r#"{"code":401,"message":"Unauthorized"}"#),
            Err(ProviderError::Unauthorized)
        );
        // The key is real, but its creator's team role may not read the balance.
        assert_eq!(
            run(StatusCode::FORBIDDEN, r#"{"code":403,"message":"Role not allowed"}"#),
            Err(ProviderError::Vendor("Role not allowed".into()))
        );
        assert_eq!(
            run(StatusCode::BAD_GATEWAY, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 502.".into()))
        );
        assert_eq!(
            run(StatusCode::TOO_MANY_REQUESTS, failed),
            Err(ProviderError::RateLimited {
                retry_after: None,
                message: Some("Internal Error".into())
            })
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"code":200,"data":{}}"#, r#"{"code":7}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
