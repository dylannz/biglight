//! Where the music is: which beat is the 1, where sections start, and what
//! it feels like. Worked out from the sound beat by beat, once there's a beat.
//!
//! The 1 is where bass notes and chords tend to change, where the low end
//! lands hardest or comes back after a gap, and a beat before the snare.
//! Sections are where the sound as a whole shifts, and dance music shifts
//! every 8, 16 or 32 bars, so each shift is a vote for where those start.
//! Coming home to the I, most of all from the V, is a likely top too.
//! A bar is four beats unless beats 3, 5, 6 or 7 apart are clearly more alike.

use std::collections::VecDeque;

use crate::beat::Beat;
use crate::parts::{Part, Parts, RawBar};
use crate::pitch::{Notes, Pitch, BANDS};

/// Samples a second this wants: enough for chords and most of a snare.
pub const RATE: u32 = 8000;
/// Every 5 ms.
const STEP: u32 = RATE / 200;
/// Seconds of what was heard to keep, for going back over.
const PAST: f64 = 300.0;
/// The beat moving over by this much at once means it was wrong before.
const WAS_WRONG: f64 = 0.2;
/// No kick for this long (seconds) and the next one is the beat coming in.
const NO_BEAT: f64 = 2.5;
/// How much that says about where sections start, and which is the 1.
/// How much the trained model saying it's a 1 counts.
const TOLD_ONE: f32 = 6.0;
const CAME_IN: f32 = 3.0;
/// How long after it starts a snare is still rattling, in steps of 5 ms.
const RATTLE: u32 = 12;
/// How far the bass drops (dB) for a build to begin, and as much again to be
/// sure; how much brighter (dB) and busier the rest gets in three bars.
const NO_BASS: f32 = 3.0;
const BRIGHTER: f32 = 4.0;
const FASTER: f32 = 0.4;
/// Bars compared either side of where a section might start.
const SIDE: usize = 4;
/// How different they are at least: less is only a drum or two.
const A_CHANGE: f32 = 1.0;
/// Phrases in the longest section it looks for: 32 bars of 8.
const PHRASES: usize = 4;
/// Beats remembered, and how many of those say how many are in a bar.
const KEEP: usize = 256;
const LATELY: usize = 96;
/// How a vote for where sections start fades each beat: gone in five minutes.
const FADE: f32 = 0.995;
/// Notes that fit no key better than this (0 to 1) aren't in one.
const IN_KEY: f32 = 0.6;
/// How many beats a bar could have.
const METERS: [usize; 5] = [3, 4, 5, 6, 7];
/// How much more alike beats must be to change the count, and for how long.
const MORE_ALIKE: f32 = 0.15;
const ALIKE_FOR: u32 = 16;

/// What a beat sounded like.
#[derive(Debug, Clone, Default)]
struct Heard {
    n: i64,
    bass: [f32; 12],
    chord: [f32; 12],
    /// Loudness across the range, in dB.
    bands: [f32; BANDS],
    /// Low, middle and high, in dB.
    loud: [f32; 3],
    /// How hard each lands right on the beat.
    hit: [f32; 3],
    /// How much of a snare it has on it.
    snare: f32,
    /// How much goes on through it.
    busy: f32,
    /// How far the chord and the bass moved from the beat before.
    moved: [f32; 2],
}

#[derive(Debug, Clone, Default)]
struct Adding {
    steps: u32,
    power: [f32; 3],
    hit: [f32; 3],
    snare: f32,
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
    /// How much it sounds like a build, 0 to 1: the bass gone, and the rest
    /// getting brighter or faster.
    pub build: f32,
}

/// Where the sections fall. `sure` is how clear 8, 16 and 32 bars are, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    /// The beat (as the beat finder counts them) a 32 bar section began on.
    pub top: i64,
    /// Beats in a bar.
    pub per: u32,
    /// Bars in a phrase: 8, or 12 for a blues.
    pub phrase: u32,
    pub bar_sure: f32,
    pub sure: [f32; 3],
}

/// The key, and what it has been playing in it.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Harmony {
    /// Like "A minor", if it's clearly in one.
    pub key: Option<String>,
    /// The last eight bars' chords, like I, IV, V or vi, or Am and F if it isn't.
    pub chords: Vec<String>,
}

/// A bar's chord. `root` counts up from C.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Chord {
    root: usize,
    minor: bool,
    /// How far it stands out from the next best, 0 to 1.
    clear: f32,
}

/// What was heard in 5 ms: how loud low, middle and high are, and their power.
#[derive(Debug, Clone, Copy)]
struct Step {
    at: f64,
    env: [f32; 3],
    power: [f32; 3],
}

/// All that has been heard, without a beat put to it, and where the beats were
/// taken to be: enough to go back and count it again.
#[derive(Default)]
struct Past {
    steps: VecDeque<Step>,
    /// By when they turned up.
    notes: VecDeque<(f64, Notes)>,
    /// A time in seconds, and how many beats had gone by then.
    grid: VecDeque<(f64, f64)>,
    /// When the trained model heard a beat, and how likely it was a 1.
    ones: VecDeque<(f64, f32)>,
}

impl Past {
    fn beats_at(&self, t: f64) -> Option<f64> {
        let i = self.grid.partition_point(|g| g.0 <= t);
        let i = i.clamp(1, self.grid.len().checked_sub(1).filter(|n| *n > 0)?);
        let (a, b) = (self.grid[i - 1], self.grid[i]);
        Some(a.1 + (t - a.0) * (b.1 - a.1) / (b.0 - a.0).max(1e-6))
    }

    fn drop_before(&mut self, t: f64) {
        self.steps.drain(..self.steps.partition_point(|s| s.at < t));
        self.notes.drain(..self.notes.partition_point(|n| n.0 < t));
        self.ones.drain(..self.ones.partition_point(|o| o.0 < t));
        // One from before, to know where the first beats fall.
        let old = self.grid.partition_point(|g| g.0 < t);
        self.grid.drain(..old.saturating_sub(1));
    }
}

