//! Drivers: the translation layer between what biglight wants a light to do
//! and the DMX channels that particular model of light understands.
//!
//! The engine only ever speaks in [`LightState`]: a colour (with brightness
//! folded in), optionally where to point and how wide the beam is. A
//! [`Driver`] turns that into channel values, doing the best the light can
//! (nearest slot on a colour wheel, white emitter for whites, and so on), and
//! reports its [`Caps`] so the rest of the app knows what each light is able
//! to do - which lights can make red, which ones can move.
//!
//! Adding support for a light:
//! - Almost always: add a JSON file to `drivers/` describing its channels
//!   ([`DriverDef`]). It is built into the binary automatically.
//! - For a light that cannot be described that way (odd pan/tilt encodings,
//!   channels that mean different things in different ranges...): implement
//!   [`Driver`] in Rust and add it to [`code_drivers`].

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::color::Rgb;
use crate::show::Calibration;

include!(concat!(env!("OUT_DIR"), "/drivers.rs"));

/// Something a DMX channel can control, in our terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cap {
    /// Master brightness.
    Dimmer,
    Red,
    Green,
    Blue,
    White,
    Amber,
    Uv,
    /// Pan, coarse byte (or the only byte).
    Pan,
    PanFine,
    Tilt,
    TiltFine,
    /// Pan/tilt motor speed: held at `value` (usually 0 = fastest).
    Speed,
    /// Shutter: `open` while the light is on, `closed` while it is off.
    Shutter,
    /// One of several groups of LEDs that only switch on and off: they light
    /// one after another as the level rises, for a light with no dimmer.
    Step,
    /// A colour wheel: the nearest of `slots` is chosen.
    ColorWheel,
    /// A gobo wheel: the shape a look asks for, else the first slot (open).
    Gobo,
    /// Beam width: 0 narrow, 255 wide unless `value` says otherwise.
    Zoom,
    /// Always sent as `value`: strobe off, manual mode, no reset...
    Fixed,
    /// Left alone: another head of the same light owns it.
    Skip,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub value: u8,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelDef {
    /// `role` was the name before drivers; still accepted.
    #[serde(alias = "role")]
    pub cap: Cap,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    /// For a light with several heads (a 4-bar, say): which head, from 1.
    /// Channels without a head belong to the whole light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<u8>,
}

impl ChannelDef {
    pub fn new(cap: Cap) -> Self {
        Self {
            cap,
            value: None,
            label: None,
            open: None,
            closed: None,
            slots: vec![],
            head: None,
        }
    }
}

/// A light model described by its channels: what `drivers/*.json` contain,
/// and what the "work it out for me" wizard makes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriverDef {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// What to call one of these when it's added ("SlimPAR" → SlimPAR 1, 2...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Degrees of pan the full DMX range covers, for moving heads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan_range: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt_range: Option<f32>,
    /// For a light with no colour mixing: the colour it makes (white if unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The shape that makes the best target when lining its beam up on a spot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub channels: Vec<ChannelDef>,
    /// How to set the light up by hand, one step per line. `{address}`,
    /// `{address3}` (zero-padded) and `{channels}` are filled in per light.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<String>,
    /// Shipped with biglight (read-only), rather than made in the app.
    #[serde(default)]
    pub builtin: bool,
}

/// What the engine asks of one light.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LightState {
    /// Colour with brightness folded in; black is off.
    pub color: Rgb,
    /// Pan and tilt in degrees from the centre of their range.
    pub aim: Option<(f32, f32)>,
    /// 0 narrow - 1 wide.
    pub zoom: Option<f32>,
    /// Which of the gobo channel's slots; its first (open) if none.
    pub gobo: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorKind {
    /// Mixes any colour (RGB and friends).
    Mix,
    /// Picks from a colour wheel.
    Wheel,
    /// Makes one colour only (white, or `DriverDef::color`).
    Single,
}

