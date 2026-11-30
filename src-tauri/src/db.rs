use crate::models::{AgentTask, LookItSettings, Snapshot, SubscriptionQuota, TaskOrigin};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::de::DeserializeOwned;
use std::{collections::HashMap, path::Path};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Missing(&'static str),
    #[error("{0}")]
    Storage(#[from] rusqlite::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Internal(String),
}
pub type Result<T> = std::result::Result<T, Error>;

pub struct Database {
    conn: Connection,
    pub snapshot: Snapshot,
}

const SCHEMA: &str = "
    CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, data TEXT NOT NULL);
    CREATE TABLE quotas(id TEXT PRIMARY KEY, position INTEGER NOT NULL, data TEXT NOT NULL);
    CREATE TABLE quota_windows(provider TEXT NOT NULL REFERENCES quotas ON DELETE CASCADE,
        id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(provider,id));
    CREATE TABLE reset_card_logs(provider TEXT NOT NULL REFERENCES quotas ON DELETE CASCADE,
        id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(provider,id));
    CREATE TABLE tasks(id TEXT PRIMARY KEY, position INTEGER NOT NULL, data TEXT NOT NULL);
    CREATE TABLE dismissed_tasks(id TEXT PRIMARY KEY, dismissed_at TEXT NOT NULL);";

const CREATE_DISMISSED_QUOTAS: &str = "CREATE TABLE dismissed_quotas(id TEXT PRIMARY KEY);";

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?, Utc::now())
    }

    pub fn init(mut conn: Connection, now: DateTime<Utc>) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 => {
                tx.execute_batch(SCHEMA)?;
                tx.execute_batch(CREATE_DISMISSED_QUOTAS)?;
            }
            1 | 2 => {
                if version == 1 {
                    tx.execute_batch(CREATE_DISMISSED_QUOTAS)?;
                }
                tx.execute_batch(
                    "DELETE FROM quotas WHERE json_extract(data,'$.source')='estimated';
                    DELETE FROM tasks WHERE json_extract(data,'$.origin')='demo';
                    UPDATE settings SET revision=revision+1;",
                )?;
            }
            3 => (),
            n => {
                return Err(Error::Internal(format!(
                    "Unsupported LookIt database version {n}"
                )))
            }
        }
        if version < 3 {
            tx.pragma_update(None, "user_version", 3)?;
        }
        let empty: bool = tx.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM settings) AND NOT EXISTS(SELECT 1 FROM quotas)",
            [],
            |r| r.get(0),
        )?;
        let snapshot = if empty {
            let initial = Snapshot::empty();
            write_snapshot(&tx, None, &initial)?;
            initial
        } else {
            read_snapshot(&tx)?
        };
        tx.commit()?;
        let mut db = Self { conn, snapshot };
        db.change(now, |_, _| Ok(()))?;
        Ok(db)
    }

    // All writers (including the scanner) commit before replacing the in-memory view.
    pub fn change(
        &mut self,
        now: DateTime<Utc>,
        edit: impl FnOnce(&mut Snapshot, &Transaction) -> Result<()>,
    ) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: u64 =
            tx.query_row("SELECT revision FROM settings WHERE id=1", [], |r| r.get(0))?;
        let refreshed;
        let before = if revision == self.snapshot.revision {
            &self.snapshot
        } else {
            refreshed = read_snapshot(&tx)?;
            &refreshed
        };
        let mut next = before.clone();
        next.rollover(now);
        edit(&mut next, &tx)?;
        next.revision = revision;
        if &next != before {
            next.revision += 1;
            write_snapshot(&tx, Some(before), &next)?;
        }
        tx.commit()?;
        let changed = self.snapshot.revision != next.revision;
        self.snapshot = next;
        Ok(changed)
    }
}

fn json_rows<T: DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}

