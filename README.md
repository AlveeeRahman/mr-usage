**[mr-usage on BuildForPeople](https://buildforpeople.dev/p/mr-usage)** is the main page for this project: what it does, who it is for and how to get it.

<p align="center">
  <a href="https://alveeerahman.github.io/mr-usage/"><img src="docs/assets/icon.png" alt="Mr. Usage" width="128" height="128"></a>
</p>

# Mr. Usage: a desktop API credit monitor

[![CI](https://github.com/AlveeeRahman/mr-usage/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/AlveeeRahman/mr-usage/actions/workflows/ci.yml)
[![Installers](https://github.com/AlveeeRahman/mr-usage/actions/workflows/smoke.yml/badge.svg?branch=main)](https://github.com/AlveeeRahman/mr-usage/actions/workflows/smoke.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/AlveeeRahman/mr-usage/badge)](https://scorecard.dev/viewer/?uri=github.com/AlveeeRahman/mr-usage)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue.svg)](#license)
[![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange.svg)](https://www.rust-lang.org/tools/install)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8D8.svg)](https://v2.tauri.app/)
[![macOS, Windows, Linux](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg)](#install)

**Documentation**: [alveeerahman.github.io/mr-usage](https://alveeerahman.github.io/mr-usage/)

**mr-usage** is one window that shows how much of each paid API you have left: 59 providers
across search and scraping, research and data, LLM inference, speech and media, email,
compute, quantum and SEO, from Firecrawl, SerpApi and OpenRouter to DeepSeek, ElevenLabs, RunPod,
Azure Quantum and Ahrefs. Every card reads the vendor's own documented usage endpoint with
an API key you create there: no cookies, no private endpoints, and no call that costs money.
No provider here asks for a separate admin or management key. If you limit what a key may
do, leave it able to read your balance or usage. Paste a key once.
It goes into the credential store your operating system already has (Keychain on macOS,
Credential Manager on Windows, GNOME Keyring or KWallet on Linux) and never comes back to
the window. The app has no account, no server and no analytics. It talks to the usage page
of each vendor you gave it a key for, and to GitHub when you press Check for updates.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/window-dark.png">
  <img src="docs/assets/window-light.png" alt="Mr. Usage with six pinned cards. The line on top says ElevenLabs is nearly out. Its card shows 3,870 of 100,000 characters left, and SerpApi has 31 of 250 searches left">
</picture>

The window on Linux, with example readings.

## What you see

<table>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/cards-dark.png"><img src="docs/assets/cards-light.png" width="400" alt="Two cards. ElevenLabs is nearly out. SerpApi is low and open, with a line of today's readings"></picture><br><b>Your cards.</b> The big number is what you have left, or what you have spent where the provider reports only that. Open a card for a line of today's readings.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/all-apis-dark.png"><img src="docs/assets/all-apis-light.png" width="400" alt="The All APIs page, with a button for each category and a row for each provider that has a key"></picture><br><b>All APIs.</b> Everything you have a key for, then the rest. Pick a category or search by name.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/add-key-dark.png"><img src="docs/assets/add-key-light.png" width="400" alt="The add screen for ElevenLabs, with a note on which key to make above the key field and the address the key is sent to below it"></picture><br><b>Adding a key.</b> Before you paste, you see which kind of key to make and the only address it is sent to.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/tour-dark.png"><img src="docs/assets/tour-light.png" width="400" alt="Step 2 of the tour, Make a safe key: only for Mr. Usage, read-only, with a spending cap"></picture><br><b>The tour.</b> It opens the first time you start the app. This step shows how to make a safe key.</td>
</tr>
</table>

## Install

macOS or Linux, in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.ps1 | iex
```

The command downloads the right package for your machine, checks it against the release's
checksum list, installs it, and clears the "downloaded from the internet" flag so the app
opens without a detour through security settings. Then open Mr. Usage from Launchpad, the
Start menu or your application menu.

<details>
<summary>Install by hand instead</summary>

Download from [Releases](https://github.com/AlveeeRahman/mr-usage/releases/latest):

| Your computer | File |
| --- | --- |
| Mac with Apple silicon (M1 or later) | `..._aarch64.dmg` |
| Mac with an Intel chip | `..._x64.dmg` |
| Windows | `..._x64-setup.exe` (installs for your user, no admin needed) |
| Debian, Ubuntu, Mint | `..._amd64.deb` |
| Fedora, RHEL | `....x86_64.rpm` |
| Other Linux | `..._amd64.AppImage` (needs FUSE) |

Each release's checksum list is signed with Sigstore and every installer has GitHub build provenance; [SECURITY.md](SECURITY.md) shows how to verify both. The builds are not yet signed with an Apple or Microsoft certificate, so each system asks once:

- macOS says it cannot verify the developer. Open System Settings, click Privacy & Security, scroll down and click Open Anyway, as Apple describes in [Safely open apps on your Mac](https://support.apple.com/en-us/102445).
- Windows shows a SmartScreen notice. Click "More info", then "Run anyway".
- Linux installs with `sudo apt install ./<file>.deb`, `sudo dnf install ./<file>.rpm`, or `chmod +x <file>.AppImage` and run it.

</details>

## How it works

```mermaid
flowchart LR
    paste["You paste a key once"] --> store[("OS credential store<br/>Keychain · Credential Manager · Secret Service")]
    store -- "read at poll time,<br/>zeroized after" --> poller["Poller<br/>one request per provider,<br/>only listed calls, TLS 1.2+"]
    poller --> vendor["Vendor usage endpoint<br/>the documented one, nothing else"]
    vendor --> card["Card in the window<br/>remaining · limit · renewal · today's line"]
    card -. "memory only,<br/>wiped at midnight and on quit" .-> card
```

## First run

1. Open Mr. Usage. A tour of four short steps opens the first time. Skip it if you like. Settings can open it again.
2. Press Add your first key, find the provider, paste its API key and press Save key. The screen shows the exact web address the app will call, and what is worth knowing about that provider's keys. The field clears as soon as the key is saved.
3. The first reading arrives within a few seconds: what is left, out of what, and when the plan renews.

Make a separate key for Mr. Usage at each provider, read-only and with a spending cap where the provider offers that. If the key ever leaks you can delete it there, and nothing else you run stops.

The search bar finds any provider by its name, another name people use for it, or its category, and forgives a small typo. Cards you pin stay on the first page, in the order you drag them to. The arrow on a card opens its details and a chart of today's readings.

A card gets a "Low" badge under 20% left and "Nearly out" under 5%. A balance without a limit goes by how long it lasts at the pace of the day: under three days, and under one. Mr. Usage can send a system notification when a provider crosses one of those lines. That is off until you turn it on in Settings.

Every card has the same layout. The big figure is the main number: what you have left, counting down from the plan limit when the vendor reports one. A few vendors report spend instead of a balance, and the main number is then what you have spent this period, against the cap if there is one. The arrow on a card opens its details: a chart of today's readings, spend this period, and any extra figures the vendor reports. The tables below give both for each provider.

**Search and scraping**

| Provider | What the card shows |
| --- | --- |
| Firecrawl | Main number: credits left, out of the plan's credits. Details: the start and end of the billing period, and the overage when you have gone past zero. |
| SerpApi | Main number: searches left this month, out of the plan's monthly searches. Details: the renewal date, any extra credits, the total searches left including them, and this hour's searches against the hourly cap. An account with no monthly plan shows its total searches left instead. |
| Tavily | Main number: plan credits left, out of the plan's credits. Details: the plan name, how many credits this key alone has used, and pay-as-you-go usage against its limit when that is switched on. |
| Apify | Main number: dollars left of this month's spending limit. Details: compute units and proxy SERPs used this month, each against its own limit. |
| Brave Search | Main number: searches left this month, out of the plan's monthly quota. Details: when the month resets and the per-second rate limit. A pay-as-you-go plan has no monthly quota, and the card says so. |
| SearchApi.io | Main number: searches left this month, out of the monthly allowance. Details: when the subscription period ends, searches used this month, and searches this hour against the hourly limit. |
| ScrapingBee | Main number: API credits left, out of the plan's credits. Details: the renewal date, and how many requests are running right now against the concurrency limit. |
| Bright Data | Main number: available funds in dollars. Details: usage costs pending for the next invoice (shown as spend), plus any credit and any prepayment on the account. |
| Linkup | Main number: prepaid credit balance in dollars. Linkup reports no limit and no renewal date, so there are no details. |
| Crawlbase | Main number: on a subscription, Crawling API credits left this month. On pay as you go, this month's bill in dollars instead. Details: successful and failed requests this month, and on a subscription the amount due this month. |
| You.com | Main number: API credit balance in dollars, shared by the whole organization when the key belongs to one. You.com reports no limit and no renewal date, so there are no details. |
| Context.dev | Main number: credits left, out of the credits left and used this period together. Details: when the credits refill and by how many, and the plan name. Without monthly credits, the card shows the balance alone. |

**Research and data**

| Provider | What the card shows |
| --- | --- |
| Context7 | Main number: requests left this month, out of the plan's included requests. Details: the plan name, when usage resets, requests made this month, and on paid plans the extra requests and their cost against the spending limit. |
| Hunter | Main number: searches left, out of the plan's searches. Details: the plan name, verifications left, and on plans with one shared credit pool the pool itself (the search count is then an estimate drawn from that pool). |

**LLM inference**

| Provider | What the card shows |
| --- | --- |
| OpenRouter | Main number: dollars left on this key's credit limit. A key with no limit shows the workspace budget instead, and with no budget either the card shows this month's spend only. Details: when the limit resets, the budget and its reset interval, free-model requests today, and whether the account is on the free tier. |
| DeepSeek | Main number: total balance, in the currency DeepSeek bills you in (yuan or dollars). Details: how much of it was granted by DeepSeek and how much you topped up, and a warning when the balance is too low to run inference. |
| Moonshot (Kimi) | Main number: spendable balance in dollars, which is cash plus vouchers. Details: the voucher balance and the cash balance separately, and a warning when inference is blocked. A negative cash balance means you owe Moonshot money. |
| Vercel AI Gateway | Main number: the team's remaining AI Gateway credit in dollars. Details: everything spent since the account opened, labelled Used so far. Vercel does not report a monthly figure. |
| Novita AI | Main number: spendable balance in dollars. It includes the credit line when the account has one. Details: the topped-up balance, the credit line and any amount owed. |
| SiliconFlow | Main number: total balance in dollars. Details: how much of it was granted by SiliconFlow and how much you topped up. |
| Venice AI | Main number: dollars left, which is your US dollar balance plus any bundled plan credits. Details: the bundled credits, your DIEM balance and when it renews, when the key expires, and any amount owed. An account with DIEM and no dollars shows DIEM as the main number. |
| OpenUncensored | Main number: dollars left to spend, after usage that has not been billed yet. Details: that unbilled usage, and any amount owed when the balance is below zero. |
| Ollama | Main number: dollars left, which is the plan's included credits plus any you bought. With none bought, it counts down from the plan's allowance. Details: included and purchased credits separately, and when the period ends. An older plan shows the percentage left on its session or weekly limit, whichever is lower. |
| Poe | Main number: points left, plan points and add-on points together. Poe reports no limit and no renewal date, so there are no details. |
| NanoGPT | Main number: account balance in dollars. Details: the Nano (XNO) balance when you hold any, and any amount owed. |

**Speech and media**

| Provider | What the card shows |
| --- | --- |
| Runway | Main number: the organization's credit balance. Runway has no plan limit to count down from. Details: the monthly spend cap when one is set. |
| fal.ai | Main number: remaining credit balance in dollars. Details: a warning when the balance is below zero. |
| ElevenLabs | Main number: characters left, out of the plan's character limit for this billing period. Details: when the count resets, the plan tier, the subscription status, and any usage-based overage spend. |
| Deepgram | Main number: the project's prepaid balance in US dollars, adding up every balance on the project that is in dollars. Details: how many balances were added, and how many were skipped because they are not in dollars. The card needs your project id as a setting. |
| D-ID | Main number: credits left, out of the total across all of the account's credit pools. The renewal date is when the first pool that still has credits expires. Details: how many pools the account has. |
| HeyGen | Depends on how the account is billed. Prepaid wallet: the balance in dollars or credits, with auto-reload on or off. Subscription: premium credits left and when they reset, with the plan name and add-on credits. Usage-based: dollars spent against the spending cap. |
| Stability AI | Main number: credit balance, rounded down to a whole number. Details: the exact balance with its fraction. |
| Black Forest Labs | Main number: credit balance, rounded down to a whole number. Details: the exact balance with its fraction, when it is not a whole number. |
| Luma | Main number: Dream Machine credit balance in US dollars. Luma reports it in cents and the card converts it. |
| Recraft | Main number: Recraft credits left. Recraft reports no limit or renewal date. |
| Higgsfield | Main number: estimated spend this month in dollars, because Higgsfield documents no way to read a balance. Details: how many units were generated. Paste the key as KEY_ID:KEY_SECRET. |
| Kling AI | Main number: units left, out of the total, across every resource pack in effect. Details: the first pack to expire, how many packs are in effect, and how many have not started yet. |
| WaveSpeedAI | Main number: account balance in dollars. Details: any amount owed when the balance is below zero. |
| Meshy | Main number: credits left to spend. Details: monthly credits, credits that do not expire, and when the monthly credits refresh. |
| Fish Audio | Main number: API credit left in dollars. Details: package credit, reserved credit, and any amount owed. |
| Soniox | Main number: what the key's project has spent this month, in dollars. Details: how many requests it made. |
| Gradium | Main number: credits left in this billing period, out of the credits allocated for it. Details: when the credits roll over. |
| DeepL | Main number: characters left, out of the plan's limit. With no limit set, the card shows the characters used this period instead. Details: when the period ends, the key's own limit when it has one, and speech minutes used. |

**Email**

| Provider | What the card shows |
| --- | --- |
| SendGrid | Main number: email credits left, out of the credits on the account. Details: when they reset, and how far over the limit the account is. |
| Brevo | Main number: email credits left. Brevo reports no total, so there is no meter. Details: SMS credits, and each email plan when there is more than one. |

**Compute**

| Provider | What the card shows |
| --- | --- |
| RunPod | Main number: prepaid balance in dollars. Details: the current spend per hour, the account spend limit when one is set, and the amount owed when the balance is negative. |
| Vast.ai | Main number: prepaid balance in dollars. A negative balance shows as zero left, with the amount owed in the details. |
| DigitalOcean | Main number: account credit in dollars, when the account has credit. Spend this period is this month's usage. Details: any amount owed, the month-to-date balance, and the time DigitalOcean produced these figures. |

**Quantum**

| Provider | What the card shows |
| --- | --- |
| Azure Quantum | Main number: free job hours left in the workspace's largest hours quota, shown as hours and minutes, out of that quota. Details: which quota is being counted, hours on hold for queued jobs, when the month resets, and every other quota row (for example FPGA hours or concurrent jobs) as used against its limit. The card needs your workspace address as a setting. |

**SEO and marketing**

| Provider | What the card shows |
| --- | --- |
| Ahrefs | Main number: API units left, out of this key's monthly limit. A key with no limit of its own counts against the workspace pool instead. Details: the reset date, workspace usage, units used by this key, and the key's expiry date. |
| Moz | Main number: Data API rows left this month, out of the rows allotted. Details: when the period started and when it resets, and whether overage is enabled. |
| Semrush | Main number: Standard API units left. Semrush reports no limit and no renewal date, so there is no meter and no details. |
| SE Ranking | Main number: Data API units left, out of the subscription total. The renewal date is the subscription's expiry. Details: the subscription status and its start date. |
| Serpstat | Main number: API credits left, out of the plan's maximum. Serpstat counts one credit per result line, so a 100-row report costs 100 credits. Details: credits used this period, and extension credits left. Serpstat reports no renewal date. |
| DataForSEO | Main number: account balance in dollars. Details: how much you have deposited in total, how much you spent today, and the daily and per-minute spending limits. Paste your API login and password as one key in the form login:password. |
| Majestic | Main number: retrieval units left, the units spent whenever backlinks are returned. The renewal date is the earliest subscription expiry. Details: analysis units, index item units, detailed reports left, how many subscriptions the account has, and whether one is active. |
| Keywords Everywhere | Main number: prepaid credits left. Credits do not reset, so there is no limit and no renewal date. |
| OpenSEO | Main number: credits left, plan and purchased together. Details: what they are worth in dollars. |
| Similarweb | Main number: data credits left for the whole account. Similarweb reports no limit and no renewal date, so there are no details. |

Each card is refreshed every 5 minutes. Settings lets you pick anything from 1 minute to an hour, and the new interval is measured from the last refresh, so dropping from an hour to a minute refreshes within a minute. Every one of these calls reads your account's own usage page and costs nothing: SerpApi, Context7, Hunter, Kling AI, Meshy, Similarweb, Venice AI and Context.dev document the call as free, OpenSEO's source says it uses no credits, Firecrawl's open-source server shows it bills nothing (a live account confirmed it), and none of the other vendors list it as a billable call.

## What it keeps, and where

| | Where | Until |
| --- | --- | --- |
| API keys | Your system credential store, under the name `mr-usage` | You press Forget key, uninstall, or update to a version that no longer supports the provider |
| Settings (refresh interval, theme, notifications, pins, project and team ids, window size, and that the tour was seen) | One small `settings.json` | You uninstall |
| Usage numbers and today's history | Memory only | Midnight, Wipe today's history, or quitting the app |

Nothing else is written. The settings file never contains a key, an email address or a usage number.

## Command line

The app takes three options and nothing else:

```
mr-usage                 open the window
mr-usage --forget-keys   delete every key it stored, then exit (the uninstallers run this)
mr-usage --help          options, exit codes and the MR_USAGE_LOG variable
mr-usage --version
```

Anything else is refused with exit status 2. On Windows the release build has no console, so `--help` prints nothing there. The exit code still applies.

## Update

Run the install command again. It closes the app if it is open, puts the newest version in place of yours and opens it again. Your settings, pins, window and keys stay. The app can tell you when there is something newer: press Check for updates in the settings.

You can also run a downloaded installer over your copy: `setup.exe` or the `.msi` on Windows, the `.deb` or `.rpm` on Linux, or drag the app from the `.dmg` onto Applications and choose Replace. Quit Mr. Usage before you do that on macOS or Linux.

macOS may ask once for each saved key whether the new version can use it, because the builds are not signed with an Apple certificate. Enter your Mac password and choose Always Allow. If you choose Deny, that card says it cannot read its key, and your key stays saved.

The install command does not replace a newer version with an older one. To go back on purpose, add the version to the install command: `| sh -s -- --version v1.0` instead of `| sh`, or `-Version v1.0` on Windows. Your keys stay. 1.0 cannot read the settings of a newer version and starts with fresh ones.

## Uninstall

macOS or Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.sh | sh -s -- --uninstall
```

Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/AlveeeRahman/mr-usage/main/installers/install.ps1))) -Uninstall
```

This removes the keys from your credential store, then the app, then its settings. Uninstalling through the system's own "Remove program" leaves the keys in place (operating systems treat them as your data, not the app's), so if you go that way, remove them first: press Remove all keys in the settings, or run `mr-usage --forget-keys`.

## If something looks wrong

- "No Secret Service is running" (Linux): the app needs GNOME Keyring, KWallet or KeePassXC. The `.deb` and `.rpm` pull in GNOME Keyring on install. On other setups, install one and log out and in again.
- "Rejected this key": the key is wrong, expired or for a different product. Paste a fresh one from the vendor's dashboard.
- A provider that asks for fewer checks, or has a problem of its own: the card says so and tries again later. Open the card to read the provider's own message.
- The AppImage does nothing when double-clicked: install FUSE (`fuse3` on most distributions), or use the `.deb` or `.rpm`.

## What is checked on every push

| Gate | What runs |
| --- | --- |
| Lints | `cargo fmt --check` and `cargo clippy -D warnings`, with `unwrap`, `expect`, `panic!` and print macros denied outside tests |
| Tests on three operating systems | More than 430 tests: provider parsers against the vendors' own documented responses, log redaction, settings, an allocator that scans every freed block for the key, a source audit, and the binary's command line |
| Minimum Rust version | The core crate on Rust 1.90 with the locked dependency graph |
| Real keystore | Round trip and a core-dump leak scan against GNOME Keyring |
| End to end | The real Linux build driven through WebDriver: save a key, see it land in the Secret Service, watch the first poll |
| Supply chain | `cargo deny`, `cargo audit`, `npm audit`, lockfiles committed, actions pinned to commit SHAs |
| Fuzzing | Every provider parser, the error-body reader, the redaction rules and what a user can type, under libFuzzer and AddressSanitizer for a minute each |
| Installers | Build the `.deb`, `.rpm`, AppImage, `.dmg`, NSIS and MSI packages, then install, start, stop three ways and uninstall each, and update the published 1.0 with each |

## Layout

| Folder | Holds |
| --- | --- |
| `crates/core/` | Providers, keystore, redaction, HTTP, poller, midnight wipe, settings. Plain Cargo, no Tauri, so it can be audited and tested without a webview |
| `src-tauri/` | The Tauri shell: command line, the twelve commands the window may call, capabilities, CSP, window, signal handling |
| `frontend/` | The window: one HTML file, one style sheet and plain TypeScript, no framework |
| `installers/` | `install.sh` for macOS and Linux, `install.ps1` for Windows. Each is also the uninstaller |
| `docs/` | Threat model, sources for every vendor fact, follow-ups, and the GitHub Pages site |
| `.github/` | Workflows, installer smoke tests, the end-to-end test, the leak test |

## More

- How the app protects keys, and what it cannot protect you from: [SECURITY.md](SECURITY.md) and [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).
- Building from source, running the tests, adding a provider: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
- Where every vendor fact in the app came from: [docs/SOURCES.md](docs/SOURCES.md).
- Reporting a bug, sending a change, what a change has to satisfy: [CONTRIBUTING.md](CONTRIBUTING.md).
- What changed in each release: [CHANGELOG.md](CHANGELOG.md).

## License

MIT or Apache-2.0, your choice. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).

The Figtree font is under the [SIL Open Font License 1.1](frontend/src/fonts/LICENSE.txt).
