mod antigravity_adapter;
mod claude_adapter;
mod codex_adapter;
mod cursor_adapter;

use crate::{
    db,
    models::{AgentTask, Snapshot, TaskOrigin, TaskStatus},
    AppState,
};
use chrono::{DateTime, Duration, Utc};
use rusqlite::Transaction;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const ACTIVE: Duration = Duration::minutes(3);
const RECENT: Duration = Duration::minutes(20);
const TAIL: u64 = 16 * 1024;

#[derive(Default)]
struct Discovery {
    agents: Vec<String>,
    tasks: BTreeMap<String, AgentTask>,
}

impl Discovery {
    fn activity(
        &mut self,
        agent: &str,
        key: &str,
        workspace: &str,
        title: &str,
        stamp: DateTime<Utc>,
        now: DateTime<Utc>,
    ) {
        if key.is_empty() || stamp > now || now - stamp > RECENT {
            return;
        }
        let id = format!("local-{agent}-{key}");
        if self
            .tasks
            .get(&id)
            .is_some_and(|old| old.updated_at >= stamp)
        {
            return;
        }
        let name = match agent {
            "claude" => "Claude",
            "cursor" => "Cursor",
            "codex" => "Codex",
            _ => "Antigravity",
        };
        let mut task = AgentTask {
            id: id.clone(),
            agent_id: agent.into(),
            agent_name: name.into(),
            workspace: workspace.into(),
            title: title.chars().filter(|c| !c.is_control()).take(48).collect(),
            updated_at: stamp,
            origin: TaskOrigin::Local,
            started_at: stamp,
            finished_at: None,
            status: TaskStatus::Running,
            progress: None,
            step: 1,
            total_steps: 1,
            current_step: "检测到本地活动".into(),
        };
        age(&mut task, now);
        self.tasks.insert(id, task);
    }
}

fn age(task: &mut AgentTask, now: DateTime<Utc>) {
    if task.origin == TaskOrigin::Local
        && task.status == TaskStatus::Running
        && now - task.updated_at > ACTIVE
    {
        task.status = TaskStatus::Completed;
        task.finished_at = Some(task.updated_at);
        task.progress = Some(1.0);
        task.current_step = "本地活动已静止".into();
    }
}

fn discover(home: Option<&Path>, appdata: Option<&Path>) -> Discovery {
    let mut found = Discovery::default();
    let now = Utc::now();
    if let Some(home) = home {
        claude_adapter::scan(home, now, &mut found);
    }
    cursor_adapter::scan(home, appdata, now, &mut found);
    if let Some(home) = home {
        codex_adapter::scan(home, now, &mut found);
        antigravity_adapter::scan(home, now, &mut found);
    }
    found
}

// Refuse symbolic links, Windows junctions and other reparse points, including intermediate directories.
fn metadata(path: &Path) -> Option<fs::Metadata> {
    let m = fs::symlink_metadata(path).ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    (!m.file_type().is_symlink()).then_some(m)
}

fn directory(root: &Path, names: &[&str]) -> Option<PathBuf> {
    let mut path = root.to_owned();
    for name in names {
        path.push(name);
        if !metadata(&path)?.is_dir() {
            return None;
        }
    }
    Some(path)
}

fn entries(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .take(4096)
        .filter_map(|entry| entry.ok().map(|e| e.path()))
}

// Traversal is metadata-only and bounded even in unusually large project trees.
fn latest(path: &Path, depth: u8, budget: &mut usize, include_dirs: bool) -> Option<DateTime<Utc>> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    let m = metadata(path)?;
    let mut stamp = (m.is_file() || include_dirs)
        .then(|| m.modified().ok().map(DateTime::from))
        .flatten();
    if m.is_dir() && depth > 0 {
        for child in entries(path) {
            if *budget == 0 {
                break;
            }
            stamp = stamp.max(latest(&child, depth - 1, budget, include_dirs));
        }
    }
    stamp
}

fn tail_json(path: &Path) -> Vec<Value> {
    let Some(m) = metadata(path).filter(|m| m.is_file()) else {
        return vec![];
    };
    let Ok(mut file) = fs::File::open(path) else {
        return vec![];
    };
    let offset = m.len().saturating_sub(TAIL);
    if file
        .seek(SeekFrom::Start(offset.saturating_sub(1)))
        .is_err()
    {
        return vec![];
    }
    let reader = BufReader::new(file.take(TAIL + 1));
    reader
        .split(b'\n')
        .skip(usize::from(offset > 0))
        .filter_map(|line| serde_json::from_slice(&line.ok()?).ok())
        .collect()
}

fn timestamp(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(s) = value.as_str() {
        if let Ok(time) = s.parse() {
            return Some(time);
        }
    }
    let n = value.as_i64().or_else(|| value.as_str()?.parse().ok())?;
    if n >= 100_000_000_000 {
        DateTime::from_timestamp_millis(n)
    } else {
        DateTime::from_timestamp(n, 0)
    }
}

