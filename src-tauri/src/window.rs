//! The main window is created in code, not in `tauri.conf.json`, so its
//! webview storage can be made ephemeral.
//!
//! On macOS and Windows the webview runs in incognito mode, which gives it a
//! non-persistent website data store. TODO(verify): the non-persistent store
//! on macOS and Windows; WebView2 still creates its user data folder
//! (docs/FOLLOWUPS.md).
//!
//! On Linux, WebKitGTK writes `hsts-storage.sqlite`, cache and storage salts
//! into its base data directory whether or not incognito is on (observed
//! 2026-10-16 with WebKitGTK 4.1), so the whole base directory is a
//! per-launch folder in `$XDG_RUNTIME_DIR` (a user-only tmpfs cleared at
//! logout), or in the temp folder when there is none, that only this user can
//! open and that is removed when the app exits. Incognito is left off there: it adds
//! nothing on top of a throwaway directory, and wry 0.57 disables WebKit
//! automation for incognito contexts, which would make the WebDriver
//! end-to-end test impossible.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use mr_usage_core::placement::{Area, first, place};
use mr_usage_core::settings::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowGeometry};
use tauri::{App, AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, Window};

use crate::commands::AppState;

/// The per-launch webview data folder, if one was created.
pub struct EphemeralDir(pub Option<PathBuf>);

/// Windows places windows in physical pixels and scales each screen on its own.
/// macOS and Linux place them in logical ones.
const PHYSICAL_POSITIONS: bool = cfg!(windows);

/// Create the window where it was last closed, on the screens connected now
/// (`placement` has the rules). A window that was snapped comes back at that
/// size and place. Full screen is never restored: the user leaves it with the
/// same button they entered with, and reopening into it is a surprise.
/// Maximized is.
pub fn create_main(app: &mut App, saved: Option<WindowGeometry>) -> tauri::Result<()> {
    let areas = work_areas(app);
    let spot = saved.map_or_else(|| first(&areas), |g| place(g, &areas));
    let maximized = saved.is_some_and(|g| g.maximized);
    // The builder only takes logical positions, which can mean two places when
    // Windows scales screens differently. There the window is moved after it
    // is made, and shown then. Without a place to go back to it shows at once,
    // because the very first start can take the webview several seconds.
    let move_first = PHYSICAL_POSITIONS && (spot.at.is_some() || maximized);
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Mr. Usage")
        .inner_size(spot.width, spot.height)
        .min_inner_size(f64::from(MIN_WINDOW_WIDTH), f64::from(MIN_WINDOW_HEIGHT));
    if PHYSICAL_POSITIONS {
        builder = builder.visible(!move_first);
    } else {
        if let Some((x, y)) = spot.at {
            builder = builder.position(x, y);
        }
        builder = builder.maximized(maximized);
    }

    #[cfg(target_os = "linux")]
    let builder = {
        let dir = linux::prepare()?;
        app.manage(EphemeralDir(Some(dir.clone())));
        builder.data_directory(dir)
    };
    #[cfg(not(target_os = "linux"))]
    let builder = {
        app.manage(EphemeralDir(None));
        builder.incognito(true)
    };

    let window = builder.build()?;
    if move_first {
        if let Some((x, y)) = spot.at {
            #[allow(clippy::cast_possible_truncation)]
            log_failure(
                "place",
                window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32)),
            );
            // The size again, because the new screen may have its own scaling.
            log_failure("size", window.set_size(LogicalSize::new(spot.width, spot.height)));
        }
        if maximized {
            log_failure("maximize", window.maximize());
        }
        window.show()?;
    }
    Ok(())
}

fn log_failure(step: &'static str, result: tauri::Result<()>) {
    if let Err(e) = result {
        tracing::warn!(error = %e, step, "could not restore the window");
    }
}

