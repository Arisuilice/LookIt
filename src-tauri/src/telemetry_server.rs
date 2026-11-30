use crate::{
    db::{self, Error},
    models::{AgentTask, Cadence, QuotaWindow, Snapshot, Source, TaskOrigin, TaskStatus},
    AppState,
};
use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{net::Ipv4Addr, time::Duration};
use tokio::net::TcpListener;
use uuid::Uuid;

pub const PORT: u16 = 19820;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryStatus {
    pub listening: bool,
    pub port: u16,
    pub error: Option<String>,
    pub detected_agents: Vec<String>,
    pub last_scan_at: Option<DateTime<Utc>>,
}

impl Default for TelemetryStatus {
    fn default() -> Self {
        Self {
            listening: false,
            port: PORT,
            error: None,
            detected_agents: Vec::new(),
            last_scan_at: None,
        }
    }
}

pub async fn serve(state: AppState) {
    serve_at(state, PORT).await
}

async fn serve_at(state: AppState, port: u16) {
    let result = async {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let port = listener.local_addr()?.port();
        state.update_status(|s| {
            s.port = port;
            s.listening = true;
            s.error = None;
        });
        axum::serve(listener, router(state.clone())).await
    }
    .await;
    state.update_status(|s| {
        s.listening = false;
        s.error = result.err().map(|e| e.to_string());
    });
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/state", get(public_state))
        .route("/v1/tasks/report", post(report_task))
        .route("/v1/quotas/update", post(update_quota))
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .route(
            "/v1/health",
            get(|| async {
                Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "port": PORT}))
            }),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
}

async fn authorize(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split_once(' '));
    let valid = token.is_some_and(|(scheme, token)| {
        scheme.eq_ignore_ascii_case("Bearer")
            && !token.is_empty()
            && state
                .data
                .lock()
                .is_ok_and(|db| db.snapshot.settings.auth_token == token)
    });
    if valid {
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response()
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (code, message) = match self {
            Error::Invalid(msg) => (StatusCode::BAD_REQUEST, msg),
            Error::Missing(msg) => (StatusCode::NOT_FOUND, msg.into()),
            _ => {
                eprintln!("LookIt telemetry storage: {self}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Unable to access LookIt state".into(),
                )
            }
        };
        (code, Json(json!({ "error": message }))).into_response()
    }
}

async fn commit(
    state: AppState,
    edit: impl FnOnce(&mut Snapshot) -> db::Result<()> + Send + 'static,
) -> db::Result<Snapshot> {
    tokio::task::spawn_blocking(move || state.change(|s, _| edit(s)))
        .await
        .map_err(|e| Error::Internal(e.to_string()))?
}