fn slug(value: &str) -> String {
    value
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn merge(
    s: &mut Snapshot,
    tx: &Transaction,
    found: Discovery,
    now: DateTime<Utc>,
) -> db::Result<()> {
    for (id, mut task) in found.tasks {
        if !db::allows_activity(tx, &task)? {
            continue;
        }
        match s.tasks.iter_mut().find(|t| t.id == id) {
            Some(old) if old.origin == TaskOrigin::Local && old.updated_at <= task.updated_at => {
                if task.updated_at - old.updated_at <= ACTIVE {
                    task.started_at = old.started_at;
                }
                *old = task;
            }
            None => s.tasks.push(task),
            _ => (),
        }
    }
    for task in &mut s.tasks {
        age(task, now);
    }
    s.tasks
        .retain(|t| t.origin != TaskOrigin::Local || now - t.updated_at <= RECENT);
    Ok(())
}

pub async fn scan(state: AppState, manual: bool) -> db::Result<()> {
    let _gate = state.scan_gate.lock().await;
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let enabled = state
            .data
            .lock()
            .map_err(|e| db::Error::Internal(e.to_string()))?
            .snapshot
            .settings
            .local_scanner_enabled;
        let scanning = manual || enabled;
        let found = if scanning {
            let home = env::var_os("USERPROFILE")
                .or_else(|| env::var_os("HOME"))
                .map(PathBuf::from);
            let appdata = env::var_os("APPDATA").map(PathBuf::from);
            discover(home.as_deref(), appdata.as_deref())
        } else {
            Discovery::default()
        };
        let mut agents = None;
        let now = Utc::now();
        state.change(|s, tx| {
            if scanning && (manual || s.settings.local_scanner_enabled) {
                agents = Some(found.agents.clone());
                merge(s, tx, found, now)
            } else {
                merge(s, tx, Discovery::default(), now)
            }
        })?;
        if let Some(agents) = agents {
            state.update_status(|s| {
                s.detected_agents = agents;
                s.last_scan_at = Some(now);
            });
        }
        Ok(())
    })
    .await
    .map_err(|e| db::Error::Internal(e.to_string()))?
}

