//! The commands the frontend may call. Each is listed in `build.rs` and granted
//! by name in `capabilities/main.json`. Errors cross the bridge as plain,
//! already-scrubbed strings.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};

use mr_usage_core::alerts::{Alerts, Watch};
use mr_usage_core::keystore::{self, KeyStore};
use mr_usage_core::net::Http;
use mr_usage_core::poller::{Poller, ProviderView};
use mr_usage_core::providers::RETIRED;
use mr_usage_core::settings::{self, MAX_POLL_SECS, MIN_POLL_SECS, Settings, Theme, View, WindowGeometry};
use mr_usage_core::updates::{self, UpdateCheck};
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;

pub struct AppState {
    /// For the update check. The poller has its own, for the vendors.
    pub updates_http: Http,
    pub poller: Arc<Poller>,
    pub keystore: Arc<dyn KeyStore>,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub watch: Arc<Mutex<Watch>>,
    /// The last size and position the window reported while it was neither
    /// minimized nor full screen. Written to the settings file on exit.
    pub window_geometry: Mutex<Option<WindowGeometry>>,
    /// Set when the window was moved or resized and not yet looked at.
    pub window_changed: AtomicBool,
}

impl AppState {
    fn settings(&self) -> MutexGuard<'_, Settings> {
        match self.settings.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn known_provider(&self, id: &str) -> Result<&'static str, String> {
        self.poller
            .provider_ids()
            .into_iter()
            .find(|known| *known == id)
            .ok_or_else(|| "Unknown provider.".to_owned())
    }

    /// Change settings, tell the poller, then persist them. The poller is
    /// updated while the settings lock is held, so two concurrent updates
    /// (for example two `save_key` calls) cannot reach it in the opposite
    /// order from the one they were saved in.
    ///
    /// The change is applied to this session before the file is written, so
    /// a disk that refuses the write (full, read-only, permissions) does not
    /// leave the window, the poller and the saved key disagreeing with each
    /// other. The error says that only the persistence failed.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let ids = self.poller.provider_ids();
        let mut guard = self.settings();
        let mut next = guard.clone();
        change(&mut next);
        let next = next.sanitized(&ids);
        *guard = next.clone();
        crate::notify::lock(&self.watch).alerts = next.alerts;
        self.poller.apply_settings(&next);
        next.save(&self.settings_path).map_err(|e| {
            tracing::warn!(error = %e, "could not save settings");
            "Applied for this session, but the settings file could not be written.".to_owned()
        })?;
        Ok(next)
    }

    /// Every provider with a key is one the user wants polled: saving a key
    /// turns polling on and only forgetting it turns it off. The settings file
    /// can still disagree (it was deleted, damaged, or never written), and the
    /// card would then wait for a check that never comes. Called once at
    /// startup, when the poller knows which keys exist. It starts from the
    /// settings as they are now, not as they were loaded, because the user may
    /// already have changed something while the credential store was answering.
    pub fn poll_every_stored_key(&self) {
        let keyed = self.poller.keyed_ids();
        let current = self.settings().clone();
        if keyed.iter().all(|id| current.enabled.iter().any(|e| e == id)) {
            self.poller.apply_settings(&current);
            return;
        }
        // A failed write is logged by `update` and changes nothing this session.
        let _ = self.update(|s| s.enabled.extend(keyed.iter().map(|id| (*id).to_owned())));
    }

    /// The key is gone from the store, whatever happens to the settings file,
    /// so the card and its history go first.
    fn after_forget(&self, id: &str) -> Result<(), String> {
        self.poller.key_forgotten(id);
        self.update(|s| s.enabled.retain(|e| e != id)).map(|_| ())
    }

    /// Remove every key this app stored. The cards of the keys that are gone
    /// are cleared even when others could not be removed.
    async fn forget_everything(&self) -> Result<(), String> {
        let ids = self.poller.provider_ids();
        let store = Arc::clone(&self.keystore);
        let retired = RETIRED.iter().map(|(id, _)| *id);
        let accounts: Vec<&str> = ids.iter().copied().chain(retired).collect();
        let left = tokio::task::spawn_blocking(move || keystore::delete_all(store.as_ref(), &accounts))
            .await
            .map_err(|_| "The credential store task failed.".to_owned())?
            .map_err(|e| e.to_string())?;
        let kept = |id: &str| left.iter().any(|(l, _)| l == id);
        for id in ids.iter().filter(|id| !kept(id)) {
            self.poller.key_forgotten(id);
        }
        let saved = self.update(|s| s.enabled.retain(|id| kept(id)));
        if let Some((_, e)) = left.first() {
            let names: Vec<&str> = left.iter().map(|(id, _)| self.name_of(id)).collect();
            return Err(format!("These keys could not be removed: {}. {e}", names.join(", ")));
        }
        saved.map(|_| ())
    }

    fn name_of<'a>(&self, id: &'a str) -> &'a str {
        let retired = || RETIRED.iter().find(|(i, _)| *i == id).map(|(_, name)| *name);
        self.poller.name_of(id).or_else(retired).unwrap_or(id)
    }

    fn change_config(&self, id: &str, value: Option<&str>) -> Result<(), String> {
        let value = match value.filter(|v| !v.trim().is_empty()) {
            Some(v) => Some(settings::clean_config(v).ok_or("That is too long, or holds characters an identifier cannot have.")?),
            None => None,
        };
        let saved = self.update(|s| match value {
            Some(v) => {
                s.provider_config.insert(id.to_owned(), v.to_owned());
            }
            None => {
                s.provider_config.remove(id);
            }
        });
        // The new value is in use from here on even if it could not be written.
        crate::notify::lock(&self.watch).forget(id);
        self.poller.config_changed(id);
        saved.map(|_| ())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub settings: Settings,
    pub store_label: &'static str,
    pub min_poll_secs: u64,
    pub max_poll_secs: u64,
    /// False while the credential store has not answered yet.
    pub keys_known: bool,
}

