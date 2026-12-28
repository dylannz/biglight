//! biglight: dead-simple DMX lighting you run from a phone.
//!
//! One process: a render thread that sends DMX about 40 times a second, and a
//! small web server for the phone app (REST to change things, a WebSocket that
//! streams what the lights are doing).

mod aim;
mod api;
mod auto;
mod beat;
mod color;
mod dmx;
mod driver;
mod ears;
mod engine;
mod form;
mod listen;
mod net;
mod parts;
mod pitch;
#[cfg(test)]
mod score;
mod show;
mod tls;
mod trace;
mod trained;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

use dmx::{DmxOutput, OutputStatus, UNIVERSE_SIZE};
use driver::Registry;
use engine::Live;
use show::{Show, Store};

const FRAME: Duration = Duration::from_millis(25);

pub struct App {
    pub store: Store,
    pub show: Mutex<Show>,
    pub registry: Mutex<Arc<Registry>>,
    pub live: Mutex<Live>,
    pub status: Mutex<OutputStatus>,
    pub started: Instant,
    pub frames: watch::Sender<String>,
    save_tx: mpsc::UnboundedSender<String>,
    raw_set_at: Mutex<Option<Instant>>,
}

/// The web app's build, so open phones can tell when to reload.
static BUILD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// What survives a restart besides the show: which look was on.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Resume {
    look_id: Option<String>,
    master: Option<f32>,
    /// Keeping time with the audio input.
    #[serde(default)]
    follow: bool,
    times: Option<f32>,
    #[serde(default)]
    hits: bool,
    #[serde(default)]
    early: f32,
    #[serde(default)]
    auto: bool,
}

impl App {
    pub fn now(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// Record a change to the show: bump the revision and save soon.
    pub fn changed(&self, show: &mut Show, message: impl Into<String>) {
        show.rev += 1;
        *self.registry.lock() = Arc::new(Registry::new(&show.drivers));
        let _ = self.save_tx.send(message.into());
    }

    pub fn set_raw(&self, raw: Option<engine::RawBlock>) {
        *self.raw_set_at.lock() = raw.as_ref().map(|_| Instant::now());
        self.live.lock().raw = raw;
    }

    pub fn remember_live(&self) {
        let live = self.live.lock();
        let resume = Resume {
            look_id: live.look_id.clone(),
            master: Some(live.master),
            follow: live.follow,
            times: Some(live.times),
            hits: live.hits,
            early: live.early,
            auto: live.auto.on,
        };
        drop(live);
        if let Ok(text) = serde_json::to_string(&resume) {
            let _ = std::fs::write(self.store.dir().join("live.json"), text);
        }
    }
}

/// Where the show, the trained model and so on are kept.
fn data_dir() -> PathBuf {
    std::env::var_os("BIGLIGHT_DATA").map_or("data".into(), PathBuf::from)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let data_dir = data_dir();
    let _ = trace::DIR.set(std::path::PathBuf::from(&data_dir).join("traces"));
    let web_dir = std::env::var("BIGLIGHT_WEB")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("web/dist"));
    // Which app the phones should be running: changes when a new one is built.
    let index = std::fs::read(web_dir.join("index.html")).unwrap_or_default();
    let _ = BUILD.set(format!("{:x}", {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        index.hash(&mut h);
        h.finish()
    }));
    let port: u16 = std::env::var("BIGLIGHT_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let store = Store::new(&data_dir);
    let show = store.load();
    store.save(&show)?;
    store.commit("Start biglight");
    let registry = Arc::new(Registry::new(&show.drivers));

    let (save_tx, save_rx) = mpsc::unbounded_channel();
    let (frames, _) = watch::channel(String::new());
    let app = Arc::new(App {
        store,
        show: Mutex::new(show),
        registry: Mutex::new(registry),
        live: Mutex::new(Live::default()),
        status: Mutex::new(OutputStatus::default()),
        started: Instant::now(),
        frames,
        save_tx,
        raw_set_at: Mutex::new(None),
    });

    resume(&app);
    tokio::spawn(saver(app.clone(), save_rx));
    let render_app = app.clone();
    std::thread::Builder::new()
        .name("dmx".into())
        .spawn(move || render_loop(render_app))?;
    let ear_app = app.clone();
    std::thread::Builder::new()
        .name("listen".into())
        .spawn(move || listen::run(ear_app))?;

    let router = api::router(app.clone(), &web_dir);
    let https_port: u16 = std::env::var("BIGLIGHT_HTTPS_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8443);
    if https_port != 0 {
        if let Err(e) = https(&data_dir, https_port, router.clone()).await {
            tracing::warn!("no https (phone pointing won't work): {e:#}");
        }
    }
    // Both IPv4 and IPv6: phones often reach ace.local by its IPv6 address first.
    let listener = match tokio::net::TcpListener::bind(("::", port)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", port)).await?,
    };
    tracing::info!(
        "biglight on http://{} (data in {data_dir:?}, web from {web_dir:?})",
        listener.local_addr()?
    );
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

/// The same app over https, with the box's own certificate, remade whenever
/// the box's names or addresses change.
async fn https(data_dir: &std::path::Path, port: u16, router: axum::Router) -> anyhow::Result<()> {
    use axum_server::tls_rustls::RustlsConfig;
    // ring rather than aws-lc: it builds on the box without cmake.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let certs = tls::Tls::open(data_dir)?;
    let cert = certs.server(&tls::names())?;
    let config =
        RustlsConfig::from_pem(cert.cert_pem.into_bytes(), cert.key_pem.into_bytes()).await?;
    let _ = tls::CA.set(certs.ca_der.clone());

    let reload = config.clone();
    let mut had = cert.names;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let now = tls::names();
            if now == had {
                continue;
            }
            match certs.server(&now) {
                Ok(c) => match reload
                    .reload_from_pem(c.cert_pem.into_bytes(), c.key_pem.into_bytes())
                    .await
                {
                    Ok(()) => had = now,
                    Err(e) => tracing::warn!("couldn't switch certificates: {e}"),
                },
                Err(e) => tracing::warn!("couldn't make a certificate: {e:#}"),
            }
        }
    });

