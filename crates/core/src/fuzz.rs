//! Entry points for the fuzz targets in `fuzz/`, and the hostile-vendor test.
//! Compiled only for tests and with the `fuzzing` feature, which the app never
//! enables, so nothing here is in a shipped binary.
//!
//! The targets feed arbitrary bytes to the code that handles vendor
//! responses and to the redaction rules. Both take input from outside the
//! app's control: a vendor can change its API, and a log line can carry
//! anything a vendor sends. The checks are that nothing panics and that the
//! guarantees the rest of the crate relies on hold for every input.

use std::time::Duration;

use jiff::Timestamp;
use reqwest::StatusCode;

use reqwest::Url;
use secrecy::{ExposeSecret, SecretString};

use crate::net::check_allowed;
use crate::poller::{MAX_EXTRA_CHARS, MAX_EXTRA_ROWS, without_key_material};
use crate::provider::{Provider, ProviderError, Snapshot};
use crate::providers::*;

type Parser = fn(StatusCode, Option<Duration>, &[u8], Timestamp) -> Result<Snapshot, ProviderError>;

/// Every provider parser with the common signature. Brave reads rate-limit
/// headers as well and is handled by [`parse`] separately; IBM Quantum has
/// no parser because the app cannot call its API.
const PARSERS: &[Parser] = &[
    ahrefs::parse,
    apify::parse,
    azurequantum::parse,
    bfl::parse,
    brightdata::parse,
    context7::parse,
    crawlbase::parse,
    dataforseo::parse,
    deepgram::parse,
    deepseek::parse,
    did::parse,
    digitalocean::parse,
    elevenlabs::parse,
    elicit::parse,
    fal::parse,
    firecrawl::parse,
    fishaudio::parse,
    gradium::parse,
    heygen::parse,
    higgsfield::parse,
    hunter::parse,
    keywordseverywhere::parse,
    kling::parse,
    linkup::parse,
    luma::parse,
    majestic::parse,
    mangools::parse,
    meshy::parse,
    moonshot::parse,
    moz::parse,
    nanogpt::parse,
    novita::parse,
    ollama::parse,
    openai::parse,
    openrouter::parse,
    openseo::parse,
    openuncensored::parse,
    poe::parse,
    recraft::parse,
    runpod::parse,
    runway::parse,
    scrapingbee::parse,
    searchapi::parse,
    semrush::parse,
    seranking::parse,
    serpapi::parse,
    serpstat::parse,
    siliconflow::parse,
    soniox::parse,
    stability::parse,
    tavily::parse,
    vast::parse,
    venice::parse,
    vercelgateway::parse,
    wavespeed::parse,
    xai::parse,
    youcom::parse,
];

/// HTTP statuses worth exercising. The parsers branch on 401, 403, 429 and
/// the success range, so a short list reaches every branch far faster than
/// a random 16-bit value would.
const STATUSES: &[u16] = &[200, 201, 204, 400, 401, 402, 403, 404, 409, 422, 429, 500, 502, 503];

/// Number of parsers [`parse`] can select, Brave included.
pub fn parser_count() -> usize {
    PARSERS.len() + 1
}

/// Run one provider parser. `selector` picks the parser (wrapping), `status`
/// picks an HTTP status from a fixed list (wrapping), and `body` is the
/// response. For Brave, the first three lines of `body` become the three
/// rate-limit headers and the rest is the response body.
pub fn parse(selector: u8, status: u8, body: &[u8]) -> Result<Snapshot, ProviderError> {
    let status = StatusCode::from_u16(STATUSES[usize::from(status) % STATUSES.len()]).unwrap_or(StatusCode::OK);
    let now = Timestamp::UNIX_EPOCH;
    let retry_after = Some(Duration::from_secs(u64::from(selector)));
    let index = usize::from(selector) % parser_count();
    match PARSERS.get(index) {
        Some(p) => p(status, retry_after, body, now),
        None => {
            let mut lines = body.splitn(4, |b| *b == b'\n');
            let mut header = |name: &str| {
                let value = lines.next().map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
                (name.to_owned(), value)
            };
            let headers = [
                header("x-ratelimit-limit"),
                header("x-ratelimit-remaining"),
                header("x-ratelimit-reset"),
            ];
            let rest = lines.next().unwrap_or_default();
            brave::parse(status, retry_after, &headers, rest, now)
        }
    }
}

/// What the window gets for one vendor reply: a provider parser, then the
/// poller's filter. Panics when the result breaks a rule the window relies on,
/// whatever the vendor sent.
pub fn check_reply(selector: u8, status: u8, body: &[u8], key: &SecretString) {
    let outcome = without_key_material(parse(selector, status, body), key);
    let secret = key.expose_secret().to_ascii_lowercase();
    let clean = |text: &str, max: usize| {
        assert!(text.chars().count() <= max, "{} characters: {text:?}", text.chars().count());
        assert!(
            !text.chars().any(|c| c.is_control() || crate::redact::is_invisible(c)),
            "a character nobody can see: {text:?}"
        );
        assert!(!text.to_ascii_lowercase().contains(&secret), "the key came through: {text:?}");
    };
    match outcome {
        Ok(reading) => {
            assert!(reading.extra.len() <= MAX_EXTRA_ROWS, "{} rows", reading.extra.len());
            // Taking the key out puts "[redacted]" in, which can be longer.
            for text in reading.extra.iter().flat_map(|(label, value)| [label, value]) {
                clean(text, 3 * MAX_EXTRA_CHARS);
            }
        }
        Err(e) => {
            let text = e.to_string();
            assert!(!text.is_empty(), "an error with nothing to say");
            clean(&text, 3 * 200);
        }
    }
}

