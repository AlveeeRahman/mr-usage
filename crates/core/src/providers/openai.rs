//! OpenAI spend this month.
//!
//! Verified 2026-12-23 against OpenAI's API reference
//! (<https://developers.openai.com/api/reference/resources/admin/subresources/organization/subresources/usage/methods/costs/>):
//! `GET https://api.openai.com/v1/organization/costs`, `Authorization: Bearer
//! <Admin key>`. OpenAI documents no endpoint for a balance, so this is a
//! spend card for the whole organization.
//!
//! Query: `start_time` (Unix seconds) is midnight UTC on the first of the month,
//! `bucket_width=1d` is the only width there is, and `limit=31` (180 at most)
//! puts a whole month on one page. No `group_by`, so OpenAI returns totals with
//! no project, user or key ids.
//!
//! 200 body `{object: "page", data: [{object: "bucket", start_time, end_time,
//! results: [{amount: {value, currency}, list_amount, ...}]}], has_more,
//! next_page}`. `amount` is what is charged and `list_amount` is before
//! discounts, so only `amount` is read.
//!
//! The key: OpenAI's admin guides
//! (<https://developers.openai.com/api/docs/guides/admin-apis.md>) send people to
//! the organization's Admin keys page on platform.openai.com for it. That is an
//! API Platform organization Admin key. The Admin Console keys of a ChatGPT
//! workspace are a different kind. An ordinary project key is refused with "Missing scopes:
//! api.usage.read" (error text quoted by a developer in OpenAI's forum,
//! <https://community.openai.com/t/introducing-the-usage-api-track-api-usage-and-costs-programmatically/1043058>).
//! OpenAI staff say in the same forum that an organization owner chooses an
//! Admin key's scopes on the Admin keys page
//! (<https://community.openai.com/t/using-admin-key-but-getting-401-errors/1150303/22>),
//! but the reference for creating one lists no scopes, so the note says to limit
//! the key only if OpenAI offers the choice. An unlimited Admin key can manage
//! users, projects and keys.
//!
//! Cost: the page states no price. It is a report, not inference.
//!
//! Errors: the reference lists none for this call. A 401 or 403 whose text names
//! scopes or permissions is a real key without the usage permission, so the card
//! says that instead of "rejected".
//!
//! Fixture: `openai_200.json` holds the keys and values of the page's default
//! example.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::digitalocean::start_of_next_utc_month;
use super::{cents, decimal, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct OpenAi;

const ENDPOINT: &str = "https://api.openai.com/v1/organization/costs";
/// What the add form shows: the whole query, with the date left open.
const SHOWN: &str = "https://api.openai.com/v1/organization/costs?start_time=<first of the month>&bucket_width=1d&limit=31";
const HOST: &str = "api.openai.com";

#[derive(Deserialize)]
struct Body {
    data: Option<Vec<Bucket>>,
    has_more: Option<bool>,
}

#[derive(Deserialize)]
struct Bucket {
    results: Option<Vec<Cost>>,
}

/// `project_id`, `user_id` and `api_key_id` are deliberately absent.
#[derive(Deserialize)]
struct Cost {
    amount: Option<Amount>,
}

#[derive(Deserialize)]
struct Amount {
    value: Option<Money>,
    currency: Option<String>,
}

/// The reference types the value as a number. A decimal string is read too, so
/// that a change of type does not turn into a wrong or missing figure.
#[derive(Deserialize)]
#[serde(untagged)]
enum Money {
    Number(f64),
    Text(String),
}

impl Money {
    fn value(&self) -> Option<f64> {
        match self {
            Money::Number(n) => Some(*n),
            Money::Text(t) => decimal(Some(t)),
        }
    }
}

/// The costs URL from the start of the UTC month `now` falls in.
fn month_to_date_url(now: Timestamp) -> Option<String> {
    let utc = jiff::tz::TimeZone::UTC;
    let first = now.to_zoned(utc.clone()).date().first_of_month().to_zoned(utc).ok()?;
    let start = first.timestamp().as_second();
    Some(format!("{ENDPOINT}?start_time={start}&bucket_width=1d&limit=31"))
}

/// True when the vendor's text says that the key is real but may not do this.
fn lacks_permission(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("scope") || lower.contains("permission")
}

#[async_trait]
impl Provider for OpenAi {
    fn id(&self) -> &'static str {
        "openai"
    }

    fn display_name(&self) -> &'static str {
        "OpenAI"
    }

    fn docs_url(&self) -> &'static str {
        "https://developers.openai.com/api/reference/resources/admin/subresources/organization/subresources/usage/methods/costs/"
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
        Category::Llm
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Shows spend this month, not a balance: OpenAI has no balance call. Needs an API Platform organization Admin key, made under Admin keys in the organization settings on platform.openai.com. A ChatGPT workspace key does not work. If OpenAI offers the choice, limit it to reading usage, because a full Admin key can manage your whole organization.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let url = month_to_date_url(Timestamp::now()).ok_or_else(malformed)?;
        let response = http.get(&url, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err(if error_message(body).is_some_and(|m| lacks_permission(&m)) {
                ProviderError::Unsupported(
                    "This key cannot read usage. OpenAI shows costs only to an API Platform organization Admin key that may read usage."
                        .into(),
                )
            } else {
                ProviderError::Unauthorized
            });
        }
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
    if parsed.has_more == Some(true) {
        // One page holds a whole month. Part of a sum would read as the sum.
        return Err(malformed());
    }
    let mut spent = 0.0;
    let mut other_currency = 0_usize;
    for bucket in parsed.data.ok_or_else(malformed)? {
        // A day or an amount that is missing would read as nothing spent.
        for cost in bucket.results.ok_or_else(malformed)? {
            let amount = cost.amount.ok_or_else(malformed)?;
            if amount.currency.as_deref().is_some_and(|c| !c.eq_ignore_ascii_case("usd")) {
                other_currency += 1;
                continue;
            }
            spent += amount.value.and_then(|v| v.value()).ok_or_else(malformed)?;
        }
    }
    let mut snapshot = Snapshot::at(now);
    // A month of refunds can add up to less than nothing.
    snapshot.spent = Some(cents(Some(spent.max(0.0))).ok_or_else(malformed)?);
    snapshot.period_end = start_of_next_utc_month(now);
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

    const OK: &str = include_str!("../../tests/fixtures/openai_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_is_spend_with_no_balance() {
        let s = run(StatusCode::OK, OK).unwrap();
        // 0.054 dollars, not the 0.06 list price.
        assert_eq!((s.remaining, s.limit, s.spent), (None, None, Some(5)));
        assert_eq!(s.period_end.unwrap().to_string(), "1970-02-01T00:00:00Z");
        assert!(s.extra.is_empty());
    }

    #[test]
    fn days_add_up_and_empty_days_count_as_nothing() {
        let body = r#"{"data":[
            {"results":[{"amount":{"value":1.254,"currency":"usd"}},{"amount":{"value":0.002,"currency":"usd"}}]},
            {"results":[]},
            {"results":[{"amount":{"value":2,"currency":"usd"}},{"amount":{"value":9,"currency":"eur"}}]}
        ],"has_more":false}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!(s.spent, Some(326));
        assert_eq!(s.extra, vec![("Rows not in dollars, left out".to_owned(), "1".to_owned())]);
        assert_eq!(run(StatusCode::OK, r#"{"data":[]}"#).unwrap().spent, Some(0));
        let refund = r#"{"data":[{"results":[{"amount":{"value":-3.5,"currency":"usd"}}]}]}"#;
        assert_eq!(run(StatusCode::OK, refund).unwrap().spent, Some(0));
    }

    #[test]
    fn ids_do_not_survive() {
        let body = OK.replace("\"project_id\": null", "\"project_id\": \"proj_abc\", \"api_key_id\": \"key_abc\"");
        let dump = format!("{:?}", run(StatusCode::OK, &body).unwrap());
        assert!(!dump.contains("_abc"), "{dump}");
    }

    #[test]
    fn the_query_starts_at_the_utc_month() {
        let now: Timestamp = "2026-12-23T01:50:00Z".parse().unwrap();
        let url = month_to_date_url(now).unwrap();
        assert_eq!(
            url,
            "https://api.openai.com/v1/organization/costs?start_time=1796083200&bucket_width=1d&limit=31"
        );
        assert!(crate::net::check_allowed(&reqwest::Url::parse(&url).unwrap(), HOST).is_ok());
    }

    #[test]
    fn a_key_without_the_usage_permission_is_told_so() {
        // The error text developers quote in OpenAI's forum.
        let scopes = r#"{"error":{"message":"You have insufficient permissions for this operation. Missing scopes: api.usage.read.","type":"invalid_request_error","param":null,"code":null}}"#;
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            assert!(matches!(
                run(status, scopes),
                Err(ProviderError::Unsupported(m)) if m.contains("cannot read usage")
            ));
        }
    }

    #[test]
    fn errors_map() {
        let bad =
            r#"{"error":{"message":"Incorrect API key provided.","type":"invalid_request_error","param":null,"code":"invalid_api_key"}}"#;
        assert_eq!(run(StatusCode::UNAUTHORIZED, bad), Err(ProviderError::Unauthorized));
        assert_eq!(run(StatusCode::FORBIDDEN, ""), Err(ProviderError::Unauthorized));
        assert!(matches!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(2)),
                b"",
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(_),
                message: None
            })
        ));
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 500.".into()))
        );
    }

    #[test]
    fn a_decimal_string_is_read_like_a_number() {
        let body = r#"{"data":[{"results":[{"amount":{"value":"1.250","currency":"usd"}},{"amount":{"value":2,"currency":"usd"}}]},{"results":[]}]}"#;
        assert_eq!(run(StatusCode::OK, body).unwrap().spent, Some(325));
    }

    #[test]
    fn unparseable_or_partial_200_is_malformed() {
        for body in [
            "not json",
            "{}",
            r#"{"data":[{"results":[{"amount":{"currency":"usd"}}]}]}"#,
            r#"{"data":[{"results":[{"amount":{"value":"lots","currency":"usd"}}]}]}"#,
            r#"{"data":[{"results":[{}]}]}"#,
            r#"{"data":[{}]}"#,
            r#"{"data":[],"has_more":true}"#,
        ] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }

    #[test]
    fn an_admin_key_in_vendor_text_is_scrubbed() {
        let body = r#"{"error":{"message":"Bad key sk-admin-Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4z here"}}"#;
        let Err(ProviderError::Vendor(text)) = run(StatusCode::BAD_REQUEST, body) else {
            panic!("expected a vendor error");
        };
        assert!(!text.contains("Ab3dEf6h"), "{text}");
    }
}
