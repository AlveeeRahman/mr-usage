//! OpenSEO Cloud credits.
//!
//! OpenSEO publishes no REST endpoint for the balance. Its documented API is an
//! MCP server (<https://openseo.so/docs/mcp>, "Connect with an API key"):
//! `https://app.openseo.so/mcp` with `Authorization: Bearer oseo_<key>`. The
//! server is open source, and its `whoami` tool returns the credits left and is
//! described there as "Uses no credits":
//! <https://github.com/every-app/open-seo/blob/main/src/server/mcp/tools/whoami.ts>
//! (read 2026-12-23 at commit 0c8af8d). Mr. Usage sends one fixed `tools/call`
//! request for `whoami`. No other tool is ever named.
//!
//! The server is stateless (`transport.ts`, same commit), so the call needs no
//! `initialize` first. It answers 406 unless `Accept` lists both JSON and
//! `text/event-stream`. It answers in JSON today; the MCP transport also lets a
//! server answer the same request as one event, so both are read.
//!
//! Result: `{jsonrpc, id, result: {content, structuredContent: {userEmail,
//! scopes, mode, creditsRemaining}}}`. `creditsRemaining` is plan credits plus
//! bought credits, or `null` when OpenSEO cannot reach its billing service.
//! `src/shared/billing.ts` sets 1000 credits to the dollar, and
//! <https://openseo.so/docs/billing> says the app shows credits in dollars, so
//! the dollar value is a line. The email, the scopes and the text copy of both
//! in `content` are never deserialized.
//!
//! The call changes one thing. On a new hosted account's first call `whoami`
//! also sets up the account's billing record, as opening the OpenSEO app does,
//! and OpenSEO marks the tool as not read-only for that reason. It buys nothing
//! and uses no credits.
//!
//! A self-hosted OpenSEO has no credits and no such balance: it spends the
//! owner's own DataForSEO account, which the DataForSEO card covers.
//!
//! Errors (`api-key-auth.ts`, same commit): `{"error": "<code>",
//! "error_description": "<text>"}` with 401 `invalid_api_key`, 403
//! `account_access_revoked`, 429 `rate_limited` with `Retry-After`, and 500.
//!
//! Fixtures: no example body is published. `openseo_200.json` is the output of
//! the server's own MCP library (2.3.1) for a `whoami` result shaped as in that
//! file, and `openseo_403.json` is the body `api-key-auth.ts` builds.

use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use secrecy::SecretString;
use serde::Deserialize;

use super::{MAX_VENDOR_TEXT, count, dollars, error_message, http_status_message, malformed};
use crate::net::{Auth, Http};
use crate::provider::{Category, Provider, ProviderError, Snapshot, Unit};
use crate::redact;

pub struct OpenSeo;

const ENDPOINT: &str = "https://app.openseo.so/mcp";
const HOST: &str = "app.openseo.so";
/// Fixed request. Carries no key and names the one tool that reads the balance.
const REQUEST: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"whoami","arguments":{}}}"#;
const ACCEPT: &[(&str, &str)] = &[("accept", "application/json, text/event-stream")];
const CREDITS_PER_CENT: u64 = 10;

#[derive(Deserialize)]
struct Body {
    result: Option<ToolResult>,
}

/// `content` repeats the account email as text and is deliberately absent.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolResult {
    structured_content: Option<WhoAmI>,
}

/// `userEmail` is deliberately absent. The outer option is "field missing",
/// the inner one is the documented `null`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WhoAmI {
    #[serde(default, deserialize_with = "present")]
    credits_remaining: Option<Option<f64>>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(d).map(Some)
}

/// The JSON message inside an event stream, or the body unchanged. A stream may
/// open with an event whose data is empty.
fn json_part(body: &[u8]) -> &[u8] {
    body.split(|b| *b == b'\n')
        .filter_map(|line| line.strip_prefix(b"data:"))
        .find(|data| !data.trim_ascii().is_empty())
        .unwrap_or(body)
}

/// `error_description`, falling back to the shapes other vendors use.
fn vendor_message(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Envelope {
        error_description: Option<String>,
    }
    serde_json::from_slice::<Envelope>(body)
        .ok()
        .and_then(|e| e.error_description)
        .map(|t| redact::vendor_text(&t, MAX_VENDOR_TEXT))
        .filter(|t| !t.is_empty())
        .or_else(|| error_message(body))
}

/// The `error` code of `{"error": "<code>", "error_description": "<text>"}`.
fn error_name(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Envelope {
        error: Option<String>,
    }
    serde_json::from_slice::<Envelope>(body).ok()?.error
}

#[async_trait]
impl Provider for OpenSeo {
    fn id(&self) -> &'static str {
        "openseo"
    }

    fn display_name(&self) -> &'static str {
        "OpenSEO"
    }

    fn docs_url(&self) -> &'static str {
        "https://openseo.so/docs/mcp"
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
        Category::Seo
    }

    fn min_poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn note(&self) -> Option<&'static str> {
        Some(
            "OpenSEO has no limited key. Any key can do what you can do there, such as start paid jobs and make reports public, so make a separate one just for Mr. Usage. For OpenSEO Cloud. The first call on a new account also sets up its billing record, at no cost. A self-hosted OpenSEO spends your DataForSEO account, so use that card instead.",
        )
    }

    async fn fetch(&self, key: &SecretString, _config: Option<&str>, http: &Http) -> Result<Snapshot, ProviderError> {
        let response = http.post_json(ENDPOINT, HOST, Auth::Bearer(key), ACCEPT, REQUEST).await?;
        parse(response.status, response.retry_after, &response.body, Timestamp::now())
    }
}

