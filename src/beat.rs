//! Finding the beat in the music: kicks out of the low end, then the tempo
//! and where the beat falls.
//!
//! No hardware here, only samples and times, so it can all be tested with
//! made-up music. The tempo works as biglight's sister looper does it: every
//! candidate is scored by how well the kicks that were actually heard land on
//! its beat, less a small charge per octave away from the tempo expected,
//! which settles the half-or-double question no evidence can.

use std::collections::VecDeque;
use std::f64::consts::TAU;

/// The low end a kick drum lives in, in Hz.
const KICK_LOW: f32 = 38.0;
const KICK_HIGH: f32 = 110.0;
/// Quieter than this (of full scale) is hum, not music.
const SILENCE: f32 = 0.002;
/// Two kicks can't be closer than this, in seconds.
const TOO_SOON: f64 = 0.17;

const SLOWEST: f64 = 65.0;
const FASTEST: f64 = 180.0;
/// How far back kicks count, and how fast they matter less, in seconds.
const MEMORY: f64 = 12.0;
const FADES: f64 = 4.0;
const OCTAVE_PENALTY: f64 = 0.12;
/// How well the kicks must fit a beat (0 to 1) to believe it.
const BELIEVE: f64 = 0.47;
/// How much better another tempo must fit to be considered over this one.
const STICKS: f64 = 0.07;
/// The last few seconds alone show a change of tempo soonest, before the
/// kicks from the old one have faded: how many seconds, how much better
/// another tempo must fit them, and for how long.
const LATELY: f64 = 4.2;
const LATELY_BETTER: f64 = 0.12;
const LATELY_FOR: f64 = 1.5;
/// With nothing else to go on.
const USUAL: f64 = 112.0;

