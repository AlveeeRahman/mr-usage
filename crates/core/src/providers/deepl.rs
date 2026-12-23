//! DeepL characters.
//!
//! Verified 2026-12-23 against
//! <https://developers.deepl.com/api-reference/usage-and-quota/check-usage-and-limits>:
//! `GET /v2/usage`, `Authorization: DeepL-Auth-Key <key>`. 200 body
//! `{character_count, character_limit}`, and on Pro plans also the key's own
//! count and limit, speech minutes and the billing period. A limit of
//! 1000000000000 means that none is set.
//!
//! Two hosts: a Free key ends in `:fx` and goes to `api-free.deepl.com`, every
//! other key to `api.deepl.com`
//! (<https://developers.deepl.com/docs/getting-started/auth>). Both are listed in
//! `requests::REQUESTS` with this one path.
//!
//! US and Japan accounts have their own hosts, and their keys work only there
//! (<https://developers.deepl.com/docs/getting-started/regional-endpoints>). This
//! module does not contact those.
//!
//! The key: this call needs the scope `usage:read`, and a key can be limited to
//! it (<https://developers.deepl.com/docs/admin/permission-scopes>). DeepL names
//! the Pro, Developer, Growth and Enterprise plans for that and not Free.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{message, code?}`. 403 is a wrong key, or a limited key without the
//! scope, whose message starts with "Missing required scope(s)". 429 and 529 mean
//! too many requests and 456 a used-up quota.
//!
//! Fixtures: `deepl_200_free.json` and `deepl_200_pro.json` hold the values of
//! the page's examples. `deepl_403_scope.json` is the message form shown on
//! <https://developers.deepl.com/docs/admin/api-key-permissions>.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_timestamp};

pub struct DeepL;

const ENDPOINT: &str = "https://api.deepl.com/v2/usage";
/// What the add form shows, since the key decides between the two hosts.
const SHOWN: &str = "https://api.deepl.com/v2/usage (api-free.deepl.com for a Free key)";
const HOST: &str = "api.deepl.com";
const FREE_ENDPOINT: &str = "https://api-free.deepl.com/v2/usage";
const FREE_HOST: &str = "api-free.deepl.com";
const NO_LIMIT: u64 = 1_000_000_000_000;

#[derive(Deserialize)]
struct Body {
    character_count: Option<f64>,
    character_limit: Option<f64>,
    api_key_character_count: Option<f64>,
    api_key_character_limit: Option<f64>,
    speech_to_text_minutes_count: Option<f64>,
    speech_to_text_minutes_limit: Option<f64>,
    speech_to_speech_minutes_count: Option<f64>,
    speech_to_speech_minutes_limit: Option<f64>,
    end_time: Option<String>,
}

fn endpoint_for(key: &SecretString) -> (&'static str, &'static str) {
    if key.expose_secret().ends_with(":fx") {
        (FREE_ENDPOINT, FREE_HOST)
    } else {
        (ENDPOINT, HOST)
    }
}

fn cap(raw: Option<f64>) -> Option<u64> {
    count(raw).filter(|l| *l > 0 && *l < NO_LIMIT)
}

