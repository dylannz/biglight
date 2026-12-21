//! The phone app's API. Small on purpose: tap a look, move the master, and a
//! handful of setup calls. Everything the phone shows streams over /api/live.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::services::{ServeDir, ServeFile};

use crate::engine::RawBlock;
use crate::show::{Calibration, Look, Show};
use crate::App;

type AppState = Arc<App>;

pub fn router(app: AppState, web_dir: &Path) -> Router {
    let index = web_dir.join("index.html");
    Router::new()
        .route("/api/state", get(state))
        .route("/api/show", put(put_show))
        .route("/api/go", post(go))
        .route("/api/try", post(try_look))
        .route("/api/master", post(master))
        .route("/api/blackout", post(blackout))
        .route("/api/identify", post(identify))
        .route("/api/raw", post(raw))
        .route("/api/calibrate", post(calibrate))
        .route("/api/ports", get(ports))
        .route("/api/live", get(live))
        .fallback_service(ServeDir::new(web_dir).fallback(ServeFile::new(index)))
        .with_state(app)
}

fn problem(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

async fn state(State(app): State<AppState>) -> Json<Value> {
    let show = app.show.lock().clone();
    let profiles = app.profiles.lock().clone();
    let output = app.status.lock().clone();
    Json(json!({ "show": show, "profiles": profiles, "output": output }))
}

/// Replace the show. The phone must say which revision it edited.
async fn put_show(State(app): State<AppState>, Json(mut incoming): Json<Show>) -> Response {
    let mut show = app.show.lock();
    if incoming.rev != show.rev {
        return problem(
            StatusCode::CONFLICT,
            "Someone else changed the setup while you were editing. Your screen has been refreshed - please make the change again.",
        );
    }
    if let Err(e) = incoming.validate() {
        return problem(StatusCode::BAD_REQUEST, e);
    }
    incoming.profiles.retain(|p| !p.builtin);
    let message = describe_change(&show, &incoming);
    *show = incoming;
    app.changed(&mut show, message);
    Json(json!({ "show": *show, "profiles": *app.profiles.lock() })).into_response()
}

fn describe_change(old: &Show, new: &Show) -> String {
    let mut parts = vec![];
    if old.fixtures != new.fixtures {
        parts.push(format!("lights: {}", new.fixtures.len()));
    }
    if old.looks != new.looks {
        parts.push(format!("looks: {}", new.looks.len()));
    }
    if old.profiles != new.profiles {
        parts.push("light types".to_string());
    }
    if old.settings != new.settings {
        parts.push("settings".to_string());
    }
    if parts.is_empty() {
        "Save".into()
    } else {
        format!("Edit {}", parts.join(", "))
    }
}

#[derive(Deserialize)]
struct GoBody {
    id: String,
}

async fn go(State(app): State<AppState>, Json(body): Json<GoBody>) -> Response {
    let (look, fade) = {
        let show = app.show.lock();
        let Some(look) = show.looks.iter().find(|l| l.id == body.id).cloned() else {
            return problem(StatusCode::NOT_FOUND, "That look has been deleted");
        };
        (look, show.settings.fade_ms)
    };
    let now = app.now();
    app.set_raw(None);
    {
        let mut live = app.live.lock();
        live.blackout = false;
        live.go(look, Some(body.id), now, Duration::from_millis(fade as u64));
    }
    app.remember_live();
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct TryBody {
    look: Look,
    /// Fade time; 0 while dragging a colour picker so it tracks the finger.
    #[serde(default)]
    fade_ms: u32,
}

/// Show a look that is not saved: the quick colour picker and the look editor.
async fn try_look(State(app): State<AppState>, Json(body): Json<TryBody>) -> StatusCode {
    let now = app.now();
    let mut live = app.live.lock();
    live.blackout = false;
    live.go(body.look, None, now, Duration::from_millis(body.fade_ms as u64));
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct ValueBody {
    value: f32,
}

async fn master(State(app): State<AppState>, Json(body): Json<ValueBody>) -> StatusCode {
    app.live.lock().master = body.value.clamp(0.0, 1.0);
    app.remember_live();
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct OnBody {
    on: bool,
}

async fn blackout(State(app): State<AppState>, Json(body): Json<OnBody>) -> StatusCode {
    app.live.lock().blackout = body.on;
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct IdentifyBody {
    id: String,
    on: bool,
}

/// Flash one light so you can see which one it is.
async fn identify(State(app): State<AppState>, Json(body): Json<IdentifyBody>) -> StatusCode {
    let mut live = app.live.lock();
    if body.on {
        live.identify.insert(body.id);
    } else {
        live.identify.remove(&body.id);
    }
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct RawBody {
    start: Option<u16>,
    #[serde(default)]
    values: Vec<u8>,
}

/// Drive channels directly, for working out what an unknown light does.
/// Send `{}` to stop.
async fn raw(State(app): State<AppState>, Json(body): Json<RawBody>) -> StatusCode {
    match body.start {
        Some(start) if (1..=512).contains(&start) => app.set_raw(Some(RawBlock { start, values: body.values })),
        _ => app.set_raw(None),
    }
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct CalibrateBody {
    id: String,
    calibration: Calibration,
}

/// Change one light's trims live while a slider moves; saved a moment later.
async fn calibrate(State(app): State<AppState>, Json(body): Json<CalibrateBody>) -> Response {
    let mut show = app.show.lock();
    let Some(fixture) = show.fixtures.iter_mut().find(|f| f.id == body.id) else {
        return problem(StatusCode::NOT_FOUND, "That light has been removed");
    };
    fixture.calibration = body.calibration;
    let message = format!("Calibrate {}", fixture.name);
    app.changed(&mut show, message);
    Json(json!({ "rev": show.rev })).into_response()
}

async fn ports() -> Json<Value> {
    Json(json!(crate::dmx::all_ports()))
}

async fn live(State(app): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| stream(app, socket))
}

async fn stream(app: AppState, mut socket: WebSocket) {
    let mut frames = app.frames.subscribe();
    loop {
        let frame = frames.borrow_and_update().clone();
        if !frame.is_empty() && socket.send(Message::Text(frame.into())).await.is_err() {
            return;
        }
        tokio::select! {
            changed = frames.changed() => if changed.is_err() { return },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            },
        }
    }
}
