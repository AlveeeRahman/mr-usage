# Development

For people changing the code. Users only need the [README](../README.md).

## Build

You need Rust stable (1.90 or newer), Node.js 20.19 or newer, and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/) for your OS. On Debian or Ubuntu: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev`.

```sh
git clone https://github.com/AlveeeRahman/mr-usage.git
cd mr-usage
cargo install tauri-cli --version 2.12.3 --locked   # once
cargo tauri dev                                     # installs npm packages and starts the Vite dev server for you
cargo tauri build                                   # installers land in target/release/bundle/
```

`npm run tauri dev` does the same with the CLI pinned in `package-lock.json`.

## Layout

```
crates/core/       providers, keystore, redaction, HTTP, poller, midnight wipe, settings. Plain cargo, no Tauri.
src-tauri/         the Tauri shell: command line, commands, capabilities, CSP, window, signal handling
frontend/          the window: index.html, TypeScript with no framework, the Vite and TypeScript configs
installers/        install.sh for macOS and Linux, install.ps1 for Windows. Each is also the uninstaller
docs/              threat model, sources, follow-ups, the GitHub Pages site (one page per provider is generated)
.github/           workflows, the installer smoke tests, the end-to-end test, the leak test, build helpers
```

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings   # no unwrap, expect, panic! or print macros outside tests
cargo test --workspace                                   # unit tests, redaction, settings, allocator leak scan, source audit, the binary's command line
cargo +1.90 check -p mr-usage-core --locked --all-targets # the declared minimum Rust version, for the crate that does not need Tauri's system packages
cargo deny check && cargo audit -D warnings
npm run typecheck && npm audit --audit-level=low
```

Fuzzing, with nightly Rust and [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) (`cargo install cargo-fuzz`). The targets live in `fuzz/fuzz_targets/` and are built from the core crate's `fuzzing` feature, which the app never enables. CI runs each one for a minute on every push. Locally a run keeps going until you stop it or it finds a crash, which it writes to `fuzz/artifacts/`:

```sh
python3 .github/scripts/seed-fuzz.py       # start from the documented replies
cargo +nightly fuzz list
cargo +nightly fuzz run provider_parse     # every provider parser, and what the window gets from it
cargo +nightly fuzz run redact             # scrubbing is idempotent and never exceeds its budget
cargo +nightly fuzz run error_message      # the shared error-body reader
cargo +nightly fuzz run user_input         # typed settings never send a key elsewhere
```

Linux only, with an unlocked Secret Service running:

```sh
cargo test -p mr-usage-core -- --ignored --test-threads=1   # real keystore round trip and leak scan
bash .github/scripts/leak-test-linux.sh                     # core-dump leak test (needs gdb)
bash .github/e2e/run-linux.sh                               # drives the real app through WebDriver
```

Installer tests, which build the real packages and then install, start, stop (three ways) and uninstall them:

```sh
bash .github/scripts/smoke-linux.sh deb target/release/bundle/deb/*.deb
bash .github/scripts/smoke-macos.sh target/release/bundle/dmg/*.dmg
pwsh .github/scripts/smoke-windows.ps1 -Kind nsis -Installer <setup.exe>
```

Update tests, which install the published 1.0, use it, put the new build over it while it is open, and check that the settings, the window's place and a saved key are still there and that one copy is left. They need a build newer than 1.0:

```sh
bash .github/scripts/update-linux.sh deb target/release/bundle/deb/*.deb
bash .github/scripts/update-macos.sh target/release/bundle/dmg/*.dmg
pwsh .github/scripts/update-windows.ps1
```

To try the macOS build by hand before a release, open the newest `install-smoke` run on `main` on GitHub and download `mr-usage-mac-apple-silicon` from the bottom of its page (you have to be signed in, and it is kept for two weeks). Then `sh installers/install.sh --from <the unpacked folder>`.

What an update relies on, so none of it may change: the product name `Mr. Usage`, the identifier `io.github.alveeerahman.mr-usage`, the program name `mr-usage`, and a version that goes up. Tauri derives the Windows installers' ids from the product name.

The same jobs run the user-facing installer against the fresh packages (`installers/install.sh --from <dir>`, `installers/install.ps1 -From <dir>`) and then uninstall with it, so the path a user takes is the path that is tested.

All of this runs on every push through the workflows in `.github/workflows/`. A tag `v*` builds the installers for all platforms, uploads them as a draft release with `SHA256SUMS.txt`, and the install scripts read that list.

## Command line

The binary answers `--help`, `--version` and `--forget-keys` before it initialises logging, hardening or the webview, and refuses anything else with exit status 2 and a usage line on stderr. The grammar lives in `src-tauri/src/cli.rs`. `src-tauri/tests/cli.rs` runs the built binary and checks streams and exit status for every path that does not open a window. `--forget-keys` is kept out of that test on purpose: on a developer's machine it would delete real keys. The install scripts and the release workflow exercise it.

## Adding a provider

