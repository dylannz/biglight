//! Where the music is: which beat is the 1, where sections start, and what
//! it feels like. Worked out from the sound beat by beat, once there's a beat.
//!
//! The 1 is where bass notes and chords tend to change, where the low end
//! lands hardest or comes back after a gap, and a beat before the snare.
//! Sections are where the sound as a whole shifts, and dance music shifts
//! every 8, 16 or 32 bars, so each shift is a vote for where those start.
//! A bar is four beats unless beats 3, 5, 6 or 7 apart are clearly more alike.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use crate::beat::Beat;

/// Samples a second this wants: enough for chords and most of a snare.
pub const RATE: u32 = 8000;
/// Every 5 ms.
const STEP: u32 = RATE / 200;
/// Notes from the bass's low E up five octaves.
const NOTES: usize = 60;
const LOWEST: f32 = 41.2;
/// Notes under this many count as the bass.
const BASS: usize = 20;
/// Bars compared either side of where a section might start.
const SIDE: usize = 4;
/// The longest section it looks for, in bars.
const FORM: usize = 32;
/// How many beats a bar could have.
const METERS: [usize; 5] = [3, 4, 5, 6, 7];
/// How much more alike beats must be to change the count, and for how long.
const MORE_ALIKE: f32 = 0.15;
const ALIKE_FOR: u32 = 16;

/// One note's worth of listening.
#[derive(Clone)]
struct Note {
    turn: [f32; 2],
    now: [f32; 2],
    gain: f32,
}

/// What a beat sounded like.
#[derive(Debug, Clone, Default)]
struct Heard {
    n: i64,
    bass: [f32; 12],
    chord: [f32; 12],
    /// Low, middle and high, in dB.
    loud: [f32; 3],
    /// How hard each lands right on the beat.
    hit: [f32; 3],
    /// How much goes on through it.
    busy: f32,
    /// How far the chord and the bass moved from the beat before.
    moved: [f32; 2],
}

#[derive(Debug, Clone, Default)]
struct Adding {
    notes: Vec<f32>,
    steps: u32,
    tuned: u32,
    power: [f32; 3],
    hit: [f32; 3],
    busy: f32,
}

/// What the music is like now.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize)]
pub struct Feel {
    /// Against how this song usually is, in dB: below 0 is a lull.
    pub loud: f32,
    /// How much is going on, against usual: 1 is as ever.
    pub busy: f32,
    /// -1 minor to 1 major.
    pub major: f32,
}

/// Where the sections fall. `sure` is how clear 8, 16 and 32 bars are, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    /// The beat (as the beat finder counts them) a 32 bar section began on.
    pub top: i64,
    /// Beats in a bar.
    pub per: u32,
    pub bar_sure: f32,
    pub sure: [f32; 3],
}

pub struct Form {
    notes: Vec<Note>,
    low: [f32; 2],
    high: f32,
    env: [f32; 3],
    before: [VecDeque<f32>; 3],
    n: u32,
    adding: Adding,
    at: Option<i64>,
    beats: VecDeque<Heard>,
    /// Beats in a bar, and how long another count has looked better.
    per: usize,
    other: (usize, u32),
    /// Votes for each beat of the bar being the 1.
    ones: Vec<f32>,
    one: usize,
    /// How much the sound shifted at each beat of 32 bars.
    shifts: Vec<f32>,
    usual_shift: f32,
    compared: u32,
    /// The last few beats' shifts.
    turning: VecDeque<(i64, f32)>,
    usual: Option<[f32; 5]>,
    bpm: f64,
    feel: Feel,
    place: Option<Place>,
}

fn apart(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    let size = |v: &[f32; 12]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    1.0 - dot / (size(a) * size(b)).max(1e-9)
}

fn mean12<'a>(of: impl Iterator<Item = &'a [f32; 12]>) -> [f32; 12] {
    let mut out = [0.0; 12];
    for v in of {
        for (o, x) in out.iter_mut().zip(v) {
            *o += x;
        }
    }
    out
}

