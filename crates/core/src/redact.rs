//! Scrubbing for anything that might reach a log, an error message or the UI.
//!
//! The rules are deliberately greedy. Over-redacting a log line costs nothing;
//! leaking a key costs the owner money.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use base64::prelude::*;
use secrecy::{ExposeSecret, SecretString};
use tracing_subscriber::fmt::MakeWriter;
use zeroize::Zeroizing;

const REDACTED: &str = "[redacted]";

/// Words after which the next token is treated as a secret.
const MARKERS: &[&str] = &[
    "api_key",
    "apikey",
    "api-key",
    "x-api-key",
    "access_token",
    "token",
    "secret",
    "password",
    "bearer",
    "authorization",
    "proxy-authorization",
];

/// A word that ends in one of these after a `_`, `-` or `.` names a secret
/// (`xi-api-key`, `client_secret`), and so does one that ends in one of
/// `MARKER_ENDINGS` with no separator (`accessToken`).
const MARKER_LAST_PARTS: &[&str] = &["key", "token", "secret", "password", "passwd", "credential", "signature"];
const MARKER_ENDINGS: &[&str] = &["apikey", "token", "secret", "password"];

/// HTTP auth scheme names. After a marker, a scheme word is redacted and the
/// redaction carries on to the credential that follows it
/// (`Authorization: Basic <value>`).
const AUTH_SCHEMES: &[&str] = &["basic", "digest", "negotiate", "ntlm"];

/// Prefixes of vendor key formats. Elicit documents `elk_live_`, Tavily
/// `tvly-`, Context7 `ctx7sk` and OpenRouter `sk-or-v1-` (docs/SOURCES.md,
/// 2026-10-16), OpenUncensored `ou-`, OpenSEO `oseo_` and Resend `re_` (same file,
/// 2026-12-23). TODO(verify): the Firecrawl `fc-` prefix and `elk_test_` have
/// no recorded source.
const KEY_PREFIXES: &[&str] = &[
    "fc-",
    "elk_live_",
    "elk_test_",
    "tvly-",
    "ctx7sk",
    "sk-or-v1-",
    "ou-",
    "oseo_",
    "re_",
];

/// A bare token at least this long that mixes letters and digits is treated as
/// a key. SerpApi keys are 64 hex characters. TODO(verify): no source is
/// recorded for that length; the rule does not depend on it.
const LONG_TOKEN: usize = 32;

/// Remove the userinfo, query string and fragment from a URL-shaped string.
pub fn redact_url(raw: &str) -> String {
    let (scheme, rest) = match raw.find("://") {
        Some(i) => (&raw[..i + 3], &raw[i + 3..]),
        None => ("", raw),
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    let host = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    let (path, had_query) = match tail.find(['?', '#']) {
        Some(i) => (&tail[..i], true),
        None => (tail, false),
    };
    let mut out = String::with_capacity(scheme.len() + host.len() + path.len() + 12);
    out.push_str(scheme);
    out.push_str(host);
    out.push_str(path);
    if had_query {
        out.push('?');
        out.push_str(REDACTED);
    }
    out
}

/// Scrub free text: URLs lose their query strings, values after secret
/// markers are replaced, and key-shaped tokens are replaced.
///
/// Percent-encoded ASCII is decoded first, so `api%5Fkey%3D...` is seen for
/// what it is.
pub fn scrub(text: &str) -> String {
    scrub_tokens(&scrub_urls(&decode_percent_ascii(text)))
}

/// Decode `%XX` wherever it stands for a printable ASCII character, however
/// many times it was encoded. Anything else is left as it is. Working on the
/// end of the output keeps this linear, and leaves nothing for a second pass.
fn decode_percent_ascii(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    fn tail(out: &str) -> Option<char> {
        let [.., b'%', hi, lo] = out.as_bytes() else { return None };
        let digit = |b: u8| char::from(b).to_digit(16);
        let c = char::from_u32(digit(*hi)? * 16 + digit(*lo)?)?;
        c.is_ascii_graphic().then_some(c)
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        out.push(c);
        while let Some(decoded) = tail(&out) {
            out.truncate(out.len() - 3);
            out.push(decoded);
        }
    }
    out
}

fn scrub_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = find_url_start(rest) {
        out.push_str(&rest[..start]);
        let candidate = &rest[start..];
        // A URL inside another URL's path or query ("https://a/go?to=https://b/x")
        // is scrubbed on its own. Left inside the outer URL's path, its userinfo
        // and query would come through untouched.
        let nested = find_url_start(&candidate[1..]).map_or(candidate.len(), |i| i + 1);
        let mut end = candidate[..nested]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | ')' | ']' | '}' | ','))
            .unwrap_or(nested);
        // A URL this function already scrubbed ends in "?[redacted]", and ']'
        // is a terminator. Take that bracket with the URL, or a second pass
        // would rewrite the query and leave the bracket behind, growing the
        // text by one character per pass instead of leaving it alone.
        if candidate[..end].ends_with("?[redacted") && candidate[end..].starts_with(']') {
            end += 1;
        }
        out.push_str(&redact_url(&candidate[..end]));
        rest = &candidate[end..];
    }
    out.push_str(rest);
    out
}