fn read_snapshot(conn: &Connection) -> Result<Snapshot> {
    let (revision, settings): (u64, String) =
        conn.query_row("SELECT revision,data FROM settings WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut quotas: Vec<SubscriptionQuota> =
        json_rows(conn, "SELECT data FROM quotas ORDER BY position", [])?;
    for q in &mut quotas {
        q.windows = json_rows(
            conn,
            "SELECT data FROM quota_windows WHERE provider=? ORDER BY rowid",
            [&q.provider_id],
        )?;
        q.reset_log = json_rows(
            conn,
            "SELECT data FROM reset_card_logs WHERE provider=? ORDER BY rowid",
            [&q.provider_id],
        )?;
        q.validate().map_err(Error::Invalid)?;
    }
    Ok(Snapshot {
        revision,
        quotas,
        settings: serde_json::from_str::<LookItSettings>(&settings)?,
        tasks: json_rows(conn, "SELECT data FROM tasks ORDER BY position", [])?,
    })
}

fn write_snapshot(tx: &Transaction, before: Option<&Snapshot>, next: &Snapshot) -> Result<()> {
    tx.execute("INSERT INTO settings VALUES(1,?1,?2) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,data=excluded.data",
        params![next.revision, serde_json::to_string(&next.settings)?])?;
    let previous = before.map_or(&[][..], |s| s.quotas.as_slice());
    for q in previous {
        if !next
            .quotas
            .iter()
            .any(|item| item.provider_id == q.provider_id)
        {
            tx.execute("DELETE FROM quotas WHERE id=?", [&q.provider_id])?;
        }
    }
    for (position, q) in next.quotas.iter().enumerate() {
        if previous.get(position) == Some(q) {
            continue;
        }
        // Replacing this provider cascades to its windows and log inside the transaction.
        tx.execute(
            "INSERT OR REPLACE INTO quotas VALUES(?,?,json_remove(?,'$.windows','$.resetLog'))",
            params![q.provider_id, position, serde_json::to_string(q)?],
        )?;
        for w in &q.windows {
            tx.execute(
                "INSERT INTO quota_windows VALUES(?,?,?)",
                params![q.provider_id, w.id, serde_json::to_string(w)?],
            )?;
        }
        for log in &q.reset_log {
            tx.execute(
                "INSERT INTO reset_card_logs VALUES(?,?,?)",
                params![q.provider_id, log.id, serde_json::to_string(log)?],
            )?;
        }
    }
    let mut old: HashMap<&str, (usize, &AgentTask)> = before
        .into_iter()
        .flat_map(|s| &s.tasks)
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), (i, t)))
        .collect();
    for (position, task) in next.tasks.iter().enumerate() {
        if old.remove(task.id.as_str()) != Some((position, task)) {
            tx.execute(
                "INSERT INTO tasks VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
                 position=excluded.position, data=excluded.data",
                params![task.id, position, serde_json::to_string(task)?],
            )?;
        }
    }
    for id in old.keys() {
        tx.execute("DELETE FROM tasks WHERE id=?", [id])?;
    }
    Ok(())
}

pub fn upsert_manual_quota(
    s: &mut Snapshot,
    tx: &Transaction,
    mut quota: SubscriptionQuota,
    now: DateTime<Utc>,
) -> Result<()> {
    quota.validate().map_err(Error::Invalid)?;
    quota.source = crate::models::Source::Manual;
    quota.last_synced_at = Some(now);
    quota.rollover(now);
    tx.execute(
        "DELETE FROM dismissed_quotas WHERE id=?",
        [&quota.provider_id],
    )?;
    if let Some(old) = s
        .quotas
        .iter_mut()
        .find(|q| q.provider_id == quota.provider_id)
    {
        let legacy_manual =
            old.source == crate::models::Source::Manual && old.last_synced_at.is_none();
        quota.manual_expiry = quota.expires_on.is_some()
            && (old.manual_expiry || legacy_manual || old.expires_on != quota.expires_on);
        *old = quota;
    } else {
        quota.manual_expiry = quota.expires_on.is_some();
        s.quotas.push(quota);
    }
    Ok(())
}

pub fn delete_quota(s: &mut Snapshot, tx: &Transaction, id: &str) -> Result<()> {
    if matches!(
        id,
        "claude" | "cursor" | "codex" | "antigravity" | "workbuddy"
    ) {
        tx.execute("INSERT OR IGNORE INTO dismissed_quotas VALUES(?)", [id])?;
    }
    s.quotas.retain(|q| q.provider_id != id);
    Ok(())
}

pub fn dismiss(
    snapshot: &mut Snapshot,
    tx: &Transaction,
    id: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    if snapshot
        .tasks
        .iter()
        .any(|t| t.id == id && t.origin == TaskOrigin::Local)
    {
        tx.execute(
            "INSERT OR REPLACE INTO dismissed_tasks VALUES(?,?)",
            params![id, now.to_rfc3339()],
        )?;
    }
    snapshot.tasks.retain(|t| t.id != id);
    Ok(())
}

