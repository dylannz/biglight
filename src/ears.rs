//! YAMNet, a trained model that knows sounds by ear: what's playing, near
//! enough, and whether somebody is singing.
//!
//! By the TensorFlow authors, under the Apache 2.0 licence:
//! <https://github.com/tensorflow/models/tree/master/research/audioset/yamnet>.
//! The weights come by way of `tools/convert_yamnet.py`.
//!
//! It hears a second at a time and boils it down to 1024 numbers, its print.
//! Two bits of music that sound alike have prints alike, whatever the notes,
//! so they say where one part of a song ends and another starts.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use parking_lot::Mutex;

use crate::net::{Linear, Weights};
use crate::trained::fft;

const RATE: usize = 16_000;
const HOP: usize = 160;
const LONG: usize = 400;
const SIZE: usize = 512;
const BANDS: usize = 64;
/// Frames of 10 ms it hears at once.
const FRAMES: usize = 96;
/// How often to ask it, in seconds.
const EVERY: f64 = 0.5;
/// How strides go, layer by layer after the first.
const STRIDES: [usize; 13] = [1, 2, 1, 2, 1, 2, 1, 1, 1, 1, 1, 2, 1];
/// As loud as what it learnt from.
const LOUD: f32 = 0.1;
/// How sure it is of a voice, over a few seconds, to call it singing, and to
/// say it has stopped.
const VOICE: f32 = 0.10;
const NO_VOICE: f32 = 0.04;
/// Looks to go by: four seconds.
const LOOKS: usize = 8;

/// One moment, as it heard it.
#[derive(Debug, Clone)]
pub struct Print {
    /// The middle of it, in seconds of audio.
    pub at: f64,
    /// What it sounds like, of length 1.
    pub like: Vec<f32>,
    /// How likely there's a voice, 0 to 1.
    pub voice: f32,
}

/// One channel at a time over 3 by 3, then all of them together.
struct Layer {
    stride: usize,
    each: Vec<f32>,
    plus: Vec<f32>,
    mix: Linear,
}

struct Net {
    first: Linear,
    layers: Vec<Layer>,
    voices: Linear,
}

/// How many places a stride leaves, and what goes before the first.
fn fit(n: usize, stride: usize) -> (usize, usize) {
    let out = n.div_ceil(stride);
    (out, ((out - 1) * stride + 3).saturating_sub(n) / 2)
}

fn above_zero(v: &mut [f32]) {
    v.iter_mut().for_each(|x| *x = x.max(0.0));
}

impl Net {
    fn load(path: &Path) -> Result<Self> {
        let mut w = Weights::read(path)?;
        let layer = |(i, stride): (usize, &usize)| {
            Ok(Layer {
                stride: *stride,
                each: w.vec(&format!("{}.each", i + 2))?,
                plus: w.vec(&format!("{}.each.plus", i + 2))?,
                mix: w.across(&format!("{}.mix", i + 2))?,
            })
        };
        let layers = STRIDES
            .iter()
            .enumerate()
            .map(layer)
            .collect::<Result<_>>()?;
        Ok(Self {
            first: w.across("first")?,
            layers,
            voices: w.across("voices")?,
        })
    }

    /// Its print, and how likely a voice is.
    fn hear(&self, sound: &[f32]) -> (Vec<f32>, f32) {
        let (mut tall, mut wide) = (sound.len() / BANDS, BANDS);
        let ((t, up), (w, left)) = (fit(tall, 2), fit(wide, 2));
        let mut patches = vec![0f32; t * w * 9];
        for (i, p) in patches.iter_mut().enumerate() {
            let (y, x, j) = (i / 9 / w, i / 9 % w, i % 9);
            let (y, x) = (y * 2 + j / 3, x * 2 + j % 3);
            if (up..up + tall).contains(&y) && (left..left + wide).contains(&x) {
                *p = sound[(y - up) * wide + x - left];
            }
        }
        let mut x = self.first.run(&patches);
        above_zero(&mut x);
        (tall, wide) = (t, w);
        for l in &self.layers {
            let deep = l.plus.len();
            let ((t, up), (w, left)) = (fit(tall, l.stride), fit(wide, l.stride));
            let mut out = Vec::with_capacity(t * w * deep);
            for i in 0..t * w {
                let from = out.len();
                out.extend_from_slice(&l.plus);
                let to = &mut out[from..];
                for (j, by) in l.each.chunks(deep).enumerate() {
                    let (y, c) = (i / w * l.stride + j / 3, i % w * l.stride + j % 3);
                    if (up..up + tall).contains(&y) && (left..left + wide).contains(&c) {
                        let at = &x[((y - up) * wide + c - left) * deep..][..deep];
                        for ((o, a), b) in to.iter_mut().zip(at).zip(by) {
                            *o += a * b;
                        }
                    }
                }
            }
            above_zero(&mut out);
            x = l.mix.run(&out);
            above_zero(&mut x);
            (tall, wide) = (t, w);
        }
        let deep = x.len() / tall / wide;
        let mut print = vec![0f32; deep];
        for row in x.chunks(deep) {
            print.iter_mut().zip(row).for_each(|(p, x)| *p += x);
        }
        print.iter_mut().for_each(|p| *p /= (tall * wide) as f32);
        let most = self.voices.run(&print).into_iter().fold(f32::MIN, f32::max);
        let size = print.iter().map(|p| p * p).sum::<f32>().sqrt().max(1e-9);
        print.iter_mut().for_each(|p| *p /= size);
        (print, 1.0 / (1.0 + (-most).exp()))
    }
}