/// Where the first `http://` or `https://` starts, in any letter case.
fn find_url_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    text.match_indices("://").find_map(|(i, _)| {
        ["https", "http"].iter().find_map(|scheme| {
            let start = i.checked_sub(scheme.len())?;
            bytes[start..i].eq_ignore_ascii_case(scheme.as_bytes()).then_some(start)
        })
    })
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '~' | '+' | '/')
}

fn scrub_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut redact_next = false;
    let mut last_visible = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if is_word_char(c) {
            let mut end = start;
            while let Some(&(i, ch)) = chars.peek() {
                if !is_word_char(ch) {
                    break;
                }
                end = i + ch.len_utf8();
                chars.next();
            }
            let word = &text[start..end];
            // Never touch our own placeholder, so scrubbing is idempotent.
            let placeholder = word == "redacted" && out.ends_with('[');
            // Marker words go too, so a log grep for `api_key` or
            // `Authorization` comes back empty.
            if !placeholder && (redact_next || is_marker(word) || looks_like_key(word)) {
                out.push_str(REDACTED);
            } else {
                out.push_str(word);
            }
            redact_next = is_marker(word) || names_a_key(word, &text[end..]) || (redact_next && is_auth_scheme(word));
            last_visible = 'a';
        } else {
            out.push(c);
            chars.next();
            // A newline ends any "marker: value" pair, unless the value is
            // still to come ("token":\n "...").
            if c == '\n' && !matches!(last_visible, ':' | '=') {
                redact_next = false;
            }
            if !c.is_whitespace() {
                last_visible = c;
            }
        }
    }
    out
}

fn is_marker(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    MARKERS.iter().any(|m| lower == *m)
        || MARKER_ENDINGS.iter().any(|m| lower.ends_with(m))
        || lower
            .rsplit_once(['_', '-', '.'])
            .is_some_and(|(_, last)| MARKER_LAST_PARTS.contains(&last))
}

/// `key` on its own is an ordinary word, so it counts only with a value
/// behind it: `key=...`, `"key": "..."`, `Invalid API key: ...`.
fn names_a_key(word: &str, rest: &str) -> bool {
    word.eq_ignore_ascii_case("key") && rest.trim_start_matches(['"', '\'', ' ']).starts_with([':', '='])
}

fn is_auth_scheme(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    AUTH_SCHEMES.iter().any(|s| lower == *s)
}

fn has_key_prefix(word: &str) -> bool {
    KEY_PREFIXES.iter().any(|p| word.starts_with(p) && word.len() >= p.len() + 8)
}

