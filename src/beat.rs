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
/// The click of its beater, or the start of its sweep down. A bass note has
/// the low end without this, a hat or a snare this without the low end.
const CLICK_LOW: f32 = 120.0;
const CLICK_HIGH: f32 = 400.0;
/// Quieter than this (of full scale) is hum, not music.
const SILENCE: f32 = 0.002;
/// Two kicks can't be closer than this, in seconds.
const TOO_SOON: f64 = 0.17;

const SLOWEST: f64 = 65.0;
const FASTEST: f64 = 180.0;
/// How far back kicks count, and how fast they matter less, in seconds.
const MEMORY: f64 = 12.0;
const FADES: f64 = 4.0;
/// Onsets a second.
const ONSETS: f64 = 200.0;
/// More kicks to a beat than this is a lot.
const CROWDED: f64 = 1.4;
/// And what each one over that costs a tempo.
const A_CROWD: f64 = 0.2;
const OCTAVE_PENALTY: f64 = 0.12;
/// How well the kicks must fit a beat (0 to 1) to believe it.
const BELIEVE: f64 = 0.47;
/// With no beat yet, this much will do if it stays the best for a while.
const SETTLE: f64 = 0.33;
/// How much better another tempo must fit to be considered over this one.
const STICKS: f64 = 0.07;
/// The last few seconds alone show a change of tempo soonest, before the
/// kicks from the old one have faded: how many seconds, how much better
/// another tempo must fit them, and for how long.
const LATELY: f64 = 4.2;
const LATELY_BARS: f64 = 7.0;
/// The same again for when all of the sound is heard, not only the kicks.
/// Tuned on what ace heard of real dance tracks: bass notes between the
/// kicks, and kicks three sixteenths apart.
const HEARD_BELIEVE: f64 = 0.5;
const HEARD_SETTLE: f64 = 0.45;
const HEARD_STICKS: f64 = 0.05;
const HEARD_BETTER: f64 = 0.2;
const HEARD_FOR: f64 = 2.0;
/// Music that repeats this well each bar leaves no doubt.
const REPEATS_WELL: f64 = 0.6;
const LATELY_BETTER: f64 = 0.12;
const LATELY_FOR: f64 = 1.5;
/// How long the kicks must look better placed on another beat to move there:
/// not long while the tempo is this new, in seconds.
const HOP: f64 = 3.0;
const HOP_NEW: f64 = 1.0;
const NEW: f64 = 8.0;
/// The trained model has to be this sure to be listened to, and leads for this
/// long after, in seconds.
const TOLD_SURE: f64 = 0.7;
const TOLD_FOR: f64 = 8.0;
/// How many times running it has to say the beat's elsewhere, or that it's
/// half or twice as fast.
const TOLD_MOVED: u32 = 2;
const TOLD_OCTAVE: u32 = 5;
/// And that it's half as fast as something already at dancing speed: it tends to
/// lose the off beats in a quiet part, and there and back is worse than either.
const TOLD_HALF: u32 = 20;
const DANCING: std::ops::Range<f64> = 110.0..185.0;
/// This many kicks to each beat it says, and it's half what it should be.
const FOUR_ON_THE_FLOOR: f64 = 1.5;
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
    clicks: [[Biquad; 3]; 2],
    /// How loud the low end is: up at once, down over about 50 ms.
    loud: f32,
    click: f32,
    /// Everything above the click: snares and hats, for how the bar repeats.
    highs: [Biquad; 2],
    high: f32,
    /// How suddenly each of the three got louder just now, against its own
    /// biggest lately, added up.
    before: [VecDeque<f32>; 3],
    most: [f32; 3],
    onset: Option<f32>,
    /// How much the low end alone jumped, over the last 25 ms: a hat over a
    /// held bass note isn't a kick.
    jumps: VecDeque<f32>,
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
        let click = [
            Biquad::new(r, CLICK_LOW, true),
            Biquad::new(r, CLICK_LOW, true),
            Biquad::new(r, CLICK_HIGH, false),
        ];
        Self {
            rate: rate as f64,
            sides: [side.clone(), side],
            clicks: [click.clone(), click],
            loud: 0.0,
            click: 0.0,
            highs: [
                Biquad::new(r, CLICK_HIGH, true),
                Biquad::new(r, CLICK_HIGH, true),
            ],
            high: 0.0,
            before: Default::default(),
            most: [0.0; 3],
            onset: None,
            jumps: VecDeque::new(),
            fall: (-1.0 / (0.05 * r)).exp(),
            step: (rate / 200) as usize,
            n: 0,
            recent: VecDeque::new(),
            biggest: 0.0,
            rising: None,
            last: -1.0,
        }
    }

    /// How much started just now, for the beat finder; every 5 ms.
    pub fn onset(&mut self) -> Option<f32> {
        self.onset.take()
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
        let mut click = 0f32;
        for (side, x) in self.clicks.iter_mut().zip([left, right]) {
            let y = side.iter_mut().fold(x, |x, f| f.run(x));
            click = click.max(y.abs());
        }
        self.click = click.max(self.click * self.fall);
        // One side will do.
        let high = self.highs.iter_mut().fold(left, |x, f| f.run(x)).abs();
        self.high = high.max(self.high * self.fall);
        self.n += 1;
        if !self.n.is_multiple_of(self.step as u64) {
            return None;
        }

        let mut onset = 0.0;
        for (i, v) in [self.loud, self.click, self.high].into_iter().enumerate() {
            let before = &mut self.before[i];
            let rise = v - before.iter().copied().fold(v, f32::min);
            before.push_back(v);
            if before.len() > 3 {
                before.pop_front();
            }
            self.most[i] = (self.most[i] * 0.9988).max(rise);
            if i == 0 {
                self.jumps.push_back(rise / self.most[0].max(SILENCE));
                if self.jumps.len() > 5 {
                    self.jumps.pop_front();
                }
            }
            if rise > SILENCE * 0.2 {
                onset += rise / self.most[i];
            }
        }
        self.onset = Some(onset);

        let at = self.secs();
        // Both at once, or it isn't a kick.
        let hit = (self.loud * self.click).sqrt();
        let floor = self.recent.iter().copied().fold(hit, f32::min);
        self.recent.push_back(hit);
        if self.recent.len() > 6 {
            self.recent.pop_front();
        }
        let rise = hit - floor;
        self.biggest = (self.biggest * 0.9997).max(rise); // forgets over about 15 s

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
            && hit > floor * 1.7
            && self.jumps.iter().any(|j| *j > 0.2)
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
    /// Everything that started, kick or not, every 5 ms up to now.
    onsets: VecDeque<f32>,
    /// The tempo to lean towards when several fit: the tapped one, if any.
    pub expect: Option<f64>,
    beat: Option<Beat>,
    /// A tempo that isn't believed yet, and how long it has looked right, in
    /// seconds. Moments when it doesn't only take some of that away.
    maybe: Option<(f64, f64)>,
    /// How long the latest kicks have fitted some other tempo better.
    lost: f64,
    /// Since when the kicks have looked better placed on another beat.
    hop: Option<f64>,
    /// When this tempo was settled on.
    since: f64,
    /// When the trained model last had its say.
    told: Option<f64>,
    /// What it has been saying instead of this, and how many times running.
    instead: Option<(Beat, u32)>,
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
fn explains(kicks: &VecDeque<Kick>, now: f64, bpm: f64, bars: Option<&(Bars, f64)>) -> f64 {
    let on = fit(kicks, now, bpm).0;
    let all: f64 = kicks
        .iter()
        .map(|k| k.strength * ((k.at - now) / FADES).exp())
        .sum();
    let filled = (all * on / (FADES * bpm / 60.0)).min(1.0);
    // Two kicks to every beat is really twice as fast.
    let count: f64 = kicks.iter().map(|k| ((k.at - now) / FADES).exp()).sum();
    let fades = FADES * (1.0 - ((kicks[0].at - now) / FADES).exp()).max(0.1);
    let crowd = (count / (fades * bpm / 60.0) - CROWDED).clamp(0.0, 0.6) * A_CROWD;
    let placed = 0.4 * on
        + 0.35 * fit(kicks, now, bpm * 2.0).0
        + 0.15 * fit(kicks, now, bpm * 4.0).0
        + 0.1 * filled;
    // The whole sound repeating each bar says more than the kicks alone: three
    // sixteenths at a time look like a faster beat until the bar comes round.
    if let Some((bars, best)) = bars.filter(|(_, best)| *best > 0.1) {
        if let Some(repeat) = bars.at(bpm) {
            let empty = 0.05 * (1.0 - filled);
            return 0.45 * placed - empty - crowd + 0.55 * repeat / best.max(REPEATS_WELL);
        }
    }
    0.65 * placed + 0.35 * repeats(kicks, now, bpm, placed) - crowd
}

/// How well the last so many seconds of music repeat after each length of bar.
struct Bars {
    /// By how many onsets later, 1 for the best there is.
    repeats: Vec<f64>,
}

impl Bars {
    fn new(onsets: &VecDeque<f32>, secs: f64) -> Option<Self> {
        let n = onsets.len().min((secs * ONSETS) as usize);
        if (n as f64) < 3.5 * ONSETS {
            return None;
        }
        // Blurred a little: nobody plays to 5 ms.
        let raw: Vec<f32> = onsets.iter().skip(onsets.len() - n).copied().collect();
        let mut x: Vec<f32> = (0..n)
            .map(|i| {
                let at = |d: isize| raw[(i as isize + d).clamp(0, n as isize - 1) as usize];
                at(0) + 0.6 * (at(-1) + at(1)) + 0.25 * (at(-2) + at(2))
            })
            .collect();
        let mean = x.iter().sum::<f32>() / n as f32;
        x.iter_mut().for_each(|v| *v -= mean);
        let power = x.iter().map(|v| v * v).sum::<f32>() / n as f32;
        if power <= 1e-6 {
            return None;
        }
        // Needs a second and a half of overlap to mean anything.
        let longest = n - (1.5 * ONSETS) as usize;
        let after = |lag: usize| -> f64 {
            let sum: f32 = x[lag..].iter().zip(&x).map(|(a, b)| a * b).sum();
            (sum / (n - lag) as f32 / power) as f64
        };
        let shortest = (240.0 / FASTEST * ONSETS) as usize - 2;
        let mut repeats = vec![0.0; longest];
        for (lag, r) in repeats.iter_mut().enumerate().skip(shortest) {
            *r = after(lag).max(0.0);
        }
        Some(Self { repeats })
    }

    /// 0 to about 1; none if this bar is too long to tell yet.
    fn at(&self, bpm: f64) -> Option<f64> {
        let near = |bars: f64| {
            let lag = (240.0 / bpm * bars * ONSETS).round() as usize;
            let around = self.repeats.get(lag - 1..=lag + 1)?;
            Some(around.iter().copied().fold(0.0, f64::max))
        };
        let one = near(1.0)?;
        Some(near(2.0).map_or(one, |two| (one + two) / 2.0))
    }

    fn best(&self) -> f64 {
        (0..)
            .map(|i| SLOWEST + i as f64 * 0.4)
            .take_while(|bpm| *bpm <= FASTEST)
            .filter_map(|bpm| self.at(bpm))
            .fold(0.0, f64::max)
    }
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
            onsets: VecDeque::new(),
            expect: None,
            beat: None,
            maybe: None,
            lost: 0.0,
            hop: None,
            since: 0.0,
            told: None,
            instead: None,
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
        self.hop = None;
        self.told = None;
        self.instead = None;
    }

    /// Whether the trained model has the lead, rather than the kicks.
    pub fn led(&self, now: f64) -> bool {
        self.told.is_some_and(|t| now - t < TOLD_FOR)
    }

    /// Where the trained model says the beat is, and how sure it is. The kicks
    /// still say exactly when.
    pub fn tell(&mut self, said: Beat, sure: f64, now: f64) {
        if sure < TOLD_SURE {
            return;
        }
        // Half or twice as fast, if that's what was tapped, or it's silly.
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 0.04;
        let times = [0.5, 2.0].into_iter().find(|times| {
            let bpm = said.bpm * times;
            let tapped = self.expect.is_some_and(|e| near(bpm, e));
            tapped || !(55.0..=200.0).contains(&said.bpm) && (55.0..=200.0).contains(&bpm)
        });
        // A kick on every half beat is four on the floor, twice as fast.
        let lately = self.kicks.iter().filter(|k| now - k.at < 8.0).count() as f64;
        let four = said.bpm < 90.0 && lately / (8.0 * said.bpm / 60.0) > FOUR_ON_THE_FLOOR;
        let times = times.unwrap_or(if four { 2.0 } else { 1.0 });
        let mut said = Beat {
            bpm: said.bpm * times,
            beats: said.beats * times,
            ..said
        };
        if let Some(b) = self.beat.filter(|_| times == 0.5) {
            // Every other one: the ones there are already, if it's the same.
            let off = said.beats_at(now) - b.beats_at(now);
            if (off - off.round()).abs() > 0.25 {
                said.beats += 0.5;
            }
        }
        // The middle of the kicks that are there.
        let (mut by, mut all) = (0.0, 0.0);
        for k in &self.kicks {
            let off = said.beats_at(k.at);
            let off = off - off.round();
            if off.abs() < 0.12 {
                let w = k.strength * ((k.at - now) / FADES).exp();
                by += w * off;
                all += w;
            }
        }
        if all > 1.0 {
            said.beats -= by / all;
        }
        let off = |b: Beat| {
            let off = said.beats_at(now) - b.beats_at(now);
            off - off.round()
        };
        if let Some(b) = self.beat {
            let same = near(said.bpm, b.bpm);
            if same && off(b).abs() < 0.12 {
                self.instead = None;
                self.told = Some(now);
                self.beat = Some(Beat {
                    at: now,
                    beats: b.beats_at(now) + off(b) * 0.5,
                    bpm: b.bpm + (said.bpm - b.bpm) * 0.4,
                });
                return;
            }
            let times = match self.instead {
                Some((was, n)) if near(was.bpm, said.bpm) && off(was).abs() < 0.15 => n + 1,
                _ => 1,
            };
            self.instead = Some((said, times));
            let tapped = self.expect.is_some_and(|e| near(said.bpm, e));
            let needs = if near(said.bpm, b.bpm * 2.0) {
                TOLD_OCTAVE
            } else if !near(said.bpm, b.bpm / 2.0) {
                TOLD_MOVED
            } else if DANCING.contains(&b.bpm) && !tapped {
                TOLD_HALF
            } else {
                TOLD_OCTAVE
            };
            if times < needs {
                return;
            }
            tracing::info!("the beat is {:.0} bpm, not {:.0}", said.bpm, b.bpm);
        }
        let count = self.beat.map_or(0.0, |b| b.beats_at(now));
        let into = said.beats_at(now);
        self.beat = Some(Beat {
            at: now,
            beats: (count - into).round() + into,
            bpm: said.bpm,
        });
        self.since = now;
        self.told = Some(now);
        self.instead = None;
        self.maybe = None;
        self.lost = 0.0;
        self.hop = None;
    }

    /// What `KickFinder::onset` gave.
    pub fn hear(&mut self, onset: f32) {
        self.onsets.push_back(onset);
        if self.onsets.len() > (MEMORY * ONSETS) as usize {
            self.onsets.pop_front();
        }
    }

    pub fn kick(&mut self, k: Kick) {
        let now = k.at;
        self.kicks.push_back(k);
        self.kicks.retain(|k| now - k.at < MEMORY);
        if self.led(now) {
            self.maybe = None;
            self.lost = 0.0;
            self.hop = None;
            return;
        }
        let gap = self.kicks.iter().rev().nth(1).map_or(0.0, |k| now - k.at);
        if self.kicks.len() < 6 || now - self.kicks[0].at < 2.5 {
            return;
        }

        let bars = |secs: f64| {
            Bars::new(&self.onsets, secs).map(|b| {
                let best = b.best();
                (b, best)
            })
        };
        let all_bars = bars(MEMORY);
        // Hearing all of the music, or only told of the kicks.
        let whole = all_bars.is_some();
        let search =
            |kicks: &VecDeque<Kick>, bars: Option<&(Bars, f64)>, lo: f64, hi: f64, towards: f64| {
                let steps = ((hi - lo) / 0.2) as usize;
                (0..=steps)
                    .map(|i| {
                        let bpm = lo + i as f64 * 0.2;
                        let fits = explains(kicks, now, bpm, bars);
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
                let bars = bars(LATELY_BARS);
                let bars = bars.as_ref();
                let (other, fits, _) = search(&lately, bars, SLOWEST, FASTEST, towards);
                let (_, same, _) =
                    search(&lately, bars, beat.bpm * 0.97, beat.bpm * 1.03, beat.bpm);
                if fits > 0.5 && fits > same + if whole { HEARD_BETTER } else { LATELY_BETTER } {
                    self.lost += gap;
                    if self.lost >= if whole { HEARD_FOR } else { LATELY_FOR } {
                        self.kicks = lately;
                        let old = self.onsets.len().saturating_sub((LATELY * ONSETS) as usize);
                        self.onsets.drain(..old);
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
        let (best, fits, _) = search(&self.kicks, all_bars.as_ref(), SLOWEST, FASTEST, towards);

        if let Some(beat) = self.beat {
            // Following: the same tempo, a touch faster or slower, unless
            // another has clearly fitted better for a while (a new song).
            let (near, near_fits, _) = search(
                &self.kicks,
                all_bars.as_ref(),
                beat.bpm * 0.96,
                beat.bpm * 1.04,
                beat.bpm,
            );
            if near_fits > fits - (if whole { HEARD_STICKS } else { STICKS }) && near_fits > 0.4 {
                self.doubt(gap);
                let bpm = beat.bpm + (near - beat.bpm) * 0.4;
                self.place(now, bpm);
                return;
            }
        }
        if fits
            < if self.beat.is_some() {
                if whole {
                    HEARD_BELIEVE
                } else {
                    BELIEVE
                }
            } else if whole {
                HEARD_SETTLE
            } else {
                SETTLE
            }
        {
            self.doubt(gap);
            return;
        }
        let wait = if self.beat.is_none() && fits >= BELIEVE {
            0.8
        } else {
            3.0
        };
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
        let count = self.beat.map_or(0.0, |b| b.beats_at(now));
        // Where it was, unless somewhere else has clearly more kicks: a busy
        // bar shouldn't have it hopping about.
        let was = (now, count);
        let score = |phase: f64, same: bool| {
            let mut near = 0.0;
            for k in &self.kicks {
                let w = k.strength * ((k.at - now) / FADES).exp();
                let off = (k.at - now) * bpm / 60.0 + phase;
                let off = off - off.round();
                // Right on some kicks, and with the others about it.
                near += w * (0.8 * (-(off / 0.07).powi(2)).exp() + 0.5 * (TAU * off).cos());
            }
            near * if same { 1.25 } else { 1.0 }
        };
        let (mut into, _) = (0..48)
            .map(|i| {
                let phase = i as f64 / 48.0;
                let from = phase - was.1;
                let same = self.beat.is_some() && (from - from.round()).abs() < 0.07;
                (phase, score(phase, same))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        // Counting on steadily matters more than chasing a busy bar, or bars
        // and sections can't be counted: elsewhere has to stay better a while.
        if let Some(b) = self.beat {
            let from = into - count;
            let far = (from - from.round()).abs() > 0.12;
            let same_song = (bpm / b.bpm - 1.0).abs() < 0.03;
            if !far {
                self.hop = None;
            } else if same_song
                && now - *self.hop.get_or_insert(now)
                    < if now - self.since < NEW { HOP_NEW } else { HOP }
            {
                into = count - count.floor();
            } else {
                self.hop = None;
            }
        }
        if self.beat.is_none_or(|b| (bpm / b.bpm - 1.0).abs() >= 0.03) {
            self.since = now;
        }
        // Then the middle of the kicks that are there.
        let (mut by, mut all) = (0.0, 0.0);
        for k in &self.kicks {
            let off = (k.at - now) * bpm / 60.0 + into;
            let off = off - off.round();
            if off.abs() < 0.1 {
                let w = k.strength * ((k.at - now) / FADES).exp();
                by += w * off;
                all += w;
            }
        }
        if all > 0.0 {
            into -= by / all;
        }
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
            let kick = ear.feed(*x, *x);
            if let Some(o) = ear.onset() {
                beat.hear(o);
            }
            if let Some(k) = kick {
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
    fn takes_up_a_new_tempo_from_real_sound() {
        let mut slow = vec![];
        for kind in 0..4 {
            for (from, to) in [
                (125.0, 132.0),
                (125.0, 104.0),
                (100.0, 128.0),
                (128.0, 90.0),
            ] {
                let mut at: Vec<f64> = tune(kind, from, 14.0);
                at.extend(tune(kind, to, 14.0).iter().map(|t| t + 14.0));
                let audio = band(&at, 28.0, 1.0);
                let mut ear = KickFinder::new(RATE);
                let mut beat = BeatFinder::new();
                let mut since = None;
                for x in audio {
                    let kick = ear.feed(x, x);
                    if let Some(o) = ear.onset() {
                        beat.hear(o);
                    }
                    if let Some(k) = kick {
                        beat.kick(k);
                        if k.at > 14.0 {
                            let right =
                                beat.beat().is_some_and(|b| (b.bpm / to - 1.0).abs() < 0.02);
                            since = if right {
                                since.or(Some(k.at - 14.0))
                            } else {
                                None
                            };
                        }
                    }
                }
                if since.is_none_or(|s| s > 10.0) {
                    slow.push((kind, from, to, since));
                }
            }
        }
        assert!(slow.len() <= 1, "{slow:?}");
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

    #[test]
    fn a_kick_that_dodges_the_beat_is_not_half_as_fast() {
        // As ace heard it at 140: runs of kicks a beat apart, each run three
        // quarters of a beat after the last.
        let at = pattern(140.0, &[0.0, 1.0, 1.75, 2.75, 3.5], 40.0);
        let (_, beat) = listen(&band(&at, 40.0, 1.0));
        let bpm = beat.beat().unwrap().bpm;
        assert!((bpm - 140.0).abs() < 2.0, "{bpm}");
    }
}
