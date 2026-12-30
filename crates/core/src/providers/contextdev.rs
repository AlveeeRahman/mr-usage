//! Context.dev credits.
//!
//! Verified 2026-12-30 against
//! <https://docs.context.dev/api-reference/usage/retrieve>:
//! `GET https://api.context.dev/v1/org/usage`, `Authorization: Bearer <key>`.
//! 200 body `{credits_remaining, period: {start, credits_used} | null,
//! next_refill: {at, credits} | null, auto_topup, plan: {name, ...} | null,
//! key_metadata, request_id}`. `period` is null without monthly credits.
//!
//! No plan limit is reported. The limit shown is credits left plus credits used
//! this period. The next refill is not used for it, because prepaid credits come
//! on top of it and the balance can be larger.
//!
//! Cost: the page says "0 credits". Rate limit: 60 requests per minute.
//!
//! Errors: `{error_code, message, request_id, ...}`. 401 is a bad key. 403 with
//! `INSUFFICIENT_PERMISSIONS` is a key without `logs:read`. 429 and 500 are the
//! others. The page has no example of an error body.
//!
//! Fixture: `contextdev_200.json` is the page's example.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_timestamp};

pub struct ContextDev;

const ENDPOINT: &str = "https://api.context.dev/v1/org/usage";
const HOST: &str = "api.context.dev";

#[derive(Deserialize)]
struct Body {
    credits_remaining: Option<f64>,
    period: Option<Period>,
    next_refill: Option<Refill>,
    plan: Option<Plan>,
}

#[derive(Deserialize)]
struct Period {
    credits_used: Option<f64>,
}

#[derive(Deserialize)]
struct Refill {
    at: Option<String>,
    credits: Option<f64>,
}

#[derive(Deserialize)]
struct Plan {
    name: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error_code: Option<String>,
}

#[async_trait]
impl Provider for ContextDev {
    fn id(&self) -> &'static str {
        "contextdev"
    }

    fn display_name(&self) -> &'static str {
        "Context.dev"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.context.dev/api-reference/usage/retrieve"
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
        Category::Search
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make a Restricted key with only Account logs, usage, and browser profiles set to Read. It cannot spend credits, but it can also read your request logs. A Full access key can spend your credits.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(ENDPOINT, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        let code = serde_json::from_slice::<ErrorBody>(body).ok().and_then(|e| e.error_code);
        let no_scope = code.as_deref() == Some("INSUFFICIENT_PERMISSIONS");
        return Err(match status {
            StatusCode::FORBIDDEN if no_scope => ProviderError::Unsupported(
                "This key cannot read usage. In Context.dev, set its Account logs, usage, and browser profiles to Read.".into(),
            ),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ProviderError::Unauthorized,
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited {
                retry_after,
                message: error_message(body),
            },
            _ => ProviderError::Vendor(error_message(body).unwrap_or_else(|| http_status_message(status))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let remaining = count(parsed.credits_remaining).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(remaining);
    snapshot.limit = parsed
        .period
        .and_then(|p| count(p.credits_used))
        .map(|used| remaining.saturating_add(used));
    if let Some(name) = parsed.plan.and_then(|p| p.name) {
        snapshot.extra.push(("Plan".to_owned(), name));
    }
    if let Some(refill) = parsed.next_refill {
        snapshot.period_end = refill.at.as_deref().and_then(parse_timestamp).filter(|at| *at > now);
        if let Some(n) = count(refill.credits) {
            snapshot.extra.push(("Next refill".to_owned(), format!("{n} credits")));
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/contextdev_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(41_250), Some(100_000)));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-10-14T07:01:00Z");
        assert_eq!(
            s.extra,
            vec![
                ("Plan".to_owned(), "Pro".to_owned()),
                ("Next refill".to_owned(), "100000 credits".to_owned()),
            ]
        );
    }

    #[test]
    fn a_balance_without_monthly_credits_has_no_limit() {
        let body = r#"{"credits_remaining":900,"period":null,"next_refill":null,"plan":null}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!((s.remaining, s.limit, s.period_end), (Some(900), None, None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn a_past_refill_date_is_dropped() {
        let later: Timestamp = "2026-12-30T00:00:00Z".parse().unwrap();
        let s = parse(StatusCode::OK, None, OK.as_bytes(), later).unwrap();
        assert_eq!(s.period_end, None);
    }

    #[test]
    fn a_key_without_the_permission_is_not_a_bad_key() {
        let body = r#"{"error_code":"INSUFFICIENT_PERMISSIONS","required_permission":"logs:read","request_id":"r"}"#;
        assert!(matches!(run(StatusCode::FORBIDDEN, body), Err(ProviderError::Unsupported(_))));
        assert_eq!(run(StatusCode::FORBIDDEN, ""), Err(ProviderError::Unauthorized));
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
        for body in ["not json", "{}", r#"{"credits_remaining":-1}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
