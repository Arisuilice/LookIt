use super::*;

fn heading(dir: &Path) -> Option<String> {
    ["task.md", "implementation_plan.md"]
        .iter()
        .find_map(|name| {
            let path = dir.join(name);
            metadata(&path).filter(|m| m.is_file())?;
            let mut bytes = Vec::new();
            fs::File::open(path)
                .ok()?
                .take(4096)
                .read_to_end(&mut bytes)
                .ok()?;
            String::from_utf8_lossy(&bytes).lines().find_map(|line| {
                let line = line.trim_start_matches('\u{feff}').trim_start();
                let text = line.trim_start_matches('#');
                let level = line.len() - text.len();
                ((1..=6).contains(&level) && text.starts_with(' ') && !text.trim().is_empty())
                    .then(|| text.trim().chars().take(48).collect())
            })
        })
}

fn db_time(value: &str) -> Option<DateTime<Utc>> {
    value.replacen(' ', "T", 1).parse().ok()
}

fn summaries(
    root: &Path,
    now: DateTime<Utc>,
    found: &mut Discovery,
) -> std::collections::HashSet<String> {
    let mut known = std::collections::HashSet::new();
    let Some(db) = read_db(&root.join("conversation_summaries.db")) else {
        return known;
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT conversation_id, substr(title,1,96), status, last_modified_time,
        last_user_input_time, step_count, substr(workspace_uris,1,4096), killed, not_fully_idle
        FROM conversation_summaries ORDER BY last_modified_time DESC LIMIT 512",
    ) else {
        return known;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, u32>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, bool>(7)?,
            r.get::<_, bool>(8)?,
        ))
    }) else {
        return known;
    };
    for (id, title, status, time, start, steps, uris, killed, busy) in rows.flatten() {
        let Some(at) = db_time(&time).filter(|at| *at <= now) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let workspace = serde_json::from_str::<Vec<String>>(&uris)
            .ok()
            .and_then(|u| reqwest::Url::parse(u.first()?).ok()?.to_file_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut task = local_task(
            "antigravity",
            &session_key(&id),
            &workspace,
            if title.trim().is_empty() {
                "Antigravity 会话"
            } else {
                &title
            },
            at,
        );
        task.step = steps;
        task.started_at = db_time(&start)
            .filter(|t| t.timestamp() > 0 && *t <= at)
            .unwrap_or(at);
        if killed {
            report(&mut task, TaskStatus::Idle, "会话已停止");
        } else {
            match status
                .strip_prefix("CASCADE_RUN_STATUS_")
                .unwrap_or(&status)
            {
                "RUNNING" => report(&mut task, TaskStatus::Running, "正在执行"),
                "IDLE" if busy => report(&mut task, TaskStatus::Running, "后台任务运行中"),
                "IDLE" => report(&mut task, TaskStatus::Idle, "会话空闲"),
                "WAITING_FOR_APPROVAL" | "WAITING_FOR_USER" => {
                    report(&mut task, TaskStatus::NeedsApproval, "等待用户处理")
                }
                "FAILED" | "ERROR" => report(&mut task, TaskStatus::Failed, "执行失败"),
                "COMPLETED" | "DONE" => report(&mut task, TaskStatus::Completed, "任务已完成"),
                _ => (),
            }
        }
        if now - at <= retention(&task) {
            known.insert(id);
        }
        found.record(task, now);
    }
    known
}

// Keep the task IDs used by previous versions (including their dismissal records).
fn session_key(id: &str) -> String {
    slug(id).chars().take(32).collect()
}