pub fn allows_activity(tx: &Transaction, task: &AgentTask) -> Result<bool> {
    let stamp: Option<String> = tx
        .query_row(
            "SELECT dismissed_at FROM dismissed_tasks WHERE id=?",
            [&task.id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(stamp) = stamp {
        let dismissed = stamp
            .parse::<DateTime<Utc>>()
            .map_err(|e| Error::Internal(e.to_string()))?;
        if task.updated_at <= dismissed {
            return Ok(false);
        }
        tx.execute("DELETE FROM dismissed_tasks WHERE id=?", [&task.id])?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{fixtures::quota, Anchor, Source, TaskStatus};
    use chrono::Duration;
    use tempfile::tempdir;

    fn task(id: &str, origin: TaskOrigin, now: DateTime<Utc>) -> AgentTask {
        AgentTask {
            status_reported: false,
            id: id.into(),
            origin,
            agent_id: "claude".into(),
            agent_name: "Claude".into(),
            workspace: String::new(),
            title: id.into(),
            current_step: String::new(),
            status: TaskStatus::Running,
            step: 1,
            total_steps: 1,
            progress: None,
            started_at: now,
            updated_at: now,
            finished_at: None,
        }
    }

    #[test]
    fn cold_start_creates_an_empty_v3_ledger() {
        let now = Utc::now();
        let db = Database::init(Connection::open_in_memory().unwrap(), now).unwrap();
        assert!(db.snapshot.quotas.is_empty() && db.snapshot.tasks.is_empty());
        assert_eq!(
            db.conn
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            3
        );
        assert!(db.snapshot.settings.local_scanner_enabled);
        assert_eq!(db.snapshot.revision, 0);
        assert_eq!(Database::init(db.conn, now).unwrap().snapshot, db.snapshot);
    }

    #[test]
    fn v1_migration_creates_dismissals_and_cleans_legacy_rows() {
        check_migration(1);
    }

    #[test]
    fn v2_migration_preserves_dismissals_and_cleans_legacy_rows() {
        check_migration(2);
    }

    fn check_migration(version: i32) {
        let now = Utc::now();
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.pragma_update(None, "user_version", version).unwrap();
        if version == 2 {
            conn.execute_batch(CREATE_DISMISSED_QUOTAS).unwrap();
            conn.execute("INSERT INTO dismissed_quotas VALUES ('cursor')", [])
                .unwrap();
        }
        let mut detected = quota("detected", now);
        detected.source = Source::Detected;
        detected.windows.clear();
        let mut manual = quota("manual", now);
        manual.use_reset_card("week", now).unwrap();
        let mut live = quota("live", now);
        live.source = Source::Live;
        let mut expected = Snapshot::empty();
        expected.revision = 12;
        expected.settings.offset_y = 42;
        expected.quotas = vec![detected, manual, live];
        expected.tasks = vec![
            task("hook", TaskOrigin::Telemetry, now),
            task("local", TaskOrigin::Local, now),
        ];
        let tx = conn.transaction().unwrap();
        write_snapshot(&tx, None, &expected).unwrap();
        tx.execute_batch(
            r#"
            UPDATE quotas SET data=json_remove(data,'$.statusNote','$.lastSyncedAt');
            UPDATE tasks SET data=json_remove(data,'$.origin') WHERE id='hook';
            INSERT INTO quotas VALUES ('obsolete',3,'{"source":"estimated"}');
            INSERT INTO quota_windows VALUES ('obsolete','window','{}');
            INSERT INTO reset_card_logs VALUES ('obsolete','log','{}');
            INSERT INTO tasks VALUES ('obsolete',2,'{"origin":"demo"}');
        "#,
        )
        .unwrap();
        tx.commit().unwrap();
        let db = Database::init(conn, now).unwrap();
        expected.revision += 1;
        assert_eq!(db.snapshot, expected);
        assert_eq!(
            db.conn
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            3
        );
        let dismissed: bool = db
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM dismissed_quotas WHERE id='cursor')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dismissed, version == 2);
        for table in ["quota_windows", "reset_card_logs"] {
            assert_eq!(
                db.conn
                    .query_row(
                        &format!("SELECT count(*) FROM {table} WHERE provider='obsolete'"),
                        [],
                        |r| r.get::<_, usize>(0)
                    )
                    .unwrap(),
                0
            );
        }
        let again = Database::init(db.conn, now).unwrap();
        assert_eq!(again.snapshot, db.snapshot);
    }

    #[test]
    fn persists_ordered_children_settings_and_tasks() {
        let now = Utc::now();
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested/lookit.db");
        let mut db = Database::open(&path).unwrap();
        let token = db.snapshot.settings.auth_token.clone();
        assert_eq!(
            db.conn
                .query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        db.change(now, |s, _| {
            s.quotas = vec![quota("claude", now), quota("cursor", now)];
            s.quotas[1]
                .use_reset_card("session", now)
                .map_err(Error::Invalid)?;
            s.tasks = vec![
                task("first", TaskOrigin::Telemetry, now),
                task("second", TaskOrigin::Local, now),
                task("third", TaskOrigin::Telemetry, now),
            ];
            Ok(())
        })
        .unwrap();
        db.change(now, |s, _| {
            s.settings.anchor = Anchor::Right;
            s.settings.monitor = "second".into();
            s.settings.offset_y = 27;
            s.settings.local_scanner_enabled = false;
            s.quotas[0]
                .use_reset_card("week", now)
                .map_err(Error::Invalid)?;
            let mut extra = s.quotas[0].clone();
            extra.provider_id = "custom-extra".into();
            s.quotas.push(extra);
            s.quotas.remove(1);
            s.tasks[0].status = TaskStatus::Completed;
            s.tasks[0].updated_at = now;
            s.tasks.remove(1);
            s.tasks.reverse();
            Ok(())
        })
        .unwrap();
        let expected = db.snapshot.clone();
        drop(db);
        let db = Database::open(&path).unwrap();
        assert_eq!(db.snapshot, expected);
        assert_eq!(db.snapshot.settings.auth_token, token);
        assert_eq!(db.snapshot.quotas[0].reset_cards, 1);
        assert_eq!(db.snapshot.quotas[0].reset_log[0].window_id, "week");
        for table in ["quota_windows", "reset_card_logs"] {
            let count: u32 = db
                .conn
                .query_row(
                    &format!("SELECT count(*) FROM {table} WHERE provider='cursor'"),
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 0);
        }
    }

    #[test]
    fn empty_ledger_stays_empty_and_overdue_windows_roll_on_open() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lookit.db");
        let mut db = Database::open(&path).unwrap();
        db.change(Utc::now(), |s, _| {
            s.quotas.push(quota("claude", Utc::now()));
            s.quotas[0].windows[0].resets_at = Some(Utc::now() - Duration::hours(7));
            Ok(())
        })
        .unwrap();
        drop(db);
        let mut db = Database::open(&path).unwrap();
        assert_eq!(db.snapshot.quotas[0].windows[0].remaining, 100);
        assert!(db.snapshot.quotas[0].windows[0].resets_at.unwrap() > Utc::now());
        assert_eq!(read_snapshot(&db.conn).unwrap(), db.snapshot);
        db.change(Utc::now(), |s, _| {
            s.tasks.clear();
            s.quotas.clear();
            Ok(())
        })
        .unwrap();
        drop(db);
        let db = Database::open(&path).unwrap();
        assert!(db.snapshot.quotas.is_empty() && db.snapshot.tasks.is_empty());
    }

    #[test]
    fn dismissal_survives_reopen_and_requires_strictly_newer_source() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lookit.db");
        let now = Utc::now();
        let mut db = Database::open(&path).unwrap();
        let mut local = task("local-claude-fixture", TaskOrigin::Local, now);
        db.change(now, |s, _| {
            s.tasks.push(local.clone());
            Ok(())
        })
        .unwrap();
        db.change(now, |s, tx| dismiss(s, tx, &local.id, now))
            .unwrap();
        drop(db);
        let mut db = Database::open(&path).unwrap();
        assert!(!db.snapshot.tasks.iter().any(|t| t.id == local.id));
        db.change(now, |_, tx| {
            assert!(!allows_activity(tx, &local)?);
            local.updated_at += Duration::nanoseconds(1);
            assert!(allows_activity(tx, &local)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn failed_writes_roll_back_and_multiple_connections_do_not_lose_changes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lookit.db");
        let now = Utc::now();
        let mut first = Database::open(&path).unwrap();
        let mut second = Database::open(&path).unwrap();
        first
            .change(now, |s, _| {
                s.settings.privacy_mode = true;
                let mut q = quota("claude", now);
                q.use_reset_card("week", now).map_err(Error::Invalid)?;
                s.quotas.push(q);
                Ok(())
            })
            .unwrap();
        second
            .change(now, |s, _| {
                s.settings.offset_y = 33;
                Ok(())
            })
            .unwrap();
        let expected = second.snapshot.clone();
        assert!(expected.settings.privacy_mode);
        let err = second.change(now, |s, _| {
            let duplicate = s.quotas[0].reset_log[0].clone();
            s.quotas[0].reset_log.push(duplicate);
            Ok(())
        });
        assert!(err.is_err());
        assert_eq!(second.snapshot, expected);
        assert_eq!(read_snapshot(&second.conn).unwrap(), expected);
        assert!(!second.change(now, |_, _| Ok(())).unwrap());
    }
}