pub async fn run(state: AppState) {
    loop {
        if let Err(e) = scan(state.clone(), false).await {
            eprintln!("LookIt scan: {e}");
        }
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn claude_ignores_partial_corrupt_and_stale_records_and_reads_project_mtime() {
        let dir = tempdir().unwrap();
        let root = dir.path().join(".claude");
        fs::create_dir_all(root.join("projects/metadata-only")).unwrap();
        fs::write(
            root.join("projects/metadata-only/session.jsonl"),
            "private transcript",
        )
        .unwrap();
        let now = Utc::now();
        let line = |name: &str, age: i64| {
            json!({"project":name,"timestamp":(now - Duration::minutes(age)).timestamp_millis(),"display":"private prompt"}).to_string()
        };
        let history = format!(
            "{}\n{}\ncorrupt\n{}\n{}\n{}\n",
            line("outside-tail", 0),
            "x".repeat(20000),
            line("D:\\Work One", 0),
            line("older", 4),
            line("expired", 21)
        );
        fs::write(root.join("history.jsonl"), history).unwrap();
        let mut found = Discovery::default();
        claude_adapter::scan(dir.path(), now, &mut found);
        assert_eq!(found.agents, ["claude"]);
        assert_eq!(found.tasks.len(), 3);
        assert_eq!(
            found.tasks["local-claude-d-work-one"].status,
            TaskStatus::Running
        );
        assert_eq!(
            found.tasks["local-claude-older"].status,
            TaskStatus::Completed
        );
        assert!(found.tasks.contains_key("local-claude-metadata-only"));
        assert!(!serde_json::to_string(&found.tasks)
            .unwrap()
            .contains("private"));
    }

    #[test]
    fn cursor_finds_project_and_worker_activity_without_opening_databases() {
        let dir = tempdir().unwrap();
        let project = dir.path().join(".cursor/projects/Example");
        let storage = dir.path().join("Cursor/User/globalStorage");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(storage.join("anysphere.cursor-agent-worker/worker-one")).unwrap();
        let file = project.join("state.vscdb");
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let _held = options.open(file).unwrap();
        let found = discover(Some(dir.path()), Some(dir.path()));
        assert_eq!(found.agents, ["cursor"]);
        assert!(found.tasks.contains_key("local-cursor-example"));
        assert!(found.tasks.contains_key("local-cursor-worker-one"));
    }

    #[test]
    fn codex_uses_index_title_and_latest_history_timestamp_without_prompt_text() {
        let dir = tempdir().unwrap();
        let root = dir.path().join(".codex");
        fs::create_dir(&root).unwrap();
        let now = Utc::now();
        let old = now - Duration::minutes(10);
        fs::write(
            root.join("session_index.jsonl"),
            format!(
                "invalid\n{}",
                json!({"id":"a-thread","thread_name":"Fixture title","updated_at":old})
            ),
        )
        .unwrap();
        fs::write(
            root.join("history.jsonl"),
            json!({"session_id":"a-thread","text":"private prompt","ts":now.timestamp()})
                .to_string(),
        )
        .unwrap();
        fs::write(
            root.join("auth.json"),
            json!({"id":"private","title":"private token","updated_at":now}).to_string(),
        )
        .unwrap();
        let found = discover(Some(dir.path()), None);
        assert_eq!(found.agents, ["codex"]);
        assert_eq!(found.tasks.len(), 1);
        let task = &found.tasks["local-codex-a-thread"];
        assert_eq!(task.title, "Fixture title");
        assert_eq!(task.updated_at.timestamp(), now.timestamp());
        assert_eq!(task.status, TaskStatus::Running);
        assert!(!serde_json::to_string(task).unwrap().contains("private"));
    }

    #[test]
    fn antigravity_uses_recent_conversation_and_truncates_unicode_heading() {
        let dir = tempdir().unwrap();
        let session = dir.path().join(".gemini/antigravity/brain/conv-id");
        fs::create_dir_all(&session).unwrap();
        fs::write(
            session.join("implementation_plan.md"),
            format!("private paragraph\n## {}\nprivate body", "界".repeat(70)),
        )
        .unwrap();
        let found = discover(Some(dir.path()), None);
        let task = &found.tasks["local-antigravity-conv-id"];
        assert_eq!(task.title, "界".repeat(48));
        assert_eq!(task.origin, TaskOrigin::Local);
        assert_eq!(task.status, TaskStatus::Running);
        let mut old = Discovery::default();
        antigravity_adapter::scan(dir.path(), Utc::now() + Duration::minutes(21), &mut old);
        assert!(old.tasks.is_empty());
        assert_eq!(old.agents, ["antigravity"]);
    }

    #[test]
    fn missing_corrupt_and_unrelated_files_are_silent() {
        let dir = tempdir().unwrap();
        assert!(discover(None, None).agents.is_empty());
        assert!(discover(Some(dir.path()), Some(dir.path()))
            .agents
            .is_empty());
        for root in [".claude", ".codex", ".cursor", ".gemini/antigravity"] {
            fs::create_dir_all(dir.path().join(root)).unwrap();
        }
        for file in [
            ".claude/history.jsonl",
            ".codex/session_index.jsonl",
            ".codex/history.jsonl",
        ] {
            fs::write(dir.path().join(file), [0xff, b'\n', b'{']).unwrap();
        }
        let found = discover(Some(dir.path()), None);
        assert_eq!(found.agents, ["claude", "cursor", "codex", "antigravity"]);
        assert!(found.tasks.is_empty());
    }

    #[test]
    fn merge_is_idempotent_honors_dismissal_and_ages_only_local_tasks() {
        let now = Utc::now();
        let mut db = Database::init(rusqlite::Connection::open_in_memory().unwrap(), now).unwrap();
        let scan = |stamp, at| {
            let mut found = Discovery::default();
            for key in ["one", "two"] {
                found.activity("cursor", key, "", "Fixture", stamp, at);
            }
            found
        };
        let first = "local-cursor-one";
        let second = "local-cursor-two";
        let mut telemetry = scan(now, now).tasks.remove(second).unwrap();
        telemetry.origin = TaskOrigin::Telemetry;
        telemetry.updated_at -= Duration::hours(2);
        db.change(now, |s, tx| {
            s.tasks.push(telemetry.clone());
            merge(s, tx, scan(now, now), now)
        })
        .unwrap();
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(now, now), now))
            .unwrap());
        let inactive = now + Duration::minutes(4);
        db.change(inactive, |s, tx| {
            merge(s, tx, Discovery::default(), inactive)
        })
        .unwrap();
        assert_eq!(
            db.snapshot
                .tasks
                .iter()
                .find(|t| t.id == first)
                .unwrap()
                .status,
            TaskStatus::Completed
        );
        db.change(inactive, |s, tx| db::dismiss(s, tx, first, inactive))
            .unwrap();
        assert!(!db
            .change(inactive, |s, tx| merge(
                s,
                tx,
                scan(inactive, inactive),
                inactive
            ))
            .unwrap());
        let later = inactive + Duration::seconds(1);
        assert!(db
            .change(later, |s, tx| merge(s, tx, scan(later, later), later))
            .unwrap());
        let expired = later + RECENT + Duration::seconds(1);
        db.change(expired, |s, tx| merge(s, tx, Discovery::default(), expired))
            .unwrap();
        assert!(!db.snapshot.tasks.iter().any(|t| t.id == first));
        assert_eq!(
            db.snapshot.tasks.iter().find(|t| t.id == second).unwrap(),
            &telemetry
        );
    }
}