/// Each `/`-separated segment is checked on its own, so a key inside a URL
/// path or after a slash is still caught, while a long file path made of
/// short segments is left alone.
fn looks_like_key(word: &str) -> bool {
    has_key_prefix(word)
        || word.split('/').any(|seg| {
            has_key_prefix(seg)
                || (seg.len() >= LONG_TOKEN && seg.chars().any(|c| c.is_ascii_digit()) && seg.chars().any(|c| c.is_ascii_alphabetic()))
        })
}

/// A vendor's error text can name the account's email address. URLs are left to
/// `scrub`, which already drops anything before their host.
fn without_addresses(text: &str) -> String {
    let words = text
        .split(' ')
        .map(|w| if w.contains('@') && !w.contains("://") { REDACTED } else { w });
    words.collect::<Vec<_>>().join(" ")
}

/// Characters that take no space or change the reading direction. In vendor
/// text they can only mislead: they split a word a rule would have caught, or
/// make a line read differently from what it says.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Shortest run of characters shared with the key that counts as part of it.
const SHARED_RUN: usize = 10;

/// Remove `key` from `text`: the whole key, any piece of it at least
/// `SHARED_RUN` characters long, and the same for its percent-encoded and
/// base64 forms, in any letter case. The other rules guess from a value's
/// shape or its neighbours. This one knows the key, so it also catches a
/// vendor that echoes back a key no rule would recognise.
pub fn without_key(text: &str, key: &SecretString) -> String {
    let key = key.expose_secret();
    let mut encoded = Zeroizing::new(String::with_capacity(key.len() * 3));
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(b));
        } else {
            encoded.push('%');
            for nibble in [b >> 4, b & 15] {
                encoded.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
            }
        }
    }
    let base64 = Zeroizing::new(BASE64_STANDARD.encode(key));
    let mut out = text.to_owned();
    for form in [key, encoded.as_str(), base64.as_str()] {
        out = without_runs(&out, form, SHARED_RUN.min(form.len()));
    }
    // "login:password" as one key: either half alone is still a secret.
    if let Some((login, password)) = key.split_once(':') {
        for half in [login, password] {
            out = without_runs(&out, half, half.len().min(SHARED_RUN));
        }
    }
    out
}

/// Replace every stretch of at least `min` bytes that `text` shares with
/// `secret`. Slow on long input by design, so callers cap the text first.
fn without_runs(text: &str, secret: &str, min: usize) -> String {
    let (t, k) = (text.as_bytes(), secret.as_bytes());
    // Three characters in common mean nothing, even when they are all there is.
    if min < 4 || t.len() < min {
        return text.to_owned();
    }
    let shared = |at: usize| {
        (0..k.len())
            .map(|from| {
                t[at..]
                    .iter()
                    .zip(&k[from..])
                    .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count()
            })
            .max()
            .unwrap_or(0)
    };
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut at) = (0, 0);
    while at + min <= t.len() {
        let run = if text.is_char_boundary(at) { shared(at) } else { 0 };
        if run < min {
            at += 1;
            continue;
        }
        let mut end = at + run;
        while !text.is_char_boundary(end) {
            end += 1;
        }
        out.push_str(&text[copied..at]);
        out.push_str(REDACTED);
        (copied, at) = (end, end);
    }
    out.push_str(&text[copied..]);
    out
}

/// Strip control and invisible characters, collapse whitespace, truncate and
/// scrub a string that came from a vendor before it is shown to the user.
pub fn vendor_text(raw: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(max_chars * 4));
    let mut last_space = false;
    for c in raw.chars().filter(|c| !is_invisible(*c)) {
        let c = if c.is_control() || c.is_whitespace() { ' ' } else { c };
        if c == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        cleaned.push(c);
    }
    // Scrub before truncating: a cut that lands inside a key would leave a
    // fragment too short for the key-shape rules to recognise.
    let scrubbed = scrub(&without_addresses(cleaned.trim()));
    if scrubbed.chars().count() > max_chars {
        let mut s: String = scrubbed.chars().take(max_chars).collect();
        s.push('…');
        s
    } else {
        scrubbed
    }
}

