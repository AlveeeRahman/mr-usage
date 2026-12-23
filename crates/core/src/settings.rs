//! The only file the app writes. It must never hold a key, an account email
//! or a usage number; `tests::serialized_settings_hold_no_secrets` enforces it.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::alerts::Alerts;

pub const DEFAULT_POLL_SECS: u64 = 5 * 60;
pub const MIN_POLL_SECS: u64 = 60;
pub const MAX_POLL_SECS: u64 = 24 * 60 * 60;
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// A provider's extra setting is an identifier, never prose. The longest one
/// is an Azure workspace address, which can pass 300 characters.
const MAX_CONFIG_CHARS: usize = 512;
pub const MIN_WINDOW_WIDTH: u32 = 360;
/// Low enough for a quarter of a 1920 by 1080 screen at 200%, title bar and
/// taskbar taken off. A taller minimum makes the window overlap its neighbours
/// when it is snapped.
pub const MIN_WINDOW_HEIGHT: u32 = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Which list the window opens on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    Pinned,
    #[default]
    All,
}

/// Where the window was when the app last quit. The size is in logical pixels.
/// The position is in the system's own coordinates (see `placement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// Fields this version does not know are ignored on load and gone after the
/// next save. 1.0 refuses a file with a field it does not know, so going back
/// to it starts with fresh settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Global poll interval. Each provider is polled no faster than its own floor.
    pub poll_interval_secs: u64,
    /// Provider ids with polling enabled.
    pub enabled: Vec<String>,
    pub theme: Theme,
    #[serde(default)]
    pub alerts: Alerts,
    /// Provider ids shown on the Pinned view, in pin order.
    #[serde(default)]
    pub pinned: Vec<String>,
    /// Provider ids whose card the user folded to its headline.
    #[serde(default)]
    pub collapsed: Vec<String>,
    #[serde(default)]
    pub view: View,
    /// The tour opened once, or the card about it was answered. Missing in a
    /// file from 1.0, whose keys then get the short part about safer keys.
    #[serde(default)]
    pub tour_seen: bool,
    /// One non-secret identifier per provider that needs one (a project id,
    /// a team id, a workspace name), keyed by provider id.
    #[serde(default)]
    pub provider_config: BTreeMap<String, String>,
    #[serde(default)]
    pub window: Option<WindowGeometry>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            poll_interval_secs: DEFAULT_POLL_SECS,
            enabled: Vec::new(),
            theme: Theme::System,
            alerts: Alerts::Off,
            pinned: Vec::new(),
            collapsed: Vec::new(),
            view: View::All,
            tour_seen: false,
            provider_config: BTreeMap::new(),
            window: None,
        }
    }
}

/// The value of a provider's extra setting as it will be stored, or `None`
/// when it cannot be: empty, too long, or holding control characters.
pub fn clean_config(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty() && value.chars().count() <= MAX_CONFIG_CHARS && !value.chars().any(char::is_control)).then_some(value)
}

/// Keep known ids once each, in their first order of appearance.
fn known_once(ids: &mut Vec<String>, known_ids: &[&str]) {
    let mut seen = Vec::new();
    ids.retain(|id| {
        let keep = known_ids.contains(&id.as_str()) && !seen.contains(id);
        if keep {
            seen.push(id.clone());
        }
        keep
    });
}

