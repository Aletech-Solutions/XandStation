//! Local controller diagnostics ("telemetry" that never leaves the machine).
//!
//! Every controller-related step — pads seen/connected/lost, the input plan
//! for a launch, virtual pad start/stop with timings, DS4Windows/HidHide,
//! emulator setup, per-session stats — becomes a [`DiagEvent`]. Events are:
//! * kept in memory (last [`RING_CAP`]) for the Diagnostics panel,
//! * pushed live to the UI as the `diag-event` Tauri event,
//! * appended to `<app_data>/logs/controller-YYYY-MM-DD.jsonl` (7 days kept),
//! * echoed to stderr for `npm run tauri dev`.
//!
//! Nothing is sent over the network.
//!
//! [`log`] is callable from any thread (proxy threads included) and is a
//! no-op before [`init`], so unit tests don't need a Tauri app.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

pub const RING_CAP: usize = 2000;
const KEEP_DAYS: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiagEvent {
    pub seq: u64,
    /// RFC 3339 local time with milliseconds.
    pub ts: String,
    /// "pads" | "input" | "plan" | "layer" | "emulator" | "launch" | "session"
    pub category: String,
    pub level: Level,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub data: serde_json::Value,
}

/// In-memory ring of recent events (pure; unit-tested).
#[derive(Debug, Default)]
pub struct Ring {
    cap: usize,
    events: VecDeque<DiagEvent>,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self { cap, events: VecDeque::with_capacity(cap.min(4096)) }
    }
    pub fn push(&mut self, e: DiagEvent) {
        if self.events.len() == self.cap {
            self.events.pop_front();
        }
        self.events.push_back(e);
    }
    /// Newest last. `after_seq` returns only newer events; `limit` keeps the newest N.
    pub fn query(&self, after_seq: Option<u64>, limit: usize) -> Vec<DiagEvent> {
        let v: Vec<DiagEvent> = self
            .events
            .iter()
            .filter(|e| after_seq.is_none_or(|s| e.seq > s))
            .cloned()
            .collect();
        let skip = v.len().saturating_sub(limit);
        v.into_iter().skip(skip).collect()
    }
    pub fn clear(&mut self) {
        self.events.clear();
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.events.len()
    }
}

type Emitter = Box<dyn Fn(&DiagEvent) + Send + Sync>;

struct Diag {
    ring: Mutex<Ring>,
    dir: Option<PathBuf>,
    emit: Option<Emitter>,
}

static DIAG: OnceLock<Diag> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);
static INPUT_MONITOR: AtomicBool = AtomicBool::new(false);

/// Start diagnostics. `dir` = log folder; `emit` pushes events to the UI.
pub fn init(dir: Option<PathBuf>, emit: Option<Emitter>) {
    if let Some(d) = &dir {
        let _ = std::fs::create_dir_all(d);
        prune(d);
    }
    let _ = DIAG.set(Diag { ring: Mutex::new(Ring::new(RING_CAP)), dir, emit });
}