/// A `MakeWriter` that scrubs each formatted log event before it reaches the
/// wrapped writer. Install it as the only writer of the only subscriber.
#[derive(Clone)]
pub struct RedactingMakeWriter<M> {
    inner: M,
}

impl<M> RedactingMakeWriter<M> {
    pub fn new(inner: M) -> Self {
        Self { inner }
    }
}

impl<'a, M> MakeWriter<'a> for RedactingMakeWriter<M>
where
    M: MakeWriter<'a>,
{
    type Writer = RedactingWriter<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter {
            inner: self.inner.make_writer(),
            buf: Vec::with_capacity(256),
        }
    }
}

/// Buffers one log event and writes the scrubbed text when dropped.
pub struct RedactingWriter<W: Write> {
    inner: W,
    buf: Vec<u8>,
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<W: Write> Drop for RedactingWriter<W> {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.buf);
        let clean = scrub(&text);
        // Nowhere to report a failed log write; dropping it is the only option.
        let _ = self.inner.write_all(clean.as_bytes());
        let _ = self.inner.flush();
        zeroize::Zeroize::zeroize(&mut self.buf);
    }
}

/// An in-memory log sink for tests.
#[derive(Clone, Default)]
pub struct CaptureWriter(pub Arc<Mutex<Vec<u8>>>);

impl CaptureWriter {
    pub fn contents(&self) -> String {
        match self.0.lock() {
            Ok(guard) => String::from_utf8_lossy(&guard).into_owned(),
            Err(poisoned) => String::from_utf8_lossy(&poisoned.into_inner()).into_owned(),
        }
    }
}

