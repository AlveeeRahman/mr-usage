//! Resend email quota.
//!
//! Verified 2026-12-23 against
//! <https://resend.com/docs/api-reference/usage/retrieve-usage>:
//! `GET https://api.resend.com/usage`, `Authorization: Bearer <key>`. 200 body
//! `{object, emails: {daily, monthly}, contacts, segments, broadcasts, ...}`
//! where `daily` and `monthly` are `{used, limit, sent, received, resets_at}`.
//! `used` counts sent and received mail. The daily limit is null on a paid
//! sending plan. The monthly limit is always a number.
//!
//! The main number is whichever limit has fewer emails left. On the free plan
//! that is the one that stops mail first. A paid plan goes on sending past its
//! monthly quota and bills the extra
//! (<https://resend.com/docs/knowledge-base/account-quotas-and-limits>), so the
//! card then shows zero left and how far over it is.
//!
//! The key: only a Full access key can read usage
//! (<https://resend.com/changelog/account-usage-api>). The other kind, Sending
//! access, can only send. Resend has nothing between the two
//! (<https://resend.com/docs/dashboard/api-keys/permissions>). A Full access
//! key can send mail and change or delete anything in the account, so this
//! module makes the one call that `requests::REQUESTS` lists for it.
//!
//! Cost: the pages state no price and no separate limit for this call.
//!
//! Errors: `{statusCode, name, message}`
//! (<https://resend.com/docs/api-reference/errors>). A Sending access key gets
//! 401 `restricted_api_key`. A wrong key gets 400 or 401 `validation_error`
//! with "API key is invalid". 403 means the key is suspended, not active or
//! lacks a scope.
//!
//! Fixtures: `resend_200.json` holds the values of the page's example.
//! `resend_401_restricted.json` is built from the errors page.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_timestamp};

pub struct Resend;

const ENDPOINT: &str = "https://api.resend.com/usage";
const HOST: &str = "api.resend.com";

#[derive(Deserialize)]
struct Body {
    emails: Option<Emails>,
}

#[derive(Deserialize)]
struct Emails {
    daily: Option<Quota>,
    monthly: Option<Quota>,
}

#[derive(Deserialize)]
struct Quota {
    used: Option<f64>,
    limit: Option<f64>,
    resets_at: Option<String>,
}

/// A quota that has a limit: what is left, the limit, and when it resets.
struct Left {
    remaining: u64,
    over: u64,
    limit: u64,
    resets: Option<Timestamp>,
}

impl Quota {
    fn left(&self) -> Option<Left> {
        let (limit, used) = (count(self.limit)?, count(self.used)?);
        Some(Left {
            remaining: limit.saturating_sub(used),
            over: used.saturating_sub(limit),
            limit,
            resets: self.resets_at.as_deref().and_then(parse_timestamp),
        })
    }
}

