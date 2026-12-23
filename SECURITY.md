# Security

Mr. Usage holds API keys that can spend your money, so this page says what it does with them, what it does not do, and how to report a problem.

## Reporting a vulnerability

Please report privately through GitHub: open the repository's Security tab and choose "Report a vulnerability". Do not open a public issue for anything that could expose keys. Include the version, your OS, and the steps to reproduce.

## What the app does and does not do

- Writes keys only to the OS credential store (macOS Keychain, Windows Credential Manager, the Secret Service on Linux), under the service name `mr-usage`. It never writes a key to its own files.
- Takes the key out of anything a vendor sends back before it reaches a card or the log, whatever the vendor calls it.
- Writes no core file when it crashes, and on Windows asks the system to leave the heap, where a key lives while it is in use, out of the crash report. Refuses debuggers on Linux and in macOS release builds.
- Reads a key at the moment it calls the vendor, wraps it in `secrecy::SecretString`, and drops it, which zeroizes it. Keys are never cached in app state and never sent back to the window.
- Makes only the documented usage call of each provider you added a key for (method, host and path, listed in `crates/core/src/requests.rs`), over TLS 1.2 or newer, HTTPS only, with redirects disabled and that list checked before every request. No telemetry. The one other call on the list goes to `api.github.com`, asked for the newest version number when you press "Check for updates" and at no other time. That request carries no key and nothing about you beyond what any web request shows, and downloads nothing. (The install scripts, which run outside the app, read GitHub Releases.)
- Writes one file of its own, `settings.json` (poll interval, notifications, enabled providers, layout, window size and place, theme, whether the tour was seen, and an identifier such as a project id for the few providers that need one). On Linux and macOS only you can read it. On Linux the webview's scratch folder lives in `$XDG_RUNTIME_DIR` (or the temp folder when there is none), is closed to other users and is deleted on exit. On macOS and Windows the system webview keeps its own folder.
- Opens no port. Nothing on your network can talk to the app. It only calls the vendors.
- Treats every vendor reply as hostile. Each documented reply is replayed with every value swapped for something broken or malicious, and the card has to stay readable and free of the key.
- Runs its window under a strict Content Security Policy, with no network access from the page, devtools compiled out of release builds, and exactly twelve commands the page may call.
- Deletes its own keystore entries when asked, all at once from the window or with `mr-usage --forget-keys`, which the install scripts do before uninstalling. At every start it also deletes the key of any provider it no longer supports. `--help` and `--version` are the only other options. An unrecognised argument stops the app with exit status 2 before anything is initialised.
- Asks you on the add screen for a key made just for this app, and names the limited key to make where the vendor offers one that opens the call. [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) lists them.
- Cannot protect keys from someone who can run programs as you. The OS keystore hands keys to processes running under your account.

The full design, including the copies of a key the app cannot zeroize because they live in libraries it does not own, is in [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

## Verifying a download

Every release carries `SHA256SUMS.txt`, a Sigstore signature of that list (`SHA256SUMS.txt.sigstore.json`, made with the release workflow's own OIDC identity, so there is no signing key to leak), and a GitHub build-provenance attestation for each installer. The install scripts check the SHA-256 for you. To check the rest by hand:

```sh
# The signature: the list was produced by this repository's release or sign-release workflow.
cosign verify-blob --bundle SHA256SUMS.txt.sigstore.json \
  --certificate-identity-regexp '^https://github\.com/AlveeeRahman/mr-usage/\.github/workflows/(release|sign-release)\.yml@refs/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  SHA256SUMS.txt
sha256sum -c --ignore-missing SHA256SUMS.txt

# The provenance: this installer was built by the release workflow in this repository.
gh attestation verify Mr.Usage_1.2.0_x64.dmg --repo AlveeeRahman/mr-usage
```

v1.0.0 and v0.1.0 were signed afterwards with the `sign-release` workflow and carry the signature but no provenance.

## Known advisories

`cargo audit` runs with every advisory as an error. The ones it is told to ignore are listed with their reasons in [.cargo/audit.toml](.cargo/audit.toml) and tracked in [docs/FOLLOWUPS.md](docs/FOLLOWUPS.md). At the time of writing two come from the GTK 3 bindings Tauri uses on Linux, three from the zbus 5 crates behind the Linux keyring store, and one from a crate that is listed in the lockfile but never compiled, and none is reachable from this app's code. [osv-scanner.toml](osv-scanner.toml) carries the same list with the same reasons, so the [OpenSSF Scorecard report](https://scorecard.dev/viewer/?uri=github.com/AlveeeRahman/mr-usage) does not count them under Vulnerabilities. Every other finding there stands. Code scanning (CodeQL and Scorecard) and Dependabot alerts are on the repository's [Security tab](https://github.com/AlveeeRahman/mr-usage/security), and Dependabot opens a grouped pull request each Monday for Cargo, npm and Actions updates ([.github/dependabot.yml](.github/dependabot.yml)).

## What is checked on every change

| Gate | Command |
| --- | --- |
| Formatting | `cargo fmt --all -- --check` |
| Lints, every warning an error | `cargo clippy --workspace --all-targets -- -D warnings` (no `unwrap`, `expect`, `panic!` or print macros outside tests) |
| Tests on macOS, Windows and Linux | `cargo test --workspace`, including the log-redaction, settings, allocator leak and command-line tests |
| Minimum Rust version | `cargo +1.90 check -p mr-usage-core --locked --all-targets` |
| Real keystore and leak tests | `cargo test -p mr-usage-core -- --ignored` and `.github/scripts/leak-test-linux.sh` against GNOME Keyring |
| End-to-end | `.github/e2e/run-linux.sh` drives the real app through WebDriver |
| Licenses, bans, advisories | `cargo deny check`, `cargo audit -D warnings`, `npm audit --audit-level=low` |
| Fuzzing | `cargo +nightly fuzz run` on every provider parser and what the window gets from it, the error-body reader, the redaction rules and what a user can type, a minute each under AddressSanitizer |
| Shipped files | `.github/scripts/check-shipped-files.sh`: the built window and the project site carry no source map, credential, developer address, script from another site, or code that runs text |
| Installers | `.github/scripts/smoke-{linux,macos}.sh`, `.github/scripts/smoke-windows.ps1`: install, start, check that no port is open (Linux), stop three ways, uninstall, then `installers/install.sh` or `installers/install.ps1` against the same packages. `.github/scripts/test-install-sh.sh` covers the refusals: a changed file, a wrong file, a broken-off download, a failed copy |
| Repository practices | [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/AlveeeRahman/mr-usage) on every push to `main` and weekly. CodeQL on every push and pull request |

GitHub Actions are pinned to commit SHAs and lockfiles are committed. `main` takes only pull requests whose CI and installer checks passed. Force pushes and deletion are blocked by a repository ruleset.
