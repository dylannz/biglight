//! The trained model kept busy in the background: sound in, and every second
//! or so where it thinks the beats and the 1s are.
//!
//! It's late (it takes most of a second on the box) and it's sometimes wrong
//! for a moment, so it doesn't call the beat itself: `BeatFinder::tell` and
//! `Form::tell` weigh up what it says.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::beat::Beat;
use crate::net::{Net, BANDS};

/// What the model was trained on: sound at this rate, and a frame every 20 ms.
const RATE: usize = 22_050;
const HOP: usize = 441;
const SIZE: usize = 1024;
const FRAMES: f64 = 50.0;
/// How much it hears at once, in frames.
const WINDOW: usize = 500;
/// Not worth asking it about less.
const LEAST: usize = 200;
/// Silence put either side, as it was when it was trained.
const EDGE: usize = 6;
/// How often to ask, in seconds.
const EVERY: f64 = 1.5;
/// It's unsure of the very end, not knowing what comes next: seconds to leave
/// for the beat, and for the 1.
const END: f64 = 0.2;
const END_ONES: f64 = 1.0;
/// Seconds the beat is worked out from.
const LATELY: f64 = 6.0;

/// What the model made of the last few seconds.
#[derive(Debug, Clone)]
pub struct Heard {
    /// How far it had heard, in seconds of audio.
    pub until: f64,
    pub beat: Beat,
    /// 0 to 1: how many of its beats were where that says, and none missing.
    pub sure: f64,
    /// When each beat was, and how likely it's a 1, for ones not told before.
    pub ones: Vec<(f64, f32)>,
}

/// Sound to the frames the model wants.
struct Frames {
    /// Samples lately, and how many had gone by before the first.
    sound: VecDeque<f32>,
    before: i64,
    /// In and out rates over what they share, and what to weigh sound by for
    /// each place an output sample can fall.
    rates: (i64, i64),
    taps: Vec<Vec<f32>>,
    made: i64,
    /// The same sound at the model's rate.
    slow: VecDeque<f32>,
    hann: Vec<f32>,
    /// For each band, the first bin and how much of each.
    bands: Vec<(usize, Vec<f32>)>,
}

impl Frames {
    fn new(rate: usize) -> Self {
        let gcd = |mut a: usize, mut b: usize| {
            while b > 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let by = gcd(rate, RATE);
        let (into, out) = (rate / by, RATE / by);
        // Enough either side for 16 waves of the highest note kept.
        let keep = (RATE as f32 / rate as f32).min(1.0) * 0.96;
        let half = (16.0 / keep) as i64;
        let taps = (0..out).map(|i| {
            let off = (i * into % out) as f32 / out as f32;
            let tap = |j: i64| {
                let x = j as f32 - off;
                let round = if x == 0.0 {
                    1.0
                } else {
                    (PI * x * keep).sin() / (PI * x * keep)
                };
                let fade = (PI * x / (half + 1) as f32 / 2.0).cos().powi(2);
                keep * round * fade
            };
            (1 - half..=half).map(tap).collect()
        });
        let mel = |f: f32| {
            if f < 1000.0 {
                f * 3.0 / 200.0
            } else {
                15.0 + (f / 1000.0).ln() * 27.0 / 6.4f32.ln()
            }
        };
        let (lo, hi) = (mel(30.0), mel(11_000.0));
        let edge = |i: usize| {
            let m = lo + (hi - lo) * i as f32 / (BANDS + 1) as f32;
            if m < 15.0 {
                m * 200.0 / 3.0
            } else {
                1000.0 * ((m - 15.0) * 6.4f32.ln() / 27.0).exp()
            }
        };
        let bands = (0..BANDS).map(|b| {
            let (from, mid, to) = (edge(b), edge(b + 1), edge(b + 2));
            let part = |bin: usize| {
                let f = bin as f32 * RATE as f32 / SIZE as f32;
                ((f - from) / (mid - from))
                    .min((to - f) / (to - mid))
                    .max(0.0)
            };
            let first = (0..=SIZE / 2).find(|b| part(*b) > 0.0).unwrap_or(0);
            (
                first,
                (first..=SIZE / 2)
                    .map(part)
                    .take_while(|p| *p > 0.0)
                    .collect(),
            )
        });
        let hann = (0..SIZE).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / SIZE as f32).cos());
        Self {
            sound: vec![0.0; half as usize].into(),
            before: -half,
            rates: (into as i64, out as i64),
            taps: taps.collect(),
            made: 0,
            // A frame has its time in its middle, so the first starts before.
            slow: vec![0.0; SIZE / 2].into(),
            hann: hann.collect(),
            bands: bands.collect(),
        }
    }

    fn feed(&mut self, x: f32) -> Option<[f32; BANDS]> {
        self.sound.push_back(x);
        let (into, out) = self.rates;
        let half = self.taps[0].len() as i64 / 2;
        loop {
            let at = self.made * into / out;
            if at + half >= self.before + self.sound.len() as i64 {
                break;
            }
            let from = (at + 1 - half - self.before) as usize;
            let taps = &self.taps[(self.made % out) as usize];
            let y = self.sound.range(from..from + taps.len()).zip(taps);
            self.slow.push_back(y.map(|(x, t)| x * t).sum());
            self.made += 1;
            self.sound.drain(..from);
            self.before += from as i64;
        }
        (self.slow.len() >= SIZE).then(|| {
            let mut re: Vec<f32> = self
                .slow
                .iter()
                .zip(&self.hann)
                .map(|(x, h)| x * h)
                .collect();
            self.slow.drain(..HOP);
            let mut im = vec![0.0; SIZE];
            fft(&mut re, &mut im);
            let by = (SIZE as f32).sqrt().recip();
            std::array::from_fn(|b| {
                let (first, parts) = &self.bands[b];
                let sum: f32 = parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| p * re[first + i].hypot(im[first + i]))
                    .sum();
                (1000.0 * sum * by).ln_1p()
            })
        })
    }
}

