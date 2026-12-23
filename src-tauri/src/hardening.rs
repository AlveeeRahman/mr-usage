//! Process hardening applied before any thread starts: a crash must not write
//! the memory that may hold a key to disk, and other programs of the same user
//! should not be able to look into it by attaching a debugger.

/// Set the core-file limit to zero, so a crash writes no memory image. The
/// hard limit goes too, so nothing later in this process can raise it.
#[cfg(unix)]
#[allow(unsafe_code)]
fn no_core_files() -> bool {
    let zero = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: the pointer is to a stack value that outlives the call.
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &zero) == 0 }
}

/// On Linux, also mark the process non-dumpable, so processes without
/// `CAP_SYS_PTRACE` cannot attach (PR_SET_DUMPABLE(2const),
/// https://man7.org/linux/man-pages/man2/PR_SET_DUMPABLE.2const.html, read
/// 2026-10-16).
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn apply() {
    // SAFETY: prctl takes plain values here and touches no Rust-managed memory.
    let undumpable = unsafe {
        libc::prctl(
            libc::PR_SET_DUMPABLE,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
        )
    } == 0;
    report(no_core_files() && undumpable);
    follow_appimage_runtime();
}

/// On macOS, also refuse debuggers (`PT_DENY_ATTACH`, ptrace(2)). Debug builds
/// leave it out so that `cargo tauri dev` can still be debugged.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn apply() {
    let mut done = no_core_files();
    if cfg!(not(debug_assertions)) {
        // SAFETY: the other arguments are ignored for this request.
        done &= unsafe { libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0) } == 0;
    }
    report(done);
}

/// On Windows, keep the heap, where a key lives while it is in use, out of the
/// crash reports Windows Error Reporting collects (`WerSetFlags`,
/// https://learn.microsoft.com/windows/win32/api/werapi/nf-werapi-wersetflags,
/// read 2026-12-23). An administrator can still turn on full dumps for a
/// program by hand (docs/FOLLOWUPS.md).
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn apply() {
    const WER_FAULT_REPORTING_FLAG_NOHEAP: u32 = 1;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WerSetFlags(flags: u32) -> i32;
    }
    // SAFETY: takes a plain value. Zero is S_OK.
    report(unsafe { WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) } == 0);
}

fn report(done: bool) {
    if !done {
        tracing::warn!("could not turn off every crash dump and debugger path");
    }
}

/// When an AppImage runs in extract-and-run mode (no FUSE), the AppImage
/// runtime stays alive as this process's parent and does not forward signals.
/// `kill <runtime pid>` would then orphan the app. Ask the kernel to send us
/// SIGTERM when that parent dies, so the normal exit path runs. Only applied
/// in that mode: anywhere else the parent is the user's shell or desktop, and
/// tying our lifetime to it would be wrong.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn follow_appimage_runtime() {
    let extracted = std::env::var_os("APPDIR").is_some_and(|dir| dir.to_string_lossy().contains("/appimage_extracted_"));
    if !extracted {
        return;
    }
    // SAFETY: getppid and prctl take plain values and touch no Rust-managed memory.
    let (parent_before, rc, parent_after) = unsafe {
        let before = libc::getppid();
        let rc = libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGTERM as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
        );
        (before, rc, libc::getppid())
    };
    if rc != 0 {
        tracing::warn!(rc, "could not follow the AppImage runtime's lifetime");
    } else if parent_before != parent_after {
        tracing::warn!("the AppImage runtime exited during startup");
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    #[allow(unsafe_code)]
    fn core_files_are_off_afterwards() {
        super::apply();
        let mut limit = libc::rlimit { rlim_cur: 1, rlim_max: 1 };
        // SAFETY: the pointer is to a stack value that outlives the call.
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) }, 0);
        assert_eq!((limit.rlim_cur, limit.rlim_max), (0, 0));
        #[cfg(target_os = "linux")]
        // SAFETY: takes plain values and only reads a flag.
        assert_eq!(unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) }, 0);
    }
}