/// Sound at three times its rate, to how loud each band is every 10 ms.
struct Frames {
    lately: VecDeque<f32>,
    taps: Vec<f32>,
    nth: usize,
    slow: VecDeque<f32>,
    hann: Vec<f32>,
    bands: Vec<Vec<(usize, f32)>>,
}

impl Frames {
    fn new() -> Self {
        // Nothing over 7.6 kHz, so nothing folds back on itself.
        let tap = |i: i32| {
            let (x, keep) = (i as f32 - 47.5, 7600.0 / 24_000.0);
            let round = (PI * x * keep).sin() / (PI * x * keep);
            keep * round * (PI * x / 97.0).cos().powi(2)
        };
        let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
        let (lo, hi) = (mel(125.0), mel(7500.0));
        let edge = |i: usize| lo + (hi - lo) * i as f32 / (BANDS + 1) as f32;
        let band = |b: usize| {
            let (from, mid, to) = (edge(b), edge(b + 1), edge(b + 2));
            let part = |bin: usize| {
                let m = mel((bin * RATE) as f32 / SIZE as f32);
                (bin, ((m - from) / (mid - from)).min((to - m) / (to - mid)))
            };
            (1..=SIZE / 2).map(part).filter(|p| p.1 > 0.0).collect()
        };
        Self {
            lately: vec![0.0; 96].into(),
            taps: (0..96).map(tap).collect(),
            nth: 0,
            slow: VecDeque::new(),
            hann: (0..LONG)
                .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / LONG as f32).cos())
                .collect(),
            bands: (0..BANDS).map(band).collect(),
        }
    }

    fn feed(&mut self, x: f32) -> Option<[f32; BANDS]> {
        self.lately.pop_front();
        self.lately.push_back(x);
        self.nth = (self.nth + 1) % 3;
        if self.nth != 0 {
            return None;
        }
        let y = self.lately.iter().zip(&self.taps).map(|(x, t)| x * t);
        self.slow.push_back(y.sum());
        (self.slow.len() >= LONG).then(|| {
            let mut re: Vec<f32> = self
                .slow
                .iter()
                .zip(&self.hann)
                .map(|(x, h)| x * h)
                .collect();
            re.resize(SIZE, 0.0);
            self.slow.drain(..HOP);
            let mut im = vec![0.0; SIZE];
            fft(&mut re, &mut im);
            std::array::from_fn(|b| {
                let bins = self.bands[b].iter();
                bins.map(|(i, p)| p * re[*i].hypot(im[*i])).sum()
            })
        })
    }
}

/// The last second, how many frames there have been, and what to turn it up by.
#[derive(Default)]
struct Lately {
    frames: VecDeque<[f32; BANDS]>,
    gone: u64,
    gain: f32,
}

pub struct Ears {
    frames: Frames,
    power: f32,
    many: u32,
    lately: Arc<Mutex<Lately>>,
    heard: Receiver<Print>,
    looks: VecDeque<f32>,
    singing: bool,
}

impl Ears {
    /// None if the model isn't there, or the sound isn't at 48 kHz.
    pub fn start(path: &Path, rate: u32) -> Option<Self> {
        let net = Net::load(path).context("no trained ears");
        let net = match net {
            Ok(net) if rate as usize == RATE * 3 => net,
            Ok(_) => return None,
            Err(e) => {
                tracing::info!("sections by the notes only: {e:#}");
                return None;
            }
        };
        tracing::info!("the trained ears are listening for sections and voices");
        let lately = Arc::new(Mutex::new(Lately::default()));
        let (send, heard) = channel();
        let shared = lately.clone();
        let work = move || {
            let mut slow = false;
            while Arc::strong_count(&shared) > 1 {
                let began = Instant::now();
                let (sound, gone) = {
                    let l = shared.lock();
                    let log = |x: &f32| (x * l.gain + 1e-3).ln();
                    let sound: Vec<f32> = l.frames.iter().flatten().map(log).collect();
                    (sound, l.gone)
                };
                if sound.len() == FRAMES * BANDS {
                    let (like, voice) = net.hear(&sound);
                    let middle = gone as f64 - FRAMES as f64 / 2.0;
                    let at = middle * HOP as f64 / RATE as f64;
                    if send.send(Print { at, like, voice }).is_err() {
                        return;
                    }
                }
                let took = began.elapsed().as_secs_f64();
                if took > EVERY / 2.0 && !slow {
                    slow = true;
                    tracing::warn!("the trained ears are slow: {took:.2} s");
                }
                std::thread::sleep(Duration::from_secs_f64((EVERY - took).max(EVERY / 2.0)));
            }
        };
        let thread = std::thread::Builder::new().name("ears".into());
        thread.spawn(work).ok()?;
        Some(Self {
            frames: Frames::new(),
            power: 0.0,
            many: 0,
            lately,
            heard,
            looks: VecDeque::new(),
            singing: false,
        })
    }

