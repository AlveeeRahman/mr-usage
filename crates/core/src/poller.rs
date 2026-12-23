//! Scheduling, backoff and the in-memory history ring buffers.
//!
//! The poller reads a key from the keystore at fetch time, hands it to the
//! provider and drops it. Keys are never stored in poller state.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use secrecy::SecretString;
use serde::Serialize;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::keystore::{KeyStore, KeystoreError};
use crate::level::Level;
use crate::net::Http;
use crate::provider::{Category, ConfigField, Provider, ProviderError, Snapshot, Unit};
use crate::redact;
use crate::settings::Settings;
use crate::wipe::{Clock, MidnightWiper};

/// One day of samples at five-minute intervals.
pub const HISTORY_CAP: usize = 288;
/// How often the scheduler wakes to check due polls and the date.
pub const TICK: Duration = Duration::from_secs(15);
/// Minimum gap between manual refreshes of one provider.
pub const MANUAL_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(60 * 60);
/// Bounds on the vendor's own label/value pairs. The largest real reading has
/// about a dozen rows of a few words each.
pub(crate) const MAX_EXTRA_ROWS: usize = 40;
pub(crate) const MAX_EXTRA_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq)]
enum LastError {
    Provider(ProviderError),
    Keystore(KeystoreError),
}

#[derive(Default)]
struct Runtime {
    history: VecDeque<Snapshot>,
    last_error: Option<LastError>,
    last_success: Option<Timestamp>,
    last_attempt: Option<Timestamp>,
    next_due: Option<Timestamp>,
    failures: u32,
    in_flight: bool,
    has_key: bool,
    /// Bumped whenever the key is saved or forgotten. A poll that started
    /// under an older generation used the old key; its result is discarded.
    generation: u64,
}

struct State {
    runtime: HashMap<&'static str, Runtime>,
    wiper: MidnightWiper,
    interval: Duration,
    enabled: Vec<String>,
    config: BTreeMap<String, String>,
    /// The credential store has been asked about every provider.
    keys_known: bool,
}

