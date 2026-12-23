//! SendGrid email credits.
//!
//! Verified 2026-12-23 against
//! <https://www.twilio.com/docs/sendgrid/api-reference/users-api/retrieve-your-credit-balance>:
//! `GET https://api.sendgrid.com/v3/user/credits`, `Authorization: Bearer
//! <key>`. 200 body `{remain, total, overage, used, last_reset, next_reset,
//! reset_frequency}`, the dates as `YYYY-MM-DD`.
//!
//! The key: SendGrid lists the scope `user.credits.read`
//! (<https://www.twilio.com/docs/sendgrid/api-reference/api-key-permissions>),
//! and a Custom Access key can be limited to it. Neither page ties that scope to
//! this endpoint in words.
//!
//! EU regional subusers use `api.eu.sendgrid.com`, which this module does not
//! contact.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{errors: [{field, message}]}`. 401 covers a wrong key, an address
//! that is not on the account's allow list and a disabled account. 403 "access
//! forbidden" means the key lacks the scope
//! (<https://support.sendgrid.com/hc/en-us/articles/18322114821403>), and the
//! API reference also gives 403 for a temporary block.
//!
//! Fixtures: `sendgrid_200.json` holds the values of the page's example.
//! `sendgrid_403.json` is built from the two error pages.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{MAX_VENDOR_TEXT, count, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit, parse_date};
use crate::redact;

pub struct SendGrid;

const ENDPOINT: &str = "https://api.sendgrid.com/v3/user/credits";
const HOST: &str = "api.sendgrid.com";

#[derive(Deserialize)]
struct Body {
    remain: Option<f64>,
    total: Option<f64>,
    overage: Option<f64>,
    next_reset: Option<String>,
}

#[async_trait]
impl Provider for SendGrid {
    fn id(&self) -> &'static str {
        "sendgrid"
    }

    fn display_name(&self) -> &'static str {
        "SendGrid"
    }

    fn docs_url(&self) -> &'static str {
        "https://www.twilio.com/docs/sendgrid/api-reference/users-api/retrieve-your-credit-balance"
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
        Category::Email
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "Make a separate key just for Mr. Usage. In SendGrid pick Custom Access and allow only reading your credits (scope user.credits.read). That key cannot send mail. A Full Access key can.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.get(ENDPOINT, HOST, Auth::Bearer(key)).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

const NO_SCOPE: &str = "This key cannot read your credits. Make a Custom Access key that can only read credits (scope user.credits.read).";

/// The first message of `{"errors": [{"message": "text"}]}`.
fn first_error(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Item {
        message: Option<String>,
    }
    #[derive(Deserialize)]
    struct Envelope {
        errors: Vec<Item>,
    }
    let envelope: Envelope = serde_json::from_slice(body).ok()?;
    let text = envelope.errors.into_iter().find_map(|e| e.message)?;
    let clean = redact::vendor_text(&text, MAX_VENDOR_TEXT);
    (!clean.is_empty()).then_some(clean)
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        let message = first_error(body);
        let says = |words: &str| message.as_deref().is_some_and(|m| m.to_ascii_lowercase().contains(words));
        return Err(match status {
            // The key is not what is wrong here, so say what SendGrid said.
            StatusCode::UNAUTHORIZED if says("not whitelisted") || says("maximum credits") || says("disabled") => {
                ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(status)))
            }
            StatusCode::UNAUTHORIZED if says("not authorized") => ProviderError::Unsupported(NO_SCOPE.into()),
            StatusCode::UNAUTHORIZED => ProviderError::Unauthorized,
            StatusCode::FORBIDDEN if says("forbidden") || says("scope") => ProviderError::Unsupported(NO_SCOPE.into()),
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited { retry_after, message },
            s => ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(s))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    // `remain` may drop below zero, which `count` refuses.
    let remaining = count(parsed.remain.map(|r| r.max(0.0))).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(remaining);
    snapshot.limit = count(parsed.total).filter(|t| *t > 0);
    snapshot.period_end = parsed.next_reset.as_deref().and_then(parse_date);
    if let Some(over) = count(parsed.overage).filter(|o| *o > 0) {
        snapshot.extra.push(("Over the limit by".to_owned(), over.to_string()));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/sendgrid_200.json");
    const FORBIDDEN: &str = include_str!("../../tests/fixtures/sendgrid_403.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    fn error(text: &str) -> String {
        format!(r#"{{"errors":[{{"field":null,"message":"{text}"}}]}}"#)
    }

    #[test]
    fn documented_200_parses() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(200), Some(200)));
        assert_eq!(s.period_end.unwrap().to_string(), "2013-02-01T00:00:00Z");
        assert!(s.extra.is_empty());
    }

    #[test]
    fn an_overdrawn_account_shows_zero_left() {
        let s = run(StatusCode::OK, r#"{"remain":-5,"total":100,"overage":5,"used":105}"#).unwrap();
        assert_eq!((s.remaining, s.limit, s.period_end), (Some(0), Some(100), None));
        assert_eq!(s.extra, vec![("Over the limit by".to_owned(), "5".to_owned())]);
    }

    #[test]
    fn a_key_without_the_scope_is_told_which_key_works() {
        for (status, body) in [
            (StatusCode::FORBIDDEN, FORBIDDEN.to_owned()),
            (StatusCode::FORBIDDEN, error("Incorrect Scopes")),
            (StatusCode::UNAUTHORIZED, error("Authenticated user is not authorized")),
        ] {
            assert_eq!(run(status, &body), Err(ProviderError::Unsupported(NO_SCOPE.into())), "{body}");
        }
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(
                StatusCode::UNAUTHORIZED,
                &error("The provided authorization grant is invalid, expired, or revoked")
            ),
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(run(StatusCode::UNAUTHORIZED, ""), Err(ProviderError::Unauthorized));
        for text in [
            "The requestor's IP address is not whitelisted",
            "Maximum credits exceeded",
            "Account Disabled",
        ] {
            assert_eq!(run(StatusCode::UNAUTHORIZED, &error(text)), Err(ProviderError::Vendor(text.into())));
        }
        // A temporary block is not the key's fault, so polling goes on.
        assert_eq!(
            run(StatusCode::FORBIDDEN, &error("Too many bad requests")),
            Err(ProviderError::Vendor("Too many bad requests".into()))
        );
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, &error("too many requests")),
            Err(ProviderError::RateLimited { message: Some(_), .. })
        ));
        assert_eq!(
            run(StatusCode::INTERNAL_SERVER_ERROR, ""),
            Err(ProviderError::Vendor("The vendor returned HTTP 500.".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"total":100}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
