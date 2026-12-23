//! Higgsfield spend this month.
//!
//! Verified 2026-12-23 against
//! <https://docs.higgsfield.ai/docs/enterprise/usage-and-billing>:
//! `GET https://api.higgsfield.ai/models/usage`, `Authorization: Key
//! <KEY_ID>:<KEY_SECRET>`. It returns "the completed generations of the account
//! the API key belongs to and their estimated cost in USD, grouped by time
//! bucket and model". No page documents a balance endpoint (llms.txt,
//! openapi.json, the billing page and the FAQ were read the same day), so this
//! is a spend card.
//!
//! Query: `start` is midnight UTC on the first of the month and `end` is now,
//! inside the documented 31-day maximum. `timeframe=month` puts the whole range
//! in one bucket, `bound_to_timeframe=false` keeps the range as sent, and
//! `limit=100` is the page maximum. Later pages are read while `total` says there
//! are more, five at most, and past that the card calls its figure partial. `expand=auth_method`, which adds key ids, is
//! never asked for.
//!
//! 200 body `{time_series: [{bucket, results: [{model, unit, quantity,
//! unit_price, cost, currency, auth_method}]}], total, page, limit}` with
//! amounts as decimal strings.
//!
//! The page warns that this is analytics, not a billing record, and can lag.
//! It sits in the Enterprise section and does not say that other accounts are
//! excluded; not confirmed on a live key.
//!
//! Cost: the page states no price for this call.
//!
//! Errors (<https://docs.higgsfield.ai/docs/concepts/errors>): `{"detail":
//! "<text>"}`, or a list for 422. 401 is a bad key. 403 means the balance is too
//! low, not that the key is wrong, so its text is shown. 429 has `Retry-After`.
//!
//! Fixtures: `higgsfield_200.json` is the page's example verbatim and
//! `higgsfield_401.json` is the documented 401 body.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;

use super::digitalocean::start_of_next_utc_month;
use super::{cents, decimal, detail_message, http_status_message, malformed, whole};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Higgsfield;

const ENDPOINT: &str = "https://api.higgsfield.ai/models/usage";
/// What the add form shows: the whole query, with the dates left open.
const SHOWN: &str =
    "https://api.higgsfield.ai/models/usage?start=<first of the month>&end=<now>&timeframe=month&bound_to_timeframe=false&page=1&limit=100";
const HOST: &str = "api.higgsfield.ai";

#[derive(Deserialize)]
struct Body {
    time_series: Option<Vec<Bucket>>,
    total: Option<u64>,
}

#[derive(Deserialize)]
struct Bucket {
    results: Option<Vec<Usage>>,
}

/// `auth_method` is a key id and is deliberately absent.
#[derive(Deserialize)]
struct Usage {
    quantity: Option<String>,
    cost: Option<String>,
    currency: Option<String>,
}

/// The documented page maximum.
const PAGE_SIZE: u64 = 100;
/// Enough for any plausible month, and a stop for a `total` that never ends.
const MAX_PAGES: u64 = 5;

/// What one page adds to the month.
#[derive(Default)]
struct Page {
    rows: usize,
    spent: f64,
    units: f64,
    other_currency: usize,
    total: u64,
}

/// True when `pages`, read from the first on, leave part of the month out. The
/// page does not say what `total` counts, so an empty page also ends the read.
fn incomplete(pages: &[Page]) -> bool {
    let read = PAGE_SIZE.saturating_mul(pages.len() as u64);
    pages.last().is_some_and(|last| last.rows > 0 && last.total > read)
}

/// The usage URL for the UTC month `now` falls in.
fn month_to_date_url(now: Timestamp, page: u64) -> String {
    let first = now.to_zoned(jiff::tz::TimeZone::UTC).date().first_of_month();
    let end = now.strftime("%Y-%m-%dT%H:%M:%SZ");
    format!("{ENDPOINT}?start={first}T00:00:00Z&end={end}&timeframe=month&bound_to_timeframe=false&page={page}&limit={PAGE_SIZE}")
}

#[async_trait]
impl Provider for Higgsfield {
    fn id(&self) -> &'static str {
        "higgsfield"
    }

    fn display_name(&self) -> &'static str {
        "Higgsfield"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.higgsfield.ai/docs/enterprise/usage-and-billing"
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
        Some("Paste the key as KEY_ID:KEY_SECRET. Shows estimated spend this month, because Higgsfield documents no balance endpoint.")
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        if !key.expose_secret().contains(':') {
            return Err(ProviderError::Unsupported(
                "Higgsfield needs both halves of the key. Paste it as KEY_ID:KEY_SECRET.".into(),
            ));
        }
        let now = Timestamp::now();
        let mut pages = Vec::new();
        for number in 1..=MAX_PAGES {
            let auth = Auth::Header {
                name: "authorization",
                prefix: "Key ",
                value: key,
            };
            let response = http.get(&month_to_date_url(now, number), HOST, auth).await?;
            pages.push(read_page(response.status, response.retry_after, &response.body)?);
            if !incomplete(&pages) {
                break;
            }
        }
        summarize(&pages, now)
    }
}

/// One page on its own, which is a whole month for all but the largest accounts.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    summarize(&[read_page(status, retry_after, body)?], now)
}

