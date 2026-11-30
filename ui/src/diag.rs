//! Diagnostics for reviewing real use: on only where the folder
//! `~/.local/share/linuxframe/diagnostico` exists, so nobody records anything by default.
//! Events go to `eventos.jsonl` (one JSON object per line, `t` in Unix milliseconds) and
//! reward-screen captures to `capturas/`. Everything stays on this machine.

use serde_json::{json, Value};
use std::{
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

/// Captures kept; the oldest go first.
const KEEP_CAPTURES: usize = 400;

fn folder() -> Option<&'static PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let dir = crate::history::default_path()?.parent()?.join("diagnostico");
        dir.is_dir().then_some(dir)
    }).as_ref()
}

pub fn on() -> bool {
    folder().is_some()
}

pub fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis())
}

/// Records one event: `data` fields join `t`, `kind` and the process (`app` or `coletor`).
pub fn event(kind: &str, data: Value) {
    let Some(dir) = folder() else { return };
    static FILE: Mutex<()> = Mutex::new(());
    let mut line = json!({ "t": now_ms() as u64, "kind": kind, "proc": if std::env::args().any(|arg| arg == "--record") { "coletor" } else { "app" } });
    if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), data) {
        line.extend(fields);
    }
    let _guard = FILE.lock();
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("eventos.jsonl")) {
        let _ = writeln!(file, "{line}");
    }
}

/// Saves a capture as `capturas/<t>-<name>.png` off the calling thread (PNG takes a while).
pub fn capture(name: &str, image: image::RgbImage) {
    let Some(dir) = folder() else { return };
    let dir = dir.join("capturas");
    let path = dir.join(format!("{}-{name}.png", now_ms()));
    let _ = std::thread::Builder::new().name("diag-captura".into()).spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        if image.save(&path).is_err() {
            return;
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        if files.len() > KEEP_CAPTURES {
            files.sort();
            for old in &files[..files.len() - KEEP_CAPTURES] {
                let _ = std::fs::remove_file(old);
            }
        }
    });
}

/// Panics go to the log too, with where they happened.
pub fn catch_panics() {
    if !on() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        event("panico", json!({ "thread": thread, "msg": info.to_string() }));
        previous(info);
    }));
}

/// Resident memory of this process in KB.
pub fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok()
        .and_then(|status| status.lines().find_map(|line| line.strip_prefix("VmRSS:").and_then(|rest| rest.trim().trim_end_matches(" kB").trim().parse().ok())))
        .unwrap_or(0)
}
