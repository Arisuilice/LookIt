use super::*;
use crate::models::{Cadence, QuotaWindow};
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

fn plan(value: &str) -> Option<&'static str> {
    Some(match value {
        "prolite" => "Pro Lite",
        "pro" => "Pro",
        "plus" => "Plus",
        "team" => "Team",
        "enterprise" => "Enterprise",
        "free" => "Free",
        _ => return None,
    })
}

fn decode_base64url(encoded: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut buffer, mut bits) = (0u16, 0);
    for c in encoded.trim_end_matches('=').bytes() {
        let n = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u16::from(n);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    (bits < 6 && buffer == 0).then_some(bytes)
}

#[derive(Deserialize, Default)]
struct Auth {
    auth_mode: Option<String>,
    #[serde(default, rename = "OPENAI_API_KEY", deserialize_with = "configured")]
    api_key: bool,
    tokens: Option<Tokens>,
}
#[derive(Deserialize)]
struct Tokens {
    id_token: Option<String>,
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct Claims {
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Subscription,
}
#[derive(Deserialize, Default)]
struct Subscription {
    chatgpt_plan_type: Option<String>,
    chatgpt_subscription_active_until: Option<String>,
}

fn claims(token: &str) -> Option<Subscription> {
    let payload = decode_base64url(token.split('.').nth(1)?)?;
    serde_json::from_slice::<Claims>(&payload)
        .ok()
        .map(|c| c.auth)
}

#[derive(Clone, Deserialize)]
struct Usage {
    used_percent: f64,
    window_minutes: u32,
    resets_at: i64,
}
impl Usage {
    fn window(&self, slot: &str) -> Option<QuotaWindow> {
        let hours = self.window_minutes.div_ceil(60);
        if hours > 8784 {
            return None;
        }
        let at = DateTime::from_timestamp(self.resets_at, 0)?;
        let (id, label, cadence) = match self.window_minutes {
            ..=360 => ("session", format!("{hours}h 窗口"), Cadence::Rolling),
            1440 => ("daily", "日额度".into(), Cadence::Daily),
            10080 => ("week", "周额度".into(), Cadence::Weekly),
            _ => (slot, format!("{hours}h 窗口"), Cadence::Rolling),
        };
        Some(QuotaWindow {
            id: id.into(),
            label,
            cadence,
            period_hours: Some(hours.max(1)),
            billing_day: at.day(),
            remaining: super::remaining_percent(100.0 - self.used_percent),
            resets_at: Some(at),
        })
    }
}
#[derive(Clone, Deserialize)]
struct Limits {
    limit_id: Option<String>,
    plan_type: Option<String>,
    primary: Option<Usage>,
    secondary: Option<Usage>,
}
#[derive(Deserialize)]
struct Event {
    timestamp: DateTime<Utc>,
    #[serde(rename = "type")]
    kind: String,
    payload: Payload,
}
#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: String,
    rate_limits: Option<Limits>,
}

fn rollout_paths(
    dir: &Path,
    depth: u8,
    budget: &mut usize,
    files: &mut Vec<(std::time::SystemTime, PathBuf)>,
) {
    let mut dirs = Vec::new();
    for path in entries(dir) {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Some(m) = metadata(&path) else { continue };
        if m.is_dir() && depth > 0 {
            dirs.push(path);
        } else if m.is_file()
            && path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("rollout-") && s.ends_with(".jsonl"))
        {
            if let Ok(at) = m.modified() {
                files.push((at, path));
            }
        }
    }
    // Codex uses YYYY/MM/DD. Prioritize recent directories if the metadata budget runs out.
    dirs.sort_unstable();
    for child in dirs.into_iter().rev() {
        if *budget == 0 {
            break;
        }
        rollout_paths(&child, depth - 1, budget, files);
    }
}

#[derive(Default, Clone)]
struct Rollouts {
    limits: BTreeMap<DateTime<Utc>, Limits>,
    activity: BTreeMap<String, (DateTime<Utc>, Option<TaskStatus>)>,
    guardian_ids: std::collections::BTreeSet<String>,
}

