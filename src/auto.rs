//! Auto: runs the lights by itself, from what the music is doing.
//!
//! It keeps track of where the song is (silence, a breakdown with no kick, a
//! quiet part, a groove, or going hard) and which bar of the section it's on,
//! so changes land where a person would put them: something small every 8
//! bars, more at 16, a whole new scene at 32. Unsure where the long sections
//! start, it sticks to small ones. A kick coming back after a breakdown is a
//! drop. Major keys get the warm colours, minor the cool ones. No strobe:
//! that stays a person's choice.

use std::collections::VecDeque;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::color::Rgb;
use crate::driver::{Match, Registry};
use crate::engine::kind_key;
use crate::listen::Ear;
use crate::parts::Part;
use crate::show::{Area, Effect, Fixture, Height, Layer, Look, Motion};

/// Quieter than this is nothing playing, whatever came before.
const SILENT: f32 = 0.002;
/// So is this much of how loud it has been.
const SILENT_PART: f32 = 0.05;
/// How long before it counts: longer than the gap between two staccato beats.
const SILENT_FOR: f32 = 0.4;
/// Longer when it has only just started: intros have gaps in them.
const STARTING: f32 = 10.0;
const SILENT_STARTING: f32 = 1.5;

/// This much quieter than the song usually is (dB) is a quiet part, until
/// it's this near again.
const LULL: f32 = -4.0;
const LULL_OVER: f32 = -2.0;
/// This many times louder than usual is going big, till it's back to this.
/// Everything at once is only exciting when it's rare.
const BIG: f32 = 1.25;
const BIG_OVER: f32 = 1.1;
/// Bars it can last, a chorus too, and at least between one and the next.
const BIG_BARS: f32 = 15.0;
/// Seconds before it knows what usual is.
const SETTLED: f32 = 30.0;
/// The mood goes by the last couple of bars, not the last beat (seconds).
const MOOD_OVER: f32 = 4.0;
/// Bars a quiet part, or not one, lasts at least.
const MOOD_BARS: f32 = 8.0;
/// Bars between one change and the next.
const APART: f32 = 6.0;
/// A stop shorter than this (seconds), or a breakdown (bars), is part of the
/// tune: go back to how it was. It takes a bar and a half to call it one.
const SHORT_STOP: f32 = 4.0;
const SHORT_BREAK: f32 = 2.5;
/// Bars a mood asked for lasts, and how long a stop (seconds) ends it early.
const ASKED_BARS: i64 = 8;
const ASKED_STOP: f32 = 2.0;
/// How much like a build it must sound, and how little for it to have come to
/// nothing.
const BUILDING: f32 = 0.45;
const NOT_BUILDING: f32 = 0.1;
/// Bars a build lasts at most, and how often it steps up.
/// A shorter one is only a fill. It's a bar or two old when it's noticed.
const BUILD_LEAST: f32 = 1.5;
const BUILD_BARS: f32 = 20.0;
/// And this many before winding up for it, so most fills go by unnoticed.
const BUILD_SURE: f32 = 1.0;
const BUILD_STEP: f32 = 2.0;
/// How much of its usual low end is back when it drops.
const BASS_BACK: f32 = 0.7;
/// Bars the movers stay on whoever's singing, or off, at least.
const VOICE_BARS: f32 = 4.0;
/// Bars into a section it's still worth changing for it.
const LATE_BARS: u32 = 6;
/// How clear a section start must be to go by.
const SURE: f32 = 0.15;

/// Which palettes suit a major key, and a minor one.
const WARM: [usize; 5] = [1, 3, 4, 6, 7];
const COOL: [usize; 5] = [0, 2, 4, 5, 7];
const PALETTES: [&[&str]; 8] = [
    &["#1b3dff", "#8a2cff", "#ff00ff"],
    &["#ff1a1a", "#ff5a14", "#ffd000"],
    &["#00c8ff", "#1b3dff", "#ffffff"],
    &["#14ff4a", "#00ffc8", "#1b3dff"],
    &["#ff00ff", "#ff1a1a", "#1b3dff"],
    &["#8a2cff", "#00c8ff", "#14ff4a"],
    &["#ff5a14", "#ff00ff", "#8a2cff"],
    &["#1b3dff", "#ffffff", "#ff1a1a"],
];
/// For lights with none of a palette's colours, and for silence.
const BLUE: &str = "#1b3dff";

const CALM_MOVES: [Motion; 3] = [Motion::Roam, Motion::Wave, Motion::Sweep];
const MOVES: [Motion; 5] = [
    Motion::Eight,
    Motion::Wave,
    Motion::Circle,
    Motion::Sweep,
    Motion::Fan,
];
/// What the lights that stay put do; the movers are busy moving.
const GROOVES: [Effect; 3] = [Effect::Fade, Effect::Chase, Effect::Pulse];
const HARD: [Effect; 3] = [Effect::Chase, Effect::Sparkle, Effect::Rainbow];
const SHAPES: [Option<&str>; 6] = [
    None,
    Some("Shape 2"),
    Some("Shape 4"),
    Some("Shape 1"),
    Some("Shape 6"),
    Some("Shape 3"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    /// Nothing playing.
    #[default]
    Silent,
    /// Music, but no kick.
    Breakdown,
    /// The bass has gone and the rest is winding up: a drop's coming.
    Build,
    /// A kick, but quieter than the song has been.
    Lull,
    Groove,
    Big,
}

/// What it's thinking, for the phones.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Thinking {
    pub on: bool,
    pub mood: Mood,
    /// The mood is one somebody asked for.
    pub asked: bool,
    /// Bars until something changes.
    pub next: u32,
    /// What it means to do then.
    pub plan: Option<String>,
    /// Which beat of the bar and bar of the section (1 to 32).
    pub beat: Option<u32>,
    pub bar: Option<u32>,
    /// Beats in a bar.
    pub per: u32,
    /// Bars in a phrase: 8, or 12 for a blues.
    pub phrase: u32,
    /// How sure it is of the 1, and of where 8, 16 and 32 bars start.
    pub sure: Option<[f32; 4]>,
    /// The last few things it did: how many seconds ago, and why.
    pub why: Vec<(f32, String)>,
}

/// Somebody said this is the 1: count from there, not from what it hears.
#[derive(Debug, Clone, Copy)]
struct Told {
    /// Beats in a bar.
    per: u32,
    /// The tempo then. If that turns out wrong, so is the count.
    bpm: Option<f64>,
    /// Still holding the mood they asked for.
    holding: bool,
    /// There has been music since.
    heard: bool,
    /// Nobody said so: it heard a section had begun.
    by_ear: bool,
}

/// What makes one scene differ from another.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Scene {
    palette: usize,
    moves: usize,
    effect: usize,
    shape: usize,
    cast: usize,
}

/// Which lights do the work. All of them all the time is only busy, and leaves
/// nothing for the chorus.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Cast {
    #[default]
    All,
    /// The rest are dark.
    MoversOnly,
    /// The rest hold a low, still colour.
    MoversLead,
    /// The movers drift about, low.
    MoversRest,
}

/// Bars the movers can have to themselves, and be the only ones doing anything.
const MOVERS_ONLY: f32 = 8.0;
const MOVERS_LEAD: f32 = 16.0;
/// About how long they take it easy while the others do the work: until the
/// next change after half of this.
const MOVERS_REST: f32 = 8.0;

/// How often each comes up, outside the big parts: those get everything.
const CASTS: [Cast; 6] = [
    Cast::MoversLead,
    Cast::MoversOnly,
    Cast::All,
    Cast::MoversLead,
    Cast::MoversRest,
    Cast::MoversOnly,
];

enum Size {
    Small,
    Colours,
    Scene,
}

