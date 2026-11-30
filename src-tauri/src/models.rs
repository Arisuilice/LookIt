use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg(any(target_os = "windows", test))]
impl HitRect {
    pub fn contains_physical(&self, x: f64, y: f64, scale: f64) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && x >= self.x * scale - 4.0
            && x < (self.x + self.width) * scale + 4.0
            && y >= self.y * scale - 4.0
            && y < (self.y + self.height) * scale + 4.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cadence {
    Rolling,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    pub cadence: Cadence,
    pub period_hours: u32,
    pub billing_day: u32,
    pub remaining: u8,
    pub resets_at: DateTime<Utc>,
}

impl QuotaWindow {
    fn rollover(&mut self, now: DateTime<Utc>) {
        if self.resets_at > now {
            return;
        }
        self.resets_at = if self.cadence == Cadence::Monthly {
            let first = now
                .date_naive()
                .with_day(1)
                .unwrap()
                .and_time(self.resets_at.time())
                .and_utc();
            let billing = |first: DateTime<Utc>| {
                let last = first.checked_add_months(Months::new(1)).unwrap() - Duration::days(1);
                first.with_day(self.billing_day.min(last.day())).unwrap()
            };
            let next = billing(first);
            if next > now {
                next
            } else {
                billing(first.checked_add_months(Months::new(1)).unwrap())
            }
        } else {
            let period = i64::from(self.period_hours) * 3600;
            let missed = (now - self.resets_at).num_seconds() / period;
            self.resets_at + Duration::seconds((missed + 1) * period)
        };
        self.remaining = 100;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetCardLog {
    pub id: String,
    pub window_id: String,
    pub used_at: DateTime<Utc>,
    pub previous_remaining: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Estimated,
    Manual,
    Live,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionQuota {
    pub provider_id: String,
    pub name: String,
    pub plan: String,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    pub expires_on: NaiveDate,
    pub auto_renew: bool,
    pub reset_cards: u32,
    pub reset_card_limit: u32,
    pub source: Source,
    pub burn_rate: Option<f64>,
    #[serde(default)]
    pub reset_log: Vec<ResetCardLog>,
}

impl SubscriptionQuota {
    pub fn validate(&self) -> Result<(), String> {
        if self.provider_id.trim().is_empty()
            || self.name.trim().is_empty()
            || self.plan.trim().is_empty()
            || self.windows.is_empty()
            || self.reset_cards > self.reset_card_limit
        {
            return Err("请检查名称、方案、额度窗口和重置卡数量".into());
        }
        let mut ids = HashSet::new();
        for w in &self.windows {
            if w.id.trim().is_empty()
                || !ids.insert(&w.id)
                || w.label.trim().is_empty()
                || w.remaining > 100
                || !(1..=8784).contains(&w.period_hours)
                || !(1..=31).contains(&w.billing_day)
            {
                return Err("额度窗口参数无效".into());
            }
        }
        Ok(())
    }
    pub fn rollover(&mut self, now: DateTime<Utc>) {
        for window in &mut self.windows {
            window.rollover(now);
        }
    }
    pub fn use_reset_card(&mut self, id: &str, now: DateTime<Utc>) -> Result<(), String> {
        if self.reset_cards == 0 {
            return Err("重置卡已用完".into());
        }
        let window = self
            .windows
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or("找不到额度窗口")?;
        self.reset_log.insert(
            0,
            ResetCardLog {
                id: Uuid::new_v4().to_string(),
                window_id: id.to_owned(),
                used_at: now,
                previous_remaining: window.remaining,
            },
        );
        self.reset_cards -= 1;
        window.remaining = 100;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    NeedsApproval,
    Failed,
    #[default]
    Running,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskOrigin {
    #[default]
    Demo,
    Telemetry,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTask {
    #[serde(default)]
    pub origin: TaskOrigin,
    #[serde(default)]
    pub updated_at: DateTime<Utc>,
    pub id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub workspace: String,
    pub title: String,
    pub current_step: String,
    pub status: TaskStatus,
    pub step: u32,
    pub total_steps: u32,
    pub progress: Option<f64>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TriggerMode {
    HoverPeek,
    Click,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anchor {
    Left,
    Center,
    Right,
}
impl Anchor {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LookItSettings {
    pub trigger_mode: TriggerMode,
    pub anchor: Anchor,
    pub monitor: String,
    pub offset_y: i32,
    pub theme: Theme,
    pub privacy_mode: bool,
    pub fullscreen_auto_hide: bool,
    #[serde(default = "scanner_default")]
    pub local_scanner_enabled: bool,
    pub auth_token: String,
}
fn scanner_default() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default)]
    pub revision: u64,
    pub quotas: Vec<SubscriptionQuota>,
    pub tasks: Vec<AgentTask>,
    pub settings: LookItSettings,
}
impl Snapshot {
    pub fn rollover(&mut self, now: DateTime<Utc>) {
        for quota in &mut self.quotas {
            quota.rollover(now);
        }
    }
    pub fn demo(now: DateTime<Utc>) -> Self {
        #[derive(Deserialize)]
        struct Fixture {
            epoch: DateTime<Utc>,
            quotas: Vec<SubscriptionQuota>,
            tasks: Vec<AgentTask>,
        }
        let Fixture {
            epoch,
            mut quotas,
            mut tasks,
        } = serde_json::from_str(include_str!("../../src/data/demo.json"))
            .expect("Invalid bundled demo");
        let delta = now - epoch;
        for q in &mut quotas {
            q.expires_on += now.date_naive() - epoch.date_naive();
            for w in &mut q.windows {
                w.resets_at += delta;
                w.billing_day = w.resets_at.day();
            }
            for log in &mut q.reset_log {
                log.used_at += delta;
            }
        }
        for t in &mut tasks {
            t.started_at += delta;
            t.finished_at = t.finished_at.map(|v| v + delta);
            t.updated_at = t.finished_at.unwrap_or(t.started_at);
        }
        Self {
            revision: 0,
            quotas,
            tasks,
            settings: LookItSettings {
                trigger_mode: TriggerMode::HoverPeek,
                anchor: Anchor::Center,
                monitor: "primary".into(),
                offset_y: 8,
                theme: Theme::Dark,
                privacy_mode: false,
                fullscreen_auto_hide: true,
                local_scanner_enabled: true,
                auth_token: Uuid::new_v4().to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_region_uses_physical_padding_at_scaled_dpi() {
        let pill = HitRect {
            x: 102.0,
            y: 4.0,
            width: 276.0,
            height: 36.0,
        };
        assert!(pill.contains_physical(149.0, 2.0, 1.5));
        assert!(!pill.contains_physical(148.0, 2.0, 1.5));
        assert!(pill.contains_physical(570.0, 63.0, 1.5));
        assert!(!pill.contains_physical(571.0, 64.0, 1.5));
        assert!(!HitRect::default().contains_physical(0.0, 0.0, 1.0));
    }

    #[test]
    fn card_resets_only_selected_window_and_logs_once() {
        let now = Utc::now();
        let mut q = Snapshot::demo(now).quotas.remove(0);
        let first = q.windows[0].remaining;
        let previous = q.windows[1].remaining;
        let logs = q.reset_log.len();
        assert!(q.use_reset_card("absent", now).is_err());
        assert_eq!(q.reset_cards, 2);
        q.use_reset_card("week", now).unwrap();
        assert_eq!(
            (
                q.reset_cards,
                q.windows[0].remaining,
                q.windows[1].remaining
            ),
            (1, first, 100)
        );
        assert_eq!(q.reset_log[0].previous_remaining, previous);
        assert_eq!(q.reset_log.len(), logs + 1);
        q.use_reset_card("session", now).unwrap();
        assert!(q.use_reset_card("week", now).is_err());
        assert_eq!(q.reset_log.len(), logs + 2);
    }

    #[test]
    fn rolls_over_once_at_boundary_and_skips_missed_intervals() {
        let mut q = Snapshot::demo(Utc::now()).quotas.remove(0);
        let due = q.windows[0].resets_at;
        q.rollover(due - Duration::milliseconds(1));
        assert_eq!(q.windows[0].remaining, 38);
        q.rollover(due);
        assert_eq!(q.windows[0].resets_at, due + Duration::hours(5));
        q.rollover(due + Duration::hours(16));
        assert_eq!(q.windows[0].resets_at, due + Duration::hours(20));
        assert_eq!(q.windows[0].remaining, 100);
        assert_eq!(q.reset_cards, 2);
    }

    #[test]
    fn monthly_billing_recovers_day_31_after_february() {
        let mut w = Snapshot::demo(Utc::now())
            .quotas
            .remove(1)
            .windows
            .remove(0);
        w.resets_at = "2024-01-31T12:00:00Z".parse().unwrap();
        w.billing_day = 31;
        w.rollover(w.resets_at);
        assert_eq!(w.resets_at.date_naive().to_string(), "2024-02-29");
        w.rollover(w.resets_at);
        assert_eq!(w.resets_at.date_naive().to_string(), "2024-03-31");
    }
}
