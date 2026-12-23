//! Notifications that a provider is running out. Off unless the user asks
//! for them. They are sent from here and not from the window, so the window
//! needs no permission for them.
//!
//! A system may keep what it has shown, so the text has the provider's name
//! and nothing that came from the vendor: no amounts, no dates.

use std::sync::{Mutex, MutexGuard};

use mr_usage_core::alerts::Watch;
use mr_usage_core::level::Level;
use mr_usage_core::poller::ProviderView;
use notify_rust::Notification;
use tauri::{AppHandle, Manager};

pub fn lock(watch: &Mutex<Watch>) -> MutexGuard<'_, Watch> {
    match watch.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Look at every change the window is told about, and notify when it is the
/// one that crossed the line.
pub fn update(app: &AppHandle, watch: &Mutex<Watch>, view: &ProviderView) {
    let crossed = {
        let mut watch = lock(watch);
        if !view.has_key {
            watch.forget(view.id);
            return;
        }
        // Nothing to judge by, as in the first hours after midnight. The last
        // answer stands, so the same shortage is not told again every day.
        let Some(level) = view.level else { return };
        watch.see(view.id, level)
    };
    let Some(level) = crossed else { return };
    let title = title(view.display_name, level);
    let app = app.clone();
    // Never on the thread that saw the change: it may hold the settings while
    // the main thread waits for them, and both questions here wait for others.
    std::thread::spawn(move || {
        let focused = |w: tauri::WebviewWindow| w.is_focused().unwrap_or(false);
        // The user is looking at the card.
        if app.get_webview_window("main").is_some_and(focused) {
            return;
        }
        if let Err(e) = show(&title, &app.config().identifier) {
            tracing::warn!(error = %e, "could not show a notification");
        }
    });
}

fn title(name: &str, level: Level) -> String {
    format!("{name} is {}", if level == Level::Critical { "nearly out" } else { "low" })
}

fn show(title: &str, app_id: &str) -> Result<(), notify_rust::error::Error> {
    let mut note = Notification::new();
    note.summary(title).body("Open Mr. Usage to see what is left.");
    #[cfg(target_os = "macos")]
    {
        // Fails when it was already set, which is fine.
        let _ = notify_rust::set_application(app_id);
    }
    #[cfg(windows)]
    note.app_id(app_id);
    #[cfg(target_os = "linux")]
    note.appname("Mr. Usage")
        .icon("mr-usage")
        .hint(notify_rust::Hint::DesktopEntry(app_id.to_owned()));
    let shown = note.show()?;
    // GNOME takes a notification down when the sender leaves the bus, so stay
    // on it until the user or the system closes the notification.
    #[cfg(target_os = "linux")]
    shown.on_close(|_: notify_rust::CloseReason| ());
    #[cfg(not(target_os = "linux"))]
    drop(shown);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_says_which_provider_and_how_bad() {
        assert_eq!(title("SerpApi", Level::Low), "SerpApi is low");
        assert_eq!(title("SerpApi", Level::Critical), "SerpApi is nearly out");
    }
}
