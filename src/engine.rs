//! Turns "what look is on" into DMX, about 40 times a second.
//!
//! A look is layers of "in this area, these colours doing this". Each tick:
//!
//! 1. every light is given to the topmost layer it can serve: a light that
//!    stays put serves a layer if the patch it lights is in the layer's area
//!    and it can make the colour; a calibrated moving head serves any layer
//!    whose area it can reach, and is aimed there;
//! 2. each light gets its colour from its layer's effect, by its place in the
//!    layer from left to right;
//! 3. the outgoing look and the incoming one are cross-faded;
//! 4. master, blackout and identify are applied;
//! 5. each light's driver turns that into its DMX channels.

use std::collections::{BTreeSet, HashMap};
use std::f32::consts::TAU;
use std::time::Duration;

use serde::Serialize;

use crate::aim::safe;
use crate::color::Rgb;
use crate::dmx::UNIVERSE_SIZE;
use crate::driver::{head_driver_id, ColorKind, Driver, LightState, Match, Registry};
use crate::show::{Effect, Fixture, Layer, Look, Motion, Room, Target, Uses};

/// The speed slider (0-1) as cycles per second, spread so the slow end is
/// properly slow: 0.03 Hz (half a minute per cycle) up to 3 Hz.
fn hz(speed: f32) -> f32 {
    0.03 * 100f32.powf(speed.clamp(0.0, 1.0))
}

/// The time, for effects: seconds, and beats if a tempo has been tapped.
/// Beats are counted up rather than worked out from the seconds, so changing
/// the tempo never makes an effect jump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    pub secs: f32,
    /// Beats so far, and beats a second.
    pub beat: Option<(f32, f32)>,
    /// Flashing on each kick as it's heard: how many so far, and the seconds
    /// since the last.
    pub kick: Option<(u32, f32)>,
}

impl Clock {
    #[cfg(test)]
    fn free(secs: f32) -> Self {
        Self {
            secs,
            beat: None,
            kick: None,
        }
    }

    /// How many times something has gone round that takes `beats` beats, or
    /// goes at the speed slider's own rate with no tempo. The slider's middle
    /// is as given; each sixth either way halves or doubles it. Never faster
    /// than `most` a second.
    fn rounds(&self, speed: f32, beats: f32, most: f32) -> f32 {
        match self.beat {
            Some((count, per_sec)) => {
                let mut per_beat = 2f32.powf(((speed - 0.5) * 6.0).round()) / beats;
                while per_beat * per_sec > most {
                    per_beat *= 0.5;
                }
                count * per_beat
            }
            None => self.secs * hz(speed).min(most),
        }
    }
}

/// A moving head sweeping any faster than this is a blur, and never gets to
/// the ends of its sweep.
const FASTEST_SWEEP: f32 = 0.5;

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A cheap repeatable "random" number in 0-1.
fn hash(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// The colour of light `i` of `n` in a layer at time `t` seconds, with its
/// level folded in (black means off). A light that can't mix (a colour wheel)
/// has no shades between two colours: it changes over during a short dip.
pub fn layer_color(layer: &Layer, i: usize, n: usize, clock: Clock, mixes: bool) -> Rgb {
    let palette: Vec<Rgb> = if layer.colors.is_empty() {
        vec![Rgb::WHITE]
    } else {
        layer.colors.iter().map(|c| Rgb::parse(c)).collect()
    };
    let len = palette.len();
    let n = n.max(1);
    let rounds = |beats: f32| clock.rounds(layer.speed, beats, 6.0);
    let color = match (layer.effect, clock.kick) {
        // On the kicks themselves, wherever they fall.
        (Effect::Strobe, Some((_, since))) => {
            Some(if since < 0.1 { palette[0] } else { Rgb::BLACK })
        }
        (Effect::Pulse, Some((_, since))) => {
            Some(palette[i % len].scale(0.12 + 0.88 * (-since / 0.22).exp()))
        }
        (Effect::Chase, Some((kicks, _))) => {
            let (lap, at) = (kicks as usize / n, kicks as usize % n);
            let level = if i == at { 1.0 } else { 0.0 };
            Some(palette[lap % len].scale(level))
        }
        (Effect::Sparkle, Some((kicks, since))) => {
            let level = if hash(i as u32, kicks) < 0.3 {
                0.15 + 0.85 * (1.0 - since / 0.4).max(0.0)
            } else {
                0.15
            };
            Some(palette[(hash(kicks, i as u32) * len as f32) as usize % len].scale(level))
        }
        _ => None,
    };
    if let Some(c) = color {
        return c.scale(layer.brightness.clamp(0.0, 1.0));
    }
    let color = match layer.effect {
        Effect::Solid => palette[0],
        Effect::Split => palette[i % len],
        Effect::Fade => {
            // Four beats on each colour.
            let x = (rounds(4.0 * len as f32) * len as f32).rem_euclid(len as f32);
            let a = x.floor() as usize % len;
            let (from, to) = (palette[a], palette[(a + 1) % len]);
            if mixes || from == to {
                from.lerp(to, smooth(x.fract()))
            } else {
                let nearest = if x.fract() < 0.5 { from } else { to };
                nearest.scale(((x.fract() - 0.5).abs() * 6.0).min(1.0))
            }
        }
        // Turned off stays off, though it brings its own colours.
        Effect::Rainbow if palette.iter().all(|c| c.max() == 0.0) => Rgb::BLACK,
        Effect::Rainbow => Rgb::hsv(rounds(8.0) + i as f32 / n as f32, 1.0, 1.0),
        Effect::Chase => {
            let lap = rounds(4.0);
            let pos = lap.fract() * n as f32;
            let d = (i as f32 + 0.5 - pos).rem_euclid(n as f32);
            let d = d.min(n as f32 - d);
            let level = (1.0 - d / 1.25).max(0.0);
            palette[lap.floor() as usize % len].scale(smooth(level))
        }
        Effect::Pulse => {
            // Every four beats, brightest right on the first of them.
            let level = 0.12 + 0.88 * (0.5 + 0.5 * (TAU * rounds(4.0)).cos());
            palette[i % len].scale(level)
        }
        Effect::Sparkle => {
            // New twinkles on every beat.
            let twinkles = rounds(6.0) * 6.0;
            let slot = twinkles.floor() as u32;
            let phase = twinkles.fract();
            if hash(i as u32, slot) < 0.3 {
                palette[(hash(slot, i as u32) * len as f32) as usize % len]
                    .scale(0.15 + 0.85 * (1.0 - phase))
            } else {
                palette[0].scale(0.15)
            }
        }
        Effect::Strobe => {
            // A flash on every beat; with no tempo, 1-12 a second. Fast strobe can trigger seizures in
            // photosensitive people; the app warns when this effect is picked.
            let flashes = match clock.beat {
                Some(_) => clock.rounds(layer.speed, 1.0, 12.0),
                None => clock.secs * (1.0 + layer.speed.clamp(0.0, 1.0) * 11.0),
            };
            if flashes.fract() < 0.25 {
                palette[0]
            } else {
                Rgb::BLACK
            }
        }
    };
    color.scale(layer.brightness.clamp(0.0, 1.0))
}

/// The lights as the engine sees them: a light with several heads becomes
/// one light per head (ids `light#1`, `light#2`...), each in its own place.
pub fn expand(fixtures: &[Fixture], registry: &Registry) -> Vec<Fixture> {
    let mut out = Vec::with_capacity(fixtures.len());
    for f in fixtures {
        let heads = registry.get(&f.driver).map_or(0, |d| d.def().heads());
        if heads == 0 {
            out.push(f.clone());
            continue;
        }
        for h in 1..=heads {
            out.push(Fixture {
                id: head_driver_id(&f.id, h),
                name: format!("{} {h}", f.name),
                driver: head_driver_id(&f.driver, h),
                place: f.heads.get(h as usize - 1).copied().flatten().or(f.place),
                aim: None,
                heads: vec![],
                ..f.clone()
            });
        }
    }
    out
}

/// The light a head belongs to (or the light itself).
pub fn parent_id(id: &str) -> &str {
    id.split('#').next().unwrap_or(id)
}

/// What the phones show for each light, in the show's order: a light with
/// heads shows its brightest head, plus each head.
pub fn frame_lights(
    fixtures: &[Fixture],
    units: &[Fixture],
    shown: &[Shown],
) -> Vec<serde_json::Value> {
    let round = |v: f32| (v as f64 * 100.0).round() / 100.0;
    let one = |s: &Shown| {
        serde_json::json!({
            "c": s.color.hex(),
            "at": s.at.map(|(x, y)| match s.z {
                Some(z) => vec![round(x), round(y), round(z)],
                None => vec![round(x), round(y)],
            }),
            "to": s.to.map(|p| p.map(round)),
            "aim": s.aim.map(|(p, t)| [round(p), round(t)]),
        })
    };
    fixtures
        .iter()
        .map(|f| {
            let mine: Vec<&Shown> = units
                .iter()
                .zip(shown)
                .filter(|(u, _)| parent_id(&u.id) == f.id)
                .map(|(_, s)| s)
                .collect();
            match mine.as_slice() {
                [] => serde_json::json!({ "c": "#000000", "at": null }),
                [s] if units.iter().any(|u| u.id == f.id) => one(s),
                heads => {
                    let brightest = heads
                        .iter()
                        .max_by(|a, b| a.color.max().total_cmp(&b.color.max()))
                        .unwrap();
                    serde_json::json!({
                        "c": brightest.color.hex(),
                        "at": null,
                        "heads": heads.iter().map(|s| one(s)).collect::<Vec<_>>(),
                    })
                }
            }
        })
        .collect()
}

/// Why a light is left out of a layer, when that is worth telling someone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    /// It is in the area but cannot make the colour.
    Colour,
    /// It moves but cannot point that far.
    Reach,
    /// Not in the area, or not the kind of light the layer uses: say nothing.
    NotHere,
}

