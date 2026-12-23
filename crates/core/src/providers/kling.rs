//! Kling AI resource packs.
//!
//! Verified 2026-12-23 against
//! <https://kling.ai/document-api/api/assets/account-usage>:
//! `GET https://api-singapore.klingai.com/account/costs?start_time=<ms>&end_time=<ms>`,
//! `Authorization: Bearer <API key>`. The page says "This API is free to call"
//! and asks for at most one request a second. The host is the one
//! <https://kling.ai/document-api/api/get-started/authentication> gives for use
//! outside China.
//!
//! 200 body `{code, message, request_id, data: {code, msg,
//! resource_pack_subscribe_infos: [{resource_pack_name, resource_pack_id,
//! resource_pack_type, total_quantity, remaining_quantity, purchase_time,
//! effective_time, invalid_time, status}]}}`. Times are Unix milliseconds and
//! `status` is `toBeOnline`, `online`, `expired` or `runOut`. The card adds up
//! the packs that are `online`. The page says remaining quantities lag by up to
//! 12 hours.
//!
//! The page does not say what the required time range filters on. The app asks
//! for the past year up to now. A pack bought earlier than that could be missed.
//!
//! Errors (<https://kling.ai/document-api/api/get-started/error-codes>):
//! `{code, message, request_id}` with 401 (codes 1000 to 1004), 403 (1103 no
//! access, 1305 IP not on the key's allowlist), 429 (1302 and 1303 rate limits,
//! 1100 to 1102 account problems), 400, 404, 500, 503 and 504. Only 401 is a bad
//! key, so the other texts are shown.
//!
//! Fixtures: `kling_200.json` is the page's example with its `//` comments
//! removed, since JSON has none, and nothing else changed. `kling_400.json` is
//! the page's error example, comments removed the same way.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Kling;

const ENDPOINT: &str = "https://api-singapore.klingai.com/account/costs";
/// What the add form shows: the whole query, with the times left open.
const SHOWN: &str = "https://api-singapore.klingai.com/account/costs?start_time=<a year ago>&end_time=<now>";
const HOST: &str = "api-singapore.klingai.com";
const LOOKBACK: Duration = Duration::from_secs(365 * 24 * 60 * 60);

#[derive(Deserialize)]
struct Body {
    code: Option<i64>,
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    resource_pack_subscribe_infos: Option<Vec<Pack>>,
}

/// `resource_pack_id` is deliberately absent.
#[derive(Deserialize)]
struct Pack {
    total_quantity: Option<f64>,
    remaining_quantity: Option<f64>,
    invalid_time: Option<i64>,
    status: Option<Status>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Status {
    ToBeOnline,
    Online,
    Expired,
    RunOut,
}

fn error_number(body: &[u8]) -> Option<i64> {
    serde_json::from_slice::<Body>(body).ok()?.code
}

fn costs_url(now: Timestamp) -> String {
    let end = now.as_millisecond();
    let start = end.saturating_sub(LOOKBACK.as_millis() as i64);
    format!("{ENDPOINT}?start_time={start}&end_time={end}")
}

#[async_trait]
impl Provider for Kling {
    fn id(&self) -> &'static str {
        "kling"
    }