impl Form {
    pub fn new() -> Self {
        let notes = (0..NOTES)
            .map(|i| {
                let hz = LOWEST * 2f32.powf(i as f32 / 12.0);
                // Long enough to tell it from its neighbour, within reason.
                let secs = (10.0 / hz).clamp(0.03, 0.14);
                let fall = (-1.0 / (secs * RATE as f32)).exp();
                let w = TAU * hz / RATE as f32;
                Note {
                    turn: [fall * w.cos(), fall * w.sin()],
                    now: [0.0; 2],
                    gain: 1.0 - fall,
                }
            })
            .collect();
        Self {
            notes,
            low: [0.0; 2],
            high: 0.0,
            env: [0.0; 3],
            before: Default::default(),
            n: 0,
            adding: Adding::default(),
            at: None,
            beats: VecDeque::new(),
            per: 4,
            other: (4, 0),
            ones: vec![0.0; 4],
            one: 0,
            shifts: vec![0.0; FORM * 4],
            usual_shift: 0.0,
            compared: 0,
            turning: VecDeque::new(),
            usual: None,
            bpm: 0.0,
            feel: Feel::default(),
            place: None,
        }
    }

    pub fn feel(&self) -> Feel {
        self.feel
    }

    pub fn place(&self) -> Option<Place> {
        self.place
    }

    /// A different song: start again.
    pub fn forget(&mut self) {
        let notes = std::mem::take(&mut self.notes);
        *self = Self {
            notes,
            ..Self::new()
        };
    }

    /// One sample, `now` seconds in.
    pub fn feed(&mut self, x: f32, now: f64, beat: Option<Beat>) {
        for n in &mut self.notes {
            let [re, im] = n.now;
            let [c, s] = n.turn;
            n.now = [re * c - im * s + x * n.gain, re * s + im * c];
        }
        // Under 150 Hz, over 1500, and between.
        self.low[0] += (x - self.low[0]) * 0.111;
        self.low[1] += (self.low[0] - self.low[1]) * 0.111;
        self.high += (x - self.high) * 0.69;
        let hi = x - self.high;
        let parts = [self.low[1], self.high - self.low[1], hi];
        for (e, p) in self.env.iter_mut().zip(parts) {
            *e = p.abs().max(*e * 0.9958);
        }
        for (sum, p) in self.adding.power.iter_mut().zip(parts) {
            *sum += p * p;
        }
        self.n += 1;
        if !self.n.is_multiple_of(STEP) {
            return;
        }
        let Some(beat) = beat else {
            return;
        };
        if self.bpm > 0.0 && (beat.bpm / self.bpm - 1.0).abs() > 0.04 {
            self.forget();
        }
        self.bpm = beat.bpm;

        // A beat starts a little before it lands, so an early hit is its own.
        let pos = beat.beats_at(now) + 0.12;
        let n = pos.floor() as i64;
        match self.at {
            Some(at) if n > at => {
                let whole = n == at + 1;
                self.finish(at, whole);
                self.at = Some(n);
            }
            None => {
                self.adding = Adding::default();
                self.at = Some(n);
            }
            _ => {}
        }
        let through = (pos - pos.floor()) as f32;
        let a = &mut self.adding;
        if a.notes.is_empty() {
            a.notes = vec![0.0; NOTES];
        }
        a.steps += 1;
        for (i, e) in self.env.iter().enumerate() {
            let db = 20.0 * e.max(1e-5).log10();
            let was = &mut self.before[i];
            let rise = db - was.iter().copied().fold(db, f32::min);
            was.push_back(db);
            if was.len() > 4 {
                was.pop_front();
            }
            if rise > 3.0 {
                a.busy += rise / 20.0;
                if through < 0.3 {
                    a.hit[i] = a.hit[i].max(rise.min(24.0));
                }
            }
        }
        // The chord rings on after the drums have hit.
        if through > 0.35 {
            a.tuned += 1;
            for (sum, n) in a.notes.iter_mut().zip(&self.notes) {
                *sum += n.now[0].hypot(n.now[1]);
            }
        }
    }