/// What the frontend renders for one provider.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: &'static str,
    pub display_name: &'static str,
    pub docs_url: &'static str,
    pub endpoint: &'static str,
    pub unit: Unit,
    pub category: Category,
    pub note: Option<&'static str>,
    pub config_field: Option<ConfigField>,
    /// The provider's extra setting as the user typed it. Never a key.
    pub config: Option<String>,
    pub enabled: bool,
    pub has_key: bool,
    pub poll_interval_secs: u64,
    pub min_poll_interval_secs: u64,
    pub latest: Option<SnapshotView>,
    /// `None` while there is nothing to judge by.
    pub level: Option<Level>,
    pub history: Vec<Point>,
    pub last_success_ms: Option<i64>,
    pub next_poll_ms: Option<i64>,
    pub error: Option<ErrorView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotView {
    pub taken_at_ms: i64,
    /// The unit this reading is in: the provider's, unless it overrode it.
    pub unit: Unit,
    pub remaining: Option<u64>,
    pub limit: Option<u64>,
    pub period_end_ms: Option<i64>,
    pub spent: Option<u64>,
    pub spend_per_hour: Option<u64>,
    pub extra: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub t: i64,
    pub remaining: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorView {
    pub kind: &'static str,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PollerError {
    #[error("Unknown provider.")]
    UnknownProvider,
    #[error("No key is stored for this provider.")]
    NoKey,
    #[error("Refreshed less than a minute ago. Try again shortly.")]
    TooSoon,
    #[error("A refresh is already running.")]
    Busy,
}

pub type Sink = Arc<dyn Fn(&ProviderView) + Send + Sync>;

pub struct Poller {
    providers: Vec<Arc<dyn Provider>>,
    keystore: Arc<dyn KeyStore>,
    http: Http,
    clock: Arc<dyn Clock>,
    sink: Sink,
    state: Mutex<State>,
    /// Rung when something may be due before the next tick: a new key should
    /// show its first reading at once.
    wake: Notify,
}

fn after(ts: Timestamp, d: Duration) -> Timestamp {
    SignedDuration::try_from(d)
        .ok()
        .and_then(|sd| ts.checked_add(sd).ok())
        .unwrap_or(Timestamp::MAX)
}

fn millis(ts: Timestamp) -> i64 {
    ts.as_millisecond()
}

/// The last thing between a vendor's reply and the window. Every provider's
/// result passes here while the key it was fetched with is still at hand, so
/// the key itself can be taken out of any text the vendor sent back, whatever
/// it looks like. Numbers and dates cannot carry it.
pub(crate) fn without_key_material(outcome: Result<Snapshot, ProviderError>, key: &SecretString) -> Result<Snapshot, ProviderError> {
    let clean = |text: &str| redact::without_key(text, key);
    match outcome {
        Ok(mut snapshot) => {
            snapshot.extra.truncate(MAX_EXTRA_ROWS);
            for (label, value) in &mut snapshot.extra {
                *label = clean(&redact::vendor_text(label, MAX_EXTRA_CHARS));
                *value = clean(&redact::vendor_text(value, MAX_EXTRA_CHARS));
            }
            Ok(snapshot)
        }
        Err(ProviderError::RateLimited { retry_after, message }) => Err(ProviderError::RateLimited {
            retry_after,
            message: message.as_deref().map(clean),
        }),
        Err(ProviderError::Vendor(m)) => Err(ProviderError::Vendor(clean(&m))),
        Err(ProviderError::Transport(m)) => Err(ProviderError::Transport(clean(&m))),
        Err(ProviderError::Unsupported(m)) => Err(ProviderError::Unsupported(clean(&m))),
        Err(ProviderError::Unauthorized) => Err(ProviderError::Unauthorized),
    }
}

impl LastError {
    /// A rejected key or an unsupported account will not fix itself, so
    /// polling stops until the user does something about it.
    fn stops_polling(&self) -> bool {
        matches!(self, Self::Provider(ProviderError::Unauthorized | ProviderError::Unsupported(_)))
    }
}

impl Poller {
    pub fn new(
        providers: Vec<Arc<dyn Provider>>,
        keystore: Arc<dyn KeyStore>,
        http: Http,
        clock: Arc<dyn Clock>,
        sink: Sink,
        settings: &Settings,
    ) -> Arc<Self> {
        let now = clock.now();
        let runtime = providers.iter().map(|p| (p.id(), Runtime::default())).collect();
        Arc::new(Self {
            providers,
            keystore,
            http,
            clock,
            sink,
            state: Mutex::new(State {
                runtime,
                wiper: MidnightWiper::new(&now),
                interval: settings.poll_interval(),
                enabled: settings.enabled.clone(),
                config: settings.provider_config.clone(),
                keys_known: false,
            }),
            wake: Notify::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock cannot leave secrets behind (none are
        // stored here), so recovering the data is safe.
        match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn provider(&self, id: &str) -> Option<&Arc<dyn Provider>> {
        self.providers.iter().find(|p| p.id() == id)
    }

    pub fn provider_ids(&self) -> Vec<&'static str> {
        self.providers.iter().map(|p| p.id()).collect()
    }

    fn interval_for(provider: &dyn Provider, global: Duration) -> Duration {
        global.max(provider.min_poll_interval())
    }

    /// Look up which providers have a stored key. Reads each key once and
    /// drops it immediately.
    ///
    /// A store that is locked or missing says nothing about the keys in it.
    /// Providers in use then keep their card, with the error on it, and the
    /// scheduler tries again. Asking a locked store about every provider in
    /// turn could also mean one unlock prompt each, so the first such answer
    /// stands for the rest.
    pub async fn load_key_presence(&self) {
        let mut unavailable = None;
        for p in &self.providers {
            let id = p.id();
            if let Some(e) = &unavailable {
                self.presence_unknown(id, KeystoreError::clone(e));
                continue;
            }
            let Some(generation) = self.lock().runtime.get(id).map(|rt| rt.generation) else {
                continue;
            };
            let store = Arc::clone(&self.keystore);
            let present = tokio::task::spawn_blocking(move || store.get(id).map(|k| k.is_some())).await;
            match present.unwrap_or_else(|_| Err(KeystoreError::Failure("keystore task failed".into()))) {
                Ok(has) => {
                    // A key saved or forgotten meanwhile is newer than this answer.
                    if let Some(rt) = self.lock().runtime.get_mut(id).filter(|rt| rt.generation == generation) {
                        rt.has_key = has;
                    }
                }
                Err(e) => {
                    self.presence_unknown(id, e.clone());
                    if matches!(e, KeystoreError::Unavailable(_)) {
                        unavailable = Some(e);
                    }
                }
            }
        }
        self.lock().keys_known = true;
    }

    /// Whether a provider without a key really has none. Until then the store
    /// may still be waiting for the user's password.
    pub fn keys_known(&self) -> bool {
        self.lock().keys_known
    }

    fn presence_unknown(&self, id: &str, error: KeystoreError) {
        let mut state = self.lock();
        let in_use = state.enabled.iter().any(|e| e == id);
        if let Some(rt) = state.runtime.get_mut(id).filter(|rt| !rt.has_key) {
            rt.has_key = in_use;
            rt.last_error = Some(LastError::Keystore(error));
        }
    }

    /// Providers that have a key.
    pub fn keyed_ids(&self) -> Vec<&'static str> {
        let state = self.lock();
        let keyed = |id: &&str| state.runtime.get(*id).is_some_and(|rt| rt.has_key);
        self.providers.iter().map(|p| p.id()).filter(|id| keyed(id)).collect()
    }

    /// A provider's name as the card shows it.
    pub fn name_of(&self, id: &str) -> Option<&'static str> {
        self.providers.iter().find(|p| p.id() == id).map(|p| p.display_name())
    }

    pub fn views(&self) -> Vec<ProviderView> {
        let state = self.lock();
        self.providers.iter().filter_map(|p| Self::view(p.as_ref(), &state)).collect()
    }

    pub fn view_of(&self, id: &str) -> Option<ProviderView> {
        let state = self.lock();
        self.provider(id).and_then(|p| Self::view(p.as_ref(), &state))
    }

    fn view(p: &dyn Provider, state: &State) -> Option<ProviderView> {
        let rt = state.runtime.get(p.id())?;
        let latest = rt.history.back().map(|s| SnapshotView {
            taken_at_ms: millis(s.taken_at),
            unit: s.unit.unwrap_or_else(|| p.unit()),
            remaining: s.remaining,
            limit: s.limit,
            period_end_ms: s.period_end.map(millis),
            spent: s.spent,
            spend_per_hour: s.spend_per_hour,
            extra: s.extra.clone(),
        });
        let history: Vec<Point> = rt
            .history
            .iter()
            .map(|s| Point {
                t: millis(s.taken_at),
                remaining: s.remaining,
            })
            .collect();
        Some(ProviderView {
            id: p.id(),
            display_name: p.display_name(),
            docs_url: p.docs_url(),
            endpoint: p.endpoint(),
            unit: p.unit(),
            category: p.category(),
            note: p.note(),
            config_field: p.config_field(),
            config: state.config.get(p.id()).cloned(),
            enabled: state.enabled.iter().any(|e| e == p.id()),
            has_key: rt.has_key,
            poll_interval_secs: Self::interval_for(p, state.interval).as_secs(),
            min_poll_interval_secs: p.min_poll_interval().as_secs(),
            level: latest.as_ref().and_then(|l| Level::of(l, &history)),
            latest,
            history,
            last_success_ms: rt.last_success.map(millis),
            next_poll_ms: rt.next_due.map(millis),
            error: rt.last_error.as_ref().map(|e| match e {
                LastError::Provider(p) => ErrorView {
                    kind: p.kind(),
                    message: p.to_string(),
                },
                LastError::Keystore(k) => ErrorView {
                    kind: "keystore",
                    message: k.to_string(),
                },
            }),
        })
    }

    fn emit(&self, id: &str) {
        if let Some(view) = self.view_of(id) {
            (self.sink)(&view);
        }
    }

    /// Tells the window only about the providers this changes. Pinning a card
    /// or choosing a theme changes none of them.
    pub fn apply_settings(&self, settings: &Settings) {
        let now = self.clock.now().timestamp();
        let before = self.views();
        {
            let mut state = self.lock();
            state.interval = settings.poll_interval();
            state.enabled = settings.enabled.clone();
            state.config = settings.provider_config.clone();
            let State {
                runtime,
                interval,
                enabled,
                ..
            } = &mut *state;
            for provider in &self.providers {
                let id = provider.id();
                let Some(rt) = runtime.get_mut(id) else { continue };
                if !enabled.iter().any(|e| e == id) {
                    rt.next_due = None;
                    continue;
                }
                let stopped = rt.last_error.as_ref().is_some_and(LastError::stops_polling);
                match (rt.next_due, rt.last_attempt) {
                    // Newly enabled providers poll on the next tick.
                    (None, _) if rt.has_key && !stopped => rt.next_due = Some(now),
                    // The next poll is one interval after the last one, under
                    // the new interval: moving from an hour to a minute does
                    // not wait up to an hour, and moving the other way stops
                    // polling fast at once. Backoff after failures stays.
                    (Some(_), Some(last)) if rt.failures == 0 => {
                        rt.next_due = Some(after(last, Self::interval_for(provider.as_ref(), *interval)));
                    }
                    _ => {}
                }
            }
        }
        for (view, old) in self.views().iter().zip(&before) {
            if view != old {
                // As it is now: a check may have finished since.
                self.emit(view.id);
            }
        }
        self.wake.notify_one();
    }

    /// A new key was stored: forget the old account's history and poll soon.
    pub fn key_saved(&self, id: &str) {
        let now = self.clock.now().timestamp();
        {
            let mut state = self.lock();
            if let Some(rt) = state.runtime.get_mut(id) {
                *rt = Runtime {
                    has_key: true,
                    next_due: Some(now),
                    generation: rt.generation.wrapping_add(1),
                    ..Runtime::default()
                };
            }
        }
        self.emit(id);
    }

    /// The provider's extra setting changed: poll again now. The history and
    /// any request still out belong to the old project or team, so both go,
    /// and an error caused by the old value does not hold polling back.
    pub fn config_changed(&self, id: &str) {
        let now = self.clock.now().timestamp();
        {
            let mut state = self.lock();
            let enabled = state.enabled.iter().any(|e| e == id);
            if let Some(rt) = state.runtime.get_mut(id)
                && rt.has_key
            {
                *rt = Runtime {
                    has_key: true,
                    next_due: enabled.then_some(now),
                    generation: rt.generation.wrapping_add(1),
                    ..Runtime::default()
                };
            }
        }
        self.emit(id);
        self.wake.notify_one();
    }

    pub fn key_forgotten(&self, id: &str) {
        {
            let mut state = self.lock();
            if let Some(rt) = state.runtime.get_mut(id) {
                *rt = Runtime {
                    generation: rt.generation.wrapping_add(1),
                    ..Runtime::default()
                };
            }
        }
        self.emit(id);
    }

    /// Clear every history buffer, latest reading and error. Keys stay in the
    /// OS store, and so does the reason a provider is no longer polled:
    /// without it the card would wait for a check that is not coming.
    pub fn wipe(&self) {
        {
            let mut state = self.lock();
            for rt in state.runtime.values_mut() {
                rt.history = VecDeque::new();
                rt.last_success = None;
                rt.last_error = rt.last_error.take().filter(LastError::stops_polling);
            }
        }
        for id in self.provider_ids() {
            self.emit(id);
        }
    }

    /// One scheduler step: wipe at a date change, then poll whatever is due.
    /// Due providers are polled at the same time, so one slow vendor cannot
    /// hold up the others or delay the next tick by more than its own
    /// timeout. Each poll owns its provider's `in_flight` flag, so a manual
    /// refresh of the same provider meanwhile is refused as `Busy`. The step
    /// returns once every poll it started has finished.
    pub async fn tick(self: &Arc<Self>) {
        let now_zoned = self.clock.now();
        let now = now_zoned.timestamp();
        let wipe = self.lock().wiper.should_wipe(&now_zoned);
        if wipe {
            tracing::info!("local date changed; wiping usage history");
            self.wipe();
        }
        let due: Vec<&'static str> = {
            let mut state = self.lock();
            self.follow_clock(&mut state, now);
            self.providers
                .iter()
                .map(|p| p.id())
                .filter(|id| Self::is_due(&state, id, now))
                .collect()
        };
        let mut polls = JoinSet::new();
        for id in due {
            let poller = Arc::clone(self);
            polls.spawn(async move {
                // Another step may have polled it since.
                if Self::is_due(&poller.lock(), id, now) {
                    let _ = poller.poll_one(id).await;
                }
            });
        }
        while let Some(joined) = polls.join_next().await {
            // Each poll records its own outcome in the provider's runtime. A
            // join error means the task panicked, which the lints keep out of
            // this crate's own code; it is logged rather than dropped.
            if let Err(e) = joined {
                tracing::warn!(error = %e, "poll task failed");
            }
        }
    }

    fn is_due(state: &State, id: &str, now: Timestamp) -> bool {
        state.enabled.iter().any(|e| e == id)
            && state
                .runtime
                .get(id)
                .is_some_and(|rt| rt.has_key && !rt.in_flight && rt.next_due.is_some_and(|d| d <= now))
    }

    /// A last attempt in the future means the clock was set back. Times
    /// planned on the old clock could then be hours away, so plan again from
    /// now.
    fn follow_clock(&self, state: &mut State, now: Timestamp) {
        let interval = state.interval;
        for p in &self.providers {
            let Some(rt) = state.runtime.get_mut(p.id()) else { continue };
            if rt.last_attempt.is_some_and(|t| t > now) {
                rt.last_attempt = Some(now);
                let next = after(now, Self::interval_for(p.as_ref(), interval));
                rt.next_due = rt.next_due.map(|due| due.min(next));
            }
        }
    }

    /// Run `tick` forever. Abort the task to stop. A step still waiting for a
    /// slow vendor does not hold up the next one.
    pub async fn run(self: Arc<Self>) {
        let mut steps = JoinSet::new();
        loop {
            let poller = Arc::clone(&self);
            steps.spawn(async move { poller.tick().await });
            while steps.try_join_next().is_some() {}
            let _ = tokio::time::timeout(TICK, self.wake.notified()).await;
        }
    }

    /// Manual refresh from the UI, rate-limited per provider.
    pub async fn refresh(&self, id: &str) -> Result<ProviderView, PollerError> {
        let now = self.clock.now().timestamp();
        {
            let state = self.lock();
            let rt = state.runtime.get(id).ok_or(PollerError::UnknownProvider)?;
            if !rt.has_key {
                return Err(PollerError::NoKey);
            }
            if rt.in_flight {
                return Err(PollerError::Busy);
            }
            if rt.last_attempt.is_some_and(|t| after(t, MANUAL_COOLDOWN) > now) {
                return Err(PollerError::TooSoon);
            }
        }
        self.poll_one(id).await
    }

    async fn poll_one(&self, id: &str) -> Result<ProviderView, PollerError> {
        let provider = Arc::clone(self.provider(id).ok_or(PollerError::UnknownProvider)?);
        let id = provider.id();
        let started = self.clock.now().timestamp();
        let (generation, config) = {
            let mut state = self.lock();
            let config = state.config.get(id).cloned();
            let rt = state.runtime.get_mut(id).ok_or(PollerError::UnknownProvider)?;
            if rt.in_flight {
                return Err(PollerError::Busy);
            }
            rt.in_flight = true;
            rt.last_attempt = Some(started);
            (rt.generation, config)
        };

        let store = Arc::clone(&self.keystore);
        let key = tokio::task::spawn_blocking(move || store.get(id))
            .await
            .unwrap_or_else(|_| Err(KeystoreError::Failure("keystore task failed".into())));

        let outcome: Result<Snapshot, LastError> = match key {
            Ok(Some(key)) => {
                let fetched = provider.fetch(&key, config.as_deref(), &self.http.only(id)).await;
                without_key_material(fetched, &key).map_err(LastError::Provider)
            }
            Ok(None) => Err(LastError::Keystore(KeystoreError::Failure("no key is stored".into()))),
            Err(e) => Err(LastError::Keystore(e)),
        };
        // `key` was moved into the match arm and is dropped (and zeroized) here.

        let finished = self.clock.now().timestamp();
        {
            let mut state = self.lock();
            if state.runtime.get(id).is_some_and(|rt| rt.generation != generation) {
                // The key was saved or forgotten while this request was out.
                // The result belongs to the old key, and the reset runtime
                // owns `in_flight` now, so leave everything as it is.
                drop(state);
                return self.view_of(id).ok_or(PollerError::UnknownProvider);
            }
            let interval = Self::interval_for(provider.as_ref(), state.interval);
            let enabled = state.enabled.iter().any(|e| e == id);
            let rt = state.runtime.get_mut(id).ok_or(PollerError::UnknownProvider)?;
            rt.in_flight = false;
            match outcome {
                Ok(snapshot) => {
                    rt.history.push_back(snapshot);
                    while rt.history.len() > HISTORY_CAP {
                        rt.history.pop_front();
                    }
                    rt.last_success = Some(finished);
                    rt.last_error = None;
                    rt.failures = 0;
                    rt.next_due = Some(after(finished, interval));
                }
                Err(err) => {
                    rt.failures = rt.failures.saturating_add(1);
                    let backoff = interval
                        .saturating_mul(1u32 << rt.failures.saturating_sub(1).min(16))
                        .min(MAX_BACKOFF.max(interval));
                    rt.next_due = match &err {
                        // Wait for a new key or a manual refresh.
                        e if e.stops_polling() => None,
                        LastError::Keystore(KeystoreError::Failure(m)) if m == "no key is stored" => {
                            rt.has_key = false;
                            None
                        }
                        LastError::Provider(ProviderError::RateLimited { retry_after, .. }) => {
                            Some(after(finished, retry_after.unwrap_or(backoff).max(backoff)))
                        }
                        _ => Some(after(finished, backoff)),
                    };
                    tracing::warn!(provider = id, kind = ?error_kind(&err), "poll failed");
                    rt.last_error = Some(err);
                }
            }
            if !enabled {
                rt.next_due = None;
            }
        }
        self.emit(id);
        self.view_of(id).ok_or(PollerError::UnknownProvider)
    }
}

fn error_kind(e: &LastError) -> &'static str {
    match e {
        LastError::Provider(p) => p.kind(),
        LastError::Keystore(_) => "keystore",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use jiff::Zoned;
    use secrecy::{ExposeSecret, SecretString};

    use super::*;
    use crate::keystore::memory::MemoryKeyStore;
    use crate::wipe::FakeClock;

    struct Mock {
        calls: AtomicUsize,
        result: Mutex<Result<u64, ProviderError>>,
    }

    impl Mock {
        fn new(result: Result<u64, ProviderError>) -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
                result: Mutex::new(result),
            })
        }
    }

    #[async_trait]
    impl Provider for Mock {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn display_name(&self) -> &'static str {
            "Mock"
        }
        fn docs_url(&self) -> &'static str {
            "https://example.com/docs"
        }
        fn endpoint(&self) -> &'static str {
            "https://example.com/usage"
        }
        fn allowed_host(&self) -> &'static str {
            "example.com"
        }
        fn unit(&self) -> Unit {
            Unit::Credits
        }
        fn category(&self) -> Category {
            Category::Data
        }
        fn min_poll_interval(&self) -> Duration {
            Duration::from_secs(60)
        }
        async fn fetch(&self, key: &SecretString, _config: Option<&str>, _http: &Http) -> Result<Snapshot, ProviderError> {
            assert_eq!(key.expose_secret(), "mock-key-123");
            let n = self.calls.fetch_add(1, Ordering::SeqCst) as u64;
            let result = self.result.lock().unwrap().clone();
            result.map(|base| Snapshot {
                taken_at: Timestamp::UNIX_EPOCH,
                remaining: Some(base - n),
                limit: Some(base),
                period_end: None,
                spent: None,
                spend_per_hour: None,
                unit: None,
                extra: vec![],
            })
        }
    }

    struct Harness {
        poller: Arc<Poller>,
        mock: Arc<Mock>,
        clock: Arc<FakeClock>,
        emitted: Arc<Mutex<Vec<ProviderView>>>,
    }

    async fn harness(result: Result<u64, ProviderError>, enabled: bool, with_key: bool) -> Harness {
        let mock = Mock::new(result);
        let store = Arc::new(MemoryKeyStore::default());
        if with_key {
            store.set("mock", &SecretString::from("mock-key-123".to_owned())).unwrap();
        }
        let clock = Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap()));
        let emitted = Arc::new(Mutex::new(Vec::new()));
        let sink_store = Arc::clone(&emitted);
        let settings = Settings {
            poll_interval_secs: 300,
            enabled: if enabled { vec!["mock".into()] } else { vec![] },
            ..Settings::default()
        };
        let poller = Poller::new(
            vec![mock.clone() as Arc<dyn Provider>],
            store,
            Http::new().unwrap(),
            clock.clone(),
            Arc::new(move |v: &ProviderView| sink_store.lock().unwrap().push(v.clone())),
            &settings,
        );
        poller.load_key_presence().await;
        poller.apply_settings(&settings);
        Harness {
            poller,
            mock,
            clock,
            emitted,
        }
    }

    fn advance(clock: &FakeClock, secs: i64) {
        let next = clock.now().checked_add(SignedDuration::from_secs(secs)).unwrap();
        clock.set(next);
    }

    #[tokio::test]
    async fn polls_enabled_provider_and_records_history() {
        let h = harness(Ok(1000), true, true).await;
        h.poller.tick().await;
        let v = h.poller.view_of("mock").unwrap();
        assert_eq!(v.latest.as_ref().unwrap().remaining, Some(1000));
        assert_eq!(v.history.len(), 1);
        assert!(h.emitted.lock().unwrap().iter().any(|e| e.latest.is_some()));
        // Not due again until the interval passes.
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 1);
        advance(&h.clock, 300);
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_new_key_is_checked_at_once_and_once() {
        let h = harness(Ok(1000), false, true).await;
        let running = tokio::spawn(Arc::clone(&h.poller).run());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 0);
        // The order in which the window saves a key.
        h.poller.key_saved("mock");
        h.poller.apply_settings(&Settings {
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        let read = async {
            while h.poller.view_of("mock").unwrap().latest.is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(TICK / 3, read).await.expect("waited for the next tick");
        // Later settings changes ring the bell too and must not poll again.
        h.poller.apply_settings(&Settings {
            enabled: vec!["mock".into()],
            poll_interval_secs: 900,
            ..Settings::default()
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        running.abort();
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_setting_that_changes_no_card_sends_nothing() {
        let h = harness(Ok(10), true, true).await;
        h.emitted.lock().unwrap().clear();
        let settings = |theme, poll_interval_secs| Settings {
            poll_interval_secs,
            enabled: vec!["mock".into()],
            pinned: vec!["mock".into()],
            theme,
            ..Settings::default()
        };
        h.poller.apply_settings(&settings(crate::settings::Theme::Dark, 300));
        assert!(h.emitted.lock().unwrap().is_empty());
        h.poller.apply_settings(&settings(crate::settings::Theme::Dark, 900));
        assert_eq!(h.emitted.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_slow_vendor_does_not_hold_up_the_next_step() {
        let (poller, provider, _, settings) = scripted("mock-key-123", true, |_, _| Ok(Snapshot::at(Timestamp::UNIX_EPOCH)));
        poller.load_key_presence().await;
        poller.apply_settings(&settings);
        let running = tokio::spawn(Arc::clone(&poller).run());
        provider.entered.notified().await;
        // The first answer is still out. A new key is asked about all the same.
        poller.key_saved("mock");
        poller.apply_settings(&settings);
        tokio::time::timeout(TICK / 3, provider.entered.notified())
            .await
            .expect("waited for the slow answer");
        running.abort();
    }

    #[tokio::test]
    async fn disabled_or_keyless_providers_are_not_polled() {
        let h = harness(Ok(10), false, true).await;
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 0);
        let h = harness(Ok(10), true, false).await;
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 0);
        assert!(!h.poller.view_of("mock").unwrap().has_key);
    }

    #[tokio::test]
    async fn history_is_capped() {
        let h = harness(Ok(100_000), true, true).await;
        // 60 s spacing keeps all samples on one date, so no midnight wipe.
        h.poller.apply_settings(&Settings {
            poll_interval_secs: 60,
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        for _ in 0..(HISTORY_CAP + 10) {
            h.poller.tick().await;
            advance(&h.clock, 60);
        }
        assert_eq!(h.poller.view_of("mock").unwrap().history.len(), HISTORY_CAP);
    }

    #[tokio::test]
    async fn midnight_wipes_history_with_injected_clock() {
        let h = harness(Ok(500), true, true).await;
        h.clock.set("2026-10-16T23:58:00+00:00[UTC]".parse().unwrap());
        h.poller.tick().await;
        assert_eq!(h.poller.view_of("mock").unwrap().history.len(), 1);
        // One minute later: same date, nothing due, history kept.
        h.clock.set("2026-10-16T23:59:00+00:00[UTC]".parse().unwrap());
        h.poller.tick().await;
        assert_eq!(h.poller.view_of("mock").unwrap().history.len(), 1);
        // Past midnight: history is wiped before anything else happens.
        h.emitted.lock().unwrap().clear();
        h.clock.set("2026-10-17T00:00:01+00:00[UTC]".parse().unwrap());
        h.poller.tick().await;
        let emitted = h.emitted.lock().unwrap();
        assert!(
            emitted.iter().any(|v| v.history.is_empty() && v.latest.is_none()),
            "a wiped view was emitted"
        );
    }

    #[tokio::test]
    async fn wipe_now_clears_but_keeps_key() {
        let h = harness(Ok(500), true, true).await;
        h.poller.tick().await;
        h.poller.wipe();
        let v = h.poller.view_of("mock").unwrap();
        assert!(v.history.is_empty() && v.latest.is_none() && v.has_key);
    }

    #[tokio::test]
    async fn unauthorized_stops_polling_until_new_key() {
        let h = harness(Err(ProviderError::Unauthorized), true, true).await;
        h.poller.tick().await;
        let v = h.poller.view_of("mock").unwrap();
        assert_eq!(v.error.unwrap().kind, "unauthorized");
        assert_eq!(v.next_poll_ms, None);
        advance(&h.clock, 3600);
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 1);
        h.poller.key_saved("mock");
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn transport_errors_back_off() {
        let h = harness(Err(ProviderError::Transport("timed out".into())), true, true).await;
        h.poller.tick().await;
        let first = h.poller.view_of("mock").unwrap().next_poll_ms.unwrap();
        advance(&h.clock, 300);
        h.poller.tick().await;
        let second = h.poller.view_of("mock").unwrap().next_poll_ms.unwrap();
        let start = "2026-10-16T12:00:00Z".parse::<Timestamp>().unwrap().as_millisecond();
        assert_eq!(first - start, 300_000);
        assert_eq!(second - (start + 300_000), 600_000);
    }

    #[tokio::test]
    async fn a_shorter_interval_takes_effect_from_the_last_poll() {
        let h = harness(Ok(1000), true, true).await;
        h.poller.apply_settings(&Settings {
            poll_interval_secs: 3600,
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 1);
        // Two minutes in, the user drops the interval to one minute.
        advance(&h.clock, 120);
        h.poller.apply_settings(&Settings {
            poll_interval_secs: 60,
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        let due = h.poller.view_of("mock").unwrap().next_poll_ms.unwrap();
        let start = "2026-10-16T12:00:00Z".parse::<Timestamp>().unwrap().as_millisecond();
        assert_eq!(due - start, 60_000, "due one minute after the last poll, not an hour");
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 2);
        // A longer interval pushes the next poll out from the last one.
        h.poller.apply_settings(&Settings {
            poll_interval_secs: 3600,
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        advance(&h.clock, 120);
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 2);
        advance(&h.clock, 3600);
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_shorter_interval_does_not_cut_backoff_short() {
        let h = harness(Err(ProviderError::Transport("timed out".into())), true, true).await;
        h.poller.tick().await;
        advance(&h.clock, 300);
        h.poller.tick().await;
        // Two failures: the next attempt is 600 s out. Shortening the interval leaves it.
        let before = h.poller.view_of("mock").unwrap().next_poll_ms;
        h.poller.apply_settings(&Settings {
            poll_interval_secs: 60,
            enabled: vec!["mock".into()],
            ..Settings::default()
        });
        assert_eq!(h.poller.view_of("mock").unwrap().next_poll_ms, before);
    }

    /// Two providers that each block until released. If `tick` polled them
    /// one after the other, the first would have to finish before the second
    /// started, and the test would deadlock waiting for both to enter.
    #[tokio::test]
    async fn due_providers_are_polled_at_the_same_time() {
        struct Slow {
            id: &'static str,
            entered: tokio::sync::Notify,
            release: tokio::sync::Notify,
        }

        #[async_trait]
        impl Provider for Slow {
            fn id(&self) -> &'static str {
                self.id
            }
            fn display_name(&self) -> &'static str {
                "Slow"
            }
            fn docs_url(&self) -> &'static str {
                "https://example.com/docs"
            }
            fn endpoint(&self) -> &'static str {
                "https://example.com/usage"
            }
            fn allowed_host(&self) -> &'static str {
                "example.com"
            }
            fn unit(&self) -> Unit {
                Unit::Credits
            }
            fn category(&self) -> Category {
                Category::Data
            }
            fn min_poll_interval(&self) -> Duration {
                Duration::from_secs(60)
            }
            async fn fetch(&self, _key: &SecretString, _config: Option<&str>, _http: &Http) -> Result<Snapshot, ProviderError> {
                self.entered.notify_one();
                self.release.notified().await;
                Ok(Snapshot {
                    taken_at: Timestamp::UNIX_EPOCH,
                    remaining: Some(1),
                    limit: None,
                    period_end: None,
                    spent: None,
                    spend_per_hour: None,
                    unit: None,
                    extra: vec![],
                })
            }
        }

        let slow = |id| {
            Arc::new(Slow {
                id,
                entered: tokio::sync::Notify::new(),
                release: tokio::sync::Notify::new(),
            })
        };
        let (a, b) = (slow("a"), slow("b"));
        let store = Arc::new(MemoryKeyStore::default());
        for id in ["a", "b"] {
            store.set(id, &SecretString::from("k".to_owned())).unwrap();
        }
        let settings = Settings {
            enabled: vec!["a".into(), "b".into()],
            ..Settings::default()
        };
        let poller = Poller::new(
            vec![a.clone() as Arc<dyn Provider>, b.clone() as Arc<dyn Provider>],
            store,
            Http::new().unwrap(),
            Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap())),
            Arc::new(|_: &ProviderView| {}),
            &settings,
        );
        poller.load_key_presence().await;
        poller.apply_settings(&settings);

        let ticking = tokio::spawn({
            let poller = Arc::clone(&poller);
            async move { poller.tick().await }
        });
        let both_entered = async {
            a.entered.notified().await;
            b.entered.notified().await;
        };
        tokio::time::timeout(Duration::from_secs(5), both_entered)
            .await
            .expect("both providers should be in flight before either is released");
        assert_eq!(poller.refresh("a").await, Err(PollerError::Busy));
        a.release.notify_one();
        b.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), ticking)
            .await
            .expect("tick finishes")
            .unwrap();
        for id in ["a", "b"] {
            let v = poller.view_of(id).unwrap();
            assert_eq!(v.latest.as_ref().map(|s| s.remaining), Some(Some(1)), "{id}");
            assert!(v.next_poll_ms.is_some(), "{id} is scheduled again");
        }
    }

    #[tokio::test]
    async fn manual_refresh_has_cooldown() {
        let h = harness(Ok(50), true, true).await;
        h.poller.refresh("mock").await.unwrap();
        assert_eq!(h.poller.refresh("mock").await, Err(PollerError::TooSoon));
        advance(&h.clock, 61);
        assert!(h.poller.refresh("mock").await.is_ok());
        assert_eq!(h.poller.refresh("nope").await, Err(PollerError::UnknownProvider));
    }

    /// Blocks in `fetch` until released, then rejects the key.
    struct Gated {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }

    #[async_trait]
    impl Provider for Gated {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn display_name(&self) -> &'static str {
            "Mock"
        }
        fn docs_url(&self) -> &'static str {
            "https://example.com/docs"
        }
        fn endpoint(&self) -> &'static str {
            "https://example.com/usage"
        }
        fn allowed_host(&self) -> &'static str {
            "example.com"
        }
        fn unit(&self) -> Unit {
            Unit::Credits
        }
        fn category(&self) -> Category {
            Category::Data
        }
        fn min_poll_interval(&self) -> Duration {
            Duration::from_secs(60)
        }
        async fn fetch(&self, _key: &SecretString, _config: Option<&str>, _http: &Http) -> Result<Snapshot, ProviderError> {
            self.entered.notify_one();
            self.release.notified().await;
            Err(ProviderError::Unauthorized)
        }
    }

    #[tokio::test]
    async fn result_for_a_replaced_key_is_discarded() {
        let gate = Arc::new(Gated {
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let store = Arc::new(MemoryKeyStore::default());
        store.set("mock", &SecretString::from("old-key".to_owned())).unwrap();
        let settings = Settings {
            enabled: vec!["mock".into()],
            ..Settings::default()
        };
        let poller = Poller::new(
            vec![gate.clone() as Arc<dyn Provider>],
            store,
            Http::new().unwrap(),
            Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap())),
            Arc::new(|_: &ProviderView| {}),
            &settings,
        );
        poller.load_key_presence().await;
        let p = Arc::clone(&poller);
        let task = tokio::spawn(async move { p.refresh("mock").await });
        gate.entered.notified().await;
        // The user saves a new key while the old key's request is out.
        poller.key_saved("mock");
        gate.release.notify_one();
        task.await.unwrap().unwrap();
        let v = poller.view_of("mock").unwrap();
        assert!(v.error.is_none(), "old key's rejection leaked onto the new key: {:?}", v.error);
        assert!(v.next_poll_ms.is_some(), "the new key must still be polled");
    }

    #[tokio::test]
    async fn views_never_contain_the_key() {
        let h = harness(Ok(50), true, true).await;
        h.poller.tick().await;
        let json = serde_json::to_string(&h.poller.views()).unwrap();
        assert!(!json.contains("mock-key-123"));
    }

    /// Save and forget a key for every real provider, the way the two commands
    /// do it. No request goes out.
    #[tokio::test]
    async fn every_provider_lets_go_of_its_key() {
        let providers = crate::providers::registry();
        let ids: Vec<&'static str> = providers.iter().map(|p| p.id()).collect();
        let store = Arc::new(MemoryKeyStore::default());
        let poller = Poller::new(
            providers,
            store.clone(),
            Http::new().unwrap(),
            Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap())),
            Arc::new(|_: &ProviderView| {}),
            &Settings::default(),
        );
        for id in ids {
            store.set(id, &SecretString::from("key-0123456789".to_owned())).unwrap();
            poller.key_saved(id);
            assert!(poller.view_of(id).unwrap().has_key, "{id}");
            store.delete(id).unwrap();
            poller.key_forgotten(id);
            assert!(!poller.view_of(id).unwrap().has_key, "{id}");
            assert!(store.get(id).unwrap().is_none(), "{id}");
        }
    }

    /// Answers with whatever `reply` makes of the key and the config, after
    /// waiting on `gate` when there is one.
    struct Scripted {
        reply: Reply,
        entered: tokio::sync::Notify,
        gate: Option<tokio::sync::Notify>,
    }

    #[async_trait]
    impl Provider for Scripted {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn display_name(&self) -> &'static str {
            "Mock"
        }
        fn docs_url(&self) -> &'static str {
            "https://example.com/docs"
        }
        fn endpoint(&self) -> &'static str {
            "https://example.com/usage"
        }
        fn allowed_host(&self) -> &'static str {
            "example.com"
        }
        fn unit(&self) -> Unit {
            Unit::Credits
        }
        fn category(&self) -> Category {
            Category::Data
        }
        fn min_poll_interval(&self) -> Duration {
            Duration::from_secs(60)
        }
        async fn fetch(&self, key: &SecretString, config: Option<&str>, _http: &Http) -> Result<Snapshot, ProviderError> {
            self.entered.notify_one();
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            (self.reply)(key.expose_secret(), config)
        }
    }

    type Reply = fn(&str, Option<&str>) -> Result<Snapshot, ProviderError>;

    struct LockedStore(AtomicUsize);

    impl KeyStore for LockedStore {
        fn set(&self, _: &str, _: &SecretString) -> Result<(), KeystoreError> {
            Err(KeystoreError::Unavailable("locked".into()))
        }
        fn get(&self, _: &str) -> Result<Option<SecretString>, KeystoreError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(KeystoreError::Unavailable("locked".into()))
        }
        fn delete(&self, _: &str) -> Result<(), KeystoreError> {
            Err(KeystoreError::Unavailable("locked".into()))
        }
    }

    fn scripted(key: &str, gated: bool, reply: Reply) -> (Arc<Poller>, Arc<Scripted>, Arc<FakeClock>, Settings) {
        let provider = Arc::new(Scripted {
            reply,
            entered: tokio::sync::Notify::new(),
            gate: gated.then(tokio::sync::Notify::new),
        });
        let store = Arc::new(MemoryKeyStore::default());
        store.set("mock", &SecretString::from(key.to_owned())).unwrap();
        let clock = Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap()));
        let settings = Settings {
            enabled: vec!["mock".into()],
            ..Settings::default()
        };
        let poller = Poller::new(
            vec![provider.clone() as Arc<dyn Provider>],
            store,
            Http::new().unwrap(),
            clock.clone(),
            Arc::new(|_: &ProviderView| {}),
            &settings,
        );
        (poller, provider, clock, settings)
    }

    #[tokio::test]
    async fn a_key_the_vendor_echoes_never_reaches_the_window() {
        // Short and all letters, so no key-shape rule would catch it.
        const KEY: &str = "plainwordkey";
        let replies: [Reply; 3] = [
            |k, _| {
                let mut s = Snapshot::at(Timestamp::UNIX_EPOCH);
                s.extra.push(("Plan".into(), format!("Pro ({k})")));
                s.extra.push((k.to_owned(), "1".into()));
                Ok(s)
            },
            |k, _| Err(ProviderError::Vendor(format!("no account for {k}"))),
            |k, _| {
                Err(ProviderError::RateLimited {
                    retry_after: None,
                    message: Some(format!("slow down, {}", k.to_uppercase())),
                })
            },
        ];
        for reply in replies {
            let (poller, _, _, settings) = scripted(KEY, false, reply);
            poller.load_key_presence().await;
            poller.apply_settings(&settings);
            poller.tick().await;
            let json = serde_json::to_string(&poller.views()).unwrap().to_ascii_lowercase();
            assert!(!json.contains(KEY), "{json}");
        }
    }

    #[tokio::test]
    async fn vendor_extras_are_cleaned_and_capped() {
        let (poller, _, _, settings) = scripted("mock-key-123", false, |_, _| {
            let mut s = Snapshot::at(Timestamp::UNIX_EPOCH);
            s.extra.push(("Plan".into(), format!("a\u{202e}b\n{}", "x".repeat(5000))));
            for n in 0..500 {
                s.extra.push((format!("row {n}"), "1".into()));
            }
            Ok(s)
        });
        poller.load_key_presence().await;
        poller.apply_settings(&settings);
        poller.tick().await;
        let extra = poller.view_of("mock").unwrap().latest.unwrap().extra;
        assert!(extra.len() <= 40, "{} rows", extra.len());
        assert!(
            extra[0].1.starts_with("ab x") && extra[0].1.chars().count() <= 121,
            "{}",
            extra[0].1
        );
    }

    #[tokio::test]
    async fn a_result_for_the_old_config_is_discarded() {
        let (poller, provider, _, mut settings) = scripted("mock-key-123", true, |_, config| {
            let mut s = Snapshot::at(Timestamp::UNIX_EPOCH);
            s.remaining = Some(if config == Some("new") { 2 } else { 1 });
            Ok(s)
        });
        settings.provider_config.insert("mock".into(), "old".into());
        poller.load_key_presence().await;
        poller.apply_settings(&settings);
        let p = Arc::clone(&poller);
        let first = tokio::spawn(async move { p.tick().await });
        provider.entered.notified().await;
        settings.provider_config.insert("mock".into(), "new".into());
        poller.apply_settings(&settings);
        poller.config_changed("mock");
        provider.gate.as_ref().unwrap().notify_one();
        first.await.unwrap();
        let v = poller.view_of("mock").unwrap();
        assert!(
            v.latest.is_none() && v.history.is_empty(),
            "the old project's reading was kept: {:?}",
            v.latest
        );
        assert!(v.next_poll_ms.is_some());
        provider.gate.as_ref().unwrap().notify_one();
        poller.tick().await;
        assert_eq!(poller.view_of("mock").unwrap().latest.unwrap().remaining, Some(2));
    }

    #[tokio::test]
    async fn a_rejected_key_still_says_so_after_midnight() {
        let h = harness(Err(ProviderError::Unauthorized), true, true).await;
        h.poller.tick().await;
        h.clock.set("2026-10-17T00:00:01+00:00[UTC]".parse().unwrap());
        h.poller.tick().await;
        assert_eq!(h.poller.view_of("mock").unwrap().error.map(|e| e.kind), Some("unauthorized"));
    }

    #[tokio::test]
    async fn a_locked_store_at_startup_shows_an_error_and_is_tried_again() {
        let store = Arc::new(LockedStore(AtomicUsize::new(0)));
        let settings = Settings {
            enabled: vec!["mock".into()],
            ..Settings::default()
        };
        let clock = Arc::new(FakeClock::new("2026-10-16T12:00:00+00:00[UTC]".parse::<Zoned>().unwrap()));
        let poller = Poller::new(
            vec![Mock::new(Ok(1)) as Arc<dyn Provider>],
            store.clone(),
            Http::new().unwrap(),
            clock.clone(),
            Arc::new(|_: &ProviderView| {}),
            &settings,
        );
        assert!(!poller.keys_known(), "no key was reported before the store was asked");
        poller.load_key_presence().await;
        assert!(poller.keys_known());
        poller.apply_settings(&settings);
        let v = poller.view_of("mock").unwrap();
        assert!(v.has_key, "a locked store was shown as \"no key saved\"");
        assert_eq!(v.error.unwrap().kind, "keystore");
        let before = store.0.load(Ordering::SeqCst);
        poller.tick().await;
        advance(&clock, 3600);
        poller.tick().await;
        assert!(store.0.load(Ordering::SeqCst) > before, "the store was never tried again");
    }

    #[tokio::test]
    async fn setting_the_clock_back_does_not_stop_polling() {
        let h = harness(Ok(1000), true, true).await;
        h.poller.tick().await;
        advance(&h.clock, -6 * 3600);
        h.poller.tick().await;
        advance(&h.clock, 300);
        h.poller.tick().await;
        assert_eq!(h.mock.calls.load(Ordering::SeqCst), 2);
    }
}
