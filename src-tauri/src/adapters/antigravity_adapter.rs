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

pub(super) fn scan(home: &Path, now: DateTime<Utc>, found: &mut Discovery) {
    let Some(root) = directory(home, &[".gemini", "antigravity"]) else {
        return;
    };
    found.agents.push("antigravity".into());
    let Some(brain) = directory(&root, &["brain"]) else {
        return;
    };
    let mut budget = 8192;
    for session in entries(&brain) {
        if budget == 0 {
            break;
        }
        if !metadata(&session).is_some_and(|m| m.is_dir()) {
            continue;
        }
        let Some(name) = session.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(at) =
            latest(&session, 3, &mut budget, true).filter(|t| *t <= now && now - *t <= RECENT)
        {
            let title = heading(&session).unwrap_or_else(|| "Antigravity 会话".into());
            let key: String = slug(name).chars().take(32).collect();
            found.activity("antigravity", &key, "", &title, at, now);
        }
    }
}
