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
    pub period_hours: Option<u32>,
    pub billing_day: u32,
    pub remaining: u8,
    pub resets_at: Option<DateTime<Utc>>,
}

impl QuotaWindow {
    fn rollover(&mut self, now: DateTime<Utc>) {
        let Some(due) = self.resets_at else { return };
        if due > now {
            return;
        }
        self.resets_at = Some(if self.cadence == Cadence::Monthly {
            let first = now
                .date_naive()
                .with_day(1)
                .unwrap()
                .and_time(due.time())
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
            let Some(hours) = self.period_hours else {
                return;
            };
            let period = i64::from(hours) * 3600;
            let missed = (now - due).num_seconds() / period;
            due + Duration::seconds((missed + 1) * period)
        });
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
    Detected,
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
    #[serde(default)]
    pub expires_on: Option<NaiveDate>,
    #[serde(default)]
    pub auto_renew: Option<bool>,
    #[serde(default)]
    pub status_note: Option<String>,
    #[serde(default)]
    pub last_synced_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_expiry: bool,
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
                || w.period_hours.is_some_and(|h| !(1..=8784).contains(&h))
                || !(1..=31).contains(&w.billing_day)
            {
                return Err("额度窗口参数无效".into());
            }
        }
        Ok(())
    }
    pub fn rollover(&mut self, now: DateTime<Utc>) {
        // Live percentages belong to the last observation. A deadline alone is not a new sample.
        if self.source == Source::Live {
            return;
        }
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
    Idle,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskOrigin {
    #[default]
    Telemetry,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTask {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub status_reported: bool,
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
    pub fn empty() -> Self {
        Self {
            revision: 0,
            quotas: Vec::new(),
            tasks: Vec::new(),
            settings: LookItSettings::default(),
        }
    }
    pub fn rollover(&mut self, now: DateTime<Utc>) {
        for quota in &mut self.quotas {
            quota.rollover(now);
        }
    }
}

impl Default for LookItSettings {
    fn default() -> Self {
        Self {
            trigger_mode: TriggerMode::HoverPeek,
            anchor: Anchor::Center,
            monitor: "primary".into(),
            offset_y: 8,
            theme: Theme::Dark,
            privacy_mode: false,
            fullscreen_auto_hide: true,
            local_scanner_enabled: true,
            auth_token: Uuid::new_v4().to_string(),
        }
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    pub fn quota(id: &str, now: DateTime<Utc>) -> SubscriptionQuota {
        let window = |id: &str, cadence, hours, remaining| QuotaWindow {
            id: id.into(),
            label: id.into(),
            cadence,
            period_hours: Some(hours),
            billing_day: 1,
            remaining,
            resets_at: Some(now + Duration::hours(i64::from(hours))),
        };
        SubscriptionQuota {
            provider_id: id.into(),
            name: id.into(),
            plan: "Pro".into(),
            windows: vec![
                window("session", Cadence::Rolling, 5, 38),
                window("week", Cadence::Weekly, 168, 60),
            ],
            expires_on: None,
            auto_renew: None,
            status_note: None,
            last_synced_at: None,
            manual_expiry: false,
            reset_cards: 2,
            reset_card_limit: 3,
            source: Source::Manual,
            burn_rate: None,
            reset_log: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::quota;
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
        let mut q = quota("claude", now);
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
        let mut q = quota("claude", Utc::now());
        let due = q.windows[0].resets_at.unwrap();
        q.rollover(due - Duration::milliseconds(1));
        assert_eq!(q.windows[0].remaining, 38);
        q.rollover(due);
        assert_eq!(q.windows[0].resets_at, Some(due + Duration::hours(5)));
        q.rollover(due + Duration::hours(16));
        assert_eq!(q.windows[0].resets_at, Some(due + Duration::hours(20)));
        assert_eq!(q.windows[0].remaining, 100);
        assert_eq!(q.reset_cards, 2);
    }

    #[test]
    fn live_measurements_wait_for_the_provider_after_the_deadline() {
        let now = Utc::now();
        let mut q = quota("claude", now);
        q.source = Source::Live;
        q.windows[0].resets_at = Some(now);
        let observed = q.windows.clone();
        q.rollover(now + Duration::days(1));
        assert_eq!(q.windows, observed);
    }

    #[test]
    fn monthly_billing_recovers_day_31_after_february() {
        let mut w = QuotaWindow {
            id: "month".into(),
            label: "month".into(),
            cadence: Cadence::Monthly,
            period_hours: None,
            billing_day: 31,
            remaining: 0,
            resets_at: Some("2024-01-31T12:00:00Z".parse().unwrap()),
        };
        w.rollover(w.resets_at.unwrap());
        assert_eq!(w.resets_at.unwrap().date_naive().to_string(), "2024-02-29");
        w.rollover(w.resets_at.unwrap());
        assert_eq!(w.resets_at.unwrap().date_naive().to_string(), "2024-03-31");
    }
}