/// In place, for a power of two.
pub(crate) fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (s, c) = (-PI * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
}

/// Where the beats are, from how likely each frame is one. `first` is when the
/// first frame was; 1s before `told` have been told already.
fn read(out: &[[f32; 2]], first: f64, told: f64) -> Option<Heard> {
    let until = first + out.len() as f64 / FRAMES;
    let from = out.len().saturating_sub((LATELY * FRAMES) as usize);
    let to = out.len().checked_sub((END * FRAMES) as usize)?;
    let mut peaks: Vec<f64> = vec![];
    for i in from.max(1)..to {
        let v = out[i][0];
        let near = &out[i.saturating_sub(3)..(i + 4).min(out.len())];
        if v <= 0.0 || near.iter().any(|o| o[0] > v) {
            continue;
        }
        // Between frames, by how its neighbours lean.
        let (a, b) = (out[i - 1][0], out[i + 1][0]);
        let lean = ((a - b) / (2.0 * (a - 2.0 * v + b)).min(-1e-3)).clamp(-0.5, 0.5);
        let at = first + (i as f64 + lean as f64) / FRAMES;
        if peaks.last().is_none_or(|p| at - p > 0.05) {
            peaks.push(at);
        }
    }
    if peaks.len() < 5 {
        return None;
    }
    let mut gaps: Vec<f64> = peaks.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let usual = gaps[gaps.len() / 2];
    let end = until - END;
    let turn = |gap: f64| {
        let sum = peaks.iter().fold((0.0, 0.0), |(x, y), p| {
            let (s, c) = (std::f64::consts::TAU * (p - end) / gap).sin_cos();
            (x + c, y + s)
        });
        (
            sum.0.hypot(sum.1),
            sum.1.atan2(sum.0) / std::f64::consts::TAU,
        )
    };
    let (gap, (_, phase)) = (-50..=50)
        .map(|i| usual * (1.0 + i as f64 * 0.002))
        .map(|gap| (gap, turn(gap)))
        .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
    // Then the straight line through the ones that fit.
    let on: Vec<(f64, f64)> = peaks
        .iter()
        .map(|p| (p - end, (p - end) / gap - phase))
        .filter(|(_, b)| (b - b.round()).abs() < 0.15)
        .map(|(t, b)| (t, b.round()))
        .collect();
    let n = on.len() as f64;
    let (mt, mb) = on
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
    let (tb, bb) = on.iter().fold((0.0, 0.0), |s, p| {
        (s.0 + (p.0 - mt) * (p.1 - mb), s.1 + (p.1 - mb).powi(2))
    });
    if n < 4.0 || tb <= 0.0 {
        return None;
    }
    let speed = bb / tb;
    let beat = Beat {
        at: end,
        beats: mb - mt * speed,
        bpm: speed * 60.0,
    };
    let there = ((end - peaks[0]) * speed).floor() + 1.0;
    let sure = n / peaks.len() as f64 * (n / there).min(1.0);
    let ones = |b: i64| {
        let at = end + (b as f64 - beat.beats) / speed;
        let i = ((at - first) * FRAMES).round();
        if at <= told || at < first || at > until - END_ONES {
            return None;
        }
        let near = &out[(i as usize).saturating_sub(2)..(i as usize + 3).min(out.len())];
        let most = near.iter().map(|o| o[1]).fold(f32::MIN, f32::max);
        Some((at, 1.0 / (1.0 + (-most).exp())))
    };
    let earliest = (beat.beats - LATELY * speed).ceil() as i64;
    Some(Heard {
        until,
        beat,
        sure,
        ones: (earliest..=beat.beats as i64).filter_map(ones).collect(),
    })
}