fn is_mover(f: &Fixture, d: &dyn Driver) -> bool {
    d.caps().moves && f.pose().is_some()
}

/// Can this light take part in this layer?
pub fn can_serve(f: &Fixture, d: &dyn Driver, layer: &Layer, room: &Room) -> Result<(), LeftOut> {
    let mover = is_mover(f, d);
    match layer.lights {
        Uses::Fixed if mover => return Err(LeftOut::NotHere),
        Uses::Movers if !mover => return Err(LeftOut::NotHere),
        _ => {}
    }
    if !layer.kinds.is_empty() && !layer.kinds.contains(&kind_key(d).1) {
        return Err(LeftOut::NotHere);
    }
    if !layer.only.is_empty() && !layer.only.iter().any(|id| id == parent_id(&f.id)) {
        return Err(LeftOut::NotHere);
    }
    let in_area = mover
        || layer.area.everywhere()
        || f.place.is_some_and(|p| layer.area.contains(room, p.x, p.y));
    if !in_area {
        return Err(LeftOut::NotHere);
    }
    let makes_colour = match layer.effect {
        Effect::Rainbow => d.caps().color != ColorKind::Single,
        _ => layer
            .colors
            .iter()
            .any(|c| d.color_match(Rgb::parse(c)) != Match::No),
    };
    if !makes_colour {
        return Err(LeftOut::Colour);
    }
    if mover {
        let pose = f.pose().unwrap();
        let caps = d.caps();
        let reachable = layer.area.targets_at(room, layer.height).iter().any(|t| {
            let (x, y) = t.rect.centre();
            pose.aim(
                x as f64,
                y as f64,
                t.aim_z as f64,
                (0.0, 0.0),
                caps.pan_range as f64,
                caps.tilt_range as f64,
            )
            .is_some()
        });
        if !reachable {
            return Err(LeftOut::Reach);
        }
    }
    Ok(())
}

/// Which layer a light serves, and where it sits in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub layer: usize,
    /// Position left to right among the layer's lights, and how many there are.
    pub index: usize,
    pub count: usize,
    /// For a moving head: which target rectangle, and where across it (0-1).
    pub target: Option<(usize, f32)>,
}

/// Give every light to the topmost layer it can serve.
pub fn assign(
    look: &Look,
    fixtures: &[Fixture],
    registry: &Registry,
    room: &Room,
) -> Vec<Option<Slot>> {
    let mut chosen: Vec<Option<usize>> = vec![None; fixtures.len()];
    for (li, layer) in look.layers.iter().enumerate().rev() {
        for (fi, f) in fixtures.iter().enumerate() {
            if chosen[fi].is_none() {
                if let Some(d) = registry.get(&f.driver) {
                    if can_serve(f, d.as_ref(), layer, room).is_ok() {
                        chosen[fi] = Some(li);
                    }
                }
            }
        }
    }

    let x_of = |f: &Fixture, i: usize| -> f32 {
        if let Some(p) = f.place {
            p.x
        } else if let Some(pose) = f.pose() {
            pose.pos[0] as f32
        } else {
            i as f32 * 1e-3 // unplaced: keep chain order
        }
    };

    let mut slots = vec![None; fixtures.len()];
    for (li, layer) in look.layers.iter().enumerate() {
        let mut members: Vec<usize> = (0..fixtures.len())
            .filter(|&i| chosen[i] == Some(li))
            .collect();
        members.sort_by(|&a, &b| x_of(&fixtures[a], a).total_cmp(&x_of(&fixtures[b], b)));
        let movers: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| {
                registry
                    .get(&fixtures[i].driver)
                    .is_some_and(|d| is_mover(&fixtures[i], d.as_ref()))
            })
            .collect();
        let targets = layer.area.targets_at(room, layer.height).len().max(1);
        for (index, &fi) in members.iter().enumerate() {
            let target = movers.iter().position(|&m| m == fi).map(|j| {
                // Movers are dealt out across the target rectangles, then
                // spread evenly across each one.
                let t = j % targets;
                let in_t = movers.len().div_ceil(targets).max(1);
                let k = j / targets;
                (t, (k as f32 + 0.5) / in_t as f32)
            });
            slots[fi] = Some(Slot {
                layer: li,
                index,
                count: members.len(),
                target,
            });
        }
    }
    slots
}

/// One moving head's place among the others.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Turn {
    /// Where across its target it holds still (0-1).
    across: f32,
    /// How far behind the first it runs when they move, in rounds.
    phase: f32,
    /// From -1 (furthest left of all the movers) to 1.
    side: f32,
    /// Whether others share its target.
    shared: bool,
}

