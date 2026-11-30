use super::*;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "SCREAMING_SNAKE_CASE")]
struct ClaudeEnv {
    anthropic_base_url: Option<String>,
    #[serde(deserialize_with = "configured")]
    anthropic_api_key: bool,
    #[serde(deserialize_with = "configured")]
    anthropic_auth_token: bool,
}

#[derive(Deserialize)]
struct Settings {
    env: ClaudeEnv,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Membership {
    subscription_type: Option<String>,
    rate_limit_tier: Option<String>,
    billing_type: Option<String>,
}

impl Membership {
    fn plan(&self) -> Option<&'static str> {
        let fields = [
            &self.rate_limit_tier,
            &self.subscription_type,
            &self.billing_type,
        ];
        for value in fields.into_iter().flatten() {
            let v = value.to_ascii_lowercase().replace(['-', ' '], "_");
            if v.contains("max") && v.contains("20x") {
                return Some("Max 20x");
            }
            if v.contains("max") && v.contains("5x") {
                return Some("Max 5x");
            }
            match v.as_str() {
                "pro" | "default_claude_ai_pro" => return Some("Pro"),
                "team" | "default_claude_ai_team" => return Some("Team"),
                "enterprise" | "default_claude_ai_enterprise" => return Some("Enterprise"),
                _ => (),
            }
        }
        self.subscription_type
            .as_deref()
            .filter(|s| s.eq_ignore_ascii_case("max"))
            .map(|_| "Max")
    }
}

#[derive(Deserialize)]
struct Credentials {
    #[serde(rename = "claudeAiOauth")]
    membership: Membership,
}
#[derive(Deserialize)]
struct Account {
    #[serde(rename = "oauthAccount")]
    membership: Membership,
}

fn subscription(root: &Path, home: &Path) -> SubscriptionQuota {
    let mut q = detected("claude", "Claude / Claude Code", NO_LOCAL_QUOTA);
    let env = read_config::<Settings>(&root.join("settings.json"))
        .map(|s| s.env)
        .unwrap_or_default();
    let host = env
        .anthropic_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| {
            if s.contains("://") {
                reqwest::Url::parse(s).ok()
            } else {
                reqwest::Url::parse(&format!("https://{s}")).ok()
            }
        })
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .and_then(|u| {
            u.host_str()
                .map(|host| host.trim_end_matches('.').to_owned())
        });
    if let Some(host) = host.filter(|h| h != "api.anthropic.com") {
        q.plan = "自定义 API".into();
        q.status_note = Some(format!("中转接口: {host} · 无订阅配额窗口"));
    } else if env.anthropic_api_key || env.anthropic_auth_token {
        q.plan = "API Key".into();
        q.status_note = Some("按量 API 模式 · 无周期订阅额度".into());
    } else if let Some(plan) = read_config::<Credentials>(&root.join(".credentials.json"))
        .and_then(|c| c.membership.plan())
        .or_else(|| {
            read_config::<Account>(&home.join(".claude.json")).and_then(|c| c.membership.plan())
        })
    {
        q.plan = plan.into();
    }
    q
}

pub(super) fn scan(home: &Path, now: DateTime<Utc>, found: &mut Discovery) {
    let Some(root) = directory(home, &[".claude"]) else {
        return;
    };
    found.subscription("claude", || subscription(&root, home));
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