fn fallback(
    root: &Path,
    known: &std::collections::HashSet<String>,
    now: DateTime<Utc>,
    found: &mut Discovery,
) {
    let mut stamps = BTreeMap::new();
    if let Some(convos) = directory(root, &["conversations"]) {
        for file in entries(&convos) {
            let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(id) = [".db-wal", ".db", ".pb"]
                .into_iter()
                .find_map(|ext| name.strip_suffix(ext))
            else {
                continue;
            };
            if matches!(id, "" | "." | "..") || known.contains(id) {
                continue;
            }
            if let Some(at) = modified_file(&file) {
                let stamp = stamps.entry(id.to_owned()).or_insert(at);
                *stamp = (*stamp).max(at);
            }
        }
    }
    let brain = directory(root, &["brain"]);
    if let Some(brain) = &brain {
        for dir in entries(brain) {
            let Some(id) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if known.contains(id) || !metadata(&dir).is_some_and(|m| m.is_dir()) {
                continue;
            }
            let logs = directory(&dir, &[".system_generated", "logs"]);
            let stamp = ["task.md", "implementation_plan.md", "walkthrough.md"]
                .iter()
                .filter_map(|f| modified_file(&dir.join(f)))
                .chain(logs.and_then(|p| modified_file(&p.join("transcript.jsonl"))))
                .max();
            if let Some(at) = stamp {
                let entry = stamps.entry(id.to_owned()).or_insert(at);
                *entry = (*entry).max(at);
            }
        }
    }
    for (id, at) in stamps {
        if at > now || now - at > RECENT {
            continue;
        }
        let title = brain
            .as_ref()
            .and_then(|p| directory(p, &[&id]))
            .and_then(|p| heading(&p))
            .unwrap_or_else(|| "Antigravity 会话".into());
        found.activity("antigravity", &session_key(&id), "", &title, at, now);
    }
}

pub(super) fn scan(home: &Path, now: DateTime<Utc>, found: &mut Discovery) {
    let mut installed = false;
    for folder in ["antigravity", "antigravity-ide", "antigravity-cli"] {
        let Some(root) = directory(home, &[".gemini", folder]) else {
            continue;
        };
        installed = true;
        let known = summaries(&root, now, found);
        fallback(&root, &known, now, found);
    }
    let sample = directory(home, &[".lookit"])
        .and_then(|p| antigravity_quota::from_file(&p.join("antigravity-quota.json"), now));
    if let Some(quota) = sample {
        found.tool(quota);
    } else if installed {
        found.tool(detected(
            "antigravity",
            "Antigravity",
            "暂无额度快照 · 展开可接入 CLI 状态栏或导入额度文件",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_summary_wins_over_file_writes_and_reads_uncheckpointed_ide_changes() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".gemini/antigravity-ide");
        fs::create_dir_all(root.join("conversations")).unwrap();
        fs::write(
            root.join("conversations/same.db"),
            "unread conversation content",
        )
        .unwrap();
        let file = root.join("conversation_summaries.db");
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            CREATE TABLE conversation_summaries(conversation_id,title,status,last_modified_time,
            last_user_input_time,step_count,workspace_uris,killed,not_fully_idle,preview)",
        )
        .unwrap();
        let now = Utc::now();
        let stamp = (now - Duration::minutes(7))
            .format("%Y-%m-%d %H:%M:%S%.6f+00:00")
            .to_string();
        db.execute("INSERT INTO conversation_summaries VALUES('same','Build','CASCADE_RUN_STATUS_RUNNING',?1,?1,8,'[]',0,0,'private prompt')", [&stamp]).unwrap();
        let scan = || {
            let mut found = Discovery::default();
            super::scan(home.path(), Utc::now(), &mut found);
            assert_eq!(found.tasks.len(), 1);
            found.tasks.remove("local-antigravity-same").unwrap()
        };
        let task = scan();
        assert_eq!(
            (task.status, task.step, task.title.as_str()),
            (TaskStatus::Running, 8, "Build")
        );
        db.execute(
            "UPDATE conversation_summaries SET status='CASCADE_RUN_STATUS_IDLE'",
            [],
        )
        .unwrap();
        assert_eq!(scan().status, TaskStatus::Idle);
        drop(db);
        assert_eq!(scan().status, TaskStatus::Idle);
        assert!(!file
            .with_file_name("conversation_summaries.db-wal")
            .exists());
        assert!(!file
            .with_file_name("conversation_summaries.db-shm")
            .exists());
    }
}