1. Find the vendor's documented usage endpoint. If there is none, stop: the app does not scrape dashboards or call private APIs. Record the URL, method, auth scheme, response fields and whether the vendor says the call is free in `docs/SOURCES.md`, with the date.
2. Copy the vendor's documented example responses, verbatim, into `crates/core/tests/fixtures/` and list them in the README there.
3. Add `crates/core/src/providers/<name>.rs` implementing `Provider`. `firecrawl.rs` is the plain Bearer case, `serpapi.rs` the query-parameter case, `runway.rs` the extra-header case. `Auth::Header` covers vendors with their own key header or scheme, and `Http::post_json` sends a fixed JSON body for GraphQL vendors. Start a reading with `Snapshot::at(now)` and fill in what the vendor gives: `remaining` and `limit` make a quota card, `remaining` alone a balance card, `spent` with no `remaining` a spend card. `spend_per_hour` lets the card show hours left. `unit` overrides the provider's unit when the vendor reports a currency per account. Give the provider a `category()`, and a `config_field()` if it needs one non-secret identifier besides the key (a project id, a team id): `fetch` then receives the user's value as `config`, and `endpoint()` shows a template with `<…>` in the add form. Deserialize only the numbers you need, and leave out anything the vendor echoes back (names, emails, key labels). If the response carries identifiers, add the struct to `providers_do_not_deserialize_echoed_identity_fields` in `crates/core/tests/source_audit.rs`.
4. Add it to `registry()` in `providers/mod.rs` and to the id list in that file's test. The window picks it up on its own, in the category's group of the All APIs view.
5. Add a row to `crates/core/src/requests.rs` with the method, host and path, or every request is refused. If the vendor has a key that can only read usage, name it in `note()` and answer a missing permission with the same advice. Add the host to `.github/repository-metadata.yml`, a row to the README table, and an entry in `.github/scripts/render-provider-pages.py` for its page on the site.
6. If the key has a documented prefix, add it to `KEY_PREFIXES` in `crates/core/src/redact.rs` with its source.

To remove a provider that a release already had, also add its id and name to `RETIRED` in `providers/mod.rs`. The app then deletes a saved key at the next start, and unknown ids drop out of the settings file on their own.

## Release

Tags, headings and release titles carry one decimal place (`v1.2`). Cargo, npm and Tauri insist on three parts, so `Cargo.toml`, `package.json`, `package-lock.json` and `src-tauri/tauri.conf.json` say `1.2.0`. `bash .github/scripts/set-version.sh 1.2` writes all four, and `bash .github/scripts/check-release.sh v1.2` tells you whether they agree.

Add a `## [1.2] - YYYY-MM-DD` section to `CHANGELOG.md`, moving the entries from "Unreleased" under it. The workflow copies that section into the release notes. Merge both, wait for the checks on `main`, then:

```sh
git tag v1.2 && git push origin v1.2
```

Before it builds anything the release workflow checks that the tag matches the version in every file, that the commit is on `main`, that every CI and installer check passed on that very commit, and that no new advisory applies. It then builds macOS (Apple silicon and Intel), Windows and Linux with no write access and no caches, uploads everything to a draft release, adds `SHA256SUMS.txt` with a Sigstore signature of it and a build-provenance attestation for every installer, and then installs that draft on a fresh runner of each OS through `installers/install.sh --version v1.2` and `installers/install.ps1 -Version v1.2`, and uninstalls it again. Review the draft on GitHub and publish it. The install scripts fetch the latest published release, so a draft is invisible to users until you publish.

The tag can also be given to the workflow by hand (Actions, release, Run workflow, fill in `tag`), for a machine that cannot push tags. The draft is the same, and GitHub creates the git tag when it is published. Tick `publish` on that form and the workflow publishes the draft itself, but only after the installers were built, checksummed and test-installed on a fresh runner of each OS. A stale draft for the same tag is removed first, and a tag that is already published stops the run. Tick `replace` as well, and only to repair a broken release, to remove the published release and its git tag and rebuild them from the commit the workflow runs on. The draft is created once, in the `prepare` job, and filled by the `checksums` job from what the four builders hand over.

`main` is protected by a repository ruleset: changes arrive through pull requests, the CI and installer checks must pass on the pull request's head, and force pushes and deletion are refused. Create a branch, push it, open a pull request, and merge when the checks are green.

Do not push a change to any file under `.github/workflows/` to `main` while a release build is running. GitHub refuses to let the workflow token create a release whose target commit is behind a workflow change on the default branch (it answers "Resource not accessible by integration" at the "Creating one" step), so every builder fails after a full build. Re-run the workflow once `main` is quiet.

### Delivery rehearsal

Run the same workflow by hand (Actions → release → Run workflow, or `gh workflow run release.yml --ref main`). It builds a throwaway draft named `v0.0.0-ci.<run number>`, runs the checksum and install jobs against it, and deletes the draft and the built files at the end. No release is published and no git tag is created. The provenance and signing steps are skipped, because both write to a public log that cannot be edited, so they first run on the real draft, before anyone publishes it. The run's page and its log are public like every other run, and a signed-in GitHub user can fetch the built files from it until the last job removes them. Use it after changing the bundler config, the install scripts or the release workflow itself. It costs four build runners, two of them macOS.

The scripts find a draft through `GH_TOKEN`: `install.sh` then downloads with `gh`, and `install.ps1` reads the API asset URLs. Users never set that variable and take the public download path.