impl Settings {
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_interval_secs)
    }

    /// Clamp values and drop unknown or duplicate provider ids.
    pub fn sanitized(mut self, known_ids: &[&str]) -> Self {
        self.poll_interval_secs = self.poll_interval_secs.clamp(MIN_POLL_SECS, MAX_POLL_SECS);
        known_once(&mut self.enabled, known_ids);
        known_once(&mut self.pinned, known_ids);
        known_once(&mut self.collapsed, known_ids);
        self.provider_config = self
            .provider_config
            .into_iter()
            .filter(|(id, _)| known_ids.contains(&id.as_str()))
            .filter_map(|(id, value)| clean_config(&value).map(|v| (id, v.to_owned())))
            .collect();
        if let Some(w) = &mut self.window {
            w.width = w.width.max(MIN_WINDOW_WIDTH);
            w.height = w.height.max(MIN_WINDOW_HEIGHT);
        }
        self
    }

    /// Load from disk. A missing, oversized or malformed file yields defaults.
    pub fn load(path: &Path, known_ids: &[&str]) -> Self {
        let parsed = std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_FILE_BYTES)
            .and_then(|_| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok());
        match parsed {
            Some(s) => s.sanitized(known_ids),
            None => Self::default(),
        }
    }

    /// Replace the file without ever leaving a half-written one in its place.
    ///
    /// The new contents go into a temp file next to the target, created
    /// exclusively (so a symlink or leftover planted at that name is refused
    /// rather than followed) and flushed to disk before the rename, so a
    /// crash leaves either the old file or the complete new one. The name
    /// carries the process id and a counter, so two processes cannot stage
    /// onto the same path. On any failure the temp file is removed and the
    /// old file stays as it was.
    ///
    /// On Unix the file and the folder are the owner's alone: a workspace
    /// address or a project id is no key, but it is nobody else's business.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU32, Ordering};

        static STAGED: AtomicU32 = AtomicU32::new(0);

        let dir = path.parent().ok_or_else(|| std::io::Error::other("settings path has no parent"))?;
        let name = path
            .file_name()
            .ok_or_else(|| std::io::Error::other("settings path has no file name"))?;
        let mut folder = std::fs::DirBuilder::new();
        folder.recursive(true);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            folder.mode(0o700);
            options.mode(0o600);
        }
        folder.create(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;

        let mut staged = name.to_os_string();
        staged.push(format!(".{}.{}.tmp", std::process::id(), STAGED.fetch_add(1, Ordering::Relaxed)));
        let tmp = dir.join(staged);
        let written = (|| {
            let mut file = options.open(&tmp)?;
            file.write_all(&json)?;
            file.sync_all()?;
            std::fs::rename(&tmp, path)
        })();
        if written.is_err() {
            // Best effort: the error being reported is the one that matters.
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: &[&str] = &["firecrawl", "serpapi", "tavily"];

    #[test]
    fn serialized_settings_hold_no_secrets() {
        let s = Settings {
            poll_interval_secs: 900,
            enabled: IDS.iter().map(|s| (*s).to_owned()).collect(),
            theme: Theme::Dark,
            alerts: Alerts::Critical,
            pinned: vec!["serpapi".into()],
            collapsed: vec!["tavily".into()],
            view: View::Pinned,
            tour_seen: true,
            provider_config: [("firecrawl".to_owned(), "wrkspc_01".to_owned())].into_iter().collect(),
            window: Some(WindowGeometry {
                x: 10,
                y: 20,
                width: 800,
                height: 600,
                maximized: false,
            }),
        };
        let json = serde_json::to_string(&s).unwrap().to_ascii_lowercase();
        for forbidden in [
            "key",
            "token",
            "secret",
            "password",
            "auth",
            "email",
            "account",
            "remaining",
            "credit",
            "usage",
            "limit",
            "searches",
        ] {
            assert!(!json.contains(forbidden), "settings JSON contains `{forbidden}`: {json}");
        }
    }

    #[test]
    fn unknown_fields_are_ignored_and_never_written_back() {
        // As a newer version, or a hand edit, would leave it.
        let newer = br#"{"pollIntervalSecs":900,"enabled":["serpapi"],"theme":"dark","apiKey":"x",
            "window":{"x":1,"y":2,"width":800,"height":600,"maximized":false,"screen":3}}"#;
        let s: Settings = serde_json::from_slice(newer).unwrap();
        assert_eq!((s.poll_interval_secs, s.theme), (900, Theme::Dark));
        assert_eq!(s.enabled, vec!["serpapi".to_owned()]);
        assert!(!serde_json::to_string(&s).unwrap().contains("apiKey"));
    }

    #[test]
    fn sanitize_clamps_and_filters() {
        let s = Settings {
            poll_interval_secs: 1,
            enabled: vec!["serpapi".into(), "nope".into(), "serpapi".into()],
            theme: Theme::Light,
            pinned: vec!["nope".into(), "tavily".into()],
            collapsed: vec!["tavily".into(), "tavily".into()],
            provider_config: [
                ("serpapi".to_owned(), "  team_1 ".to_owned()),
                ("nope".to_owned(), "x".to_owned()),
                ("tavily".to_owned(), "   ".to_owned()),
                ("firecrawl".to_owned(), "a\nb".to_owned()),
            ]
            .into_iter()
            .collect(),
            window: Some(WindowGeometry {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
                maximized: true,
            }),
            ..Settings::default()
        }
        .sanitized(IDS);
        assert_eq!(s.poll_interval_secs, MIN_POLL_SECS);
        assert_eq!(s.enabled, vec!["serpapi".to_owned()]);
        assert_eq!(s.pinned, vec!["tavily".to_owned()]);
        assert_eq!(s.collapsed, vec!["tavily".to_owned()]);
        assert_eq!(s.provider_config.get("serpapi").map(String::as_str), Some("team_1"));
        assert_eq!(s.provider_config.len(), 1);
        assert_eq!(
            (s.window.unwrap().width, s.window.unwrap().height),
            (MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
        );
    }

    #[test]
    fn a_file_from_before_the_new_fields_still_loads() {
        let old = br#"{"pollIntervalSecs":300,"enabled":["serpapi"],"theme":"system"}"#;
        let s: Settings = serde_json::from_slice(old).unwrap();
        assert_eq!(s.view, View::All);
        assert!(s.pinned.is_empty() && s.window.is_none());
        assert_eq!(s.alerts, Alerts::Off);
    }

    /// A fresh directory per test, removed when the guard drops.
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("mr-usage-settings-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn entries(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = TempDir::new("round-trip");
        let path = dir.0.join("settings.json");
        let s = Settings {
            poll_interval_secs: 600,
            enabled: vec!["tavily".into()],
            theme: Theme::Dark,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path, IDS), s);
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(Settings::load(&path, IDS), Settings::default());
    }

    #[test]
    fn save_replaces_the_file_and_leaves_no_staging_file_behind() {
        let dir = TempDir::new("replace");
        let path = dir.0.join("settings.json");
        let first = Settings {
            poll_interval_secs: 600,
            ..Settings::default()
        };
        let second = Settings {
            poll_interval_secs: 900,
            ..Settings::default()
        };
        first.save(&path).unwrap();
        second.save(&path).unwrap();
        assert_eq!(Settings::load(&path, IDS), second);
        assert_eq!(dir.entries(), vec!["settings.json".to_owned()]);
    }

    #[test]
    fn a_failed_save_keeps_the_old_file_and_cleans_up() {
        let dir = TempDir::new("failed");
        let path = dir.0.join("settings.json");
        let kept = Settings {
            poll_interval_secs: 600,
            ..Settings::default()
        };
        kept.save(&path).unwrap();
        // A non-empty directory at the target name lets the staging file be
        // written in full and then makes the final rename fail.
        let occupied = dir.0.join("occupied.json");
        std::fs::create_dir(&occupied).unwrap();
        std::fs::write(occupied.join("child"), b"").unwrap();
        assert!(Settings::default().save(&occupied).is_err());
        // The earlier file is untouched and the staging file was removed.
        assert_eq!(Settings::load(&path, IDS), kept);
        assert_eq!(dir.entries(), vec!["occupied.json".to_owned(), "settings.json".to_owned()]);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_planted_at_the_staging_name_is_not_followed() {
        let dir = TempDir::new("symlink");
        let path = dir.0.join("settings.json");
        let victim = dir.0.join("victim");
        std::fs::write(&victim, b"untouched").unwrap();
        // The staging name is predictable for a given process and counter, so
        // plant links at the next few candidates.
        for n in 0..8 {
            let link = dir.0.join(format!("settings.json.{}.{n}.tmp", std::process::id()));
            std::os::unix::fs::symlink(&victim, &link).unwrap();
        }
        assert!(
            Settings::default().save(&path).is_err(),
            "an exclusive create must refuse an existing link"
        );
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_settings_file_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("mode");
        let nested = dir.0.join("app");
        let path = nested.join("settings.json");
        Settings::default().save(&path).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&nested), 0o700);
        // A file an older version left readable is tightened by the next save.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        Settings::default().save(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_full_length_azure_workspace_address_is_kept() {
        let address = format!(
            "https://{}.eastus.quantum.azure.com/subscriptions/{}/resourceGroups/{}/providers/Microsoft.Quantum/workspaces/{}",
            "w".repeat(54),
            "0".repeat(36),
            "g".repeat(90),
            "w".repeat(54)
        );
        let s = Settings {
            provider_config: [("serpapi".to_owned(), address.clone())].into_iter().collect(),
            ..Settings::default()
        }
        .sanitized(IDS);
        assert_eq!(s.provider_config.get("serpapi"), Some(&address));
    }
}
