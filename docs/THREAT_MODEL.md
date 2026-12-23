# Threat model

Last reviewed 2026-12-23. Update this file in the same commit as any change that moves a trust boundary.

## What the app protects

1. API keys for the 61 providers in the registry. A leaked key lets someone spend the user's credits. Some keys can do more. "Keys that can do more than read" below names the providers whose full key reaches furthest. An OpenSEO key can do more: whatever the user can do in OpenSEO through its MCP server. The app sends it to one fixed call. That call reads the balance and, on a new hosted account's first call, also sets up its billing record. It uses no credits.
2. Account details the vendors echo back. SerpApi's account call returns the key and the account email in its response body. Hunter's returns the owner's name and email. OpenRouter's returns the first and last characters of the key as a label, plus user and workspace identifiers. OpenSEO's returns the account email, NanoGPT's a wallet address and Fish Audio's an account id. Brevo's returns the owner's name, email, street address and mail relay login. The parsers leave these fields out of their structs, and `crates/core/tests/source_audit.rs` fails the build if a struct names one of them.
3. Usage numbers. They are low value, but no record of them should outlive the day.

## Trust boundaries

| Component | Trusted to hold secrets? | Why |
| --- | --- | --- |
| The logged-in OS user account | Yes | If an attacker runs code as this user, the OS keystore will hand them the keys. The app cannot prevent that. |
| OS credential store (Keychain, Credential Manager, Secret Service) | Yes | This is where keys live at rest. It is the only place they are written. |
| The app's Rust process memory | Briefly | A key is read from the store at fetch time, wrapped in `secrecy::SecretString`, used for one request and dropped (zeroized). It is never cached in app state. |
| The app's logs | No | Every log line passes through `redact.rs` before it reaches stderr. The default level is `warn`. |
| Crash dumps | No | On Linux and macOS the core-file limit is zero from startup. Linux also marks the process non-dumpable, macOS release builds refuse debuggers, and Windows is told to leave the heap out of its crash reports. |
| The settings file | No | Holds the poll interval, the enabled providers, the layout, the theme, the window position and the non-secret identifiers a few providers need (a project or team id, a workspace address). On Linux and macOS only its owner can read it. A test fails the build if a secret-like field name ever appears in it. |
| The webview (HTML/JS) | No | It sees a key once, in the input field, at paste time. It never gets a key back from Rust. It cannot make network requests (`connect-src 'none'`. Tauri's IPC falls back from its custom-protocol `fetch` to `postMessage`, which CSP does not govern) and can only call the commands listed in `src-tauri/capabilities/main.json`. |
| The network | No | TLS 1.2 or newer through rustls with the ring provider. Redirects are disabled. Every request is checked against `crates/core/src/requests.rs`, one list of the method, host and path each provider may use. The update check has its own row, a single GitHub address that no provider shares, carries no key and runs only when the user presses the button. |
| Vendor responses | No | Bodies are capped at 64 KiB, parsed into structs that leave out echoed secrets, and the raw buffer is zeroized. Every text a vendor sends, in an error or in a card's details, is stripped of control and invisible characters, truncated, scrubbed and shown with `textContent`, never as HTML. Before it leaves the poller, the key that fetched it is taken out of it, in any form the vendor may have echoed. |

## Attacks considered

| Attack | Control | Residual risk |
| --- | --- | --- |
| Key leaks into a log line or error message | `redact.rs` strips URL query strings, values that follow a word such as `api_key`, `x-api-key` or `client_secret`, bearer tokens and long key-shaped tokens from every log line, percent-encoded or not. The poller, which still holds the key when a reply comes in, removes that exact key from everything it passes on. Transport errors are built from `reqwest::Error::without_url()`. Tests log a fake SerpApi request, and have a vendor echo a key no rule would recognise, and assert that the key is absent. | A new log call outside the poller. Code review and the source audit test cover this. |
| Key leaks into a panic message | No `unwrap`, `expect` or `panic!` outside tests (Clippy denies them). The panic hook prints only a scrubbed message and the source location. | Panics inside dependencies can still carry their own payloads. They pass through the same hook. |
| Key leaks into freed heap memory | `SecretString` zeroizes on drop. Intermediate buffers (`Bearer ...` header text, response bodies) are `Zeroizing`. Body buffers are allocated once at full size, so they never reallocate and leave old copies behind. `tests/leak.rs` installs a scanning allocator and fails if secret bytes are found in any freed block. | Copies made inside reqwest/hyper (header `Bytes`, the request `Url` for SerpApi, socket buffers), inside serde_json while Tauri decodes the IPC call, and inside the platform credential-store client. See "Known residual risks". |
| Key leaks to disk | The app writes no key, email or usage number to its own files. There is no cache, database or history file. The webview runs in incognito mode. On Linux, where WebKitGTK still creates `hsts-storage.sqlite` and salt files in its data directory even in incognito mode (observed 2026-10-16), that directory is a per-launch folder in `$XDG_RUNTIME_DIR`, or in the temp folder when there is none, that only the user can open, deleted on exit. The installer smoke tests fail if the app leaves any file other than `settings.json`. | The OS may page process memory to swap. Use encrypted swap if that matters to you. On Windows, WebView2 keeps a working folder in `%LOCALAPPDATA%\<identifier>` (browser-engine state, no app data). |
| Hostile webview content (XSS) | Strict CSP: no inline scripts, no remote origins, `object-src 'none'`. `withGlobalTauri` is false. Prototype freezing is on. All vendor text goes into `textContent`. Devtools are compiled out of release builds. A navigation guard refuses any page outside the app's own origin, so a remote page can never run with the app's IPC (checked end to end). | A 0-day in the system webview. |
| Unclean shutdown leaves state behind | SIGTERM, SIGINT and window close all go through Tauri's exit path: history wiped, webview folder deleted, exit code 0. In AppImage extract-and-run mode the runtime stays as the parent and forwards no signals, so the app sets `PR_SET_PDEATHSIG` and follows the runtime out. Installer smoke tests check exit codes, leftover helper processes and leftover files on Linux, macOS and Windows. | `SIGKILL` and power loss skip the exit path. The Linux webview folder then sits in `$XDG_RUNTIME_DIR` until the next launch sweeps it or the session ends. |
| Frontend calls a command it should not | `tauri-build`'s `AppManifest::commands` restricts the app's command set. The capability file grants each command by name, plus event listening. No HTTP, shell, filesystem or opener plugin is linked. The single-instance plugin has no commands: it only lets a second start bring the open window forward, and the app ignores what that start was given. | None known. |
| Network attacker (MITM) | rustls with the platform verifier, TLS 1.2 minimum, `https_only`, redirects off, request list. | A CA the user's OS trusts that issues a fraudulent certificate. The app trusts the OS trust store, as the OS does. |
| Redirect or DNS trick sends the key to another host | Redirects are disabled. The method, host and path are checked against the provider's rows in `requests.rs` before the request is built. | DNS hijack to an attacker host that also holds a valid certificate for the vendor's name. This collapses into the CA case above. |
| A false answer to the update check | Only the version number is read from GitHub's answer, and anything that is not a plain version is refused. The app downloads and opens nothing, and shows a fixed address. | Someone who controls the release page can announce a version. The installer checks still apply to what is downloaded. |
| Malicious dependency | Exact version pins, committed lockfiles, `cargo-deny` (licenses, duplicate crypto crates, advisories), `cargo-audit`, `npm audit`, npm install scripts disabled through `.npmrc`, GitHub Actions pinned to commit SHAs. The release builders, which compile all of it, hold no write token and restore no cache, and the release starts only if no new advisory applies. | A compromised release of a pinned crate published before an advisory exists. |
| Tampered release binary | SHA-256 sums are published next to each release artifact, with a Sigstore signature of the list and a build-provenance attestation for each installer. The install scripts use HTTPS only and refuse a file that is not on the list under its own kind. A release is built only from a commit on `main` whose checks all passed. | The macOS build is unsigned, so Gatekeeper cannot vouch for it. Build from source if you need assurance. |
| A bug, or a vendor reply that tries to steer the app, turns a usage check into another call, such as sending mail | `net::Http` refuses a method, host or path that `requests.rs` does not list for that provider. A client that was not given a provider can send nothing. Tests pin the rows of the four providers added last and fail if their mail, translation or report calls get through, and `source_audit.rs` fails the build if any code outside `net.rs` opens a connection or any code starts another program. | The list does not cover query strings or POST bodies. For RunPod, Moz, Serpstat, OpenSEO and Majestic, those say which operation is meant. They are constants in the provider modules, apart from dates and the key. |

## Keys that can do more than read

A stolen key can do whatever its vendor allows, whatever this app uses it for. Any key can use up the credits or balance behind it, and where automatic top-up is on, that can charge the card on file. Many media, search and SEO keys can also change or delete what is stored in the account, such as voices, files and projects.

The table names the providers whose full key reaches further than that, or whose card asks for a limited one. Everything in it comes from each vendor's own pages, listed under "Key permissions" in `docs/SOURCES.md`.

| Provider | The narrowest key | The worst a thief could do with it | With a full key |
| --- | --- | --- | --- |
| Apify | Limited tokens exist, but Apify does not say whether they open this call | Not known | Run code in the account and read everything stored there |
| Azure Quantum | None offered | | Send and cancel jobs, which can cost money |
| Brevo | Restricted, Account set to Read and nothing else | Read the owner's name, email and address, the credit numbers and the login name of the mail relay. That name sends nothing without an SMTP key, which the reply does not hold. See the note on Brevo below | Send campaigns, export contacts |
| Bright Data | A key's level can be limited, but Bright Data does not say which level opens this call | Not known | Change products, settings and billing |
| Context7 | A key without Write access | Read usage, libraries and rules | Remove members, change the spending limit |
| Deepgram | A key's role can be limited, but Deepgram does not say which opens this call | Not known | With an Owner key, delete the project and manage members and other keys |
| DeepL | `usage:read` only, on the API Pro, Developer, Growth and Enterprise plans | Read the usage numbers | Translate, which uses up the plan's characters |
| DigitalOcean | `billing:read` only | Read billing and invoices | Create and delete servers |
| ElevenLabs | Restricted, `user_read` only | Read account details | Place calls and send WhatsApp messages where those are set up, make other keys, delete voices |
| fal.ai | The BILLING or READONLY preset | Read invoices and usage, or requests and logs | Deploy and delete apps, start machines |
| Firecrawl | Limited, Usage only | Read usage and activity | Spend credits, set up monitors that send email |
| Fish Audio | Scoped, `billing:read` only | Read billing numbers | Place calls through agents, create and delete voices |
| HeyGen | `account:read` only | Read the owner's name, email and balance | Spend credits, delete videos, avatars and voices |
| Hunter | None offered | | Send email from the accounts connected to Hunter, start sequences, make and delete other keys |
| NanoGPT | None for this call | | Spend the balance, or give it away in an invitation |
| Novita AI | None offered. A key can have an expiry date | | Create and delete GPU instances |
| OpenSEO | None offered | | Anything the user can do there, such as starting paid jobs and making reports public |
| RunPod | Read Only or Restricted. RunPod does not say whether those open this call | Not known | Create and delete pods and endpoints |
| SendGrid | Custom Access, `user.credits.read` only | Read the credit numbers | Send mail, change settings |
| Similarweb | None offered | | Pull reports, which uses up the data credits |
| Soniox | Usage and limits only | Read usage | Spend credit, delete files |
| Vast.ai | `user_read` only | Read account details, including environment variables saved in the account | Create and destroy machines, send credit to another account |

Brevo: when marketing automation is switched on, the same reply also holds its tracker key. That key can add contacts and report events, so a thief could set off an automation the user has built, and the mail that automation sends. It cannot write mail of its own. Any website that runs Brevo's tracker already shows this key in its page source.

What the app does about it:

- Where a narrower key is known to open the call, the card asks for it before the key is pasted.
- The add form asks for a key made just for this app, for every provider. A leaked or doubted key can then be deleted at the vendor without stopping the user's website, which uses another one. Where a key can delete other keys, that holds only until a thief uses it.
- It can use each key for its listed call and nothing else, as the last row of "Attacks considered" says.
- Forget key and `--forget-keys` remove the key from this computer. They do not cancel it at the vendor.

It cannot stop someone who runs code as the user from reading a key out of the credential store.

## Known residual risks

These are copies of a secret that the app cannot zeroize because they live in code it does not own. They are listed here so nobody mistakes the controls above for a guarantee.

1. The webview. When you paste a key, the JavaScript engine holds the string. JS strings are immutable and garbage-collected. The app clears the input field, but it cannot wipe the engine's copy.
2. Tauri IPC decoding. The `save_key` argument arrives as JSON. serde_json builds intermediate values that are freed without zeroizing.
3. HTTP stack. reqwest copies the `Authorization` header into a `HeaderValue` (marked sensitive, so it is not logged or HPACK-indexed) and hyper copies it into socket buffers. For SerpApi, Semrush, Crawlbase, Majestic and Serpstat, the key also sits in the request `Url`, because they document it only as a query parameter. SerpApi also echoes the key back in the response body, and hyper's receive buffers hold that copy.
4. Credential-store client. On Linux, keyring talks to the Secret Service over D-Bus through zbus, using an encrypted session (`crypto-rust`). The plaintext still passes through zbus and the crypto code before encryption. The automated leak test checks the app's own wrapper against an in-memory store. The core-dump leak test in `.github/scripts/leak-test-linux.sh` checks the full path against the real daemon. Results are recorded in `docs/SOURCES.md`.
5. Same-user attacker. Anyone running code as you can ask the keystore for the keys, read this process's memory where the system lets them (Linux and macOS release builds refuse a debugger that has no special rights), or install a keylogger. This is outside the model by design.

## Linux without a Secret Service daemon

If no Secret Service provider (GNOME Keyring, KWallet, KeePassXC) is running, the app shows an error explaining how to install and unlock one. It does not fall back to the kernel keyutils store or to a file, because a silent fallback would change where keys live without the user knowing.
