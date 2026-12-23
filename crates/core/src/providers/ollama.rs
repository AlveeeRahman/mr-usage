//! Ollama cloud credits.
//!
//! Verified 2026-12-23 against <https://docs.ollama.com/api/balance>:
//! `GET https://ollama.com/api/balance`, `Authorization: Bearer <key>`. 200 body
//! `{included: {balance_usd, allowance_usd, period: {from, until}}, purchased:
//! {balance_usd}}` in US dollars. An older plan returns `{session, weekly}` in
//! `included` instead, each `{remaining_percent, resets_at}`.
//!
//! The main number is everything spendable: included plus purchased credits. It
//! counts down from the plan's allowance only when nothing was purchased, since
//! bought credits have no limit to count from. On an older plan it is the
//! percentage left on whichever limit is closer to running out.
//!
//! Cost: the page states no price. It allows 10 requests a minute per user and
//! recommends polling once a minute.
//!
//! Errors: `{"error": "<text>"}` with 400, 401 (bad key), 403 (account
//! suspended), 429 with `Retry-After` and 503 documented. No example error body
//! is published.
//!
//! Fixtures: `ollama_200.json` and `ollama_200_legacy.json` are the page's two
//! examples verbatim.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_timestamp};

pub struct Ollama;

const ENDPOINT: &str = "https://ollama.com/api/balance";
const HOST: &str = "ollama.com";

#[derive(Deserialize)]
struct Body {
    included: Option<Included>,
    purchased: Option<Purchased>,
}

/// Both documented shapes of `included` in one struct.
#[derive(Deserialize)]
struct Included {
    balance_usd: Option<f64>,
    allowance_usd: Option<f64>,
    period: Option<Period>,
    session: Option<PlanLimit>,
    weekly: Option<PlanLimit>,
}

#[derive(Deserialize)]
struct Period {
    until: Option<String>,
}

#[derive(Deserialize)]
struct PlanLimit {
    remaining_percent: Option<f64>,
    resets_at: Option<String>,
}

impl PlanLimit {
    fn percent(&self) -> Option<u64> {
        count(self.remaining_percent).map(|p| p.min(100))
    }
}

#[derive(Deserialize)]
struct Purchased {
    balance_usd: Option<f64>,
}

#[async_trait]
impl Provider for Ollama {
    fn id(&self) -> &'static str {
        "ollama"
    }

    fn display_name(&self) -> &'static str {
        "Ollama"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.ollama.com/api/balance"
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
        Some("For Ollama's cloud. Models you run on your own machine have no balance.")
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
    let included = parsed.included.ok_or_else(malformed)?;
    let purchased = parsed
        .purchased
        .and_then(|p| p.balance_usd)
        .and_then(signed_cents)
        .map(|(left, _)| left);
    let mut snapshot = Snapshot::at(now);
    if let Some((left, _)) = included.balance_usd.and_then(signed_cents) {
        let bought = purchased.unwrap_or(0);
        let allowance = included.allowance_usd.and_then(signed_cents).map(|(a, _)| a);
        snapshot.remaining = Some(left.saturating_add(bought));
        snapshot.limit = allowance.filter(|_| bought == 0);
        snapshot.period_end = included.period.and_then(|p| p.until).as_deref().and_then(parse_timestamp);
        let of = allowance.map(|a| format!(" of {}", dollars(a))).unwrap_or_default();
        snapshot
            .extra
            .push(("Included credits".to_owned(), format!("{}{of}", dollars(left))));
    } else {
        let limits = [("Session", included.session), ("Week", included.weekly)];
        let mut tightest: Option<(u64, Option<Timestamp>)> = None;
        for (label, limit) in limits {
            let Some((limit, percent)) = limit.and_then(|l| l.percent().map(|p| (l, p))) else {
                continue;
            };
            let resets = limit.resets_at.as_deref().and_then(parse_timestamp);
            snapshot.extra.push((format!("{label} limit left"), format!("{percent}%")));
            if tightest.is_none_or(|(p, _)| percent < p) {
                tightest = Some((percent, resets));
            }
        }
        let (percent, resets) = tightest.ok_or_else(malformed)?;
        snapshot.unit = Some(Unit::Percent);
        snapshot.remaining = Some(percent);
        snapshot.limit = Some(100);
        snapshot.period_end = resets;
    }
    if let Some(bought) = purchased.filter(|p| *p > 0) {
        snapshot.extra.push(("Purchased credits".to_owned(), dollars(bought)));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/ollama_200.json");
    const LEGACY: &str = include_str!("../../tests/fixtures/ollama_200_legacy.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_adds_included_and_purchased() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(9750), None));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-10-15T09:30:00Z");
        assert_eq!(
            s.extra,
            vec![
                ("Included credits".to_owned(), "$72.50 of $100.00".to_owned()),
                ("Purchased credits".to_owned(), "$25.00".to_owned()),
            ]
        );
    }

    #[test]
    fn a_plan_with_nothing_purchased_counts_down_from_its_allowance() {
        let s = run(StatusCode::OK, &OK.replace("\"balance_usd\": 25", "\"balance_usd\": 0")).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(7250), Some(10000)));
        assert_eq!(s.extra.len(), 1);
    }

    #[test]
    fn documented_legacy_plan_shows_the_tighter_limit() {
        let s = run(StatusCode::OK, LEGACY).unwrap();
        assert_eq!((s.remaining, s.limit, s.unit), (Some(40), Some(100), Some(Unit::Percent)));
        assert_eq!(s.period_end.unwrap().to_string(), "2026-10-05T00:00:00Z");
        assert_eq!(
            s.extra,
            vec![
                ("Session limit left".to_owned(), "75%".to_owned()),
                ("Week limit left".to_owned(), "40%".to_owned()),
                ("Purchased credits".to_owned(), "$25.00".to_owned()),
            ]
        );
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, r#"{"error":"unauthorized"}"#),
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            run(StatusCode::FORBIDDEN, r#"{"error":"account suspended"}"#),
            Err(ProviderError::Vendor("account suspended".into()))
        );
        assert_eq!(
            run(StatusCode::SERVICE_UNAVAILABLE, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 503.".into()))
        );
        assert_eq!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(30)),
                br#"{"error":"too many requests"}"#,
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(Duration::from_secs(30)),
                message: Some("too many requests".into())
            })
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"included":{}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