    fn finish(&mut self, n: i64, whole: bool) {
        let a = std::mem::take(&mut self.adding);
        if !whole || a.steps < 10 || a.tuned == 0 {
            return;
        }
        let mut heard = Heard {
            n,
            hit: a.hit,
            busy: a.busy,
            ..Heard::default()
        };
        let samples = (a.steps * STEP) as f32;
        for (l, p) in heard.loud.iter_mut().zip(a.power) {
            *l = 10.0 * (p / samples).max(1e-9).log10();
        }
        // Only what stands out from the notes either side is a note.
        for i in 1..NOTES - 1 {
            let near = (a.notes[i - 1] + a.notes[i + 1]) / 2.0;
            let v = (a.notes[i] - near * 0.8).max(0.0) / a.tuned as f32;
            let name = (i + 4) % 12; // so 0 is C
            if i < BASS {
                heard.bass[name] += v;
            } else {
                heard.chord[name] += v.sqrt();
            }
        }
        if self.beats.back().is_some_and(|b| b.n + 1 != n) {
            self.beats.clear();
            self.turning.clear();
        }
        if let Some(b) = self.beats.back() {
            heard.moved = [apart(&heard.chord, &b.chord), apart(&heard.bass, &b.bass)];
        }
        self.beats.push_back(heard);
        if self.beats.len() > 96 {
            self.beats.pop_front();
        }
        self.vote(self.beats.len());
        self.count();
        self.shift();
        self.settle();
        self.mood();
    }

    /// How alike beats this far apart are, from -1 to 1, going by when things
    /// hit and change.
    fn alike(&self, lag: usize) -> f32 {
        let len = self.beats.len();
        if len <= lag {
            return 0.0;
        }
        let of = |h: &Heard| {
            [
                h.moved[0], h.moved[1], h.hit[0], h.hit[1], h.hit[2], h.loud[0], h.loud[1],
                h.loud[2], h.busy,
            ]
        };
        let (mut total, mut used) = (0.0, 0.0);
        for i in 0..9 {
            let v: Vec<f32> = self.beats.iter().map(|h| of(h)[i]).collect();
            let mean = v.iter().sum::<f32>() / len as f32;
            let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / len as f32;
            // Steady all through says nothing either way.
            if var < 1e-6 {
                continue;
            }
            let both: f32 = (lag..len)
                .map(|k| (v[k] - mean) * (v[k - lag] - mean))
                .sum();
            total += both / (len - lag) as f32 / var;
            used += 1.0;
        }
        total / f32::max(used, 1.0)
    }

    /// How well each count of beats to a bar fits.
    fn fits(&self) -> [f32; 5] {
        METERS.map(|m| (self.alike(m) + self.alike(2 * m)) / 2.0)
    }

    /// Settle on how many beats a bar has.
    fn count(&mut self) {
        if self.beats.len() < 40 {
            return;
        }
        let fits = self.fits();
        let of = |m: usize| fits[m - METERS[0]];
        let mut best = self.per;
        for m in METERS {
            if of(m) > of(best) + if best == self.per { MORE_ALIKE } else { 0.0 } {
                best = m;
            }
        }
        // Bars of 3 are alike 6 apart too, but in a bar of 6 the halves differ.
        let halves = self.alike(3) - (self.alike(2) + self.alike(4) + self.alike(5)) / 3.0;
        if best == 6 && halves > 0.1 {
            best = 3;
        }
        if best == self.per {
            self.other.1 = 0;
            return;
        }
        self.other = (
            best,
            if self.other.0 == best {
                self.other.1 + 1
            } else {
                1
            },
        );
        if self.other.1 < ALIKE_FOR {
            return;
        }
        self.per = best;
        self.other.1 = 0;
        self.one = 0;
        self.ones = vec![0.0; best];
        self.shifts = vec![0.0; FORM * best];
        self.place = None;
        for upto in 1..=self.beats.len() {
            self.vote(upto);
        }
    }

