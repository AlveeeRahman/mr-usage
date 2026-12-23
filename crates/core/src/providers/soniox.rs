//! Soniox spend this month.
//!
//! Verified 2026-12-23 against
//! <https://docs.soniox.com/api-reference/other/get_usage_summary>:
//! `GET https://api.soniox.com/v1/usage/summary`, `Authorization: Bearer
//! <project API key>`. It returns the cost and activity of the key's own
//! project. The prepaid balance is a different endpoint that takes only an
//! organization key, which an admin creates and which can also manage keys
//! (<https://docs.soniox.com/console/organization-api>), so this is a spend card.
//!
//! Query: `start_time` (inclusive) is midnight UTC on the first of the month.
//! `end_time` (exclusive) has to be later, so it is one second from now. The
//! range may span 366 days at most.
//!
//! 200 body `{total: {model: null, days, total_cost_usd, total_num_requests,
//! ...}, models: [...]}` with costs as decimal strings. Only `total` is read. A
//! body over the size cap would be refused. The page gives no size.
//!
//! Cost: the page states no price for this call.
//!
//! Errors (<https://docs.soniox.com/api-reference/errors>): `{status_code,
//! error_type, message, validation_errors, request_id, more_info}`. 401 is a bad
//! key. 402 is a spent balance or budget and 403 a key without the permission,
//! so their texts are shown. No `Retry-After` is documented.
//!
//! Fixtures: `soniox_200.json` and `soniox_401.json` are the pages' examples.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::digitalocean::start_of_next_utc_month;
use super::{cents, count, decimal, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Soniox;

const ENDPOINT: &str = "https://api.soniox.com/v1/usage/summary";
/// What the add form shows: the whole query, with the dates left open.
const SHOWN: &str = "https://api.soniox.com/v1/usage/summary?start_time=<first of the month>&end_time=<now>";
const HOST: &str = "api.soniox.com";

#[derive(Deserialize)]
struct Body {
    total: Option<Total>,
}

#[derive(Deserialize)]
struct Total {
    total_cost_usd: Option<String>,
    total_num_requests: Option<f64>,
}

/// The summary URL for the UTC month `now` falls in.
fn month_to_date_url(now: Timestamp) -> String {
    let first = now.to_zoned(jiff::tz::TimeZone::UTC).date().first_of_month();
    let end = now.saturating_add(jiff::SignedDuration::from_secs(1)).unwrap_or(now);
    let end = end.strftime("%Y-%m-%dT%H:%M:%SZ");
    format!("{ENDPOINT}?start_time={first}T00:00:00Z&end_time={end}")
}

#[async_trait]
impl Provider for Soniox {
    fn id(&self) -> &'static str {
        "soniox"
    }

    fn display_name(&self) -> &'static str {
        "Soniox"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.soniox.com/api-reference/other/get_usage_summary"
    }

    fn endpoint(&self) -> &'static str {
        SHOWN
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

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make a key with only Usage and limits turned on. A full access key can spend your credit and delete your files. Shows what this key's project has spent this month. Soniox shows the balance only to an organization key.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(&month_to_date_url(Timestamp::now()), HOST, Auth::Bearer(key)).await?;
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
    let total = parsed.total.ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.spent = Some(cents(decimal(total.total_cost_usd.as_deref())).ok_or_else(malformed)?);
    snapshot.period_end = start_of_next_utc_month(now);
    if let Some(requests) = count(total.total_num_requests) {
        snapshot.extra.push(("Requests this month".to_owned(), requests.to_string()));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/soniox_200.json");
    const BAD_KEY: &str = include_str!("../../tests/fixtures/soniox_401.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_is_spend_with_no_balance() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit, s.spent), (None, None, Some(26)));
        assert_eq!(s.period_end.unwrap().to_string(), "1970-02-01T00:00:00Z");
        assert_eq!(s.extra, vec![("Requests this month".to_owned(), "285".to_owned())]);
    }

    #[test]
    fn the_query_covers_the_current_utc_month() {
        for (now, end) in [
            ("2026-12-01T00:00:00Z", "2026-12-01T00:00:01Z"),
            ("2026-12-23T01:50:00.7Z", "2026-12-23T01:50:01Z"),
        ] {
            let url = month_to_date_url(now.parse().unwrap());
            assert_eq!(
                url,
                format!("https://api.soniox.com/v1/usage/summary?start_time=2026-12-01T00:00:00Z&end_time={end}")
            );
            assert!(crate::net::check_allowed(&reqwest::Url::parse(&url).unwrap(), HOST).is_ok());
        }
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, BAD_KEY), Err(ProviderError::Unauthorized));
        for status in [StatusCode::PAYMENT_REQUIRED, StatusCode::FORBIDDEN] {
            assert_eq!(
                run(
                    status,
                    r#"{"status_code":403,"error_type":"permission_denied","message":"Not allowed.","request_id":"r"}"#
                ),
                Err(ProviderError::Vendor("Not allowed.".into()))
            );
        }
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"total":{}}"#, r#"{"total":{"total_cost_usd":"string"}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