/// What a light can do, for the planner and the app.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Caps {
    pub color: ColorKind,
    pub moves: bool,
    pub zoom: bool,
    pub pan_range: f32,
    pub tilt_range: f32,
}

/// How well a light can make a colour.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Match {
    Exact,
    /// The nearest it has, e.g. a colour wheel slot.
    Close {
        name: String,
    },
    No,
}

pub trait Driver: Send + Sync {
    /// Identity and channel list (the channel count sets how many DMX
    /// addresses the light takes).
    fn def(&self) -> &DriverDef;
    fn caps(&self) -> Caps;
    fn color_match(&self, color: Rgb) -> Match;
    /// Write one frame into `out`, which is exactly this light's channels.
    fn render(&self, state: &LightState, cal: &Calibration, out: &mut [u8]);
}

impl DriverDef {
    /// How many separately controlled heads: 0 for an ordinary light.
    pub fn heads(&self) -> u8 {
        self.channels
            .iter()
            .filter_map(|c| c.head)
            .max()
            .unwrap_or(0)
    }

    /// The driver for one head: its own channels, the shared ones it needs,
    /// and the other heads' channels left alone. A shared dimmer is held
    /// full and a shared shutter open, since every head needs them; each
    /// head's brightness goes into its colour.
    pub fn head(&self, h: u8) -> DriverDef {
        let channels = self
            .channels
            .iter()
            .map(|c| match c.head {
                Some(x) if x == h => ChannelDef {
                    head: None,
                    ..c.clone()
                },
                Some(_) => ChannelDef::new(Cap::Skip),
                None => match c.cap {
                    Cap::Dimmer => ChannelDef {
                        cap: Cap::Fixed,
                        value: Some(255),
                        ..c.clone()
                    },
                    Cap::Shutter => ChannelDef {
                        cap: Cap::Fixed,
                        value: Some(c.open.unwrap_or(255)),
                        ..c.clone()
                    },
                    _ => c.clone(),
                },
            })
            .collect();
        DriverDef {
            id: head_driver_id(&self.id, h),
            name: format!("{} · head {h}", self.name),
            channels,
            ..self.clone()
        }
    }
}

impl DriverDef {
    /// The slot of its gobo wheel to line its beam up with, if one's good.
    pub fn target_gobo(&self) -> Option<usize> {
        self.target.as_deref().and_then(|name| self.gobo(name))
    }

    /// The slot of its gobo wheel with this name.
    pub fn gobo(&self, name: &str) -> Option<usize> {
        let ch = self.channels.iter().find(|c| c.cap == Cap::Gobo)?;
        ch.slots.iter().position(|s| s.name == name)
    }
}

pub fn head_driver_id(id: &str, h: u8) -> String {
    format!("{id}#{h}")
}

/// The driver for any light described by a [`DriverDef`].
pub struct ChannelDriver {
    def: DriverDef,
    caps: Caps,
    single: Rgb,
}

/// Lights square perceived brightness: square the level so fades look even.
pub fn curve(level: f32) -> f32 {
    level.clamp(0.0, 1.0).powi(2)
}

impl ChannelDriver {
    pub fn new(def: DriverDef) -> Self {
        let has = |c: Cap| def.channels.iter().any(|ch| ch.cap == c);
        let color = if has(Cap::Red) || has(Cap::Green) || has(Cap::Blue) {
            ColorKind::Mix
        } else if has(Cap::ColorWheel) {
            ColorKind::Wheel
        } else {
            ColorKind::Single
        };
        let caps = Caps {
            color,
            moves: has(Cap::Pan) || has(Cap::Tilt),
            zoom: has(Cap::Zoom),
            pan_range: def.pan_range.unwrap_or(540.0),
            tilt_range: def.tilt_range.unwrap_or(270.0),
        };
        let single = def.color.as_deref().map(Rgb::parse).unwrap_or(Rgb::WHITE);
        Self { def, caps, single }
    }