#[derive(Debug, Clone, Default)]
pub struct Auto {
    pub on: bool,
    mood: Mood,
    /// Just told this is the 1, perhaps with a mood, and the count since.
    asked: Option<Option<Mood>>,
    told: Option<Told>,
    /// Beats, as of the last moment.
    beats: f64,
    /// Nothing shown yet.
    fresh: bool,
    quiet_for: f32,
    sound_for: f32,
    /// Seconds since the music came on.
    awake: f32,
    /// Kicks in a row, and the last one's number.
    run: u32,
    kicks: u32,
    /// How loud it is over a few seconds, and over half a minute.
    now: f32,
    usual: f32,
    /// The beat this phrase began on.
    start: f64,
    bar: i64,
    /// Bars in a phrase.
    phrase: i64,
    /// Which bar of the longest section it is, going by where the sections start.
    in_form: Option<i64>,
    /// Seconds since something changed, and since the mood did.
    held: f32,
    /// And since it went big, or stopped being.
    big_for: f32,
    was_big: bool,
    mood_for: f32,
    /// Loudness against usual, over a couple of bars.
    level: f32,
    /// The mood and colours to go back to after a short gap in the kick, and
    /// after a short stop.
    before: (Mood, usize),
    stopped: (Mood, usize),
    /// The low end over the last moment, and as it usually is.
    low: (f32, f32),
    /// The last turn to something new it has seen to.
    turn: Option<u32>,
    /// Seconds it has sounded like a build.
    building: f32,
    /// How far a build has got.
    step: usize,
    /// The movers are on whoever's singing, and bars since that changed.
    voice: bool,
    voice_for: f32,
    /// Bars since everything changed.
    scene_for: i64,
    major: f32,
    had_tempo: bool,
    palette: usize,
    moves: usize,
    effect: usize,
    shape: usize,
    /// Which small change it made last.
    small: usize,
    /// The part of the song it's in, and the scene each one began with.
    part: Option<usize>,
    /// Where it's up to in the casts.
    cast: usize,
    /// Bars the movers have been doing all the work.
    movers_for: f32,
    /// Bars they've been taking it easy.
    rest_for: f32,
    scenes: Vec<(usize, Scene)>,
    why: VecDeque<(f32, String)>,
    seed: u32,
}

impl Auto {
    pub fn start(seed: u32) -> Self {
        Self {
            on: true,
            fresh: true,
            seed: seed | 1,
            phrase: 8,
            ..Self::default()
        }
    }

    /// Call the beat nearest now the 1, and go to this mood, or with none back
    /// to going by the music.
    pub fn ask(&mut self, mood: Option<Mood>) {
        self.asked = Some(mood);
    }

    /// Beats in a bar, by its own count.
    fn per(&self) -> f64 {
        self.told.map_or(4.0, |c| c.per as f64)
    }

    /// Which bar it is by its own count.
    fn own_bar(&self) -> i64 {
        ((self.beats - self.start + 0.02) / self.per()).floor() as i64
    }

    /// Works with Auto off too: the ear never stops.
    pub fn thinking(&self, ear: &Ear, t: f32) -> Thinking {
        let playing = ear.sound > SILENT;
        let place = ear.beat.zip(ear.place).filter(|_| playing);
        let into = place.map(|(b, p)| {
            (b.beats_at(t as f64) - p.top as f64 + 0.02)
                .floor()
                .rem_euclid((4 * p.phrase * p.per) as f64) as u32
        });
        let per = place.map_or(4, |(_, p)| p.per);
        let phrase = self.phrase.max(1);
        let told = self.told.filter(|_| self.on);
        let (into, per) = match told {
            Some(c) => {
                let into = (self.beats - self.start + 0.02).max(0.0) as i64;
                let all = 4 * phrase * c.per as i64;
                (Some((into % all) as u32), c.per)
            }
            None => (into, per),
        };
        let asked = told.is_some_and(|c| c.holding);
        let sure = place.map(|(_, p)| [p.bar_sure, p.sure[0], p.sure[1], p.sure[2]]);
        let bar = self.in_form.unwrap_or(self.bar);
        let next = phrase - bar.rem_euclid(phrase);
        let plan = (self.on && self.mood != Mood::Silent).then(|| {
            if asked {
                let left = (ASKED_BARS - self.bar).max(1);
                let how = match self.mood {
                    Mood::Big => "hard",
                    Mood::Lull => "soft",
                    _ => "mid",
                };
                let bars = if left == 1 { "bar" } else { "bars" };
                return format!("Going {how} for {left} more {bars}");
            }
            let sure = place
                .filter(|_| told.is_none())
                .map_or([1.0; 3], |(_, p)| p.sure);
            let what = match self.size(bar + next, next, sure) {
                Size::Scene => "Whole new scene",
                Size::Colours => "New colours and movement",
                Size::Small => "Small change",
            };
            format!(
                "{what} in {next} {}",
                if next == 1 { "bar" } else { "bars" }
            )
        });
        Thinking {
            on: self.on,
            mood: self.mood,
            asked,
            next: next as u32,
            plan,
            beat: into.map(|b| b % per + 1),
            bar: into.map(|b| b / per + 1),
            per,
            phrase: phrase as u32,
            sure,
            why: self.why.iter().map(|(at, w)| (t - at, w.clone())).collect(),
        }
    }

    /// How much to change on this bar, `later` bars from now.
    fn size(&self, bar: i64, later: i64, sure: [f32; 3]) -> Size {
        // Knowing the parts of the song, the big changes wait for those.
        if self.scenes.len() > 1 {
            Size::Small
        } else if bar % (4 * self.phrase) == 0 && sure[2] > SURE {
            Size::Scene
        } else if bar % (2 * self.phrase) == 0 && sure[1] > SURE || self.scene_for + later >= 40 {
            Size::Colours
        } else {
            Size::Small
        }
    }

    fn note(&mut self, t: f32, why: &str) {
        // Kept in the box's log too, to go over afterwards.
        tracing::info!("{:?}, bar {}: {why}", self.mood, self.bar + 1);
        self.why.push_front((t, why.into()));
        self.why.truncate(4);
    }

    /// Another of `n`, never the same again.
    fn other(&mut self, was: usize, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (was % n + 1 + self.seed as usize % (n - 1)) % n
    }

    fn new_palette(&mut self) {
        let suits: &[usize] = match self.major {
            m if m > 0.2 => &WARM,
            m if m < -0.2 => &COOL,
            _ => &[0, 1, 2, 3, 4, 5, 6, 7],
        };
        let was = suits.iter().position(|p| *p == self.palette).unwrap_or(0);
        self.palette = suits[self.other(was, suits.len())];
    }

    /// Which lights are doing the work.
    fn working(&self) -> Cast {
        match self.mood {
            Mood::Silent | Mood::Big | Mood::Build => Cast::All,
            _ => CASTS[self.cast % CASTS.len()],
        }
    }

    /// Others to do the work. Never the movers alone twice running.
    fn new_cast(&mut self) {
        let movers = matches!(self.working(), Cast::MoversOnly | Cast::MoversLead);
        self.cast = self.other(self.cast, CASTS.len());
        while movers && matches!(CASTS[self.cast], Cast::MoversOnly | Cast::MoversLead) {
            self.cast = (self.cast + 1) % CASTS.len();
        }
    }

    fn scene(&self) -> Scene {
        Scene {
            palette: self.palette,
            moves: self.moves,
            effect: self.effect,
            shape: self.shape,
            cast: self.cast,
        }
    }

