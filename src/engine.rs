//! Turns "what look is on" into DMX channel values, about 40 times a second.
//!
//! A look is described in colours, never in channels, so one "Warm" button
//! works on an RGB par, an RGBW bar and a plain white dimmer alike. Each tick:
//!
//! 1. every light gets a colour and a level from the look's effect, based on
//!    its place in the chain (the order of the light list);
//! 2. the outgoing look and the incoming one are cross-faded;
//! 3. master, blackout and the light's calibration trims are applied;
//! 4. the colour is split into whatever channels that kind of light has.

use std::collections::BTreeSet;
use std::f32::consts::TAU;
use std::time::Duration;

use crate::dmx::UNIVERSE_SIZE;
use crate::show::{Calibration, Effect, Fixture, Look, Profile, Role};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const WHITE: Rgb = Rgb { r: 1.0, g: 1.0, b: 1.0 };
    pub const BLACK: Rgb = Rgb { r: 0.0, g: 0.0, b: 0.0 };

    pub fn parse(hex: &str) -> Rgb {
        let h = hex.trim_start_matches('#');
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
        if h.len() != 6 {
            return Rgb::WHITE;
        }
        Rgb { r: byte(0), g: byte(2), b: byte(4) }
    }

    pub fn hex(self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
    }

    fn scale(self, k: f32) -> Rgb {
        Rgb { r: self.r * k, g: self.g * k, b: self.b * k }
    }

    fn lerp(self, other: Rgb, t: f32) -> Rgb {
        Rgb {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
        }
    }

    fn max(self) -> f32 {
        self.r.max(self.g).max(self.b)
    }

    fn hsv(h: f32, s: f32, v: f32) -> Rgb {
        let h6 = h.rem_euclid(1.0) * 6.0;
        let c = v * s;
        let x = c * (1.0 - ((h6 % 2.0) - 1.0).abs());
        let (r, g, b) = match h6 as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        Rgb { r: r + m, g: g + m, b: b + m }
    }
}

/// The speed slider (0-1) as cycles per second, spread so the slow end is
/// properly slow: 0.03 Hz (half a minute per cycle) up to 3 Hz.
fn hz(speed: f32) -> f32 {
    0.03 * 100f32.powf(speed.clamp(0.0, 1.0))
}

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

/// The colour of light `i` of `n` at time `t` seconds, with its level folded
/// in (so black means off).
pub fn look_color(look: &Look, i: usize, n: usize, t: f32) -> Rgb {
    let palette: Vec<Rgb> = if look.colors.is_empty() {
        vec![Rgb::WHITE]
    } else {
        look.colors.iter().map(|c| Rgb::parse(c)).collect()
    };
    let len = palette.len();
    let n = n.max(1);
    let f = hz(look.speed);
    let color = match look.effect {
        Effect::Solid => palette[0],
        Effect::Split => palette[i % len],
        Effect::Fade => {
            let x = (t * f * len as f32).rem_euclid(len as f32);
            let a = x.floor() as usize % len;
            palette[a].lerp(palette[(a + 1) % len], smooth(x.fract()))
        }
        Effect::Rainbow => Rgb::hsv(t * f + i as f32 / n as f32, 1.0, 1.0),
        Effect::Chase => {
            let lap = t * f;
            let pos = lap.fract() * n as f32;
            let d = (i as f32 + 0.5 - pos).rem_euclid(n as f32);
            let d = d.min(n as f32 - d);
            let level = (1.0 - d / 1.25).max(0.0);
            palette[lap.floor() as usize % len].scale(smooth(level))
        }
        Effect::Pulse => {
            let level = 0.12 + 0.88 * (0.5 - 0.5 * (TAU * t * f).cos());
            palette[i % len].scale(level)
        }
        Effect::Sparkle => {
            let rate = f * 6.0;
            let slot = (t * rate).floor() as u32;
            let phase = (t * rate).fract();
            if hash(i as u32, slot) < 0.3 {
                palette[(hash(slot, i as u32) * len as f32) as usize % len].scale(0.15 + 0.85 * (1.0 - phase))
            } else {
                palette[0].scale(0.15)
            }
        }
        Effect::Strobe => {
            // 1-12 flashes a second. Fast strobe can trigger seizures in
            // photosensitive people; the app warns when this effect is picked.
            let rate = 1.0 + look.speed.clamp(0.0, 1.0) * 11.0;
            if (t * rate).fract() < 0.25 {
                palette[0]
            } else {
                Rgb::BLACK
            }
        }
    };
    color.scale(look.brightness.clamp(0.0, 1.0))
}

/// Raw channel values sent over the top of everything, for the setup wizard
/// to light one channel at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct RawBlock {
    pub start: u16,
    pub values: Vec<u8>,
}