pub(crate) fn parse(status: StatusCode, retry_after: Option<Duration>, body: &[u8], now: Timestamp) -> Result<Snapshot, ProviderError> {
    match status {
        StatusCode::UNAUTHORIZED => return Err(ProviderError::Unauthorized),
        // The key's access was taken away for good, so polling stops.
        StatusCode::FORBIDDEN if error_name(body).as_deref() == Some("account_access_revoked") => {
            let text = vendor_message(body).unwrap_or_else(|| "OpenSEO revoked this key's access.".into());
            return Err(ProviderError::Unsupported(text));
        }
        StatusCode::TOO_MANY_REQUESTS => {
            return Err(ProviderError::RateLimited {
                retry_after,
                message: vendor_message(body),
            });
        }
        s if !s.is_success() => {
            return Err(ProviderError::Vendor(
                vendor_message(body).unwrap_or_else(|| http_status_message(s)),
            ));
        }
        _ => {}
    }
    let body = json_part(body);
    let parsed: Body = serde_json::from_slice(body).map_err(|_| malformed())?;
    let Some(account) = parsed.result.and_then(|r| r.structured_content) else {
        // A JSON-RPC error arrives with HTTP 200.
        return Err(error_message(body).map_or_else(malformed, ProviderError::Vendor));
    };
    let Some(credits) = account.credits_remaining.ok_or_else(malformed)? else {
        return Err(ProviderError::Vendor("OpenSEO could not read the credit balance just now.".into()));
    };
    // Overdrawn reads as nothing left.
    let remaining = count(Some(credits.max(0.0))).ok_or_else(malformed)?;
    let mut snapshot = Snapshot::at(now);
    snapshot.remaining = Some(remaining);
    snapshot
        .extra
        .push(("In dollars".to_owned(), dollars(remaining / CREDITS_PER_CENT)));
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = include_str!("../../tests/fixtures/openseo_200.json");
    const REVOKED: &str = include_str!("../../tests/fixtures/openseo_403.json");

    fn run(status: StatusCode, body: &str) -> Result<Snapshot, ProviderError> {
        parse(status, None, body.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn whoami_result_is_a_credit_balance() {
        let s = run(StatusCode::OK, OK).unwrap();
        assert_eq!((s.remaining, s.limit, s.spent), (Some(500), None, None));
        assert_eq!(s.extra, vec![("In dollars".to_owned(), "$0.50".to_owned())]);
    }

    #[test]
    fn the_same_result_as_an_event_stream_parses() {
        let s = run(StatusCode::OK, &format!("event: message\ndata: {}\n\n", OK.trim())).unwrap();
        assert_eq!(s.remaining, Some(500));
        let primed = format!("id: 1\r\ndata: \r\n\r\nevent: message\r\ndata: {}\r\n\r\n", OK.trim());
        assert_eq!(run(StatusCode::OK, &primed).unwrap().remaining, Some(500));
    }

    #[test]
    fn the_account_email_does_not_survive() {
        let dump = format!("{:?}", run(StatusCode::OK, OK).unwrap());
        for echoed in ["user@example.com", "mcp", "hosted"] {
            assert!(!dump.contains(echoed), "{dump}");
        }
    }

    #[test]
    fn an_overdrawn_account_has_nothing_left() {
        let s = run(StatusCode::OK, &OK.replace("\"creditsRemaining\":500", "\"creditsRemaining\":-3")).unwrap();
        assert_eq!(s.remaining, Some(0));
    }

    #[test]
    fn a_null_balance_and_a_tool_error_are_vendor_errors() {
        let null = OK.replace(
            "\"mode\":\"hosted\",\"creditsRemaining\":500",
            "\"mode\":\"hosted\",\"creditsRemaining\":null",
        );
        assert_eq!(
            run(StatusCode::OK, &null),
            Err(ProviderError::Vendor("OpenSEO could not read the credit balance just now.".into()))
        );
        assert_eq!(
            run(
                StatusCode::OK,
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"Tool whoami not found"}}"#
            ),
            Err(ProviderError::Vendor("Tool whoami not found".into()))
        );
    }

    #[test]
    fn errors_map() {
        assert_eq!(
            run(StatusCode::UNAUTHORIZED, r#"{"error":"invalid_api_key","error_description":"x"}"#),
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            run(StatusCode::FORBIDDEN, r#"{"error":"other","error_description":"Not now"}"#),
            Err(ProviderError::Vendor("Not now".into()))
        );
        assert_eq!(
            run(StatusCode::FORBIDDEN, REVOKED),
            Err(ProviderError::Unsupported(
                "This API key's organization access was revoked. Create a new key in Settings.".into()
            ))
        );
        assert_eq!(
            parse(
                StatusCode::TOO_MANY_REQUESTS,
                Some(Duration::from_secs(60)),
                br#"{"error":"rate_limited","error_description":"Rate limit exceeded"}"#,
                Timestamp::UNIX_EPOCH
            ),
            Err(ProviderError::RateLimited {
                retry_after: Some(Duration::from_secs(60)),
                message: Some("Rate limit exceeded".into())
            })
        );
        assert_eq!(
            run(StatusCode::BAD_GATEWAY, "<html>"),
            Err(ProviderError::Vendor("The vendor returned HTTP 502.".into()))
        );
    }

    #[test]
    fn unparseable_200_is_malformed() {
        for body in ["not json", "{}", r#"{"result":{}}"#, r#"{"result":{"structuredContent":{}}}"#] {
            assert_eq!(run(StatusCode::OK, body), Err(malformed()), "{body}");
        }
    }

    #[test]
    fn the_request_names_only_the_balance_tool() {
        let request: serde_json::Value = serde_json::from_str(REQUEST).unwrap();
        assert_eq!(request["method"], "tools/call");
        assert_eq!(request["params"]["name"], "whoami");
    }
}
