mod antigravity_adapter;
pub(crate) mod antigravity_cli;
pub(crate) mod antigravity_quota;
pub(crate) mod antigravity_setup;
mod claude_adapter;
mod codex_adapter;
pub(crate) use codex_adapter::RolloutCache;
mod cursor_adapter;
#[cfg(windows)]
mod watch;
mod workbuddy_adapter;

use crate::{
    db,
    models::{AgentTask, Snapshot, Source, SubscriptionQuota, TaskOrigin, TaskStatus},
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
    activity_only: bool,
    agents: Vec<String>,
    tasks: BTreeMap<String, AgentTask>,
    quotas: BTreeMap<String, SubscriptionQuota>,
    deleted_tasks: std::collections::HashSet<String>,
}

const NO_LOCAL_QUOTA: &str = "本地未提供实时额度，可手动校准或通过遥测上报";

// Keep a nearly full window distinguishable from an actual refill.
fn remaining_percent(percent: f64) -> u8 {
    if percent >= 100.0 {
        100
    } else {
        percent.round().clamp(0.0, 99.0) as u8
    }
}

// Deserialize key presence without retaining credential strings.
fn configured<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    use serde::Deserialize;
    Ok(Option::<std::borrow::Cow<'de, str>>::deserialize(d)?.is_some_and(|v| !v.trim().is_empty()))
}

fn detected(id: &str, name: &str, note: &str) -> SubscriptionQuota {
    SubscriptionQuota {
        provider_id: id.into(),
        name: name.into(),
        plan: "本地已检测".into(),
        windows: vec![],
        expires_on: None,
        auto_renew: None,
        reset_cards: 0,
        reset_card_limit: 0,
        reset_log: vec![],
        burn_rate: None,
        source: Source::Detected,
        status_note: Some(note.into()),
        last_synced_at: None,
        manual_expiry: false,
    }
}

impl Discovery {
    fn subscription(&mut self, id: &str, read: impl FnOnce() -> SubscriptionQuota) {
        if self.activity_only {
            self.agents.push(id.into());
        } else {
            self.tool(read());
        }
    }
    fn tool(&mut self, quota: SubscriptionQuota) {
        self.agents.push(quota.provider_id.clone());
        self.quotas.insert(quota.provider_id.clone(), quota);
    }
    fn activity(
        &mut self,
        agent: &str,
        key: &str,
        workspace: &str,
        title: &str,
        stamp: DateTime<Utc>,
        now: DateTime<Utc>,
    ) {
        if !key.is_empty() {
            self.record(local_task(agent, key, workspace, title, stamp), now);
        }
    }

    fn record(&mut self, mut task: AgentTask, now: DateTime<Utc>) {
        if task.updated_at > now || now - task.updated_at > retention(&task) {
            return;
        }
        if self.tasks.get(&task.id).is_some_and(|old| {
            (old.updated_at, old.status_reported) >= (task.updated_at, task.status_reported)
        }) {
            return;
        }
        age(&mut task, now);
        self.tasks.insert(task.id.clone(), task);
    }
}

fn local_task(
    agent: &str,
    key: &str,
    workspace: &str,
    title: &str,
    stamp: DateTime<Utc>,
) -> AgentTask {
    let name = match agent {
        "claude" => "Claude",
        "cursor" => "Cursor",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "workbuddy" => "WorkBuddy",
        other => other,
    };
    AgentTask {
        id: format!("local-{agent}-{key}"),
        agent_id: agent.into(),
        agent_name: name.into(),
        workspace: workspace
            .chars()
            .filter(|c| !c.is_control())
            .take(1024)
            .collect(),
        title: title.chars().filter(|c| !c.is_control()).take(48).collect(),
        updated_at: stamp,
        origin: TaskOrigin::Local,
        started_at: stamp,
        finished_at: None,
        status: TaskStatus::Running,
        status_reported: false,
        progress: None,
        step: 0,
        total_steps: 0,
        current_step: "检测到本地活动".into(),
    }
}

fn report(task: &mut AgentTask, status: TaskStatus, label: &str) {
    task.status_reported = true;
    task.status = status;
    task.current_step = label.into();
    task.finished_at =
        matches!(status, TaskStatus::Completed | TaskStatus::Failed).then_some(task.updated_at);
    task.progress = (status == TaskStatus::Completed).then_some(1.0);
}