#[tauri::command]
pub fn list_providers(state: State<'_, AppState>) -> Vec<ProviderView> {
    state.poller.views()
}

/// Store a key. The frontend clears its input as soon as this returns.
#[tauri::command]
pub async fn save_key(state: State<'_, AppState>, provider_id: String, key: SecretString) -> Result<ProviderView, String> {
    let id = state.known_provider(&provider_id)?;
    let key = keystore::normalize_key(key).map_err(|e| e.to_string())?;
    let store = Arc::clone(&state.keystore);
    tokio::task::spawn_blocking(move || store.set(id, &key))
        .await
        .map_err(|_| "The credential store task failed.".to_owned())?
        .map_err(|e| e.to_string())?;
    // It may belong to another account.
    crate::notify::lock(&state.watch).forget(id);
    state.poller.key_saved(id);
    state.update(|s| {
        if !s.enabled.iter().any(|e| e == id) {
            s.enabled.push(id.to_owned());
        }
    })?;
    state.poller.view_of(id).ok_or_else(|| "Unknown provider.".to_owned())
}

#[tauri::command]
pub async fn forget_key(state: State<'_, AppState>, provider_id: String) -> Result<ProviderView, String> {
    let id = state.known_provider(&provider_id)?;
    let store = Arc::clone(&state.keystore);
    tokio::task::spawn_blocking(move || store.delete(id))
        .await
        .map_err(|_| "The credential store task failed.".to_owned())?
        .map_err(|e| e.to_string())?;
    state.after_forget(id)?;
    state.poller.view_of(id).ok_or_else(|| "Unknown provider.".to_owned())
}

