use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, OnceLock,
};

const MAX_BYTES: i64 = 100 * 1024 * 1024;
static DROPPED: AtomicU64 = AtomicU64::new(0);
static TRUNCATED: AtomicU64 = AtomicU64::new(0);
static WORKER: OnceLock<mpsc::SyncSender<Command>> = OnceLock::new();

enum Command {
    Begin(u64),
    Diagnose(u64, mpsc::Sender<Result<Page, String>>),
    Event(u64, String),
    Flush(mpsc::Sender<()>),
    Read(u64, u64, usize, usize, mpsc::Sender<Result<Page, String>>),
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub event_id: u64,
    pub timestamp: i64,
    pub download_id: u64,
    pub attempt_id: String,
    pub phase: String,
    pub level: String,
    pub message: String,
    pub external_content: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub events: Vec<Event>,
    pub next_cursor: u64,
    pub has_more: bool,
    pub dropped: u64,
    pub oldest_available: Option<u64>,
    pub truncated: u64,
    pub evidence_incomplete: bool,
    pub accounting_pending: bool,
    pub prior_session_gaps: u64,
    pub accounting_note: &'static str,
}

fn open(path: &Path) -> Result<Connection, String> {
    omniget_core::core::sqlite::open_connection(
        path,
        omniget_core::core::sqlite::OpenOptions {
            durability: omniget_core::core::sqlite::Durability::Full,
            private: true,
            ..Default::default()
        },
        |db| {
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS attempts(download INTEGER PRIMARY KEY, attempt TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp INTEGER NOT NULL,
                   download INTEGER NOT NULL, attempt TEXT NOT NULL, phase TEXT NOT NULL, level TEXT NOT NULL, message TEXT NOT NULL);
                 CREATE INDEX IF NOT EXISTS events_download ON events(download,id);
                 CREATE TABLE IF NOT EXISTS journal_health(singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                   dropped INTEGER NOT NULL DEFAULT 0, truncated INTEGER NOT NULL DEFAULT 0,
                   prior_session_gaps INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 0);
                 INSERT OR IGNORE INTO journal_health(singleton) VALUES(1);",
            )
        },
    )
    .map_err(|e| e.to_string())
}

fn process_batch(
    db: &mut Connection,
    batch: Vec<Command>,
    dropped: &AtomicU64,
    truncated: &AtomicU64,
    session_active: &mut bool,
) {
    let mut writes = Vec::new();
    let mut deferred = Vec::new();
    for cmd in batch {
        match cmd {
            Command::Begin(_) | Command::Event(_, _) => writes.push(cmd),
            other => deferred.push(other),
        }
    }

    if !writes.is_empty() {
        let write_count = writes.len() as u64;
        let mut applied_losses = 0u64;
        let mut applied_cuts = 0u64;
        let mut failed_in_tx = 0u64;
        let mut rearmed = false;
        let tx_res: Result<(), String> = (|| {
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| e.to_string())?;
            if !*session_active {
                tx.execute("UPDATE journal_health SET active=1 WHERE singleton=1", [])
                    .map_err(|e| e.to_string())?;
                rearmed = true;
            }
            for cmd in writes {
                let res = match cmd {
                    Command::Begin(id) => begin(&tx, id),
                    Command::Event(id, line) => append(&tx, id, &line),
                    _ => Ok(()),
                };
                if res.is_err() {
                    failed_in_tx += 1;
                }
            }
            let (losses, cuts) = stage_checkpoint(&tx, dropped, truncated, failed_in_tx)?;
            applied_losses = losses;
            applied_cuts = cuts;
            tx.commit().map_err(|e| e.to_string())
        })();
        if tx_res.is_ok() {
            if rearmed {
                *session_active = true;
            }
            if applied_losses > 0 {
                dropped.fetch_sub(applied_losses, Ordering::Relaxed);
            }
            if applied_cuts > 0 {
                truncated.fetch_sub(applied_cuts, Ordering::Relaxed);
            }
        } else {
            dropped.fetch_add(write_count, Ordering::Relaxed);
        }
    }

    for cmd in deferred {
        match cmd {
            Command::Diagnose(id, reply) => {
                let _ = checkpoint(db, dropped, truncated);
                let _ = reply.send(latest(db, id));
            }
            Command::Read(id, cursor, limit, budget, reply) => {
                let _ = checkpoint(db, dropped, truncated);
                let _ = reply.send(read(db, id, cursor, limit, budget));
            }
            Command::Flush(reply) => {
                let _ = checkpoint(db, dropped, truncated);
                if end_session(db).is_ok() {
                    *session_active = false;
                }
                let _ = reply.send(());
            }
            Command::Begin(_) | Command::Event(_, _) => {}
        }
    }
}