fn retention(task: &AgentTask) -> Duration {
    if task.status_reported {
        Duration::days(1)
    } else {
        RECENT
    }
}

fn age(task: &mut AgentTask, now: DateTime<Utc>) {
    if task.origin == TaskOrigin::Local
        && !task.status_reported
        && task.status == TaskStatus::Completed
        && task.current_step == "本地活动已静止"
    {
        task.status = TaskStatus::Idle;
        task.current_step = "近期无本地活动".into();
        task.finished_at = None;
        task.progress = None;
    }
    if task.origin == TaskOrigin::Local
        && !task.status_reported
        && task.status == TaskStatus::Running
        && now - task.updated_at > ACTIVE
    {
        task.status = TaskStatus::Idle;
        task.current_step = "近期无本地活动".into();
    }
}

// A closed WAL database may have no sidecars. In that case use immutable mode
// to prevent SQLite from creating files in the provider directory.
fn read_db(path: &Path) -> Option<rusqlite::Connection> {
    use rusqlite::{Connection, OpenFlags};
    metadata(path).filter(|m| m.is_file())?;
    let sidecar = |suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let file = PathBuf::from(name);
        match fs::symlink_metadata(&file) {
            Ok(_) => metadata(&file).filter(|m| m.is_file()).map(|_| true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
            _ => None,
        }
    };
    let wal = sidecar("-wal")?;
    let shm = sidecar("-shm")?;
    sidecar("-journal")?;
    if wal && !shm {
        return None;
    }
    let mut uri = reqwest::Url::from_file_path(path).ok()?;
    let mut header = [0; 20];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    if !wal && header[18] == 2 {
        uri.set_query(Some("immutable=1"));
    }
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    db.busy_timeout(std::time::Duration::from_millis(40)).ok()?;
    Some(db)
}

#[cfg(test)]
fn discover(home: Option<&Path>, appdata: Option<&Path>) -> Discovery {
    discover_selected(home, appdata, &[], &mut RolloutCache::default())
}

