use super::*;

pub(super) fn scan(home: &Path, now: DateTime<Utc>, found: &mut Discovery) {
    let Some(root) = directory(home, &[".claude"]) else {
        return;
    };
    found.agents.push("claude".into());
    for row in tail_json(&root.join("history.jsonl")) {
        let Some(project) = row.get("project").and_then(Value::as_str) else {
            continue;
        };
        let Some(at) = row.get("timestamp").and_then(timestamp) else {
            continue;
        };
        let name = project
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(project);
        found.activity(
            "claude",
            &slug(project),
            project,
            &format!("Claude · {name}"),
            at,
            now,
        );
    }
    if let Some(projects) = directory(&root, &["projects"]) {
        let mut budget = 8192;
        for project in entries(&projects) {
            if budget == 0 {
                break;
            }
            let Some(name) = project.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(at) = latest(&project, 4, &mut budget, false) {
                found.activity(
                    "claude",
                    &slug(name),
                    name,
                    &format!("Claude · {name}"),
                    at,
                    now,
                );
            }
        }
    }
}
