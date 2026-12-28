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
use tower_http::set_header::SetResponseHeaderLayer;

use crate::aim::{self, Sample};
use crate::color::Rgb;
use crate::driver::{LightState, Match, Registry};
use crate::engine::{self, RawBlock};
use crate::show::{same_venue, AimCalibration, Calibration, Look, Motion, Show, Tune};
use crate::App;

type AppState = Arc<App>;

/// The box's certificate authority, for a phone to install and trust.
async fn cert() -> Response {
    match crate::tls::CA.get() {
        Some(der) => (
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/x-x509-ca-cert",
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"biglight.crt\"",
                ),
            ],
            der.clone(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "https isn't running on the box").into_response(),
    }
}

/// Where the https version is, and under which names.
async fn https_info() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "port": crate::tls::PORT.get(),
        "names": crate::tls::names(),
    }))
}

pub fn router(app: AppState, web_dir: &Path) -> Router {
    let index = web_dir.join("index.html");
    Router::new()
        .route("/api/state", get(state))
        .route("/api/where", post(set_where))
        .route("/api/cert/biglight.crt", get(cert))
        .route("/api/https", get(https_info))
        .route("/api/show", put(put_show))
        .route("/api/go", post(go))
        .route("/api/try", post(try_look))
        .route("/api/master", post(master))
        .route("/api/blackout", post(blackout))
        .route("/api/identify", post(identify))
        .route("/api/raw", post(raw))
        .route("/api/calibrate", post(calibrate))
        .route("/api/plan", post(plan))
        .route("/api/manual", post(manual))
        .route("/api/point", post(point))
        .route("/api/trace", post(trace))
        .route("/api/aim", post(save_aim))
        .route("/api/aim/guess", post(guess_aim))
        .route("/api/ports", get(ports))
        .route("/api/venues", get(venues))
        .route("/api/venues/open", post(open_venue))
        .route("/api/venues/new", post(new_venue))
        .route("/api/venues/forget", post(forget_venue))
        .route("/api/live", get(live))
        .route("/api/flash", post(flash))
        .route("/api/level", post(level))
        .route("/api/move", post(tune_move))
        .route("/api/tempo", post(tempo))
        .route("/api/auto", post(auto))
        .route("/api/auto/ask", post(ask_auto))
        .route("/api/heard.wav", get(heard))
        .route("/api/colours", post(colours))
        .route("/api/light", post(light_mode))
        .route("/api/cue", post(cue))
        .fallback_service(ServeDir::new(web_dir).fallback(ServeFile::new(index)))
        // Phones must check for a new app each time (a 304 when nothing
        // changed), or an installed home-screen app keeps an old version.
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-cache"),
        ))
        .with_state(app)
}

