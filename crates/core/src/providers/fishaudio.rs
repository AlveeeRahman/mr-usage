//! Fish Audio API credit.
//!
//! Verified 2026-12-23 against
//! <https://docs.fish.audio/api-reference/endpoint/wallet/get-api-credit>:
//! `GET https://api.fish.audio/wallet/self/api-credit`, `Authorization: Bearer
//! <key>`. `self` is the documented default and means the key's owner. 200 body
//! `{_id, user_id, credit, available_credit, package_credit, reserved_credit,
//! cumulative_top_up, balance_status, ...}` with amounts as decimal strings. The
//! page's own code samples print `credit` in US dollars.
//!
//! `available_credit` is the main number. The schema marks it optional and
//! `credit` required, so `credit` stands in when it is missing. The page does not
//! describe how the two differ.
//!
//! The credits of a Fish Audio website plan are a separate endpoint and are not
//! read.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{status, message, reason}` with 401, 403 and 503 documented. The page
//! says of 403 that authorization will not help, so its text is shown.
//!
//! Fixtures: `fishaudio_200.json` and `fishaudio_401.json` hold the keys and
//! values of the page's examples.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{decimal, dollars, error_message, http_status_message, malformed, signed_cents};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct FishAudio;

const ENDPOINT: &str = "https://api.fish.audio/wallet/self/api-credit";
const HOST: &str = "api.fish.audio";

/// `_id` and `user_id` are deliberately absent.
#[derive(Deserialize)]
struct Body {
    credit: Option<String>,
    available_credit: Option<String>,
    package_credit: Option<String>,
    reserved_credit: Option<String>,
}

#[async_trait]
impl Provider for FishAudio {
    fn id(&self) -> &'static str {
        "fishaudio"
    }

    fn display_name(&self) -> &'static str {
        "Fish Audio"
    }

    fn docs_url(&self) -> &'static str {
        "https://docs.fish.audio/api-reference/endpoint/wallet/get-api-credit"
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

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make a Scoped key with only billing:read. A Classic key can spend your credit, place calls through your agents and delete your voices. Shows API credit. The credits of a Fish Audio website plan are separate and are not counted.",
        )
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
    let credit = parsed.available_credit.as_deref().or(parsed.credit.as_deref());
    let (left, owed) = decimal(credit).and_then(signed_cents).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(left);
    if owed > 0 {
        snapshot.extra.push(("Owed".to_owned(), dollars(owed)));
    }
    for (label, value) in [
        ("Package credit", parsed.package_credit),
        ("Reserved credit", parsed.reserved_credit),
    ] {
        if let Some((amount, _)) = decimal(value.as_deref()).and_then(signed_cents).filter(|(a, _)| *a > 0) {
            snapshot.extra.push((label.to_owned(), dollars(amount)));
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/fishaudio_200.json");
    const BAD_KEY: &str = include_str!("../../tests/fixtures/fishaudio_401.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_200_parses_in_cents() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(998_127), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn package_reserved_owed_and_the_required_field_alone() {
        let body = r#"{"credit":"9","available_credit":"-0.5","package_credit":"2.25","reserved_credit":"1E+1"}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!(s.remaining, Some(0));
        assert_eq!(
            s.extra,
            vec![
                ("Owed".to_owned(), "$0.50".to_owned()),
                ("Package credit".to_owned(), "$2.25".to_owned()),
                ("Reserved credit".to_owned(), "$10.00".to_owned()),
            ]
        );
        assert_eq!(run(StatusCode::OK, r#"{"credit":"9"}"#).unwrap().remaining, Some(900));
    }

    #[test]
    fn account_ids_do_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        for echoed in ["7d3e9b1c", "0c4f2a9e"] {
            assert!(!dump.contains(echoed), "{dump}");
        }
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::UNAUTHORIZED, BAD_KEY), Err(ProviderError::Unauthorized));
        assert_eq!(
            run(StatusCode::FORBIDDEN, r#"{"status":403,"message":"Forbidden here"}"#),
            Err(ProviderError::Vendor("Forbidden here".into()))
        );
        assert_eq!(
            run(StatusCode::SERVICE_UNAVAILABLE, r#"{"status":503,"message":"Busy","reason":null}"#),
            Err(ProviderError::Vendor("Busy".into()))
        );
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"credit":"lots"}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