/// Everything the phones can change while the show runs.
#[derive(Debug, Clone)]
pub struct Live {
    pub look: Look,
    pub look_id: Option<String>,
    from: Vec<Rgb>,
    fade_start: f32,
    fade_secs: f32,
    pub master: f32,
    pub blackout: bool,
    /// 0 = blacked out, 1 = not, eased over a quarter of a second.
    dark: f32,
    pub identify: BTreeSet<String>,
    pub raw: Option<RawBlock>,
    /// The colours last sent, per light, before master; the starting point of
    /// the next fade.
    last: Vec<Rgb>,
    /// The colours shown on the phones, per light, after master.
    pub shown: Vec<Rgb>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            look: Look {
                id: String::new(),
                name: "Off".into(),
                colors: vec!["#000000".into()],
                effect: Effect::Solid,
                speed: 0.5,
                brightness: 0.0,
            },
            look_id: None,
            from: vec![],
            fade_start: 0.0,
            fade_secs: 0.0,
            master: 1.0,
            blackout: false,
            dark: 1.0,
            identify: BTreeSet::new(),
            raw: None,
            last: vec![],
            shown: vec![],
        }
    }
}

impl Live {
    /// Start fading to a new look from wherever the lights are now.
    pub fn go(&mut self, look: Look, id: Option<String>, now: f32, fade: Duration) {
        self.from = self.last.clone();
        self.look = look;
        self.look_id = id;
        self.fade_start = now;
        self.fade_secs = fade.as_secs_f32();
    }

