# Planned work

Recorded here instead of implemented. Anything that adds persistence or a network call is opt-in and off by default. Items keep their number, because other files point to them.

## Release and distribution

3. Code signing. The macOS build is not signed or notarized and the Windows build is not signed, so Gatekeeper and SmartScreen warn and the install scripts clear the quarantine flag and the mark-of-the-web after verifying the checksum. An Apple Developer ID and a Windows code-signing certificate would let the operating systems do that check themselves.
4. Self-updater. Tauri's updater plugin needs a signing key pair, the private key kept offline or in a CI secret and the public key in `tauri.conf.json`. Until then users rerun the install command, which updates the copy they have.
5. System uninstallers and keys. "Remove program" on Windows, dragging the app to the Trash on macOS and `apt remove` leave the keystore entries alone. `install.sh --uninstall` and `install.ps1 -Uninstall` run `mr-usage --forget-keys` first. Tauri's NSIS `NSIS_HOOK_PREUNINSTALL` could run the same command from the system uninstaller. A deb `preRemoveScript` runs as root and cannot reach a user's Secret Service.
6. Repository settings. Description, homepage and topics are set from `.github/repository-metadata.yml`. The social preview image (`docs/assets/social-preview.png`) and private vulnerability reporting are still set by hand: GitHub has no API for the preview image, and the other needs administration rights that a workflow token does not have. GitHub Pages needs one click (Settings, Pages, Source: GitHub Actions). After that `.github/workflows/pages.yml` publishes it on every change to `docs/`.

## Dependencies

16. GTK3 advisories. `RUSTSEC-2024-0370` (proc-macro-error unmaintained) and `RUSTSEC-2024-0429` (glib `VariantStrIter` unsound) come from gtk-rs 0.18 through Tauri 2's Linux webview and are ignored in `deny.toml` and `.cargo/audit.toml` with reasons. Remove the ignores when Tauri moves to GTK4 or gtk-rs publishes fixes.
17. zbus 5 advisories. `RUSTSEC-2026-0370`, `RUSTSEC-2026-0371` and `RUSTSEC-2026-0372` (zvariant, zbus_names and zvariant_derive unmaintained, folded into zbus 6.0.0 on 2026-10-16) come from keyring 4.2.0's Linux Secret Service store, which builds on secret-service 5 and zbus 5. They are ignored in `deny.toml` and `.cargo/audit.toml` with reasons. Remove the ignores and bump keyring when secret-service and zbus-secret-service-keyring-store publish releases on zbus 6.
    - chrono. `RUSTSEC-2026-0543` (unmaintained, dated 2026-09-14, no patched version) matches a `chrono` entry that Cargo.lock keeps as an optional dependency of serde_with (tauri-utils, then serde_with). `cargo tree -i chrono --target all` finds no path to it, so it is never compiled. Remove the ignore when the lockfile no longer lists it.
18. `target-lexicon` license exception. "Apache-2.0 WITH LLVM-exception" for a build-time-only crate. Watch whether it ever becomes a runtime dependency.
19. cargo-deny-action image. The pinned action builds a Dockerfile that downloads the cargo-deny binary with `curl` and no checksum and runs `apk update` unpinned. Consider `cargo install --locked` as is done for cargo-audit.

## Behaviour

23. Low-balance notification. Done in 1.2 (`src-tauri/src/notify.rs`, `crates/core/src/alerts.rs`), off by default. It uses notify-rust directly and no plugin, so the window got no new permission.
24. Per-provider poll interval. There is one global interval with a per-provider floor.
25. History beyond today. Out of scope by design: history is wiped at midnight.

## Repository practices

28. Scorecard findings that need a second person or time, not code. Code-Review scores the last thirty commits for an approval by someone other than the author, and Branch-Protection's second tier wants at least one required reviewer. With one maintainer, both stay open until a second maintainer joins (requiring an approval today would block every merge). Maintained scores zero for any repository under ninety days old, whatever its activity. CII-Best-Practices needs the project registered at bestpractices.dev. The passing criteria are met by what is already here (licence, SECURITY.md, CI, tests, lints, HTTPS delivery, signed checksums), so registering and answering the questionnaire is the whole task. The Dependabot alert for `RUSTSEC-2024-0429` is the glib unsoundness in item 16 and can be dismissed as tolerable risk with that reason, since Dependabot's own bump cannot resolve.

## Providers considered and not added

29. Checked on 2026-12-23 and not added:
    - Admin, service or organization key needed: Exa, MiniMax, Cartesia, Parallel.
    - xAI was in 1.0 and is out, because it shows a balance only to a Management key, which can also manage a team's keys.
    - Mangools and Elicit were in 1.0 and are out, because hardly anyone was found using their APIs.
    - IBM Quantum was in 1.0 and is out, because its key first has to be exchanged for a token at a second host.
    - OpenAI spend is out for now, because it needs an organization Admin key. OpenAI documents no balance.
    - Anthropic's usage and cost pages say keys scoped to a single workspace do not work for those endpoints.
    - No documented endpoint for what is left or spent: Abacus.AI (other people's tools call an account address on its RouteLLM host, but Abacus.AI's own docs and Python client do not mention it), Wispr Flow, AssemblyAI, Gladia, Hume, Speechify, Resemble AI (a billing call with no described contents), Browser Use (the current v4 API has none).
    - Quantities only, with no money and no limit: Speechmatics, Inworld, Browserbase. Together AI lists spend lines only.
    - Documented in a changelog but in no current reference page: Rev AI's account balance.
    - Response carries billing address and card details: DeepInfra.
    - Documented, but with no example response: World Labs, Hedra, AI/ML API. World Labs is the next one to add.
    - Not checked in full: Zyte, Groq, Replicate, Perplexity, Mistral, Fireworks, Murf, Leonardo, ScraperAPI, Scrapingdog.