/// A second-order filter (RBJ cookbook, Butterworth).
#[derive(Clone)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(rate: f32, hz: f32, high: bool) -> Self {
        let w = std::f32::consts::TAU * hz / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high {
            ((1.0 + cos) / 2.0, -(1.0 + cos))
        } else {
            ((1.0 - cos) / 2.0, 1.0 - cos)
        };
        Self {
            b: [b0 / a0, b1 / a0, b0 / a0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kick {
    /// Seconds of audio before it.
    pub at: f64,
    /// 0 to 1, against the loudest lately.
    pub strength: f64,
}

/// Picks the kicks out of stereo audio.
pub struct KickFinder {
    rate: f64,
    /// Each side on its own: a balanced lead in a stereo socket has one side
    /// upside down, and adding them would cancel the music out.
    sides: [[Biquad; 3]; 2],
    /// How loud the low end is: up at once, down over about 50 ms.
    loud: f32,
    fall: f32,
    step: usize,
    n: u64,
    /// The last 30 ms of loudness, a value every 5 ms.
    recent: VecDeque<f32>,
    /// The biggest rise lately.
    biggest: f32,
    rising: Option<(f64, f32)>,
    last: f64,
}

impl KickFinder {
    pub fn new(rate: u32) -> Self {
        let r = rate as f32;
        let side = [
            Biquad::new(r, KICK_LOW, true),
            Biquad::new(r, KICK_HIGH, false),
            Biquad::new(r, KICK_HIGH, false),
        ];
        Self {
            rate: rate as f64,
            sides: [side.clone(), side],
            loud: 0.0,
            fall: (-1.0 / (0.05 * r)).exp(),
            step: (rate / 200) as usize,
            n: 0,
            recent: VecDeque::new(),
            biggest: 0.0,
            rising: None,
            last: -1.0,
        }
    }

    /// How loud the low end is now, 0 to 1.
    pub fn level(&self) -> f32 {
        self.loud
    }

    pub fn secs(&self) -> f64 {
        self.n as f64 / self.rate
    }

    /// One moment of left and right, -1 to 1; a kick if one was just heard.
    pub fn feed(&mut self, left: f32, right: f32) -> Option<Kick> {
        let mut low = 0f32;
        for (side, x) in self.sides.iter_mut().zip([left, right]) {
            let y = side.iter_mut().fold(x, |x, f| f.run(x));
            low = low.max(y.abs());
        }
        self.loud = low.max(self.loud * self.fall);
        self.n += 1;
        if !self.n.is_multiple_of(self.step as u64) {
            return None;
        }

        let at = self.secs();
        let floor = self.recent.iter().copied().fold(self.loud, f32::min);
        self.recent.push_back(self.loud);
        if self.recent.len() > 6 {
            self.recent.pop_front();
        }
        let rise = self.loud - floor;
        self.biggest = (self.biggest * 0.9988).max(rise); // forgets over about 4 s

        if let Some((began, most)) = &mut self.rising {
            *most = most.max(rise);
            if at - *began < 0.02 {
                return None;
            }
            let kick = Kick {
                at: *began,
                strength: (*most / self.biggest).clamp(0.0, 1.0) as f64,
            };
            self.last = *began;
            self.rising = None;
            return Some(kick);
        }
        // A jump, not a held bass note's ripple, and a big one for this music.
        if rise > SILENCE
            && rise > self.biggest * 0.35
            && self.loud > floor * 1.7
            && at - self.last > TOO_SOON
        {
            self.rising = Some((at, rise));
        }
        None
    }
}

/// The beat, as a line: `beats` had gone by at `at`, at `bpm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    pub at: f64,
    pub beats: f64,
    pub bpm: f64,
}

impl Beat {
    pub fn beats_at(&self, t: f64) -> f64 {
        self.beats + (t - self.at) * self.bpm / 60.0
    }
}

/// Works out the tempo and the beat from kicks.
pub struct BeatFinder {
    kicks: VecDeque<Kick>,
    /// The tempo to lean towards when several fit: the tapped one, if any.
    pub expect: Option<f64>,
    beat: Option<Beat>,
    /// A tempo that isn't believed yet, and how long it has looked right, in
    /// seconds. Moments when it doesn't only take some of that away.
    maybe: Option<(f64, f64)>,
    /// How long the latest kicks have fitted some other tempo better.
    lost: f64,
}

/// How well the kicks fit a tempo (0 to 1), and where in its beat they fall.
fn fit(kicks: &VecDeque<Kick>, now: f64, bpm: f64) -> (f64, f64) {
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for k in kicks {
        let w = k.strength * ((k.at - now) / FADES).exp();
        let (s, c) = (TAU * (k.at - now) * bpm / 60.0).sin_cos();
        re += w * c;
        im += w * s;
        all += w;
    }
    if all <= 0.0 {
        return (0.0, 0.0);
    }
    (re.hypot(im) / all, im.atan2(re) / TAU)
}

/// How well the kicks explain a tempo: how many are on its beats, on its
/// half beats and on its quarters (drummers don't only play on the beat), a
/// little for leaving no beats empty, so a plain four isn't read as eight, and
/// how well they repeat every four beats, which gives away a kick that mostly
/// dodges the beat.
fn explains(kicks: &VecDeque<Kick>, now: f64, bpm: f64) -> f64 {
    let on = fit(kicks, now, bpm).0;
    let all: f64 = kicks
        .iter()
        .map(|k| k.strength * ((k.at - now) / FADES).exp())
        .sum();
    let filled = (all * on / (FADES * bpm / 60.0)).min(1.0);
    let placed = 0.4 * on
        + 0.35 * fit(kicks, now, bpm * 2.0).0
        + 0.15 * fit(kicks, now, bpm * 4.0).0
        + 0.1 * filled;
    0.65 * placed + 0.35 * repeats(kicks, now, bpm, placed)
}

/// How many kicks also came four beats earlier (0 to 1), leaning on `guess`
/// until there has been time to tell.
fn repeats(kicks: &VecDeque<Kick>, now: f64, bpm: f64, guess: f64) -> f64 {
    let bar = 240.0 / bpm;
    let (mut same, mut all) = (1.5 * guess, 1.5);
    for k in kicks {
        let before = k.at - bar;
        if before < kicks[0].at - 0.03 {
            continue;
        }
        let w = k.strength * ((k.at - now) / FADES).exp();
        let miss = kicks
            .iter()
            .map(|o| (o.at - before).abs())
            .fold(f64::INFINITY, f64::min);
        same += w * (-(miss / 0.025).powi(2)).exp();
        all += w;
    }
    same / all
}

impl BeatFinder {
    pub fn new() -> Self {
        Self {
            kicks: VecDeque::new(),
            expect: None,
            beat: None,
            maybe: None,
            lost: 0.0,
        }
    }

    pub fn beat(&self) -> Option<Beat> {
        self.beat
    }

    /// When the last kick was.
    pub fn last_kick(&self) -> Option<f64> {
        self.kicks.back().map(|k| k.at)
    }

    /// Forget the tempo (not the kicks), to work it out afresh.
    pub fn forget(&mut self) {
        self.beat = None;
        self.maybe = None;
        self.lost = 0.0;
    }

    pub fn kick(&mut self, k: Kick) {
        let now = k.at;
        self.kicks.push_back(k);
        self.kicks.retain(|k| now - k.at < MEMORY);
        let gap = self.kicks.iter().rev().nth(1).map_or(0.0, |k| now - k.at);
        if self.kicks.len() < 6 || now - self.kicks[0].at < 2.5 {
            return;
        }

        let search = |kicks: &VecDeque<Kick>, lo: f64, hi: f64, towards: f64| {
            let steps = ((hi - lo) / 0.2) as usize;
            (0..=steps)
                .map(|i| {
                    let bpm = lo + i as f64 * 0.2;
                    let fits = explains(kicks, now, bpm);
                    (
                        bpm,
                        fits,
                        fits - OCTAVE_PENALTY * (bpm / towards).log2().abs(),
                    )
                })
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .unwrap()
        };
        // A new song may well be slower or faster than this one, so lean
        // halfway back to a usual tempo, or slow ones get read as double.
        let towards = match self.beat {
            Some(b) => (b.bpm * USUAL).sqrt(),
            None => self.expect.unwrap_or(USUAL),
        }
        .clamp(SLOWEST, FASTEST);

        if let Some(beat) = self.beat {
            let lately: VecDeque<Kick> = self
                .kicks
                .iter()
                .copied()
                .filter(|k| now - k.at < LATELY)
                .collect();
            if lately.len() >= 5 && now - lately[0].at > LATELY * 0.7 {
                let (other, fits, _) = search(&lately, SLOWEST, FASTEST, towards);
                let (_, same, _) = search(&lately, beat.bpm * 0.97, beat.bpm * 1.03, beat.bpm);
                if fits > 0.5 && fits > same + LATELY_BETTER {
                    self.lost += gap;
                    if self.lost >= LATELY_FOR {
                        self.kicks = lately;
                        self.lost = 0.0;
                        self.maybe = None;
                        self.place(now, other);
                        return;
                    }
                } else {
                    self.lost = 0.0;
                }
            }
        }
        let (best, fits, _) = search(&self.kicks, SLOWEST, FASTEST, towards);

        if let Some(beat) = self.beat {
            // Following: the same tempo, a touch faster or slower, unless
            // another has clearly fitted better for a while (a new song).
            let (near, near_fits, _) =
                search(&self.kicks, beat.bpm * 0.96, beat.bpm * 1.04, beat.bpm);
            if near_fits > fits - STICKS && near_fits > 0.4 {
                self.doubt(gap);
                let bpm = beat.bpm + (near - beat.bpm) * 0.4;
                self.place(now, bpm);
                return;
            }
        }
        if fits < BELIEVE {
            self.doubt(gap);
            return;
        }
        let wait = if self.beat.is_some() { 3.0 } else { 0.8 };
        match self.maybe {
            Some((bpm, so_far)) if (best / bpm - 1.0).abs() < 0.04 => {
                self.maybe = Some((best, so_far + gap));
                if so_far + gap >= wait {
                    self.maybe = None;
                    self.place(now, best);
                }
            }
            _ => self.maybe = Some((best, 0.0)),
        }
    }

    /// The tempo that's waiting to be believed didn't look right just now.
    fn doubt(&mut self, secs: f64) {
        self.maybe = self
            .maybe
            .map(|(bpm, so_far)| (bpm, so_far - secs))
            .filter(|(_, so_far)| *so_far > 0.0);
    }

    /// The beat at this tempo, on the kicks, counting on from before.
    fn place(&mut self, now: f64, bpm: f64) {
        let into = -fit(&self.kicks, now, bpm).1; // how far into a beat now is
        let count = self.beat.map_or(0.0, |b| b.beats_at(now));
        let beats = (count - into).round() + into;
        self.beat = Some(Beat {
            at: now,
            beats,
            bpm,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;

    /// Made-up music: kicks at these times (seconds), a held bass note that
    /// changes between them, and hats and hiss over the top.
    fn band(kicks: &[f64], secs: f64, gain: f32) -> Vec<f32> {
        let n = (secs * RATE as f64) as usize;
        let mut out = vec![0f32; n];
        let mut seed = 1u32;
        for (i, x) in out.iter_mut().enumerate() {
            let t = i as f64 / RATE as f64;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = (seed >> 16) as f32 / 32768.0 - 1.0;
            let note = [55.0, 65.4, 73.4, 82.4][(t / 0.9) as usize % 4];
            let hat = (-((t * 4.3).fract() * 30.0)).exp() as f32;
            *x = 0.12 * (TAU * note * t).sin() as f32 + hiss * (0.02 + 0.1 * hat);
        }
        for &k in kicks {
            let from = (k * RATE as f64) as usize;
            for i in 0..(RATE as usize / 4) {
                let t = i as f64 / RATE as f64;
                let turns = 52.0 * t + 90.0 / 40.0 * (1.0 - (-40.0 * t).exp());
                if let Some(x) = out.get_mut(from + i) {
                    *x += 0.6 * (-t * 14.0).exp() as f32 * (TAU * turns).sin() as f32;
                }
            }
        }
        out.iter().map(|x| x * gain).collect()
    }

    fn listen(audio: &[f32]) -> (Vec<Kick>, BeatFinder) {
        let mut ear = KickFinder::new(RATE);
        let mut beat = BeatFinder::new();
        let mut kicks = vec![];
        for x in audio {
            if let Some(k) = ear.feed(*x, *x) {
                kicks.push(k);
                beat.kick(k);
            }
        }
        (kicks, beat)
    }

    /// Kick times for a pattern of beats in a bar of four.
    fn pattern(bpm: f64, bar: &[f64], secs: f64) -> Vec<f64> {
        let beat = 60.0 / bpm;
        (0..)
            .flat_map(|b| bar.iter().map(move |x| 0.3 + (b as f64 * 4.0 + x) * beat))
            .take_while(|t| *t < secs - 0.3)
            .collect()
    }

    fn off_beat(beat: Beat, a_beat_at: f64) -> f64 {
        let b = beat.beats_at(a_beat_at);
        (b - b.round()).abs()
    }

    #[test]
    fn hears_every_kick_and_not_the_bass() {
        let at = pattern(100.0, &[0.0, 1.0, 2.0, 3.0], 12.0);
        let (kicks, _) = listen(&band(&at, 12.0, 1.0));
        // The first moments teach it how loud a kick is.
        let heard = kicks.iter().filter(|k| k.at > 1.0 && k.strength > 0.5);
        let real = at.iter().filter(|t| **t > 1.0);
        assert_eq!(heard.clone().count(), real.clone().count());
        for (k, t) in heard.zip(real) {
            assert!((0.0..0.03).contains(&(k.at - t)), "{} for {t}", k.at);
        }
    }

    #[test]
    fn finds_the_tempo_and_the_beat_of_four_on_the_floor() {
        for bpm in [80.0, 95.0, 128.0, 140.0] {
            let at = pattern(bpm, &[0.0, 1.0, 2.0, 3.0], 12.0);
            let (_, found) = listen(&band(&at, 12.0, 1.0));
            let beat = found.beat().expect("a beat");
            assert!((beat.bpm - bpm).abs() < 1.0, "{} for {bpm}", beat.bpm);
            assert!(off_beat(beat, *at.last().unwrap()) < 0.08);
        }
    }

    #[test]
    fn finds_the_tempo_of_a_rock_beat() {
        for (bpm, bar) in [
            (92.0, &[0.0, 2.0, 2.5][..]),
            (118.0, &[0.0, 2.0, 2.5]),
            (105.0, &[0.0, 1.5, 2.0]),
            (124.0, &[0.0, 0.5, 2.0]),
        ] {
            let at = pattern(bpm, bar, 16.0);
            let (_, found) = listen(&band(&at, 16.0, 1.0));
            let beat = found.beat().expect("a beat");
            assert!((beat.bpm - bpm).abs() < 1.5, "{} for {bpm}", beat.bpm);
        }
    }

    #[test]
    fn a_quiet_input_works_as_well() {
        let at = pattern(110.0, &[0.0, 1.0, 2.0, 3.0], 10.0);
        let (_, found) = listen(&band(&at, 10.0, 0.04));
        assert!((found.beat().unwrap().bpm - 110.0).abs() < 1.0);
    }

    #[test]
    fn follows_a_drummer_who_speeds_up() {
        let mut at = vec![0.3];
        while *at.last().unwrap() < 24.0 {
            let t = *at.last().unwrap();
            at.push(t + 60.0 / (110.0 + t * 0.25));
        }
        let (_, found) = listen(&band(&at, 25.0, 1.0));
        let beat = found.beat().unwrap();
        assert!((beat.bpm - 116.0).abs() < 2.0, "{}", beat.bpm);
        assert!(off_beat(beat, at[at.len() - 2]) < 0.15);
    }

    #[test]
    fn keeps_the_tempo_through_a_break_and_takes_a_new_song() {
        let mut at = pattern(100.0, &[0.0, 1.0, 2.0, 3.0], 10.0);
        let (_, found) = listen(&band(&at, 18.0, 1.0));
        assert!((found.beat().unwrap().bpm - 100.0).abs() < 1.0, "held");
        at.extend(
            pattern(136.0, &[0.0, 1.0, 2.0, 3.0], 16.0)
                .iter()
                .map(|t| t + 14.0),
        );
        let (_, found) = listen(&band(&at, 30.0, 1.0));
        assert!((found.beat().unwrap().bpm - 136.0).abs() < 1.5, "new song");
    }

    #[test]
    fn hiss_and_silence_have_no_beat() {
        assert!(listen(&band(&[], 10.0, 1.0)).1.beat().is_none());
        assert!(listen(&vec![0.0; RATE as usize * 5]).1.beat().is_none());
    }

    /// Gaps between kicks (ms) heard from a real dance track at 125 bpm, whose
    /// kick mostly dodges the beat: 3, 6, 2, 2 and 3 sixteenths.
    const DODGING: [u32; 95] = [
        358, 721, 242, 234, 364, 367, 712, 236, 185, 421, 357, 722, 278, 144, 417, 368, 711, 238,
        204, 403, 355, 722, 242, 170, 427, 367, 719, 318, 99, 424, 352, 723, 237, 246, 355, 370,
        715, 235, 182, 421, 357, 722, 287, 127, 426, 365, 722, 234, 218, 382, 357, 725, 236, 175,
        426, 366, 720, 329, 88, 439, 337, 723, 235, 263, 341, 366, 718, 235, 602, 360, 721, 302,
        535, 356, 728, 238, 601, 356, 723, 235, 603, 357, 728, 235, 636, 324, 722, 236, 604, 356,
        728, 234, 605, 369, 708,
    ];

    #[test]
    fn a_kick_that_dodges_the_beat_is_still_followed() {
        // From anywhere in it, afresh or from the wrong tempo.
        for (start, wrong) in (0..40).step_by(5).flat_map(|i| [(i, false), (i, true)]) {
            let mut finder = BeatFinder::new();
            let mut at = 0.0;
            if wrong {
                finder.beat = Some(Beat {
                    at,
                    beats: 0.0,
                    bpm: 156.2,
                });
            }
            for gap in &DODGING[start..] {
                at += *gap as f64 / 1000.0;
                finder.kick(Kick { at, strength: 1.0 });
                if let Some(b) = finder
                    .beat()
                    .filter(|_| at > if wrong { 16.0 } else { 10.0 })
                {
                    assert!(
                        (b.bpm - 125.0).abs() < 2.0,
                        "{} bpm at {at:.1} s, from {start} {wrong}",
                        b.bpm
                    );
                }
            }
            assert!(finder.beat().is_some());
        }
    }

    /// Kick times (from 0) for a named kind of music at a tempo.
    fn tune(kind: usize, bpm: f64, secs: f64) -> Vec<f64> {
        if kind == 3 {
            let mut at = 0.0;
            return DODGING
                .iter()
                .cycle()
                .map(|g| {
                    at += *g as f64 / 1000.0 * 125.0 / bpm;
                    at
                })
                .take_while(|t| *t < secs)
                .collect();
        }
        let bar: &[f64] = [
            &[0.0, 1.0, 2.0, 3.0][..],
            &[0.0, 2.0, 2.5],
            &[0.0, 0.75, 1.5, 2.0, 3.5],
        ][kind];
        pattern(bpm, bar, secs)
    }

    /// Seconds until the new tempo is taken up for good, and what it ends on.
    fn takes_up(kind: usize, from: f64, to: f64) -> (Option<f64>, f64) {
        let mut finder = BeatFinder::new();
        let start = 30.0;
        let mut at: Vec<f64> = tune(kind, from, start);
        at.extend(tune(kind, to, 40.0).iter().map(|t| t + start));
        let mut since = None;
        for (i, t) in at.iter().enumerate() {
            // A few ms of wobble, as heard from real audio.
            let wobble = ((i * 7919) % 11) as f64 / 1000.0 - 0.005;
            finder.kick(Kick {
                at: t + wobble,
                strength: 1.0,
            });
            if *t >= start {
                let right = finder
                    .beat()
                    .is_some_and(|b| (b.bpm / to - 1.0).abs() < 0.012);
                since = if right {
                    since.or(Some(t - start))
                } else {
                    None
                };
            }
        }
        (since, finder.beat().map_or(0.0, |b| b.bpm))
    }

    /// Heard live at 123 bpm, fills, misses and all.
    const BUSY: [u32; 89] = [
        259, 237, 408, 327, 235, 875, 487, 465, 227, 264, 269, 229, 256, 224, 360, 620, 495, 189,
        296, 486, 352, 246, 450, 121, 372, 494, 116, 287, 494, 480, 472, 299, 193, 285, 210, 241,
        248, 355, 619, 500, 187, 296, 511, 168, 174, 220, 253, 251, 232, 309, 183, 626, 489, 208,
        273, 201, 276, 361, 245, 264, 223, 372, 444, 164, 381, 494, 557, 125, 259, 370, 237, 258,
        304, 176, 603, 507, 492, 493, 457, 237, 160, 220, 296, 199, 241, 269, 218, 666, 452,
    ];

    #[test]
    fn takes_up_a_new_tempo_within_seconds() {
        for kind in 0..3 {
            for (from, to) in [
                (125.0, 128.0),
                (125.0, 132.0),
                (125.0, 140.0),
                (125.0, 110.0),
                (125.0, 100.0),
                (90.0, 125.0),
                (100.0, 150.0),
                (140.0, 93.0),
            ] {
                let (secs, end) = takes_up(kind, from, to);
                assert!(
                    secs.is_some_and(|s| s < 6.0),
                    "music {kind}, {from} to {to}: {secs:?}, ending on {end}"
                );
            }
        }
        // A slower song isn't read as twice as fast.
        for (from, to) in [(125.0, 90.0), (123.0, 82.0)] {
            assert!(takes_up(0, from, to).0.is_some_and(|s| s < 6.0));
        }
    }

    #[test]
    fn holds_steady_through_fills_and_missed_kicks() {
        for start in [5, 20, 25] {
            let mut finder = BeatFinder::new();
            let mut at = 0.0;
            for gap in &BUSY[start..] {
                at += *gap as f64 / 1000.0;
                finder.kick(Kick { at, strength: 1.0 });
                if at > 10.0 {
                    let bpm = finder.beat().map_or(0.0, |b| b.bpm);
                    assert!(
                        (bpm - 123.0).abs() < 2.0,
                        "{bpm} at {at:.1} s, from {start}"
                    );
                }
            }
        }
    }
}