pub struct Form {
    past: Past,
    /// Going over the past again, and its bars as they come out.
    again: Option<Vec<RawBar>>,
    /// The 1 and the beats to a bar are settled, for going over it.
    locked: bool,
    /// The 1 or the count has just changed: what came before was miscounted.
    miscounted: bool,
    power: [f32; 3],
    line: Option<Beat>,
    pitch: Pitch,
    /// Notes, and when they were heard: they come late, so beats wait for them.
    moments: VecDeque<(f64, Notes)>,
    waiting: VecDeque<(i64, f64, f64, Adding)>,
    began: f64,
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
    /// Bars in a phrase, and how many bars the other length has looked better.
    phrase: usize,
    longer: u32,
    /// The key: its root, and whether it's minor.
    key: Option<(usize, bool)>,
    /// How well the notes fit it, 0 to 1.
    in_key: f32,
    chords: Vec<Chord>,
    parts: Parts,
    /// When the last beat ended.
    ended: f64,
    /// The first and last of this run of kicks, and how many there are.
    run: (f64, f64, u32),
    /// When a beat last came in, and which beat that was once there's a count.
    came_in: Option<f64>,
    came_on: Option<i64>,
    /// A snare begun: how many steps ago, how sharply, and how loud its
    /// rattle and body.
    snare: Option<(u32, f32, f32, f32)>,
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

/// How well a mix of notes fits each major key, then each minor one.
///
/// Three sets of profiles, since no one of them suits every kind of music:
/// Krumhansl and Kessler's from listening tests, Temperley's from written
/// music, and Shaath's from dance music.
fn key_fits(all: &[f32; 12]) -> [[f32; 12]; 2] {
    const PROFILES: [[[f32; 12]; 2]; 3] = [
        [
            [
                6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
            ],
            [
                6.33, 2.68, 3.52, 5.38, 2.6, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
            ],
        ],
        [
            [5.0, 2.0, 3.5, 2.0, 4.5, 4.0, 2.0, 4.5, 2.0, 3.5, 1.5, 4.0],
            [5.0, 2.0, 3.5, 4.5, 2.0, 4.0, 2.0, 4.5, 3.5, 2.0, 1.5, 4.0],
        ],
        [
            [6.6, 2.0, 3.5, 2.3, 4.6, 4.0, 2.5, 5.2, 2.4, 3.7, 2.3, 3.4],
            [6.5, 2.7, 3.5, 5.4, 2.6, 3.5, 2.5, 5.2, 4.0, 2.7, 4.3, 3.2],
        ],
    ];
    let mut out = [[0.0; 12]; 2];
    let ma = all.iter().sum::<f32>() / 12.0;
    for profile in PROFILES {
        for (out, key) in out.iter_mut().zip(profile) {
            let mk = key.iter().sum::<f32>() / 12.0;
            for (root, out) in out.iter_mut().enumerate() {
                let (mut ab, mut aa, mut bb) = (0.0, 0.0, 1e-9);
                for i in 0..12 {
                    let (a, b) = (all[(root + i) % 12] - ma, key[i] - mk);
                    ab += a * b;
                    aa += a * a;
                    bb += b * b;
                }
                *out += ab / (aa * bb).sqrt().max(1e-9) / 3.0;
            }
        }
    }
    out
}

/// The chord these notes make over this bass.
///
/// A bass quieter than `faint` counts for less.
fn chord_of(chord: &[f32; 12], bass: &[f32; 12], faint: f32) -> Chord {
    let most = |v: &[f32; 12]| v.iter().copied().fold(1e-9, f32::max);
    let (c, b) = (most(chord), most(bass).max(faint));
    let mut all: Vec<(f32, usize, bool)> = vec![];
    for root in 0..12 {
        for minor in [false, true] {
            let at = |i: usize| chord[(root + i) % 12] / c;
            let (third, not) = if minor { (3, 4) } else { (4, 3) };
            let score =
                at(0) + 0.9 * at(third) + 0.7 * at(7) - 0.5 * at(not) + 1.0 * bass[root] / b;
            all.push((score, root, minor));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let next = all.iter().find(|x| x.1 != all[0].1).map_or(0.0, |x| x.0);
    Chord {
        root: all[0].1,
        minor: all[0].2,
        clear: ((all[0].0 - next) / 1.0).clamp(0.0, 1.0),
    }
}

/// What a chord is called in a key: I, ii, bVII.
fn numeral(chord: &Chord, key: (usize, bool)) -> String {
    let up = (chord.root + 12 - key.0) % 12;
    // A minor key's own third, sixth and seventh need no flat.
    let name = if key.1 {
        [
            "I", "bII", "II", "III", "#III", "IV", "bV", "V", "VI", "#VI", "VII", "#VII",
        ][up]
    } else {
        [
            "I", "bII", "II", "bIII", "III", "IV", "bV", "V", "bVI", "VI", "bVII", "VII",
        ][up]
    };
    if chord.minor {
        name.replace('I', "i").replace('V', "v")
    } else {
        name.into()
    }
}

impl Form {
    pub fn new() -> Self {
        Self {
            past: Past::default(),
            again: None,
            locked: false,
            miscounted: false,
            power: [0.0; 3],
            line: None,
            pitch: Pitch::new(),
            moments: VecDeque::new(),
            waiting: VecDeque::new(),
            began: 0.0,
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
            phrase: 8,
            longer: 0,
            key: None,
            in_key: 0.0,
            chords: vec![],
            parts: Parts::default(),
            ended: 0.0,
            run: (f64::NEG_INFINITY, f64::NEG_INFINITY, 0),
            came_in: None,
            came_on: None,
            snare: None,
            shifts: vec![0.0; PHRASES * 8 * 4],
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
        let pitch = std::mem::replace(&mut self.pitch, Pitch::new());
        *self = Self {
            pitch,
            run: self.run,
            came_in: self.came_in,
            ..Self::new()
        };
    }

    /// A kick at `at` seconds. The first of a run of them, after none for a
    /// while, is where the beat came in: known well before the tempo is.
    pub fn kick(&mut self, at: f64) {
        let (first, last, many) = self.run;
        if at - last > NO_BEAT {
            self.run = (at, at, 1);
            return;
        }
        self.run = (first, at, many + 1);
        if many + 1 == 4 {
            self.came_in = Some(first);
            self.came_on = None;
            // What came before says less now.
            self.shifts.iter_mut().for_each(|s| *s *= 0.5);
        }
    }

    /// One sample, `now` seconds in.
    pub fn feed(&mut self, x: f32, now: f64, beat: Option<Beat>) {
        if let Some(notes) = self.pitch.feed(x) {
            self.past.notes.push_back((now, notes.clone()));
            self.note(now, notes);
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
        for (sum, p) in self.power.iter_mut().zip(parts) {
            *sum += p * p;
        }
        self.n += 1;
        if !self.n.is_multiple_of(STEP) {
            return;
        }
        let step = Step {
            at: now,
            env: self.env,
            power: std::mem::take(&mut self.power),
        };
        self.past.steps.push_back(step);
        if self.n.is_multiple_of(STEP * 200) {
            self.past.drop_before(now - PAST);
        }
        let Some(beat) = beat else {
            return;
        };
        let wrong = self.follow(beat, now);
        if wrong {
            self.recount(false);
        } else {
            self.step(step, beat.beats_at(now));
        }
        if std::mem::take(&mut self.miscounted) {
            self.recount(true);
        }
    }

    /// Put the beat on the grid. True if it shows the grid so far was wrong,
    /// which is put right.
    fn follow(&mut self, beat: Beat, now: f64) -> bool {
        let pos = beat.beats_at(now);
        let mut wrong = false;
        if let Some(line) = self.line {
            let (was, times) = (line.beats_at(now), beat.bpm / line.bpm);
            let octave = [0.5, 2.0].iter().any(|o| (times / o - 1.0).abs() < 0.04);
            if octave || (times - 1.0).abs() <= 0.04 && (pos - was).abs() > WAS_WRONG {
                let times = if octave { times } else { 1.0 };
                for g in &mut self.past.grid {
                    g.1 = pos + (g.1 - was) * times;
                }
                wrong = true;
            } else if (times - 1.0).abs() > 0.04 {
                // Another song, at another speed.
                self.forget();
            }
        }
        if self.line.is_none() {
            // The beat was going before there was a tempo: count that too.
            let from = self.came_in.filter(|at| now - at < 30.0);
            if let Some(from) = from.filter(|_| !self.past.steps.is_empty()) {
                let from = from - 30.0 / beat.bpm;
                self.past.drop_before(from);
                self.past.grid = [(from, beat.beats_at(from)), (now, pos)].into();
                wrong = true;
            }
        }
        self.line = Some(beat);
        self.bpm = beat.bpm;
        match self.past.grid.back() {
            Some(g) if now <= g.0 || pos < g.1 + 1.0 && self.past.grid.len() > 1 => {}
            _ => self.past.grid.push_back((now, pos)),
        }
        if let Some(at) = self
            .came_in
            .filter(|at| (wrong || self.came_on.is_none()) && now - at < PAST)
        {
            self.came_on = Some(match self.past.beats_at(at) {
                Some(b) => b.round() as i64,
                None => beat.beats_at(at).round() as i64,
            });
        }
        wrong
    }

    /// When beats were, and how likely each was a 1, from the trained model.
    pub fn tell(&mut self, ones: &[(f64, f32)]) {
        for (at, one) in ones {
            if let Some(b) = self.past.beats_at(*at) {
                self.told_one(b, *one);
            }
            self.past.ones.push_back((*at, *one));
        }
    }

    fn told_one(&mut self, beats: f64, one: f32) {
        let p = (beats.round() as i64).rem_euclid(self.per as i64) as usize;
        self.ones[p] += TOLD_ONE * one;
    }

    /// Go over all that's remembered again, with the beats where they're now
    /// known to be, and the 1 too if `sure`.
    fn recount(&mut self, sure: bool) {
        let began = std::time::Instant::now();
        let (mut one, mut per) = (self.one, self.per);
        for sure in if sure { vec![true] } else { vec![false, true] } {
            let old = std::mem::replace(self, Self::new());
            // Only what's worked out starts again, not what's heard.
            *self = Self {
                past: old.past,
                pitch: old.pitch,
                low: old.low,
                high: old.high,
                env: old.env,
                power: old.power,
                n: old.n,
                run: old.run,
                came_in: old.came_in,
                came_on: old.came_on,
                line: old.line,
                bpm: old.bpm,
                other: old.other,
                parts: old.parts,
                again: Some(vec![]),
                locked: sure,
                ..Self::new()
            };
            if sure {
                self.one = one;
                self.per = per;
                self.ones = vec![0.0; per];
                self.shifts = vec![0.0; PHRASES * self.phrase * per];
            }
            let past = std::mem::take(&mut self.past);
            let mut notes = past.notes.iter().peekable();
            let mut ones = past.ones.iter().peekable();
            let first = past.grid.front().map_or(f64::MAX, |g| g.0);
            let mut came = self.came_in.filter(|at| *at > first);
            // Which stretch of the grid it's on, as looking it up each time is slow.
            let mut on = 1;
            for s in past.steps.iter().filter(|s| s.at >= first) {
                while let Some((at, n)) = notes.next_if(|n| n.0 <= s.at) {
                    self.note(*at, n.clone());
                }
                while let Some((at, one)) = ones.next_if(|o| o.0 + 1.0 <= s.at) {
                    if let Some(b) = past.beats_at(*at) {
                        self.told_one(b, *one);
                    }
                }
                if came.is_some_and(|at| s.at > at) {
                    came = None;
                    self.shifts.iter_mut().for_each(|s| *s *= 0.5);
                }
                while on + 1 < past.grid.len() && past.grid[on].0 <= s.at {
                    on += 1;
                }
                let Some((a, b)) = past.grid.get(on - 1).zip(past.grid.get(on)) else {
                    break;
                };
                let speed = if s.at > b.0 {
                    self.bpm / 60.0
                } else {
                    (b.1 - a.1) / (b.0 - a.0).max(1e-6)
                };
                let from = if s.at > b.0 { b } else { a };
                self.step(*s, from.1 + (s.at - from.0) * speed);
            }
            self.past = past;
            (one, per) = (self.one, self.per);
            if let Some(bars) = self.again.take().filter(|_| sure) {
                self.parts.recount(bars);
            }
        }
        self.locked = false;
        self.miscounted = false;
        let what = if sure { "the 1" } else { "the beat" };
        tracing::info!(
            "{what} was wrong: counted {} beats again in {} ms",
            self.past.grid.len(),
            began.elapsed().as_millis()
        );
    }

    /// Notes that turned up at `now`: the beats up to them can be finished.
    fn note(&mut self, now: f64, notes: Notes) {
        let at = now - notes.ago;
        self.moments.push_back((at, notes));
        while self.waiting.front().is_some_and(|w| w.2 <= at) {
            let Some((n, from, to, adding)) = self.waiting.pop_front() else {
                break;
            };
            while self.moments.front().is_some_and(|m| m.0 < from) {
                self.moments.pop_front();
            }
            let during = self.moments.iter().take_while(|m| m.0 < to);
            let heard: Vec<Notes> = during.map(|m| m.1.clone()).collect();
            self.ended = to;
            self.finish(n, adding, &heard);
        }
        if self.moments.len() > 100 {
            self.moments.pop_front();
        }
    }

    /// What was heard in 5 ms, `beats` in.
    fn step(&mut self, step: Step, beats: f64) {
        let now = step.at;
        // A beat starts a little before it lands, so an early hit is its own.
        let pos = beats + 0.12;
        let n = pos.floor() as i64;
        match self.at {
            Some(at) if n > at => {
                let adding = std::mem::take(&mut self.adding);
                if n == at + 1 {
                    self.waiting.push_back((at, self.began, now, adding));
                }
                self.began = now;
                self.at = Some(n);
            }
            None => {
                self.adding = Adding::default();
                self.began = now;
                self.at = Some(n);
            }
            _ => {}
        }
        let through = (pos - pos.floor()) as f32;
        let a = &mut self.adding;
        a.steps += 1;
        for (sum, p) in a.power.iter_mut().zip(step.power) {
            *sum += p;
        }
        let mut rises = [0.0f32; 3];
        for (i, e) in step.env.iter().enumerate() {
            let db = 20.0 * e.max(1e-5).log10();
            let was = &mut self.before[i];
            let rise = db - was.iter().copied().fold(db, f32::min);
            was.push_back(db);
            if was.len() > 4 {
                was.pop_front();
            }
            rises[i] = rise;
            if rise > 3.0 {
                a.busy += rise / 20.0;
                if through < 0.3 {
                    a.hit[i] = a.hit[i].max(rise.min(24.0));
                }
            }
        }
        self.listen_for_snare(step.env, rises, through < 0.3);
    }

    /// A snare is a body and a rattle at once, and the rattle lasts. A hat has
    /// no body and is gone at once; a chord has no rattle.
    fn listen_for_snare(&mut self, env: [f32; 3], rises: [f32; 3], early: bool) {
        let sharp = rises[1].min(rises[2]).min(24.0);
        let loud = env[2];
        if let Some((ago, was, most, body)) = &mut self.snare {
            *ago += 1;
            *was = was.max(sharp);
            if *ago <= 3 {
                *most = most.max(loud);
                *body = body.max(env[1]);
            } else if *ago >= RATTLE {
                let left = loud / most.max(1e-6);
                let lasts = ((left - 0.2) / 0.2).clamp(0.0, 1.0);
                let rattly = ((*most / body.max(1e-6) - 0.25) / 0.2).clamp(0.0, 1.0);
                self.adding.snare = self.adding.snare.max(*was * lasts * rattly);
                self.snare = None;
            }
        } else if early && sharp > 6.0 {
            self.snare = Some((0, sharp, loud, env[1]));
        }
    }

    fn finish(&mut self, n: i64, a: Adding, notes: &[Notes]) {
        if a.steps < 10 || notes.is_empty() {
            return;
        }
        let mut heard = Heard {
            n,
            hit: a.hit,
            snare: a.snare,
            busy: a.busy,
            ..Heard::default()
        };
        let samples = (a.steps * STEP) as f32;
        for (l, p) in heard.loud.iter_mut().zip(a.power) {
            *l = 10.0 * (p / samples).max(1e-9).log10();
        }
        let k = notes.len() as f32;
        for m in notes {
            for i in 0..12 {
                heard.bass[i] += m.bass[i] / k;
                heard.chord[i] += m.chord[i] / k;
            }
            for (h, b) in heard.bands.iter_mut().zip(m.bands) {
                *h += b / k;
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
        if self.beats.len() > KEEP {
            self.beats.pop_front();
        }
        self.vote(self.beats.len());
        self.count();
        self.harmonise();
        self.shift();
        self.settle();
        self.mood();
    }

    /// How alike beats this far apart are, from -1 to 1, going by when things
    /// hit and change.
    fn alike(&self, lag: usize) -> f32 {
        let from = self.beats.len().saturating_sub(LATELY);
        let len = self.beats.len() - from;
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
            let v: Vec<f32> = self.beats.range(from..).map(|h| of(h)[i]).collect();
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
        if self.beats.len() < 40 || self.locked {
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
        self.miscounted = true;
        self.other.1 = 0;
        self.one = 0;
        self.ones = vec![0.0; best];
        self.shifts = vec![0.0; PHRASES * self.phrase * best];
        self.place = None;
        for upto in self.beats.len().saturating_sub(LATELY)..=self.beats.len() {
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
            *s *= FADE;
        }
        let notes = if gap { 0.0 } else { 2.0 * over(0) + over(1) };
        self.ones[p] += notes + 0.4 * over(2) + 2.0 * back;
        self.shifts[n.rem_euclid(form) as usize] += back;
        // A snare on 2 and 4, or only on 3 when it's half time.
        if per == 4 {
            let b = &self.beats;
            let mut on = [0.0f32; 4];
            for h in b.range(len.saturating_sub(32)..len) {
                on[h.n.rem_euclid(4) as usize] += h.snare;
            }
            let all = on.iter().sum::<f32>();
            let much = b[len - 1].snare / 12.0;
            // One on every beat, or nearly none, says nothing.
            let stands_out = (4.0 * on[p] / all.max(1e-3) - 1.0).clamp(0.0, 1.0);
            let much = much.min(1.0) * stands_out;
            if all > 12.0 && on[(p + 2) % 4] < 0.35 * on[p] {
                self.ones[(p + 2) % 4] += much;
            } else {
                self.ones[(p + 3) % 4] += 0.6 * much;
                self.ones[(p + 1) % 4] += 0.6 * much;
            }
        }
    }

    /// The last eight bars' chords in the key.
    pub fn harmony(&self) -> Harmony {
        const NAMES: [&str; 12] = [
            "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
        ];
        let Some(key) = self.key.filter(|_| self.chords.len() >= 4) else {
            return Harmony::default();
        };
        let from = self.chords.len().saturating_sub(8);
        let sure = self.in_key > IN_KEY;
        Harmony {
            key: sure
                .then(|| format!("{} {}", NAMES[key.0], if key.1 { "minor" } else { "major" })),
            chords: self.chords[from..]
                .iter()
                .map(|c| match sure {
                    true => numeral(c, key),
                    false => format!("{}{}", NAMES[c.root], if c.minor { "m" } else { "" }),
                })
                .collect(),
        }
    }

    /// At the end of each bar, name its chord, and see if it's come home.
    fn harmonise(&mut self) {
        let (len, per) = (self.beats.len(), self.per);
        let Some(n) = self.beats.back().map(|b| b.n) else {
            return;
        };
        if (n + 1 - self.one as i64).rem_euclid(per as i64) != 0 || len < 4 * per {
            return;
        }
        let fit = key_fits(&self.lately());
        // The I is where it spends most of its time, too.
        let home = |k: (usize, bool)| {
            let at = self.chords.iter().filter(|c| (c.root, c.minor) == k);
            at.count() as f32 / self.chords.len().max(1) as f32
        };
        let of = |k: (usize, bool)| fit[k.1 as usize][k.0] + 0.3 * home(k);
        let best = (0..24)
            .map(|i| (i % 12, i >= 12))
            .max_by(|a, b| of(*a).total_cmp(&of(*b)))
            .unwrap_or((0, false));
        let notes = |k: (usize, bool)| (k.0 + if k.1 { 3 } else { 0 }) % 12;
        if self
            .key
            .is_none_or(|k| of(best) > of(k) + 0.05 && notes(k) != notes(best))
        {
            // Far from the old one: most likely another song, mixed in. What's
            // known counts for less.
            let alone = |k: (usize, bool)| fit[k.1 as usize][k.0];
            if self.key.is_some_and(|k| alone(best) > alone(k) + 0.25) {
                self.another_song();
            }
            self.key = Some(best);
        }
        self.in_key = self.key.map_or(0.0, |k| fit[k.1 as usize][k.0]);
        let len = self.beats.len();
        let bars: Vec<_> = (0..len / per)
            .rev()
            .map(|back| {
                let bar = len - (back + 1) * per..len - back * per;
                (
                    mean12(self.beats.range(bar.clone()).map(|h| &h.chord)),
                    // The bass on the 1 says most: the rest may be passing.
                    mean12(
                        self.beats
                            .range(bar.clone())
                            .chain(self.beats.range(bar.start..bar.start + 1))
                            .map(|h| &h.bass),
                    ),
                )
            })
            .collect();
        // A kick has a note too, the same under every bar: leave it out.
        let kick: [f32; 12] =
            std::array::from_fn(|i| bars.iter().map(|b| b.1[i]).fold(f32::MAX, f32::min));
        let clean = |b: &[f32; 12]| std::array::from_fn(|i| b[i] - kick[i]);
        let loudest = bars
            .iter()
            .map(|b| clean(&b.1).iter().copied().fold(0.0, f32::max))
            .fold(0.0, f32::max);
        self.chords = bars
            .iter()
            .map(|(chord, bass)| chord_of(chord, &clean(bass), loudest * 0.5))
            .collect();
        // The same notes make two keys: it's the one its own V leads home to.
        if let Some((root, minor)) = self.key {
            let other = ((root + if minor { 3 } else { 9 }) % 12, !minor);
            let homes = |k: (usize, bool)| {
                let pairs = self.chords.iter().zip(self.chords.iter().skip(1));
                pairs
                    .filter(|(a, b)| a.root == (k.0 + 7) % 12 && (b.root, b.minor) == k)
                    .count()
            };
            if homes(other) > homes((root, minor)) + 1 {
                self.key = Some(other);
            }
        }
        // One more bar of the song, for which part it is.
        let bar = len - per..;
        let bands = (0..BANDS).map(|i| {
            self.beats
                .range(bar.clone())
                .map(|h| h.bands[i])
                .sum::<f32>()
                / per as f32
        });
        let bands = bands.collect();
        match &mut self.again {
            Some(all) => all.push((self.ended, bars[bars.len() - 1].0, bands)),
            None => self.parts.bar(self.ended, bars[bars.len() - 1].0, bands),
        }
        self.measure();
        self.come_home(self.chords.len() - 1, n + 1 - per as i64);
    }

    /// All the notes of late, the latest counting most.
    fn lately(&self) -> [f32; 12] {
        let mut out = [0.0; 12];
        let mut much = 1.0;
        for h in self.beats.iter().rev().take(192) {
            for (o, c) in out.iter_mut().zip(h.chord) {
                *o += c * much;
            }
            much *= 0.985;
        }
        out
    }

    fn another_song(&mut self) {
        let old = self.beats.len().saturating_sub(64);
        self.beats.drain(..old);
        for v in self.shifts.iter_mut().chain(&mut self.ones) {
            *v *= 0.3;
        }
        self.usual = None;
        self.longer = 0;
        if let Some(all) = &mut self.again {
            all.clear();
            return;
        }
        self.parts = Parts::default();
        let far = self.beats.len() as f64 * 60.0 / self.bpm.max(1.0);
        self.past.drop_before(self.ended - far);
    }

    /// What the trained ears made of a moment.
    pub fn print(&mut self, at: f64, like: Vec<f32>) {
        self.parts.print(at, like);
    }

    /// How many times the song has turned to something new, and bars since.
    pub fn turn(&self) -> Option<(u32, u32)> {
        self.parts.turn()
    }

    /// Which part of the song it is.
    pub fn part(&self) -> Option<Part> {
        self.parts.now()
    }

    /// A vote for bar `i`, which began on beat `n`, if its chord is new.
    fn come_home(&mut self, i: usize, n: i64) {
        let Some((home, _)) = self.key.filter(|_| i > 0) else {
            return;
        };
        let (was, now) = (self.chords[i - 1], self.chords[i]);
        if now.root == was.root {
            return;
        }
        // Phrases tend to start on a new chord, and most of all on the I.
        let much = match (now.root == home, (was.root + 12 - home) % 12 == 7) {
            (true, true) => 0.6,
            (true, false) => 0.25,
            _ => 0.15,
        };
        let form = self.shifts.len() as i64;
        self.shifts[n.rem_euclid(form) as usize] +=
            much * (was.clear.min(now.clear) * 3.0).min(1.0);
    }

    /// Eight bars to a phrase, unless the chords go round in twelve.
    fn measure(&mut self) {
        let c = &self.chords;
        let same = |lag: usize| {
            let pairs = c.iter().skip(lag).zip(c);
            pairs.filter(|(a, b)| a.root == b.root).count() as f32
                / c.len().saturating_sub(lag).max(1) as f32
        };
        let other = if c.len() < 24 {
            return;
        } else if self.phrase == 8 {
            same(12) > 0.7 && same(12) > same(8).max(same(16)) + 0.2
        } else {
            same(12) < same(8).max(same(16)) + 0.05
        };
        self.longer = if other { self.longer + 1 } else { 0 };
        if self.longer < 4 {
            return;
        }
        self.longer = 0;
        self.phrase = 20 - self.phrase;
        self.shifts = vec![0.0; PHRASES * self.phrase * self.per];
        self.place = None;
        let (bars, per) = (self.chords.len(), self.per as i64);
        let end = self.beats.back().map_or(0, |b| b.n + 1);
        for i in 1..bars - 1 {
            self.come_home(i, end - (bars - i) as i64 * per);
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
        // A big change isn't what's usual.
        let calm = if self.compared > 12 {
            much.min(self.usual_shift * 1.5 + 0.1)
        } else {
            much
        };
        self.usual_shift += (calm - self.usual_shift) * (1.0 / self.compared as f32).max(0.03);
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
        let stands_out = (much / self.usual_shift.max(A_CHANGE) - 1.2).max(0.0);
        let form = self.shifts.len() as i64;
        // The notes blur over a beat or so: it's the bar line nearest.
        let (per, half) = (self.per as i64, self.per as i64 / 2);
        let line = n + half - (n + half - self.one as i64).rem_euclid(per);
        self.shifts[line.rem_euclid(form) as usize] += stands_out.min(4.0);
        // Sections start on a 1.
        self.ones[n.rem_euclid(self.per as i64) as usize] += 1.5 * stands_out.min(3.0);
    }

    /// Settle on the 1, then on which bars sections start.
    fn settle(&mut self) {
        let per = self.per;
        let form = PHRASES * self.phrase * per;
        let n = self.beats.back().map_or(0, |b| b.n);
        // Where the beat came in was most likely a 1, and the start of something.
        let came = self
            .came_on
            .map(|on| (on, CAME_IN * FADE.powi((n - on).max(0) as i32)));
        let mut ones = self.ones.clone();
        if let Some((on, much)) = came {
            ones[on.rem_euclid(per as i64) as usize] += much;
        }
        let best = (0..per)
            .max_by(|a, b| ones[*a].total_cmp(&ones[*b]))
            .unwrap_or(0);
        let much = 2.0 + 0.15 * ones[self.one].abs();
        if !self.locked && ones[best] > ones[self.one] + much {
            self.one = best;
            self.miscounted = true;
        }
        let next = (0..per)
            .filter(|i| *i != self.one)
            .map(|i| ones[i])
            .fold(f32::MIN, f32::max);
        let spread = ones.iter().map(|v| v.abs()).sum::<f32>() + 4.0;
        let bar_sure = ((ones[self.one] - next) / spread).clamp(0.0, 1.0);

        let mut shifts = self.shifts.clone();
        if let Some((on, much)) = came {
            let half = per as i64 / 2;
            let line = on + half - (on + half - self.one as i64).rem_euclid(per as i64);
            shifts[line.rem_euclid(form as i64) as usize] += much;
        }

        // Halve what's left each time: of 2 bars, then 4, up to 32.
        let sum = |from: usize, every: usize| -> f32 {
            (from..form).step_by(every).map(|i| shifts[i]).sum()
        };
        let was = self.place.map(|p| p.top.rem_euclid(form as i64) as usize);
        let mut at = self.one;
        let mut every = per;
        let mut sure = [0.0; 3];
        let mut so_far = 1.0f32;
        if self.phrase == 12 {
            // Twelve doesn't halve down to one: pick the first bar outright.
            every = 12 * per;
            let votes: Vec<f32> = (0..12).map(|b| sum(self.one + b * per, every)).collect();
            let mine = was.map(|w| (w % every) / per);
            let better = |b: usize| votes[b] * if mine == Some(b) { 1.3 } else { 1.0 };
            let best = (0..12)
                .max_by(|a, b| better(*a).total_cmp(&better(*b)))
                .unwrap_or(0);
            let next = (0..12).filter(|b| *b != best).map(|b| votes[b]);
            let next = next.fold(0.0, f32::max);
            so_far = ((votes[best] - next) / (votes[best] + next + 1.5)).max(0.0);
            sure[0] = so_far;
            at += best * per;
        }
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
            if every >= self.phrase * per {
                sure[(every / per / self.phrase).ilog2() as usize] = so_far;
            }
        }
        let into = (n - at as i64).rem_euclid(form as i64);
        self.place = Some(Place {
            top: n - into,
            per: per as u32,
            phrase: self.phrase as u32,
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
        let fit = key_fits(&self.lately());
        let best = |minor: usize| fit[minor].iter().copied().fold(-1.0, f32::max);
        let sure = ((best(0).max(best(1)) - IN_KEY + 0.1) * 5.0).clamp(0.0, 1.0);
        let major = ((best(0) - best(1)) * 6.0).clamp(-1.0, 1.0) * sure;
        let u = self.usual.unwrap_or_default();
        // The last bar against the one three before.
        let before = |f: &dyn Fn(&Heard) -> f32| {
            let then = len.saturating_sub(16)..len.saturating_sub(12);
            self.beats.range(then).map(f).sum::<f32>() / 4.0
        };
        let build = if len < 32 {
            0.0
        } else {
            let gone = (u[0] - mean(2, &|h| h.loud[0]) - NO_BASS) / NO_BASS;
            let brighter = (now[2] - before(&|h| h.loud[2])) / BRIGHTER;
            let faster = (now[3] / before(&|h| h.busy).max(0.05) - 1.0) / FASTER;
            // Not just the same as it always is.
            let rising = brighter.max(faster).clamp(0.0, 1.0);
            gone.clamp(0.0, 1.0).min(rising)
        };
        // It comes and goes from beat to beat.
        let build = self.feel.build + (build - self.feel.build) * 0.35;
        self.feel = Feel {
            build,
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

    /// The same drums and level all through, so only the chords tell.
    fn changes(bars: &[(i32, bool)], times: usize, lead: usize) -> Vec<f32> {
        let mut audio = vec![];
        for _ in 0..times {
            for (root, minor) in bars {
                let bar = odd_with(4, *root, *minor, audio.len());
                audio.extend(bar);
            }
        }
        audio.drain(..lead * RATE as usize / 2);
        audio
    }

    /// A bar of one chord, at 120.
    fn odd_with(per: usize, root: i32, minor: bool, from: usize) -> Vec<f32> {
        let hz = |note: i32| 440.0 * 2f64.powf((note - 69) as f64 / 12.0);
        let third = if minor { 3 } else { 4 };
        (0..per * RATE as usize / 2)
            .map(|i| {
                let t = (from + i) as f64 / RATE as f64;
                let into = t % 0.5;
                let turns = 52.0 * into + 2.25 * (1.0 - (-40.0 * into).exp());
                let mut v = 0.5 * (-into * 14.0).exp() * (std::f64::consts::TAU * turns).sin();
                v += 0.12 * (std::f64::consts::TAU * hz(root - 12) * t).sin();
                for n in [root, root + third, root + 7] {
                    v += 0.05 * (std::f64::consts::TAU * hz(n) * t).sin();
                }
                v as f32
            })
            .collect()
    }

    #[test]
    fn hears_the_chords_and_where_they_come_home() {
        // C: I vi IV V, joined a bar and a beat in.
        let song = changes(&[(60, false), (57, true), (53, false), (55, false)], 10, 5);
        let (form, heard) = play(&song, 120.0);
        let harmony = form.harmony();
        println!("{harmony:?}");
        assert_eq!(harmony.key.as_deref(), Some("C major"));
        let two = harmony.chords.join(" ").repeat(2);
        assert!(two.contains("I vi IV V"), "{harmony:?}");
        let last = heard.last().unwrap().0.unwrap();
        assert_eq!((last.top + 5).rem_euclid(16), 0, "{last:?}");
    }

    #[test]
    fn forgets_the_last_song() {
        // The same tempo, straight in: a blues in A, then four chords in Eb.
        let (i, iv, v) = ((57, false), (62, false), (52, false));
        let mut song = changes(&[i, i, i, i, iv, iv, i, i, v, iv, i, v], 4, 0);
        song.extend(changes(
            &[(63, false), (60, true), (56, false), (58, false)],
            20,
            0,
        ));
        let (form, heard) = play(&song, 120.0);
        let last = heard.last().unwrap().0.unwrap();
        assert_eq!(form.harmony().key.as_deref(), Some("Eb major"));
        assert_eq!(last.phrase, 8, "{last:?}");
        assert_eq!((last.top - 192).rem_euclid(16), 0, "{last:?}");
        // Five minutes on, a vote is all but gone.
        assert!(FADE.powi(600) < 0.06);
    }

    #[test]
    fn hears_a_twelve_bar_blues() {
        let (i, iv, v) = ((57, false), (62, false), (52, false));
        let blues = [i, i, i, i, iv, iv, i, i, v, iv, i, v];
        for lead in [0, 9] {
            let (form, heard) = play(&changes(&blues, 5, lead), 120.0);
            let last = heard.last().unwrap().0.unwrap();
            println!("{:?} {last:?}", form.harmony());
            assert_eq!(last.phrase, 12, "{last:?}");
            assert_eq!((last.top + lead as i64).rem_euclid(48), 0, "{last:?}");
        }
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
            assert!(last.sure[0] > 0.15, "{last:?}");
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

    #[test]
    fn counts_from_where_the_beat_came_in() {
        // Ten seconds and a bit of chords, then the beat, and it takes three
        // bars from there to find the tempo: that's bar 4, not bar 1.
        for (late, kicks_early) in [(12, 0), (10, 0), (13, 0), (12, 1)] {
            let beat = 60.0 / 124.0;
            let intro = 10.3;
            let mut audio: Vec<f32> =
                odd(4, 0, false, 6)[..(intro * RATE as f64) as usize].to_vec();
            audio.iter_mut().for_each(|x| *x *= 0.2);
            let from = audio.len() as f64 / RATE as f64;
            audio.extend(song(124.0, 0, &[2, 2, 2]));
            // A kick or so leading into the 1.
            let first = from - kicks_early as f64 * beat;
            let line = Beat {
                at: from + late as f64 * beat,
                beats: 0.0,
                bpm: 124.0,
            };
            let mut form = Form::new();
            let mut next = 0;
            let mut told = vec![];
            for (i, x) in audio.iter().enumerate() {
                let now = i as f64 / RATE as f64;
                if now >= first + next as f64 * beat {
                    form.kick(now);
                    next += 1;
                }
                form.feed(*x, now, (now >= line.at).then_some(line));
                if let Some(p) = form.place().filter(|_| now > line.at + 9.0 * beat) {
                    let bar = (line.beats_at(now) - p.top as f64 + 0.02) / 4.0;
                    let real = (now - from) / beat / 4.0;
                    told.push((bar - real).rem_euclid(32.0).round() as i64 % 32);
                }
            }
            told.dedup();
            assert_eq!(told, [0], "{late} {kicks_early}");
        }
    }

    #[test]
    fn tells_a_snare_from_a_hat_and_a_stab() {
        let heard = |sound: &dyn Fn(f64, f32) -> f64| {
            let mut form = Form::new();
            let beat = Beat {
                at: 0.0,
                beats: 0.0,
                bpm: 120.0,
            };
            let mut seed = 1u32;
            for i in 0..RATE * 20 {
                let t = i as f64 / RATE as f64;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let hiss = (seed >> 16) as f32 / 32768.0 - 1.0;
                // On 2 and 4, over a hum.
                let into = if (t * 2.0) as u32 % 2 == 1 {
                    t % 0.5
                } else {
                    9.0
                };
                let hum = 0.01 * (std::f64::consts::TAU * 220.0 * t).sin();
                form.feed((sound(into, hiss) + hum) as f32, t, Some(beat));
            }
            form.beats
                .iter()
                .skip(8)
                .map(|b| b.snare)
                .fold(0.0, f32::max)
        };
        let tone = |t: f64, hz: f64| (std::f64::consts::TAU * hz * t).sin();
        let snare = |t: f64, h: f32| {
            0.3 * h as f64 * (-t * 14.0).exp() + 0.3 * tone(t, 190.0) * (-t * 25.0).exp()
        };
        let hat = |t: f64, h: f32| 0.3 * h as f64 * (-t * 90.0).exp();
        let stab = |t: f64, _: f32| 0.2 * (tone(t, 262.0) + tone(t, 330.0)) * (-t * 6.0).exp();
        assert!(heard(&snare) > 10.0, "{}", heard(&snare));
        assert!(heard(&hat) < 3.0, "{}", heard(&hat));
        assert!(heard(&stab) < 3.0, "{}", heard(&stab));
    }

    #[test]
    fn counts_again_when_the_beat_was_wrong() {
        // The tempo's found half a beat out, and put right 20 bars in. Then
        // it's as if it had been right all along; so too if it was half speed.
        let audio = song(124.0, 0, &[1, 2, 1, 3, 1, 2]);
        let right = |from: f64| Beat {
            at: 0.0,
            beats: from,
            bpm: 124.0,
        };
        let half = Beat {
            at: 0.0,
            beats: 0.0,
            bpm: 62.0,
        };
        let (known, _) = play(&audio, 124.0);
        for wrong in [right(0.5), half] {
            let mut form = Form::new();
            let mut slowest = 0.0f64;
            for (i, x) in audio.iter().enumerate() {
                let now = i as f64 / RATE as f64;
                let beat = if now < 39.0 { wrong } else { right(0.0) };
                let began = std::time::Instant::now();
                form.feed(*x, now, Some(beat));
                slowest = slowest.max(began.elapsed().as_secs_f64());
            }
            println!("slowest {:.1} ms", slowest * 1000.0);
            assert_eq!(form.beats.len(), known.beats.len());
            for (a, b) in form.beats.iter().zip(&known.beats).skip(2) {
                assert_eq!(a.n, b.n);
                let off = a.chord.iter().zip(b.chord).map(|(a, b)| (a - b).abs());
                let most = b.chord.iter().copied().fold(1.0, f32::max);
                assert!(off.fold(0.0, f32::max) < 0.2 * most, "{a:?} {b:?}");
            }
            let (a, b) = (form.place().unwrap(), known.place().unwrap());
            assert_eq!((a.top, a.per), (b.top, b.per), "{a:?} {b:?}");
            assert_eq!(form.harmony(), known.harmony());
        }
    }
}