struct ThreadInfo {
    guardian: bool,
    name: Option<String>,
}

fn guardian_source(source: &Value) -> bool {
    source.as_str() == Some("guardian_review")
        || matches!(
            source.pointer("/subagent/other").and_then(Value::as_str),
            Some("guardian" | "guardian_review")
        )
}

fn thread_info(root: &Path, now: DateTime<Utc>) -> BTreeMap<String, ThreadInfo> {
    let mut info = BTreeMap::new();
    let Some(db) = read_db(&root.join("state_5.sqlite")) else {
        return info;
    };
    let Ok(mut query) = db
        .prepare(
            "SELECT id, source, thread_source, substr(name,1,96) FROM threads
        WHERE updated_at >= ? ORDER BY updated_at DESC LIMIT 4096",
        )
        .or_else(|_| {
            db.prepare(
                "SELECT id, source, NULL, NULL FROM threads
            WHERE updated_at >= ? ORDER BY updated_at DESC LIMIT 4096",
            )
        })
    else {
        return info;
    };
    let Ok(rows) = query.query_map([(now - Duration::days(1)).timestamp()], |r| {
        let source: String = r.get(1)?;
        let kind: Option<String> = r.get(2)?;
        let guardian = kind.as_deref() == Some("guardian_review")
            || source == "guardian_review"
            || serde_json::from_str(&source).is_ok_and(|v| guardian_source(&v));
        Ok((
            r.get(0)?,
            ThreadInfo {
                guardian,
                name: r.get(3)?,
            },
        ))
    }) else {
        return info;
    };
    info.extend(rows.flatten());
    info
}

fn rollout_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    uuid::Uuid::parse_str(stem.get(stem.len().checked_sub(36)?..)?)
        .ok()
        .map(|id| id.to_string())
}

// The first session_meta record survives even when the event tail has rolled past it.
fn guardian_header(file: &mut fs::File) -> bool {
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "type")]
        kind: String,
        payload: HeaderPayload,
    }
    #[derive(Deserialize)]
    struct HeaderPayload {
        source: Value,
    }
    let mut first = Vec::new();
    if BufReader::new(file.take(256 * 1024))
        .read_until(b'\n', &mut first)
        .is_err()
    {
        return false;
    }
    serde_json::from_slice::<Header>(&first)
        .is_ok_and(|h| h.kind == "session_meta" && guardian_source(&h.payload.source))
}

#[derive(Default)]
pub(crate) struct RolloutCache(BTreeMap<PathBuf, (std::time::SystemTime, u64, Rollouts)>);

fn samples(
    root: &Path,
    now: DateTime<Utc>,
    cache: &mut RolloutCache,
    info: &BTreeMap<String, ThreadInfo>,
) -> Rollouts {
    let mut result = Rollouts::default();
    result.guardian_ids.extend(
        info.iter()
            .filter(|(_, t)| t.guardian)
            .map(|(id, _)| id.clone()),
    );
    let Some(dir) = directory(root, &["sessions"]) else {
        return result;
    };
    let mut files = vec![];
    rollout_paths(&dir, 4, &mut 4096, &mut files);
    files.sort_unstable_by(|a, b| b.cmp(a));
    let mut previous = std::mem::take(&mut cache.0);
    let mut ordinary = 0;
    let mut inspected = 0;
    for (at, path) in files {
        let id = rollout_id(&path);
        if id
            .as_ref()
            .is_some_and(|id| result.guardian_ids.contains(id))
        {
            continue;
        }
        if inspected == 64 {
            break;
        }
        inspected += 1;
        let Some(len) = metadata(&path).filter(|m| m.is_file()).map(|m| m.len()) else {
            continue;
        };
        let parsed = match previous.remove(&path) {
            Some((stamp, size, parsed)) if stamp == at && size == len => parsed,
            _ => match parse_rollout(&path, len, now, id.as_deref()) {
                Some(parsed) => parsed,
                None => continue,
            },
        };
        if !parsed.guardian_ids.is_empty() {
            result
                .guardian_ids
                .extend(parsed.guardian_ids.iter().cloned());
            cache.0.insert(path, (at, len, parsed));
            continue;
        }
        result.activity.extend(parsed.activity.clone());
        result.limits.extend(parsed.limits.clone());
        cache.0.insert(path, (at, len, parsed));
        ordinary += 1;
        if ordinary == 12 {
            break;
        }
    }
    result
}