    /// Into another part of the song: how it looked last time, or a new scene.
    fn enter(&mut self, part: &Part) -> String {
        let name = match part.kind {
            Some("chorus") => "the chorus".to_string(),
            Some("verse") => "the verse".to_string(),
            _ => format!("part {}", part.name),
        };
        self.part = Some(part.id);
        if let Some((_, was)) = self.scenes.iter().find(|s| s.0 == part.id) {
            Scene {
                palette: self.palette,
                moves: self.moves,
                effect: self.effect,
                shape: self.shape,
                cast: self.cast,
            } = *was;
            self.scene_for = 0;
            return format!("Back to {name}: its look again");
        }
        self.new_scene();
        self.scenes.push((part.id, self.scene()));
        format!("Into {name}: whole new scene")
    }

    /// A section began `bars` before this one: count from there, unless that's
    /// where one was expected anyway, or somebody has said where the 1 is.
    fn count_from(&mut self, ear: &Ear, t: f32, bars: u32) {
        if self.told.is_some_and(|c| !c.by_ear) {
            return;
        }
        let Some((beat, place)) = ear.beat.zip(ear.place) else {
            return;
        };
        let per = place.per as f64;
        let into = beat.beats_at(t as f64) - place.top as f64 + 0.02;
        let phrase = place.phrase as i64;
        let off = ((into / per).floor() as i64 - bars as i64).rem_euclid(phrase);
        if place.sure[0] > SURE && (off <= 1 || off == phrase - 1) {
            self.told = None;
            return;
        }
        self.told = Some(Told {
            per: place.per,
            bpm: ear.bpm,
            holding: false,
            heard: true,
            by_ear: true,
        });
        self.start = (self.beats - into.rem_euclid(per)).round() - bars as f64 * per;
        self.bar = self.own_bar();
        self.in_form = None;
    }

    fn new_scene(&mut self) {
        self.scene_for = 0;
        self.new_palette();
        self.moves = self.other(self.moves, MOVES.len());
        self.effect = self.other(self.effect, HARD.len());
        self.shape = self.other(self.shape, SHAPES.len());
        self.new_cast();
    }