/// Where a moving head in a layer should point right now.
fn target_point(
    layer: &Layer,
    target: &Target,
    place: Turn,
    clock: Clock,
    room: &Room,
) -> (f32, f32, f32) {
    let r = target.rect;
    let (x0, x1) = (r.x0.min(r.x1), r.x0.max(r.x1));
    let (y0, y1) = (r.y0.min(r.y1), r.y0.max(r.y1));
    let (cx, cy) = r.centre();
    let (w, h) = (x1 - x0, y1 - y0);
    let cz = layer.z.unwrap_or(target.aim_z);
    if layer.motion == Motion::Still {
        return (x0 + w * place.across, cy, cz);
    }
    // Pointed at one spot there's no area to fill: it moves about the spot.
    let least = 0.18 * room.width.min(room.depth);
    let reach = |size: f32, part: f32| if size < 0.3 { least } else { part * size };
    let tune = room.moves.get(&layer.motion).copied().unwrap_or_default();
    // As big as they like, so long as it fits in the room.
    let wide = (reach(w, 0.42) * tune.size).min(room.width / 2.0);
    let deep = (reach(h, 0.4) * tune.deep).min(room.depth / 2.0);
    // There and back in eight beats.
    let swings = clock.rounds(layer.speed, 8.0, FASTEST_SWEEP) * tune.pace;
    let phase = place.phase * tune.apart;
    let wave = |rounds: f32| (TAU * rounds).sin();
    let a = swings + phase;
    // Side by side, unless each has a spot to itself.
    let lane = if place.shared { wide * place.side } else { 0.0 };
    let (dx, dy) = match layer.motion {
        Motion::Still => (0.0, 0.0),
        Motion::Sweep => (wide * wave(a), 0.0),
        Motion::Circle => {
            let most = room.width.min(room.depth) / 2.0;
            let rad = (reach(w.min(h), 0.35) * tune.size).min(most);
            (rad * (TAU * a).cos(), rad * wave(a))
        }
        // Half as often: it crosses the middle twice a round.
        Motion::Eight => {
            let a = swings * 0.5 + phase;
            (wide * wave(a), 0.7 * deep * wave(2.0 * a))
        }
        Motion::Wave => (lane, deep * wave(swings - 0.2 * tune.apart * place.side)),
        Motion::Fan => (wide * place.side * (0.5 - 0.5 * (TAU * swings).cos()), 0.0),
        // Rates that never line up, so it never looks like a pattern.
        Motion::Roam => (
            wide * (0.6 * wave(0.43 * swings + phase) + 0.4 * wave(0.71 * swings + 2.3 * phase)),
            deep * (0.6 * wave(0.37 * swings + 1.7 * phase)
                + 0.4 * wave(0.83 * swings + 0.6 * phase)),
        ),
    };
    // By a wall there's only room on one side, so the middle moves in.
    let fit = |c: f32, by: f32, most: f32| {
        if (0.0..=most).contains(&c) && by * 2.0 <= most {
            c.clamp(by, most - by)
        } else {
            c
        }
    };
    let (mx, my) = (fit(cx, wide, room.width), fit(cy, deep, room.depth));
    // On a wall it moves across and up the wall, not out of it.
    let near = 0.05;
    let up = layer.z.is_some_and(|z| z > 0.1);
    let (x, y, z) = if up && (cy < near || cy > room.depth - near) {
        (mx + dx, cy, fit(cz, deep, room.ceiling) + dy)
    } else if up && (cx < near || cx > room.width - near) {
        (cx, my + dx, fit(cz, deep, room.ceiling) + dy)
    } else {
        (mx + dx, my + dy, cz)
    };
    // The area may reach past the walls; the beam shouldn't.
    let keep = |v: f32, most: f32, was: f32| v.clamp(0f32.min(was), most.max(was));
    (
        keep(x, room.width, cx),
        keep(y, room.depth, cy),
        keep(z, room.ceiling, cz),
    )
}

/// Raw channel values sent over the top of everything, for the setup wizard
/// to light one channel at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct RawBlock {
    pub start: u16,
    pub values: Vec<u8>,
}

/// What the phones are shown for one light.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shown {
    pub color: Rgb,
    /// Where its light lands on the plan.
    pub at: Option<(f32, f32)>,
    /// How high above the floor a moving head is aimed there.
    pub z: Option<f32>,
    /// Where a moving head's beam really ends, from the pan and tilt it is
    /// sent: past the point it's aimed through, on the floor or a wall.
    pub to: Option<[f32; 3]>,
    /// The pan and tilt a moving head is sent, in degrees.
    pub aim: Option<(f32, f32)>,
}

/// A group fader: every light in a zone, or every light of a kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub key: String,
    pub name: String,
    pub level: f32,
}

/// Groups a light belongs to by kind: "kind:Movers", "kind:SlimPAR".
pub fn kind_key(d: &dyn Driver) -> (String, String) {
    let name = if d.caps().moves {
        "Movers".to_string()
    } else {
        d.def()
            .short
            .clone()
            .unwrap_or_else(|| d.def().name.clone())
    };
    (format!("kind:{name}"), name)
}

/// Everything the phones can change while the show runs.
#[derive(Debug, Clone)]
pub struct Live {
    pub look: Look,
    pub look_id: Option<String>,
    from: HashMap<String, LightState>,
    fade_start: f32,
    fade_secs: f32,
    pub master: f32,
    pub blackout: bool,
    /// 0 = blacked out, 1 = not, eased over a quarter of a second.
    dark: f32,
    pub identify: BTreeSet<String>,
    /// Lights under direct control (aim calibration), master ignored.
    pub manual: HashMap<String, LightState>,
    pub raw: Option<RawBlock>,
    /// The state last sent to each light, before master: where fades start.
    last: HashMap<String, LightState>,
    pub shown: Vec<Shown>,
    /// A look held on over the top while a finger is down, at full.
    pub flash: Option<Look>,
    /// Group fader levels by key (zone:… or kind:…); missing means full.
    pub levels: HashMap<String, f32>,
    /// The groups there are, worked out each frame, for the phones.
    pub groups: Vec<Group>,
    /// Tapped tempo, beats per minute: sets every effect's speed.
    pub tempo: Option<f32>,
    /// Beats counted since it started, at whatever tempo it was then.
    beats: f64,
    /// The beats movement has gone through, at so many times the beat. Kept
    /// apart so a change of pace carries on from where the heads are.
    moved: f64,
    /// What the audio input hears, and whether the lights keep time with it.
    pub ear: crate::listen::Ear,
    pub follow: bool,
    /// Effects go at this many times the beat: a quarter is once a bar.
    /// Movement speeds up and slows down with them.
    pub times: f32,
    /// Flash on each kick that's heard instead.
    pub hits: bool,
    /// Choosing the looks itself, from the music.
    pub auto: crate::auto::Auto,
    kicks: (u32, f32),
    /// Half beats to shift by, when the beat has been put in the wrong place.
    pub shift: u8,
    /// Milliseconds to land earlier (or, below 0, later).
    pub early: f32,
    /// Bumped to have the listener work the tempo out afresh.
    pub listen_again: u32,
    /// Only these lights (when any), these left dark, these kept one colour.
    pub solo: BTreeSet<String>,
    pub out: BTreeSet<String>,
    pub hold: HashMap<String, Rgb>,
    /// Which set list is running and where in it.
    pub cue: Option<(String, usize)>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            look: Look {
                id: String::new(),
                name: "Off".into(),
                layers: vec![],
            },
            look_id: None,
            from: HashMap::new(),
            fade_start: 0.0,
            fade_secs: 0.0,
            master: 1.0,
            blackout: false,
            dark: 1.0,
            identify: BTreeSet::new(),
            manual: HashMap::new(),
            raw: None,
            last: HashMap::new(),
            shown: vec![],
            flash: None,
            levels: HashMap::new(),
            groups: vec![],
            tempo: None,
            beats: 0.0,
            moved: 0.0,
            ear: Default::default(),
            follow: false,
            times: 1.0,
            hits: false,
            auto: Default::default(),
            kicks: (0, -10.0),
            shift: 0,
            early: 0.0,
            listen_again: 0,
            solo: BTreeSet::new(),
            out: BTreeSet::new(),
            hold: HashMap::new(),
            cue: None,
        }
    }
}

fn lerp_aim(a: Option<(f32, f32)>, b: Option<(f32, f32)>, t: f32) -> Option<(f32, f32)> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)),
        (_, b) => b.or(a),
    }
}

impl Live {
    /// Someone tapped: that was a beat, whatever it had counted to.
    pub fn tap(&mut self) {
        self.beats = self.beats.round();
        self.shift = 0;
    }

    /// The colour a light (or the first head of it) is showing, before master.
    pub fn color_of(&self, id: &str) -> Rgb {
        self.last
            .iter()
            .filter(|(k, _)| parent_id(k) == id)
            .map(|(_, s)| s.color)
            .max_by(|a, b| a.max().total_cmp(&b.max()))
            .unwrap_or(Rgb::WHITE)
    }

