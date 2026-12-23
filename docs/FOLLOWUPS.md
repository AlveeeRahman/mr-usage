# Known gaps and planned work

Recorded here instead of implemented. Anything that adds persistence or a network call is opt-in and off by default. Numbers are kept when an item is done, so a missing number is finished work.

## Needs a live account

1. Live verification. Every provider is verified against vendor documentation, and each 1.0.0 provider's section in `docs/SOURCES.md` lists what its docs leave unverified (Brave's headers on a rejected request, Semrush over https, the Keywords Everywhere host, DataForSEO's limits table, the exact bad-key codes of Majestic and Serpstat). Firecrawl and SerpApi have been run with real keys (2026-10-17). Do the same for the rest and record the date and the fields seen.
2. Cost of the usage call. Firecrawl's is confirmed free on the hosted service (credits unchanged across polls on a live account). SerpApi, Context7 and Hunter document their call as free. Tavily, OpenRouter, Apify and Runway do not say, so poll twice with no other usage and compare.

## Release and distribution

3. Code signing. The macOS build is not signed or notarized and the Windows build is not signed, so Gatekeeper and SmartScreen warn and the install scripts clear the quarantine flag and the mark-of-the-web after verifying the checksum. An Apple Developer ID and a Windows code-signing certificate would let the operating systems do that check themselves.
4. Self-updater. Tauri's updater plugin needs a signing key pair, the private key kept offline or in a CI secret and the public key in `tauri.conf.json`. Until then users rerun the install command, which updates the copy they have.
5. System uninstallers and keys. "Remove program" on Windows, dragging the app to the Trash on macOS and `apt remove` leave the keystore entries alone. `install.sh --uninstall` and `install.ps1 -Uninstall` run `mr-usage --forget-keys` first. Tauri's NSIS `NSIS_HOOK_PREUNINSTALL` could run the same command from the system uninstaller. A deb `preRemoveScript` runs as root and cannot reach a user's Secret Service.
6. Repository settings. Description, homepage and topics are set from `.github/repository-metadata.yml`. The social preview image (`docs/assets/social-preview.png`) and private vulnerability reporting are still set by hand: GitHub has no API for the preview image, and the other needs administration rights that a workflow token does not have. GitHub Pages needs one click (Settings, Pages, Source: GitHub Actions); after that `.github/workflows/pages.yml` publishes it on every change to `docs/`.

## Security hardening

7. Tauri isolation pattern. IPC can be routed through a sandboxed isolation iframe that validates every message. With twelve commands and a strict CSP the gain is small. Looked at again for 1.1 and left out.
8. The copy of a key that Tauri makes while it decodes `save_key` (`docs/THREAT_MODEL.md`, "Known residual risks"). A raw-bytes command body does not help here: the page has no network access at all (`connect-src 'none'`), so Tauri uses its `postMessage` path, which carries JSON whatever the command takes. The fix has to come from Tauri.
9. The copy of a key that reqwest keeps inside the request address, for the vendors that accept a key no other way. Fixable only upstream or by moving to a lower-level client.
12. Webview data on Windows and macOS. The system webview keeps a working folder of its own there. It holds no app data. Point it at a per-launch folder on Windows, as on Linux, and measure what macOS leaves.

## Dependencies

16. GTK3 advisories. `RUSTSEC-2024-0370` (proc-macro-error unmaintained) and `RUSTSEC-2024-0429` (glib `VariantStrIter` unsound) come from gtk-rs 0.18 through Tauri 2's Linux webview and are ignored in `deny.toml` and `.cargo/audit.toml` with reasons. Remove the ignores when Tauri moves to GTK4 or gtk-rs publishes fixes.
17. zbus 5 advisories. `RUSTSEC-2026-0370`, `RUSTSEC-2026-0371` and `RUSTSEC-2026-0372` (zvariant, zbus_names and zvariant_derive unmaintained, folded into zbus 6.0.0 on 2026-10-16) come from keyring 4.2.0's Linux Secret Service store, which builds on secret-service 5 and zbus 5. They are ignored in `deny.toml` and `.cargo/audit.toml` with reasons. Remove the ignores and bump keyring when secret-service and zbus-secret-service-keyring-store publish releases on zbus 6.
    - chrono. `RUSTSEC-2026-0543` (unmaintained, dated 2026-09-14, no patched version) matches a `chrono` entry that Cargo.lock keeps as an optional dependency of serde_with (tauri-utils, then serde_with). `cargo tree -i chrono --target all` finds no path to it, so it is never compiled. Remove the ignore when the lockfile no longer lists it.
