//! What differs between Linux and Windows outside the game itself: where files live, local time,
//! the one-app-per-session lock and handing freed memory back.

use std::{io, path::{Path, PathBuf}};

/// Account data (history, snapshot, trades): ~/.local/share/linuxframe or %LOCALAPPDATA%\LinuxFrame.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let root = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))?;
    #[cfg(windows)]
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(root.join(FOLDER))
}

/// Downloaded data and images: ~/.cache/linuxframe or %LOCALAPPDATA%\LinuxFrame\cache.
pub fn cache_dir() -> PathBuf {
    #[cfg(unix)]
    let root = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
        .map(|root| root.join(FOLDER));
    #[cfg(windows)]
    let root = data_dir().map(|data| data.join("cache"));
    root.unwrap_or_else(|| std::env::temp_dir().join(FOLDER))
}

/// Settings: ~/.config/linuxframe or %APPDATA%\LinuxFrame.
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let root = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))?;
    #[cfg(windows)]
    let root = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(root.join(FOLDER))
}

#[cfg(unix)]
const FOLDER: &str = "linuxframe";
#[cfg(windows)]
const FOLDER: &str = "LinuxFrame";

/// The single-instance lock file.
pub fn lock_path() -> PathBuf {
    #[cfg(unix)]
    return std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join("linuxframe-app.lock");
    #[cfg(windows)]
    return std::env::temp_dir().join("linuxframe-app.lock");
}

/// Hands freed heap back to the system (glibc keeps it otherwise; Windows needs nothing).
pub fn trim_heap() {
    // SAFETY: malloc_trim only releases free memory.
    #[cfg(all(unix, target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Two malloc arenas instead of one per thread (glibc); call before any thread starts.
pub fn limit_arenas() {
    // SAFETY: mallopt only tunes the allocator and runs before any other thread starts.
    #[cfg(unix)]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

/// Local (day, month, hour, minute) of a Unix time.
#[cfg(unix)]
pub fn local_time(seconds: i64) -> Option<(i32, i32, i32, i32)> {
    let time = libc::time_t::try_from(seconds).ok()?;
    // SAFETY: localtime_r only writes the `tm` it is given; a zeroed `tm` is a valid value.
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    let converted = unsafe { libc::localtime_r(&time, &mut parts) };
    (!converted.is_null()).then_some((parts.tm_mday, parts.tm_mon + 1, parts.tm_hour, parts.tm_min))
}

#[cfg(windows)]
pub fn local_time(seconds: i64) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    // FILETIME counts 100 ns since 1601.
    let ticks = u64::try_from(seconds).ok()?.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: the structures are plain values the calls fill in.
    unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        (FileTimeToSystemTime(&file, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0)
            .then_some((local.wDay.into(), local.wMonth.into(), local.wHour.into(), local.wMinute.into()))
    }
}

/// An exclusive lock on `path` (one app per session). `None` when another process holds it.
#[cfg(unix)]
pub fn lock(path: &Path) -> io::Result<Option<std::fs::File>> {
    use std::os::fd::AsRawFd;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    // SAFETY: flock on a descriptor this function owns; released when the file is dropped.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EWOULDBLOCK) { Ok(None) } else { Err(error) }
}

/// On Windows the open itself is the lock: no other process may write the file while it is open.
#[cfg(windows)]
pub fn lock(path: &Path) -> io::Result<Option<std::fs::File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ: u32 = 1;
    match std::fs::OpenOptions::new().create(true).truncate(false).write(true).share_mode(SHARE_READ).open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.raw_os_error() == Some(32) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Brings back the window of the instance already running (process `pid`). True when it did.
#[cfg(unix)]
pub fn show_running(pid: u32) -> bool {
    std::process::Command::new("busctl").args(["--user", "call", &format!("org.kde.StatusNotifierItem-{pid}-1"),
        "/StatusNotifierItem", "org.kde.StatusNotifierItem", "Activate", "ii", "0", "0"]).status().is_ok_and(|status| status.success())
}

#[cfg(windows)]
pub fn show_running(_pid: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    let title: Vec<u16> = "LinuxFrame\0".encode_utf16().collect();
    // SAFETY: the title is NUL-terminated; the calls only take the window handle found.
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        if window.is_null() {
            return false;
        }
        ShowWindow(window, SW_SHOW);
        ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window) != 0
    }
}

/// Desktop notification, shown while the app is open (it is never sent with the app closed).
#[cfg(unix)]
pub fn notify(title: &str, body: &str) {
    let _ = std::process::Command::new("notify-send").args(["-a", "LinuxFrame", "-i", "linuxframe", title, body])
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
        .map(|mut child| std::thread::spawn(move || child.wait()));
}

/// shortcut: no toast on Windows yet, the notice only shows on the Today page; add one via the tray icon when asked.
#[cfg(windows)]
pub fn notify(_title: &str, _body: &str) {}