    /// Work out one frame. `dt` is the time since the last frame.
    pub fn render(&mut self, fixtures: &[Fixture], profiles: &[Profile], t: f32, dt: f32, out: &mut [u8; UNIVERSE_SIZE]) {
        out.fill(0);
        let n = fixtures.len();
        let fade = if self.fade_secs <= 0.0 { 1.0 } else { ((t - self.fade_start) / self.fade_secs).clamp(0.0, 1.0) };
        let target_dark = if self.blackout { 0.0 } else { 1.0 };
        let step = dt / 0.25;
        self.dark += (target_dark - self.dark).clamp(-step, step);
        let master = self.master.clamp(0.0, 1.0) * self.dark;

        self.last.resize(n, Rgb::BLACK);
        self.shown.resize(n, Rgb::BLACK);
        for (i, fixture) in fixtures.iter().enumerate() {
            let target = look_color(&self.look, i, n, t);
            let from = self.from.get(i).copied().unwrap_or(Rgb::BLACK);
            let mut color = from.lerp(target, smooth(fade));
            self.last[i] = color;
            color = color.scale(master);
            if self.identify.contains(&fixture.id) {
                color = if (t * 3.0).fract() < 0.5 { Rgb::WHITE } else { Rgb::BLACK };
            }
            self.shown[i] = color;
            if let Some(profile) = profiles.iter().find(|p| p.id == fixture.profile) {
                write_fixture(profile, &fixture.calibration, color, fixture.address, out);
            }
        }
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

/// Perceived brightness is far from linear in LED power: square the level so
/// that fades and the master slider feel even.
fn curve(level: f32) -> f32 {
    level.clamp(0.0, 1.0).powi(2)
}

/// Split a colour into one light's channels.
pub fn write_fixture(profile: &Profile, cal: &Calibration, color: Rgb, address: u16, out: &mut [u8; UNIVERSE_SIZE]) {
    let level = (color.max() * cal.level).clamp(0.0, 1.0);
    let hue = if color.max() > 0.0 { color.scale(1.0 / color.max()) } else { Rgb::BLACK };
    let mut r = hue.r * cal.red;
    let mut g = hue.g * cal.green;
    let mut b = hue.b * cal.blue;
    let has_rgb = profile.has(Role::Red) || profile.has(Role::Green) || profile.has(Role::Blue);

    // Use the white and amber emitters for the part of the colour they can
    // make; they are brighter and better looking than mixing RGB.
    let mut w = 0.0;
    let mut a = 0.0;
    if has_rgb && profile.has(Role::White) {
        w = r.min(g).min(b);
        r -= w;
        g -= w;
        b -= w;
        w *= cal.white;
    }
    if has_rgb && profile.has(Role::Amber) {
        a = r.min(g * 2.0);
        r -= a;
        g -= a * 0.5;
    }
    if !has_rgb {
        // A white or single-colour light: just follow the level.
        w = 1.0;
        a = 1.0;
    }

    let has_dimmer = profile.has(Role::Dimmer);
    let k = if has_dimmer { 1.0 } else { curve(level) };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for (offset, ch) in profile.channels.iter().enumerate() {
        let index = address as usize - 1 + offset;
        if index >= UNIVERSE_SIZE {
            break;
        }
        out[index] = match ch.role {
            Role::Dimmer => byte(curve(level)),
            Role::Red => byte(r * k),
            Role::Green => byte(g * k),
            Role::Blue => byte(b * k),
            Role::White => byte(w * k),
            Role::Amber => byte(a * k),
            Role::Uv => 0,
            Role::Fixed => ch.value.unwrap_or(0),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show::{builtin_profiles, Calibration};

    fn profile(id: &str) -> Profile {
        builtin_profiles().into_iter().find(|p| p.id == id).unwrap()
    }

    fn fixture(id: &str, profile: &str, address: u16) -> Fixture {
        Fixture {
            id: id.into(),
            name: id.into(),
            profile: profile.into(),
            address,
            calibration: Calibration::default(),
        }
    }

    fn solid(hex: &str) -> Look {
        Look {
            id: "x".into(),
            name: "x".into(),
            colors: vec![hex.into()],
            effect: Effect::Solid,
            speed: 0.5,
            brightness: 1.0,
        }
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(Rgb::parse("#ff8000").hex(), "#ff8000");
        assert_eq!(Rgb::parse("junk"), Rgb::WHITE);
    }

    #[test]
    fn red_on_a_seven_channel_par_uses_the_dimmer_and_holds_strobe_off() {
        let mut out = [0u8; UNIVERSE_SIZE];
        write_fixture(&profile("par-7"), &Calibration::default(), Rgb::parse("#ff0000"), 10, &mut out);
        assert_eq!(&out[9..16], &[255, 255, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn white_on_rgbw_uses_the_white_emitter() {
        let mut out = [0u8; UNIVERSE_SIZE];
        write_fixture(&profile("rgbw-4"), &Calibration::default(), Rgb::WHITE, 1, &mut out);
        assert_eq!(&out[..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn a_plain_dimmer_follows_the_level_of_any_colour() {
        let mut out = [0u8; UNIVERSE_SIZE];
        write_fixture(&profile("dimmer-1"), &Calibration::default(), Rgb::parse("#0000ff"), 1, &mut out);
        assert_eq!(out[0], 255);
        write_fixture(&profile("dimmer-1"), &Calibration::default(), Rgb::BLACK, 1, &mut out);
        assert_eq!(out[0], 0);
    }

    #[test]
    fn calibration_trims_a_channel() {
        let mut out = [0u8; UNIVERSE_SIZE];
        let cal = Calibration { blue: 0.5, ..Calibration::default() };
        write_fixture(&profile("rgb-3"), &cal, Rgb::WHITE, 1, &mut out);
        assert_eq!(&out[..3], &[255, 255, 128]);
    }

    #[test]
    fn a_look_fades_in_and_master_and_blackout_apply() {
        let profiles = builtin_profiles();
        let fixtures = vec![fixture("a", "rgb-3", 1)];
        let mut live = Live::default();
        let mut out = [0u8; UNIVERSE_SIZE];
        live.render(&fixtures, &profiles, 0.0, 0.025, &mut out);
        live.go(solid("#ff0000"), None, 0.0, Duration::from_secs(1));
        live.render(&fixtures, &profiles, 0.5, 0.025, &mut out);
        assert!(out[0] > 0 && out[0] < 255, "halfway through the fade: {}", out[0]);
        live.render(&fixtures, &profiles, 1.0, 0.025, &mut out);
        assert_eq!(out[0], 255);
        live.master = 0.5;
        live.render(&fixtures, &profiles, 1.1, 0.025, &mut out);
        assert_eq!(out[0], 64, "half master is a quarter power on the curve");
        live.blackout = true;
        for k in 0..20 {
            live.render(&fixtures, &profiles, 1.2 + k as f32 * 0.025, 0.025, &mut out);
        }
        assert_eq!(out[0], 0);
    }

    #[test]
    fn raw_values_win_for_the_setup_wizard() {
        let profiles = builtin_profiles();
        let fixtures = vec![fixture("a", "rgb-3", 1)];
        let mut live = Live { raw: Some(RawBlock { start: 2, values: vec![200] }), ..Live::default() };
        let mut out = [0u8; UNIVERSE_SIZE];
        live.render(&fixtures, &profiles, 0.0, 0.025, &mut out);
        assert_eq!(out[1], 200);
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
            let look = Look { effect, colors: vec!["#ff0000".into(), "#00ff00".into()], ..solid("#fff") };
            for i in 0..5 {
                for k in 0..50 {
                    let c = look_color(&look, i, 5, k as f32 * 0.37);
                    assert!(c.max() <= 1.0001 && c.r >= 0.0 && c.g >= 0.0 && c.b >= 0.0, "{effect:?}");
                }
            }
        }
    }
}
