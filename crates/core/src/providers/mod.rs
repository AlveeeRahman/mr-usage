//! One module per provider. To add a vendor, add a module, implement
//! `Provider`, and list it in `registry`.

use std::sync::Arc;

use serde::Deserialize;

use crate::provider::{Provider, ProviderError};
use crate::redact;

pub mod ahrefs;
pub mod apify;
pub mod azurequantum;
pub mod bfl;
pub mod brave;
pub mod brevo;
pub mod brightdata;
pub mod context7;
pub mod crawlbase;
pub mod dataforseo;
pub mod deepgram;
pub mod deepl;
pub mod deepseek;
pub mod did;
pub mod digitalocean;
pub mod elevenlabs;
pub mod elicit;
pub mod fal;
pub mod firecrawl;
pub mod fishaudio;
pub mod gradium;
pub mod heygen;
pub mod higgsfield;
pub mod hunter;
pub mod ibmquantum;
pub mod keywordseverywhere;
pub mod kling;
pub mod linkup;
pub mod luma;
pub mod majestic;
pub mod mangools;
pub mod meshy;
pub mod moonshot;
pub mod moz;
pub mod nanogpt;
pub mod novita;
pub mod ollama;
pub mod openrouter;
pub mod openseo;
pub mod openuncensored;
pub mod poe;
pub mod recraft;
pub mod resend;
pub mod runpod;
pub mod runway;
pub mod scrapingbee;
pub mod searchapi;
pub mod semrush;
pub mod sendgrid;
pub mod seranking;
pub mod serpapi;
pub mod serpstat;
pub mod siliconflow;
pub mod similarweb;
pub mod soniox;
pub mod stability;
pub mod tavily;
pub mod vast;
pub mod venice;
pub mod vercelgateway;
pub mod wavespeed;
pub mod youcom;

/// Every provider the app knows about, in display order.
pub fn registry() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(firecrawl::Firecrawl),
        Arc::new(serpapi::SerpApi),
        Arc::new(elicit::Elicit),
        Arc::new(context7::Context7),
        Arc::new(tavily::Tavily),
        Arc::new(openrouter::OpenRouter),
        Arc::new(apify::Apify),
        Arc::new(hunter::Hunter),
        Arc::new(runway::Runway),
        Arc::new(brave::Brave),
        Arc::new(searchapi::SearchApi),
        Arc::new(scrapingbee::ScrapingBee),
        Arc::new(brightdata::BrightData),
        Arc::new(linkup::Linkup),
        Arc::new(crawlbase::Crawlbase),
        Arc::new(youcom::YouCom),
        Arc::new(deepseek::DeepSeek),
        Arc::new(moonshot::Moonshot),
        Arc::new(vercelgateway::VercelGateway),
        Arc::new(novita::Novita),
        Arc::new(fal::Fal),
        Arc::new(siliconflow::SiliconFlow),
        Arc::new(venice::Venice),
        Arc::new(openuncensored::OpenUncensored),
        Arc::new(ollama::Ollama),
        Arc::new(poe::Poe),
        Arc::new(nanogpt::NanoGpt),
        Arc::new(elevenlabs::ElevenLabs),
        Arc::new(deepgram::Deepgram),
        Arc::new(did::DId),
        Arc::new(heygen::HeyGen),
        Arc::new(stability::Stability),
        Arc::new(bfl::BlackForestLabs),
        Arc::new(luma::Luma),
        Arc::new(recraft::Recraft),
        Arc::new(higgsfield::Higgsfield),
        Arc::new(kling::Kling),
        Arc::new(wavespeed::WaveSpeed),
        Arc::new(meshy::Meshy),
        Arc::new(fishaudio::FishAudio),
        Arc::new(soniox::Soniox),
        Arc::new(gradium::Gradium),
        Arc::new(deepl::DeepL),
        Arc::new(resend::Resend),
        Arc::new(sendgrid::SendGrid),
        Arc::new(brevo::Brevo),
        Arc::new(runpod::RunPod),
        Arc::new(vast::Vast),
        Arc::new(digitalocean::DigitalOcean),
        Arc::new(azurequantum::AzureQuantum),
        Arc::new(ibmquantum::IbmQuantum),
        Arc::new(ahrefs::Ahrefs),
        Arc::new(moz::Moz),
        Arc::new(semrush::Semrush),
        Arc::new(seranking::SeRanking),
        Arc::new(serpstat::Serpstat),
        Arc::new(mangools::Mangools),
        Arc::new(dataforseo::DataForSeo),
        Arc::new(majestic::Majestic),
        Arc::new(keywordseverywhere::KeywordsEverywhere),
        Arc::new(openseo::OpenSeo),
        Arc::new(similarweb::Similarweb),
    ]
}

