//! Listening to the box's audio input for the beat.
//!
//! The audio comes from `arecord`, run as a child: nothing to build against,
//! and if the sound card goes away it is simply started again. Set
//! BIGLIGHT_LISTEN to a shell command that writes 48 kHz stereo 16-bit
//! samples to use something else.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;

use crate::beat::{Beat, BeatFinder, KickFinder};
use crate::ears::Ears;
use crate::form::Form;
use crate::trained::Trained;
use crate::App;

const RATE: u32 = 48_000;
/// What the kick finder, the sound card and the lights add up to, in seconds:
/// the beat is called this much early so the lights land on it.
const LAG: f64 = 0.045;

/// The last half minute of the low end, for working out why the beat went
/// wrong: 2 kHz, which holds the kick and the bass but no words.
static HEARD: Mutex<VecDeque<i16>> = Mutex::new(VecDeque::new());
const HEARD_RATE: u32 = crate::form::RATE;

/// That half minute as a WAV file.
pub fn heard() -> Vec<u8> {
    let samples: Vec<u8> = HEARD.lock().iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + samples.len());
    out.extend(b"RIFF");
    out.extend((36 + samples.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // plain samples
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(HEARD_RATE.to_le_bytes());
    out.extend((HEARD_RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((samples.len() as u32).to_le_bytes());
    out.extend(samples);
    out
}

/// What the input is hearing, for the phones.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Ear {
    /// Audio is coming in (it may be silent).
    pub on: bool,
    /// What's wrong, if it isn't.
    pub problem: Option<String>,
    /// How loud the low end is, 0 to 1.
    pub level: f32,
    /// How loud all of it is, over the last moment.
    pub sound: f32,
    /// Counts up with every kick, so a phone can blink on each.
    pub kicks: u32,
    pub bpm: Option<f64>,
    /// The trained model has the lead, rather than the kicks.
    pub trained: bool,
    /// Somebody's singing, as far as the trained ears can tell.
    pub voice: bool,
    /// Seconds since the last kick.
    pub quiet: Option<f64>,
    /// How the music feels, against how it usually does.
    pub feel: crate::form::Feel,
    /// The key, and each bar's chord in it.
    pub harmony: crate::form::Harmony,
    /// Which part of the song it is: the chorus, say.
    pub part: Option<crate::parts::Part>,
    /// How many times it has turned to something new, and bars since.
    #[serde(skip)]
    pub turn: Option<(u32, u32)>,
    /// Which beat is the 1, and where the sections start.
    #[serde(skip)]
    pub place: Option<crate::form::Place>,
    /// The beat, in the app's own seconds.
    #[serde(skip)]
    pub beat: Option<Beat>,
}

pub fn run(app: Arc<App>) {
    let mut told = None;
    loop {
        let problem = match hear(&app) {
            Ok(()) => "The audio input stopped".to_string(),
            Err(why) => why,
        };
        if told.as_ref() != Some(&problem) {
            tracing::warn!("not listening for the beat: {problem}");
            told = Some(problem.clone());
        }
        app.live.lock().ear = Ear {
            problem: Some(problem),
            ..Ear::default()
        };
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Record from whichever socket has a cable in it, at a level that suits it:
/// a mixing desk into Line In needs no gain, and distorts with it; a
/// microphone needs plenty. Line In if both or neither has one.
fn choose_socket() {
    let amixer = |args: &[&str]| {
        Command::new("amixer")
            .args(["-c", "0"])
            .args(args)
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let plugged = |jack: &str| {
        amixer(&["cget", &format!("iface=CARD,name='{jack} Jack'")]).contains("values=on")
    };
    let (source, gain) = if plugged("Mic") && !plugged("Line") {
        ("Mic", "21dB")
    } else {
        ("Line", "0dB")
    };
    amixer(&["sset", "Input Source,0", source]);
    // Often muted until someone turns it up.
    amixer(&["sset", "Capture,0", gain, "cap"]);
    tracing::info!("listening to the {source} socket");
}

fn hear(app: &App) -> Result<(), String> {
    let mut command = match std::env::var("BIGLIGHT_LISTEN") {
        Ok(c) => {
            let mut sh = Command::new("sh");
            sh.args(["-c", &c]);
            sh
        }
        Err(_) if !cfg!(target_os = "linux") => {
            return Err("This computer isn't set up to listen".into())
        }
        Err(_) => {
            // Still heard every 10 ms, but with room to wait while the song is
            // counted again.
            let device = std::env::var("BIGLIGHT_MIC").unwrap_or_else(|_| "plughw:0,0".into());
            choose_socket();
            let mut c = Command::new("arecord");
            c.args(["-q", "-D", &device, "-t", "raw", "-f", "S16_LE", "-c", "2"])
                .args(["-r", &RATE.to_string(), "-F", "10000", "-B", "500000"]);
            c
        }
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => "The light box still needs its audio tools installed".into(),
            _ => format!("Couldn't start listening: {e}"),
        })?;
    let mut audio = child.stdout.take().unwrap();

    let mut ear = KickFinder::new(RATE);
    let mut finder = BeatFinder::new();
    let mut kicks = 0u32;
    // The app's clock less the audio's: the smallest seen is the truest, as
    // audio can only turn up late. It creeps so two clocks can drift apart.
    let mut offset = f64::INFINITY;
    let mut block = [0u8; (RATE / 100) as usize * 4];
    let mut again = 0u32;
    let mut form = Form::new();
    let model = crate::data_dir().join("beat.net");
    let mut trained = Trained::start(&model, RATE);
    let mut ears = Ears::start(&crate::data_dir().join("ears.net"), RATE);
    let mut hush = 0f32;
    let mut same = 0f32;
    let mut sound = 0f32;
    let (mut low, mut nth) = ([0f32; 3], 0u32);
    while audio.read_exact(&mut block).is_ok() {
        let mut power = 0f32;
        for s in block.as_chunks::<4>().0 {
            let v = |i: usize| i16::from_le_bytes([s[i], s[i + 1]]) as f32 / 32768.0;
            power += v(0) * v(0) + v(2) * v(2);
            // Three gentle filters at 3 kHz, then every 6th sample.
            let mut x = (v(0) + v(2)) / 2.0;
            for f in &mut low {
                *f += (x - *f) * 0.33;
                x = *f;
            }
            nth += 1;
            if nth == RATE / HEARD_RATE {
                nth = 0;
                let mut heard = HEARD.lock();
                if heard.len() >= (HEARD_RATE * 240) as usize {
                    heard.pop_front();
                }
                heard.push_back((x * 32767.0) as i16);
                drop(heard);
                form.feed(x, ear.secs(), finder.beat());
            }
            {
                // One side may be the other upside down: see `KickFinder`.
                same += (v(0) * v(2) - same) * 0.000_01;
                let other = if same < 0.0 { -v(2) } else { v(2) };
                let x = (v(0) + other) / 2.0;
                if let Some(t) = &mut trained {
                    t.feed(x);
                }
                if let Some(e) = &mut ears {
                    e.feed(x);
                }
            }
            let kick = ear.feed(v(0), v(2));
            if let Some(o) = ear.onset() {
                finder.hear(o);
            }
            if let Some(k) = kick {
                kicks = kicks.wrapping_add(1);
                finder.kick(k);
                form.kick(k.at);
            }
        }
        sound += ((power / (block.len() / 2) as f32).sqrt() - sound) * 0.2;
        // The next song may be nothing like it.
        hush = if sound < 0.002 { hush + 0.01 } else { 0.0 };
        if hush > 3.0 {
            form.forget();
            if let Some(t) = &trained {
                t.forget();
            }
            if let Some(e) = &mut ears {
                e.forget();
            }
            hush = 0.0;
        }
        // Not if it's about something long gone.
        let said = trained.as_ref().and_then(|t| t.heard());
        if let Some(h) = said.filter(|h| ear.secs() - h.until < 3.0) {
            finder.tell(h.beat, h.sure, ear.secs());
            form.tell(&h.ones);
        }
        for p in ears.iter_mut().flat_map(|e| e.heard()) {
            form.print(p.at, p.like);
        }
        let now = app.started.elapsed().as_secs_f64();
        offset = (offset + 0.000_002).min(now - ear.secs());
        let mut live = app.live.lock();
        if live.listen_again != again {
            // Just asked to follow. What's been heard already stands, unless
            // the tempo tapped says it's half or twice as fast.
            again = live.listen_again;
            finder.expect = live.tempo.map(f64::from);
            let apart = finder
                .beat()
                .zip(finder.expect)
                .map_or(0.0, |(b, tapped)| (b.bpm / tapped).log2().abs());
            if apart > 0.7 {
                finder.forget();
            }
        }
        live.ear = Ear {
            on: true,
            problem: None,
            level: ear.level().min(1.0),
            sound,
            kicks,
            bpm: finder.beat().map(|b| b.bpm),
            feel: form.feel(),
            harmony: form.harmony(),
            part: form.part(),
            turn: form.turn(),
            place: form.place(),
            voice: ears.as_ref().is_some_and(|e| e.singing()),
            trained: finder.led(ear.secs()),
            quiet: finder.last_kick().map(|k| ear.secs() - k),
            beat: finder.beat().map(|b| Beat {
                at: b.at + offset - LAG,
                ..b
            }),
        };
    }
    let _ = child.kill();
    let mut said = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut said);
    }
    let _ = child.wait();
    if kicks == 0 && ear.secs() == 0.0 {
        let refused = std::fs::File::open("/dev/snd/controlC0")
            .is_err_and(|e| e.kind() == ErrorKind::PermissionDenied);
        return Err(if refused {
            "The light box isn't allowed to use its audio input yet".into()
        } else {
            match said.lines().last() {
                Some(l) => format!("The audio input didn't start: {l}"),
                None => "The audio input didn't start".into(),
            }
        });
    }
    Ok(())
}