fn prune(dir: &std::path::Path) {
    let cutoff = chrono::Local::now().date_naive() - chrono::Duration::days(KEEP_DAYS);
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(date) = name.strip_prefix("controller-").and_then(|s| s.strip_suffix(".jsonl")) else {
            continue;
        };
        if let Ok(d) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
            if d < cutoff {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub fn log_dir() -> Option<PathBuf> {
    DIAG.get().and_then(|d| d.dir.clone())
}

/// Build an event (exposed for tests).
pub fn make_event(
    category: &str,
    level: Level,
    message: impl Into<String>,
    game_id: Option<&str>,
    data: serde_json::Value,
) -> DiagEvent {
    DiagEvent {
        seq: SEQ.fetch_add(1, Ordering::Relaxed) + 1,
        ts: chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string(),
        category: category.to_string(),
        level,
        message: message.into(),
        game_id: game_id.map(str::to_string),
        data,
    }
}

/// Record an event. Cheap; safe from any thread.
pub fn log(category: &str, level: Level, message: impl Into<String>, game_id: Option<&str>, data: serde_json::Value) {
    let e = make_event(category, level, message, game_id, data);
    eprintln!(
        "[xandstation][{}][{:?}] {}{}",
        e.category,
        e.level,
        e.message,
        if e.data.is_null() { String::new() } else { format!(" {}", e.data) }
    );
    let Some(d) = DIAG.get() else { return };
    if let Some(dir) = &d.dir {
        let file = dir.join(format!("controller-{}.jsonl", chrono::Local::now().format("%Y-%m-%d")));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
            if let Ok(line) = serde_json::to_string(&e) {
                let _ = writeln!(f, "{line}");
            }
        }
    }
    if let Some(emit) = &d.emit {
        emit(&e);
    }
    if let Ok(mut r) = d.ring.lock() {
        r.push(e);
    }
}

pub fn info(category: &str, message: impl Into<String>, game_id: Option<&str>, data: serde_json::Value) {
    log(category, Level::Info, message, game_id, data)
}
pub fn warn(category: &str, message: impl Into<String>, game_id: Option<&str>, data: serde_json::Value) {
    log(category, Level::Warn, message, game_id, data)
}
pub fn error(category: &str, message: impl Into<String>, game_id: Option<&str>, data: serde_json::Value) {
    log(category, Level::Error, message, game_id, data)
}

pub fn recent(after_seq: Option<u64>, limit: usize) -> Vec<DiagEvent> {
    DIAG.get()
        .and_then(|d| d.ring.lock().ok().map(|r| r.query(after_seq, limit)))
        .unwrap_or_default()
}

pub fn clear() {
    if let Some(d) = DIAG.get() {
        if let Ok(mut r) = d.ring.lock() {
            r.clear();
        }
    }
}

/// Live button/stick logging (only while the Diagnostics panel asks for it).
pub fn set_input_monitor(on: bool) {
    INPUT_MONITOR.store(on, Ordering::Relaxed);
}
#[cfg_attr(not(windows), allow(dead_code))]
pub fn input_monitor() -> bool {
    INPUT_MONITOR.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Stick/trigger logging without flooding: only log when an axis crosses a
// threshold band (pure; unit-tested).
// ---------------------------------------------------------------------------

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
/// Bucket of an axis value: -2 (< -0.9), -1 (< -0.5), 0, 1 (> 0.5), 2 (> 0.9).
pub fn axis_bucket(v: f32) -> i8 {
    if v <= -0.9 {
        -2
    } else if v <= -0.5 {
        -1
    } else if v >= 0.9 {
        2
    } else if v >= 0.5 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(n: u64) -> DiagEvent {
        DiagEvent {
            seq: n,
            ts: String::new(),
            category: "pads".into(),
            level: Level::Info,
            message: format!("e{n}"),
            game_id: None,
            data: serde_json::Value::Null,
        }
    }

    #[test]
    fn ring_drops_oldest_and_queries_newest() {
        let mut r = Ring::new(3);
        for i in 1..=5 {
            r.push(ev(i));
        }
        assert_eq!(r.len(), 3);
        let seqs = |v: Vec<DiagEvent>| v.into_iter().map(|e| e.seq).collect::<Vec<_>>();
        assert_eq!(seqs(r.query(None, 10)), [3, 4, 5]);
        assert_eq!(seqs(r.query(None, 2)), [4, 5]);
        assert_eq!(seqs(r.query(Some(3), 10)), [4, 5]);
        assert!(r.query(Some(5), 10).is_empty());
        r.clear();
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn events_serialize_compactly() {
        let e = make_event("plan", Level::Warn, "x", None, serde_json::Value::Null);
        let s = serde_json::to_string(&e).unwrap();
        assert!(s.contains("\"level\":\"warn\""));
        assert!(!s.contains("game_id") && !s.contains("data"), "{s}");
        let e2 = make_event("plan", Level::Info, "y", Some("g1"), serde_json::json!({"a": 1}));
        assert!(e2.seq > e.seq);
        let back: DiagEvent = serde_json::from_str(&serde_json::to_string(&e2).unwrap()).unwrap();
        assert_eq!(back, e2);
    }

    #[test]
    fn log_before_init_is_harmless() {
        log("pads", Level::Info, "no app yet", None, serde_json::Value::Null);
        // recent() is empty or holds whatever another test logged; it must not panic.
        let _ = recent(None, 10);
    }

    #[test]
    fn axis_buckets() {
        assert_eq!(axis_bucket(0.0), 0);
        assert_eq!(axis_bucket(0.49), 0);
        assert_eq!(axis_bucket(0.6), 1);
        assert_eq!(axis_bucket(1.0), 2);
        assert_eq!(axis_bucket(-0.6), -1);
        assert_eq!(axis_bucket(-0.95), -2);
    }
}
