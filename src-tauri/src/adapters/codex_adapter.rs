use super::*;

pub(super) fn scan(home: &Path, now: DateTime<Utc>, found: &mut Discovery) {
    let Some(root) = directory(home, &[".codex"]) else {
        return;
    };
    found.agents.push("codex".into());
    // Read only the two allowlisted indexes. Prompt/transcript fields never enter a task.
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
    for (id, (at, title)) in threads {
        let key: String = slug(&id).chars().take(32).collect();
        let name = title.map(|(_, t)| t).unwrap_or_else(|| "Codex 会话".into());
        found.activity("codex", &key, "", &name, at, now);
    }
}