    fn display_name(&self) -> &'static str {
        "Kling AI"
    }

    fn docs_url(&self) -> &'static str {
        "https://kling.ai/document-api/api/assets/account-usage"
    }

    fn endpoint(&self) -> &'static str {
        SHOWN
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
        Some("Adds up the resource packs in effect. Kling updates what is left up to 12 hours late.")
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(&costs_url(Timestamp::now()), HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED => return Err(ProviderError::Unauthorized),
        // 1100 to 1102 are account problems (arrears, no pack left), not a rate limit.
        StatusCode::TOO_MANY_REQUESTS if !error_number(body).is_some_and(|c| (1100..1200).contains(&c)) => {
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
    if parsed.code.is_some_and(|c| c != 0) {
        return Err(error_message(body).map_or_else(malformed, ProviderError::Vendor));
    }
    let packs = parsed.data.and_then(|d| d.resource_pack_subscribe_infos).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    let (mut left, mut total, mut active, mut waiting) = (0_u64, 0_u64, 0_usize, 0_usize);
    for pack in &packs {
        // A pack in an unknown state may still hold units, so it is never
        // taken for a finished one.
        match pack.status.ok_or_else(malformed)? {
            Status::Online => {
                let remaining = count(pack.remaining_quantity).ok_or_else(malformed)?;
                active += 1;
                left = left.saturating_add(remaining);
                total = total.saturating_add(count(pack.total_quantity).unwrap_or(remaining));
                let expiry = pack.invalid_time.and_then(|ms| Timestamp::from_millisecond(ms).ok());
                if remaining > 0 && expiry.is_some_and(|e| snapshot.period_end.is_none_or(|p| e < p)) {
                    snapshot.period_end = expiry;
                }
            }
            Status::ToBeOnline => waiting += 1,
            Status::Expired | Status::RunOut => {}
        }
    }
    snapshot.remaining = Some(left);
    snapshot.limit = (active > 0).then_some(total);
    snapshot.extra.push(("Packs in effect".to_owned(), active.to_string()));
    if waiting > 0 {
        snapshot.extra.push(("Packs not started yet".to_owned(), waiting.to_string()));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/kling_200.json");
    const BAD_REQUEST: &str = include_str!("../../tests/fixtures/kling_400.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_has_one_expired_pack_and_nothing_left() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit, s.period_end), (Some(0), None, None));
        assert_eq!(s.extra, vec![("Packs in effect".to_owned(), "0".to_owned())]);
    }

    #[test]
    fn the_same_pack_in_effect_is_a_quota() {
        let s = run(StatusCode::OK, &OK.replace("\"expired\"", "\"online\"")).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(118), Some(200)));
        assert_eq!(s.period_end.unwrap().to_string(), "2024-09-26T16:00:00Z");
    }

    #[test]
    fn packs_add_up_and_the_first_expiry_wins() {
        let body = r#"{"code":0,"data":{"resource_pack_subscribe_infos":[
            {"total_quantity":100,"remaining_quantity":0,"invalid_time":1000,"status":"online"},
            {"total_quantity":100,"remaining_quantity":60.5,"invalid_time":9000,"status":"online"},
            {"total_quantity":50,"remaining_quantity":50,"invalid_time":5000,"status":"online"},
            {"total_quantity":70,"remaining_quantity":70,"invalid_time":2000,"status":"toBeOnline"},
            {"total_quantity":70,"remaining_quantity":0,"invalid_time":2000,"status":"runOut"}
        ]}}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(110), Some(250)));
        assert_eq!(s.period_end.unwrap().as_millisecond(), 5000);
        assert_eq!(s.extra[1], ("Packs not started yet".to_owned(), "1".to_owned()));
    }

    #[test]
    fn pack_ids_and_names_do_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        for echoed in ["509f3fd3", "Video Generation"] {
            assert!(!dump.contains(echoed), "{dump}");
        }
    }

    #[test]
    fn the_query_covers_the_past_year() {
        let now = Timestamp::from_millisecond(1_800_000_000_000).unwrap();
        let url = costs_url(now);
        assert_eq!(
            url,
            "https://api-singapore.klingai.com/account/costs?start_time=1768464000000&end_time=1800000000000"
        );
        assert!(crate::net::check_allowed(&reqwest::Url::parse(&url).unwrap(), HOST).is_ok());
    }

    #[test]
    fn errors_map() {
        let coded = |code: i64, text: &str| format!(r#"{{"code":{code},"message":"{text}","request_id":"r"}}"#);
        assert_eq!(run(StatusCode::UNAUTHORIZED, &coded(1002, "bad")), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::BAD_REQUEST, BAD_REQUEST),
            Err(ProviderError::Vendor("Invalid parameter: start_time".into()))
        );
        assert_eq!(
            run(StatusCode::FORBIDDEN, &coded(1305, "IP not in the whitelist")),
            Err(ProviderError::Vendor("IP not in the whitelist".into()))
        );
        assert_eq!(
            run(StatusCode::TOO_MANY_REQUESTS, &coded(1101, "Account in arrears")),
            Err(ProviderError::Vendor("Account in arrears".into()))
        );
        assert_eq!(
            run(StatusCode::TOO_MANY_REQUESTS, &coded(1302, "Too many requests")),
            Err(ProviderError::RateLimited {
                retry_after: None,
                message: Some("Too many requests".into())
            })
        );
        assert_eq!(
            run(StatusCode::OK, &coded(5000, "Internal error")),
            Err(ProviderError::Vendor("Internal error".into()))
        );
        assert_eq!(
            run(StatusCode::GATEWAY_TIMEOUT, "<html>"),
            Err(ProviderError::Vendor("The vendor returned HTTP 504.".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in [
            "not json",
            "{}",
            r#"{"code":0,"data":{}}"#,
            // 60 units left in a pack whose state is missing or not documented.
            r#"{"code":0,"data":{"resource_pack_subscribe_infos":[{"total_quantity":60,"remaining_quantity":60}]}}"#,
            r#"{"code":0,"data":{"resource_pack_subscribe_infos":[{"total_quantity":60,"remaining_quantity":60,"status":"paused"}]}}"#,
        ] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
