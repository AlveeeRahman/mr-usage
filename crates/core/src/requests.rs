//! Every request this app can make, in one place: the usage call of each
//! provider, and the update check, which carries no key.
//!
//! `net::Http` refuses anything that is not a row here, so a mistake in a
//! provider module, or a vendor reply that tries to steer it, cannot turn a
//! usage check into a call that sends mail or changes an account. Some vendors
//! offer no key that can only read usage (Resend is one), which makes this
//! table the limit on what the app does with such a key.
//!
//! A provider with no row can make no request. IBM Quantum has none, because
//! the app cannot call it.
//!
//! The query string and the body are not compared. Some calls carry dates or the
//! key in the query. For RunPod, Moz, Serpstat and OpenSEO the operation is in
//! the POST body, and for Majestic in the query. All of those are constants in
//! the provider modules, so review them there.

use reqwest::{Method, Url};

/// The row for the "Check for updates" button. No provider has this id, and
/// `net::Http` refuses to send a key under it.
pub(crate) const UPDATE_CHECK: &str = "updates";

/// Provider id, method, host, path. In a path, `*` is exactly one segment. In
/// a host, `*.example.com` is any host below `example.com`.
#[rustfmt::skip]
pub const REQUESTS: &[(&str, &str, &str, &str)] = &[
    ("firecrawl", "GET", "api.firecrawl.dev", "/v2/team/credit-usage"),
    ("serpapi", "GET", "serpapi.com", "/account.json"),
    ("elicit", "GET", "elicit.com", "/api/v2/usage"),
    ("context7", "GET", "context7.com", "/api/v2/usage"),
    ("tavily", "GET", "api.tavily.com", "/usage"),
    ("openrouter", "GET", "openrouter.ai", "/api/v1/key"),
    ("apify", "GET", "api.apify.com", "/v2/users/me/limits"),
    ("hunter", "GET", "api.hunter.io", "/v2/account"),
    ("runway", "GET", "api.dev.runwayml.com", "/v1/organization"),
    ("brave", "GET", "api.search.brave.com", "/res/v1/web/search"),
    ("searchapi", "GET", "www.searchapi.io", "/api/v1/me"),
    ("scrapingbee", "GET", "app.scrapingbee.com", "/api/v1/usage"),
    ("brightdata", "GET", "api.brightdata.com", "/customer/balance"),
    ("linkup", "GET", "api.linkup.so", "/v1/credits/balance"),
    ("crawlbase", "GET", "api.crawlbase.com", "/account"),
    ("youcom", "GET", "api.you.com", "/v1/billing/account_balance"),
    ("deepseek", "GET", "api.deepseek.com", "/user/balance"),
    ("moonshot", "GET", "api.moonshot.ai", "/v1/users/me/balance"),
    ("vercelgateway", "GET", "ai-gateway.vercel.sh", "/v1/credits"),
    ("novita", "GET", "api.novita.ai", "/openapi/v1/billing/balance/detail"),
    ("fal", "GET", "api.fal.ai", "/v1/account/billing"),
    ("siliconflow", "GET", "api.siliconflow.com", "/v1/user/info"),
    ("venice", "GET", "api.venice.ai", "/api/v1/api_keys/rate_limits"),
    ("openuncensored", "GET", "api.openuncensored.com", "/v1/credits"),
    ("ollama", "GET", "ollama.com", "/api/balance"),
    ("poe", "GET", "api.poe.com", "/usage/current_balance"),
    ("nanogpt", "POST", "api.nano-gpt.com", "/api/check-balance"),
    ("elevenlabs", "GET", "api.elevenlabs.io", "/v1/user/subscription"),
    ("deepgram", "GET", "api.deepgram.com", "/v1/projects/*/balances"),
    ("did", "GET", "api.d-id.com", "/credits"),
    ("heygen", "GET", "api.heygen.com", "/v3/users/me"),
    ("stability", "GET", "api.stability.ai", "/v1/user/balance"),
    ("bfl", "GET", "api.bfl.ai", "/v1/credits"),
    ("luma", "GET", "api.lumalabs.ai", "/dream-machine/v1/credits"),
    ("recraft", "GET", "external.api.recraft.ai", "/v1/users/me"),
    ("higgsfield", "GET", "api.higgsfield.ai", "/models/usage"),
    ("kling", "GET", "api-singapore.klingai.com", "/account/costs"),
    ("wavespeed", "GET", "api.wavespeed.ai", "/api/v3/balance"),
    ("meshy", "GET", "api.meshy.ai", "/openapi/v2/balance"),
    ("fishaudio", "GET", "api.fish.audio", "/wallet/self/api-credit"),
    ("soniox", "GET", "api.soniox.com", "/v1/usage/summary"),
    ("gradium", "GET", "api.gradium.ai", "/api/usages/credits"),
    ("deepl", "GET", "api.deepl.com", "/v2/usage"),
    ("deepl", "GET", "api-free.deepl.com", "/v2/usage"),
    ("runpod", "POST", "api.runpod.io", "/graphql"),
    ("vast", "GET", "console.vast.ai", "/api/v0/users/current"),
    ("digitalocean", "GET", "api.digitalocean.com", "/v2/customers/my/balance"),
    ("azurequantum", "GET", "*.quantum.azure.com", "/subscriptions/*/*/*/providers/Microsoft.Quantum/workspaces/*/quotas"),
    ("ahrefs", "GET", "api.ahrefs.com", "/v3/subscription-info/limits-and-usage"),
    ("moz", "POST", "api.moz.com", "/jsonrpc"),
    ("semrush", "GET", "www.semrush.com", "/users/countapiunits.html"),
    ("seranking", "GET", "api.seranking.com", "/v1/account/subscription"),
    ("serpstat", "POST", "api.serpstat.com", "/v4/"),
    ("mangools", "GET", "api.mangools.com", "/v3/kwfinder/limits"),
    ("dataforseo", "GET", "api.dataforseo.com", "/v3/appendix/user_data"),
    ("majestic", "GET", "api.majestic.com", "/api/json"),
    ("keywordseverywhere", "GET", "api.keywordseverywhere.com", "/v1/account/credits"),
    ("openseo", "POST", "app.openseo.so", "/mcp"),
    ("similarweb", "GET", "api.similarweb.com", "/v3/batch/credits"),
    ("resend", "GET", "api.resend.com", "/usage"),
    ("sendgrid", "GET", "api.sendgrid.com", "/v3/user/credits"),
    ("brevo", "GET", "api.brevo.com", "/v3/account"),
    (UPDATE_CHECK, "GET", "api.github.com", "/repos/AlveeeRahman/mr-usage/releases/latest"),
];