#[async_trait]
impl Provider for Resend {
    fn id(&self) -> &'static str {
        "resend"
    }

    fn display_name(&self) -> &'static str {
        "Resend"
    }

    fn docs_url(&self) -> &'static str {
        "https://resend.com/docs/api-reference/usage/retrieve-usage"
    }

    fn endpoint(&self) -> &'static str {
        ENDPOINT
    }

    fn allowed_host(&self) -> &'static str {
        HOST
    }

    fn unit(&self) -> Unit {
        Unit::Emails
    }

    fn category(&self) -> Category {
        Category::Email
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Resend shows usage only to a Full access key. That key can also send mail and change or delete anything in your Resend account. Make a separate one just for Mr. Usage, so you can delete it without touching the key your website sends with.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(ENDPOINT, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    name: Option<String>,
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        let name = serde_json::from_slice::<ErrorBody>(body).ok().and_then(|e| e.name);
        let message = error_message(body);
        let bad_key = message
            .as_deref()
            .is_some_and(|m| m.to_ascii_lowercase().contains("api key is invalid"));
        return Err(match status {
            StatusCode::UNAUTHORIZED if name.as_deref() == Some("restricted_api_key") => ProviderError::Unsupported(
                "This key can only send mail, so Resend does not show it your usage. Make a separate Full access key just for Mr. Usage."
                    .into(),
            ),
            StatusCode::UNAUTHORIZED => ProviderError::Unauthorized,
            StatusCode::BAD_REQUEST if bad_key => ProviderError::Unauthorized,
            // Suspended, not active, or missing a scope: only a new key helps.
            StatusCode::FORBIDDEN => ProviderError::Unsupported(message.unwrap_or_else(|| http_status_message(status))),
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited { retry_after, message },
            s => ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(s))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let emails = parsed.emails.ok_or_else(malformed)?;
    let monthly = emails.monthly.and_then(|q| q.left()).ok_or_else(malformed)?;
    let daily = emails.daily.and_then(|q| q.left());
    let mut snapshot = Snapshot::at(now);
    if let Some(d) = &daily {
        for (label, q) in [("Left today", d), ("Left this month", &monthly)] {
            snapshot.extra.push((label.to_owned(), format!("{} of {}", q.remaining, q.limit)));
        }
    }
    if monthly.over > 0 {
        snapshot
            .extra
            .push(("Over the monthly quota by".to_owned(), monthly.over.to_string()));
    }
    let first_to_run_out = daily.filter(|d| d.remaining < monthly.remaining).unwrap_or(monthly);
    snapshot.remaining = Some(first_to_run_out.remaining);
    snapshot.limit = Some(first_to_run_out.limit);
    snapshot.period_end = first_to_run_out.resets;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/resend_200.json");
    const SEND_ONLY: &str = include_str!("../../tests/fixtures/resend_401_restricted.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    #[test]
    fn free_plan_shows_the_daily_limit() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(90), Some(100)));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-07-29T00:00:00Z");
        assert_eq!(s.extra, rows(&[("Left today", "90 of 100"), ("Left this month", "2900 of 3000")]));
    }

    #[test]
    fn the_month_takes_over_when_it_runs_out_first() {
        let s = run(StatusCode::OK, &OK.replace("\"used\": 100,", "\"used\": 2980,")).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(20), Some(3000)));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-08-01T00:00:00Z");
    }

    #[test]
    fn paid_plan_has_no_daily_limit() {
        let s = run(StatusCode::OK, &OK.replace("\"limit\": 100, \"sent\"", "\"limit\": null, \"sent\"")).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(2900), Some(3000)));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn a_paid_plan_past_its_quota_says_by_how_much() {
        let body = r#"{"emails":{"daily":{"used":9,"limit":null},"monthly":{"used":60000,"limit":50000}}}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(0), Some(50_000)));
        assert_eq!(s.extra, rows(&[("Over the monthly quota by", "10000")]));
    }

    #[test]
    fn a_send_only_key_is_told_which_key_works() {
        let Err(ProviderError::Unsupported(m)) = run(StatusCode::UNAUTHORIZED, SEND_ONLY) else {
            panic!("a send-only key must stop polling with advice");
        };
        assert!(m.contains("separate Full access key"), "{m}");
    }

    #[test]
    fn errors_map() {
        let invalid = r#"{"statusCode":400,"name":"validation_error","message":"API key is invalid"}"#;
        assert_eq!(run(StatusCode::BAD_REQUEST, invalid), Err(ProviderError::Unauthorized));
        assert_eq!(run(StatusCode::UNAUTHORIZED, invalid), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(
                StatusCode::FORBIDDEN,
                r#"{"statusCode":403,"name":"suspended_api_key","message":"This API key is suspended"}"#
            ),
            Err(ProviderError::Unsupported("This API key is suspended".into()))
        );
        assert_eq!(
            run(
                StatusCode::TOO_MANY_REQUESTS,
                r#"{"name":"rate_limit_exceeded","message":"Too many requests."}"#
            ),
            Err(ProviderError::RateLimited {
                retry_after: None,
                message: Some("Too many requests.".into())
            })
        );
        assert_eq!(
            run(
                StatusCode::INTERNAL_SERVER_ERROR,
                r#"{"name":"application_error","message":"An unexpected error occurred."}"#
            ),
            Err(ProviderError::Vendor("An unexpected error occurred.".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"emails":{"monthly":{"limit":3000}}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
