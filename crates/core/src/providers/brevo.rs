//! Brevo email and SMS credits.
//!
//! Verified 2026-12-23 against <https://developers.brevo.com/reference/get-account>:
//! `GET https://api.brevo.com/v3/account`, header `api-key: <key>`. 200 body
//! with `plan: [{type, credits, creditsType, startDate, endDate}]`, where `type`
//! is `payAsYouGo`, `free`, `subscription` or `sms` and `credits` is what is
//! left. No total is given.
//!
//! The same reply holds the owner's name, login email, company, street address,
//! relay login and a marketing automation key. `Body` names none of them, so
//! serde skips them and the raw buffer is zeroized by the caller.
//!
//! The key: a Restricted key reaches only the resources picked for it, each with
//! None, Read, Read/write or All, and a Full key reaches everything
//! (<https://help.brevo.com/hc/en-us/articles/209467485>). One of them is called
//! Account (<https://help.brevo.com/hc/en-us/articles/40158277171474>). No page
//! says in words that it covers this call.
//!
//! Cost: the page states no price for this call.
//!
//! Errors: `{code, message}` with 401 for a wrong key and 403 for a missing
//! permission (<https://developers.brevo.com/docs/how-it-works>). The help
//! article quotes "Access denied for resource" for a missing permission without
//! its status, so both statuses are checked for it. An account can also refuse
//! unknown IP addresses (<https://developers.brevo.com/docs/ip-security>).
//!
//! Fixture: `brevo_200.json` holds the page's plan example. Every other value
//! in it is made up.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{count, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};

pub struct Brevo;

const ENDPOINT: &str = "https://api.brevo.com/v3/account";
const HOST: &str = "api.brevo.com";

/// Credits only. The name, email, address and relay login next to them are
/// deliberately absent.
#[derive(Deserialize)]
struct Body {
    plan: Option<Vec<Plan>>,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: Option<String>,
}

#[derive(Deserialize)]
struct Plan {
    #[serde(rename = "type")]
    kind: Option<String>,
    credits: Option<f64>,
}

#[async_trait]
impl Provider for Brevo {
    fn id(&self) -> &'static str {
        "brevo"
    }

    fn display_name(&self) -> &'static str {
        "Brevo"
    }

    fn docs_url(&self) -> &'static str {
        "https://developers.brevo.com/reference/get-account"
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
            "Make a separate key just for Mr. Usage. In Brevo pick Restricted permissions, set Account to Read and leave the rest at None. A Full key can also send campaigns and export your contacts.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let auth = Auth::Header {
            name: "api-key",
            prefix: "",
            value: key,
        };
        let response = http.get(ENDPOINT, HOST, auth).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    if !status.is_success() {
        let message = error_message(body);
        let pending = serde_json::from_slice::<ErrorBody>(body).is_ok_and(|e| e.code.as_deref() == Some("account_under_validation"));
        let says = |words: &str| message.as_deref().is_some_and(|m| m.contains(words));
        return Err(match status {
            // Brevo is still checking the account. The key is fine.
            s if pending => ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(s))),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if says("Access denied") => ProviderError::Unsupported(NO_ACCESS.into()),
            // The key is fine and the address is not, so say what Brevo said.
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if says(" IP ") => {
                ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(status)))
            }
            StatusCode::UNAUTHORIZED => ProviderError::Unauthorized,
            StatusCode::FORBIDDEN => ProviderError::Unsupported(NO_ACCESS.into()),
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited { retry_after, message },
            s => ProviderError::Vendor(message.unwrap_or_else(|| http_status_message(s))),
        });
    }
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let plans = parsed.plan.filter(|p| !p.is_empty()).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    let mut email = Vec::new();
    for plan in plans {
        let credits = count(plan.credits.map(|c| c.max(0.0))).ok_or_else(malformed)?;
        match plan.kind.as_deref() {
            Some("sms") => snapshot.extra.push(("SMS credits".to_owned(), credits.to_string())),
            Some("free") => email.push(("Free plan", credits)),
            Some("subscription") => email.push(("Subscription", credits)),
            Some("payAsYouGo") => email.push(("Pay as you go", credits)),
            // Not a documented kind. Listed, so nothing is hidden, and not added up.
            _ => snapshot.extra.push(("Other credits".to_owned(), credits.to_string())),
        }
    }
    if !email.is_empty() {
        snapshot.remaining = Some(email.iter().fold(0u64, |sum, (_, n)| sum.saturating_add(*n)));
    }
    if email.len() > 1 {
        snapshot
            .extra
            .extend(email.into_iter().map(|(label, n)| (label.to_owned(), n.to_string())));
    }
    Ok(snapshot)
}