    /// Listen for a moment. Says how fast to change over, if the lights should.
    /// `beats` counts up with the tempo, if there is one.
    pub fn listen(&mut self, ear: &Ear, beats: Option<f64>, t: f32, dt: f32) -> Option<Duration> {
        let fade = |ms| Some(Duration::from_millis(ms));
        let sound = if ear.on { ear.sound } else { 0.0 };
        let near = |secs: f32| (dt / secs).min(1.0);
        if sound < SILENT.max(self.usual * SILENT_PART) {
            self.quiet_for += dt;
            self.sound_for = 0.0;
        } else {
            self.quiet_for = 0.0;
            self.sound_for += dt;
            self.now += (sound - self.now) * near(3.0);
            self.usual += (sound - self.usual) * near(self.awake.clamp(0.5, 25.0));
        }
        // No tempo yet: count as if at 120.
        let had = beats.is_some();
        let beats = beats.unwrap_or(t as f64 * 2.0);
        if had != self.had_tempo {
            self.had_tempo = had;
            self.start = beats.round() - self.bar.max(0) as f64 * self.per();
        }
        let last = std::mem::replace(&mut self.beats, beats);
        self.awake += dt;
        self.major = ear.feel.major;
        self.held += dt;
        if (self.mood == Mood::Big) != self.was_big {
            self.was_big = !self.was_big;
            self.big_for = 0.0;
        }
        self.big_for += dt;
        let bars = dt * ear.bpm.map_or(0.5, |b| b as f32 / 240.0);
        (self.movers_for, self.rest_for) = match self.working() {
            Cast::MoversOnly | Cast::MoversLead => (self.movers_for + bars, 0.0),
            Cast::MoversRest => (0.0, self.rest_for + bars),
            Cast::All => (0.0, 0.0),
        };
        self.voice_for += bars;
        self.low.0 += (ear.level - self.low.0) * near(0.15);
        if self.mood != Mood::Build {
            self.low.1 += (ear.level - self.low.1) * near(12.0);
        }
        self.mood_for += dt;
        self.level += (ear.feel.loud - self.level) * near(MOOD_OVER);
        let beat = ear.bpm.map_or(0.5, |b| 60.0 / b);
        let bar_secs = beat as f32 * ear.place.map_or(4, |p| p.per) as f32;
        let since_kick = ear.quiet.unwrap_or(f64::INFINITY);
        if ear.kicks != self.kicks {
            self.kicks = ear.kicks;
            self.run += 1;
        } else if since_kick > beat * 2.5 {
            self.run = 0;
        }

        let asked = self.asked.take();
        let silent = self.mood == Mood::Silent;
        // With nothing playing there's nothing to count.
        if let Some(mood) = asked.filter(|m| m.is_some() || !silent) {
            let held = self.told.is_some_and(|c| c.holding);
            if self.mood == Mood::Silent {
                self.awake = 0.0;
                self.level = 0.0;
            }
            self.told = Some(Told {
                per: ear.place.map_or(4, |p| p.per),
                bpm: ear.bpm,
                holding: mood.is_some(),
                heard: false,
                by_ear: false,
            });
            // Nobody presses exactly on it.
            self.start = if had { beats.round() } else { beats };
            self.bar = 0;
            self.in_form = None;
            self.fresh = false;
            self.mood_for = 0.0;
            if let Some(mood) = mood {
                self.mood = mood;
            } else if held {
                // The music has its say from the next bar.
                self.mood = Mood::Groove;
                self.mood_for = MOOD_BARS * bar_secs + 1.0;
            }
            self.held = 0.0;
            self.new_scene();
            let (why, over) = match mood {
                Some(Mood::Big) => ("You said go hard", 80),
                Some(Mood::Lull) => ("You said go soft", 500),
                Some(_) => ("You said go mid", 150),
                None => ("You said this is the 1", 150),
            };
            self.note(t, why);
            return fade(over);
        }
        if let Some(mut c) = self.told.filter(|c| c.holding) {
            c.heard |= self.quiet_for == 0.0;
            let stopped = c.heard && self.quiet_for > ASKED_STOP;
            c.holding = self.own_bar() < ASKED_BARS && !stopped;
            self.told = Some(c);
            if c.holding {
                self.bar = self.own_bar().max(0);
                return None;
            }
            // From here it goes by the music again, straight away.
            self.mood_for = MOOD_BARS * bar_secs + 1.0;
        }

        let gap = if self.awake < STARTING && self.mood != Mood::Silent {
            SILENT_STARTING
        } else {
            SILENT_FOR
        };
        if self.quiet_for > gap {
            // So a quieter song next isn't taken for silence too.
            self.usual *= 1.0 - near(3.0);
            if self.mood != Mood::Silent || self.fresh {
                self.stopped = (self.mood, self.palette);
                if self.fresh {
                    self.stopped.0 = Mood::Silent;
                }
                self.fresh = false;
                self.mood = Mood::Silent;
                self.mood_for = 0.0;
                self.bar = 0;
                self.note(t, "The music stopped: calm blue");
                return fade(500);
            }
            return None;
        }
        if self.mood == Mood::Silent {
            if self.sound_for < 0.15 && !self.fresh {
                return None;
            }
            if !self.fresh && self.stopped.0 != Mood::Silent && self.mood_for < SHORT_STOP {
                (self.mood, self.palette) = self.stopped;
                // A hush before the drop is still a drop.
                self.mood_for = match self.mood {
                    Mood::Breakdown => SHORT_BREAK * bar_secs,
                    _ => 0.0,
                };
                self.note(t, "Only a short stop: back to it");
                return fade(150);
            }
            self.fresh = false;
            self.mood_for = 0.0;
            self.level = 0.0;
            self.mood = Mood::Groove;
            self.awake = 0.0;
            self.told = None;
            self.start = beats.round();
            self.bar = 0;
            self.held = 0.0;
            self.new_scene();
            self.note(t, "Music started: new scene");
            return fade(300);
        }
        // Not on the tail of the one it has just been through.
        let fresh = self.mood == Mood::Big && self.big_for < 4.0 * bar_secs;
        self.building = match ear.feel.build > BUILDING {
            true => self.building + dt,
            false => 0.0,
        };
        if self.mood != Mood::Build
            && !fresh
            && self.building > BUILD_SURE * bar_secs
            && self.low.0 < self.low.1 * BASS_BACK
            && self.awake > STARTING
        {
            // Straight out of a breakdown, it's back to what came before that.
            if self.mood != Mood::Breakdown {
                self.before = (self.mood, self.palette);
            }
            self.mood = Mood::Build;
            self.mood_for = self.building;
            // Not another until it has stopped sounding like this one.
            self.building = f32::MIN;
            self.step = 0;
            self.note(t, "Winding up: a drop may be coming");
            return fade(800);
        }
        if self.mood == Mood::Build {
            // The kick and the bass together, or a kick right where a section
            // would start, when it's too soon to tell about the bass.
            let on_top = ear.beat.zip(ear.place).is_some_and(|(b, p)| {
                let into = b.beats_at(t as f64) - p.top as f64 + 0.1;
                into.rem_euclid((4 * p.per) as f64) < 0.35
            });
            let back = self.low.0 > self.low.1 * BASS_BACK;
            let long = self.mood_for > BUILD_LEAST * bar_secs;
            if !long && back && since_kick < 0.25 && self.mood_for > bar_secs {
                (self.mood, self.palette) = self.before;
                self.mood_for = 0.0;
                self.note(t, "Only a fill: back to it");
                return fade(150);
            }
            if long && since_kick < 0.25 && (back || on_top) {
                self.mood = Mood::Big;
                self.mood_for = 0.0;
                self.level = 0.0;
                self.told = None;
                self.start = beats.round();
                self.bar = 0;
                self.held = 0.0;
                self.new_scene();
                self.note(t, "The drop: going big");
                return fade(60);
            }
            let nothing = ear.feel.build < NOT_BUILDING && self.mood_for > 4.0 * bar_secs;
            if nothing || self.mood_for > BUILD_BARS * bar_secs {
                self.mood = Mood::Groove;
                self.mood_for = 0.0;
                self.note(t, "No drop after all: carrying on");
                return fade(1000);
            }
            let step = ((self.mood_for / (BUILD_STEP * bar_secs)) as usize).min(3);
            if step != self.step {
                self.step = step;
                return fade(400);
            }
            return None;
        }
        if self.mood == Mood::Breakdown {
            // Two kicks, not one stray one.
            if self.run >= 2 && self.mood_for < SHORT_BREAK * bar_secs {
                (self.mood, self.palette) = self.before;
                self.mood_for = 0.0;
                self.note(t, "Only a short break: back to it");
                return fade(150);
            }
            if self.run >= 2 {
                self.mood_for = 0.0;
                self.level = 0.0;
                self.mood = Mood::Big;
                self.told = None;
                self.start = beats.round() - 1.0;
                self.bar = 0;
                self.held = 0.0;
                self.new_scene();
                self.note(t, "The kick is back: going big");
                return fade(80);
            }
        } else if since_kick.min(self.awake as f64) > (beat * 6.0).max(2.5) {
            self.before = (self.mood, self.palette);
            self.mood_for = 0.0;
            self.mood = Mood::Breakdown;
            self.new_palette();
            self.note(t, "The kick dropped out: breakdown");
            return fade(2000);
        }

        // By the music's own sections if it knows the 1, or else its own count.
        let place = ear.beat.zip(ear.place).filter(|(_, p)| p.bar_sure > 0.08);
        let was = (self.in_form, self.bar);
        self.bar = self.own_bar();
        self.phrase = place.map_or(8, |(_, p)| p.phrase as i64);
        // What it was told holds for a whole section, unless the tempo it was
        // counted at was wrong. A couple of bars on, so as not to miss a change.
        if let Some(c) = self.told {
            let same = match (c.bpm, ear.bpm) {
                (Some(a), Some(b)) => (b / a - 1.0).abs() < 0.15,
                _ => true,
            };
            if !same || self.bar > 4 * self.phrase + 1 {
                self.told = None;
            }
        }
        let place = place.filter(|_| self.told.is_none());
        self.in_form = place.map(|(b, p)| {
            let into = b.beats_at(t as f64) - p.top as f64 + 0.02;
            ((into / p.per as f64).floor() as i64).rem_euclid(4 * p.phrase as i64)
        });
        let (bar, moved, sure) = match (self.in_form, place) {
            (Some(bar), Some((_, p))) => (bar, was.0 != Some(bar), p.sure),
            _ => (self.bar, self.bar > was.1, [1.0; 3]),
        };
        // Something new began a few bars back, and nothing changed for it. Late
        // is better than not at all, so on the very next beat.
        let on_beat = (beats + 0.02).floor() > (last + 0.02).floor();
        match ear.turn {
            None => self.turn = None,
            Some((n, _)) if self.turn == Some(n) || !on_beat => {}
            Some((n, since)) => {
                self.turn = Some(n);
                let changed = self.scene_for <= since as i64 + 1;
                let lively = matches!(self.mood, Mood::Groove | Mood::Big);
                if lively && !changed && since <= LATE_BARS {
                    self.new_scene();
                    // As if it had been on time, so the next isn't missed too.
                    self.held = since as f32 * bar_secs;
                    self.count_from(ear, t, since);
                    self.note(t, &format!("New section, {since} bars in: catching up"));
                    return fade(300);
                }
            }
        }
        if !moved {
            return None;
        }
        self.scene_for += 1;
        let limit = match self.working() {
            Cast::MoversOnly => MOVERS_ONLY,
            _ => MOVERS_LEAD,
        };
        // A bar line's as good a time as any; it can be just short of the last.
        let turn_over = self.movers_for > limit - 0.5;
        // If a new section starts here too, that brings the others in, below.
        if turn_over && (bar % self.phrase != 0 || self.held < APART * bar_secs) {
            self.new_cast();
            self.movers_for = 0.0;
            self.note(t, "The movers have had their turn: others join in");
            return fade(800);
        }

        // Whoever's singing is who to look at, from the next bar.
        if ear.voice != self.voice && self.voice_for > VOICE_BARS && !turn_over {
            self.voice = ear.voice;
            self.voice_for = 0.0;
            if bar % self.phrase != 0 {
                let why = if self.voice {
                    "Singing: movers to the stage"
                } else {
                    "No singing: movers all over"
                };
                self.note(t, why);
                return fade(1000);
            }
        }

        // A quiet part, or the end of one: on a bar line, and for a while.
        let settled = self.awake > 8.0 && self.mood != Mood::Breakdown;
        if settled && self.mood_for > MOOD_BARS * bar_secs {
            if self.mood != Mood::Lull && self.level < LULL {
                self.mood = Mood::Lull;
                self.mood_for = 0.0;
                self.held = 0.0;
                self.note(t, "Gone quiet: calming down");
                return fade(1500);
            }
            if self.mood == Mood::Lull && self.level > LULL_OVER {
                self.mood = Mood::Groove;
                self.mood_for = 0.0;
                self.held = 0.0;
                self.new_palette();
                self.moves = self.other(self.moves, MOVES.len());
                self.note(t, "Quiet part over: back to it");
                return fade(300);
            }
        }
        // Another part of the song. It knows none of a new song's to begin with.
        match &ear.part {
            None => {
                self.part = None;
                self.scenes.clear();
            }
            Some(part) if self.part.is_none() => {
                self.part = Some(part.id);
                self.scenes = vec![(part.id, self.scene())];
            }
            Some(part)
                if self.part != Some(part.id)
                    && matches!(self.mood, Mood::Groove | Mood::Big)
                    && self.held >= 2.0 * bar_secs =>
            {
                let new = !self.scenes.iter().any(|s| s.0 == part.id);
                if new && self.scene_for <= part.bars as i64 + 1 {
                    // It changed for this one before it knew which it was.
                    self.part = Some(part.id);
                    self.scenes.push((part.id, self.scene()));
                    return None;
                }
                let why = self.enter(part);
                let why = match part.bars {
                    0 | 1 => why,
                    n => format!("{why}, {n} bars in"),
                };
                self.count_from(ear, t, part.bars);
                self.held = part.bars.min(LATE_BARS) as f32 * bar_secs;
                self.mood = match part.kind {
                    Some("chorus") => Mood::Big,
                    _ => Mood::Groove,
                };
                self.note(t, &why);
                return fade(400);
            }
            _ => {}
        }
        // Not twice in a row when it has just changed its mind about the 1.
        if bar % self.phrase != 0 || self.held < APART * bar_secs {
            return None;
        }
        // Something has only just changed: a small one on top is one too many.
        let just = self.why.front().is_some_and(|w| t - w.0 < 2.0 * bar_secs);
        if just && matches!(self.size(bar, 0, sure), Size::Small) {
            return None;
        }
        self.held = 0.0;
        let calm = matches!(self.mood, Mood::Breakdown | Mood::Lull);
        if !calm {
            // Louder than it has been is going hard, with some give either way.
            let long = self.big_for > BIG_BARS * bar_secs;
            let chorus = ear.part.as_ref().is_some_and(|p| p.kind == Some("chorus"));
            let louder = self.now / self.usual.max(1e-6);
            self.mood = match self.mood {
                Mood::Big if long || louder < BIG_OVER && !chorus => Mood::Groove,
                Mood::Groove if louder > BIG && self.awake > SETTLED && long => Mood::Big,
                same => same,
            };
        }
        let why = match self.size(bar, 0, sure) {
            Size::Scene => {
                self.new_scene();
                "New section: whole new scene"
            }
            Size::Colours => {
                self.scene_for = 0;
                self.new_palette();
                self.new_cast();
                self.moves = self.other(self.moves, MOVES.len());
                "New section: colours and movement"
            }
            // That's their rest over.
            Size::Small if self.rest_for > MOVERS_REST / 2.0 => {
                self.cast = (self.cast + 1) % CASTS.len();
                "# bars up: the movers are back to work"
            }
            Size::Small => {
                self.small = self.other(self.small, 3);
                // A part keeps its colours: they're how it's known.
                if self.scenes.len() > 1 && self.small == 0 {
                    self.small = 1;
                }
                match self.small {
                    0 => {
                        self.new_palette();
                        "# bars up: new colours"
                    }
                    1 => {
                        self.moves = self.other(self.moves, MOVES.len());
                        "# bars up: new movement"
                    }
                    _ => {
                        self.shape = self.other(self.shape, SHAPES.len());
                        "# bars up: new shape"
                    }
                }
            }
        };
        if turn_over && matches!(self.working(), Cast::MoversOnly | Cast::MoversLead) {
            self.new_cast();
        }
        self.note(t, &why.replace('#', &self.phrase.to_string()));
        fade(if calm { 1500 } else { 250 })
    }

