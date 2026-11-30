use super::*;
use crate::models::{Cadence, QuotaWindow};
use serde::{Deserialize, Serialize};

pub(crate) const MAX_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
pub(crate) struct PanelReading {
    label: String,
    remaining: u8,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Import {
    File { content: String, modified: i64 },
    Panel { readings: Vec<PanelReading> },
}

impl Import {
    pub(crate) fn sample(self, now: DateTime<Utc>) -> Result<SubscriptionQuota, &'static str> {
        match self {
            Self::File { content, modified } => {
                let at = DateTime::from_timestamp_millis(modified)
                    .filter(|at| at.timestamp() > 0 && *at <= now)
                    .ok_or("额度文件的采样时间无效")?;
                parse(content.as_bytes(), at).ok_or("文件中没有可识别的 Antigravity 官方额度数据")
            }
            Self::Panel { readings } => {
                if readings.is_empty() || readings.len() > 64 {
                    return Err("请选择要保存的模型额度");
                }
                let mut q = detected(
                    "antigravity",
                    "Antigravity",
                    "来自桌面设置页 · 时间为录入时间",
                );
                for r in readings {
                    if r.label.chars().count() > 96 || r.label.chars().any(char::is_control) {
                        return Err("模型名称无效");
                    }
                    q.windows.push(QuotaWindow {
                        id: slug(&r.label),
                        label: r.label,
                        remaining: r.remaining,
                        cadence: Cadence::Rolling,
                        billing_day: 1,
                        period_hours: None,
                        resets_at: None,
                    });
                }
                q.validate().map_err(|_| "请检查模型名称和剩余百分比")?;
                q.source = Source::Live;
                q.last_synced_at = Some(now);
                Ok(q)
            }
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Bucket {
    remaining_fraction: Option<f64>,
    remaining_amount: Option<f64>,
    reset_time: Option<DateTime<Utc>>,
    #[serde(default)]
    disabled: Option<bool>,
}

#[derive(Deserialize)]
struct UsageReport {
    command: UsageCommand,
}
#[derive(Deserialize)]
struct UsageCommand {
    name: String,
    data: Groups,
}
#[derive(Deserialize)]
struct Groups {
    groups: Vec<Group>,
}
#[derive(Deserialize)]
struct Group {
    name: String,
    buckets: Vec<UsageBucket>,
}
#[derive(Deserialize)]
struct UsageBucket {
    id: String,
    window: Option<String>,
    #[serde(flatten)]
    values: Bucket,
}

#[derive(Serialize, Deserialize)]
struct StatusLine {
    plan_tier: Option<String>,
    quota: BTreeMap<String, Bucket>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

fn add(
    q: &mut SubscriptionQuota,
    amounts: &mut Vec<String>,
    id: &str,
    label: &str,
    period: &str,
    b: &Bucket,
) {
    if !valid_id(id) || b.disabled == Some(true) {
        return;
    }
    if let Some(remaining) = b.remaining_fraction.filter(|r| (0.0..=1.0).contains(r)) {
        let cadence = match period {
            "weekly" => Cadence::Weekly,
            "daily" => Cadence::Daily,
            _ => Cadence::Rolling,
        };
        q.windows.push(QuotaWindow {
            id: id.into(),
            label: label.into(),
            cadence,
            period_hours: match period {
                "weekly" => Some(168),
                "5h" => Some(5),
                "daily" => Some(24),
                _ => None,
            },
            billing_day: 1,
            remaining: super::remaining_percent(100.0 * remaining),
            resets_at: b.reset_time.filter(|t| t.timestamp() > 0),
        });
    } else if let Some(amount) = b.remaining_amount.filter(|a| *a >= 0.0 && a.is_finite()) {
        amounts.push(format!("{label} 剩余 {amount}"));
    }
}

fn sanitize_plan(plan: Option<&str>) -> Option<&str> {
    plan.filter(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "free" | "pro" | "ultra" | "enterprise" | "google ai pro" | "google ai ultra"
        )
    })
}

pub(crate) fn parse(bytes: &[u8], at: DateTime<Utc>) -> Option<SubscriptionQuota> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut q = detected("antigravity", "Antigravity", "");
    let mut amounts = Vec::new();
    if let Ok(line) = serde_json::from_slice::<StatusLine>(bytes) {
        if line.quota.len() > 64 {
            return None;
        }
        if let Some(p) = sanitize_plan(line.plan_tier.as_deref()) {
            q.plan = p.into();
        }
        for (id, b) in line.quota {
            let period = id.rsplit('-').next().unwrap_or("");
            add(&mut q, &mut amounts, &id, &id, period, &b);
        }
    } else {
        let cmd = serde_json::from_slice::<UsageReport>(bytes).ok()?.command;
        if cmd.name != "usage" || cmd.data.groups.len() > 32 {
            return None;
        }
        for g in cmd.data.groups {
            let group: String = g
                .name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(48)
                .collect();
            for b in g.buckets {
                let period = b.window.as_deref().unwrap_or("");
                let label = match period {
                    "weekly" => format!("{group} · 周额度"),
                    "5h" => format!("{group} · 5h"),
                    "daily" => format!("{group} · 日额度"),
                    _ => b.id.clone(),
                };
                add(&mut q, &mut amounts, &b.id, &label, period, &b.values);
            }
        }
    }
    if q.windows.len() + amounts.len() == 0 || q.windows.len() + amounts.len() > 64 {
        return None;
    }
    q.validate().ok()?;
    q.last_synced_at = Some(at);
    q.source = Source::Live;
    q.status_note = (!amounts.is_empty()).then(|| amounts.join(" · "));
    Some(q)
}

pub(super) fn from_file(path: &Path, now: DateTime<Utc>) -> Option<SubscriptionQuota> {
    let at = modified_file(path).filter(|at| *at <= now)?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    parse(&bytes, at)
}

// Invoked only as the user's chosen CLI status line. The official client supplies
// stdin. Retain only the quota fields, never the workspace, email or conversation.
pub(crate) fn statusline() -> Option<String> {
    let home = PathBuf::from(env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?);
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let q = parse(&bytes, Utc::now())?;
    let mut line: StatusLine = serde_json::from_slice(&bytes).ok()?;
    line.quota
        .retain(|id, b| valid_id(id) && b.disabled != Some(true));
    line.plan_tier = sanitize_plan(line.plan_tier.as_deref()).map(str::to_owned);
    let dir = home.join(".lookit");
    if !dir.exists() {
        fs::create_dir(&dir)
            .or_else(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .ok()?;
    }
    let dir = directory(&home, &[".lookit"])?;
    let path = dir.join("antigravity-quota.json");
    let bytes = serde_json::to_vec(&line).ok()?;
    let unchanged = metadata(&path).is_some_and(|m| {
        m.is_file()
            && m.len() == bytes.len() as u64
            && m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() < 300)
    }) && fs::read(&path).ok().as_deref() == Some(bytes.as_slice());
    if !unchanged {
        use std::io::Write;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).ok()?;
        tmp.write_all(&bytes).ok()?;
        tmp.persist(path).ok()?;
    }
    Some(
        q.windows
            .iter()
            .min_by_key(|w| w.remaining)
            .map(|w| format!("{} {}%", w.label, w.remaining))
            .or(q.status_note)
            .unwrap_or_else(|| "Antigravity".into()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_official_buckets_and_excludes_identity_and_context_usage() {
        let at = Utc::now();
        let input = br#"{"email":"private","plan_tier":"Pro","quota":{
            "gemini-weekly":{"remaining_fraction":0.738,"reset_time":"2026-12-04T00:00:00Z"},
            "3p-5h":{"remaining_fraction":0},"balance":{"remaining_amount":28},
            "off":{"remaining_fraction":1,"disabled":true},"bad":{"remaining_fraction":4}},
            "context_window":{"remaining_percentage":99}}"#;
        let q = parse(input, at).unwrap();
        assert_eq!(
            (q.plan.as_str(), q.source, q.last_synced_at),
            ("Pro", Source::Live, Some(at))
        );
        assert_eq!(q.windows.len(), 2);
        assert_eq!(q.windows[0].remaining, 0);
        assert_eq!(
            (q.windows[1].id.as_str(), q.windows[1].remaining),
            ("gemini-weekly", 74)
        );
        assert!(q.windows[1].resets_at.is_some());
        assert!(q.status_note.unwrap().contains("28"));
        assert!(parse(
            br#"{"quota":{},"context_window":{"remaining_percentage":99}}"#,
            at
        )
        .is_none());
    }