/// The usable part of every connected screen, the main one first. Empty when
/// the system does not say.
fn work_areas(app: &App) -> Vec<Area> {
    let main = app.primary_monitor().ok().flatten().map(|m| *m.position());
    let mut monitors = app.available_monitors().unwrap_or_default();
    monitors.sort_by_key(|m| Some(*m.position()) != main);
    monitors
        .iter()
        .map(|m| {
            let (area, scale) = (m.work_area(), m.scale_factor());
            let unit = if PHYSICAL_POSITIONS { 1.0 } else { scale };
            Area {
                left: f64::from(area.position.x) / unit,
                top: f64::from(area.position.y) / unit,
                width: f64::from(area.size.width) / unit,
                height: f64::from(area.size.height) / unit,
                scale: scale / unit,
            }
        })
        .collect()
}

/// Show the window that is already open, when the app is started a second time.
#[cfg(not(target_os = "macos"))]
pub fn bring_forward(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    for step in [window.unminimize(), window.show(), window.set_focus()] {
        if let Err(e) = step {
            tracing::warn!(error = %e, "could not bring the window forward");
        }
    }
}

/// Called for every resize and move, which can be hundreds a second while the
/// window is dragged. The work is left for `remember_geometry`.
pub fn note_change(window: &Window) {
    if let Some(state) = window.try_state::<AppState>() {
        state.window_changed.store(true, Ordering::Relaxed);
    }
}

