//! Meshy API credits.
//!
//! Verified 2026-12-23 against <https://docs.meshy.ai/api/v2/balance>:
//! `GET https://api.meshy.ai/openapi/v2/balance`, `Authorization: Bearer <key>`.
//! 200 body `{balance, monthly_credits, permanent_credits, monthly_resets_at}`.
//! `balance` is what can be spent, usually the sum of the other two and lower
//! when a member or workspace limit applies. `monthly_resets_at` is Unix
//! milliseconds, can be `null`, and can lie in the past on an account that does
//! not refresh, so a past date is dropped. On a team the figures are the team's
//! pool. The response has no plan limit.
//!
//! The page says "Calling this endpoint is free." It also says `balance` ignores
//! a credit limit set on the API key itself.
//!
//! Errors: 401 (missing or invalid key) and 429 with `Retry-After` documented,
//! with no example body.
//!
//! Fixture: `meshy_200.json` is the page's example verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Meshy;

const ENDPOINT: &str = "https://api.meshy.ai/openapi/v2/balance";
const HOST: &str = "api.meshy.ai";

#[derive(Deserialize)]
struct Body {
    balance: Option<f64>,
    monthly_credits: Option<f64>,
    permanent_credits: Option<f64>,
    monthly_resets_at: Option<i64>,
}

#[async_trait]
impl Provider for Meshy {
    fn id(&self) -> &'static str {
        "meshy"
    }

    fn display_name(&self) -> &'static str {
        "Meshy"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.meshy.ai/api/v2/balance"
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

    fn note(&self) -> Option<&'static str> {
        Some("A credit limit set on the API key itself is not counted.")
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
    snapshot.remaining = Some(count(parsed.balance).ok_or_else(malformed)?);
    snapshot.period_end = parsed
        .monthly_resets_at
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .filter(|at| *at > now);
    for (label, value) in [
        ("Monthly credits", parsed.monthly_credits),
        ("Credits that do not expire", parsed.permanent_credits),
    ] {
        if let Some(n) = count(value) {
            snapshot.extra.push((label.to_owned(), n.to_string()));
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/meshy_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(1000), None));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-11-01T00:00:00Z");
        assert_eq!(
            s.extra,
            vec![
                ("Monthly credits".to_owned(), "600".to_owned()),
                ("Credits that do not expire".to_owned(), "400".to_owned()),
            ]
        );
    }

    #[test]
    fn a_past_or_null_refresh_date_is_dropped() {
        let later: Timestamp = "2026-12-23T00:00:00Z".parse().unwrap();
        let s = parse(StatusCode::OK, None, OK.as_bytes(), later).unwrap();
        assert_eq!(s.period_end, None);
        let s = run(StatusCode::OK, &OK.replace("1793491200000", "null")).unwrap();
        assert_eq!(s.period_end, None);
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, ""), Err(ProviderError::Unauthorized));
        assert_eq!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(7)),
                b"",
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(Duration::from_secs(7)),
                message: None
            })
        );
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, r#"{"message":"Something broke"}"#),
            Err(ProviderError::Vendor("Something broke".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"balance":-1}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