#[cfg(test)]
pub(crate) fn bench_burst(path: &Path, count: usize) -> Result<(), String> {
    let mut db = open(path)?;
    start_session(&db)?;
    let mut batch = Vec::with_capacity(count + 1);
    batch.push(Command::Begin(1));
    for i in 0..count {
        batch.push(Command::Event(
            1,
            format!("[download] progress line {i} at 12.3MiB/s"),
        ));
    }
    let d = AtomicU64::new(0);
    let t = AtomicU64::new(0);
    let mut active = true;
    process_batch(&mut db, batch, &d, &t, &mut active);
    Ok(())
}

pub fn init() -> Result<(), String> {
    if WORKER.get().is_some() {
        return Ok(());
    }
    let dir = omniget_core::core::tools::tools_dir()
        .ok_or("no data directory")?
        .join("download-journal");
    let mut db = open(&dir.join("events.sqlite3"))?;
    start_session(&db)?;
    let (tx, rx) = mpsc::sync_channel(2048);
    if WORKER.set(tx).is_err() {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("download-journal".into())
        .spawn(move || {
            let mut session_active = true;
            while let Ok(first) = rx.recv() {
                let mut batch = Vec::with_capacity(64);
                batch.push(first);
                while batch.len() < 256 {
                    match rx.try_recv() {
                        Ok(cmd) => batch.push(cmd),
                        Err(_) => break,
                    }
                }
                process_batch(&mut db, batch, &DROPPED, &TRUNCATED, &mut session_active);
            }
            let _ = checkpoint(&db, &DROPPED, &TRUNCATED);
            let _ = end_session(&db);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn flush_on_exit(timeout: std::time::Duration) {
    let Some(tx) = WORKER.get() else { return };
    let (reply_tx, reply_rx) = mpsc::channel();
    let deadline = std::time::Instant::now() + timeout;
    let mut pending = Some(Command::Flush(reply_tx));
    while let Some(cmd) = pending.take() {
        match tx.try_send(cmd) {
            Ok(()) => {
                if let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now())
                {
                    let _ = reply_rx.recv_timeout(remaining);
                }
                return;
            }
            Err(mpsc::TrySendError::Full(cmd)) => {
                if std::time::Instant::now() >= deadline {
                    return;
                }
                pending = Some(cmd);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(mpsc::TrySendError::Disconnected(_)) => return,
        }
    }
}
fn send(command: Command) {
    if WORKER.get().is_none_or(|tx| tx.try_send(command).is_err()) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}
pub fn begin_attempt(id: u64) {
    send(Command::Begin(id));
}
pub fn record(id: u64, line: &str) {
    let safe = super::flight_recorder::redact(line);
    let safe = bounded_line(&safe, &TRUNCATED);
    send(Command::Event(id, safe));
}
fn bounded_line(line: &str, truncated: &AtomicU64) -> String {
    let mut chars = line.chars();
    let mut safe: String = chars.by_ref().take(8192).collect();
    if chars.next().is_some() {
        truncated.fetch_add(1, Ordering::Relaxed);
        safe.push_str(" [truncated at journal ingress]");
    }
    safe
}
fn start_session(db: &Connection) -> Result<(), String> {
    db.execute("UPDATE journal_health SET prior_session_gaps=prior_session_gaps+active, active=1 WHERE singleton=1", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn end_session(db: &Connection) -> Result<(), String> {
    db.execute("UPDATE journal_health SET active=0 WHERE singleton=1", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn stage_checkpoint(
    db: &Connection,
    dropped: &AtomicU64,
    truncated: &AtomicU64,
    extra_dropped: u64,
) -> Result<(u64, u64), String> {
    let losses = dropped.load(Ordering::Relaxed);
    let cuts = truncated.load(Ordering::Relaxed);
    let total_losses = losses.saturating_add(extra_dropped);
    if total_losses == 0 && cuts == 0 {
        return Ok((0, 0));
    }
    db.execute(
        "UPDATE journal_health SET dropped=dropped+?1, truncated=truncated+?2 WHERE singleton=1",
        params![total_losses, cuts],
    )
    .map_err(|e| e.to_string())?;
    Ok((losses, cuts))
}
fn checkpoint(db: &Connection, dropped: &AtomicU64, truncated: &AtomicU64) -> Result<(), String> {
    let (losses, cuts) = stage_checkpoint(db, dropped, truncated, 0)?;
    if losses > 0 {
        dropped.fetch_sub(losses, Ordering::Relaxed);
    }
    if cuts > 0 {
        truncated.fetch_sub(cuts, Ordering::Relaxed);
    }
    Ok(())
}
fn health_with(
    db: &Connection,
    pending_dropped: &AtomicU64,
    pending_truncated: &AtomicU64,
) -> Result<(u64, u64, u64, bool), String> {
    let (dropped, truncated, gaps): (u64, u64, u64) = db
        .query_row(
            "SELECT dropped,truncated,prior_session_gaps FROM journal_health WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let pending_dropped = pending_dropped.load(Ordering::Relaxed);
    let pending_truncated = pending_truncated.load(Ordering::Relaxed);
    Ok((
        dropped.saturating_add(pending_dropped),
        truncated.saturating_add(pending_truncated),
        gaps,
        pending_dropped != 0 || pending_truncated != 0,
    ))
}
const ACCOUNTING_NOTE: &str = "Global journal counters are lower bounds. Producers never wait for disk; pending accounting can be lost on process termination or disk failure. Prior-session gaps conservatively include shutdowns without a proven final checkpoint. Page-budget truncation is marked inline and does not delete stored text.";
fn begin(db: &Connection, id: u64) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO attempts VALUES(?1, ?2)",
        params![id, uuid::Uuid::new_v4().to_string()],
    )
    .map_err(|e| e.to_string())?;
    append(db, id, "Attempt started")
}
fn append(db: &Connection, id: u64, line: &str) -> Result<(), String> {
    db.execute(
        "INSERT OR IGNORE INTO attempts VALUES(?1,?2)",
        params![id, uuid::Uuid::new_v4().to_string()],
    )
    .map_err(|e| e.to_string())?;
    let lower = line.to_ascii_lowercase();
    let level = if lower.contains("error:") || lower.contains("error ") || lower.contains(" failed")
    {
        "error"
    } else if lower.starts_with("warning:") || lower.contains("] warning:") {
        "warning"
    } else {
        "info"
    };
    let phase = if lower.contains("finalization") || lower.contains("download finished") {
        "finalization"
    } else if lower.contains("fetching video info") || lower.contains("extract") {
        "extraction"
    } else if lower.contains("ffmpeg") || lower.contains("merg") || lower.contains("mux") {
        "postprocessing"
    } else if lower.contains("network") || lower.contains("proxy") {
        "network"
    } else {
        "engine"
    };
    db.execute(
        "INSERT INTO events(timestamp,download,attempt,phase,level,message)
      SELECT unixepoch(), ?1, attempt, ?4, ?2, ?3 FROM attempts WHERE download=?1",
        params![id, level, line, phase],
    )
    .map_err(|e| e.to_string())?;
    if db.last_insert_rowid() % 128 != 0 {
        return Ok(());
    }
    db.execute(
        "DELETE FROM events WHERE timestamp < unixepoch()-1209600",
        [],
    )
    .map_err(|e| e.to_string())?;
    let size: i64 = db
        .query_row(
            "SELECT coalesce(sum(length(message)+128),0) FROM events",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if size > MAX_BYTES {
        db.execute(
            "DELETE FROM events WHERE id IN (SELECT id FROM events ORDER BY id LIMIT 1024)",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn read(
    db: &Connection,
    id: u64,
    cursor: u64,
    limit: usize,
    budget: usize,
) -> Result<Page, String> {
    read_with(db, id, cursor, limit, budget, &DROPPED, &TRUNCATED)
}

fn read_with(
    db: &Connection,
    id: u64,
    cursor: u64,
    limit: usize,
    budget: usize,
    dropped_counter: &AtomicU64,
    truncated_counter: &AtomicU64,
) -> Result<Page, String> {
    let oldest: Option<u64> = db
        .query_row("SELECT min(id) FROM events WHERE download=?1", [id], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let mut stmt = db.prepare("SELECT id,timestamp,download,attempt,phase,level,message FROM events WHERE download=?1 AND id>?2 ORDER BY id LIMIT ?3").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(params![id, cursor, limit.clamp(1, 200) + 1], |r| {
            Ok(Event {
                event_id: r.get(0)?,
                timestamp: r.get(1)?,
                download_id: r.get(2)?,
                attempt_id: r.get(3)?,
                phase: r.get(4)?,
                level: r.get(5)?,
                message: r.get(6)?,
                external_content: true,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    let mut used = 0;
    let mut has_more = false;
    for row in rows {
        let mut event = row.map_err(|e| e.to_string())?;
        let mut bytes = serde_json::to_vec(&event).map_err(|e| e.to_string())?.len();
        if bytes > budget.clamp(16384, 65536) {
            event.message = format!(
                "{} [truncated to page budget]",
                event.message.chars().take(2000).collect::<String>()
            );
            bytes = serde_json::to_vec(&event).map_err(|e| e.to_string())?.len();
        }
        if events.len() >= limit.clamp(1, 200) || used + bytes > budget.clamp(16384, 65536) {
            has_more = true;
            break;
        }
        used += bytes;
        events.push(event);
    }
    let next_cursor = events.last().map(|e| e.event_id).unwrap_or(cursor);
    let (dropped, truncated, prior_session_gaps, accounting_pending) =
        health_with(db, dropped_counter, truncated_counter)?;
    Ok(Page {
        events,
        next_cursor,
        has_more,
        dropped,
        truncated,
        prior_session_gaps,
        accounting_pending,
        evidence_incomplete: dropped > 0
            || truncated > 0
            || prior_session_gaps > 0
            || accounting_pending,
        accounting_note: ACCOUNTING_NOTE,
        oldest_available: oldest,
    })
}

fn latest(db: &Connection, id: u64) -> Result<Page, String> {
    latest_with(db, id, &DROPPED, &TRUNCATED)
}

fn latest_with(
    db: &Connection,
    id: u64,
    dropped_counter: &AtomicU64,
    truncated_counter: &AtomicU64,
) -> Result<Page, String> {
    let mut stmt = db.prepare("SELECT id,timestamp,download,attempt,phase,level,message FROM events WHERE download=?1 AND attempt=(SELECT attempt FROM attempts WHERE download=?1) ORDER BY CASE level WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END, id LIMIT 201").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([id], |r| {
            Ok(Event {
                event_id: r.get(0)?,
                timestamp: r.get(1)?,
                download_id: r.get(2)?,
                attempt_id: r.get(3)?,
                phase: r.get(4)?,
                level: r.get(5)?,
                message: r.get(6)?,
                external_content: true,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    let mut bytes = 0;
    let mut has_more = false;
    for row in rows {
        let mut event = row.map_err(|e| e.to_string())?;
        let mut event_bytes = serde_json::to_vec(&event).map_err(|e| e.to_string())?.len();
        if event_bytes > 32768 {
            event.message = format!(
                "{} [truncated to diagnosis budget]",
                event.message.chars().take(2000).collect::<String>()
            );
            event_bytes = serde_json::to_vec(&event).map_err(|e| e.to_string())?.len();
        }
        bytes += event_bytes;
        if bytes > 32768 || events.len() >= 200 {
            has_more = true;
            break;
        }
        events.push(event);
    }
    let oldest = events.iter().map(|e| e.event_id).min();
    let (dropped, truncated, prior_session_gaps, accounting_pending) =
        health_with(db, dropped_counter, truncated_counter)?;
    Ok(Page {
        events,
        next_cursor: 0,
        has_more,
        dropped,
        truncated,
        prior_session_gaps,
        accounting_pending,
        evidence_incomplete: dropped > 0
            || truncated > 0
            || prior_session_gaps > 0
            || accounting_pending,
        accounting_note: ACCOUNTING_NOTE,
        oldest_available: oldest,
    })
}
pub fn diagnosis_page(id: u64) -> Result<Page, String> {
    let (tx, rx) = mpsc::channel();
    WORKER
        .get()
        .ok_or("JOURNAL_UNAVAILABLE")?
        .try_send(Command::Diagnose(id, tx))
        .map_err(|_| "JOURNAL_BUSY")?;
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|_| "JOURNAL_TIMEOUT")?
}

pub fn page(id: u64, cursor: u64, limit: usize, budget: usize) -> Result<Page, String> {
    let (tx, rx) = mpsc::channel();
    WORKER
        .get()
        .ok_or("JOURNAL_UNAVAILABLE")?
        .try_send(Command::Read(id, cursor, limit, budget, tx))
        .map_err(|_| "JOURNAL_BUSY")?;
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|_| "JOURNAL_TIMEOUT")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accounting_survives_disk_full_recovery_and_reopen() {
        let path =
            std::env::temp_dir().join(format!("omniget-loss-{}.sqlite", uuid::Uuid::new_v4()));
        let dropped = AtomicU64::new(3);
        let truncated = AtomicU64::new(2);
        {
            let db = open(&path).unwrap();
            start_session(&db).unwrap();
            db.execute_batch(
                "CREATE TABLE fault_fill(data BLOB);
                CREATE TRIGGER fault_full BEFORE UPDATE ON journal_health BEGIN
                INSERT INTO fault_fill VALUES(zeroblob(1048576)); END;",
            )
            .unwrap();
            let pages: u64 = db.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
            db.execute_batch(&format!("PRAGMA max_page_count={pages};"))
                .unwrap();
            let error = checkpoint(&db, &dropped, &truncated).unwrap_err();
            assert!(error.contains("full"), "{error}");
            assert_eq!(dropped.load(Ordering::Relaxed), 3);
            assert_eq!(truncated.load(Ordering::Relaxed), 2);
            let persisted: u64 = db
                .query_row("SELECT dropped FROM journal_health", [], |r| r.get(0))
                .unwrap();
            assert_eq!(persisted, 0);
            db.execute_batch("DROP TRIGGER fault_full;").unwrap();
            checkpoint(&db, &dropped, &truncated).unwrap();
            checkpoint(&db, &dropped, &truncated).unwrap();
            assert_eq!(dropped.load(Ordering::Relaxed), 0);
        }
        let db = open(&path).unwrap();
        start_session(&db).unwrap();
        let (losses, cuts, gaps, _) =
            health_with(&db, &AtomicU64::new(0), &AtomicU64::new(0)).unwrap();
        assert_eq!((losses, cuts, gaps), (3, 2, 1));
        assert!(
            read_with(&db, 7, 0, 10, 32768, &AtomicU64::new(0), &AtomicU64::new(0))
                .unwrap()
                .evidence_incomplete
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn uncheckpointed_loss_is_reported_as_unknown_tail_after_restart() {
        let db = open(Path::new(":memory:")).unwrap();
        start_session(&db).unwrap();
        start_session(&db).unwrap();
        let (losses, cuts, gaps, _) =
            health_with(&db, &AtomicU64::new(0), &AtomicU64::new(0)).unwrap();
        assert_eq!((losses, cuts, gaps), (0, 0, 1));
        assert!(
            read_with(&db, 7, 0, 10, 32768, &AtomicU64::new(0), &AtomicU64::new(0))
                .unwrap()
                .evidence_incomplete
        );
    }
    #[test]
    fn oversized_first_error_remains_available_to_diagnosis() {
        let db = open(Path::new(":memory:")).unwrap();
        begin(&db, 7).unwrap();
        append(&db, 7, &format!("error: {}", "😀".repeat(8192))).unwrap();
        let page = latest(&db, 7).unwrap();
        assert_eq!(page.events[0].level, "error");
        assert!(page.events[0]
            .message
            .contains("truncated to diagnosis budget"));
    }
    #[test]
    fn ingress_truncation_is_unicode_safe_and_counted_once() {
        let counter = AtomicU64::new(0);
        assert_eq!(bounded_line("short", &counter), "short");
        let line = bounded_line(&"😀".repeat(8193), &counter);
        assert!(line.ends_with("[truncated at journal ingress]"));
        assert_eq!(line.matches('😀').count(), 8192);
        assert_eq!(counter.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn attempts_survive_reopening_and_pages_advance() {
        let path =
            std::env::temp_dir().join(format!("omniget-journal-{}.sqlite", uuid::Uuid::new_v4()));
        {
            let db = open(&path).unwrap();
            begin(&db, 7).unwrap();
            append(&db, 7, "first failure").unwrap();
            begin(&db, 7).unwrap();
            append(&db, 7, "second failure").unwrap();
        }
        let db = open(&path).unwrap();
        let a = read(&db, 7, 0, 2, 32768).unwrap();
        assert!(a.has_more);
        let b = read(&db, 7, a.next_cursor, 2, 32768).unwrap();
        assert_ne!(a.events[0].attempt_id, b.events[0].attempt_id);
        assert_eq!(read(&db, 8, 0, 100, 32768).unwrap().events.len(), 0);
        drop(db);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn diagnosis_keeps_first_error_through_progress_flood_and_only_current_attempt() {
        let db = open(Path::new(":memory:")).unwrap();
        begin(&db, 7).unwrap();
        append(&db, 7, "error: old credentials").unwrap();
        begin(&db, 7).unwrap();
        for _ in 0..240 {
            append(&db, 7, "progress").unwrap();
        }
        append(&db, 7, "error: No space left on device").unwrap();
        for _ in 0..240 {
            append(&db, 7, "progress").unwrap();
        }
        let page = latest(&db, 7).unwrap();
        assert!(page.has_more);
        assert!(page.events[0].message.contains("No space"));
        assert!(!page
            .events
            .iter()
            .any(|e| e.message.contains("old credentials")));
    }
    #[test]
    fn oversized_unicode_line_cannot_stall_a_cursor() {
        let db = open(Path::new(":memory:")).unwrap();
        begin(&db, 7).unwrap();
        append(&db, 7, &"😀".repeat(8192)).unwrap();
        let page = read(&db, 7, 1, 1, 16384).unwrap();
        assert_eq!(page.events.len(), 1);
        assert!(page.next_cursor > 1);
        assert!(page.events[0].message.contains("truncated"));
    }

    #[test]
    fn clean_exit_flush_reports_zero_prior_session_gaps_and_re_arms_on_later_write() {
        let mut db = open(Path::new(":memory:")).unwrap();
        start_session(&db).unwrap();
        let dropped = AtomicU64::new(0);
        let truncated = AtomicU64::new(0);
        let mut active = true;
        let (tx, rx) = mpsc::channel();
        process_batch(
            &mut db,
            vec![
                Command::Begin(9),
                Command::Event(9, "ok".into()),
                Command::Flush(tx),
            ],
            &dropped,
            &truncated,
            &mut active,
        );
        rx.recv().unwrap();
        assert!(!active);

        start_session(&db).unwrap();
        let (_, _, gaps, _) = health_with(&db, &dropped, &truncated).unwrap();
        assert_eq!(gaps, 0);

        let (tx2, rx2) = mpsc::channel();
        process_batch(
            &mut db,
            vec![Command::Flush(tx2)],
            &dropped,
            &truncated,
            &mut active,
        );
        rx2.recv().unwrap();
        assert!(!active);
        process_batch(
            &mut db,
            vec![Command::Event(9, "after cancelled exit".into())],
            &dropped,
            &truncated,
            &mut active,
        );
        assert!(active);
        start_session(&db).unwrap();
        let (_, _, gaps_after_crash, _) = health_with(&db, &dropped, &truncated).unwrap();
        assert_eq!(gaps_after_crash, 1);
    }
    #[test]
    fn read_with_and_latest_with_isolate_counters_from_global_dropped() {
        let db = open(Path::new(":memory:")).unwrap();
        start_session(&db).unwrap();
        begin(&db, 9).unwrap();
        append(&db, 9, "clean line").unwrap();
        let zero_d = AtomicU64::new(0);
        let zero_t = AtomicU64::new(0);
        let p = read_with(&db, 9, 0, 10, 32768, &zero_d, &zero_t).unwrap();
        assert_eq!(p.dropped, 0);
        assert_eq!(p.truncated, 0);
        assert!(!p.evidence_incomplete);
        let five_d = AtomicU64::new(5);
        let p2 = read_with(&db, 9, 0, 10, 32768, &five_d, &zero_t).unwrap();
        assert_eq!(p2.dropped, 5);
        assert!(p2.evidence_incomplete);
        let l = latest_with(&db, 9, &zero_d, &zero_t).unwrap();
        assert_eq!(l.dropped, 0);
        assert!(!l.evidence_incomplete);
    }
}
