//! Auto: runs the lights by itself, from what the music is doing.
//!
//! It keeps track of where the song is (silence, a breakdown with no kick, a
//! groove, or going hard) and counts bars, so changes land where a person
//! would put them: something small every 8 bars, more at 16, a whole new
//! scene at 32. A kick coming back after a breakdown is a drop: that starts
//! the count again. No strobe: that stays a person's choice.

use std::time::Duration;

use serde::Serialize;

use crate::color::Rgb;
use crate::driver::{Match, Registry};
use crate::engine::kind_key;
use crate::listen::Ear;
use crate::show::{Effect, Fixture, Height, Layer, Look, Motion};

/// Quieter than this is nothing playing, whatever came before.
const SILENT: f32 = 0.002;
/// So is this much of how loud it has been.
const SILENT_PART: f32 = 0.05;
/// How long before it counts: longer than the gap between two staccato beats.
const SILENT_FOR: f32 = 0.4;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    /// Nothing playing.
    #[default]
    Silent,
    /// Music, but no kick.
    Breakdown,
    Groove,
    Big,
}

/// What it's thinking, for the phones.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Thinking {
    pub on: bool,
    pub mood: Mood,
    /// Bars until something changes.
    pub next: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Auto {
    pub on: bool,
    mood: Mood,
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
    had_tempo: bool,
    palette: usize,
    moves: usize,
    effect: usize,
    shape: usize,
    seed: u32,
}

impl Auto {
    pub fn start(seed: u32) -> Self {
        Self {
            on: true,
            fresh: true,
            seed: seed | 1,
            ..Self::default()
        }
    }

    pub fn thinking(&self) -> Thinking {
        Thinking {
            on: self.on,
            mood: self.mood,
            next: 8 - self.bar.rem_euclid(8) as u32,
        }
    }

    /// Another of `n`, never the same again.
    fn other(&mut self, was: usize, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (was % n + 1 + self.seed as usize % (n - 1)) % n
    }

    fn new_scene(&mut self) {
        self.palette = self.other(self.palette, PALETTES.len());
        self.moves = self.other(self.moves, MOVES.len());
        self.effect = self.other(self.effect, HARD.len());
        self.shape = self.other(self.shape, SHAPES.len());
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
            self.usual += (sound - self.usual) * near(if self.usual == 0.0 { 1.0 } else { 25.0 });
        }
        // No tempo yet: count as if at 120.
        let had = beats.is_some();
        let beats = beats.unwrap_or(t as f64 * 2.0);
        if had != self.had_tempo {
            self.had_tempo = had;
            self.start = beats.round() - (self.bar.max(0) * 4) as f64;
        }
        self.awake += dt;
        let beat = ear.bpm.map_or(0.5, |b| 60.0 / b);
        let since_kick = ear.quiet.unwrap_or(f64::INFINITY);
        if ear.kicks != self.kicks {
            self.kicks = ear.kicks;
            self.run += 1;
        } else if since_kick > beat * 2.5 {
            self.run = 0;
        }

        if self.quiet_for > SILENT_FOR {
            // So a quieter song next isn't taken for silence too.
            self.usual *= 1.0 - near(3.0);
            if self.mood != Mood::Silent || self.fresh {
                self.fresh = false;
                self.mood = Mood::Silent;
                self.bar = 0;
                return fade(500);
            }
            return None;
        }
        if self.mood == Mood::Silent {
            if self.sound_for < 0.15 && !self.fresh {
                return None;
            }
            self.fresh = false;
            self.mood = Mood::Groove;
            self.awake = 0.0;
            self.start = beats.round();
            self.bar = 0;
            self.new_scene();
            return fade(300);
        }
        if self.mood == Mood::Breakdown {
            // Two kicks, not one stray one.
            if self.run >= 2 {
                self.mood = Mood::Big;
                self.start = beats.round() - 1.0;
                self.bar = 0;
                self.new_scene();
                return fade(80);
            }
        } else if since_kick.min(self.awake as f64) > (beat * 6.0).max(2.5) {
            self.mood = Mood::Breakdown;
            self.palette = self.other(self.palette, PALETTES.len());
            return fade(2000);
        }

        let bar = ((beats - self.start + 0.02) / 4.0).floor() as i64;
        if bar <= self.bar {
            return None;
        }
        self.bar = bar;
        if bar % 8 != 0 {
            return None;
        }
        if self.mood != Mood::Breakdown && bar % 16 == 0 {
            // Louder than it has been is going hard, with some give either way.
            let louder = self.now / self.usual.max(1e-6);
            self.mood = match self.mood {
                Mood::Big if louder < 0.95 || bar % 32 == 0 && louder < 1.05 => Mood::Groove,
                Mood::Groove if louder > 1.1 => Mood::Big,
                same => same,
            };
        }
        if bar % 32 == 0 {
            self.new_scene();
        } else if bar % 16 == 0 {
            self.palette = self.other(self.palette, PALETTES.len());
            self.moves = self.other(self.moves, MOVES.len());
        } else {
            match bar / 8 % 3 {
                0 => self.palette = self.other(self.palette, PALETTES.len()),
                1 => self.moves = self.other(self.moves, MOVES.len()),
                _ => self.shape = self.other(self.shape, SHAPES.len()),
            }
        }
        fade(if self.mood == Mood::Breakdown {
            1500
        } else {
            250
        })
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
                (Mood::Silent, _) => (Effect::Solid, Motion::Still, None, 0.35),
                (Mood::Breakdown, true) => (
                    Effect::Fade,
                    CALM_MOVES[self.moves % CALM_MOVES.len()],
                    None,
                    0.7,
                ),
                (Mood::Breakdown, false) => (Effect::Pulse, Motion::Still, None, 0.4),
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
            layers.push(Layer {
                area: Default::default(),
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
        for mood in [Mood::Silent, Mood::Breakdown, Mood::Groove, Mood::Big] {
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
}