fn discover_selected(
    home: Option<&Path>,
    appdata: Option<&Path>,
    providers: &[&str],
    cache: &mut RolloutCache,
) -> Discovery {
    let selected = |id| providers.is_empty() || providers.contains(&id);
    let mut found = Discovery {
        activity_only: !providers.is_empty(),
        ..Default::default()
    };
    let now = Utc::now();
    if let Some(home) = home.filter(|_| selected("claude")) {
        claude_adapter::scan(home, now, &mut found);
    }
    if selected("cursor") {
        cursor_adapter::scan(home, appdata, now, &mut found);
    }
    if let Some(home) = home {
        if selected("codex") {
            codex_adapter::scan(home, now, &mut found, cache);
        }
        if selected("antigravity") {
            antigravity_adapter::scan(home, now, &mut found);
        }
    }
    if selected("workbuddy") {
        workbuddy_adapter::scan(home, appdata, now, &mut found);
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
    if !metadata(root)?.is_dir() {
        return None;
    }
    let mut path = root.to_owned();
    for name in names {
        path.push(name);
        if !metadata(&path)?.is_dir() {
            return None;
        }
    }
    Some(path)
}

fn modified_file(path: &Path) -> Option<DateTime<Utc>> {
    metadata(path)
        .filter(|m| m.is_file())?
        .modified()
        .ok()
        .map(DateTime::from)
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

// Deserialize only the adapter's allowlisted fields. Never propagate configuration contents or parse errors.
fn read_config<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    metadata(path).filter(|m| m.is_file() && m.len() <= LIMIT)?;
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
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
    for (id, incoming) in found.quotas {
        let dismissed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM dismissed_quotas WHERE id=?)",
            [&id],
            |r| r.get(0),
        )?;
        if dismissed {
            continue;
        }
        if let Some(old) = s.quotas.iter_mut().find(|q| q.provider_id == id) {
            merge_quota(old, incoming);
        } else {
            s.quotas.push(incoming);
        }
    }
    s.tasks
        .retain(|t| t.origin != TaskOrigin::Local || !found.deleted_tasks.contains(&t.id));
    for (id, mut task) in found.tasks {
        if !db::allows_activity(tx, &task)? {
            continue;
        }
        match s.tasks.iter_mut().find(|t| t.id == id) {
            Some(old) if old.origin == TaskOrigin::Local && old.updated_at <= task.updated_at => {
                if task.started_at == task.updated_at
                    && task.updated_at - old.updated_at <= ACTIVE
                    && (old.finished_at.is_none() || task.updated_at == old.updated_at)
                {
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
        .retain(|t| t.origin != TaskOrigin::Local || now - t.updated_at <= retention(t));
    Ok(())
}

pub(crate) fn merge_quota(old: &mut SubscriptionQuota, mut incoming: SubscriptionQuota) {
    if incoming.source == Source::Detected {
        if old.source == Source::Detected {
            old.plan = incoming.plan;
            old.expires_on = incoming.expires_on;
            old.status_note = incoming.status_note;
        }
        return;
    }
    if old.last_synced_at > incoming.last_synced_at
        || (old.source == Source::Manual && old.last_synced_at == incoming.last_synced_at)
    {
        return;
    }
    let keep_expiry = old.manual_expiry
        || (old.source == Source::Manual
            && old.last_synced_at.is_none()
            && old.expires_on.is_some());
    if keep_expiry || incoming.expires_on.is_none() {
        incoming.expires_on = old.expires_on;
        incoming.manual_expiry = keep_expiry;
    }
    incoming.auto_renew = old.auto_renew;
    if old.reset_card_limit > 0 || !old.reset_log.is_empty() {
        incoming.reset_cards = old.reset_cards;
        incoming.reset_card_limit = old.reset_card_limit;
        incoming.reset_log = std::mem::take(&mut old.reset_log);
    }
    // A repeated sample must not undo an intervening reset-card use.
    if old.source == Source::Live && old.last_synced_at == incoming.last_synced_at {
        incoming.windows = std::mem::take(&mut old.windows);
    }
    *old = incoming;
}

pub async fn scan(state: AppState, manual: bool) -> db::Result<()> {
    scan_selected(state, manual, Vec::new()).await
}

async fn scan_selected(
    state: AppState,
    manual: bool,
    providers: Vec<&'static str>,
) -> db::Result<()> {
    let mut cache = state.scan_gate.clone().lock_owned().await;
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
            discover_selected(home.as_deref(), appdata.as_deref(), &providers, &mut cache)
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
                if providers.is_empty() {
                    s.detected_agents = agents;
                } else {
                    s.detected_agents
                        .retain(|id| !providers.contains(&id.as_str()));
                    s.detected_agents.extend(agents);
                }
                s.detected_agents.sort();
                s.last_scan_at = Some(now);
            });
        }
        Ok(())
    })
    .await
    .map_err(|e| db::Error::Internal(e.to_string()))?
}