    /// Start fading to a new look from wherever the lights are now.
    pub fn go(&mut self, look: Look, id: Option<String>, now: f32, fade: Duration) {
        self.from = self.last.clone();
        self.look = look;
        self.look_id = id;
        self.fade_start = now;
        self.fade_secs = fade.as_secs_f32();
    }

    /// Work out one frame. `dt` is the time since the last frame.
    pub fn render(
        &mut self,
        fixtures: &[Fixture],
        registry: &Registry,
        room: &Room,
        t: f32,
        dt: f32,
        out: &mut [u8; UNIVERSE_SIZE],
    ) {
        out.fill(0);
        if self.auto.on {
            let beats = self.tempo.map(|_| self.beats);
            if let Some(over) = self.auto.listen(&self.ear, beats, t, dt) {
                let mut look = self.auto.look(fixtures, registry);
                // Not every room has a stage: anywhere will do.
                for l in &mut look.layers {
                    l.area.zones.retain(|z| room.zone(z).is_some());
                }
                self.go(look, None, t, over);
            }
        }
        let fade = if self.fade_secs <= 0.0 {
            1.0
        } else {
            ((t - self.fade_start) / self.fade_secs).clamp(0.0, 1.0)
        };
        let fade = smooth(fade);
        let target_dark = if self.blackout { 0.0 } else { 1.0 };
        let step = dt / 0.25;
        self.dark += (target_dark - self.dark).clamp(-step, step);
        let master = self.master.clamp(0.0, 1.0) * self.dark;

        let heard = self.ear.beat.filter(|_| self.follow);
        if let Some(b) = heard {
            self.tempo = Some(b.bpm as f32);
        }
        let per_sec = self.tempo.filter(|b| *b > 0.0).map(|b| b / 60.0);
        let on = (per_sec.unwrap_or(0.0) * dt) as f64;
        let before = self.beats;
        self.beats += on;
        if let Some(b) = heard {
            // Ease onto the beat that's heard, a little fast or slow, so
            // nothing on stage ever jumps.
            let off = b.beats_at(t as f64 + self.early as f64 / 1000.0) - self.beats;
            self.beats += (off - off.round()).clamp(-0.15 * on, 0.15 * on);
        }
        if self.kicks.0 != self.ear.kicks {
            self.kicks = (self.ear.kicks, t);
        }
        self.moved += (self.beats - before) * self.times as f64;
        let moves = Clock {
            secs: t,
            // The beat's own rate, so what's too fast is judged before it's
            // doubled: twice as fast is always twice as fast.
            beat: per_sec.map(|p| (self.moved as f32, p)),
            kick: None,
        };
        let clock = Clock {
            secs: t,
            beat: per_sec.map(|p| {
                let beats = (self.beats + self.shift as f64 * 0.5) * self.times as f64;
                (beats as f32, p * self.times)
            }),
            kick: (self.follow && self.hits).then_some((self.kicks.0, t - self.kicks.1)),
        };

        let look = self.look.clone();
        let slots = assign(&look, fixtures, registry, room);
        let flash = self.flash.clone();
        let flash_slots = flash.as_ref().map(|f| assign(f, fixtures, registry, room));
        self.shown.clear();
        let mut last = HashMap::with_capacity(fixtures.len());

        // The groups: zones first, then each kind of light.
        let mut groups: Vec<Group> = room
            .zones
            .iter()
            .map(|z| Group {
                key: format!("zone:{}", z.id),
                name: z.name.clone(),
                level: 1.0,
            })
            .collect();
        for f in fixtures {
            if let Some(d) = registry.get(&f.driver) {
                let (key, name) = kind_key(d.as_ref());
                if !groups.iter().any(|g| g.key == key) {
                    groups.push(Group {
                        key,
                        name,
                        level: 1.0,
                    });
                }
            }
        }
        for g in &mut groups {
            g.level = self
                .levels
                .get(&g.key)
                .copied()
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
        }

        // The moving heads from left to right: who goes first in a wave.
        let mut order: Vec<(f64, usize)> = fixtures
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.pose().map(|p| (p.pos[0], i)))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let movers = order.len();

        for (fi, fixture) in fixtures.iter().enumerate() {
            let rank = order.iter().position(|&(_, i)| i == fi).unwrap_or(0);
            let Some(driver) = registry.get(&fixture.driver) else {
                self.shown.push(Shown::default());
                continue;
            };
            let caps = driver.caps();
            let before = self.last.get(&fixture.id).copied().unwrap_or_default();

            // What a look wants from the light: its state, the floor height
            // where it points, and where (and how high) it lands.
            let wanted = |look: &Look, slot: Option<Slot>| {
                let mut want = LightState {
                    aim: before.aim,
                    ..LightState::default()
                };
                let mut floor_z = 0.0;
                let mut aimed_at = None;
                if let Some(slot) = slot {
                    let layer = &look.layers[slot.layer];
                    want.color = layer_color(
                        layer,
                        slot.index,
                        slot.count,
                        clock,
                        caps.color == ColorKind::Mix,
                    );
                    want.gobo = layer.gobo.as_deref().and_then(|g| driver.def().gobo(g));
                    if let (Some((ti, across)), Some(pose)) = (slot.target, fixture.pose()) {
                        if let Some(target) = layer.area.targets_at(room, layer.height).get(ti) {
                            let place = Turn {
                                across,
                                phase: rank as f32 / movers.max(1) as f32,
                                side: (2 * rank + 1) as f32 / movers.max(1) as f32 - 1.0,
                                shared: layer.only.len() != 1,
                            };
                            let (x, y, z) = target_point(layer, target, place, moves, room);
                            floor_z = room.floor_at(x, y);
                            aimed_at = Some((x, y, z));
                            let near = before.aim.unwrap_or((0.0, 0.0));
                            let (p, tl) = pose.aim_closest(
                                x as f64,
                                y as f64,
                                z as f64,
                                (near.0 as f64, near.1 as f64),
                                caps.pan_range as f64,
                                caps.tilt_range as f64,
                            );
                            want.aim = Some((p as f32, tl as f32));
                        }
                    }
                }
                (want, floor_z, aimed_at)
            };
            let (want, mut floor_z, mut aimed_at) = wanted(&look, slots[fi]);

            // Cross-fade from where it was when this look started.
            let from = self.from.get(&fixture.id).copied().unwrap_or_default();
            let mut state = LightState {
                color: from.color.lerp(want.color, fade),
                aim: lerp_aim(from.aim, want.aim, fade),
                zoom: want.zoom,
                gobo: want.gobo,
            };
            last.insert(fixture.id.clone(), state);
            let pid = parent_id(&fixture.id);
            if let Some(held) = self.hold.get(pid) {
                state.color = *held;
            }

            // Group faders: its kind, and the zone its light lands in.
            let (kind, _) = kind_key(driver.as_ref());
            let spot = aimed_at
                .map(|(x, y, _)| (x, y))
                .or(fixture.place.map(|p| (p.x, p.y)));
            let mut level = self.levels.get(&kind).copied().unwrap_or(1.0);
            if let Some((x, y)) = spot {
                for z in room.zones.iter().filter(|z| z.rect.contains(x, y)) {
                    level *= self
                        .levels
                        .get(&format!("zone:{}", z.id))
                        .copied()
                        .unwrap_or(1.0);
                }
            }
            state.color = state.color.scale(master * level.clamp(0.0, 1.0));

            // A flash goes over the top, at full, and lets go at once.
            if let Some((flash, fs)) = flash.as_ref().zip(flash_slots.as_ref()) {
                if fs[fi].is_some() {
                    let (w, fz, at) = wanted(flash, fs[fi]);
                    state = LightState {
                        color: w.color.scale(self.dark),
                        aim: w.aim.or(state.aim),
                        zoom: w.zoom,
                        gobo: w.gobo,
                    };
                    floor_z = fz;
                    aimed_at = at;
                }
            }
            if self.out.contains(pid) || (!self.solo.is_empty() && !self.solo.contains(pid)) {
                state.color = Rgb::BLACK;
            }

            if self.identify.contains(pid) {
                state.color = if (t * 3.0).fract() < 0.5 {
                    Rgb::WHITE
                } else {
                    Rgb::BLACK
                };
            }
            if let Some(manual) = self.manual.get(pid) {
                state = *manual;
                // Never quite to the end stops, by hand either.
                let (pan, tilt) = (caps.pan_range as f64, caps.tilt_range as f64);
                let (pan, tilt) = (safe(pan) as f32, safe(tilt) as f32);
                let keep = |(p, t): (f32, f32)| (p.clamp(-pan, pan), t.clamp(-tilt, tilt));
                state.aim = state.aim.map(keep);
                last.insert(fixture.id.clone(), state);
            }

            // Where it lands on the plan: the spot it's aimed at (a person's
            // head, say), or for a light steered by hand, where the beam meets
            // the floor.
            let steered = self.manual.contains_key(pid);
            let lit = state.color.max() > 0.0;
            let (at, z) = match (fixture.pose(), state.aim) {
                (Some(_), _) if !steered && lit && aimed_at.is_some() => {
                    let (x, y, z) = aimed_at.unwrap();
                    (Some((x, y)), Some(z))
                }
                (Some(pose), Some((p, tl))) if lit => (
                    pose.floor_hit(p as f64, tl as f64, floor_z as f64)
                        .map(|(x, y)| (x as f32, y as f32)),
                    Some(floor_z),
                ),
                (Some(_), _) => (None, None),
                _ => (fixture.place.map(|p| (p.x, p.y)), None),
            };
            if crate::trace::on() && caps.moves {
                crate::trace::record(serde_json::json!({
                    "light": fixture.name,
                    "target": aimed_at,
                    "want": want.aim,
                    "sent": state.aim,
                    "lands": at,
                    "z": z,
                }));
            }
            let to = fixture
                .pose()
                .zip(state.aim)
                .filter(|_| lit)
                .map(|(pose, (p, tl))| {
                    let size = [room.width, room.depth, room.ceiling].map(f64::from);
                    pose.lands(p as f64, tl as f64, size).map(|v| v as f32)
                });
            self.shown.push(Shown {
                color: state.color,
                at,
                z,
                to,
                aim: state.aim.filter(|_| caps.moves),
            });

            let start = fixture.address as usize - 1;
            let end = (start + driver.def().channels.len()).min(UNIVERSE_SIZE);
            if start < end {
                driver.render(&state, &fixture.calibration, &mut out[start..end]);
            }
        }
        self.groups = groups;
        self.last = last;

