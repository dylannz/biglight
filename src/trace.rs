//! A short recording of what the moving heads were told, alongside what a
//! phone pointing at them saw: for finding out why a beam does something
//! odd. Started and stopped by the phone; saved under `<data>/traces/`.

use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
static ROWS: Mutex<Option<(Instant, Vec<Value>)>> = Mutex::new(None);
/// Where traces are saved.
pub static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Longest a recording runs, in case the phone never says stop.
const LONGEST: Duration = Duration::from_secs(120);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn start() {
    *ROWS.lock() = Some((Instant::now(), Vec::new()));
    ON.store(true, Ordering::Relaxed);
}

/// Add a row, stamped with milliseconds since the start.
pub fn record(mut row: Value) {
    let mut rows = ROWS.lock();
    let Some((t0, list)) = rows.as_mut() else {
        return;
    };
    let ms = t0.elapsed().as_millis() as u64;
    if t0.elapsed() > LONGEST || list.len() > 200_000 {
        ON.store(false, Ordering::Relaxed);
        return;
    }
    row["ms"] = json!(ms);
    list.push(row);
}

/// Stop, and save the box's rows with the phone's: returns the file name.
pub fn stop(phone: Value, about: Value) -> std::io::Result<String> {
    ON.store(false, Ordering::Relaxed);
    let rows = ROWS.lock().take().map(|(_, r)| r).unwrap_or_default();
    let dir = DIR.get().cloned().unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = format!("trace-{stamp}.json");
    let body = json!({ "about": about, "phone": phone, "box": rows });
    std::fs::write(dir.join(&name), serde_json::to_vec(&body)?)?;
    Ok(name)
}