pub async fn run(state: AppState) {
    #[cfg(windows)]
    let mut watcher = watch::Watcher::default();
    let mut next_full = std::time::Instant::now();
    loop {
        let full = std::time::Instant::now() >= next_full;
        #[cfg(windows)]
        let providers = {
            let enabled = state
                .data
                .lock()
                .is_ok_and(|db| db.snapshot.settings.local_scanner_enabled);
            watcher.changes(enabled, full)
        };
        #[cfg(not(windows))]
        let providers: Vec<&str> = Vec::new();
        if full || !providers.is_empty() {
            if let Err(e) =
                scan_selected(state.clone(), false, if full { vec![] } else { providers }).await
            {
                eprintln!("LookIt scan: {e}");
            }
            if full {
                next_full = std::time::Instant::now()
                    + std::time::Duration::from_secs(if cfg!(windows) { 12 } else { 3 });
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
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
        assert_eq!(found.tasks["local-claude-older"].status, TaskStatus::Idle);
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
    fn detected_membership_reads_only_supported_billing_fields() {
        let dir = tempdir().unwrap();
        let home = dir.path();
        let claude = home.join(".claude");
        let storage = home.join("Cursor/User/globalStorage");
        for path in [&claude, &storage, &home.join(".gemini/antigravity")] {
            fs::create_dir_all(path).unwrap();
        }
        let conn = rusqlite::Connection::open(storage.join("state.vscdb")).unwrap();
        conn.execute_batch("CREATE TABLE ItemTable(key TEXT PRIMARY KEY,value BLOB);
            INSERT INTO ItemTable VALUES('cursorAuth/stripeMembershipType','pro'), ('cursorAuth/stripeSubscriptionStatus','active'),
            ('cursorAuth/cachedEmail','private@example.invalid')").unwrap();
        let settings = claude.join("settings.json");
        fs::write(&settings, json!({"env":{"ANTHROPIC_BASE_URL":"https://private@relay.example.invalid/path?key=private",
            "ANTHROPIC_API_KEY":"private"}}).to_string()).unwrap();
        let scan = || discover(Some(home), Some(home)).quotas;
        let qs = scan();
        assert_eq!(qs["cursor"].plan, "Pro");
        assert!(qs["cursor"]
            .status_note
            .as_ref()
            .unwrap()
            .contains("active"));
        assert_eq!(qs["claude"].plan, "自定义 API");
        assert_eq!(
            qs["claude"].status_note.as_deref(),
            Some("中转接口: relay.example.invalid · 无订阅配额窗口")
        );
        for q in qs.values() {
            assert_eq!(q.source, Source::Detected);
            assert!(q.expires_on.is_none() && q.auto_renew.is_none() && q.windows.is_empty());
            assert_eq!(
                (q.reset_cards, q.reset_card_limit, q.reset_log.len()),
                (0, 0, 0)
            );
            assert!(!serde_json::to_string(q).unwrap().contains("private"));
        }
        fs::write(&settings, r#"{"env":{"ANTHROPIC_BASE_URL":"https://api.anthropic.com/v1","ANTHROPIC_AUTH_TOKEN":"private"}}"#).unwrap();
        assert_eq!(scan()["claude"].plan, "API Key");
        fs::write(&settings, "{}").unwrap();
        fs::write(claude.join(".credentials.json"), r#"{"claudeAiOauth":{"subscriptionType":"max","rateLimitTier":"default_claude_max_20x","accessToken":"private"}}"#).unwrap();
        assert_eq!(scan()["claude"].plan, "Max 20x");
        fs::write(claude.join(".credentials.json"), "{}").unwrap();
        fs::write(
            home.join(".claude.json"),
            r#"{"oauthAccount":{"subscriptionType":"team"}}"#,
        )
        .unwrap();
        assert_eq!(scan()["claude"].plan, "Team");
    }

    #[test]
    fn quota_scans_respect_dismissals_manual_overrides_and_true_sample_times() {
        let now = Utc::now();
        let dir = tempdir().unwrap();
        let path = dir.path().join("lookit.db");
        let mut db = Database::open(&path).unwrap();
        let local = detected("claude", "Claude", NO_LOCAL_QUOTA);
        let scan = |q: &SubscriptionQuota| {
            let mut found = Discovery::default();
            found.tool(q.clone());
            found
        };
        let mut manual = crate::models::fixtures::quota("claude", now);
        manual.expires_on = Some(now.date_naive());
        manual.use_reset_card("week", now).unwrap();
        let real_expiry = now.date_naive() + Duration::days(7);
        db.change(now, |s, tx| merge(s, tx, scan(&local), now))
            .unwrap();
        assert_eq!(db.snapshot.quotas, [local.clone()]);
        db.change(now, |s, tx| db::delete_quota(s, tx, "claude"))
            .unwrap();
        drop(db);
        let mut db = Database::open(&path).unwrap();
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(&local), now))
            .unwrap());
        assert!(db.snapshot.quotas.is_empty());
        db.change(now, |s, tx| {
            db::upsert_manual_quota(s, tx, manual.clone(), now)
        })
        .unwrap();
        manual = db.snapshot.quotas[0].clone();
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(&local), now))
            .unwrap());
        let mut live = local.clone();
        live.source = Source::Live;
        live.windows = manual.windows[..1].to_vec();
        live.windows[0].remaining = 17;
        live.plan = "Pro".into();
        live.expires_on = Some(real_expiry);
        live.last_synced_at = Some(now - Duration::seconds(1));
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(&live), now))
            .unwrap());
        live.last_synced_at = Some(now + Duration::seconds(1));
        assert!(db
            .change(now, |s, tx| merge(s, tx, scan(&live), now))
            .unwrap());
        let q = &db.snapshot.quotas[0];
        assert_eq!(q.windows, live.windows);
        assert_eq!(q.expires_on, manual.expires_on);
        assert_eq!(q.reset_log, manual.reset_log);
        assert_eq!(
            (q.reset_cards, q.reset_card_limit),
            (manual.reset_cards, manual.reset_card_limit)
        );
        assert_eq!(q.source, Source::Live);
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(&live), now))
            .unwrap());
        assert!(!db
            .change(now, |s, tx| merge(s, tx, scan(&local), now))
            .unwrap());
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
            TaskStatus::Idle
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
