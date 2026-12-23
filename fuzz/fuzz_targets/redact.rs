//! The redaction rules against arbitrary text.
//!
//! Must hold for any input: no panic; `scrub` and `redact_url` are
//! idempotent (a line scrubbed once is unchanged by a second pass, which the
//! log writer relies on because it re-scrubs text vendor_text already
//! handled); `vendor_text` never exceeds its character budget by more than the
//! ellipsis and never passes a control character through; and `without_key`
//! leaves no copy of the key behind, in any letter case.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mr_usage_core::redact::{redact_url, scrub, vendor_text, without_key};

fuzz_target!(|data: &[u8]| {
    let [budget, rest @ ..] = data else { return };
    let Ok(text) = std::str::from_utf8(rest) else { return };
    let once = scrub(text);
    assert_eq!(scrub(&once), once, "scrub is not idempotent");
    let url = redact_url(text);
    assert_eq!(redact_url(&url), url, "redact_url is not idempotent");
    let max = usize::from(*budget);
    let shown = vendor_text(text, max);
    assert!(shown.chars().count() <= max + 1, "vendor_text exceeded its budget");
    assert!(!shown.chars().any(char::is_control), "vendor_text passed a control character through");

    // The first line plays the key. Under four characters nothing is removed,
    // and a key made of the replacement text itself would always be "found".
    let Some((key, text)) = text.split_once('\n') else { return };
    if key.len() < 4 || text.len() > 4096 || key.contains(['[', ']']) || "redacted".contains(&key.to_ascii_lowercase()) {
        return;
    }
    let clean = without_key(text, &key.to_owned().into()).to_ascii_lowercase();
    assert!(!clean.contains(&key.to_ascii_lowercase()), "without_key left the key in place");
});