    /// Evidence for which is the 1, from the last of the first `len` beats.
    fn vote(&mut self, len: usize) {
        if len < 8 {
            return;
        }
        let b = &self.beats;
        // A note through a gap is a guess.
        let quiet = |i: usize| {
            let usual = b.range(len.saturating_sub(16)..len).map(|h| h.loud[0]);
            b[i].loud[0] < usual.sum::<f32>() / len.min(16) as f32 - 4.0
        };
        let changed = |i: usize| {
            [
                b[i].moved[0],
                b[i].moved[1],
                b[i].hit[0],
                b[i].hit[2].max(b[i].hit[1]),
            ]
        };
        let now = changed(len - 1);
        let mut usual = [0.0f32; 4];
        let from = len.saturating_sub(16).max(1);
        for i in from..len {
            for (u, c) in usual.iter_mut().zip(changed(i)) {
                *u += c / (len - from) as f32;
            }
        }
        let over = |i: usize| (now[i] / usual[i].max(1e-3) - 1.0).clamp(-1.0, 2.0);
        let n = b[len - 1].n;
        let per = self.per;
        let p = n.rem_euclid(per as i64) as usize;
        let form = self.shifts.len() as i64;
        let gap = quiet(len - 1) || quiet(len - 2);
        // The low end back after a gap: a fill leads into a 1.
        let back = if quiet(len - 2) && !quiet(len - 1) {
            ((b[len - 1].loud[0] - b[len - 2].loud[0]) / 5.0).clamp(0.0, 2.0)
        } else {
            0.0
        };
        for o in &mut self.ones {
            *o *= 0.985;
        }
        for s in &mut self.shifts {
            *s *= 0.9975;
        }
        let notes = if gap { 0.0 } else { over(0) + over(1) };
        self.ones[p] += notes + 0.4 * over(2) + 2.0 * back;
        self.shifts[n.rem_euclid(form) as usize] += back;
        // A snare on 2 and 4.
        if per == 4 {
            let snare = 0.4 * over(3);
            self.ones[(p + 3) % 4] += snare;
            self.ones[(p + 1) % 4] += snare;
        }
    }

    /// How different the four bars either side of a beat are: chords often go
    /// round in four, so fewer would differ anywhere.
    fn shift(&mut self) {
        let len = self.beats.len();
        let near = SIDE * self.per;
        if len < 2 * near {
            return;
        }
        let mid = len - near;
        let side = |r: std::ops::Range<usize>| {
            let k = r.len() as f32;
            let mut v = [0.0; 7];
            for h in self.beats.range(r) {
                for i in 0..3 {
                    v[i] += h.loud[i] / k / 6.0;
                    v[3 + i] += h.hit[i] / k / 8.0;
                }
                v[6] += h.busy / k;
            }
            v
        };
        let (was, now) = (side(mid - near..mid), side(mid..len));
        let sound: f32 = was.iter().zip(&now).map(|(a, b)| (a - b).powi(2)).sum();
        let chord = apart(
            &mean12(self.beats.range(mid - near..mid).map(|h| &h.chord)),
            &mean12(self.beats.range(mid..len).map(|h| &h.chord)),
        );
        let much = sound.sqrt() + chord * 2.0;
        self.compared += 1;
        self.usual_shift += (much - self.usual_shift) * (1.0 / self.compared as f32).max(0.03);
        // It rises and falls around the beat it turned on: only the top counts.
        self.turning.push_back((self.beats[mid].n, much));
        if self.turning.len() > 7 {
            self.turning.pop_front();
        }
        let Some(&(n, much)) = self.turning.get(3) else {
            return;
        };
        if self.compared < 12 || self.turning.iter().any(|t| t.1 > much) {
            return;
        }
        let stands_out = (much / self.usual_shift.max(1e-3) - 1.2).max(0.0);
        let form = self.shifts.len() as i64;
        self.shifts[n.rem_euclid(form) as usize] += stands_out.min(4.0);
        // Sections start on a 1.
        self.ones[n.rem_euclid(self.per as i64) as usize] += 1.5 * stands_out.min(3.0);
    }