18. `target-lexicon` license exception. "Apache-2.0 WITH LLVM-exception" for a build-time-only crate. Watch whether it ever becomes a runtime dependency.
19. cargo-deny-action image. The pinned action builds a Dockerfile that downloads the cargo-deny binary with `curl` and no checksum and runs `apk update` unpinned. Consider `cargo install --locked` as is done for cargo-audit.

## Behaviour

20. History cap. `HISTORY_CAP` is 288 samples, one day at 5-minute polling. At the 1-minute interval the sparkline covers under five hours. Size the buffer from the interval or change the wording.
21. Money formatting. OpenRouter and Apify show dollars (`Unit::Usd`, whole cents inside the app). Check the card layout with a six-figure cent value.
22. Context7 on pay-as-you-go. `includedInPlan` is 0, so the card shows "No remaining count on this plan" with the month's request count and extra cost in the facts list.
23. Low-balance notification. Done in 1.2 (`src-tauri/src/notify.rs`, `crates/core/src/alerts.rs`), off by default. It uses notify-rust directly and no plugin, so the window got no new permission.
24. Per-provider poll interval. There is one global interval with a per-provider floor.
25. History beyond today. Out of scope by design: history is wiped at midnight.

## Tests

26. Smoke-test blind spots. In `smoke-linux.sh` the AppImage "uninstall" check deletes the file and then checks that it is gone, `helpers()` counts every WebKit process on the machine, and the "wrote nothing" check looks at `$HOME` only.

## Repository practices

28. Scorecard findings that need a second person or time, not code. Code-Review scores the last thirty commits for an approval by someone other than the author, and Branch-Protection's second tier wants at least one required reviewer; with one maintainer, both stay open until a second maintainer joins (requiring an approval today would block every merge). Maintained scores zero for any repository under ninety days old, whatever its activity. CII-Best-Practices needs the project registered at bestpractices.dev; the passing criteria are met by what is already here (licence, SECURITY.md, CI, tests, lints, HTTPS delivery, signed checksums), so registering and answering the questionnaire is the whole task. The Dependabot alert for `RUSTSEC-2024-0429` is the glib unsoundness in item 16 and can be dismissed as tolerable risk with that reason, since Dependabot's own bump cannot resolve.

## Providers considered and not added

29. Checked on 2026-12-23 and not added:
    - Admin, service or organization key needed: Exa, MiniMax, Cartesia, Parallel.
    - xAI was in 1.0 and is out, because it shows a balance only to a Management key, which can also manage a team's keys.
    - Mangools and Elicit were in 1.0 and are out, because hardly anyone was found using their APIs.
    - OpenAI spend is out for now, because it needs an organization Admin key. OpenAI documents no balance.
    - Anthropic's usage and cost pages say keys scoped to a single workspace do not work for those endpoints.
    - No documented endpoint for what is left or spent: Abacus.AI (other people's tools call an account address on its RouteLLM host, but Abacus.AI's own docs and Python client do not mention it), Wispr Flow, AssemblyAI, Gladia, Hume, Speechify, Resemble AI (a billing call with no described contents), Browser Use (the current v4 API has none).
    - Quantities only, with no money and no limit: Speechmatics, Inworld, Browserbase. Together AI lists spend lines only.
    - Documented in a changelog but in no current reference page: Rev AI's account balance.
    - Response carries billing address and card details: DeepInfra.
    - Documented, but with no example response: World Labs, Hedra, AI/ML API. World Labs is the next one to add.
    - Not checked in full: Zyte, Groq, Replicate, Perplexity, Mistral, Fireworks, Murf, Leonardo, ScraperAPI, Scrapingdog.

30. Venice AI's reply also lists every model's limits. If the list outgrows the largest reply the app accepts, the card will say that the response is too large. Check it with a live key.
