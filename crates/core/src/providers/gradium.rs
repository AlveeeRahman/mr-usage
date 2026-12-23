//! Gradium speech credits.
//!
//! Verified 2026-12-23 against
//! <https://docs.gradium.ai/api-reference/endpoint/get-credits>:
//! `GET https://api.gradium.ai/api/usages/credits`, header `x-api-key`. 200 body
//! `{remaining_credits, allocated_credits, billing_period, next_rollover_date,
//! plan_name}`: "Summary of credits for current billing period". The first two
//! are required integers and `next_rollover_date` is a date or null.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: none documented, so the generic mapping applies.
//!
//! Fixture: the page has no example, so `gradium_200.json` is the smallest body
//! matching the schema.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_date};

pub struct Gradium;

const ENDPOINT: &str = "https://api.gradium.ai/api/usages/credits";
const HOST: &str = "api.gradium.ai";

#[derive(Deserialize)]
struct Body {
    remaining_credits: Option<f64>,
    allocated_credits: Option<f64>,
    next_rollover_date: Option<String>,
}

#[async_trait]
impl Provider for Gradium {
    fn id(&self) -> &'static str {
        "gradium"
    }

    fn display_name(&self) -> &'static str {
        "Gradium"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.gradium.ai/api-reference/endpoint/get-credits"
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
        Category::Media
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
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
    snapshot.remaining = Some(count(parsed.remaining_credits).ok_or_else(malformed)?);
    snapshot.limit = count(parsed.allocated_credits).filter(|a| *a > 0);
    snapshot.period_end = parsed.next_rollover_date.as_deref().and_then(parse_date);
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/gradium_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn schema_200_is_a_quota() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(42_000), Some(100_000)));
        assert_eq!(s.period_end.unwrap().to_string(), "2027-01-01T00:00:00Z");
        let s = run(
            StatusCode::OK,
            r#"{"remaining_credits":7,"allocated_credits":0,"next_rollover_date":null}"#,
        )
        .unwrap();
        assert_eq!((s.remaining, s.limit, s.period_end), (Some(7), None, None));
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, ""), Err(ProviderError::Unauthorized));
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
        for body in ["not json", "{}", r#"{"allocated_credits":5}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