        if let Some(raw) = &self.raw {
            for (k, v) in raw.values.iter().enumerate() {
                let ch = raw.start as usize + k;
                if (1..=UNIVERSE_SIZE).contains(&ch) {
                    out[ch - 1] = *v;
                }
            }
        }
    }
}

/// For the app: which lights each layer of a look will use, and which lights
/// in its area it can't (and why), so people know what to expect.
pub fn explain(
    look: &Look,
    fixtures: &[Fixture],
    registry: &Registry,
    room: &Room,
) -> serde_json::Value {
    let slots = assign(look, fixtures, registry, room);
    let layers: Vec<serde_json::Value> = look
        .layers
        .iter()
        .enumerate()
        .map(|(li, layer)| {
            let mut used = vec![];
            let mut skipped = vec![];
            for (fi, f) in fixtures.iter().enumerate() {
                let Some(d) = registry.get(&f.driver) else {
                    continue;
                };
                if slots[fi].is_some_and(|s| s.layer == li) {
                    let note = if is_mover(f, d.as_ref()) {
                        Some("aimed here".to_string())
                    } else {
                        match layer.colors.first().map(|c| d.color_match(Rgb::parse(c))) {
                            Some(Match::Close { name }) => Some(format!("closest it has: {name}")),
                            _ => None,
                        }
                    };
                    used.push(serde_json::json!({ "id": f.id, "name": f.name, "note": note }));
                } else {
                    match can_serve(f, d.as_ref(), layer, room) {
                        Err(why @ (LeftOut::Colour | LeftOut::Reach)) => skipped
                            .push(serde_json::json!({ "id": f.id, "name": f.name, "why": why })),
                        Ok(()) => skipped.push(
                            serde_json::json!({ "id": f.id, "name": f.name, "why": "covered" }),
                        ),
                        Err(LeftOut::NotHere) => {}
                    }
                }
            }
            serde_json::json!({ "used": used, "skipped": skipped })
        })
        .collect();
    serde_json::json!({ "layers": layers })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aim::{solve, Sample};
    use crate::show::{AimCalibration, Area, Calibration, Height, Part, Place, Tune};

    fn fixture(id: &str, driver: &str, address: u16, place: Option<(f32, f32)>) -> Fixture {
        Fixture {
            id: id.into(),
            name: id.into(),
            driver: driver.into(),
            address,
            calibration: Calibration::default(),
            place: place.map(|(x, y)| Place { x, y, r: 1.0 }),
            mount: None,
            heads: vec![],
            aim: None,
        }
    }

    fn layer(hex: &str, area: Area) -> Layer {
        Layer {
            area,
            colors: vec![hex.into()],
            effect: Effect::Solid,
            speed: 0.5,
            brightness: 1.0,
            lights: Uses::All,
            motion: Motion::Still,
            height: Default::default(),
            z: None,
            gobo: None,
            kinds: vec![],
            only: vec![],
        }
    }

    fn look(layers: Vec<Layer>) -> Look {
        Look {
            id: "x".into(),
            name: "x".into(),
            layers,
        }
    }

    fn stage_part(part: Part) -> Area {
        Area {
            zones: vec!["stage".into()],
            part: Some(part),
            rect: None,
        }
    }

    /// A moving head hung over the front of the stage, calibrated from
    /// synthetic marks.
    fn mover(id: &str, address: u16) -> Fixture {
        let rot = nalgebra::Rotation3::from_euler_angles(std::f64::consts::PI, 0.0, 0.0)
            .inverse()
            .into_inner();
        mover_at(id, address, rot, nalgebra::Vector3::new(5.0, 4.5, 5.0))
    }

    /// A moving head standing on the floor in front of the stage, facing up.
    fn standing_mover(id: &str, address: u16) -> Fixture {
        mover_at(
            id,
            address,
            nalgebra::Matrix3::identity(),
            nalgebra::Vector3::new(5.0, 6.0, 0.3),
        )
    }

    fn mover_at(
        id: &str,
        address: u16,
        rot: nalgebra::Matrix3<f64>,
        pos: nalgebra::Vector3<f64>,
    ) -> Fixture {
        let samples = [(2.0, 1.0), (8.0, 1.0), (8.0, 3.2), (2.0, 3.2), (5.0, 2.0)]
            .iter()
            .map(|&(x, y)| {
                let d = (rot * (nalgebra::Vector3::new(x, y, 0.0) - pos)).normalize();
                Sample {
                    x,
                    y,
                    z: 0.0,
                    pan: d.y.atan2(d.x).to_degrees(),
                    tilt: d.z.acos().to_degrees(),
                    ceiling: false,
                }
            })
            .collect::<Vec<_>>();
        let pose = solve(&samples).unwrap();
        Fixture {
            aim: Some(AimCalibration {
                samples,
                pose: Some(pose),
                draft: vec![],
                near: None,
                at: None,
            }),
            ..fixture(id, "generic-wash-rgbw-14", address, None)
        }
    }

    const FIRST: Turn = Turn {
        across: 0.5,
        phase: 0.0,
        side: 0.0,
        shared: true,
    };

    #[test]
    fn every_movement_moves_and_stays_in_the_room() {
        let room = Room::default();
        let everywhere = crate::show::Rect {
            x0: 0.0,
            y0: 0.0,
            x1: room.width,
            y1: room.depth,
        };
        let spot = |x: f32, y: f32| crate::show::Rect {
            x0: x - 0.04,
            y0: y - 0.04,
            x1: x + 0.04,
            y1: y + 0.04,
        };
        let spots = [
            (everywhere, None),
            (spot(3.0, 2.0), None),
            (spot(0.0, 0.0), None),
            (spot(3.0, 0.0), Some(1.5)),
            (spot(0.0, 2.0), Some(1.5)),
        ];
        for motion in [
            Motion::Sweep,
            Motion::Circle,
            Motion::Eight,
            Motion::Wave,
            Motion::Fan,
            Motion::Roam,
        ] {
            for (rect, z) in spots {
                for shared in [true, false] {
                    let l = Layer {
                        motion,
                        z,
                        ..layer("#ffffff", Area::default())
                    };
                    let target = Target { rect, aim_z: 0.0 };
                    let place = Turn {
                        across: 0.17,
                        phase: 0.0,
                        side: -0.67,
                        shared,
                    };
                    let mut path = vec![];
                    for i in 0..400 {
                        let p =
                            target_point(&l, &target, place, clock(i as f32 * 0.1, 120.0), &room);
                        assert!(
                            (-0.05..=room.width + 0.05).contains(&p.0)
                                && (-0.05..=room.depth + 0.05).contains(&p.1)
                                && (0.0..=room.ceiling).contains(&p.2),
                            "{motion:?} left the room: {p:?}"
                        );
                        path.push(p);
                    }
                    let far = path
                        .iter()
                        .map(|p| {
                            let q = path[0];
                            (p.0 - q.0).hypot(p.1 - q.1).hypot(p.2 - q.2)
                        })
                        .fold(0.0, f32::max);
                    assert!(far > 0.3, "{motion:?} at {rect:?} only moved {far}");
                    // Nothing jumps: a tenth of a beat is a small step.
                    for w in path.windows(2) {
                        let step = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
                        assert!(step < 0.12 * room.width, "{motion:?} jumped {step}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_movement_can_be_made_to_suit_the_room() {
        let mut room = Room {
            width: 6.0,
            depth: 4.0,
            ..Room::default()
        };
        let l = Layer {
            motion: Motion::Circle,
            ..layer("#ffffff", Area::default())
        };
        let target = Target {
            rect: crate::show::Rect {
                x0: 2.96,
                y0: 1.96,
                x1: 3.04,
                y1: 2.04,
            },
            aim_z: 0.0,
        };
        let place = |phase: f32| Turn {
            across: 0.5,
            phase,
            side: 0.0,
            shared: true,
        };
        let radius = |room: &Room, at: f32| {
            let (x, y, _) = target_point(&l, &target, place(0.0), clock(at, 120.0), room);
            (x - 3.0).hypot(y - 2.0)
        };
        let usual = radius(&room, 1.0);
        for (size, want) in [(2.0, 2.0 * usual), (0.5, 0.5 * usual), (4.0, 2.0)] {
            let tune = Tune {
                size,
                apart: 0.0,
                ..Tune::default()
            };
            room.moves.insert(Motion::Circle, tune);
            // Still round, all the way: never squashed against a wall.
            for i in 0..80 {
                let r = radius(&room, i as f32 * 0.1);
                assert!((r - want).abs() < 0.01, "{size}: {r} not {want}");
            }
            // All in step.
            let at = |phase| target_point(&l, &target, place(phase), clock(3.0, 120.0), &room);
            assert_eq!(at(0.0), at(0.6));
        }
        // It's kept with the room.
        let kept: Room = serde_json::from_str(&serde_json::to_string(&room).unwrap()).unwrap();
        assert_eq!(kept.moves, room.moves);
    }

    fn clock(beats: f32, bpm: f32) -> Clock {
        Clock {
            secs: 0.0,
            beat: Some((beats, bpm / 60.0)),
            kick: None,
        }
    }

    fn frame(live: &mut Live, fixtures: &[Fixture], t: f32) -> [u8; UNIVERSE_SIZE] {
        let mut out = [0u8; UNIVERSE_SIZE];
        live.render(
            fixtures,
            &Registry::new(&[]),
            &Room::default(),
            t,
            0.025,
            &mut out,
        );
        out
    }

    #[test]
    fn a_look_fades_in_and_master_and_blackout_apply() {
        let fixtures = vec![fixture("a", "rgb-3", 1, None)];
        let mut live = Live::default();
        frame(&mut live, &fixtures, 0.0);
        live.go(
            look(vec![layer("#ff0000", Area::default())]),
            None,
            0.0,
            Duration::from_secs(1),
        );
        let out = frame(&mut live, &fixtures, 0.5);
        assert!(
            out[0] > 0 && out[0] < 255,
            "halfway through the fade: {}",
            out[0]
        );
        assert_eq!(frame(&mut live, &fixtures, 1.0)[0], 255);
        live.master = 0.5;
        assert_eq!(
            frame(&mut live, &fixtures, 1.1)[0],
            64,
            "half master is a quarter power on the curve"
        );
        live.blackout = true;
        let mut out = [0; UNIVERSE_SIZE];
        for k in 0..20 {
            out = frame(&mut live, &fixtures, 1.2 + k as f32 * 0.025);
        }
        assert_eq!(out[0], 0);
    }

    #[test]
    fn flash_solo_out_hold_and_group_levels() {
        let fixtures = vec![
            fixture("a", "rgb-3", 1, None),
            fixture("b", "rgb-3", 4, None),
        ];
        let mut live = Live::default();
        live.go(
            look(vec![layer("#ff0000", Area::default())]),
            None,
            0.0,
            Duration::ZERO,
        );
        let out = frame(&mut live, &fixtures, 0.0);
        assert_eq!((out[0], out[3]), (255, 255));
        // A flash goes over the top at full, even with master down.
        live.master = 0.2;
        live.flash = Some(look(vec![layer("#0000ff", Area::default())]));
        let out = frame(&mut live, &fixtures, 0.1);
        assert_eq!((out[0], out[2]), (0, 255));
        live.flash = None;
        live.master = 1.0;
        // Solo one light, leave one out, and hold a colour.
        live.solo.insert("a".into());
        let out = frame(&mut live, &fixtures, 0.2);
        assert_eq!((out[0], out[3]), (255, 0));
        live.solo.clear();
        live.out.insert("a".into());
        let out = frame(&mut live, &fixtures, 0.3);
        assert_eq!((out[0], out[3]), (0, 255));
        live.out.clear();
        live.hold.insert("b".into(), Rgb::parse("#00ff00"));
        let out = frame(&mut live, &fixtures, 0.4);
        assert_eq!((out[0], out[3], out[4]), (255, 0, 255));
        live.hold.clear();
        // A group fader for their kind dims them both.
        let key = live
            .groups
            .iter()
            .find(|g| g.key.starts_with("kind:"))
            .unwrap()
            .key
            .clone();
        live.levels.insert(key, 0.5);
        let out = frame(&mut live, &fixtures, 0.5);
        assert!(out[0] > 0 && out[0] < 255 && out[0] == out[3]);
    }

    #[test]
    fn a_tapped_tempo_breathes_every_four_beats_and_sweeps_every_eight() {
        let clock = |beats: f32, bpm: f32| Clock {
            secs: 0.0,
            beat: Some((beats, bpm / 60.0)),
            kick: None,
        };
        let l = Layer {
            effect: Effect::Pulse,
            motion: Motion::Sweep,
            ..layer("#ffffff", Area::default())
        };
        let level = |beats| layer_color(&l, 0, 1, clock(beats, 95.0), true).r;
        assert!(level(0.0) > 0.99 && level(2.0) < 0.13 && level(4.0) > 0.99);
        // Strobe: one flash a beat, on the beat, however fast the music.
        let strobe = Layer {
            effect: Effect::Strobe,
            ..l.clone()
        };
        for bpm in [60.0, 95.0, 123.0, 174.0] {
            let lit = |beats: f32| layer_color(&strobe, 0, 1, clock(beats, bpm), true).r > 0.5;
            for beat in 0..8 {
                assert!(lit(beat as f32 + 0.01), "dark on beat {beat}");
            }
            let flashes = (50..850)
                .filter(|i| lit(*i as f32 / 100.0 + 0.005) && !lit(*i as f32 / 100.0 - 0.005))
                .count();
            assert_eq!(flashes, 8, "at {bpm} bpm");
        }
        let target = Target {
            rect: crate::show::Rect {
                x0: 0.0,
                y0: 0.0,
                x1: 2.0,
                y1: 2.0,
            },
            aim_z: 0.0,
        };
        let x = |beats| target_point(&l, &target, FIRST, clock(beats, 95.0), &Room::default()).0;
        assert!((x(2.0) - 1.84).abs() < 0.01, "far right after two beats");
        assert!((x(6.0) - 0.16).abs() < 0.01, "far left after six");
        // However fast the slider, the heads can keep up.
        let fast = Clock {
            secs: 0.0,
            beat: Some((1.0, 3.0)),
            kick: None,
        };
        assert!(fast.rounds(1.0, 8.0, FASTEST_SWEEP) * 3.0 <= FASTEST_SWEEP);
    }

    #[test]
    fn flashes_on_each_kick_when_asked() {
        let strobe = Layer {
            effect: Effect::Strobe,
            ..layer("#ffffff", Area::default())
        };
        let lit = |since: f32| {
            let c = Clock {
                kick: Some((3, since)),
                ..clock(0.6, 120.0)
            };
            layer_color(&strobe, 0, 1, c, true).r > 0.5
        };
        assert!(lit(0.0) && lit(0.08) && !lit(0.12) && !lit(5.0));
    }

    #[test]
    fn movement_goes_at_the_chosen_pace_without_jumping() {
        let mut live = Live {
            tempo: Some(150.0),
            ..Live::default()
        };
        let mut t = 0.0;
        let mut go = |live: &mut Live, times: f32| {
            let from = live.moved;
            live.times = times;
            for _ in 0..40 {
                t += 0.025;
                live.render(
                    &[],
                    &Registry::new(&[]),
                    &Room::default(),
                    t,
                    0.025,
                    &mut [0; UNIVERSE_SIZE],
                );
                assert!(live.moved - from < 5.1);
            }
            live.moved - from
        };
        // Two and a half beats in a second.
        for (times, beats) in [(1.0, 2.5), (2.0, 5.0), (0.5, 1.25), (0.25, 0.625)] {
            assert!((go(&mut live, times) - beats).abs() < 0.01, "{times}");
        }
    }

    #[test]
    fn a_tap_puts_the_beat_there() {
        let mut live = Live {
            tempo: Some(120.0),
            ..Live::default()
        };
        frame(&mut live, &[], 0.3);
        frame(&mut live, &[], 0.6);
        live.tap();
        assert_eq!(live.beats.fract(), 0.0);
    }

    #[test]
    fn following_the_input_eases_onto_its_beat() {
        let mut live = Live {
            follow: true,
            ..Live::default()
        };
        // Heard: 120 a minute, a beat falling on every half second and a bit.
        live.ear.beat = Some(crate::beat::Beat {
            at: 0.2,
            beats: 7.0,
            bpm: 120.0,
        });
        let mut before = 0.0;
        for i in 1..=200 {
            frame(&mut live, &[], i as f32 * 0.025);
            let step = live.beats - before;
            assert!((0.04..0.06).contains(&step), "never jumps: {step}");
            before = live.beats;
        }
        assert_eq!(live.tempo, Some(120.0));
        // t = 5.0 s is 0.6 of a beat past one.
        assert!((live.beats.fract() - 0.6).abs() < 0.02, "{}", live.beats);
    }

    #[test]
    fn each_mover_can_have_its_own_spot() {
        let fixtures = vec![mover("a", 1), mover("b", 20)];
        let spot = |id: &str, x: f32| Layer {
            only: vec![id.into()],
            lights: Uses::Movers,
            ..layer(
                "#0000ff",
                Area {
                    rect: Some(crate::show::Rect {
                        x0: x - 0.1,
                        y0: 1.9,
                        x1: x + 0.1,
                        y1: 2.1,
                    }),
                    ..Area::default()
                },
            )
        };
        let mut live = Live::default();
        live.go(
            look(vec![spot("a", 7.0), spot("b", 3.0)]),
            None,
            0.0,
            Duration::ZERO,
        );
        frame(&mut live, &fixtures, 0.0);
        for (i, x) in [(0, 7.0), (1, 3.0)] {
            let shown = live.shown[i];
            assert!((shown.at.unwrap().0 - x).abs() < 0.01, "{shown:?}");
            assert!(shown.to.is_some(), "the beam ends somewhere");
        }
    }

    #[test]
    fn a_colour_wheel_fades_by_changing_over_in_the_dark() {
        let l = Layer {
            effect: Effect::Fade,
            colors: vec!["#ff0000".into(), "#0000ff".into()],
            ..layer("#ff0000", Area::default())
        };
        let at = |beats: f32, mixes| {
            let clock = Clock {
                secs: 0.0,
                beat: Some((beats, 2.0)),
                kick: None,
            };
            layer_color(&l, 0, 1, clock, mixes)
        };
        assert_eq!(at(1.0, false), Rgb::parse("#ff0000"));
        assert_eq!(at(3.0, false), Rgb::parse("#0000ff"));
        assert!(at(2.0, false).max() < 0.05, "dark as the wheel turns");
        let half = at(2.0, true);
        assert!(half.r > 0.4 && half.b > 0.4, "a mixing light blends");
    }

    #[test]
    fn a_layer_can_be_for_just_one_kind_of_light() {
        let fixtures = vec![
            fixture("par", "chauvet-slimpar-56-3", 1, None),
            fixture("bar", "chauvet-4bar-lt-quadbt-4", 4, None),
        ];
        let mut live = Live::default();
        let only = |hex: &str, kind: &str| Layer {
            kinds: vec![kind.into()],
            ..layer(hex, Area::default())
        };
        live.go(
            look(vec![only("#ff0000", "SlimPAR"), only("#0000ff", "4-bar")]),
            None,
            0.0,
            Duration::ZERO,
        );
        let out = frame(&mut live, &fixtures, 0.0);
        assert_eq!(&out[0..3], &[255, 0, 0], "the par is red");
        assert_eq!((out[3], out[5]), (0, 255), "the bar is blue");
    }

    #[test]
    fn a_look_can_put_a_shape_in_the_beam() {
        let fixtures = vec![Fixture {
            driver: "beamz-panther-40-11".into(),
            ..mover("m", 1)
        }];
        let gobo = |name: Option<&str>| {
            let mut live = Live::default();
            live.go(
                look(vec![Layer {
                    gobo: name.map(Into::into),
                    ..layer("#ffffff", Area::default())
                }]),
                None,
                0.0,
                Duration::ZERO,
            );
            frame(&mut live, &fixtures, 0.0)[6]
        };
        assert_eq!(gobo(None), 0);
        assert_eq!(gobo(Some("Shape 3")), 55);
        assert_eq!(gobo(Some("Shape 3 shaking")), 164);
        assert_eq!(gobo(Some("nothing it has")), 0);
    }

    #[test]
    fn left_of_the_stage_red_only_lights_the_left() {
        let fixtures = vec![
            fixture("left", "rgb-3", 1, Some((2.0, 2.0))),
            fixture("right", "rgb-3", 4, Some((8.0, 2.0))),
            fixture("crowd", "rgb-3", 7, Some((5.0, 8.0))),
        ];
        let mut live = Live::default();
        live.go(
            look(vec![layer("#ff0000", stage_part(Part::Left))]),
            None,
            0.0,
            Duration::ZERO,
        );
        let out = frame(&mut live, &fixtures, 0.0);
        assert_eq!(&out[0..9], &[255, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn each_head_of_a_bar_is_its_own_light() {
        // A 4-bar across the stage: heads 1-2 on the left, 3-4 on the right.
        let at = |x| Some(Place { x, y: 2.0, r: 1.0 });
        let bar = Fixture {
            heads: vec![at(1.5), at(2.5), at(7.5), at(8.5)],
            ..fixture("bar", "chauvet-4bar-lt-quadbt-19", 1, None)
        };
        let registry = Registry::new(&[]);
        let units = expand(std::slice::from_ref(&bar), &registry);
        assert_eq!(units.len(), 4);
        let mut live = Live::default();
        live.go(
            look(vec![layer("#ff0000", stage_part(Part::Left))]),
            None,
            0.0,
            Duration::ZERO,
        );
        let mut out = [0u8; UNIVERSE_SIZE];
        live.render(&units, &registry, &Room::default(), 1.0, 0.025, &mut out);
        // programs off, dimmer full, no strobe; red on heads 1 and 2 only
        assert_eq!(&out[0..3], &[0, 255, 0]);
        assert_eq!(&out[3..11], &[255, 0, 0, 0, 255, 0, 0, 0]);
        assert_eq!(&out[11..19], &[0; 8]);
        let lights = frame_lights(std::slice::from_ref(&bar), &units, &live.shown);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0]["c"], "#ff0000");
        assert_eq!(lights[0]["heads"].as_array().unwrap().len(), 4);
        // flashing the bar flashes every head
        live.identify.insert("bar".into());
        live.render(&units, &registry, &Room::default(), 1.0, 0.025, &mut out);
        assert_eq!(&out[11..15], &[255, 255, 255, 0], "white, not amber");
    }

    #[test]
    fn upper_layers_win_and_lights_that_cannot_make_the_colour_fall_through() {
        let fixtures = vec![
            fixture("rgb", "rgb-3", 1, Some((2.0, 2.0))),
            fixture("white", "dimmer-1", 4, Some((2.5, 2.0))),
        ];
        let mut live = Live::default();
        let l = look(vec![
            layer("#ffffff", Area::default()),
            layer("#ff0000", stage_part(Part::Left)),
        ]);
        live.go(l.clone(), None, 0.0, Duration::ZERO);
        let out = frame(&mut live, &fixtures, 0.0);
        assert_eq!(&out[0..3], &[255, 0, 0], "the RGB light goes red");
        assert_eq!(
            out[3], 255,
            "the white light can't, so it stays on the white layer underneath"
        );

        let why = explain(&l, &fixtures, &Registry::new(&[]), &Room::default());
        assert_eq!(why["layers"][1]["used"][0]["id"], "rgb");
        assert_eq!(why["layers"][1]["skipped"][0]["why"], "colour");
    }

    #[test]
    fn a_mover_is_aimed_into_the_area_and_lands_there() {
        let fixtures = vec![mover("m", 1)];
        let mut live = Live::default();
        let area = Area {
            zones: vec!["stage".into()],
            part: Some(Part::Right),
            rect: None,
        };
        live.go(
            look(vec![layer("#0000ff", area)]),
            None,
            0.0,
            Duration::ZERO,
        );
        let out = frame(&mut live, &fixtures, 0.0);
        assert!(out[5] > 0, "dimmer up");
        let (x, y) = live.shown[0].at.expect("beam lands somewhere");
        assert!(
            x > 6.3 && x < 9.0 && y > 0.0 && y < 4.0,
            "on the right of the stage: {x},{y}"
        );
    }

    #[test]
    fn movers_can_be_sent_to_the_audience() {
        let fixtures = vec![mover("m", 1)];
        let mut live = Live::default();
        let area = Area {
            zones: vec!["audience".into()],
            part: None,
            rect: None,
        };
        live.go(
            look(vec![layer("#ffffff", area)]),
            None,
            0.0,
            Duration::ZERO,
        );
        frame(&mut live, &fixtures, 0.0);
        let (_, y) = live.shown[0].at.expect("beam lands");
        assert!(y > 5.0, "in the audience: {y}");
    }

    #[test]
    fn movers_aim_at_the_floor_at_people_or_up_into_the_air() {
        let area = Area {
            zones: vec!["stage".into()],
            part: Some(Part::Centre),
            rect: None,
        };
        let aim = |fixtures: &[Fixture], height| {
            let mut live = Live::default();
            live.go(
                look(vec![Layer {
                    height,
                    ..layer("#ffffff", area.clone())
                }]),
                None,
                0.0,
                Duration::ZERO,
            );
            frame(&mut live, fixtures, 0.0);
            live.last["m"].aim
        };
        // Hung over the stage, pointing down.
        let hung = vec![mover("m", 1)];
        let pose = hung[0].pose().unwrap();
        let (p, t) = aim(&hung, Height::Floor).unwrap();
        let (x, y) = pose
            .floor_hit(p as f64, t as f64, 0.0)
            .expect("the floor aim hits the floor");
        assert!(
            (x - 5.0).abs() < 0.1 && (y - 2.0).abs() < 0.1,
            "centre of the stage: {x},{y}"
        );
        let (p, t) = aim(&hung, Height::People).unwrap();
        let (_, y) = pose.floor_hit(p as f64, t as f64, 0.0).unwrap();
        assert!(
            y < 2.0 - 0.1,
            "aiming at chests, the beam carries on and lands nearer the light: {y}"
        );
        // Standing on the floor, facing up: it can.
        let standing = vec![standing_mover("m", 1)];
        let pose = standing[0].pose().unwrap();
        let (p, t) = aim(&standing, Height::Air).expect("reaches up");
        assert!(
            pose.floor_hit(p as f64, t as f64, 0.0).is_none(),
            "beams in the air never reach the floor"
        );
    }

    #[test]
    fn manual_control_and_raw_channels_win() {
        let fixtures = vec![fixture("a", "rgb-3", 1, None)];
        let mut live = Live::default();
        live.manual.insert(
            "a".into(),
            LightState {
                color: Rgb::parse("#00ff00"),
                ..LightState::default()
            },
        );
        live.raw = Some(RawBlock {
            start: 3,
            values: vec![99],
        });
        let out = frame(&mut live, &fixtures, 0.0);
        assert_eq!(&out[0..3], &[0, 255, 99]);
    }

    #[test]
    fn every_effect_stays_in_range() {
        for effect in [
            Effect::Solid,
            Effect::Split,
            Effect::Fade,
            Effect::Chase,
            Effect::Rainbow,
            Effect::Pulse,
            Effect::Sparkle,
            Effect::Strobe,
        ] {
            let l = Layer {
                effect,
                colors: vec!["#ff0000".into(), "#00ff00".into()],
                ..layer("#fff", Area::default())
            };
            let off = Layer {
                colors: vec!["#000000".into()],
                ..l.clone()
            };
            for i in 0..5 {
                for k in 0..50 {
                    let dark = layer_color(&off, i, 5, Clock::free(k as f32 * 0.37), k % 2 == 0);
                    assert_eq!(dark, Rgb::BLACK, "{effect:?} lit up while off");
                    let c = layer_color(&l, i, 5, Clock::free(k as f32 * 0.37), k % 2 == 0);
                    assert!(
                        c.max() <= 1.0001 && c.r >= 0.0 && c.g >= 0.0 && c.b >= 0.0,
                        "{effect:?}"
                    );
                }
            }
        }
    }
}
