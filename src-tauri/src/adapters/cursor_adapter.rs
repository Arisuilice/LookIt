use super::*;

pub(super) fn scan(
    home: Option<&Path>,
    appdata: Option<&Path>,
    now: DateTime<Utc>,
    found: &mut Discovery,
) {
    let root = home.and_then(|p| directory(p, &[".cursor"]));
    let storage = appdata.and_then(|p| directory(p, &["Cursor", "User", "globalStorage"]));
    if root.is_none() && storage.is_none() {
        return;
    }
    found.agents.push("cursor".into());
    let projects = root.and_then(|p| directory(&p, &["projects"]));
    let worker = storage.and_then(|p| directory(&p, &["anysphere.cursor-agent-worker"]));
    let mut budget = 8192;
    for parent in [projects, worker].into_iter().flatten() {
        for path in entries(&parent) {
            if budget == 0 {
                break;
            }
            let Some(m) = metadata(&path) else { continue };
            let project = if m.is_dir() { &path } else { &parent };
            let Some(name) = project.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some(at) = latest(&path, 4, &mut budget, true) {
                found.activity(
                    "cursor",
                    &slug(name),
                    name,
                    &format!("Cursor · {name}"),
                    at,
                    now,
                );
            }
        }
    }
}
