//! "Check for updates": one question to GitHub, asked only when the user
//! presses the button.
//!
//! `GET https://api.github.com/repos/<owner>/<repo>/releases/latest` returns the
//! newest published release that is not a draft or a pre-release, and needs no
//! sign-in for a public repository
//! (<https://docs.github.com/en/rest/releases/releases#get-the-latest-release>,
//! read 2026-12-23). The request carries no key, no cookie and nothing about the
//! user. GitHub asks every client for a `User-Agent`, so it sees the app's name
//! and version, the same line every vendor sees, and the address the request
//! comes from, as any web server does.
//!
//! Only the version number is read from the answer. Nothing is downloaded or
//! installed, and no address from the answer is shown or opened: the page to
//! visit is fixed in here.

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::net::Http;
use crate::provider::ProviderError;

const ENDPOINT: &str = "https://api.github.com/repos/AlveeeRahman/mr-usage/releases/latest";
/// The one host this check may contact. No provider shares it.
pub const HOST: &str = "api.github.com";
/// Where the user can get a new version.
pub const RELEASES_PAGE: &str = "https://github.com/AlveeeRahman/mr-usage/releases/latest";
/// No API version is named. GitHub refuses a version it has retired, and an old
/// copy of the app is the one that needs this answer most.
const HEADERS: &[(&str, &str)] = &[("accept", "application/vnd.github+json")];

/// What the window shows after a check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// This copy's version, written as releases are: `1.1`.
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub releases_page: &'static str,
}

/// `v1.1`, `1.1` or `1.1.0`, as three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u32, u32, u32);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            let part = parts.next()?;
            // No sign, no space, and short enough to be a version.
            (part.len() <= 6 && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse().ok())?
        };
        let (major, minor) = (number()?, number()?);
        let patch = match text.matches('.').count() {
            1 => 0,
            2 => number()?,
            _ => return None,
        };
        Some(Self(major, minor, patch))
    }
}

/// One decimal place unless there is something to say after it.
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.0, self.1)?;
        if self.2 == 0 { Ok(()) } else { write!(f, ".{}", self.2) }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// Ask GitHub for the newest release. Called by the button and nothing else
/// (`tests/source_audit.rs`).
pub async fn check(http: &Http) -> Result<UpdateCheck, String> {
    let answer = http.get_public(ENDPOINT, HOST, HEADERS).await.map_err(unreachable)?;
    read(answer.status, &answer.body, env!("CARGO_PKG_VERSION"))
}

/// The shared network code speaks of vendors and keys. There is no key here.
fn unreachable(e: ProviderError) -> String {
    match e {
        ProviderError::Vendor(_) => "Something between this computer and GitHub answered instead, such as a firewall or a VPN.".into(),
        other => other.to_string(),
    }
}

fn read(status: StatusCode, body: &[u8], current: &str) -> Result<UpdateCheck, String> {
    match status {
        // GitHub counts requests without a sign-in per network address, and
        // answers either way once an address has used them up.
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            return Err("GitHub is not taking more requests from your network right now. Try again in an hour.".into());
        }
        s if !s.is_success() => return Err(format!("GitHub answered with HTTP {}. Try again later.", s.as_u16())),
        _ => {}
    }
    let unreadable = || "GitHub's answer could not be read. Try again later.".to_owned();
    let release: Release = serde_json::from_slice(body).map_err(|_| unreadable())?;
    let latest = Version::parse(&release.tag_name).ok_or_else(unreadable)?;
    let current = Version::parse(current).ok_or_else(unreadable)?;
    Ok(UpdateCheck {
        current: current.to_string(),
        latest: latest.to_string(),
        update_available: latest > current,
        releases_page: RELEASES_PAGE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::check_allowed;
    use crate::providers::registry;
    use crate::requests::{UPDATE_CHECK, is_listed};

    fn answer(tag: &str) -> Vec<u8> {
        format!(r#"{{"url":"https://evil.example","html_url":"https://evil.example","tag_name":"{tag}","body":"notes"}}"#).into_bytes()
    }

    fn newer(tag: &str, current: &str) -> bool {
        read(StatusCode::OK, &answer(tag), current).unwrap().update_available
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("v1.2", "1.1.0") && newer("v1.10", "1.9.0") && newer("v2.0", "1.99.9") && newer("v1.1.1", "1.1.0"));
        for same_or_older in ["v1.1", "1.1", "v1.1.0", "v1.0.0", "v0.1.0"] {
            assert!(!newer(same_or_older, "1.1.0"), "{same_or_older}");
        }
    }

    #[test]
    fn the_answer_is_two_versions_and_a_fixed_page() {
        let found = read(StatusCode::OK, &answer("v1.2"), "1.1.0").unwrap();
        assert_eq!((found.current.as_str(), found.latest.as_str()), ("1.1", "1.2"));
        assert_eq!(read(StatusCode::OK, &answer("v1.2.3"), "1.1.0").unwrap().latest, "1.2.3");
        let shown = serde_json::to_string(&found).unwrap();
        assert!(
            shown.contains(r#""updateAvailable":true"#) && shown.contains(RELEASES_PAGE),
            "{shown}"
        );
        assert!(!shown.contains("evil"), "{shown}");
    }

    #[test]
    fn a_tag_that_is_no_version_is_refused() {
        for tag in [
            "",
            "v",
            "latest",
            "v1",
            "v1.2.3.4",
            "v1.-2",
            "v1.2-beta",
            "v1. 2",
            "v1.2.",
            "v1.9999999",
            "<b>v1.2</b>",
            "v\\u202e1.2",
        ] {
            assert!(read(StatusCode::OK, &answer(tag), "1.1.0").is_err(), "{tag}");
        }
        for body in ["", "[]", "{}", r#"{"tag_name":12}"#, "<html>"] {
            assert!(read(StatusCode::OK, body.as_bytes(), "1.1.0").is_err(), "{body}");
        }
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        for status in [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS] {
            assert!(read(status, b"{}", "1.1.0").unwrap_err().contains("in an hour"));
        }
        assert!(read(StatusCode::NOT_FOUND, b"{}", "1.1.0").unwrap_err().contains("404"));
    }

    #[test]
    fn no_message_speaks_of_a_key() {
        let page = unreachable(ProviderError::Vendor("Your key is untouched".into()));
        assert!(page.contains("firewall") && !page.contains("key"), "{page}");
    }

    #[test]
    fn the_check_has_a_host_of_its_own() {
        assert!(check_allowed(&ENDPOINT.parse().unwrap(), HOST).is_ok());
        assert!(is_listed(UPDATE_CHECK, &reqwest::Method::GET, &ENDPOINT.parse().unwrap()));
        for provider in registry() {
            assert!(
                check_allowed(&ENDPOINT.parse().unwrap(), provider.allowed_host()).is_err(),
                "{}",
                provider.id()
            );
        }
    }

    #[test]
    fn this_build_has_a_version_the_check_can_read() {
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }
}
