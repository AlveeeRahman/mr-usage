# Changelog

What changed in each release. The release notes on GitHub are copied from here.

## [Unreleased]

### Added

- Context.dev, under Search and scraping.

## [1.2] - 2026-12-23

### Security

- Your key is taken out of anything a vendor sends back, in an error or in a card's details, before it reaches the window or the log.
- The log filter knows more names for a key, sees through percent-encoding, and covers a value on the line after its name.
- A crash leaves no copy of the app's memory on macOS either, and on Windows the part that can hold a key stays out of crash reports. macOS release builds refuse debuggers, as Linux already did.
- The settings file and the Linux scratch folder can be opened only by you.
- The install scripts use HTTPS only, check that the file is the one they asked for, and run nothing when their own download breaks off.
- Signed downloads. The checksum list of every release is signed, and each installer carries a build attestation. SECURITY.md shows how to verify a download.
- Every documented vendor reply is now tested with each of its values swapped for a broken or malicious one, the app is checked to open no port, and the files it ships are searched for secrets.
- Releases are built without write access or caches, and only from a commit whose checks all passed.

### Changed

- A new window. A search bar over every provider, your pinned cards first and a line on top that says what is running out, in light and in true black. It fits any size down to a small corner of the screen, comes back where you left it, and works by keyboard and screen reader.
- Plain words for everything that can go wrong, with the button that helps next to them. When nothing can be reached, that is said once and the last readings stay.
- "Low" for a balance without a limit goes by how many days it lasts at the pace of the day.
- A new key is checked at once, and a slow provider no longer holds up the others.
- New logo and icons.
- From 1.2 on, settings written by a newer version no longer reset everything in an older one. Going back to 1.0 still starts with fresh settings. Your keys stay.
- The app now has one list of the calls it can make: method, host and path for each provider. Anything else is refused before it is sent, so a key that can also send mail is never used for that by the app.
- Dependency updates, including fixes for published advisories in cookie, ctutils, rustix, rustls-webpki, url, serde_json and Vite, and a move off a withdrawn serde release.

### Added

- A tour of four short steps for new users, on how to make a safe key and what to do if one leaks. It opens once, and Settings can open it again. If you had keys before, a small card offers the part about safe keys.
- Notifications when a provider is low or nearly out. Off until you turn them on.
- Eighteen more providers. With the four that left, that makes fifty-eight.
  - LLM inference: Venice AI, OpenUncensored, Ollama, Poe and NanoGPT.
  - Speech and media: Higgsfield, Kling AI, WaveSpeedAI, Meshy, Fish Audio, Soniox, Gradium and DeepL.
  - Email, a new group: SendGrid and Brevo.
  - Search and scraping: You.com.
  - SEO and marketing: OpenSEO and Similarweb.
- The add screen shows what to know about a provider before you paste a key. For providers whose keys can also send mail, start servers or spend money, it says so and names the limited key to make where there is one.
- Check for updates, a button that asks GitHub for the newest version number. It runs only when you press it, sends no key and downloads nothing.
- Remove all keys, one step that empties the credential store of every key the app saved. Use it before uninstalling through the system.
- Installing updates. Run the installer over an older Mr. Usage and it replaces it, closes it first if it is open, and keeps your settings and keys. On Windows it no longer suggests uninstalling first. The install command no longer replaces a newer version with an older one.
- One copy at a time. Starting the app again on Windows or Linux brings the open window forward.

### Removed

- xAI is no longer supported, because it shows a balance only to a Management key, which can also manage a team's keys. The first start after the update deletes a saved xAI key from the credential store and drops the xAI card. Every other card, pin and setting stays.
- IBM Quantum is no longer supported, because it needs a sign-in step the app does not do, so its card could never show a reading. The first start after the update deletes a saved key for it.
- Mangools and Elicit are no longer supported, because we found hardly anyone using their APIs. The first start after the update deletes a saved key for either one.

### Fixed

- A web address nested inside another one could reach the log with its credentials and query string intact.
- A locked keychain at startup made every card say "No key saved" until a restart. The card now shows the reason and tries again.
- A key in the credential store was never checked again after the settings file was lost.
- Changing a project or team id could leave the old one's figures on the card.
- A project address longer than 200 characters was dropped without a word. Long Azure workspace addresses fit now, and anything that cannot be saved says so.
- A rejected key showed "Waiting for the first check" from midnight on.
- Setting the computer's clock back stopped the checks for as long.
- A page from a firewall or a VPN was taken for a rejected key.
- Forgetting a key while the disk was full left its card in place.
- An identifier being typed was wiped by the next update.
- The Windows uninstaller said the keys were left in place when it had not waited for the answer.
- A failed upgrade on macOS could leave no app at all.
- The installer stopped with an error for anyone who had a `GH_TOKEN` set.
- The one-line Windows install could stop at a security question that current Windows PowerShell asks.
- Novita AI counted down from the credit line instead of showing the balance. DeepSeek showed only the first of two currencies. Semrush and Majestic could take an outage for a rejected key. A balance below zero at Bright Data, DeepSeek, Linkup, SiliconFlow and Vercel AI Gateway now shows as zero left and the amount owed.
- The README now says that a key you limit has to be able to read your balance or usage.

## [1.0.0] - 2026-10-17

### Added

- Thirty-five more providers, forty-four in all.
  - LLM inference: DeepSeek, Moonshot (Kimi), Vercel AI Gateway, Novita AI, fal.ai, SiliconFlow and xAI.
  - Search and scraping: Brave Search, SearchApi.io, ScrapingBee, Bright Data, Linkup and Crawlbase.
  - Compute and quantum: RunPod, Vast.ai, DigitalOcean and Azure Quantum.
  - Speech and media: ElevenLabs, Deepgram, D-ID, HeyGen, Stability AI, Black Forest Labs, Luma and Recraft.
  - SEO and marketing: Ahrefs, Moz, Semrush, SE Ranking, Serpstat, Mangools, DataForSEO, Majestic and Keywords Everywhere.
- A Pinned view and an All APIs view, with cards grouped by category.
- Balances in yuan and euro for vendors that bill in them.
- The window remembers its size and position.

### Changed

- Firecrawl's usage check is confirmed to cost no credits.

## [0.1.0] - 2026-10-17

First release.

- Nine providers: Firecrawl, SerpApi, Elicit, Context7, Tavily, OpenRouter, Apify, Hunter and Runway.
- A core crate with the providers, the operating-system keystore, log redaction, an HTTP client with a per-provider host allowlist, the poller and the midnight wipe. Plain Cargo, no Tauri, so it can be tested and audited without a webview.
- The Tauri window and frontend.
- CI on Linux, macOS and Windows, an end-to-end test that drives the real Linux build through WebDriver, installer smoke tests for every package, and the release workflow.
- The threat model and the sources log.

[Unreleased]: https://github.com/AlveeeRahman/mr-usage/compare/v1.2...HEAD
[1.2]: https://github.com/AlveeeRahman/mr-usage/compare/v1.0.0...v1.2
[1.0.0]: https://github.com/AlveeeRahman/mr-usage/compare/v0.1.0...v1.0.0
[0.1.0]: https://github.com/AlveeeRahman/mr-usage/releases/tag/v0.1.0