/// Record the window's size and position, once for all the changes that came
/// in together. It runs when the event queue is empty, not on the event:
/// Windows reports the move of a window that is being maximized before it
/// says that it is maximized, and the whole screen would be taken for the
/// window's own size.
///
/// Nothing is recorded while the window is minimized (some systems report a
/// far off-screen position then) or full screen. A maximized window keeps the
/// last normal geometry and only sets the flag, so unmaximizing after a
/// restart gives back the earlier size.
pub fn remember_geometry(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    if !state.window_changed.swap(false, Ordering::Relaxed) {
        return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    let (Ok(false), Ok(false), Ok(maximized)) = (window.is_minimized(), window.is_fullscreen(), window.is_maximized()) else {
        return;
    };
    let mut slot = match state.window_geometry.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if maximized {
        if let Some(g) = slot.as_mut() {
            g.maximized = true;
        }
        return;
    }
    let (Ok(size), Ok(position), Ok(scale)) = (window.inner_size(), window.outer_position(), window.scale_factor()) else {
        return;
    };
    // On Linux the new size can arrive before the word that it is full screen.
    let screen = window.current_monitor().ok().flatten().map(|m| *m.size());
    if screen.is_some_and(|s| size.width >= s.width && size.height >= s.height) {
        return;
    }
    let size = size.to_logical::<u32>(scale);
    // On Wayland the size above includes GTK's own title bar and shadow, and
    // the window would grow by them at every start.
    #[cfg(target_os = "linux")]
    let size = match window.gtk_window().map(|w| gtk::prelude::GtkWindowExt::size(&w)) {
        Ok((width, height)) => tauri::LogicalSize::new(width.unsigned_abs(), height.unsigned_abs()),
        Err(_) => size,
    };
    let (x, y) = if PHYSICAL_POSITIONS {
        (position.x, position.y)
    } else {
        position.to_logical::<i32>(scale).into()
    };
    *slot = Some(WindowGeometry {
        x,
        y,
        width: size.width,
        height: size.height,
        maximized: false,
    });
}

/// Persist the remembered geometry with the rest of the settings. Called on
/// exit, after the window is gone, so it reads the recorded value rather
/// than the window.
pub fn save_geometry(state: &AppState) {
    let geometry = match state.window_geometry.lock() {
        Ok(g) => *g,
        Err(poisoned) => *poisoned.into_inner(),
    };
    let Some(geometry) = geometry else { return };
    if let Err(e) = state.update(|s| s.window = Some(geometry)) {
        tracing::warn!(error = %e, "could not save the window geometry");
    }
}

/// Delete the per-launch folder. Called on exit.
pub fn cleanup(handle: &AppHandle) {
    let Some(state) = handle.try_state::<EphemeralDir>() else { return };
    let Some(dir) = &state.0 else { return };
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(error = %e, "could not remove the webview data folder"),
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::hash::{BuildHasher, RandomState};
    use std::io::ErrorKind;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::path::{Path, PathBuf};

    const PREFIX: &str = "mr-usage-webview-";

    #[allow(unsafe_code)]
    fn own_uid() -> u32 {
        // SAFETY: takes nothing, returns a number and cannot fail.
        unsafe { libc::geteuid() }
    }

    fn is_ours(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.uid() == own_uid())
    }

    /// The session's runtime folder, when it is what the XDG specification
    /// promises: ours, and closed to everyone else. Otherwise the shared temp
    /// folder.
    fn base(runtime: Option<PathBuf>) -> PathBuf {
        runtime
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir() && m.uid() == own_uid() && m.mode() & 0o077 == 0))
            .unwrap_or_else(std::env::temp_dir)
    }

    /// Remove folders left by earlier runs that crashed: ours carry the PID
    /// of the process that made them, and a PID with no `/proc` entry is gone.
    fn sweep(base: &Path) {
        let Ok(entries) = std::fs::read_dir(base) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(rest) = name.to_str().and_then(|n| n.strip_prefix(PREFIX)) else {
                continue;
            };
            // Before 1.2 the name ended at the PID.
            let pid = rest.split('-').next().unwrap_or(rest);
            if pid.parse::<u32>().is_ok() && !Path::new("/proc").join(pid).exists() && is_ours(&entry.path()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    pub fn prepare() -> tauri::Result<PathBuf> {
        Ok(prepare_in(&base(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)))?)
    }

    /// A new folder that only this user can open. The random part of the name
    /// keeps another user of a shared temp folder from taking it first, and
    /// `create` refuses a name that is taken, so nothing planted is ever used.
    fn prepare_in(base: &Path) -> std::io::Result<PathBuf> {
        sweep(base);
        let mut tries = 0;
        loop {
            // Each `RandomState` is seeded by the system's random source.
            let random = RandomState::new().hash_one(tries);
            let dir = base.join(format!("{PREFIX}{}-{random:016x}", std::process::id()));
            match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) if e.kind() == ErrorKind::AlreadyExists && tries < 8 => tries += 1,
                Err(e) => return Err(e),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        fn mode(path: &Path, bits: u32) {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).unwrap();
        }

        #[test]
        fn the_folder_is_private_and_a_planted_name_does_not_stop_startup() {
            let base = std::env::temp_dir().join(format!("mr-usage-window-test-{}", std::process::id()));
            std::fs::create_dir_all(&base).unwrap();
            // What another user could prepare for a process id, before 1.2.
            std::fs::write(base.join(format!("{PREFIX}{}", std::process::id())), b"planted").unwrap();
            // A crashed run's folder. No process has this id: the kernel's limit is lower.
            let stale = base.join(format!("{PREFIX}4294967295-00"));
            std::fs::create_dir(&stale).unwrap();
            let (a, b) = (prepare_in(&base).unwrap(), prepare_in(&base).unwrap());
            assert_ne!(a, b);
            assert_eq!(std::fs::metadata(&a).unwrap().mode() & 0o777, 0o700);
            assert!(!stale.exists());
            std::fs::remove_dir_all(&base).unwrap();
        }

        #[test]
        fn a_runtime_folder_open_to_others_is_not_used() {
            let dir = std::env::temp_dir().join(format!("mr-usage-runtime-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            mode(&dir, 0o700);
            assert_eq!(base(Some(dir.clone())), dir);
            mode(&dir, 0o755);
            assert_eq!(base(Some(dir.clone())), std::env::temp_dir());
            assert_eq!(base(None), std::env::temp_dir());
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