fn parse_rollout(path: &Path, len: u64, now: DateTime<Utc>, id: Option<&str>) -> Option<Rollouts> {
    const LIMIT: u64 = 256 * 1024;
    let mut result = Rollouts::default();
    let mut f = fs::File::open(path).ok()?;
    if let Some(id) = id.filter(|_| guardian_header(&mut f)) {
        result.guardian_ids.insert(id.to_owned());
        return Some(result);
    }
    let start = len.saturating_sub(LIMIT + 1);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    f.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    let mut activity = None;
    for line in bytes.split(|&b| b == b'\n').skip(usize::from(start > 0)) {
        if !std::str::from_utf8(line).is_ok_and(|s| s.contains("\"event_msg\"")) {
            continue;
        }
        let Ok(event) = serde_json::from_slice::<Event>(line) else {
            continue;
        };
        if event.kind != "event_msg" {
            continue;
        }
        let at = event.timestamp;
        let kind = event.payload.kind.as_str();
        if kind == "token_count" {
            if let Some(limits) = event.payload.rate_limits {
                result.limits.insert(at, limits);
            }
        }
        if at > now || now - at > RECENT {
            continue;
        }
        let status = match kind {
            "task_complete" | "turn_complete" => Some(TaskStatus::Completed),
            "turn_aborted" => Some(TaskStatus::Idle),
            "task_started" | "user_message" => Some(TaskStatus::Running),
            "agent_message" | "item_completed" | "token_count" => {
                activity.and_then(|(_, status)| status)
            }
            _ => continue,
        };
        if activity.is_none_or(|(previous, _)| at >= previous) {
            activity = Some((at, status));
        }
    }
    if let (Some(id), Some(activity)) = (id, activity) {
        result.activity.insert(id.to_owned(), activity);
    }
    Some(result)
}

#[cfg(test)]
fn subscription(root: &Path) -> SubscriptionQuota {
    quota_from_samples(
        root,
        samples(
            root,
            Utc::now(),
            &mut RolloutCache::default(),
            &BTreeMap::new(),
        )
        .limits,
    )
}

fn quota_from_samples(
    root: &Path,
    mut samples: BTreeMap<DateTime<Utc>, Limits>,
) -> SubscriptionQuota {
    let mut q = detected("codex", "ChatGPT / Codex", NO_LOCAL_QUOTA);
    let auth = read_config::<Auth>(&root.join("auth.json")).unwrap_or_default();
    let membership = auth.tokens.as_ref().and_then(|t| {
        [&t.id_token, &t.access_token]
            .into_iter()
            .flatten()
            .find_map(|token| claims(token))
    });
    if auth.auth_mode.as_deref() == Some("apikey")
        || (membership.is_none()
            && (auth.api_key || env::var_os("OPENAI_API_KEY").is_some_and(|v| !v.is_empty())))
    {
        q.plan = "API Key".into();
        q.status_note = Some("按量 API 模式 · 无周期订阅额度".into());
        return q;
    }
    let subscription = membership.unwrap_or_default();
    let auth_plan = subscription.chatgpt_plan_type.as_deref().and_then(plan);
    if let Some(p) = auth_plan {
        q.plan = p.into();
    }
    q.expires_on = subscription
        .chatgpt_subscription_active_until
        .as_deref()
        .and_then(|s| {
            DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|at| at.date_naive())
                .or_else(|| s.parse::<NaiveDate>().ok())
        });
    let Some((at, latest)) = samples.pop_last() else {
        return q;
    };
    if let Some(p) = auth_plan.or_else(|| latest.plan_type.as_deref().and_then(plan)) {
        q.plan = p.into();
    }
    for (slot, usage) in [
        ("primary", &latest.primary),
        ("secondary", &latest.secondary),
    ] {
        let Some(usage) = usage else { continue };
        let Some(mut w) = usage.window(slot) else {
            continue;
        };
        if q.windows.iter().any(|other| other.id == w.id) {
            w.id = slot.into();
        }
        if q.burn_rate.is_none() {
            q.burn_rate = samples.iter().find_map(|(before, previous)| {
                if previous.limit_id != latest.limit_id {
                    return None;
                }
                let prev = (if slot == "primary" {
                    &previous.primary
                } else {
                    &previous.secondary
                })
                .as_ref()?;
                let millis = (at - *before).num_milliseconds();
                if millis <= 0
                    || prev.window_minutes != usage.window_minutes
                    || prev.resets_at != usage.resets_at
                    || prev.used_percent > usage.used_percent
                {
                    return None;
                }
                Some((usage.used_percent - prev.used_percent) * 3_600_000.0 / millis as f64)
            });
        }
        q.windows.push(w);
    }
    if !q.windows.is_empty() {
        q.source = Source::Live;
        q.last_synced_at = Some(at);
        q.status_note = None;
    }
    q
}