    /// The look it has in mind, with the lights there are.
    pub fn look(&self, fixtures: &[Fixture], registry: &Registry) -> Look {
        let mut kinds: Vec<(String, bool, Vec<String>)> = vec![];
        let palette: &[&str] = match self.mood {
            Mood::Silent => &[BLUE],
            _ => PALETTES[self.palette % PALETTES.len()],
        };
        for f in fixtures {
            let Some(d) = registry.get(&f.driver) else {
                continue;
            };
            let (_, name) = kind_key(d.as_ref());
            if kinds.iter().any(|(k, ..)| *k == name) {
                continue;
            }
            let can = |c: &&&str| d.color_match(Rgb::parse(c)) != Match::No;
            let mut colors: Vec<String> =
                palette.iter().filter(can).map(|c| c.to_string()).collect();
            if colors.is_empty() {
                let some = [BLUE, "#ffffff", "#ff1a1a"];
                colors.extend(some.iter().find(can).map(|c| c.to_string()));
            }
            if !colors.is_empty() {
                kinds.push((name, d.caps().moves, colors));
            }
        }
        let some_move = kinds.iter().any(|k| k.1);
        let some_stay = kinds.iter().any(|k| !k.1);
        let cast = if some_move && some_stay {
            self.working()
        } else {
            Cast::All
        };
        // Lights with the same colours go together, so a chase runs along all
        // of them.
        let mut layers: Vec<Layer> = vec![];
        for (name, moves, colors) in kinds {
            if let Some(l) = layers.iter_mut().find(|l| {
                !moves
                    && l.motion == Motion::Still
                    && l.colors == colors
                    && !l.kinds.contains(&"Movers".into())
            }) {
                l.kinds.push(name);
                continue;
            }
            let pick = |of: &[Effect]| of[self.effect % of.len()];
            let (effect, motion, gobo, brightness) = match (self.mood, moves) {
                (_, false) if cast == Cast::MoversOnly => (Effect::Solid, Motion::Still, None, 0.0),
                (_, false) if cast == Cast::MoversLead => {
                    (Effect::Solid, Motion::Still, None, 0.15)
                }
                (Mood::Groove, true) if cast == Cast::MoversRest => {
                    // Taking it easy, but never parked: that looks broken.
                    let calm = CALM_MOVES[self.moves % CALM_MOVES.len()];
                    (Effect::Fade, calm, None, 0.5)
                }
                (Mood::Silent, _) => (Effect::Solid, Motion::Still, None, 0.35),
                (Mood::Breakdown, true) => (
                    Effect::Fade,
                    CALM_MOVES[self.moves % CALM_MOVES.len()],
                    None,
                    0.7,
                ),
                (Mood::Breakdown, false) => (Effect::Pulse, Motion::Still, None, 0.4),
                (Mood::Build, true) => (
                    Effect::Pulse,
                    Motion::Fan,
                    None,
                    0.4 + 0.2 * self.step as f32,
                ),
                (Mood::Build, false) => (
                    [Effect::Pulse, Effect::Pulse, Effect::Chase, Effect::Sparkle]
                        [self.step.min(3)],
                    Motion::Still,
                    None,
                    0.3 + 0.2 * self.step as f32,
                ),
                (Mood::Lull, true) => (
                    Effect::Fade,
                    CALM_MOVES[self.moves % CALM_MOVES.len()],
                    None,
                    0.6,
                ),
                (Mood::Lull, false) => (Effect::Fade, Motion::Still, None, 0.45),
                (Mood::Groove, true) => (
                    Effect::Fade,
                    MOVES[self.moves % MOVES.len()],
                    SHAPES[self.shape % SHAPES.len()],
                    0.9,
                ),
                (Mood::Groove, false) => (pick(&GROOVES), Motion::Still, None, 0.8),
                (Mood::Big, true) => (
                    pick(&[Effect::Chase, Effect::Fade, Effect::Sparkle]),
                    MOVES[self.moves % MOVES.len()],
                    SHAPES[self.shape % SHAPES.len()],
                    1.0,
                ),
                (Mood::Big, false) => (pick(&HARD), Motion::Still, None, 1.0),
            };
            let mut area = Area::default();
            let calm = matches!(self.mood, Mood::Groove | Mood::Lull | Mood::Breakdown);
            if moves && self.voice && calm {
                area.zones.push("stage".into());
            }
            layers.push(Layer {
                area,
                colors,
                effect,
                speed: 0.5,
                brightness,
                lights: Default::default(),
                motion,
                height: Height::People,
                z: None,
                gobo: gobo.map(String::from),
                kinds: vec![name],
                only: vec![],
            });
        }
        Look {
            id: String::new(),
            name: "Auto".into(),
            layers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `secs` of something at 120, noting the seconds it changed.
    fn play(auto: &mut Auto, t: &mut f32, secs: f32, sound: f32, kick: bool) -> Vec<f32> {
        let from = *t;
        let mut changes = vec![];
        let mut last_kick = if kick { 0.0 } else { from as f64 - 0.5 };
        while *t < from + secs {
            *t += 0.025;
            if kick {
                last_kick = (*t as f64 * 2.0).floor() / 2.0;
            }
            let ear = Ear {
                on: true,
                sound,
                bpm: Some(120.0),
                quiet: Some(*t as f64 - last_kick),
                kicks: (last_kick * 2.0) as u32,
                ..Ear::default()
            };
            if auto
                .listen(&ear, Some(*t as f64 * 2.0), *t, 0.025)
                .is_some()
            {
                changes.push(*t - from);
            }
        }
        changes
    }

    #[test]
    fn changes_every_eight_bars_and_never_between() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        let changes = play(&mut a, &mut t, 135.0, 0.1, true);
        // The first is it starting; 8 bars at 120 are 16 seconds.
        assert_eq!(changes.len(), 9, "{changes:?}");
        for c in &changes[1..] {
            let off = (c / 16.0 - (c / 16.0).round()).abs() * 16.0;
            assert!(off < 0.6, "changed at {c}");
        }
    }

    #[test]
    fn goes_blue_as_soon_as_the_music_stops() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        play(&mut a, &mut t, 20.0, 0.1, true);
        let changes = play(&mut a, &mut t, 10.0, 0.0001, false);
        assert_eq!(changes.len(), 1);
        assert!(changes[0] < 0.5, "{changes:?}");
        assert_eq!(a.mood, Mood::Silent);
        let back = play(&mut a, &mut t, 1.0, 0.03, true);
        assert!(back.len() == 1 && back[0] < 0.3, "{back:?}");
        assert_eq!(a.mood, Mood::Groove);
    }