#[async_trait]
impl Provider for DeepL {
    fn id(&self) -> &'static str {
        "deepl"
    }

    fn display_name(&self) -> &'static str {
        "DeepL"
    }

    fn docs_url(&self) -> &'static str {
        "https://developers.deepl.com/api-reference/usage-and-quota/check-usage-and-limits"
    }

    fn endpoint(&self) -> &'static str {
        SHOWN
    }

    fn allowed_host(&self) -> &'static str {
        HOST
    }

    fn unit(&self) -> Unit {
        Unit::Characters
    }

    fn category(&self) -> Category {
        Category::Media
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make a separate key just for Mr. Usage with only the usage:read permission. DeepL offers that on its API Pro, Developer, Growth and Enterprise plans. A key without that limit can also translate, which uses up your characters. Accounts in DeepL's US and Japan regions are not supported.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let (endpoint, host) = endpoint_for(key);
        let auth = Auth::Header {
            name: "authorization",
            prefix: "DeepL-Auth-Key ",
            value: key,
        };
        let response = http.get(endpoint, host, auth).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        let message = error_message(body);
        let no_scope = message
            .as_deref()
            .is_some_and(|m| m.to_ascii_lowercase().contains("required scope"));
        return Err(match status.as_u16() {
            403 if no_scope => ProviderError::Unsupported(
                "This key cannot read usage. In DeepL, give it the usage:read permission or make a key that has it.".into(),
            ),
            401 | 403 => ProviderError::Unauthorized,
            429 | 529 => ProviderError::RateLimited { retry_after, message },
            _ => ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(status))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let used = count(parsed.character_count).ok_or_else(malformed)?;
    // Without this field "no limit" would be a guess.
    count(parsed.character_limit).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.period_end = parsed.end_time.as_deref().and_then(parse_timestamp);
    match cap(parsed.character_limit) {
        Some(limit) => {
            snapshot.remaining = Some(limit.saturating_sub(used));
            snapshot.limit = Some(limit);
        }
        None => snapshot.spent = Some(used),
    }
    if let (Some(used), Some(limit)) = (count(parsed.api_key_character_count), cap(parsed.api_key_character_limit)) {
        snapshot.extra.push(("Used by this key".to_owned(), format!("{used} of {limit}")));
    }
    for (label, used, limit) in [
        (
            "Speech to text",
            parsed.speech_to_text_minutes_count,
            parsed.speech_to_text_minutes_limit,
        ),
        (
            "Speech to speech",
            parsed.speech_to_speech_minutes_count,
            parsed.speech_to_speech_minutes_limit,
        ),
    ] {
        if let (Some(used), Some(limit)) = (count(used), cap(limit)) {
            snapshot.extra.push((label.to_owned(), format!("{used} of {limit} min used")));
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: &str = include_str!("../../tests/fixtures/deepl_200_free.json");
    const PRO: &str = include_str!("../../tests/fixtures/deepl_200_pro.json");
    const NO_SCOPE: &str = include_str!("../../tests/fixtures/deepl_403_scope.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn free_plan_counts_down_from_its_limit() {
        let s = run(StatusCode::OK, FREE).unwrap();
        assert_eq!((s.remaining, s.limit, s.spent), (Some(1_069_882), Some(1_250_000), None));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn pro_plan_without_a_limit_shows_what_was_used() {
        let s = run(StatusCode::OK, PRO).unwrap();
        assert_eq!((s.remaining, s.limit, s.spent), (None, None, Some(5_947_223)));
        assert_eq!(s.period_end.unwrap().to_string(), "2025-06-13T09:18:42Z");
        assert_eq!(
            s.extra,
            vec![
                ("Speech to text".to_owned(), "30 of 600 min used".to_owned()),
                ("Speech to speech".to_owned(), "12 of 600 min used".to_owned()),
            ]
        );
    }

    #[test]
    fn a_limit_on_the_key_is_shown() {
        let s = run(
            StatusCode::OK,
            &PRO.replace("\"api_key_character_limit\": 1000000000000", "\"api_key_character_limit\": 5000"),
        )
        .unwrap();
        assert_eq!(s.extra[0], ("Used by this key".to_owned(), "636 of 5000".to_owned()));
    }

    #[test]
    fn the_key_picks_the_host() {
        let host = |k: &str| endpoint_for(&SecretString::from(k.to_owned())).1;
        assert_eq!(host("279a2e9d-83b3-c416-7e2d-f721593e42a0:fx"), "api-free.deepl.com");
        assert_eq!(host("279a2e9d-83b3-c416-7e2d-f721593e42a0"), "api.deepl.com");
    }

    #[test]
    fn a_key_without_the_scope_is_told_which_key_works() {
        let Err(ProviderError::Unsupported(m)) = run(StatusCode::FORBIDDEN, NO_SCOPE) else {
            panic!("a key without the scope must stop polling with advice");
        };
        assert!(m.contains("usage:read"), "{m}");
    }

    #[test]
    fn errors_map() {
        assert_eq!(run(StatusCode::FORBIDDEN, ""), Err(ProviderError::Unauthorized));
        for code in [429, 529] {
            assert!(matches!(
                run(StatusCode::from_u16(code).unwrap(), r#"{"message":"Too many requests"}"#),
                Err(ProviderError::RateLimited { message: Some(_), .. })
            ));
        }
        assert_eq!(
            run(StatusCode::from_u16(456).unwrap(), r#"{"message":"Quota exceeded"}"#),
            Err(ProviderError::Vendor("Quota exceeded".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"character_count":5}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