pub(super) fn scan(
    home: &Path,
    now: DateTime<Utc>,
    found: &mut Discovery,
    cache: &mut RolloutCache,
) {
    let Some(root) = directory(home, &[".codex"]) else {
        return;
    };
    let info = thread_info(&root, now);
    let rollouts = samples(&root, now, cache, &info);
    for id in &rollouts.guardian_ids {
        let key: String = slug(id).chars().take(32).collect();
        found.deleted_tasks.insert(format!("local-codex-{key}"));
    }
    found.subscription("codex", || quota_from_samples(&root, rollouts.limits));
    let mut threads = BTreeMap::new();
    for file in ["history.jsonl", "session_index.jsonl"] {
        for row in tail_json(&root.join(file)) {
            let Some(id) = row
                .get("id")
                .or_else(|| row.get("session_id"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if rollouts.guardian_ids.contains(id) {
                continue;
            }
            let Some(at) = ["updated_at", "timestamp", "ts"]
                .iter()
                .find_map(|k| row.get(k).and_then(timestamp))
            else {
                continue;
            };
            if at > now {
                continue;
            }
            let entry = threads.entry(id.to_owned()).or_insert((at, None));
            entry.0 = at.max(entry.0);
            if let Some(title) = row
                .get("thread_name")
                .or_else(|| row.get("title"))
                .and_then(Value::as_str)
            {
                if entry.1.as_ref().is_none_or(|(last, _)| at >= *last) {
                    entry.1 = Some((at, title.to_owned()));
                }
            }
        }
    }
    for (id, (at, status)) in rollouts.activity {
        let title = threads
            .remove(&id)
            .and_then(|(_, t)| t.map(|(_, s)| s))
            .or_else(|| info.get(&id)?.name.clone().filter(|n| !n.trim().is_empty()))
            .unwrap_or_else(|| "Codex 会话".into());
        let key: String = slug(&id).chars().take(32).collect();
        let mut task = local_task("codex", &key, "", &title, at);
        match status {
            Some(TaskStatus::Completed) => report(&mut task, TaskStatus::Completed, "本轮已完成"),
            Some(TaskStatus::Idle) => report(&mut task, TaskStatus::Idle, "本轮已停止"),
            _ => (),
        }
        found.record(task, now);
    }
    for (id, (at, title)) in threads {
        let key: String = slug(&id).chars().take(32).collect();
        let name = title.map(|(_, t)| t).unwrap_or_else(|| "Codex 会话".into());
        found.activity("codex", &key, "", &name, at, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guardian_sources_are_removed_from_local_history_while_named_user_threads_remain() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".codex");
        fs::create_dir_all(root.join("sessions")).unwrap();
        let db = rusqlite::Connection::open(root.join("state_5.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE threads(id TEXT, source TEXT, thread_source TEXT, name TEXT, updated_at INTEGER)").unwrap();
        let now = Utc::now();
        let indexed = uuid::Uuid::new_v4().to_string();
        let header_only = uuid::Uuid::new_v4().to_string();
        let real = uuid::Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO threads VALUES(?1,?2,'subagent',NULL,?3)",
            rusqlite::params![
                indexed,
                r#"{"subagent":{"other":"guardian"}}"#,
                now.timestamp()
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES(?1,'vscode','user','Guardian review',?2)",
            rusqlite::params![real, now.timestamp()],
        )
        .unwrap();
        fs::write(
            root.join("session_index.jsonl"),
            json!({"id": indexed,"thread_name":"Guardian review","updated_at":now}).to_string(),
        )
        .unwrap();
        for (id, source) in [
            (&header_only, json!({"subagent":{"other":"guardian"}})),
            (&real, json!("vscode")),
        ] {
            fs::write(
                root.join("sessions").join(format!("rollout-{id}.jsonl")),
                format!(
                    "{}\n{}\n",
                    json!({"type":"session_meta","payload":{"source":source}}),
                    json!({"type":"event_msg","timestamp":now,"payload":{"type":"task_complete"}})
                ),
            )
            .unwrap();
        }
        let found = discover(Some(home.path()), None);
        assert_eq!(found.tasks.len(), 1);
        let task = found.tasks.values().next().unwrap();
        assert_eq!(
            (task.status, task.title.as_str()),
            (TaskStatus::Completed, "Guardian review")
        );
        let mut ledger =
            db::Database::init(rusqlite::Connection::open_in_memory().unwrap(), now).unwrap();
        ledger
            .change(now, |s, tx| {
                for id in [indexed, header_only] {
                    s.tasks
                        .push(local_task("codex", &id[..32], "", "Old review", now));
                }
                merge(s, tx, found, now)
            })
            .unwrap();
        assert_eq!(ledger.snapshot.tasks.len(), 1);
        assert_eq!(
            ledger.snapshot.tasks[0].id,
            format!("local-codex-{}", &real[..32])
        );
    }

    #[test]
    fn rollout_events_finish_and_resume_the_same_indexed_task() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".codex");
        fs::create_dir_all(root.join("sessions")).unwrap();
        let now = Utc::now();
        let id = uuid::Uuid::new_v4().to_string();
        fs::write(
            root.join("session_index.jsonl"),
            json!({"id":id,"thread_name":"Build","updated_at":now}).to_string(),
        )
        .unwrap();
        let path = root
            .join("sessions")
            .join(format!("rollout-2026-11-30-{id}.jsonl"));
        let mut cache = RolloutCache::default();
        for (kind, status) in [
            ("task_complete", TaskStatus::Completed),
            ("task_started", TaskStatus::Running),
            ("turn_aborted", TaskStatus::Idle),
        ] {
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .unwrap();
            writeln!(
                f,
                "{}",
                json!({"type":"event_msg","timestamp":Utc::now(),"payload":{"type":kind}})
            )
            .unwrap();
            drop(f);
            let mut found = Discovery::default();
            scan(dir.path(), Utc::now(), &mut found, &mut cache);
            assert_eq!(found.tasks.len(), 1);
            let task = found.tasks.values().next().unwrap();
            assert_eq!((task.status, task.title.as_str()), (status, "Build"));
        }
    }

    fn auth_file(root: &Path) {
        // Synthetic JWT payload only, with an invalid ID token to exercise access-token fallback.
        let claims = json!({"https://api.openai.com/auth": {"chatgpt_plan_type":"prolite",
            "chatgpt_subscription_active_until":"2026-12-01T00:00:00Z"}, "email":"private@example.invalid"});
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut encoded = String::new();
        for chunk in claims.to_string().as_bytes().chunks(3) {
            let n = u32::from_be_bytes([
                0,
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ]);
            for shift in [18, 12, 6, 0].into_iter().take(chunk.len() + 1) {
                encoded.push(ALPHABET[((n >> shift) & 63) as usize] as char);
            }
        }
        fs::write(
            root.join("auth.json"),
            json!({"tokens": {
                "id_token":"invalid", "access_token":format!("fixture.{encoded}.fixture")
            }})
            .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn latest_event_across_rollouts_supplies_only_observed_windows_and_claims() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        auth_file(root);
        let days = root.join("sessions/2026/11/30");
        fs::create_dir_all(&days).unwrap();
        let now = Utc::now();
        let reset = (now + Duration::days(4)).timestamp();
        let event = |at, used, secondary| {
            json!({"timestamp":at, "type":"event_msg",
            "payload":{"type":"token_count","rate_limits":{"limit_id":"codex","plan_type":"plus",
            "primary":{"used_percent":used,"window_minutes":10080,"resets_at":reset},"secondary":secondary}}})
        };
        fs::write(
            days.join("rollout-new.jsonl"),
            format!(
                "{}\n{}",
                event(now, 50.0, Value::Null),
                "x".repeat(32 * 1024)
            ),
        )
        .unwrap();
        let secondary = json!({"used_percent":99.0,"window_minutes":300,"resets_at":reset});
        fs::write(days.join("rollout-old.jsonl"), format!("{}\n{}\n{}",
            event(now - Duration::hours(2), 40.0, secondary),
            json!({"timestamp":now + Duration::minutes(1),"type":"event_msg","payload":{"type":"token_count","rate_limits":null}}),
            json!({"timestamp":now + Duration::minutes(1),"type":"response_item","payload":event(now, 99.0, Value::Null)["payload"]}))).unwrap();
        let q = subscription(root);
        assert_eq!(q.source, Source::Live);
        assert_eq!(q.last_synced_at, Some(now));
        assert_eq!(q.plan, "Pro Lite");
        assert_eq!(q.expires_on.unwrap().to_string(), "2026-12-01");
        assert_eq!(q.windows.len(), 1);
        let w = &q.windows[0];
        assert_eq!(
            (w.id.as_str(), w.remaining, w.period_hours),
            ("week", 50, Some(168))
        );
        assert_eq!(w.resets_at.unwrap().timestamp(), reset);
        assert_eq!(q.burn_rate, Some(5.0));
        let record = serde_json::to_string(&q).unwrap();
        assert!(
            !record.contains("fixture") && !record.contains("private") && !record.contains("token")
        );
        fs::write(days.join("rollout-new.jsonl"), "").unwrap();
        let q = subscription(root);
        assert_eq!(q.windows[1].id, "session");
        assert_eq!(q.burn_rate, None);
        let mut secondary_only = event(
            now,
            0.0,
            json!({"used_percent":34.4,"window_minutes":1440,"resets_at":reset}),
        );
        secondary_only["payload"]["rate_limits"]["primary"] = Value::Null;
        fs::write(days.join("rollout-new.jsonl"), secondary_only.to_string()).unwrap();
        let q = subscription(root);
        assert_eq!(q.windows.len(), 1);
        assert_eq!(
            (q.windows[0].id.as_str(), q.windows[0].remaining),
            ("daily", 66)
        );
        assert!(q.burn_rate.is_none());

        fs::write(root.join("auth.json"), r#"{"auth_mode":"apikey"}"#).unwrap();
        let api = subscription(root);
        assert_eq!(api.plan, "API Key");
        assert!(api.windows.is_empty() && api.expires_on.is_none());
    }

    #[test]
    fn maps_cadences_percentages_and_unusable_durations() {
        for (minutes, id, hours, cadence) in [
            (0, "session", 1, Cadence::Rolling),
            (301, "session", 6, Cadence::Rolling),
            (1440, "daily", 24, Cadence::Daily),
            (10080, "week", 168, Cadence::Weekly),
            (400, "secondary", 7, Cadence::Rolling),
        ] {
            let usage = Usage {
                used_percent: 101.0,
                window_minutes: minutes,
                resets_at: 1_796_446_651,
            };
            let w = usage.window("secondary").unwrap();
            assert_eq!(
                (w.id.as_str(), w.period_hours, w.cadence, w.remaining),
                (id, Some(hours), cadence, 0)
            );
        }
        assert!(Usage {
            used_percent: 1.0,
            window_minutes: u32::MAX,
            resets_at: 0
        }
        .window("primary")
        .is_none());
        assert_eq!(decode_base64url("-_8"), Some(vec![251, 255]));
    }
}