/// A masked hint (`••••abcd`) of the stored key, or `None` if there is none.
#[tauri::command]
pub async fn key_hint(state: State<'_, AppState>, provider_id: String) -> Result<Option<String>, String> {
    let id = state.known_provider(&provider_id)?;
    let store = Arc::clone(&state.keystore);
    tokio::task::spawn_blocking(move || store.get(id).map(|k| k.as_ref().map(keystore::hint)))
        .await
        .map_err(|_| "The credential store task failed.".to_owned())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn refresh(state: State<'_, AppState>, provider_id: String) -> Result<ProviderView, String> {
    let id = state.known_provider(&provider_id)?;
    state.poller.refresh(id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsView {
    SettingsView {
        settings: state.settings().clone(),
        store_label: keystore::store_label(),
        min_poll_secs: MIN_POLL_SECS,
        max_poll_secs: MAX_POLL_SECS,
        keys_known: state.poller.keys_known(),
    }
}

#[tauri::command(async)]
pub fn update_settings(state: State<'_, AppState>, poll_interval_secs: u64, theme: Theme, alerts: Alerts) -> Result<SettingsView, String> {
    state.update(|s| {
        s.poll_interval_secs = poll_interval_secs;
        s.theme = theme;
        s.alerts = alerts;
    })?;
    Ok(get_settings(state))
}

/// Which view is open, which cards are pinned and which are folded. Pure
/// layout; the poller is not involved.
#[tauri::command(async)]
pub fn update_layout(
    state: State<'_, AppState>,
    view: View,
    pinned: Vec<String>,
    collapsed: Vec<String>,
    tour_seen: bool,
) -> Result<SettingsView, String> {
    state.update(|s| {
        s.view = view;
        s.pinned = pinned;
        s.collapsed = collapsed;
        s.tour_seen = tour_seen;
    })?;
    Ok(get_settings(state))
}

/// Set or clear a provider's extra identifier (project id, team id, workspace
/// name). Not a key: it is stored in the settings file. The provider is
/// polled again so the new value takes effect at once.
#[tauri::command(async)]
pub fn set_provider_config(state: State<'_, AppState>, provider_id: String, value: Option<String>) -> Result<ProviderView, String> {
    let id = state.known_provider(&provider_id)?;
    state.change_config(id, value.as_deref())?;
    state.poller.view_of(id).ok_or_else(|| "Unknown provider.".to_owned())
}

#[tauri::command]
pub fn wipe_now(state: State<'_, AppState>) {
    state.poller.wipe();
}

/// Remove every key at once, for example before uninstalling. It cannot be
/// undone, so the window asks first and says so in `confirmed`. Every card
/// reports its change through the usual update event.
#[tauri::command]
pub async fn forget_all_keys(state: State<'_, AppState>, confirmed: bool) -> Result<(), String> {
    if !confirmed {
        return Err("Confirm first: this removes every saved key.".into());
    }
    state.forget_everything().await
}

/// Ask GitHub whether there is a newer release. Runs when the user presses the
/// button and at no other time.
#[tauri::command]
pub async fn check_for_updates(state: State<'_, AppState>) -> Result<UpdateCheck, String> {
    updates::check(&state.updates_http).await
}

#[cfg(test)]
mod tests {
    use mr_usage_core::keystore::KeystoreError;
    use mr_usage_core::keystore::memory::MemoryKeyStore;
    use mr_usage_core::providers::registry;
    use mr_usage_core::wipe::SystemClock;

    use super::*;

    /// An app with one saved Firecrawl key and a settings file at `path`.
    async fn app(settings: Settings, path: PathBuf) -> AppState {
        app_with(Arc::new(MemoryKeyStore::default()), settings, path).await
    }

    async fn app_with(store: Arc<dyn KeyStore>, settings: Settings, path: PathBuf) -> AppState {
        store
            .set("firecrawl", &SecretString::from("fc-0123456789abcdef".to_owned()))
            .unwrap();
        let poller = Poller::new(
            registry(),
            store.clone(),
            Http::new().unwrap(),
            Arc::new(SystemClock),
            Arc::new(|_: &ProviderView| {}),
            &settings,
        );
        poller.load_key_presence().await;
        AppState {
            updates_http: Http::new().unwrap(),
            poller,
            keystore: store,
            settings: Mutex::new(settings),
            settings_path: path,
            watch: Arc::default(),
            window_geometry: Mutex::new(None),
            window_changed: AtomicBool::new(false),
        }
    }

    /// No folder can be made under a regular file, so every save fails.
    fn unwritable() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml/settings.json")
    }

    fn polling(id: &str) -> Settings {
        Settings {
            enabled: vec![id.to_owned()],
            ..Settings::default()
        }
    }

    #[tokio::test]
    async fn forgetting_a_key_clears_the_card_even_when_the_disk_refuses() {
        let app = app(polling("firecrawl"), unwritable()).await;
        app.keystore.delete("firecrawl").unwrap();
        assert!(app.after_forget("firecrawl").is_err());
        let v = app.poller.view_of("firecrawl").unwrap();
        assert!(!v.has_key && !v.enabled, "{v:?}");
    }

    /// Keeps the keys it is given, and refuses to delete the Tavily one.
    #[derive(Default)]
    struct KeepsTavily(MemoryKeyStore);

    impl KeyStore for KeepsTavily {
        fn set(&self, account: &str, key: &SecretString) -> Result<(), KeystoreError> {
            self.0.set(account, key)
        }
        fn get(&self, account: &str) -> Result<Option<SecretString>, KeystoreError> {
            self.0.get(account)
        }
        fn delete(&self, account: &str) -> Result<(), KeystoreError> {
            match account {
                "tavily" => Err(KeystoreError::Failure("in use".into())),
                _ => self.0.delete(account),
            }
        }
    }

    #[tokio::test]
    async fn removing_every_key_empties_the_store_and_the_cards() {
        let app = app(polling("firecrawl"), unwritable()).await;
        app.keystore
            .set("tavily", &SecretString::from("tvly-0123456789".to_owned()))
            .unwrap();
        app.poller.key_saved("tavily");
        // Left by an earlier release, and not deleted at the start.
        for (id, _) in RETIRED {
            app.keystore.set(id, &SecretString::from("old-0123456789".to_owned())).unwrap();
        }
        // The settings file cannot be written here. The keys are gone all the same.
        assert!(app.forget_everything().await.unwrap_err().contains("settings file"));
        assert!(app.poller.keyed_ids().is_empty() && app.settings().enabled.is_empty());
        for id in ["firecrawl", "tavily", "elicit", "ibmquantum", "mangools", "xai"] {
            assert!(app.keystore.get(id).unwrap().is_none(), "{id}");
        }
    }

    #[tokio::test]
    async fn a_key_that_could_not_be_removed_keeps_its_card_and_is_named() {
        let store = Arc::new(KeepsTavily::default());
        store.set("tavily", &SecretString::from("tvly-0123456789".to_owned())).unwrap();
        let app = app_with(store, polling("firecrawl"), unwritable()).await;
        app.poll_every_stored_key();
        let e = app.forget_everything().await.unwrap_err();
        assert!(e.contains("Tavily") && e.contains("in use") && !e.contains("Firecrawl"), "{e}");
        assert_eq!(app.poller.keyed_ids(), vec!["tavily"]);
        assert_eq!(app.settings().enabled, vec!["tavily".to_owned()]);
    }

    #[tokio::test]
    async fn a_new_identifier_is_used_even_when_the_disk_refuses() {
        let app = app(polling("firecrawl"), unwritable()).await;
        assert!(app.change_config("firecrawl", Some(" team_1 ")).is_err());
        let v = app.poller.view_of("firecrawl").unwrap();
        assert_eq!(v.config.as_deref(), Some("team_1"));
        assert!(v.next_poll_ms.is_some(), "no poll was planned with the new value");
    }

    #[tokio::test]
    async fn an_identifier_that_cannot_be_stored_is_refused_out_loud() {
        let mut settings = polling("firecrawl");
        settings.provider_config.insert("firecrawl".into(), "team_1".into());
        let app = app(settings, unwritable()).await;
        let e = app.change_config("firecrawl", Some(&"x".repeat(600))).unwrap_err();
        assert!(e.contains("too long"), "{e}");
        assert_eq!(app.settings().provider_config.get("firecrawl").map(String::as_str), Some("team_1"));
    }

    #[tokio::test]
    async fn a_stored_key_is_polled_even_when_the_settings_file_was_lost() {
        let app = app(Settings::default(), unwritable()).await;
        app.poll_every_stored_key();
        let v = app.poller.view_of("firecrawl").unwrap();
        assert!(v.enabled && v.next_poll_ms.is_some(), "{v:?}");
    }

    #[tokio::test]
    async fn startup_does_not_undo_a_change_made_while_it_ran() {
        let app = app(polling("firecrawl"), unwritable()).await;
        let _ = app.update(|s| s.poll_interval_secs = 3600);
        app.poll_every_stored_key();
        assert_eq!(app.poller.view_of("firecrawl").unwrap().poll_interval_secs, 3600);
    }
}