/// Frames lately, and how many there have been.
type Lately = Mutex<(VecDeque<[f32; BANDS]>, u64)>;

pub struct Trained {
    frames: Frames,
    lately: Arc<Lately>,
    heard: Receiver<Heard>,
}

impl Trained {
    /// None if the model isn't there: the kicks will do.
    pub fn start(path: &Path, rate: u32) -> Option<Self> {
        let net = match Net::load(path) {
            Ok(net) => net,
            Err(e) => {
                tracing::info!("no trained model, so only kicks for the beat: {e:#}");
                return None;
            }
        };
        tracing::info!("the trained model is listening for the beat");
        let lately = Arc::new(Lately::default());
        let (send, heard) = channel();
        let shared = lately.clone();
        let work = move || {
            let (mut told, mut slow) = (0.0, false);
            // Until whoever's listening has gone.
            while Arc::strong_count(&shared) > 1 {
                let began = Instant::now();
                let (sound, gone) = {
                    let l = shared.lock();
                    (l.0.iter().copied().collect::<Vec<_>>(), l.1)
                };
                if sound.len() >= LEAST {
                    let first = (gone - sound.len() as u64) as f64 / FRAMES;
                    if let Some(h) = read(&ask(&net, &sound), first, told) {
                        told = h.ones.last().map_or(told, |o| o.0 + 0.1);
                        if send.send(h).is_err() {
                            return;
                        }
                    }
                    let took = began.elapsed().as_secs_f64();
                    if took > EVERY && !slow {
                        slow = true;
                        tracing::warn!("the trained model is slow: {took:.1} s");
                    }
                }
                // Never more than about half of one core.
                let rest = EVERY - began.elapsed().as_secs_f64();
                std::thread::sleep(Duration::from_secs_f64(rest.max(EVERY / 2.0)));
            }
        };
        let thread = std::thread::Builder::new().name("model".into());
        thread.spawn(work).ok()?;
        Some(Self {
            frames: Frames::new(rate as usize),
            lately,
            heard,
        })
    }

    pub fn feed(&mut self, x: f32) {
        if let Some(f) = self.frames.feed(x) {
            let mut l = self.lately.lock();
            l.0.push_back(f);
            l.1 += 1;
            if l.0.len() > WINDOW {
                l.0.pop_front();
            }
        }
    }

    pub fn heard(&self) -> Option<Heard> {
        self.heard.try_iter().last()
    }

    /// Start afresh: it was another song.
    pub fn forget(&self) {
        self.lately.lock().0.clear();
    }
}