    #[test]
    fn music_coming_back_without_a_kick_yet_is_not_a_breakdown() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        play(&mut a, &mut t, 20.0, 0.1, true);
        play(&mut a, &mut t, 10.0, 0.0, false);
        let changes = play(&mut a, &mut t, 1.0, 0.1, false);
        assert_eq!((changes.len(), a.mood), (1, Mood::Groove));
        play(&mut a, &mut t, 5.0, 0.1, false);
        assert_eq!(a.mood, Mood::Breakdown);
    }

    #[test]
    fn calms_down_in_a_breakdown_and_goes_off_at_the_drop() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        play(&mut a, &mut t, 20.0, 0.1, true);
        play(&mut a, &mut t, 10.0, 0.06, false);
        assert_eq!(a.mood, Mood::Breakdown);
        let drop = play(&mut a, &mut t, 3.0, 0.12, true);
        assert_eq!(a.mood, Mood::Big);
        assert!(drop[0] < 1.1, "{drop:?}");
    }

    /// What it hears at 120, with the 1 of a section on beat `top`.
    fn sectioned(t: f32, top: i64, sure: [f32; 3], loud: f32) -> Ear {
        let beat = crate::beat::Beat {
            at: 0.0,
            beats: 0.0,
            bpm: 120.0,
        };
        Ear {
            on: true,
            sound: 0.1,
            bpm: Some(120.0),
            quiet: Some(t as f64 % 0.5),
            kicks: (t * 2.0) as u32,
            beat: Some(beat),
            place: Some(crate::form::Place {
                top,
                per: 4,
                phrase: 8,
                bar_sure: 0.4,
                sure,
            }),
            feel: crate::form::Feel {
                loud,
                busy: 1.0,
                major: -1.0,
                build: 0.0,
            },
            ..Ear::default()
        }
    }

    #[test]
    fn changes_where_the_sections_start_and_boldly_only_when_sure() {
        for (sure, bold) in [([0.5; 3], true), ([0.5, 0.0, 0.0], false)] {
            let (mut a, mut t) = (Auto::start(9), 0.0);
            let mut scenes = vec![];
            let mut was = (0, 0, 0, 0);
            while t < 140.0 {
                t += 0.025;
                // Joined 11 beats before a section.
                let ear = sectioned(t, 11, sure, 0.0);
                let is = |a: &Auto| (a.palette, a.moves, a.effect, a.shape);
                if a.listen(&ear, Some(t as f64 * 2.0), t, 0.025).is_some() && t > 1.0 {
                    let into = (t as f64 * 2.0 - 11.0 + 0.03).rem_euclid(32.0);
                    assert!(into < 0.2, "changed {into} beats into 8 bars");
                    if is(&a).2 != was.2 {
                        scenes.push(((t * 2.0) as i64 - 11).rem_euclid(128));
                    }
                }
                was = is(&a);
            }
            assert_eq!(!scenes.is_empty(), bold, "{scenes:?}");
            assert!(scenes.iter().all(|at| *at == 0), "{scenes:?}");
        }
    }

    #[test]
    fn a_quiet_part_calms_it_and_it_comes_back() {
        let (mut a, mut t) = (Auto::start(9), 0.0);
        let mut go = |a: &mut Auto, secs: f32, loud: f32| {
            let to = t + secs;
            while t < to {
                t += 0.025;
                a.listen(
                    &sectioned(t, 0, [0.5; 3], loud),
                    Some(t as f64 * 2.0),
                    t,
                    0.025,
                );
            }
        };
        go(&mut a, 12.0, 0.0);
        assert_eq!(a.mood, Mood::Groove);
        // A bar or two is nothing, however often.
        for _ in 0..8 {
            go(&mut a, 2.0, -7.0);
            assert_eq!(a.mood, Mood::Groove);
            go(&mut a, 6.0, 0.0);
            assert_eq!(a.mood, Mood::Groove);
        }
        go(&mut a, 9.0, -7.0);
        assert_eq!(a.mood, Mood::Lull);
        // And no hurry back out.
        go(&mut a, 3.0, 0.0);
        assert_eq!(a.mood, Mood::Lull);
        go(&mut a, 18.0, 0.0);
        assert_eq!(a.mood, Mood::Groove);
        // In a minor key.
        assert!(COOL.contains(&a.palette));
    }

    #[test]
    fn gaps_in_an_intro_do_not_flicker() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        let mut changes = 0;
        for _ in 0..5 {
            changes += play(&mut a, &mut t, 1.0, 0.05, false).len();
            changes += play(&mut a, &mut t, 0.8, 0.0, false).len();
        }
        assert!(changes <= 2, "{changes}");
    }

    #[test]
    fn one_stray_kick_is_not_a_drop() {
        let (mut a, mut t) = (Auto::start(7), 0.0);
        play(&mut a, &mut t, 20.0, 0.1, true);
        play(&mut a, &mut t, 10.0, 0.06, false);
        play(&mut a, &mut t, 0.3, 0.06, true);
        play(&mut a, &mut t, 3.0, 0.06, false);
        assert_eq!(a.mood, Mood::Breakdown);
    }

    #[test]
    fn has_a_look_for_every_light() {
        let r = Registry::new(&[]);
        let light = |driver: &str| -> Fixture {
            serde_json::from_value(serde_json::json!({
                "id": driver, "name": driver, "driver": driver, "address": 1
            }))
            .unwrap()
        };
        let rig = [
            light("chauvet-slimpar-56-7"),
            light("beamz-panther-40-11"),
            light("beamz-revo-9-burst-14"),
        ];
        let mut a = Auto::start(3);
        for mood in [
            Mood::Silent,
            Mood::Breakdown,
            Mood::Lull,
            Mood::Groove,
            Mood::Big,
        ] {
            a.mood = mood;
            for _ in 0..20 {
                a.new_scene();
                let look = a.look(&rig, &r);
                let kinds: Vec<_> = look.layers.iter().flat_map(|l| &l.kinds).collect();
                assert_eq!(kinds.len(), 3, "{look:?}");
                assert!(look.layers.iter().all(|l| l.effect != Effect::Strobe));
                assert!(look.layers.iter().all(|l| !l.colors.is_empty()));
            }
        }
    }

    #[test]
    fn a_part_that_comes_back_gets_its_look_back() {
        let mut auto = Auto::start(3);
        let mut t = 0.0f32;
        // At 120, bars are 2 s: 16 bars of each, the first a while unnamed.
        let part = |t: f32| {
            let bar = (t / 2.0) as u32;
            let id = (bar / 16 % 2) as usize;
            (bar >= 12).then(|| Part {
                id,
                name: ["A", "B"][id].into(),
                kind: (id == 1).then_some("chorus"),
                ..Part::default()
            })
        };
        let mut palettes = vec![];
        let mut moods = vec![];
        while t < 128.0 {
            t += 0.025;
            let ear = Ear {
                part: part(t),
                ..sectioned(t, 0, [0.5; 3], 0.0)
            };
            auto.listen(&ear, Some(t as f64 * 2.0), t, 0.025);
            // Early and late in each part.
            if [30.0, 36.0, 62.0, 68.0, 94.0, 100.0, 126.0]
                .iter()
                .any(|x| (t - x).abs() < 0.0125)
            {
                palettes.push(auto.palette);
                moods.push(auto.mood);
            }
        }
        let (a, b) = (palettes[0], palettes[1]);
        assert_ne!(a, b);
        assert_eq!(palettes, [a, b, b, a, a, b, b]);
        assert_eq!((moods[1], moods[3]), (Mood::Big, Mood::Groove));
        // And another song forgets them.
        let ear = sectioned(t + 2.0, 0, [0.5; 3], 0.0);
        auto.listen(&ear, Some(t as f64 * 2.0 + 4.0), t + 2.0, 0.025);
        assert!(auto.scenes.is_empty());
    }

    #[test]
    fn leaves_some_lights_out_except_when_it_goes_big() {
        let r = Registry::new(&[]);
        let light = |driver: &str| -> Fixture {
            serde_json::from_value(serde_json::json!({
                "id": driver, "name": driver, "driver": driver, "address": 1
            }))
            .unwrap()
        };
        let rig = [light("chauvet-slimpar-56-7"), light("beamz-panther-40-11")];
        let mut a = Auto::start(3);
        // How many of 60 scenes have only the movers lit, and have both busy.
        let count = |a: &mut Auto, rig: &[Fixture]| {
            let (mut only, mut both) = (0, 0);
            for _ in 0..60 {
                a.new_scene();
                let look = a.look(rig, &r);
                let movers = |l: &&Layer| l.kinds.contains(&"Movers".into());
                let lit = |l: &Layer| l.brightness > 0.0;
                let pars = look.layers.iter().find(|l| !movers(l));
                let movers = look.layers.iter().find(movers).unwrap();
                assert!(lit(movers) && movers.motion != Motion::Still, "{look:?}");
                only += pars.is_none_or(|p| !lit(p)) as u32;
                both += (movers.brightness > 0.6 && pars.is_some_and(|p| p.effect != Effect::Solid))
                    as u32;
            }
            (only, both)
        };
        a.mood = Mood::Groove;
        let (only, both) = count(&mut a, &rig);
        assert!((8..35).contains(&only) && both < 25, "{only} {both}");
        a.mood = Mood::Big;
        assert_eq!(count(&mut a, &rig), (0, 60));
        // With nothing else to light, pars do it all.
        a.mood = Mood::Groove;
        for _ in 0..20 {
            a.new_scene();
            assert!(a.look(&rig[..1], &r).layers[0].brightness > 0.5);
        }
    }

    #[test]
    fn going_big_does_not_last() {
        let (mut a, mut t) = (Auto::start(7), 0.0f32);
        let (mut big, mut run, mut longest) = (0, 0, 0);
        // Ever louder, so it always seems a reason to.
        for bar in 0..200 {
            play(&mut a, &mut t, 2.0, 0.02 * 1.03f32.powi(bar), true);
            run = if a.mood == Mood::Big { run + 1 } else { 0 };
            big += run.min(1);
            longest = longest.max(run);
        }
        assert!((8..=24).contains(&longest), "{longest}");
        assert!((40..=110).contains(&big), "{big} of 200");
    }

    #[test]
    fn the_movers_never_have_it_to_themselves_for_long() {
        for seed in 1..12 {
            let (mut a, mut t) = (Auto::start(seed), 0.0f32);
            let (mut only, mut lead, mut alone, mut rest) = (0, 0, 0, 0);
            for _ in 0..200 {
                play(&mut a, &mut t, 2.0, 0.1, true);
                let now = a.working();
                only = if now == Cast::MoversOnly { only + 1 } else { 0 };
                let movers = matches!(now, Cast::MoversOnly | Cast::MoversLead);
                lead = if movers { lead + 1 } else { 0 };
                alone += movers as u32;
                rest = if now == Cast::MoversRest { rest + 1 } else { 0 };
                assert!(
                    only <= 9 && lead <= 17 && rest <= 13,
                    "{only} {lead} {rest}"
                );
            }
            // But they do get a turn.
            assert!(alone > 20, "{alone}");
        }
    }

    #[test]
    fn a_mood_asked_for_starts_on_the_1_and_lasts_eight_bars() {
        for (mood, loud) in [(Mood::Big, -8.0), (Mood::Groove, -8.0), (Mood::Lull, 6.0)] {
            let (mut a, mut t) = (Auto::start(9), 0.0f32);
            // The music's own 1 is two beats off from where it's asked for.
            let mut go = |a: &mut Auto, to: f32| {
                let mut changed = vec![];
                while t < to {
                    t += 0.025;
                    let ear = sectioned(t, 2, [0.5; 3], loud);
                    if a.listen(&ear, Some(t as f64 * 2.0), t, 0.025).is_some() {
                        changed.push(t);
                    }
                }
                (changed, a.thinking(&sectioned(t, 2, [0.5; 3], loud), t))
            };
            go(&mut a, 30.1);
            a.ask(Some(mood));
            // Straight away, a little after the beat.
            let (changed, now) = go(&mut a, 30.15);
            assert!(changed.len() == 1 && now.asked, "{changed:?}");
            assert_eq!((now.beat, now.bar, now.mood), (Some(1), Some(1), mood));
            let (changed, now) = go(&mut a, 45.8);
            assert!(changed.is_empty() && now.asked, "{changed:?}");
            assert_eq!((now.beat, now.bar, now.mood), (Some(4), Some(8), mood));
            // Then it goes by the music again, on that same 1.
            let (changed, now) = go(&mut a, 46.2);
            assert_eq!((now.beat, now.bar, now.asked), (Some(1), Some(9), false));
            assert!(changed.len() == 1 && now.mood != Mood::Big, "{now:?}");
        }
    }

    #[test]
    fn a_mood_asked_for_works_in_silence_and_ends_when_the_music_does() {
        let quiet = Ear {
            on: true,
            ..Ear::default()
        };
        let (mut a, mut t) = (Auto::start(9), 0.0f32);
        let mut go = |a: &mut Auto, secs: f32, ear: &Ear| {
            let to = t + secs;
            while t < to {
                t += 0.025;
                a.listen(ear, None, t, 0.025);
            }
            a.mood
        };
        assert_eq!(go(&mut a, 5.0, &quiet), Mood::Silent);
        a.ask(Some(Mood::Big));
        assert_eq!(go(&mut a, 15.0, &quiet), Mood::Big);
        assert_eq!(go(&mut a, 3.0, &quiet), Mood::Silent);
        a.ask(Some(Mood::Big));
        let loud = Ear {
            sound: 0.1,
            ..quiet.clone()
        };
        assert_eq!(go(&mut a, 5.0, &loud), Mood::Big);
        assert_eq!(go(&mut a, 1.5, &quiet), Mood::Big);
        assert_eq!(go(&mut a, 1.0, &quiet), Mood::Silent);
    }

    #[test]
    fn back_to_the_1_lets_the_music_choose_the_mood() {
        let (mut a, mut t) = (Auto::start(9), 0.0f32);
        let mut go = |a: &mut Auto, to: f32, loud: f32| {
            while t < to {
                t += 0.025;
                a.listen(
                    &sectioned(t, 2, [0.5; 3], loud),
                    Some(t as f64 * 2.0),
                    t,
                    0.025,
                );
            }
            a.thinking(&sectioned(t, 2, [0.5; 3], loud), t)
        };
        go(&mut a, 30.1, 0.0);
        for (at, mood) in [(30.1, Mood::Big), (50.1, Mood::Lull)] {
            go(&mut a, at, 0.0);
            a.ask(Some(mood));
            assert!(go(&mut a, at + 5.0, 0.0).asked);
            a.ask(None);
            let now = go(&mut a, at + 5.05, 0.0);
            assert_eq!((now.beat, now.bar), (Some(1), Some(1)));
            assert_eq!((now.mood, now.asked), (Mood::Groove, false));
        }
        // Quiet for a while, so once it's let go it's a quiet part at the next bar.
        a.ask(Some(Mood::Big));
        go(&mut a, 65.1, -8.0);
        a.ask(None);
        assert_eq!(go(&mut a, 67.6, -8.0).mood, Mood::Lull);
        // With nothing asked for, only the count changes.
        a.ask(None);
        let now = go(&mut a, 67.7, -8.0);
        assert_eq!(
            (now.beat, now.bar, now.mood),
            (Some(1), Some(1), Mood::Lull)
        );
    }

    #[test]
    fn winds_up_through_a_build_and_goes_big_on_the_drop() {
        let (mut a, mut t) = (Auto::start(9), 0.0f32);
        let mut go = |a: &mut Auto, secs: f32, build: f32, low: f32, kick: bool| {
            let (to, mut kicked) = (t + secs, 0.0f32);
            while t < to - 0.001 {
                t += 0.025;
                let mut ear = sectioned(t, 0, [0.5; 3], 0.0);
                ear.feel.build = build;
                ear.level = low;
                if !kick {
                    kicked = kicked.max(1.0);
                    ear.quiet = Some((secs - (to - t)) as f64 + 0.3);
                    ear.kicks = 1;
                }
                a.listen(&ear, Some(t as f64 * 2.0), t, 0.025);
            }
            a.mood
        };
        assert_ne!(go(&mut a, 40.0, 0.0, 0.5, true), Mood::Build);
        // A bar's fill isn't worth winding up for.
        assert_eq!(go(&mut a, 1.8, 0.8, 0.1, true), Mood::Groove);
        go(&mut a, 6.0, 0.0, 0.5, true);
        // Two bars of a snare roll, with something like a kick in it.
        assert_eq!(go(&mut a, 3.0, 0.8, 0.1, true), Mood::Build);
        assert_eq!(go(&mut a, 3.5, 0.8, 0.1, false), Mood::Build);
        let step = a.step;
        assert_eq!(go(&mut a, 1.0, 0.8, 0.1, false), Mood::Build);
        assert!(a.step >= step && a.step > 0);
        // Then it all comes back.
        assert_eq!(go(&mut a, 0.6, 0.8, 0.5, true), Mood::Big);
        // Still sounding a bit like a build doesn't start another.
        assert_eq!(go(&mut a, 2.0, 0.6, 0.5, true), Mood::Big);
        // Nor does one that turned out to be a fill, over and over.
        go(&mut a, 40.0, 0.0, 0.5, true);
        go(&mut a, 2.2, 0.8, 0.1, true);
        let said = a.why.front().unwrap().0;
        go(&mut a, 6.0, 0.8, 0.5, true);
        let since = a.why.iter().filter(|w| w.0 > said).count();
        assert!(since <= 1, "{:?}", a.why);
        // One that comes to nothing lets go.
        go(&mut a, 40.0, 0.0, 0.5, true);
        assert_eq!(go(&mut a, 2.2, 0.8, 0.1, false), Mood::Build);
        assert_ne!(go(&mut a, 9.0, 0.0, 0.1, false), Mood::Build);
    }

    #[test]
    fn movers_look_at_whoever_is_singing() {
        let (mut a, mut t) = (Auto::start(9), 0.0f32);
        let r = Registry::new(&[]);
        let rig: Vec<Fixture> = vec![serde_json::from_value(serde_json::json!({
            "id": "m", "name": "m", "driver": "beamz-panther-40-11", "address": 1
        }))
        .unwrap()];
        let mut go = |a: &mut Auto, secs: f32, voice: bool| {
            let to = t + secs;
            while t < to {
                t += 0.025;
                let ear = Ear {
                    voice,
                    ..sectioned(t, 0, [0.5; 3], 0.0)
                };
                a.listen(&ear, Some(t as f64 * 2.0), t, 0.025);
            }
            a.look(&rig, &r).layers[0].area.zones.clone()
        };
        assert!(go(&mut a, 20.0, false).is_empty());
        assert_eq!(go(&mut a, 5.0, true), ["stage"]);
        // Not off again for a breath.
        assert_eq!(go(&mut a, 1.0, false), ["stage"]);
        assert!(go(&mut a, 12.0, false).is_empty());
    }

    #[test]
    fn catches_up_with_a_section_it_noticed_late() {
        let (mut a, mut t) = (Auto::start(9), 0.0f32);
        let mut go = |a: &mut Auto, to: f32, turn: Option<(u32, u32)>| {
            let mut changed = vec![];
            while t < to {
                t += 0.025;
                // By its own count the sections start somewhere else.
                let ear = Ear {
                    turn,
                    ..sectioned(t, 12, [0.5; 3], 0.0)
                };
                if a.listen(&ear, Some(t as f64 * 2.0), t, 0.025).is_some() {
                    changed.push(t);
                }
            }
            (changed, a.thinking(&sectioned(t, 12, [0.5; 3], 0.0), t))
        };
        go(&mut a, 40.0, None);
        // Bar 21 has just begun: this began with bar 18, at 34 seconds... but
        // it's told of a little after the beat.
        go(&mut a, 40.3, None);
        a.scene_for = 9;
        let (changed, now) = go(&mut a, 40.6, Some((1, 3)));
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert!((changed[0] - 40.5).abs() < 0.04, "{changed:?}");
        assert_eq!((now.bar, now.beat), (Some(4), Some(2)), "{now:?}");
        // Then eight bars from where it began, not from when it was noticed.
        let (changed, _) = go(&mut a, 49.9, Some((1, 7)));
        assert!(changed.is_empty(), "{changed:?}");
        let (changed, now) = go(&mut a, 50.2, Some((1, 8)));
        assert_eq!((changed.len(), now.bar), (1, Some(9)));
        // One it changed for on time needs nothing more.
        a.scene_for = 2;
        let (changed, _) = go(&mut a, 51.0, Some((2, 3)));
        assert!(changed.is_empty(), "{changed:?}");
    }
}