    pub fn feed(&mut self, x: f32) {
        let Some(f) = self.frames.feed(x) else {
            return;
        };
        // How loud it has been these ten seconds or so.
        let now: f32 = self.frames.slow.iter().map(|x| x * x).sum::<f32>();
        self.many += 1;
        self.power +=
            (now / (LONG - HOP) as f32 - self.power) * (1.0 / self.many as f32).max(0.001);
        let mut l = self.lately.lock();
        l.gain = (LOUD / self.power.sqrt().max(1e-5)).clamp(0.3, 20.0);
        l.frames.push_back(f);
        l.gone += 1;
        if l.frames.len() > FRAMES {
            l.frames.pop_front();
        }
    }

    pub fn heard(&mut self) -> Vec<Print> {
        let new: Vec<Print> = self.heard.try_iter().collect();
        for p in &new {
            self.looks.push_back(p.voice.max(1e-4).ln());
            if self.looks.len() > LOOKS {
                self.looks.pop_front();
            }
            let usual = (self.looks.iter().sum::<f32>() / self.looks.len() as f32).exp();
            let needs = if self.singing { NO_VOICE } else { VOICE };
            self.singing = self.looks.len() == LOOKS && usual > needs;
        }
        new
    }

    /// Somebody's singing, or rapping, or talking.
    pub fn singing(&self) -> bool {
        self.singing
    }

    /// Another song.
    pub fn forget(&mut self) {
        self.lately.lock().frames.clear();
        self.looks.clear();
        self.many = 0;
        self.singing = false;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What it would have made of `audio`, at 8 kHz, every half second.
    pub fn listen(net: &Path, audio: &[f32]) -> Vec<Print> {
        let net = Net::load(net).unwrap();
        let mut f = Frames::new();
        let power = audio.iter().map(|x| x * x).sum::<f32>() / audio.len() as f32;
        let gain = LOUD / power.sqrt().max(1e-5);
        let between = audio
            .windows(2)
            .flat_map(|w| (0..6).map(move |i| (w[0] + (w[1] - w[0]) * i as f32 / 6.0) * gain));
        let frames: Vec<_> = between.filter_map(|x| f.feed(x)).collect();
        let looks = (FRAMES..frames.len()).step_by(50).map(|n| {
            let sound = frames[n - FRAMES..n].iter().flatten();
            let sound: Vec<f32> = sound.map(|x| (x + 1e-3).ln()).collect();
            let (like, voice) = net.hear(&sound);
            let at = (n as f64 - FRAMES as f64 / 2.0) / 100.0;
            Print { at, like, voice }
        });
        looks.collect()
    }

    #[test]
    fn strides_fit_as_they_were_trained() {
        assert_eq!(fit(96, 2), (48, 0));
        assert_eq!(fit(64, 1), (64, 1));
        assert_eq!(fit(3, 2), (2, 1));
    }

    /// `BIGLIGHT_EARS=ears.net BIGLIGHT_EARS_CHECK=check.bin`: a second of 48 kHz
    /// sound, then the print and voice the original makes of it.
    #[test]
    #[ignore = "needs the model and what the original made of something"]
    fn agrees_with_the_original() {
        let path = |k: &str| std::env::var(k).unwrap();
        let net = Net::load(Path::new(&path("BIGLIGHT_EARS"))).unwrap();
        let raw = std::fs::read(path("BIGLIGHT_EARS_CHECK")).unwrap();
        let v = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b));
        let v: Vec<f32> = v.collect();
        let (sound, real) = v.split_at(v.len() - 1025);
        let mut f = Frames::new();
        let frames: Vec<_> = sound.iter().filter_map(|x| f.feed(*x)).collect();
        let sound: Vec<f32> = frames[..FRAMES]
            .iter()
            .flatten()
            .map(|x| (x + 1e-3).ln())
            .collect();
        let began = Instant::now();
        let (print, voice) = net.hear(&sound);
        println!("one look in {} ms", began.elapsed().as_millis());
        let like: f32 = print.iter().zip(real).map(|(a, b)| a * b).sum();
        println!("alike {like}, voice {voice} and {}", real[1024]);
        assert!(like > 0.995 && (voice - real[1024]).abs() < 0.05);
    }
}