fn read_page(status: StatusCode, retry_after: Option<Duration>, body: &[u8]) -> Result<Page, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED => return Err(ProviderError::Unauthorized),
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
    let mut rows = Vec::new();
    for bucket in parsed.time_series.ok_or_else(malformed)? {
        // A bucket without its rows would read as nothing spent.
        rows.extend(bucket.results.ok_or_else(malformed)?);
    }
    let mut page = Page {
        total: parsed.total.unwrap_or(0),
        ..Page::default()
    };
    for row in rows {
        page.rows += 1;
        if row.currency.as_deref().is_some_and(|c| !c.eq_ignore_ascii_case("usd")) {
            page.other_currency += 1;
            continue;
        }
        page.spent += decimal(row.cost.as_deref()).ok_or_else(malformed)?;
        page.units += decimal(row.quantity.as_deref()).unwrap_or(0.0);
    }
    Ok(page)
}

fn summarize(pages: &[Page], now: Timestamp) -> Result<Snapshot, ProviderError> {
    let spent: f64 = pages.iter().map(|p| p.spent).sum();
    let units: f64 = pages.iter().map(|p| p.units).sum();
    let other_currency: usize = pages.iter().map(|p| p.other_currency).sum();
    let mut snapshot = Snapshot::at(now);
    snapshot.spent = Some(cents(Some(spent.max(0.0))).ok_or_else(malformed)?);
    snapshot.period_end = start_of_next_utc_month(now);
    if incomplete(pages) {
        snapshot
            .extra
            .push(("Partial figure".to_owned(), "Higgsfield has more usage than was read".to_owned()));
    }
    snapshot.extra.push(("Units generated".to_owned(), whole(units.max(0.0))));
    if other_currency > 0 {
        snapshot
            .extra
            .push(("Rows not in dollars, left out".to_owned(), other_currency.to_string()));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/higgsfield_200.json");
    const BAD_KEY: &str = include_str!("../../tests/fixtures/higgsfield_401.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_is_spend_with_no_balance() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit, s.spent), (None, None, Some(1128)));
        assert_eq!(s.period_end.unwrap().to_string(), "1970-02-01T00:00:00Z");
        assert_eq!(s.extra, vec![("Units generated".to_owned(), "120".to_owned())]);
    }

    #[test]
    fn key_ids_and_models_do_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        for echoed in ["3f0c8a2e", "soul", "auth_method"] {
            assert!(!dump.contains(echoed), "{dump}");
        }
    }

    #[test]
    fn rows_add_up_and_other_currencies_are_left_out() {
        let body = r#"{"time_series":[
            {"bucket":"b","results":[{"quantity":"2","cost":"0.105","currency":"USD"},{"quantity":"1","cost":"0.105","currency":"USD"}]},
            {"bucket":"c","results":[{"quantity":"9","cost":"3","currency":"EUR"}]},
            {"bucket":"d","results":[]}
        ]}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!(s.spent, Some(21));
        assert_eq!(s.extra[0].1, "3");
        assert_eq!(s.extra[1].1, "1");
        assert_eq!(run(StatusCode::OK, r#"{"time_series":[]}"#).unwrap().spent, Some(0));
    }

    #[test]
    fn an_account_with_more_than_one_page_is_added_up_or_called_partial() {
        let page = |rows: &str, total: u64| {
            let body = format!(r#"{{"time_series":[{{"results":[{rows}]}}],"total":{total}}}"#);
            read_page(StatusCode::OK, None, body.as_bytes()).unwrap()
        };
        let row = r#"{"quantity":"1","cost":"2","currency":"USD"}"#;
        let mut pages = vec![page(row, 250)];
        assert!(incomplete(&pages));
        assert_eq!(summarize(&pages, Timestamp::UNIX_EPOCH).unwrap().extra[0].0, "Partial figure");
        pages.push(page(row, 250));
        assert!(incomplete(&pages));
        pages.push(page(row, 250));
        assert!(!incomplete(&pages));
        let s = summarize(&pages, Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(s.spent, Some(600));
        assert_eq!(s.extra, vec![("Units generated".to_owned(), "3".to_owned())]);
        // Nothing on the second page: `total` counted something else.
        assert!(!incomplete(&[page(row, 250), page("", 250)]));
        assert!(!incomplete(&[page(row, 100)]));
    }

    #[test]
    fn the_query_covers_the_current_utc_month() {
        let now: Timestamp = "2026-12-31T23:59:59.5Z".parse().unwrap();
        let url = month_to_date_url(now, 2);
        assert_eq!(
            url,
            "https://api.higgsfield.ai/models/usage?start=2026-12-01T00:00:00Z&end=2026-12-31T23:59:59Z&timeframe=month&bound_to_timeframe=false&page=2&limit=100"
        );
        assert!(crate::net::check_allowed(&reqwest::Url::parse(&url).unwrap(), HOST).is_ok());
    }

    #[tokio::test]
    async fn half_a_key_is_refused_before_any_request() {
        let http = Http::new().unwrap();
        let key = SecretString::from("only-an-id".to_owned());
        assert!(matches!(
            Higgsfield.fetch(&key, None, &http).await,
            Err(ProviderError::Unsupported(m)) if m.contains("KEY_ID:KEY_SECRET")
        ));
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, BAD_KEY), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::FORBIDDEN, r#"{"detail":"Not enough credits"}"#),
            Err(ProviderError::Vendor("Not enough credits".into()))
        );
        assert_eq!(
            run(
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"detail":[{"loc":["query","start"],"msg":"Range too long","type":"value_error"}]}"#
            ),
            Err(ProviderError::Vendor("Range too long".into()))
        );
        assert!(matches!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(4)),
                b"",
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(_),
                message: None
            })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in [
            "not json",
            "{}",
            r#"{"time_series":[{"results":[{"cost":"lots","currency":"USD"}]}]}"#,
            r#"{"time_series":[{}]}"#,
        ] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
