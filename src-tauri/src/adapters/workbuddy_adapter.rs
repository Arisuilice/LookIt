use super::*;
use std::collections::HashSet;

fn sessions(root: &Path, found: &mut Discovery, now: DateTime<Utc>) -> HashSet<String> {
    let mut known = HashSet::new();
    let Some(db) = read_db(&root.join("workbuddy.db")) else {
        return known;
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT id, substr(cwd,1,1024),
        substr(coalesce(nullif(custom_title,''),nullif(title,''),'WorkBuddy 会话'),1,96),
        status, created_at, max(updated_at,coalesce(last_activity_at,0)), deleted_at
        FROM sessions ORDER BY 6 DESC LIMIT 512",
    ) else {
        return known;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, Option<i64>>(6)?,
        ))
    }) else {
        return known;
    };
    for (id, workspace, title, status, start, stamp, deleted) in rows.flatten() {
        let Some(at) = DateTime::from_timestamp_millis(stamp) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        known.insert(id.clone());
        if deleted.is_some() {
            found
                .deleted_tasks
                .insert(format!("local-workbuddy-{}", slug(&id)));
            continue;
        }
        let mut task = local_task("workbuddy", &slug(&id), &workspace, &title, at);
        task.started_at = DateTime::from_timestamp_millis(start)
            .filter(|t| *t <= at && start > 0)
            .unwrap_or(at);
        match status.to_ascii_lowercase().as_str() {
            "running" | "in_progress" => report(&mut task, TaskStatus::Running, "正在执行"),
            "needs_approval" | "waiting_for_approval" => {
                report(&mut task, TaskStatus::NeedsApproval, "等待确认")
            }
            "completed" | "done" => report(&mut task, TaskStatus::Completed, "任务已完成"),
            "failed" | "error" => report(&mut task, TaskStatus::Failed, "执行失败"),
            "idle" | "cancelled" | "canceled" => report(&mut task, TaskStatus::Idle, "会话空闲"),
            _ => (),
        }
        // An unrecognized or pending state can still produce live transcript writes.
        if !task.status_reported {
            known.remove(&id);
        }
        found.record(task, now);
    }
    known
}

pub(super) fn scan(
    home: Option<&Path>,
    appdata: Option<&Path>,
    now: DateTime<Utc>,
    found: &mut Discovery,
) {
    let root = home.and_then(|h| directory(h, &[".workbuddy"]));
    if root.is_none() && appdata.and_then(|a| directory(a, &["WorkBuddy"])).is_none() {
        return;
    }
    found.tool(detected("workbuddy", "WorkBuddy", NO_LOCAL_QUOTA));
    let Some(root) = root else { return };
    let known = sessions(&root, found, now);
    let Some(projects) = directory(&root, &["projects"]) else {
        return;
    };
    let mut budget = 4096;
    for dir in entries(&projects).filter(|d| metadata(d).is_some_and(|m| m.is_dir())) {
        for file in entries(&dir) {
            if budget == 0 {
                return;
            }
            budget -= 1;
            if file.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(id) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if known.contains(id) {
                continue;
            }
            if let Some(at) = modified_file(&file) {
                let key = slug(id);
                let old = found.tasks.get(&format!("local-workbuddy-{key}"));
                let title = old.map_or("WorkBuddy 会话", |t| &t.title).to_owned();
                let workspace = old.map_or("", |t| &t.workspace).to_owned();
                found.activity("workbuddy", &key, &workspace, &title, at, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_use_real_status_and_fall_back_to_transcript_metadata() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".workbuddy");
        let projects = root.join("projects/repo");
        fs::create_dir_all(&projects).unwrap();
        for id in ["one", "two", "deleted"] {
            fs::write(projects.join(format!("{id}.jsonl")), "private transcript").unwrap();
        }
        let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
        db.execute_batch("CREATE TABLE sessions(id,cwd,title,custom_title,status,created_at,updated_at,last_activity_at,deleted_at)").unwrap();
        let now = Utc::now();
        db.execute(
            "INSERT INTO sessions VALUES('one','repo','auto','custom','completed',?1,?1,NULL,NULL),
            ('deleted','repo','deleted','','running',?1,?1,NULL,?1)",
            [now.timestamp_millis()],
        )
        .unwrap();
        let mut found = Discovery::default();
        scan(Some(home.path()), None, Utc::now(), &mut found);
        assert_eq!(found.agents, ["workbuddy"]);
        assert_eq!(found.tasks.len(), 2);
        let task = &found.tasks["local-workbuddy-one"];
        assert_eq!(
            (task.agent_name.as_str(), task.title.as_str(), task.status),
            ("WorkBuddy", "custom", TaskStatus::Completed)
        );
        assert_eq!(
            found.tasks["local-workbuddy-two"].status,
            TaskStatus::Running
        );
        assert!(found.deleted_tasks.contains("local-workbuddy-deleted"));
        assert!(!serde_json::to_string(&found.tasks)
            .unwrap()
            .contains("private"));
    }
}
