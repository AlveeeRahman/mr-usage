//! What a user types or a settings file holds, against arbitrary text.
//!
//! Must hold for any input: no panic; a provider's extra setting never sends a
//! request anywhere but that provider's own hosts; and whatever a settings file
//! says, the values that come out of it are inside the app's own limits.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mr_usage_core::fuzz;
use mr_usage_core::settings::{MAX_POLL_SECS, MIN_POLL_SECS, Settings};

fuzz_target!(|data: &[u8]| {
    let [selector, rest @ ..] = data else { return };
    if let Ok(text) = std::str::from_utf8(rest) {
        fuzz::check_config(*selector, text);
        // Most random text is refused at the first check. This reaches further.
        fuzz::check_config(0, &format!("https://{text}/providers/Microsoft.Quantum/workspaces/w"));
    }
    if let Ok(settings) = serde_json::from_slice::<Settings>(rest) {
        let clean = settings.sanitized(&["firecrawl", "deepgram"]);
        assert!((MIN_POLL_SECS..=MAX_POLL_SECS).contains(&clean.poll_interval_secs));
        assert!(clean.enabled.len() <= 2 && clean.provider_config.len() <= 2);
    }
});