/// Where a request would go for a user's extra setting. Panics when it is
/// anywhere but the provider's own hosts, whatever the setting holds.
pub fn check_config(selector: u8, config: &str) {
    let (endpoint, host) = match selector % 3 {
        0 => (
            azurequantum::build_endpoint(Some(config)),
            azurequantum::AzureQuantum.allowed_host(),
        ),
        1 => (deepgram::endpoint_for(Some(config)), deepgram::Deepgram.allowed_host()),
        _ => (xai::endpoint_for(Some(config)), xai::XAi.allowed_host()),
    };
    let Ok(endpoint) = endpoint else { return };
    let url = Url::parse(&endpoint);
    assert!(
        url.is_ok_and(|url| check_allowed(&url, host).is_ok()),
        "{config:?} leads to {endpoint:?}"
    );
}

/// The shared error-body reader, which every parser falls back to.
pub fn error_message(body: &[u8]) -> Option<String> {
    super::providers::error_message(body)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const KEY: &str = "plainwordkey";

    /// Every place in `value` that holds a string, a number or a boolean.
    fn leaves(value: &Value, at: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => map
                .iter()
                .for_each(|(k, v)| leaves(v, &format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), out)),
            Value::Array(items) => items.iter().enumerate().for_each(|(i, v)| leaves(v, &format!("{at}/{i}"), out)),
            Value::Null => {}
            _ => out.push(at.to_owned()),
        }
    }

    /// Every documented reply, with each value in turn swapped for something a
    /// hostile or broken vendor could send, through every parser that reads it.
    #[test]
    fn no_vendor_reply_can_break_a_card() {
        let key = SecretString::from(KEY.to_owned());
        let hostile = [
            json!(-1),
            json!(1e308),
            json!(-1e308),
            json!(u64::MAX),
            json!("-99999999999999999999999.5"),
            json!("NaN"),
            json!("inf"),
            json!("9999-12-31T23:59:59Z"),
            json!(KEY),
            json!(format!(
                "api_key={KEY}\u{202e}\n\u{0}<img src=x onerror=alert(1)>{}",
                "x".repeat(5000)
            )),
            json!([]),
            json!({}),
            Value::Null,
        ];
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut read = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let Ok(reply) = serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()) else {
                continue;
            };
            let original = serde_json::to_vec(&reply).unwrap();
            let mut places = Vec::new();
            leaves(&reply, "", &mut places);
            for parser in 0..u8::try_from(parser_count()).unwrap() {
                for status in 0..u8::try_from(STATUSES.len()).unwrap() {
                    check_reply(parser, status, &original, &key);
                }
                if parse(parser, 0, &original).is_err() {
                    continue;
                }
                read.insert(parser);
                for place in &places {
                    let mut changed = reply.clone();
                    for value in &hostile {
                        *changed.pointer_mut(place).unwrap() = value.clone();
                        check_reply(parser, 0, &serde_json::to_vec(&changed).unwrap(), &key);
                    }
                }
            }
        }
        // Brave answers in headers and Semrush in plain text, so neither has a
        // JSON reply to change here. The fuzz targets cover both.
        assert_eq!(read.len() + 2, parser_count(), "a parser without a documented reply");
    }

    #[test]
    fn a_reply_built_to_exhaust_the_parser_is_refused() {
        let key = SecretString::from(KEY.to_owned());
        for body in [
            "[".repeat(60_000),
            "{\"data\":".repeat(7_000),
            format!("{{\"error\":\"{}\"}}", "http://a ".repeat(7_000)),
            format!("{{\"message\":\"{}\"}}", "%25".repeat(20_000)),
        ] {
            for parser in 0..u8::try_from(parser_count()).unwrap() {
                for status in [0, 3, 10] {
                    check_reply(parser, status, body.as_bytes(), &key);
                }
            }
        }
    }

    #[test]
    fn no_setting_can_send_a_key_elsewhere() {
        let path = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Quantum/workspaces/w";
        for config in [
            format!("https://w.eastus.quantum.azure.com{path}"),
            format!("https://evil.example{path}"),
            format!("https://evil.example/.quantum.azure.com{path}"),
            format!("https://evil.example\\.quantum.azure.com{path}"),
            format!("https://w.quantum.azure.com@evil.example{path}"),
            format!("https://w.quantum.azure.com:8443{path}"),
            format!("https://evil.example#.quantum.azure.com{path}"),
            format!("https://evilquantum.azure.com{path}"),
            "../../v1/keys".to_owned(),
            "x/../../../@evil.example".to_owned(),
            "a?b#c".to_owned(),
            "\u{0}\u{202e}".to_owned(),
        ] {
            for provider in 0..3 {
                check_config(provider, &config);
            }
        }
    }
}