    /// Settle on the 1, then on which bars sections start.
    fn settle(&mut self) {
        let per = self.per;
        let form = FORM * per;
        let best = (0..per)
            .max_by(|a, b| self.ones[*a].total_cmp(&self.ones[*b]))
            .unwrap_or(0);
        if self.ones[best] > self.ones[self.one] + 2.0 + 0.15 * self.ones[self.one].abs() {
            self.one = best;
        }
        let next = (0..per)
            .filter(|i| *i != self.one)
            .map(|i| self.ones[i])
            .fold(f32::MIN, f32::max);
        let spread = self.ones.iter().map(|v| v.abs()).sum::<f32>() + 4.0;
        let bar_sure = ((self.ones[self.one] - next) / spread).clamp(0.0, 1.0);

        // Halve what's left each time: of 2 bars, then 4, up to 32.
        let sum = |from: usize, every: usize| -> f32 {
            (from..form).step_by(every).map(|i| self.shifts[i]).sum()
        };
        let was = self.place.map(|p| p.top.rem_euclid(form as i64) as usize);
        let mut at = self.one;
        let mut every = per;
        let mut sure = [0.0; 3];
        let mut so_far = 1.0f32;
        while every < form {
            let (a, b) = (sum(at, every * 2), sum(at + every, every * 2));
            let (ra, rb) = (a, b);
            // Stay put unless the other is clearly better.
            let mine = was.is_none_or(|w| w % (every * 2) == at);
            let (a, b) = if mine {
                (a * 1.3 + 1.0, b)
            } else {
                (a, b * 1.3 + 1.0)
            };
            if b > a {
                at += every;
            }
            so_far = so_far.min((ra - rb).abs() / (ra + rb + 1.5));
            every *= 2;
            if every >= 8 * per {
                sure[(every / per / 8).ilog2() as usize] = so_far;
            }
        }
        let n = self.beats.back().map_or(0, |b| b.n);
        let into = (n - at as i64).rem_euclid(form as i64);
        self.place = Some(Place {
            top: n - into,
            per: per as u32,
            bar_sure,
            sure,
        });
    }