fn ask(net: &Net, sound: &[[f32; BANDS]]) -> Vec<[f32; 2]> {
    let quiet = [[0.0; BANDS]; EDGE];
    let all = [&quiet[..], sound, &quiet].concat();
    let out = net.hear(&all);
    out[EDGE..out.len() - EDGE].to_vec()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// As if it had been listening live to `audio`: what it would have said,
    /// and when. Kept in `cache`, as it takes a while.
    pub fn listen(net: &Path, audio: &[f32], rate: u32, cache: &Path) -> Vec<(f64, Heard)> {
        let mut frames = Frames::new(rate as usize);
        let all: Vec<_> = audio.iter().filter_map(|x| frames.feed(*x)).collect();
        let ends = (LEAST..all.len()).step_by((EVERY * FRAMES) as usize);
        let mut raw = std::fs::read(cache).unwrap_or_default();
        if raw.is_empty() {
            let net = Net::load(net).unwrap();
            for end in ends.clone() {
                let out = ask(&net, &all[end.saturating_sub(WINDOW)..end]);
                raw.extend(out.iter().flatten().flat_map(|x| x.to_le_bytes()));
            }
            std::fs::write(cache, &raw).unwrap();
        }
        let out: Vec<f32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let mut out = out.as_chunks::<2>().0;
        let (mut told, mut heard) = (0.0, vec![]);
        for end in ends {
            let (this, rest) = out.split_at(end.min(WINDOW));
            out = rest;
            let first = end.saturating_sub(WINDOW) as f64 / FRAMES;
            if let Some(h) = read(this, first, told) {
                told = h.ones.last().map_or(told, |o| o.0 + 0.1);
                heard.push((end as f64 / FRAMES + 0.8, h));
            }
        }
        heard
    }

    #[test]
    fn frames_have_the_right_pitch_at_the_right_time() {
        for rate in [8000, 48_000] {
            let mut f = Frames::new(rate);
            // A 1 kHz note from 1 s in.
            let sound = (0..rate * 2).map(|i| {
                let t = i as f32 / rate as f32;
                if t < 1.0 {
                    0.0
                } else {
                    0.5 * (2.0 * PI * 1000.0 * t).sin()
                }
            });
            let all: Vec<_> = sound.filter_map(|x| f.feed(x)).collect();
            assert!((96..=99).contains(&all.len()), "{}", all.len());
            assert!(all[47].iter().all(|x| *x < 0.1), "{rate}");
            let loud =
                |f: &[f32; BANDS]| (0..BANDS).max_by(|a, b| f[*a].total_cmp(&f[*b])).unwrap();
            assert_eq!(loud(&all[60]), loud(&all[80]));
            // Halfway in it's half there.
            let (a, b) = (
                all[50][loud(&all[60])].exp_m1(),
                all[60][loud(&all[60])].exp_m1(),
            );
            assert!((0.4..0.6).contains(&(a / b)), "{rate} {a} {b}");
        }
    }

    #[test]
    fn reads_the_beat_and_the_ones() {
        let out: Vec<[f32; 2]> = (0..500)
            .map(|i| {
                // 128 bpm, the first beat 0.1 s in, a 1 every four.
                let b = (100.0 + i as f64 / FRAMES - 100.1) * 128.0 / 60.0;
                let off = (b - b.round()).abs() * 60.0 / 128.0 * FRAMES;
                let one = b.round().rem_euclid(4.0) == 0.0 && off < 1.5;
                [4.0 - 4.0 * off as f32, if one { 3.0 } else { -5.0 }]
            })
            .collect();
        let h = read(&out, 100.0, 0.0).unwrap();
        assert!((h.beat.bpm - 128.0).abs() < 0.3, "{h:?}");
        let b = h.beat.beats_at(100.1);
        assert!((b - b.round()).abs() < 0.05, "{h:?}");
        assert!(h.sure > 0.95, "{h:?}");
        for (at, one) in &h.ones {
            let b = ((at - 100.1) * 128.0 / 60.0).round() as i64;
            assert_eq!(*one > 0.5, b % 4 == 0, "{at} {one}");
        }
        assert!(h.ones.len() > 8);
        // Nothing there, nothing said.
        assert!(read(&vec![[-3.0, -6.0]; 500], 0.0, 0.0).is_none());
    }

    /// Plays a song through as if live, with the model and without, and writes
    /// down each beat: when, whether it's a 1, and whether the model led.
    /// `BIGLIGHT_NET=beat.net BIGLIGHT_SONG=song.wav` (8 kHz, one channel).
    #[test]
    #[ignore = "needs the model and a song"]
    fn replays_a_song() {
        use crate::beat::{BeatFinder, KickFinder};
        let path = |k: &str| std::path::PathBuf::from(std::env::var(k).unwrap());
        let song = path("BIGLIGHT_SONG");
        let raw = std::fs::read(&song).unwrap();
        let audio: Vec<f32> = raw[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0)
            .collect();
        let said = listen(
            &path("BIGLIGHT_NET"),
            &audio,
            8000,
            &song.with_extension("heard"),
        );
        // `BIGLIGHT_EARS` too, to see what Auto makes of it all.
        let ears = std::env::var("BIGLIGHT_EARS");
        let prints = ears.map(|p| crate::ears::tests::listen(Path::new(&p), &audio));
        let prints = prints.unwrap_or_default();
        for with in [false, true] {
            let mut auto = crate::auto::Auto::start(9);
            let (mut kicks, mut sound, mut nth) = (0, 0f32, 0u32);
            let mut why = String::new();
            let mut prints = prints.iter().filter(|_| with).peekable();
            let mut said = said.iter().filter(|_| with).peekable();
            let (mut ear, mut finder) = (KickFinder::new(8000), BeatFinder::new());
            let mut form = crate::form::Form::new();
            let (mut was, mut out) = (0, String::new());
            for x in &audio {
                let now = ear.secs();
                form.feed(*x, now, finder.beat());
                let kick = ear.feed(*x, *x);
                if let Some(o) = ear.onset() {
                    finder.hear(o);
                }
                if let Some(k) = kick {
                    kicks += 1;
                    finder.kick(k);
                    form.kick(k.at);
                }
                while let Some((_, h)) = said.next_if(|s| s.0 <= now) {
                    finder.tell(h.beat, h.sure, now);
                    form.tell(&h.ones);
                }
                while let Some(p) = prints.next_if(|p| p.at + 0.7 <= now) {
                    form.print(p.at, p.like.clone());
                }
                sound += (x * x - sound) * 0.001;
                nth += 1;
                if nth.is_multiple_of(200) {
                    let heard = crate::listen::Ear {
                        on: true,
                        sound: sound.sqrt(),
                        level: ear.level(),
                        kicks,
                        bpm: finder.beat().map(|b| b.bpm),
                        quiet: finder.last_kick().map(|k| now - k),
                        feel: form.feel(),
                        part: form.part(),
                        turn: form.turn(),
                        place: form.place(),
                        beat: finder.beat(),
                        ..Default::default()
                    };
                    let beats = heard.beat.map(|b| b.beats_at(now));
                    let secs = now as f32;
                    if auto.listen(&heard, beats, secs, 0.025).is_some() {
                        let t = auto.thinking(&heard, secs);
                        let what = t.why.first().map_or("", |w| w.1.as_str());
                        why += &format!("{secs:.1} {:?} {what}\n", t.mood);
                    }
                    if nth.is_multiple_of(8000 * 60) || nth as usize + 200 > audio.len() {
                        why += &format!("{secs:.0} song {:?}\n", heard.part.map(|p| p.song));
                    }
                }
                let Some(b) = finder.beat() else { continue };
                let n = b.beats_at(now).floor() as i64;
                if n != was {
                    was = n;
                    let one = form
                        .place()
                        .is_some_and(|p| (n - p.top).rem_euclid(p.per as i64) == 0);
                    let led = finder.led(now);
                    out += &format!("{now:.3} {} {} {:.1}\n", one as u8, led as u8, b.bpm);
                }
            }
            let to = if with { "with" } else { "without" };
            std::fs::write(song.with_extension(to), out).unwrap();
            std::fs::write(song.with_extension(format!("{to}.why")), why).unwrap();
        }
    }
}