fn problem(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

async fn state(State(app): State<AppState>) -> Json<Value> {
    let show = app.show.lock().clone();
    let drivers = app.registry.lock().describe();
    let output = app.status.lock().clone();
    Json(json!({ "show": show, "drivers": drivers, "output": output }))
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
    incoming.drivers.retain(|d| !d.builtin);
    if let Err(e) = incoming.validate(&Registry::new(&incoming.drivers)) {
        return problem(StatusCode::BAD_REQUEST, e);
    }
    if !same_venue(&show.venue, &incoming.venue) {
        if incoming.venue.trim().is_empty() {
            return problem(StatusCode::BAD_REQUEST, "The venue needs a name");
        }
        if app
            .store
            .list_venues(&show.venue)
            .iter()
            .any(|v| same_venue(&v.name, &incoming.venue))
        {
            return problem(
                StatusCode::CONFLICT,
                format!("There is already a venue called {}", incoming.venue),
            );
        }
        app.store.forget_venue(&show.venue); // renamed: no stale copy under the old name
    }
    let message = describe_change(&show, &incoming);
    *show = incoming;
    app.changed(&mut show, message);
    let drivers = app.registry.lock().describe();
    Json(json!({ "show": *show, "drivers": drivers })).into_response()
}

fn describe_change(old: &Show, new: &Show) -> String {
    let mut parts = vec![];
    if old.fixtures != new.fixtures {
        parts.push(format!("lights: {}", new.fixtures.len()));
    }
    if old.looks != new.looks {
        parts.push(format!("looks: {}", new.looks.len()));
    }
    if old.room != new.room {
        parts.push("room".to_string());
    }
    if old.drivers != new.drivers {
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
        live.auto.on = false;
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
    let took_over = std::mem::take(&mut live.auto).on;
    live.go(
        body.look,
        None,
        now,
        Duration::from_millis(body.fade_ms as u64),
    );
    drop(live);
    if took_over {
        app.remember_live();
    }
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
struct FlashBody {
    /// A saved look, or one made on the spot; neither lets go.
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    look: Option<Look>,
}

/// Hold a look over the top at full while a finger is down.
async fn flash(State(app): State<AppState>, Json(body): Json<FlashBody>) -> Response {
    let look = match (body.look, body.id) {
        (Some(look), _) => Some(look),
        (None, Some(id)) => {
            let show = app.show.lock();
            match show.looks.iter().find(|l| l.id == id) {
                Some(l) => Some(l.clone()),
                None => return problem(StatusCode::NOT_FOUND, "That look has been deleted"),
            }
        }
        (None, None) => None,
    };
    app.live.lock().flash = look;
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct LevelBody {
    key: String,
    value: f32,
}

/// A group fader.
async fn level(State(app): State<AppState>, Json(body): Json<LevelBody>) -> StatusCode {
    let mut live = app.live.lock();
    if body.value >= 0.999 {
        live.levels.remove(&body.key);
    } else {
        live.levels.insert(body.key, body.value.clamp(0.0, 1.0));
    }
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct MoveBody {
    motion: Motion,
    tune: Tune,
}

/// Make a movement suit this room: every look and Auto use it so.
async fn tune_move(State(app): State<AppState>, Json(body): Json<MoveBody>) -> StatusCode {
    let mut show = app.show.lock();
    let tune = body.tune.sane();
    if tune == Tune::default() {
        show.room.moves.remove(&body.motion);
    } else {
        show.room.moves.insert(body.motion, tune);
    }
    app.changed(&mut show, "Adjust a movement");
    StatusCode::NO_CONTENT
}

/// Which of these colours each kind of light has: "exact", "close" (the
/// nearest on its wheel) or "no"; and whether it can mix any colour at all.
async fn colours(State(app): State<AppState>, Json(hexes): Json<Vec<String>>) -> Json<Value> {
    let show = app.show.lock().clone();
    let registry = app.registry.lock().clone();
    let mut kinds: std::collections::BTreeMap<String, (bool, Vec<u8>)> = Default::default();
    for f in &show.fixtures {
        let Some(d) = registry.get(&f.driver) else {
            continue;
        };
        let (mix, best) = kinds
            .entry(crate::engine::kind_key(d.as_ref()).1)
            .or_insert_with(|| (false, vec![0; hexes.len()]));
        *mix |= d.caps().color == crate::driver::ColorKind::Mix;
        for (b, hex) in best.iter_mut().zip(&hexes) {
            *b = (*b).max(match d.color_match(Rgb::parse(hex)) {
                Match::Exact => 2,
                Match::Close { .. } => 1,
                Match::No => 0,
            });
        }
    }
    let of = |best: &[u8]| -> Value {
        hexes
            .iter()
            .zip(best)
            .map(|(h, b)| (h.clone(), json!(["no", "close", "exact"][*b as usize])))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    Json(
        kinds
            .iter()
            .map(|(k, (mix, best))| (k.clone(), json!({ "mix": mix, "colours": of(best) })))
            .collect::<serde_json::Map<_, _>>()
            .into(),
    )
}

#[derive(Deserialize)]
struct TempoBody {
    bpm: Option<f32>,
    /// Keep time with the audio input instead.
    #[serde(default)]
    follow: bool,
    /// Go at this many times the beat it hears.
    times: Option<f32>,
    /// Flash on each kick instead of the beat.
    #[serde(default)]
    hits: Option<bool>,
    /// Move along by half a beat.
    #[serde(default)]
    shift: bool,
    /// Land this many milliseconds earlier.
    early: Option<f32>,
    /// This tempo was just tapped, so now is on the beat.
    #[serde(default)]
    tapped: bool,
}

/// The low end of what the input just heard, for debugging the beat.
async fn heard() -> Response {
    ([("content-type", "audio/wav")], crate::listen::heard()).into_response()
}

/// The tapped tempo, or following the input; neither puts effects back on
/// their own speeds.
async fn tempo(State(app): State<AppState>, Json(body): Json<TempoBody>) -> StatusCode {
    let mut live = app.live.lock();
    if let Some(times) = body.times {
        live.times = times.clamp(0.125, 4.0);
        live.hits = false;
    }
    if let Some(hits) = body.hits {
        live.hits = hits;
        // Kicks are too uneven to move by, so the heads keep to the beat.
        live.times = 1.0;
    }
    if body.shift {
        live.shift = (live.shift + 1) % 8;
    }
    if let Some(early) = body.early {
        live.early = early.clamp(-200.0, 200.0);
    }
    if body.follow {
        if !live.follow {
            live.listen_again = live.listen_again.wrapping_add(1);
            live.shift = 0;
        }
    } else {
        live.tempo = body.bpm.filter(|b| (20.0..=300.0).contains(b));
        if body.tapped {
            live.tap();
        }
    }
    if live.follow != body.follow {
        tracing::info!(
            "{} (showing {:?}, hearing {:?})",
            if body.follow {
                "following the kick"
            } else {
                "stopped following the kick"
            },
            live.tempo,
            live.ear.bpm
        );
    }
    live.follow = body.follow;
    drop(live);
    app.remember_live();
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum LightMode {
    Solo,
    Hold,
    Out,
    None,
}

#[derive(Deserialize)]
struct LightBody {
    /// A light's id; none with mode "none" lets every light go.
    #[serde(default)]
    id: Option<String>,
    mode: LightMode,
}

/// One light mid-show: only it, keep its colour, or leave it dark.
async fn light_mode(State(app): State<AppState>, Json(body): Json<LightBody>) -> StatusCode {
    let mut live = app.live.lock();
    let Some(id) = body.id else {
        live.solo.clear();
        live.out.clear();
        live.hold.clear();
        return StatusCode::NO_CONTENT;
    };
    live.solo.remove(&id);
    live.out.remove(&id);
    live.hold.remove(&id);
    match body.mode {
        LightMode::Solo => {
            live.solo.insert(id);
        }
        LightMode::Out => {
            live.out.insert(id);
        }
        LightMode::Hold => {
            let color = live.color_of(&id);
            live.hold.insert(id, color);
        }
        LightMode::None => {}
    }
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct CueBody {
    list: String,
    /// Go to this step; else the next one (or `step` from where it is).
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    step: Option<i64>,
}

/// Step through a set list: Go, Back, or jump to a step.
async fn cue(State(app): State<AppState>, Json(body): Json<CueBody>) -> Response {
    let (look, fade, index) = {
        let show = app.show.lock();
        let Some(list) = show.setlists.iter().find(|s| s.id == body.list) else {
            return problem(StatusCode::NOT_FOUND, "That set list has been deleted");
        };
        if list.cues.is_empty() {
            return problem(StatusCode::BAD_REQUEST, "That set list is empty");
        }
        let now = app
            .live
            .lock()
            .cue
            .clone()
            .filter(|(l, _)| *l == body.list)
            .map(|(_, i)| i as i64);
        let index = match body.index {
            Some(i) => i as i64,
            None => now.map(|i| i + body.step.unwrap_or(1)).unwrap_or(0),
        }
        .clamp(0, list.cues.len() as i64 - 1) as usize;
        let cue = &list.cues[index];
        let Some(look) = show.looks.iter().find(|l| l.id == cue.look_id).cloned() else {
            return problem(StatusCode::NOT_FOUND, "That step's look has been deleted");
        };
        (look, cue.fade_ms.unwrap_or(show.settings.fade_ms), index)
    };
    let now = app.now();
    app.set_raw(None);
    {
        let mut live = app.live.lock();
        live.blackout = false;
        live.auto.on = false;
        let id = look.id.clone();
        live.go(look, Some(id), now, Duration::from_millis(fade as u64));
        live.cue = Some((body.list, index));
    }
    app.remember_live();
    Json(serde_json::json!({ "index": index })).into_response()
}

#[derive(Deserialize)]
struct OnBody {
    on: bool,
}

/// Hand the lights to Auto, or take them back as they are.
async fn auto(State(app): State<AppState>, Json(body): Json<OnBody>) -> StatusCode {
    let now = app.now();
    if body.on {
        app.set_raw(None);
    }
    {
        let mut live = app.live.lock();
        if body.on == live.auto.on {
            return StatusCode::NO_CONTENT;
        }
        tracing::info!("auto {}", if body.on { "on" } else { "off" });
        if body.on {
            start_auto(&mut live, now);
        } else {
            live.auto.on = false;
        }
    }
    app.remember_live();
    StatusCode::NO_CONTENT
}

fn start_auto(live: &mut crate::engine::Live, now: f32) {
    live.auto = crate::auto::Auto::start((now * 1000.0) as u32);
    live.blackout = false;
    live.cue = None;
    if !live.follow {
        live.follow = true;
        live.shift = 0;
        live.listen_again = live.listen_again.wrapping_add(1);
    }
}

#[derive(Deserialize)]
struct AskBody {
    mood: Option<crate::auto::Mood>,
}

/// Go hard, mid or soft from this beat, whatever Auto makes of the music, or
/// with no mood count from this beat and go by the music.
async fn ask_auto(State(app): State<AppState>, Json(body): Json<AskBody>) -> StatusCode {
    use crate::auto::Mood;
    if matches!(
        body.mood,
        Some(Mood::Silent | Mood::Breakdown | Mood::Build)
    ) {
        return StatusCode::BAD_REQUEST;
    }
    let now = app.now();
    app.set_raw(None);
    {
        let mut live = app.live.lock();
        if !live.auto.on {
            start_auto(&mut live, now);
        }
        live.blackout = false;
        live.auto.ask(body.mood);
    }
    app.remember_live();
    StatusCode::NO_CONTENT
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
        Some(start) if (1..=512).contains(&start) => app.set_raw(Some(RawBlock {
            start,
            values: body.values,
        })),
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

/// Which lights a look would use, for the look editor and the run screen.
async fn plan(State(app): State<AppState>, Json(look): Json<Look>) -> Json<Value> {
    let (fixtures, room) = {
        let show = app.show.lock();
        (show.fixtures.clone(), show.room.clone())
    };
    let registry = app.registry.lock().clone();
    Json(engine::explain(
        &look,
        &engine::expand(&fixtures, &registry),
        &registry,
        &room,
    ))
}

#[derive(Deserialize)]
struct ManualBody {
    id: String,
    /// Leave out to hand the light back to the show.
    color: Option<String>,
    pan: Option<f32>,
    tilt: Option<f32>,
    zoom: Option<f32>,
}

/// Drive one light directly: steering a moving head onto a mark.
async fn manual(State(app): State<AppState>, Json(body): Json<ManualBody>) -> StatusCode {
    let driver = {
        let show = app.show.lock();
        let f = show.fixtures.iter().find(|f| f.id == body.id);
        f.map(|f| f.driver.clone())
    };
    let registry = app.registry.lock().clone();
    let gobo = driver
        .and_then(|d| registry.get(&d))
        .and_then(|d| d.def().target_gobo());
    let mut live = app.live.lock();
    match body.color {
        Some(color) => {
            let aim = match (body.pan, body.tilt) {
                (Some(p), Some(t)) => Some((p, t)),
                _ => None,
            };
            live.manual.insert(
                body.id,
                LightState {
                    color: Rgb::parse(&color),
                    aim,
                    zoom: body.zoom,
                    gobo,
                },
            );
        }
        None => {
            live.manual.remove(&body.id);
        }
    }
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct PointBody {
    id: String,
    x: f32,
    y: f32,
    /// Height to point at; the floor there if left out.
    #[serde(default)]
    z: Option<f32>,
    /// White if left out.
    #[serde(default)]
    color: Option<String>,
}

/// Point a calibrated moving head at a spot on the floor, to check it.
async fn point(State(app): State<AppState>, Json(body): Json<PointBody>) -> Response {
    let (fixture, z) = {
        let show = app.show.lock();
        let Some(f) = show.fixtures.iter().find(|f| f.id == body.id).cloned() else {
            return problem(StatusCode::NOT_FOUND, "That light has been removed");
        };
        (
            f,
            body.z.unwrap_or_else(|| show.room.floor_at(body.x, body.y)),
        )
    };
    let registry = app.registry.lock().clone();
    let (Some(pose), Some(driver)) = (fixture.pose(), registry.get(&fixture.driver)) else {
        return problem(StatusCode::BAD_REQUEST, "Calibrate this light's aim first");
    };
    let caps = driver.caps();
    let mut live = app.live.lock();
    let near = live
        .manual
        .get(&body.id)
        .and_then(|m| m.aim)
        .unwrap_or((0.0, 0.0));
    let Some((pan, tilt)) = pose.aim(
        body.x as f64,
        body.y as f64,
        z as f64,
        (near.0 as f64, near.1 as f64),
        caps.pan_range as f64,
        caps.tilt_range as f64,
    ) else {
        return problem(StatusCode::BAD_REQUEST, "This light can't point that far");
    };
    let aim = Some((pan as f32, tilt as f32));
    live.manual.insert(
        body.id,
        LightState {
            color: body.color.as_deref().map_or(Rgb::WHITE, Rgb::parse),
            aim,
            zoom: Some(0.0),
            gobo: driver.def().target_gobo(),
        },
    );
    Json(json!({ "pan": pan, "tilt": tilt })).into_response()
}

#[derive(Deserialize)]
struct AimBody {
    id: String,
    samples: Vec<Sample>,
    /// Only keep these as spots done so far; don't work anything out yet.
    #[serde(default)]
    draft: bool,
    /// Roughly where the light is on the plan; kept from before if left out.
    #[serde(default)]
    near: Option<[f64; 2]>,
    /// Exactly where it is (x, y, height); kept from before if left out.
    #[serde(default)]
    at: Option<[f64; 3]>,
    /// Forget a measured position given before.
    #[serde(default)]
    unmeasured: bool,
}

/// Work out where a moving head hangs from the marks it was steered onto,
/// and keep it. Send no samples to forget the calibration.
async fn save_aim(State(app): State<AppState>, Json(body): Json<AimBody>) -> Response {
    if body.draft {
        let mut show = app.show.lock();
        let Some(fixture) = show.fixtures.iter_mut().find(|f| f.id == body.id) else {
            return problem(StatusCode::NOT_FOUND, "That light has been removed");
        };
        let n = body.samples.len();
        let aim = fixture.aim.get_or_insert_with(Default::default);
        aim.draft = body.samples;
        if body.near.is_some() {
            aim.near = body.near;
        }
        if body.at.is_some() || body.unmeasured {
            aim.at = body.at;
        }
        let message = format!("Aim setup of {}: {n} spots so far", fixture.name);
        app.changed(&mut show, message);
        return Json(json!({ "rev": show.rev, "pose": null })).into_response();
    }
    let (near, at) = {
        let show = app.show.lock();
        let kept = show
            .fixtures
            .iter()
            .find(|f| f.id == body.id)
            .and_then(|f| f.aim.clone())
            .unwrap_or_default();
        (
            body.near.or(kept.near),
            if body.unmeasured {
                None
            } else {
                body.at.or(kept.at)
            },
        )
    };
    let near = at.map(|[x, y, _]| [x, y]).or(near);
    let (pose, samples, fixed) = if body.samples.is_empty() {
        (None, vec![], None)
    } else {
        let solved = match at {
            Some(at) => aim::solve_at(&body.samples, at),
            None => aim::solve_near(&body.samples, near.map(|[x, y]| (x, y))),
        };
        match solved {
            Ok((pose, samples, fixed)) => (Some(pose), samples, fixed),
            Err(e) => return problem(StatusCode::BAD_REQUEST, e),
        }
    };
    let mut show = app.show.lock();
    let Some(fixture) = show.fixtures.iter_mut().find(|f| f.id == body.id) else {
        return problem(StatusCode::NOT_FOUND, "That light has been removed");
    };
    fixture.aim = Some(AimCalibration {
        samples,
        pose,
        draft: vec![],
        near,
        at,
    });
    let message = format!("Calibrate aim of {}", fixture.name);
    app.changed(&mut show, message);
    Json(json!({ "rev": show.rev, "pose": pose, "fixed": fixed })).into_response()
}

#[derive(Deserialize)]
struct WhereBody {
    id: String,
    /// Where a moving head is (x, y on the plan, and height); none to forget it.
    at: Option<[f64; 3]>,
}

/// Say where a moving head is, at any time: before its aim setup (which then
/// needs fewer spots), or after it (its spots are worked out again from there).
async fn set_where(State(app): State<AppState>, Json(body): Json<WhereBody>) -> Response {
    if let Some([x, y, z]) = body.at {
        if !(x.is_finite() && y.is_finite() && z.is_finite()) || z < -1.0 || z > 50.0 {
            return problem(StatusCode::BAD_REQUEST, "That isn't a place in the room");
        }
    }
    let kept = {
        let show = app.show.lock();
        match show.fixtures.iter().find(|f| f.id == body.id) {
            Some(f) => f.aim.clone().unwrap_or_default(),
            None => return problem(StatusCode::NOT_FOUND, "That light has been removed"),
        }
    };
    // With spots done, work out which way it faces again from the new place.
    let mut note = None;
    let mut solved = None;
    if kept.samples.len() >= 2 {
        let r = match body.at {
            Some(at) => aim::solve_at(&kept.samples, at),
            None if kept.samples.len() >= 4 => {
                aim::solve_near(&kept.samples, kept.near.map(|[x, y]| (x, y)))
            }
            None => Err("Not enough spots to work out where it is - redo its aim setup".into()),
        };
        match r {
            Ok(r) => solved = Some(r),
            Err(e) => note = Some(e),
        }
    }
    let mut show = app.show.lock();
    let Some(fixture) = show.fixtures.iter_mut().find(|f| f.id == body.id) else {
        return problem(StatusCode::NOT_FOUND, "That light has been removed");
    };
    let aim = fixture.aim.get_or_insert_with(Default::default);
    aim.at = body.at;
    if let Some([x, y, _]) = body.at {
        aim.near = Some([x, y]);
    }
    let mut fixed = None;
    if let Some((pose, samples, f)) = solved {
        aim.pose = Some(pose);
        aim.samples = samples;
        fixed = f;
    }
    let pose = aim.pose;
    let message = format!("Set where {} is", fixture.name);
    app.changed(&mut show, message);
    Json(json!({ "rev": show.rev, "pose": pose, "fixed": fixed, "note": note })).into_response()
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

// ---- venues ----------------------------------------------------------------

async fn venues(State(app): State<AppState>) -> Json<Value> {
    let current = app.show.lock().venue.clone();
    Json(json!({ "current": current, "others": app.store.list_venues(&current) }))
}

#[derive(Deserialize)]
struct VenueBody {
    name: String,
    /// For a new venue: copy the room, placements and aim too.
    #[serde(default)]
    copy: bool,
}

/// Swap in another venue's show, putting the current one away first.
fn switch_to(app: &App, show: &mut Show, mut next: Show, message: String) -> Response {
    if let Err(e) = next.validate(&Registry::new(&next.drivers)) {
        return problem(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = app.store.save_venue(show) {
        return problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not put {} away: {e}", show.venue),
        );
    }
    next.rev = show.rev;
    *show = next;
    app.changed(show, message);
    {
        let mut live = app.live.lock();
        live.manual.clear();
        live.identify.clear();
    }
    app.set_raw(None);
    let drivers = app.registry.lock().describe();
    Json(json!({ "show": *show, "drivers": drivers })).into_response()
}

async fn open_venue(State(app): State<AppState>, Json(body): Json<VenueBody>) -> Response {
    let mut show = app.show.lock();
    if same_venue(&show.venue, &body.name) {
        let drivers = app.registry.lock().describe();
        return Json(json!({ "show": *show, "drivers": drivers })).into_response();
    }
    let Some(next) = app.store.load_venue(&body.name) else {
        return problem(
            StatusCode::NOT_FOUND,
            format!("No venue called {}", body.name),
        );
    };
    let message = format!("Switch to {}", next.venue);
    switch_to(&app, &mut show, next, message)
}

async fn new_venue(State(app): State<AppState>, Json(body): Json<VenueBody>) -> Response {
    let mut show = app.show.lock();
    let name = body.name.trim();
    if name.is_empty() {
        return problem(StatusCode::BAD_REQUEST, "The venue needs a name");
    }
    if same_venue(&show.venue, name)
        || app
            .store
            .list_venues(&show.venue)
            .iter()
            .any(|v| same_venue(&v.name, name))
    {
        return problem(
            StatusCode::CONFLICT,
            format!("There is already a venue called {name}"),
        );
    }
    let next = if body.copy {
        Show {
            venue: name.to_string(),
            ..show.clone()
        }
    } else {
        show.for_new_venue(name)
    };
    switch_to(&app, &mut show, next, format!("New venue {name}"))
}

async fn forget_venue(State(app): State<AppState>, Json(body): Json<VenueBody>) -> Response {
    let mut show = app.show.lock();
    if same_venue(&show.venue, &body.name) {
        return problem(
            StatusCode::BAD_REQUEST,
            "That's the venue in use - switch to another first",
        );
    }
    app.store.forget_venue(&body.name);
    app.changed(&mut show, format!("Forget venue {}", body.name));
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct GuessBody {
    id: String,
    samples: Vec<Sample>,
    x: f32,
    y: f32,
    /// Height of the spot (the ceiling, say); the floor there if left out.
    #[serde(default)]
    z: Option<f32>,
    /// Where the light is, if measured.
    #[serde(default)]
    at: Option<[f64; 3]>,
}

/// Mid-calibration: from the marks so far, where should the light point to
/// hit the next one? Saves nothing - it just saves people steering.
async fn guess_aim(State(app): State<AppState>, Json(body): Json<GuessBody>) -> Response {
    let (driver, z) = {
        let show = app.show.lock();
        let Some(f) = show.fixtures.iter().find(|f| f.id == body.id) else {
            return problem(StatusCode::NOT_FOUND, "That light has been removed");
        };
        (
            f.driver.clone(),
            body.z.unwrap_or_else(|| show.room.floor_at(body.x, body.y)),
        )
    };
    let Some(driver) = app.registry.lock().get(&driver).cloned() else {
        return problem(StatusCode::BAD_REQUEST, "Unknown light type");
    };
    let solved = match body.at {
        Some(at) => aim::solve_at(&body.samples, at).map(|(pose, _, _)| pose),
        None => aim::solve(&body.samples),
    };
    let pose = match solved {
        Ok(pose) => pose,
        Err(e) => return problem(StatusCode::BAD_REQUEST, e),
    };
    let near = body.samples.last().map_or((0.0, 0.0), |s| (s.pan, s.tilt));
    let caps = driver.caps();
    match pose.aim(
        body.x as f64,
        body.y as f64,
        z as f64,
        near,
        caps.pan_range as f64,
        caps.tilt_range as f64,
    ) {
        Some((pan, tilt)) => Json(json!({ "pan": pan, "tilt": tilt })).into_response(),
        None => problem(StatusCode::BAD_REQUEST, "Out of reach"),
    }
}

#[derive(Deserialize)]
struct TraceBody {
    /// "start", or "stop" with what the phone saw.
    action: String,
    #[serde(default)]
    phone: Value,
    #[serde(default)]
    about: Value,
}

/// Record what the moving heads are told while a phone points them.
async fn trace(Json(body): Json<TraceBody>) -> Response {
    match body.action.as_str() {
        "start" => {
            crate::trace::start();
            Json(json!({ "ok": true })).into_response()
        }
        "stop" => match crate::trace::stop(body.phone, body.about) {
            Ok(file) => Json(json!({ "file": file })).into_response(),
            Err(e) => problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Couldn't save it: {e}"),
            ),
        },
        _ => problem(StatusCode::BAD_REQUEST, "start or stop"),
    }
}