    /// Two beats against how the song has been.
    fn mood(&mut self) {
        let len = self.beats.len();
        let last = |k: usize| self.beats.range(len.saturating_sub(k)..);
        let mean =
            |k: usize, f: &dyn Fn(&Heard) -> f32| last(k).map(f).sum::<f32>() / len.min(k) as f32;
        let now = [
            mean(4, &|h| h.loud[0]),
            mean(4, &|h| h.loud[1]),
            mean(4, &|h| h.loud[2]),
            mean(4, &|h| h.busy),
        ];
        // The loud parts are what a song is: up soon, down slowly.
        let usual = self
            .usual
            .get_or_insert([now[0], now[1], now[2], now[3], 0.0]);
        for (u, n) in usual.iter_mut().zip(now) {
            *u += (n - *u) * if n > *u { 0.03 } else { 0.006 };
        }
        // Major or minor: how the last sixteen bars fit each key.
        let all = mean12(last(64).map(|h| &h.chord));
        const MAJOR: [f32; 12] = [
            6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
        ];
        const MINOR: [f32; 12] = [
            6.33, 2.68, 3.52, 5.38, 2.6, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
        ];
        let fits = |key: &[f32; 12]| {
            let (ma, mk) = (
                all.iter().sum::<f32>() / 12.0,
                key.iter().sum::<f32>() / 12.0,
            );
            (0..12)
                .map(|root| {
                    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 1e-9);
                    for i in 0..12 {
                        let (a, b) = (all[(root + i) % 12] - ma, key[i] - mk);
                        ab += a * b;
                        aa += a * a;
                        bb += b * b;
                    }
                    ab / (aa * bb).sqrt().max(1e-9)
                })
                .fold(-1.0, f32::max)
        };
        let major = ((fits(&MAJOR) - fits(&MINOR)) * 6.0).clamp(-1.0, 1.0);
        let u = self.usual.unwrap_or_default();
        self.feel = Feel {
            loud: (now[0] - u[0]) * 0.4 + (now[1] - u[1]) * 0.35 + (now[2] - u[2]) * 0.25,
            busy: now[3] / u[3].max(0.05),
            major,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song: a kick on each beat, a snare on 2 and 4, a chord a bar and
    /// a bass under it, starting `lead` beats into a bar. `parts` says for
    /// each 8 bars how much is playing: 0 drums only, 1 and bass, 2 all of
    /// it, 3 and loud hats.
    fn song(bpm: f64, lead: usize, parts: &[u8]) -> Vec<f32> {
        let beat = RATE as f64 * 60.0 / bpm;
        let beats = parts.len() * 32;
        let mut out = vec![0f32; (beats as f64 * beat) as usize];
        let mut seed = 1u32;
        // A minor, F, C, G.
        let chords = [[57, 60, 64], [53, 57, 60], [60, 64, 67], [55, 59, 62]];
        let hz = |note: i32| 440.0 * 2f64.powf((note - 69) as f64 / 12.0);
        for (i, x) in out.iter_mut().enumerate() {
            let t = i as f64 / RATE as f64;
            let at = i as f64 / beat + lead as f64;
            let (b, into) = (at as usize, at.fract() * 60.0 / bpm);
            let part = parts[(b / 32).min(parts.len() - 1)];
            let chord = chords[b / 4 % 4];
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = ((seed >> 16) as f64 / 32768.0) - 1.0;
            let turns = 52.0 * into + 2.25 * (1.0 - (-40.0 * into).exp());
            let mut v = 0.5 * (-into * 14.0).exp() * (std::f64::consts::TAU * turns).sin();
            if b % 2 == 1 {
                v += 0.25 * hiss * (-into * 20.0).exp();
            }
            if part > 0 {
                v += 0.12 * (std::f64::consts::TAU * hz(chord[0] - 12) * t).sin();
            }
            if part > 1 {
                for n in chord {
                    v += 0.05 * (std::f64::consts::TAU * hz(n) * t).sin();
                }
            }
            if part > 2 {
                let half = (at * 4.0).fract() * 15.0 / bpm;
                v += 0.12 * hiss * (-half * 60.0).exp();
            }
            *x = v as f32;
        }
        out
    }

    /// A song with `per` beats to a bar: a chord a bar, and drums that mark
    /// it, or just a kick on every beat.
    fn odd(per: usize, lead: usize, drums: bool, bars: usize) -> Vec<f32> {
        let bpm = 124.0;
        let beat = RATE as f64 * 60.0 / bpm;
        let kicks: &[usize] = match (drums, per) {
            (false, _) => &[0, 1, 2, 3, 4, 5, 6],
            (_, 3) => &[0],
            (_, 4) => &[0, 2],
            (_, 5) => &[0, 3],
            (_, 6) => &[0, 2],
            _ => &[0, 2, 4],
        };
        let snares: &[usize] = match (drums, per) {
            (false, _) => &[],
            (_, 3) => &[1, 2],
            (_, 4) => &[1, 3],
            (_, 5) => &[2, 4],
            (_, 6) => &[3],
            _ => &[1, 3, 6],
        };
        let chords = [[57, 60, 64], [53, 57, 60], [60, 64, 67], [55, 59, 62]];
        let hz = |note: i32| 440.0 * 2f64.powf((note - 69) as f64 / 12.0);
        let mut seed = 1u32;
        (0..((bars * per) as f64 * beat) as usize)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let at = i as f64 / beat + lead as f64;
                let (b, into) = (at as usize, at.fract() * 60.0 / bpm);
                let chord = chords[b / per % 4];
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let hiss = ((seed >> 16) as f64 / 32768.0) - 1.0;
                let turns = 52.0 * into + 2.25 * (1.0 - (-40.0 * into).exp());
                let mut v = 0.02 * hiss * (-into * 30.0).exp();
                if kicks.contains(&(b % per)) {
                    v += 0.5 * (-into * 14.0).exp() * (std::f64::consts::TAU * turns).sin();
                }
                if snares.contains(&(b % per)) {
                    v += 0.25 * hiss * (-into * 20.0).exp();
                }
                v += 0.12 * (std::f64::consts::TAU * hz(chord[0] - 12) * t).sin();
                for n in chord {
                    v += 0.05 * (std::f64::consts::TAU * hz(n) * t).sin();
                }
                v as f32
            })
            .collect()
    }

    #[test]
    fn counts_odd_bars() {
        for per in METERS {
            for drums in [true, false] {
                for lead in [0, 2] {
                    let (form, heard) = play(&odd(per, lead, drums, 32), 124.0);
                    let last = heard.last().unwrap().0.unwrap();
                    let say = format!("{per} {drums} {lead}: {last:?} {:.2?}", form.fits());
                    assert_eq!(last.per as usize, per, "{say}");
                    let one = (last.top + lead as i64).rem_euclid(per as i64);
                    assert_eq!(one, 0, "{say}");
                }
            }
        }
    }

    /// Plays it, with the beat known. Gives the place and feel at each beat.
    fn play(audio: &[f32], bpm: f64) -> (Form, Vec<(Option<Place>, Feel)>) {
        let mut form = Form::new();
        let beat = Beat {
            at: 0.0,
            beats: 0.0,
            bpm,
        };
        let mut heard = vec![];
        for (i, x) in audio.iter().enumerate() {
            let now = i as f64 / RATE as f64;
            form.feed(*x, now, Some(beat));
            if beat.beats_at(now) as usize > heard.len() {
                heard.push((form.place(), form.feel()));
            }
        }
        (form, heard)
    }

    #[test]
    fn finds_the_1_wherever_the_music_is_joined() {
        for lead in 0..4 {
            let (_, heard) = play(&song(124.0, lead, &[2, 2, 2]), 124.0);
            // By eight bars, and for good.
            for (n, (place, _)) in heard.iter().enumerate().skip(32) {
                let top = place.unwrap().top + lead as i64;
                assert_eq!(top.rem_euclid(4), 0, "joined {lead} beats in, at {n}");
            }
        }
    }

    #[test]
    fn finds_where_sections_start() {
        for lead in [0, 5, 18] {
            let (_, heard) = play(&song(124.0, lead, &[1, 2, 1, 3, 1, 2]), 124.0);
            let last = heard.last().unwrap().0.unwrap();
            assert_eq!(
                (last.top + lead as i64).rem_euclid(32),
                0,
                "{lead}: {last:?}"
            );
            assert!(last.sure[0] > 0.3, "{last:?}");
        }
    }

    #[test]
    fn music_with_no_sections_leaves_it_unsure() {
        let (_, heard) = play(&song(124.0, 0, &[2; 6]), 124.0);
        let last = heard.last().unwrap().0.unwrap();
        assert!(last.sure[2] < 0.15, "{last:?}");
    }

    #[test]
    fn feels_a_lull_and_the_key() {
        let mut audio = song(124.0, 0, &[3, 3, 3, 3]);
        let (from, to) = (audio.len() / 2, audio.len() * 3 / 4);
        audio[from..to].iter_mut().for_each(|x| *x *= 0.4);
        let (_, heard) = play(&audio, 124.0);
        let loud = |n: usize| heard[n].1.loud;
        assert!(loud(60) > -2.0, "{}", loud(60));
        assert!(loud(72) < -5.0, "{}", loud(72));
        assert!(loud(104) > -2.0, "{}", loud(104));
    }
}