    // As for http: IPv6 and IPv4 on one socket, or IPv4 alone if there's no IPv6.
    let listener = std::net::TcpListener::bind(("::", port))
        .or_else(|_| std::net::TcpListener::bind(("0.0.0.0", port)))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let server = axum_server::from_tcp_rustls(listener, config);
    let _ = tls::PORT.set(port);
    tokio::spawn(async move {
        if let Err(e) = server.serve(router.into_make_service()).await {
            tracing::warn!("https stopped: {e}");
        }
    });
    tracing::info!("and on https://{addr}");
    Ok(())
}

/// Put back the look that was on before a restart or power cut.
fn resume(app: &App) {
    let Ok(text) = std::fs::read_to_string(app.store.dir().join("live.json")) else {
        return;
    };
    let Ok(resume) = serde_json::from_str::<Resume>(&text) else {
        return;
    };
    let show = app.show.lock();
    let mut live = app.live.lock();
    if let Some(master) = resume.master {
        live.master = master;
    }
    live.follow = resume.follow;
    live.times = resume.times.unwrap_or(1.0);
    live.hits = resume.hits;
    live.early = resume.early;
    if resume.auto {
        tracing::info!("resuming auto");
        live.auto = auto::Auto::start(1);
    }
    if let Some(look) = resume
        .look_id
        .and_then(|id| show.looks.iter().find(|l| l.id == id).cloned())
    {
        tracing::info!("resuming look {}", look.name);
        let id = look.id.clone();
        live.go(look, Some(id), 0.0, Duration::from_secs(3));
    }
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Save shortly after the last change, so dragging a slider is one commit.
async fn saver(app: Arc<App>, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(first) = rx.recv().await {
        let mut messages = vec![first];
        loop {
            match tokio::time::timeout(Duration::from_millis(1500), rx.recv()).await {
                Ok(Some(m)) => messages.push(m),
                Ok(None) => return,
                Err(_) => break,
            }
        }
        messages.dedup();
        let show = app.show.lock().clone();
        let app2 = app.clone();
        let message = messages.join("; ");
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = app2.store.save(&show) {
                tracing::error!("could not save the show: {e}");
                return;
            }
            app2.store.commit(&message);
        })
        .await;
    }
}