async fn public_state(State(state): State<AppState>) -> db::Result<Json<Value>> {
    let snapshot = commit(state, |_| Ok(())).await?;
    let mut settings = serde_json::to_value(snapshot.settings)?;
    if let Some(object) = settings.as_object_mut() {
        object.remove("authToken");
    }
    Ok(Json(
        json!({ "quotas": snapshot.quotas, "tasks": snapshot.tasks, "settings": settings }),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    id: Option<String>,
    agent_id: Option<String>,
    agent_name: Option<String>,
    #[serde(default)]
    workspace: String,
    title: String,
    #[serde(default)]
    current_step: String,
    #[serde(default)]
    status: TaskStatus,
    step: Option<u32>,
    total_steps: Option<u32>,
    progress: Option<f64>,
}

async fn report_task(
    State(state): State<AppState>,
    Json(r): Json<Report>,
) -> db::Result<Json<Value>> {
    let title = r.title.trim().to_owned();
    let id = r.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let step = r.step.unwrap_or(1);
    let total_steps = r.total_steps.unwrap_or(1);
    if title.is_empty()
        || id.trim().is_empty()
        || total_steps == 0
        || step > total_steps
        || r.progress.is_some_and(|p| !(0.0..=1.0).contains(&p))
    {
        return Err(Error::Invalid(
            "Invalid task title, id, progress or steps".into(),
        ));
    }
    let response = Json(json!({ "id": id }));
    commit(state, move |s| {
        let now = Utc::now();
        let agent_id = r
            .agent_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "custom".into());
        let old = s.tasks.iter_mut().find(|t| t.id == id);
        let started_at = old.as_ref().map_or(now, |t| t.started_at);
        let terminal = matches!(r.status, TaskStatus::Completed | TaskStatus::Failed);
        let task = AgentTask {
            status_reported: false,
            id,
            agent_name: r
                .agent_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| agent_id.clone()),
            agent_id,
            title,
            workspace: r.workspace,
            current_step: r.current_step,
            status: r.status,
            step,
            total_steps,
            progress: r.progress,
            origin: TaskOrigin::Telemetry,
            started_at,
            updated_at: now,
            finished_at: terminal.then_some(now),
        };
        if let Some(old) = old {
            *old = task
        } else {
            s.tasks.push(task);
        }
        Ok(())
    })
    .await?;
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaUpdate {
    #[serde(alias = "provider_id")]
    provider_id: String,
    #[serde(alias = "window_id")]
    window_id: Option<String>,
    #[serde(alias = "window_label")]
    window_label: Option<String>,
    cadence: Option<Cadence>,
    #[serde(alias = "period_hours")]
    period_hours: Option<u32>,
    remaining: Option<u8>,
    #[serde(alias = "resets_at")]
    resets_at: Option<DateTime<Utc>>,
    #[serde(alias = "burn_rate")]
    burn_rate: Option<f64>,
    #[serde(alias = "reset_cards")]
    reset_cards: Option<u32>,
    #[serde(default, alias = "expires_on", deserialize_with = "nullable_patch")]
    expires_on: Option<Option<NaiveDate>>,
    #[serde(default, alias = "auto_renew", deserialize_with = "nullable_patch")]
    auto_renew: Option<Option<bool>>,
    #[serde(default, alias = "status_note", deserialize_with = "nullable_patch")]
    status_note: Option<Option<String>>,
    plan: Option<String>,
    source: Option<Source>,
}

// Omitted fields leave the ledger alone. Explicit null clears an optional value.
fn nullable_patch<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

async fn update_quota(
    State(state): State<AppState>,
    Json(p): Json<QuotaUpdate>,
) -> db::Result<Json<Value>> {
    commit(state, move |s| {
        let q = s
            .quotas
            .iter_mut()
            .find(|q| q.provider_id == p.provider_id)
            .ok_or(Error::Missing("Unknown provider"))?;
        let now = Utc::now();
        if q.windows.is_empty() && p.remaining.is_some() {
            let cadence = p.cadence.clone().unwrap_or(Cadence::Rolling);
            let hours = match cadence {
                Cadence::Daily => Some(24),
                Cadence::Weekly => Some(168),
                Cadence::Rolling | Cadence::Monthly => None,
            };
            q.windows.push(QuotaWindow {
                id: p.window_id.clone().unwrap_or_else(|| "main".into()),
                label: "上报额度".into(),
                cadence,
                remaining: p.remaining.unwrap_or_default(),
                period_hours: hours,
                billing_day: p.resets_at.unwrap_or(now).day(),
                resets_at: p.resets_at,
            });
            q.status_note = None;
        }
        if p.window_id.is_some()
            || p.remaining.is_some()
            || p.resets_at.is_some()
            || p.window_label.is_some()
            || p.cadence.is_some()
            || p.period_hours.is_some()
        {
            let w = match &p.window_id {
                Some(id) => q.windows.iter_mut().find(|w| w.id == *id),
                None => q.windows.first_mut(),
            }
            .ok_or(Error::Missing("Unknown quota window"))?;
            if let Some(n) = p.remaining {
                w.remaining = n;
            }
            if let Some(at) = p.resets_at {
                w.resets_at = Some(at);
                w.billing_day = at.day();
            }
            if let Some(label) = p.window_label {
                w.label = label;
            }
            if let Some(cadence) = p.cadence {
                w.cadence = cadence;
            }
            if let Some(hours) = p.period_hours {
                w.period_hours = Some(hours);
            }
        }
        if let Some(rate) = p.burn_rate {
            if rate < 0.0 {
                return Err(Error::Invalid("Negative burn rate".into()));
            }
            q.burn_rate = Some(rate);
        }
        if let Some(n) = p.reset_cards {
            q.reset_cards = n;
        }
        if let Some(date) = p.expires_on {
            q.expires_on = date;
            q.manual_expiry = p.source == Some(Source::Manual) && date.is_some();
        }
        if let Some(plan) = p.plan {
            q.plan = plan;
        }
        if let Some(renew) = p.auto_renew {
            q.auto_renew = renew;
        }
        if let Some(note) = p.status_note {
            q.status_note = note;
        }
        q.last_synced_at = Some(now);
        q.source = p.source.unwrap_or(Source::Live);
        q.validate().map_err(Error::Invalid)?;
        q.rollover(now);
        Ok(())
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn send_test(state: &AppState) -> Result<(), String> {
    let port = {
        let status = state.status.lock().map_err(|e| e.to_string())?;
        if !status.listening {
            return Err("本地遥测服务未运行".into());
        }
        status.port
    };
    let token = state
        .data
        .lock()
        .map_err(|e| e.to_string())?
        .snapshot
        .settings
        .auth_token
        .clone();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post(format!("http://127.0.0.1:{port}/v1/tasks/report"))
        .bearer_auth(token)
        .json(&json!({
            "id": "lookit-hook-test",
            "agentName": "LookIt",
            "title": "遥测连接测试",
            "currentStep": "已收到本地 HTTP 报告",
            "status": "completed",
            "progress": 1
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("遥测测试失败 · HTTP {}", response.status()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::models::{fixtures::quota, SubscriptionQuota};
    use tempfile::TempDir;

    struct Server {
        dir: TempDir,
        url: String,
        token: String,
        client: reqwest::Client,
        handle: tokio::task::JoinHandle<()>,
    }

    impl Server {
        async fn start(quotas: Vec<SubscriptionQuota>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut db = Database::open(&dir.path().join("lookit.db")).unwrap();
            db.change(Utc::now(), |s, _| {
                s.quotas = quotas;
                Ok(())
            })
            .unwrap();
            let token = db.snapshot.settings.auth_token.clone();
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let url = format!("http://{}/v1", listener.local_addr().unwrap());
            let app = router(AppState::new(db, None));
            let handle = tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            Self {
                dir,
                url,
                token,
                client,
                handle,
            }
        }
        fn stored(&self) -> Snapshot {
            Database::open(&self.dir.path().join("lookit.db"))
                .unwrap()
                .snapshot
        }
        async fn post(&self, route: &str, body: Value) -> reqwest::Response {
            self.client
                .post(format!("{}/{}", self.url, route))
                .bearer_auth(&self.token)
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    }
    impl Drop for Server {
        fn drop(&mut self) {
            self.handle.abort();
        }
    }

    #[tokio::test]
    async fn health_public_state_redaction_and_auth_on_every_route() {
        let s = Server::start(vec![]).await;
        let health = s
            .client
            .get(format!("{}/health", s.url))
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), 200);
        assert_eq!(
            health.json::<Value>().await.unwrap(),
            json!({"ok": true, "port":19820, "version":"0.1.0"})
        );
        for (method, route) in [
            (reqwest::Method::GET, "state"),
            (reqwest::Method::POST, "tasks/report"),
            (reqwest::Method::POST, "quotas/update"),
        ] {
            for token in [None, Some("wrong")] {
                let mut req = s
                    .client
                    .request(method.clone(), format!("{}/{}", s.url, route));
                if let Some(token) = token {
                    req = req.bearer_auth(token);
                }
                assert_eq!(req.send().await.unwrap().status(), 401);
            }
        }
        let public = s
            .client
            .get(format!("{}/state", s.url))
            .bearer_auth(&s.token)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert!(public["settings"].get("authToken").is_none());
        assert!(!public.to_string().contains(&s.token));
        assert_eq!(public["settings"]["localScannerEnabled"], true);
        assert!(public["tasks"].is_array() && public["quotas"].is_array());
    }

    #[tokio::test]
    async fn report_defaults_updates_and_rejections_persist_atomically() {
        let s = Server::start(vec![]).await;
        let report = s.post("tasks/report", json!({"title":" Run tests "})).await;
        assert_eq!(report.status(), 200);
        let response = report.json::<Value>().await.unwrap();
        let id = response["id"].as_str().unwrap();
        assert!(Uuid::parse_str(id).is_ok());
        let before = s.stored();
        let task = before.tasks.iter().find(|t| t.id == id).unwrap();
        assert_eq!(task.origin, TaskOrigin::Telemetry);
        assert_eq!(task.agent_id, "custom");
        assert_eq!(task.agent_name, "custom");
        assert_eq!(task.title, "Run tests");
        assert_eq!(task.status, TaskStatus::Running);
        assert!(
            task.current_step.is_empty() && task.workspace.is_empty() && task.progress.is_none()
        );
        assert_eq!((task.step, task.total_steps), (1, 1));
        assert_eq!(s.post("tasks/report", json!({"id":id,"agentId":"cursor","title":"Test suite","currentStep":"Done","workspace":"sample","status":"completed","progress":1})).await.status(), 200);
        let after = s.stored();
        assert_eq!(before.tasks.len(), after.tasks.len());
        let updated = after.tasks.iter().find(|t| t.id == id).unwrap();
        assert_eq!(updated.started_at, task.started_at);
        assert!(updated.updated_at >= task.updated_at);
        assert_eq!(updated.finished_at, Some(updated.updated_at));
        assert_eq!(updated.agent_name, "cursor");
        for payload in [
            json!({"title":" "}),
            json!({"title":"x","progress":1.01}),
            json!({"title":"x","progress":-0.1}),
            json!({"title":"x","step":3,"totalSteps":1}),
        ] {
            assert_eq!(s.post("tasks/report", payload).await.status(), 400);
        }
        assert_eq!(s.stored(), after);
    }

    #[tokio::test]
    async fn quota_update_targets_window_and_persists_all_fields() {
        let s = Server::start(vec![quota("claude", Utc::now())]).await;
        let resets_at = Utc::now() + chrono::Duration::hours(2);
        let patch = json!({"providerId":"claude","windowId":"week","remaining":41,"resetsAt":resets_at,"burnRate":1.5,"resetCards":3,"expiresOn":"2030-01-12"});
        assert_eq!(s.post("quotas/update", patch).await.status(), 200);
        let after = s.stored();
        let q = &after.quotas[0];
        assert_eq!(q.source, Source::Live);
        assert_eq!(q.windows[0].remaining, 38);
        assert_eq!(q.windows[1].remaining, 41);
        assert_eq!(q.windows[1].resets_at, Some(resets_at));
        assert_eq!(q.burn_rate, Some(1.5));
        assert_eq!(q.reset_cards, 3);
        assert_eq!(q.expires_on.unwrap().to_string(), "2030-01-12");
        for (payload, code) in [
            (json!({"providerId":"claude","remaining":101}), 400),
            (json!({"providerId":"claude","resetCards":4}), 400),
            (json!({"providerId":"claude","windowId":"absent"}), 404),
            (json!({"providerId":"absent"}), 404),
        ] {
            assert_eq!(s.post("quotas/update", payload).await.status(), code);
        }
        assert_eq!(s.stored(), after);
        assert_eq!(
            s.post(
                "quotas/update",
                json!({"providerId":"claude","remaining":99,"source":"manual"})
            )
            .await
            .status(),
            200
        );
        let q = &s.stored().quotas[0];
        assert_eq!(q.windows[0].remaining, 99);
        assert_eq!(q.source, Source::Manual);
    }

    #[tokio::test]
    async fn telemetry_enriches_detected_providers_and_distinguishes_missing_from_null() {
        let mut detected = quota("cursor", Utc::now());
        detected.windows.clear();
        detected.reset_cards = 0;
        detected.reset_card_limit = 0;
        detected.source = Source::Detected;
        let server = Server::start(vec![detected]).await;
        let cursor = || {
            server
                .stored()
                .quotas
                .into_iter()
                .find(|q| q.provider_id == "cursor")
                .unwrap()
        };
        assert_eq!(
            server
                .post(
                    "quotas/update",
                    json!({"provider_id":"cursor", "plan":"Business",
            "expires_on":"2030-02-03","auto_renew":true,"status_note":"active"})
                )
                .await
                .status(),
            200
        );
        let q = cursor();
        assert!(q.windows.is_empty());
        assert_eq!(q.plan, "Business");
        assert_eq!(q.auto_renew, Some(true));
        assert_eq!(q.status_note.as_deref(), Some("active"));
        assert_eq!(
            server
                .post(
                    "quotas/update",
                    json!({"providerId":"cursor","window_id":"week","remaining":0,
            "window_label":"周额度","cadence":"weekly","period_hours":168})
                )
                .await
                .status(),
            200
        );
        let q = cursor();
        assert_eq!(q.expires_on.unwrap().to_string(), "2030-02-03");
        assert_eq!(q.windows.len(), 1);
        let w = &q.windows[0];
        assert_eq!(
            (&w.id[..], &w.label[..], w.remaining, w.period_hours),
            ("week", "周额度", 0, Some(168))
        );
        assert_eq!(w.cadence, Cadence::Weekly);
        assert!(w.resets_at.is_none() && q.last_synced_at.is_some());
        assert_eq!(
            server
                .post(
                    "quotas/update",
                    json!({"providerId":"cursor","expiresOn":null,"autoRenew":null,
            "statusNote":null})
                )
                .await
                .status(),
            200
        );
        let cleared = cursor();
        assert!(
            cleared.expires_on.is_none()
                && cleared.auto_renew.is_none()
                && cleared.status_note.is_none()
        );
        assert_eq!(q.windows, cleared.windows);
    }

    #[tokio::test]
    async fn concurrent_reports_and_quota_updates_both_survive() {
        let s = Server::start(vec![quota("codex", Utc::now())]).await;
        let (task, quota) = tokio::join!(
            s.post(
                "tasks/report",
                json!({"id":"concurrent","title":"Compiled"})
            ),
            s.post(
                "quotas/update",
                json!({"providerId":"codex","remaining":19})
            )
        );
        assert_eq!(
            (task.status().as_u16(), quota.status().as_u16()),
            (200, 200)
        );
        let stored = s.stored();
        assert!(stored.tasks.iter().any(|t| t.id == "concurrent"));
        assert_eq!(
            stored
                .quotas
                .iter()
                .find(|q| q.provider_id == "codex")
                .unwrap()
                .windows[0]
                .remaining,
            19
        );
    }

    #[tokio::test]
    async fn one_click_test_reaches_the_listener_and_becomes_a_persisted_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lookit.db");
        let state = AppState::new(Database::open(&path).unwrap(), None);
        assert!(send_test(&state).await.is_err());
        let server = tokio::spawn(serve_at(state.clone(), 0));
        tokio::time::timeout(Duration::from_secs(3), async {
            while !state.status.lock().unwrap().listening {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        send_test(&state).await.unwrap();
        send_test(&state).await.unwrap();
        let snapshot = Database::open(&path).unwrap().snapshot;
        let mut reported = snapshot.tasks.iter().filter(|t| t.id == "lookit-hook-test");
        let task = reported.next().unwrap();
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(task.origin, TaskOrigin::Telemetry);
        assert!(reported.next().is_none());
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn occupied_port_sets_offline_status_and_keeps_app_running() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let state = AppState::new(
            Database::init(rusqlite::Connection::open_in_memory().unwrap(), Utc::now()).unwrap(),
            None,
        );
        serve_at(state.clone(), listener.local_addr().unwrap().port()).await;
        let status = state.status.lock().unwrap();
        assert!(!status.listening);
        assert!(status.error.is_some());
    }
}