/// Whether `provider` may send `method` to `url`.
pub fn is_listed(provider: &str, method: &Method, url: &Url) -> bool {
    REQUESTS.iter().any(|(id, verb, host, path)| {
        *id == provider
            && method.as_str() == *verb
            && url.host_str().is_some_and(|h| host_matches(h, host))
            && path_matches(url.path(), path)
    })
}

/// `host` equals `pattern`, or sits below `example.com` for `*.example.com`.
pub(crate) fn host_matches(host: &str, pattern: &str) -> bool {
    match pattern.strip_prefix("*.") {
        Some(suffix) => host.strip_suffix(suffix).is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
        None => host == pattern,
    }
}

fn path_matches(path: &str, pattern: &str) -> bool {
    // An encoded slash could make one segment here two at the vendor.
    if path.to_ascii_lowercase().contains("%2f") {
        return false;
    }
    let (mut have, mut want) = (path.split('/'), pattern.split('/'));
    loop {
        match (have.next(), want.next()) {
            (None, None) => return true,
            (Some(h), Some(w)) if h == w || (w == "*" && !h.is_empty()) => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::registry;

    fn listed(provider: &str, method: &Method, url: &str) -> bool {
        is_listed(provider, method, &Url::parse(url).unwrap())
    }

    /// The keys that can send mail or spend credits when the vendor has no
    /// narrower key, or when the user pastes a full one anyway. Each has one
    /// read-only call. Widening any of them must fail this test first.
    #[test]
    fn keys_that_can_send_mail_reach_one_read_only_call() {
        let rows = |id: &str| REQUESTS.iter().filter(|r| r.0 == id).map(|r| (r.1, r.2, r.3)).collect::<Vec<_>>();
        assert_eq!(rows("resend"), [("GET", "api.resend.com", "/usage")]);
        assert_eq!(rows("sendgrid"), [("GET", "api.sendgrid.com", "/v3/user/credits")]);
        assert_eq!(rows("brevo"), [("GET", "api.brevo.com", "/v3/account")]);
        assert_eq!(rows("similarweb"), [("GET", "api.similarweb.com", "/v3/batch/credits")]);
        assert_eq!(
            rows("deepl"),
            [("GET", "api.deepl.com", "/v2/usage"), ("GET", "api-free.deepl.com", "/v2/usage")]
        );
    }

    #[test]
    fn sending_and_changing_calls_are_not_listed() {
        for (id, url) in [
            ("resend", "https://api.resend.com/emails"),
            ("resend", "https://api.resend.com/usage/"),
            ("resend", "https://api.resend.com/usage/../emails"),
            ("resend", "https://api.resend.com/api-keys"),
            ("sendgrid", "https://api.sendgrid.com/v3/mail/send"),
            ("sendgrid", "https://api.sendgrid.com/v3/user/credits%2f..%2fmail"),
            ("brevo", "https://api.brevo.com/v3/smtp/email"),
            ("deepl", "https://api.deepl.com/v2/translate"),
            ("similarweb", "https://api.similarweb.com/v3/batch/request-report"),
            // Another provider's call, even though it is a listed one.
            ("resend", "https://api.brevo.com/v3/account"),
            ("", "https://api.resend.com/usage"),
        ] {
            assert!(!listed(id, &Method::GET, url), "{id} GET {url}");
        }
        for (id, _, host, path) in REQUESTS.iter().filter(|r| r.1 == "GET") {
            let url = format!("https://{}{}", host.replace('*', "a"), path.replace('*', "a"));
            assert!(listed(id, &Method::GET, &url), "{id} GET {url}");
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                assert!(!listed(id, &method, &url), "{id} {method} {url}");
            }
        }
    }

    #[test]
    fn the_table_matches_the_registry() {
        let providers = registry();
        for (id, method, host, _) in REQUESTS {
            assert!(
                *id == UPDATE_CHECK || providers.iter().any(|p| p.id() == *id),
                "{id} is not a provider"
            );
            assert!(["GET", "POST"].contains(method), "{id} {method}");
            assert!(!host.is_empty(), "{id}");
        }
        for p in providers.iter().filter(|p| p.id() != "ibmquantum") {
            // DeepL adds its second host in words after the address.
            let shown = Url::parse(p.endpoint().split(' ').next().unwrap_or_default());
            let row = REQUESTS
                .iter()
                .find(|r| r.0 == p.id())
                .unwrap_or_else(|| panic!("{} has no row", p.id()));
            if p.config_field().is_none() {
                let method = Method::from_bytes(row.1.as_bytes()).unwrap();
                assert!(is_listed(p.id(), &method, &shown.unwrap()), "{} shows another address", p.id());
            }
            assert_eq!(p.allowed_host(), row.2, "{}", p.id());
        }
    }

    #[test]
    fn patterns() {
        assert!(path_matches("/v1/projects/abc/balances", "/v1/projects/*/balances"));
        for bad in [
            "/v1/projects//balances",
            "/v1/projects/a/b/balances",
            "/v1/projects/a%2Fkeys/balances",
            "/v1/projects/a",
        ] {
            assert!(!path_matches(bad, "/v1/projects/*/balances"), "{bad}");
        }
        assert!(host_matches("a.b.example.com", "*.example.com"));
        for bad in ["example.com", ".example.com", "evilexample.com"] {
            assert!(!host_matches(bad, "*.example.com"), "{bad}");
        }
    }
}