const NO_ACCESS: &str = "This key cannot read your account. In Brevo, set Account to Read for it, or make a Restricted key that has that.";

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/brevo_200.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn documented_plans_parse() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit), (Some(250), None));
        assert_eq!(s.extra, vec![("SMS credits".to_owned(), "15".to_owned())]);
    }

    #[test]
    fn two_email_plans_add_up_and_are_listed() {
        let body = r#"{"plan":[{"type":"subscription","credits":1000.5},{"type":"payAsYouGo","credits":500}]}"#;
        let s = run(StatusCode::OK, body).unwrap();
        assert_eq!(s.remaining, Some(1500));
        assert_eq!(
            s.extra,
            vec![
                ("Subscription".to_owned(), "1000".to_owned()),
                ("Pay as you go".to_owned(), "500".to_owned())
            ]
        );
    }

    #[test]
    fn an_account_with_only_sms_has_no_email_number() {
        let s = run(StatusCode::OK, r#"{"plan":[{"type":"sms","credits":3}]}"#).unwrap();
        assert_eq!(s.remaining, None);
        assert_eq!(s.extra.len(), 1);
    }

    #[test]
    fn an_unknown_plan_kind_is_listed_and_not_added_up() {
        let s = run(
            StatusCode::OK,
            r#"{"plan":[{"type":"free","credits":9},{"type":"new kind","credits":1}]}"#,
        )
        .unwrap();
        assert_eq!(s.remaining, Some(9));
        assert_eq!(s.extra, vec![("Other credits".to_owned(), "1".to_owned())]);
    }

    #[test]
    fn personal_details_do_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        for echoed in ["Demo", "demo", "example.com", "0a1b2c3d4e5f", "1234567", "00000"] {
            assert!(!dump.contains(echoed), "{echoed} in {dump}");
        }
    }

    #[test]
    fn a_key_without_access_is_told_which_key_works() {
        for (status, body) in [
            (StatusCode::FORBIDDEN, r#"{"code":"permission_denied","message":"No permission"}"#),
            (
                StatusCode::UNAUTHORIZED,
                r#"{"code":"unauthorized","message":"Access denied for resource"}"#,
            ),
        ] {
            assert_eq!(run(status, body), Err(ProviderError::Unsupported(NO_ACCESS.into())), "{body}");
        }
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, r#"{"code":"unauthorized","message":"Key not found"}"#),
            Err(ProviderError::Unauthorized)
        );
        let pending = r#"{"code":"account_under_validation","message":"Account is pending validation"}"#;
        assert_eq!(
            run(StatusCode::FORBIDDEN, pending),
            Err(ProviderError::Vendor("Account is pending validation".into()))
        );
        let ip = r#"{"code":"unauthorized","message":"Unknown IP address"}"#;
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, ip),
            Err(ProviderError::Vendor("Unknown IP address".into()))
        );
        assert!(matches!(
            run(StatusCode::TOO_MANY_REQUESTS, ""),
            Err(ProviderError::RateLimited { message: None, .. })
        ));
        assert_eq!(
            run(
                StatusCode::PAYMENT_REQUIRED,
                r#"{"code":"not_enough_credits","message":"Add credits"}"#
            ),
            Err(ProviderError::Vendor("Add credits".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"plan":[]}"#, r#"{"plan":[{"type":"free"}]}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }
}
