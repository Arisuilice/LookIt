use super::*;
use rusqlite::{Connection, OpenFlags};

fn subscription(storage: Option<&Path>) -> SubscriptionQuota {
    let mut quota = detected(
        "cursor",
        "Cursor",
        "本地未提供剩余额度，可手动校准或通过遥测上报",
    );
    let Some(path) = storage.map(|dir| dir.join("state.vscdb")) else {
        return quota;
    };
    if !metadata(&path).is_some_and(|m| m.is_file()) {
        return quota;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(conn) = Connection::open_with_flags(path, flags) else {
        return quota;
    };
    if conn
        .busy_timeout(std::time::Duration::from_millis(200))
        .is_err()
    {
        return quota;
    }
    let Ok(mut stmt) = conn.prepare(
        "SELECT key, CAST(value AS TEXT) FROM ItemTable
        WHERE key IN ('cursorAuth/stripeMembershipType', 'cursorAuth/stripeSubscriptionStatus')",
    ) else {
        return quota;
    };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    else {
        return quota;
    };
    for (key, value) in rows.flatten() {
        let value = value.trim().trim_matches('"');
        if key == "cursorAuth/stripeMembershipType" {
            quota.plan = match value {
                "free" => "Free",
                "pro" => "Pro",
                "pro_plus" => "Pro+",
                "ultra" => "Ultra",
                "business" => "Business",
                "enterprise" => "Enterprise",
                _ => continue,
            }
            .into();
        } else if matches!(
            value,
            "active"
                | "trialing"
                | "past_due"
                | "canceled"
                | "unpaid"
                | "incomplete"
                | "incomplete_expired"
                | "paused"
                | "inactive"
        ) {
            quota.status_note = Some(format!(
                "订阅状态: {value} · 本地未提供剩余额度，可手动校准或通过遥测上报"
            ));
        }
    }
    quota
}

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
    found.subscription("cursor", || subscription(storage.as_deref()));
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