    fn has(&self, cap: Cap) -> bool {
        self.def.channels.iter().any(|c| c.cap == cap)
    }

    fn wheel(&self) -> Option<&ChannelDef> {
        self.def.channels.iter().find(|c| c.cap == Cap::ColorWheel)
    }

    /// The colour wheel slot nearest a colour, and how far off it is.
    fn nearest_slot(&self, color: Rgb) -> Option<(&Slot, f32)> {
        self.wheel()?
            .slots
            .iter()
            .filter_map(|s| s.color.as_deref().map(|c| (s, Rgb::parse(c))))
            .filter(|(_, c)| c.is_all_at_once() == color.is_all_at_once())
            .map(|(s, c)| (s, c.distance(color)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

const CLOSE_ENOUGH: f32 = 0.45;

impl Driver for ChannelDriver {
    fn def(&self) -> &DriverDef {
        &self.def
    }

    fn caps(&self) -> Caps {
        self.caps
    }

    fn color_match(&self, color: Rgb) -> Match {
        match self.caps.color {
            ColorKind::Mix | ColorKind::Single if color.is_all_at_once() => Match::No,
            ColorKind::Mix => Match::Exact,
            ColorKind::Wheel => match self.nearest_slot(color) {
                Some((_, d)) if d < 0.05 => Match::Exact,
                Some((slot, d)) if d < CLOSE_ENOUGH => Match::Close {
                    name: slot.name.clone(),
                },
                _ => Match::No,
            },
            ColorKind::Single => {
                let d = if self.single == Rgb::WHITE {
                    // A white light can do whites and pale tints.
                    color.saturation()
                } else {
                    self.single.distance(color)
                };
                if d < 0.05 {
                    Match::Exact
                } else if d < CLOSE_ENOUGH {
                    Match::Close {
                        name: "white".into(),
                    }
                } else {
                    Match::No
                }
            }
        }
    }

    fn render(&self, state: &LightState, cal: &Calibration, out: &mut [u8]) {
        let color = state.color;
        let mut level = (color.max() * cal.level).clamp(0.0, 1.0);
        if level > 0.0 && self.color_match(color) == Match::No {
            level = 0.0; // better dark than the wrong colour
        }
        // Colours are picked on screens, where a little of another colour
        // barely shows; an LED at 10% glows plainly and washes the colour
        // out. Screen values to light, as a screen does (gamma 2.2).
        let hue = color.hue();
        let light = |v: f32| v.clamp(0.0, 1.0).powf(2.2);
        let (mut r, mut g, mut b) = (
            light(hue.r) * cal.red,
            light(hue.g) * cal.green,
            light(hue.b) * cal.blue,
        );
        let mut w = 0.0;
        let mut a = 0.0;
        match self.caps.color {
            ColorKind::Mix => {
                // White and amber emitters make their part of the colour
                // better than mixing RGB does.
                if self.has(Cap::White) {
                    w = r.min(g).min(b);
                    r -= w;
                    g -= w;
                    b -= w;
                    w *= cal.white;
                }
                if self.has(Cap::Amber) {
                    // Only the warm part above any blue goes to amber, so
                    // white stays white rather than turning orange.
                    let base = b.min(r).min(g);
                    a = (r - base).min((g - base) * 2.0).max(0.0);
                    r -= a;
                    g -= a * 0.5;
                }
            }
            ColorKind::Wheel | ColorKind::Single => {
                w = 1.0;
                a = 1.0;
            }
        }

        let has_dimmer = self.has(Cap::Dimmer);
        let k = if has_dimmer { 1.0 } else { curve(level) };
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let (pan, tilt) = state.aim.unwrap_or((0.0, 0.0));
        let to16 =
            |deg: f32, range: f32| ((deg / range + 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16;
        let pan16 = to16(pan, self.caps.pan_range);
        let tilt16 = to16(tilt, self.caps.tilt_range);
        let wheel_value = self.nearest_slot(color).map(|(s, _)| s.value);

        let steps = self
            .def
            .channels
            .iter()
            .filter(|c| c.cap == Cap::Step)
            .count();
        // At least one group for as long as the light is on at all.
        let mut steps_on = (curve(level) * steps as f32 - 1e-3).ceil().max(0.0) as usize;
        if level > 0.0 {
            steps_on = steps_on.max(1);
        }

        for (ch, slot) in self.def.channels.iter().zip(out.iter_mut()) {
            if ch.cap == Cap::Skip {
                continue;
            }
            *slot = match ch.cap {
                Cap::Dimmer => byte(curve(level)),
                Cap::Red => byte(r * k),
                Cap::Green => byte(g * k),
                Cap::Blue => byte(b * k),
                Cap::White => byte(w * k),
                Cap::Amber => byte(a * k),
                Cap::Uv => 0,
                Cap::Pan => (pan16 >> 8) as u8,
                Cap::PanFine => (pan16 & 0xFF) as u8,
                Cap::Tilt => (tilt16 >> 8) as u8,
                Cap::TiltFine => (tilt16 & 0xFF) as u8,
                Cap::Speed => ch.value.unwrap_or(0),
                Cap::Shutter => {
                    if level > 0.0 {
                        ch.open.unwrap_or(255)
                    } else {
                        ch.closed.unwrap_or(0)
                    }
                }
                Cap::Step => {
                    if steps_on > 0 {
                        steps_on -= 1;
                        ch.open.unwrap_or(255)
                    } else {
                        ch.closed.unwrap_or(0)
                    }
                }
                // Some lights glow from their colour channel alone, so theirs
                // has a `closed` value for when they should be dark.
                Cap::ColorWheel if level <= 0.0 && ch.closed.is_some() => ch.closed.unwrap_or(0),
                Cap::ColorWheel => wheel_value.or(ch.value).unwrap_or(0),
                Cap::Gobo => state
                    .gobo
                    .and_then(|g| ch.slots.get(g))
                    .or(ch.slots.first())
                    .map(|s| s.value)
                    .or(ch.value)
                    .unwrap_or(0),
                Cap::Zoom => state.zoom.map(byte).or(ch.value).unwrap_or(128),
                Cap::Fixed => ch.value.unwrap_or(0),
                Cap::Skip => *slot,
            };
        }
    }
}

/// Drivers written in Rust, for lights a JSON file cannot describe.
/// Add yours here.
fn code_drivers() -> Vec<Arc<dyn Driver>> {
    vec![]
}

pub fn builtin_defs() -> Vec<DriverDef> {
    BUILTIN_DRIVERS
        .iter()
        .map(|(file, text)| {
            let mut def: DriverDef = serde_json::from_str(text)
                .unwrap_or_else(|e| panic!("drivers/{file} is not a valid driver: {e}"));
            def.builtin = true;
            def
        })
        .collect()
}

/// Every driver available: built in, in Rust, and made in the app.
pub struct Registry {
    list: Vec<Arc<dyn Driver>>,
    by_id: HashMap<String, usize>,
    /// How many of `list` are real light types; the rest are single heads.
    shown: usize,
}

impl Registry {
    pub fn new(custom: &[DriverDef]) -> Self {
        let mut list: Vec<Arc<dyn Driver>> = builtin_defs()
            .into_iter()
            .map(|d| Arc::new(ChannelDriver::new(d)) as Arc<dyn Driver>)
            .collect();
        list.extend(code_drivers());
        list.extend(custom.iter().cloned().map(|mut d| {
            d.builtin = false;
            Arc::new(ChannelDriver::new(d)) as Arc<dyn Driver>
        }));
        let shown = list.len();
        // Each head of a many-headed light gets a driver of its own, so the
        // engine can treat the heads as separate lights.
        let heads: Vec<Arc<dyn Driver>> = list
            .iter()
            .flat_map(|d| {
                (1..=d.def().heads())
                    .map(|h| Arc::new(ChannelDriver::new(d.def().head(h))) as Arc<dyn Driver>)
            })
            .collect();
        list.extend(heads);
        let by_id = list
            .iter()
            .enumerate()
            .map(|(i, d)| (d.def().id.clone(), i))
            .collect();
        Self { list, by_id, shown }
    }

    pub fn get(&self, id: &str) -> Option<&Arc<dyn Driver>> {
        self.by_id.get(id).map(|&i| &self.list[i])
    }

    pub fn all(&self) -> &[Arc<dyn Driver>] {
        &self.list[..self.shown]
    }

    /// The list the app shows: each driver with what it can do.
    pub fn describe(&self) -> serde_json::Value {
        serde_json::Value::Array(
            self.all()
                .iter()
                .map(|d| {
                    let mut v = serde_json::to_value(d.def()).unwrap_or_default();
                    v["caps"] = serde_json::to_value(d.caps()).unwrap_or_default();
                    v
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panthers_line_up_with_their_target_shape() {
        for json in [
            include_str!("../drivers/beamz-panther-40-9.json"),
            include_str!("../drivers/beamz-panther-40-11.json"),
        ] {
            let def: DriverDef = serde_json::from_str(json).unwrap();
            assert!(def.target_gobo().is_some());
            assert_eq!(def.target_gobo(), def.gobo("Shape 2"));
        }
    }

    fn driver(id: &str) -> Arc<dyn Driver> {
        Registry::new(&[])
            .get(id)
            .cloned()
            .unwrap_or_else(|| panic!("no driver {id}"))
    }

    fn render(id: &str, state: LightState) -> Vec<u8> {
        let d = driver(id);
        let mut out = vec![0; d.def().channels.len()];
        d.render(&state, &Calibration::default(), &mut out);
        out
    }

    fn lit(hex: &str) -> LightState {
        LightState {
            color: Rgb::parse(hex),
            ..LightState::default()
        }
    }

    #[test]
    fn a_light_without_a_dimmer_dims_by_lighting_fewer_groups() {
        let groups = |hex: &str| {
            let out = render("beamz-revo-9-burst-14", lit(hex));
            assert_eq!(out[13], 70, "still red");
            out[3..12].iter().filter(|v| **v == 255).count()
        };
        assert_eq!(groups("#ff0000"), 9);
        assert_eq!(groups("#b40000"), 5);
        assert_eq!(groups("#800000"), 3);
        assert_eq!(groups("#100000"), 1);
    }

    #[test]
    fn every_builtin_driver_loads_with_unique_ids() {
        let reg = Registry::new(&[]);
        assert!(reg.all().len() >= 11);
        let mut ids: Vec<_> = reg.all().iter().map(|d| d.def().id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), reg.all().len());
    }

    #[test]
    fn red_on_a_seven_channel_par() {
        assert_eq!(
            render("par-7", lit("#ff0000")),
            vec![255, 255, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            render("chauvet-slimpar-56-7", lit("#ff0000")),
            vec![255, 0, 0, 0, 0, 0, 255]
        );
        // A screen blue with a touch of red and green is blue on an LED.
        let blue = render("chauvet-slimpar-56-7", lit("#1b3dff"));
        assert!(blue[0] <= 2 && blue[1] <= 15 && blue[2] == 255, "{blue:?}");
        assert_eq!(
            render("chauvet-4bar-lt-quadbt-6", lit("#0000ff")),
            vec![0, 0, 255, 0, 255, 0]
        );
        let revo = render("beamz-revo-9-burst-14", lit("#ff0000"));
        assert_eq!(&revo[..4], &[0, 0, 0, 255]);
        assert_eq!(revo[13], 70, "red picked on the colour channel");
        assert_eq!(
            render("beamz-revo-9-burst-14", lit("#000000")),
            [0; 14],
            "nothing at all while dark: it glows from the colour channel alone"
        );
        let orange = render("chauvet-4bar-lt-quadbt-4", lit("#ff8000"));
        assert!(
            orange[3] > 0 && orange[2] == 0,
            "amber helps make orange: {orange:?}"
        );
    }

    #[test]
    fn white_on_rgbw_uses_the_white_emitter() {
        assert_eq!(render("rgbw-4", lit("#ffffff")), vec![0, 0, 0, 255]);
    }

    #[test]
    fn a_white_light_will_not_pretend_to_be_red() {
        let d = driver("dimmer-1");
        assert_eq!(d.color_match(Rgb::parse("#ff0000")), Match::No);
        assert_ne!(d.color_match(Rgb::parse("#fff4e0")), Match::No);
        assert_eq!(render("dimmer-1", lit("#ff0000")), vec![0]);
        assert_eq!(render("dimmer-1", lit("#ffffff")), vec![255]);
    }

    #[test]
    fn only_the_revo_lights_all_its_colours_at_once() {
        let r = Registry::new(&[]);
        let all = Rgb::parse(Rgb::ALL_AT_ONCE);
        let revo = r.get("beamz-revo-9-burst-14").unwrap();
        let sends = |c: Rgb| {
            let mut out = [0u8; 14];
            let state = LightState {
                color: c,
                ..LightState::default()
            };
            revo.render(&state, &Calibration::default(), &mut out);
            out[13]
        };
        assert_eq!(revo.color_match(all), Match::Exact);
        assert_eq!(sends(all), 233);
        assert_eq!(sends(all.scale(0.3)), 233, "dimmed too");
        assert_eq!(sends(Rgb::WHITE), 193, "white is still white");
        for other in ["chauvet-slimpar-56-7", "beamz-panther-40-11"] {
            assert_eq!(r.get(other).unwrap().color_match(all), Match::No);
        }
    }

    #[test]
    fn a_colour_wheel_picks_the_nearest_slot() {
        let d = driver("generic-spot-11");
        assert_eq!(d.caps().color, ColorKind::Wheel);
        assert!(d.caps().moves);
        assert_eq!(d.color_match(Rgb::parse("#ff0000")), Match::Exact);
        assert_eq!(
            d.color_match(Rgb::parse("#ff1010")),
            Match::Close { name: "Red".into() }
        );
        let out = render("generic-spot-11", lit("#ff0000"));
        assert_eq!(out[4], 10, "red slot");
        assert_eq!(out[6], 255, "shutter open");
        assert_eq!(out[7], 255, "dimmer full");
    }

    #[test]
    fn pan_and_tilt_are_sixteen_bit_from_degrees() {
        let out = render(
            "generic-spot-11",
            LightState {
                aim: Some((0.0, 0.0)),
                ..lit("#ffffff")
            },
        );
        assert_eq!((out[0], out[2]), (128, 128), "centre of the range");
        let out = render(
            "generic-spot-11",
            LightState {
                aim: Some((270.0, -135.0)),
                ..lit("#ffffff")
            },
        );
        assert_eq!((out[0], out[1], out[2], out[3]), (255, 255, 0, 0));
    }

    #[test]
    fn calibration_trims_a_channel() {
        let d = driver("rgb-3");
        let mut out = vec![0; 3];
        let cal = Calibration {
            blue: 0.5,
            ..Calibration::default()
        };
        d.render(&lit("#ffffff"), &cal, &mut out);
        assert_eq!(out, vec![255, 255, 128]);
    }

    #[test]
    fn old_profiles_still_load_as_drivers() {
        let old = r#"{"id":"x","name":"Mine","channels":[{"role":"dimmer"},{"role":"fixed","value":0}],"builtin":false}"#;
        let def: DriverDef = serde_json::from_str(old).unwrap();
        assert_eq!(def.channels[0].cap, Cap::Dimmer);
    }
}