/// Providers an earlier release had and this one does not, as (id, name). The
/// id is the account a user's key may still sit under in the credential store,
/// so the app deletes it at start and `--forget-keys` covers it too.
pub const RETIRED: &[(&str, &str)] = &[("xai", "xAI")];

/// Longest vendor error string shown to the user.
pub(crate) const MAX_VENDOR_TEXT: usize = 200;

/// Pull a human-readable message out of an error body. Handles the shapes
/// the vendors document: `{"error": "text"}`, `{"error": {"message": "text"}}`
/// (with `code` as a string or, at OpenRouter, a number), `{"message": "text"}`
/// and `{"error": <number>, "message": "text"}`.
pub(crate) fn error_message(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ErrorField {
        Text(String),
        /// NanoGPT sends a number here and the text in `message`.
        Number(#[expect(dead_code, reason = "only its shape matters")] serde_json::Number),
        Object {
            message: Option<String>,
            code: Option<serde_json::Value>,
        },
    }
    #[derive(Deserialize)]
    struct Envelope {
        error: Option<ErrorField>,
        message: Option<String>,
    }
    let envelope: Envelope = serde_json::from_slice(body).ok()?;
    let text = match (envelope.error, envelope.message) {
        (Some(ErrorField::Object { message: Some(m), .. }), _) => m,
        (
            Some(ErrorField::Object {
                message: None,
                code: Some(c),
            }),
            _,
        ) => match c {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        },
        (Some(ErrorField::Text(t)), Some(m)) => format!("{t}. {m}"),
        (Some(ErrorField::Text(t)), None) => t,
        (_, Some(m)) => m,
        _ => return None,
    };
    let clean = redact::vendor_text(&text, MAX_VENDOR_TEXT);
    (!clean.is_empty()).then_some(clean)
}

/// The text of a FastAPI-style `{"detail": "text"}` body, or the first `msg`
/// of `{"detail": [{"loc", "msg", "type"}]}`.
pub(crate) fn detail_message(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Item {
        msg: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Detail {
        Text(String),
        Items(Vec<Item>),
    }
    #[derive(Deserialize)]
    struct Envelope {
        detail: Detail,
    }
    let text = match serde_json::from_slice::<Envelope>(body).ok()?.detail {
        Detail::Text(t) => t,
        Detail::Items(items) => items.into_iter().find_map(|i| i.msg)?,
    };
    let clean = redact::vendor_text(&text, MAX_VENDOR_TEXT);
    (!clean.is_empty()).then_some(clean)
}

/// The `error.code` field of an `{"error": {"code": ...}}` body, if present.
pub(crate) fn error_code(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Inner {
        code: Option<String>,
    }
    #[derive(Deserialize)]
    struct Envelope {
        error: Option<serde_json::Value>,
    }
    let envelope: Envelope = serde_json::from_slice(body).ok()?;
    let inner: Inner = serde_json::from_value(envelope.error?).ok()?;
    inner.code
}

/// Fallback when an error body has no message we can read.
pub(crate) fn http_status_message(status: reqwest::StatusCode) -> String {
    format!("The vendor returned HTTP {}.", status.as_u16())
}

pub(crate) fn malformed() -> ProviderError {
    ProviderError::Vendor("The vendor's response did not match its documentation.".into())
}

/// A non-negative JSON number as a whole count. Fractions round down.
pub(crate) fn count(v: Option<f64>) -> Option<u64> {
    v.filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.floor() as u64)
}

/// A non-negative dollar amount as whole cents, rounded to the nearest cent.
pub(crate) fn cents(usd: Option<f64>) -> Option<u64> {
    usd.filter(|n| n.is_finite() && *n >= 0.0).map(|n| (n * 100.0).round() as u64)
}

/// True when a vendor's error line says the key was refused. Vendors that
/// answer HTTP 200 for everything leave only the text to go by. "Keyword" and
/// "author" are everyday words at an SEO vendor and say nothing about the key,
/// and a web page is an outage or a block, not an answer.
pub(crate) fn blames_key(text: &str) -> bool {
    if text.trim_start().starts_with('<') {
        return false;
    }
    let lower = text.to_ascii_lowercase().replace("keyword", "");
    ["key", "unauth", "authoriz", "authoris", "authenticat"]
        .iter()
        .any(|w| lower.contains(w))
}

/// A finite number a vendor sent as a string.
pub(crate) fn decimal(raw: Option<&str>) -> Option<f64> {
    raw?.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A balance that may be below zero, as (cents left, cents owed). One of the two
/// is always zero. A debt is a reading, not a broken reply: the card shows zero
/// left and what is owed.
pub(crate) fn signed_cents(usd: f64) -> Option<(u64, u64)> {
    let size = cents(Some(usd.abs()))?;
    Some(if usd < 0.0 { (0, size) } else { (size, 0) })
}

/// `$12.34` from cents.
pub(crate) fn dollars(cents: u64) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

/// A count with thousands separators is the frontend's job; here a plain
/// integer string is enough for `extra` values.
pub(crate) fn whole(n: f64) -> String {
    if n.is_finite() && n >= 0.0 {
        (n.floor() as u64).to_string()
    } else {
        "?".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, Theme, View, WindowGeometry};

    #[test]
    fn registry_ids_are_unique_and_stable() {
        let ids: Vec<_> = registry().iter().map(|p| p.id()).collect();
        assert_eq!(
            ids,
            [
                "firecrawl",
                "serpapi",
                "elicit",
                "context7",
                "tavily",
                "openrouter",
                "apify",
                "hunter",
                "runway",
                "brave",
                "searchapi",
                "scrapingbee",
                "brightdata",
                "linkup",
                "crawlbase",
                "youcom",
                "deepseek",
                "moonshot",
                "vercelgateway",
                "novita",
                "fal",
                "siliconflow",
                "venice",
                "openuncensored",
                "ollama",
                "poe",
                "nanogpt",
                "elevenlabs",
                "deepgram",
                "did",
                "heygen",
                "stability",
                "bfl",
                "luma",
                "recraft",
                "higgsfield",
                "kling",
                "wavespeed",
                "meshy",
                "fishaudio",
                "soniox",
                "gradium",
                "deepl",
                "resend",
                "sendgrid",
                "brevo",
                "runpod",
                "vast",
                "digitalocean",
                "azurequantum",
                "ibmquantum",
                "ahrefs",
                "moz",
                "semrush",
                "seranking",
                "serpstat",
                "mangools",
                "dataforseo",
                "majestic",
                "keywordseverywhere",
                "openseo",
                "similarweb",
            ]
        );
    }

    #[test]
    fn a_retired_provider_is_not_in_the_registry() {
        for (id, _) in RETIRED {
            assert!(registry().iter().all(|p| p.id() != *id), "{id} is offered and has its key deleted");
        }
    }

    /// The settings file of someone who used xAI in 1.0, with it in every list.
    #[test]
    fn settings_with_a_retired_provider_keep_everything_else() {
        let path = std::env::temp_dir().join(format!("mr-usage-retired-{}.json", std::process::id()));
        std::fs::write(
            &path,
            br#"{
              "pollIntervalSecs": 900,
              "enabled": ["serpapi", "xai", "deepseek", "deepgram"],
              "theme": "dark",
              "pinned": ["deepseek", "xai", "serpapi"],
              "collapsed": ["xai", "deepgram"],
              "view": "pinned",
              "providerConfig": {"deepgram": "project-1", "xai": "65c1e471-205f-4566-9c5a-07198bcdf4ce"},
              "window": {"x": 10, "y": 20, "width": 800, "height": 600, "maximized": false}
            }"#,
        )
        .unwrap();
        let providers = registry();
        let ids: Vec<&str> = providers.iter().map(|p| p.id()).collect();
        let loaded = Settings::load(&path, &ids);
        std::fs::remove_file(&path).unwrap();
        let list = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            loaded,
            Settings {
                poll_interval_secs: 900,
                enabled: list(&["serpapi", "deepseek", "deepgram"]),
                theme: Theme::Dark,
                pinned: list(&["deepseek", "serpapi"]),
                collapsed: list(&["deepgram"]),
                view: View::Pinned,
                provider_config: [("deepgram".to_owned(), "project-1".to_owned())].into_iter().collect(),
                window: Some(WindowGeometry {
                    x: 10,
                    y: 20,
                    width: 800,
                    height: 600,
                    maximized: false,
                }),
            }
        );
    }

    /// A provider with an extra setting shows a template with `<…>` in the
    /// add form and builds the real URL from the setting; every other
    /// provider's endpoint must be a real URL on its own allowlist.
    #[test]
    fn every_provider_endpoint_is_on_its_own_allowlist() {
        for p in registry() {
            if p.config_field().is_some() {
                assert!(p.endpoint().contains('<'), "{} should show a template", p.id());
                continue;
            }
            let url = reqwest::Url::parse(p.endpoint().split(' ').next().unwrap()).unwrap();
            assert!(crate::net::check_allowed(&url, p.allowed_host()).is_ok(), "{}", p.id());
        }
    }

    #[test]
    fn every_provider_has_a_category_and_a_display_name() {
        for p in registry() {
            assert!(!p.display_name().is_empty(), "{}", p.id());
            assert!(!p.category().label().is_empty(), "{}", p.id());
        }
    }

    #[test]
    fn every_provider_has_a_docs_page_and_a_floor_of_at_least_a_minute() {
        for p in registry() {
            assert!(p.docs_url().starts_with("https://"), "{}", p.id());
            assert!(p.min_poll_interval().as_secs() >= 60, "{}", p.id());
        }
    }

    #[test]
    fn error_shapes() {
        assert_eq!(error_message(br#"{"error":"plain"}"#).as_deref(), Some("plain"));
        assert_eq!(
            error_message(br#"{"error":{"code":"c","message":"nested"}}"#).as_deref(),
            Some("nested")
        );
        assert_eq!(
            error_message(br#"{"error":{"code":401,"message":"Missing Authentication header"}}"#).as_deref(),
            Some("Missing Authentication header")
        );
        assert_eq!(error_message(br#"{"error":{"code":503}}"#).as_deref(), Some("503"));
        assert_eq!(
            error_message(br#"{"error":"Rate limit exceeded","message":"Slow down."}"#).as_deref(),
            Some("Rate limit exceeded. Slow down.")
        );
        assert_eq!(
            error_message(br#"{"error":400,"message":"Unexpected error"}"#).as_deref(),
            Some("Unexpected error")
        );
        assert_eq!(error_message(br#"{"error":400}"#), None);
        assert_eq!(error_message(b"<html>"), None);
        assert_eq!(
            detail_message(br#"{"detail":"Invalid credentials"}"#).as_deref(),
            Some("Invalid credentials")
        );
        assert_eq!(
            detail_message(br#"{"detail":[{"loc":["query"]},{"msg":"Field required"}]}"#).as_deref(),
            Some("Field required")
        );
        assert_eq!(detail_message(br#"{"detail":""}"#), None);
        assert_eq!(detail_message(br#"{"message":"m"}"#), None);
        assert_eq!(
            error_code(br#"{"error":{"code":"usage_unavailable","message":"m"}}"#).as_deref(),
            Some("usage_unavailable")
        );
    }

    #[test]
    fn number_helpers() {
        assert_eq!(count(Some(9450.9)), Some(9450));
        assert_eq!(count(Some(-1.0)), None);
        assert_eq!(count(Some(f64::NAN)), None);
        assert_eq!(cents(Some(74.5)), Some(7450));
        assert_eq!(cents(Some(0.005)), Some(1));
        assert_eq!(cents(None), None);
        assert_eq!(decimal(Some(" 1E+4 ")), Some(10_000.0));
        assert_eq!(decimal(Some("-0.5")), Some(-0.5));
        for bad in [None, Some(""), Some("NaN"), Some("inf"), Some("$5")] {
            assert_eq!(decimal(bad), None);
        }
        assert_eq!(signed_cents(4.18), Some((418, 0)));
        assert_eq!(signed_cents(-1.5), Some((0, 150)));
        assert_eq!(signed_cents(0.0), Some((0, 0)));
        assert_eq!(signed_cents(f64::NAN), None);
        assert_eq!(dollars(7450), "$74.50");
        assert_eq!(dollars(5), "$0.05");
        assert_eq!(whole(500.784475), "500");
    }

    /// Prepaid accounts can go below zero. That is a debt, not a broken reply.
    #[test]
    fn a_negative_balance_is_a_debt_for_every_dollar_balance_vendor() {
        let (ok, now) = (reqwest::StatusCode::OK, jiff::Timestamp::UNIX_EPOCH);
        for (name, result) in [
            ("brightdata", brightdata::parse(ok, None, br#"{"balance":-3.2}"#, now)),
            ("linkup", linkup::parse(ok, None, br#"{"balance":-3.2}"#, now)),
            ("vercelgateway", vercelgateway::parse(ok, None, br#"{"balance":"-3.2"}"#, now)),
            (
                "siliconflow",
                siliconflow::parse(ok, None, br#"{"data":{"totalBalance":"-3.2"}}"#, now),
            ),
        ] {
            let s = result.unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(s.remaining, Some(0), "{name}");
            assert!(s.extra.contains(&("Owed".to_owned(), "$3.20".to_owned())), "{name}: {:?}", s.extra);
        }
    }
}