/// The DMX values as two hex digits each, up to the last that isn't zero.
fn hex_used(universe: &[u8]) -> String {
    let used = universe.iter().rposition(|v| *v > 0).map_or(0, |i| i + 1);
    universe[..used]
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn dmx_is_sent_up_to_the_last_channel_in_use() {
        assert_eq!(super::hex_used(&[0, 255, 10, 0, 0]), "00ff0a");
        assert_eq!(super::hex_used(&[0; 512]), "");
    }
}

fn render_loop(app: Arc<App>) {
    let mut output = DmxOutput::new();
    let mut universe = [0u8; UNIVERSE_SIZE];
    let mut last = app.now();
    let mut frame_no: u64 = 0;
    let mut fps = 0.0f32;
    loop {
        let tick = Instant::now();
        let t = app.now();
        let dt = (t - last).max(0.0);
        last = t;
        if dt > 0.0 {
            fps += (1.0 / dt - fps) * 0.05;
        }

        // Forget a wizard's raw channels if its phone went away mid-step.
        if app
            .raw_set_at
            .lock()
            .is_some_and(|at| at.elapsed() > Duration::from_secs(120))
        {
            app.set_raw(None);
        }

        let (fixtures, room, rev, port) = {
            let show = app.show.lock();
            (
                show.fixtures.clone(),
                show.room.clone(),
                show.rev,
                show.settings.dmx_port.clone(),
            )
        };
        let registry = app.registry.lock().clone();
        let units = engine::expand(&fixtures, &registry);
        let frame_json = {
            let mut live = app.live.lock();
            live.render(&units, &registry, &room, t, dt, &mut universe);
            frame_no.is_multiple_of(3).then(|| {
                serde_json::json!({
                    "rev": rev,
                    "build": BUILD.get().map(String::as_str).unwrap_or(""),
                    "look_id": live.look_id,
                    "look_name": live.look.name,
                    // A mix made by hand, so any phone can carry on with it.
                    "mix": live.look_id.is_none().then_some(&live.look),
                    "master": live.master,
                    "blackout": live.blackout,
                    "lights": engine::frame_lights(&fixtures, &units, &live.shown),
                    "groups": live.groups,
                    "tempo": live.tempo,
                    "follow": live.follow,
                    "times": live.times,
                    "hits": live.hits,
                    "early": live.early,
                    "auto": live.auto.thinking(&live.ear, t),
                    "ear": live.ear,
                    "cue": live.cue.as_ref().map(|(list, i)| serde_json::json!({ "list": list, "index": i })),
                    "flash": live.flash.is_some(),
                    "solo": live.solo,
                    "out": live.out,
                    "hold": live.hold.keys().collect::<Vec<_>>(),
                    // For the status display: what's overriding the look,
                    // and exactly what goes down the wire.
                    "manual": live.manual.keys().collect::<Vec<_>>(),
                    "identify": live.identify,
                    "raw": live.raw.is_some(),
                    "dmx": hex_used(&universe),
                    "fps": fps.round(),
                    "up": t.round(),
                    "screens": app.frames.receiver_count(),
                })
            })
        };

        if output.preferred_port != port {
            output = DmxOutput::new();
            output.preferred_port = port;
        }
        output.send(&universe);
        if *app.status.lock() != output.status {
            *app.status.lock() = output.status.clone();
        }

        if let Some(mut json) = frame_json {
            json["output"] = serde_json::to_value(&output.status).unwrap_or_default();
            app.frames.send_replace(json.to_string());
        }
        frame_no += 1;
        if let Some(rest) = FRAME.checked_sub(tick.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}