    #[test]
    fn imports_usage_report_without_inventing_reset_deadlines() {
        let input = br#"{"command":{"name":"usage","data":{"groups":[{"name":"Gemini","buckets":[
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"},
            {"id":"gemini-5h","window":"5h","remaining_fraction":0.26}
        ]}]}}}"#;
        let q = parse(input, Utc::now()).unwrap();
        assert_eq!(q.windows.len(), 2);
        assert_eq!(q.windows[0].resets_at, None);
        assert_eq!(q.windows[1].remaining, 26);
        assert!(parse(&vec![b' '; MAX_BYTES + 1], Utc::now()).is_none());
    }

    #[test]
    fn desktop_panel_accepts_confirmed_percentages_without_guessing_a_reset() {
        let now = Utc::now();
        let input: Import = serde_json::from_str(
            r#"{"kind":"panel","readings":[{"label":"Gemini · 周额度","remaining":0}]}"#,
        )
        .unwrap();
        let q = input.sample(now).unwrap();
        assert_eq!(q.last_synced_at, Some(now));
        assert_eq!((q.windows[0].remaining, q.windows[0].resets_at), (0, None));
        assert!(Import::Panel {
            readings: vec![PanelReading {
                label: "Gemini".into(),
                remaining: 101
            }]
        }
        .sample(now)
        .is_err());
    }
}