impl Write for CaptureWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.0.lock() {
            Ok(mut guard) => guard.extend_from_slice(data),
            Err(poisoned) => poisoned.into_inner().extend_from_slice(data),
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CaptureWriter {
    type Writer = CaptureWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERP_KEY: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";
    const FC_KEY: &str = "fc-4f2a9c0d7e1b4a3c8d5e6f7a8b9c0d1e";

    #[test]
    fn vendor_text_drops_email_addresses() {
        assert_eq!(
            vendor_text("No access for <john@example.com>, ask an admin", 200),
            "No access for [redacted] ask an admin"
        );
        assert_eq!(vendor_text("see https://example.com/help", 200), "see https://example.com/help");
    }

    #[test]
    fn url_query_is_removed() {
        let url = format!("https://serpapi.com/account.json?api_key={SERP_KEY}");
        let out = redact_url(&url);
        assert_eq!(out, "https://serpapi.com/account.json?[redacted]");
    }

    #[test]
    fn url_userinfo_is_removed() {
        assert_eq!(
            redact_url("https://user:pw@example.com/a?b=c#d"),
            "https://example.com/a?[redacted]"
        );
    }

    #[test]
    fn url_inside_text_is_scrubbed() {
        let text = format!("error sending request for url (https://serpapi.com/account.json?api_key={SERP_KEY}): timed out");
        let out = scrub(&text);
        assert!(!out.contains(SERP_KEY), "{out}");
        assert!(out.contains("https://serpapi.com/account.json?[redacted]"), "{out}");
    }

    #[test]
    fn bearer_and_authorization_are_scrubbed() {
        let text = format!("Authorization: Bearer {FC_KEY}");
        let out = scrub(&text);
        assert!(!out.contains(FC_KEY), "{out}");
        assert!(!out.contains("Authorization"), "{out}");
    }

    #[test]
    fn key_value_pairs_are_scrubbed() {
        for text in [
            format!("api_key={SERP_KEY}"),
            format!("{{\"api_key\": \"{SERP_KEY}\"}}"),
            "token=short".to_owned(),
        ] {
            let out = scrub(&text);
            assert!(!out.contains(SERP_KEY) && !out.contains("short"), "{out}");
        }
    }

    #[test]
    fn bare_key_shaped_tokens_are_scrubbed() {
        let out = scrub(&format!("saw {FC_KEY} and {SERP_KEY} and elk_live_abcdefgh1234"));
        assert!(!out.contains(FC_KEY));
        assert!(!out.contains(SERP_KEY));
        assert!(!out.contains("elk_live_abcdefgh1234"));
    }

    #[test]
    fn keys_after_a_slash_are_scrubbed() {
        for text in [
            format!("https://elicit.com/api/v2/{SERP_KEY}"),
            format!("path/{SERP_KEY}"),
            format!("x/{FC_KEY}"),
        ] {
            let out = scrub(&text);
            assert!(!out.contains(SERP_KEY) && !out.contains(FC_KEY), "{out}");
        }
        // A file path made of short segments is not mistaken for a key.
        let path = "/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0";
        assert_eq!(scrub(path), path);
    }

    #[test]
    fn auth_scheme_does_not_end_redaction() {
        for text in ["Authorization: Basic dXNlcjpwYXNz", "Proxy-Authorization: Digest abc123"] {
            let out = scrub(text);
            assert!(!out.contains("dXNlcjpwYXNz") && !out.contains("abc123"), "{out}");
        }
    }

    #[test]
    fn truncation_cannot_leave_a_key_fragment() {
        // The key starts 20 characters before the cut, so truncating first
        // would leave a 20-character fragment that no rule recognises.
        let text = format!("{} {SERP_KEY}", "a".repeat(179));
        let out = vendor_text(&text, 200);
        assert!(!out.contains(&SERP_KEY[..20]), "{out}");
    }

    #[test]
    fn ordinary_text_survives() {
        let text = "Could not find credit usage information";
        assert_eq!(scrub(text), text);
    }

    #[test]
    fn scrub_is_idempotent_on_a_scrubbed_url() {
        // Found by the `redact` fuzz target: the placeholder's closing bracket
        // is also a URL terminator, so the second pass used to append a ']'.
        let once = scrub("see https://api.example.com/v1/usage?key=abc for details");
        assert_eq!(once, "see https://api.example.com/v1/usage?[redacted] for details");
        assert_eq!(scrub(&once), once);
        let bare = scrub("https://h/p?q");
        assert_eq!(scrub(&bare), bare);
    }

    #[test]
    fn nested_url_is_scrubbed_on_its_own() {
        // Found by the `redact` fuzz target: the inner URL used to ride along
        // inside the outer one's path, keeping its userinfo and query.
        let once = scrub("bearer http://u@a/x?r=http://p:w@b/y?k=v");
        assert!(!once.contains("u@") && !once.contains("p:w@") && !once.contains("k=v"), "{once}");
        assert_eq!(once, "[redacted] [redacted]://a/x?[redacted]http://b/y?[redacted]");
        assert_eq!(scrub(&once), once);
    }

    #[test]
    fn scrub_is_idempotent() {
        let once = scrub(&format!("api_key={SERP_KEY}"));
        assert_eq!(scrub(&once), once);
    }

    #[test]
    fn vendor_text_strips_controls_and_truncates() {
        let out = vendor_text("bad\u{1b}[31m\nthing\t\there", 100);
        assert_eq!(out, "bad [31m thing here");
        let long = "x".repeat(500);
        assert_eq!(vendor_text(&long, 10).chars().count(), 11);
    }

    #[test]
    fn log_line_with_fake_request_does_not_contain_key() {
        let capture = CaptureWriter::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(RedactingMakeWriter::new(capture.clone()))
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let url = format!("https://serpapi.com/account.json?api_key={SERP_KEY}");
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(url = %url, "request failed");
            tracing::debug!("Authorization: Bearer {FC_KEY}");
            tracing::error!(api_key = SERP_KEY, "structured field");
        });
        let out = capture.contents();
        assert!(out.contains("request failed"), "{out}");
        assert!(!out.contains(SERP_KEY), "{out}");
        assert!(!out.contains(FC_KEY), "{out}");
        assert!(!out.contains("api_key"), "{out}");
        assert!(!out.contains("Authorization"), "{out}");
    }

    #[test]
    fn compound_marker_names_are_scrubbed() {
        for text in [
            "app_api_key=ab12cd",
            "xi-api-key: ab12cd",
            "x-key: ab12cd",
            "x-subscription-token: ab12cd",
            "client_secret=ab12cd",
            "{\"refresh_token\": \"ab12cd\"}",
            "accessToken: ab12cd",
            "Invalid API key: ab12cd",
            "?key=ab12cd",
        ] {
            let out = scrub(text);
            assert!(!out.contains("ab12cd"), "{text} -> {out}");
            assert_eq!(scrub(&out), out);
        }
        // Prose about keys is left readable.
        for text in ["Create a key in the console.", "The key is not on this plan", "max_tokens reached"] {
            assert_eq!(scrub(text), text);
        }
    }

    #[test]
    fn percent_encoding_does_not_hide_a_marker() {
        for text in [
            "api%5Fkey%3Dab12cd",
            "api%255Fkey%253Dab12cd",
            "to=https%3A%2F%2Fu%3Aab12cd%40h%2Fp",
        ] {
            let out = scrub(text);
            assert!(!out.contains("ab12cd"), "{text} -> {out}");
            assert_eq!(scrub(&out), out);
        }
        assert_eq!(scrub("50% of 100%"), "50% of 100%");
    }

    #[test]
    fn a_value_on_the_line_after_its_marker_is_scrubbed() {
        let out = scrub("{\"token\":\n  \"ab12cd\"}");
        assert!(!out.contains("ab12cd"), "{out}");
        // Without a separator, a newline still ends the pair.
        assert_eq!(scrub("no token\nnext line"), "no [redacted]\nnext line");
    }

    #[test]
    fn vendor_text_drops_invisible_and_direction_changing_characters() {
        let out = vendor_text("pay\u{202e}load\u{200b} a\u{feff}b\u{2066}c", 100);
        assert_eq!(out, "payload abc");
    }

    #[test]
    fn scrubbing_a_large_hostile_body_stays_fast() {
        for unit in ["http://a ", "http://", "%25", "key=", "a/"] {
            let text = unit.repeat(64 * 1024 / unit.len());
            let started = std::time::Instant::now();
            let _ = scrub(&text);
            let took = started.elapsed();
            assert!(took < std::time::Duration::from_secs(2), "{unit:?} took {took:?}");
        }
    }

    #[test]
    fn the_key_itself_is_removed_in_every_form() {
        let key = |k: &str| SecretString::from(k.to_owned());
        let k = key("my+plain/word=key");
        for text in [
            "bad key my+plain/word=key.",
            "bad key MY+PLAIN/WORD=KEY.",
            "bad key my%2Bplain%2Fword%3Dkey.",
            "bad key bXkrcGxhaW4vd29yZD1rZXk=.",
            "bad key plain/word...",
        ] {
            let out = without_key(text, &k);
            assert!(out.starts_with("bad key [redacted]"), "{text} -> {out}");
            assert!(!out.to_ascii_lowercase().contains("plain"), "{text} -> {out}");
        }
        // A short piece is not proof of anything and stays.
        assert_eq!(without_key("a plain word", &k), "a plain word");
        // Either half of a login:password pair is a secret on its own.
        let pair = key("me@example.com:hunter2");
        assert_eq!(without_key("user me@example.com, hunter2", &pair), "user [redacted], [redacted]");
        // Shorter than the shared run, and text that is not ASCII.
        assert_eq!(without_key("key abcd é", &key("abcd")), "key [redacted] é");
        assert_eq!(without_key("ключ-пароль!", &key("ключ-пароль")), "[redacted]!");
    }
}
