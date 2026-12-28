//! The show: the room and its zones, the lights in it and where each one
//! shines, the light types we have drivers for, and the looks.
//!
//! It is one JSON file in the data directory. That directory is its own little
//! git repository, and every save is committed, so a bad edit on the phone can
//! always be rolled back.
//!
//! Positions are metres on a plan of the room seen from above: x to the right
//! and y down the screen, with the stage drawn at the top and the audience
//! below it, so "left" means left as the audience sees it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::aim::{Pose, Sample};
use crate::driver::{DriverDef, Registry};

/// Per-light trims, set in the calibration screen so that every light's
/// white looks the same white and every light is about as bright.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calibration {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub white: f32,
    pub level: f32,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            white: 1.0,
            level: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (ax, bx) = (self.x0.min(self.x1), self.x0.max(self.x1));
        let (ay, by) = (self.y0.min(self.y1), self.y0.max(self.y1));
        x >= ax && x <= bx && y >= ay && y <= by
    }

    pub fn width(&self) -> f32 {
        (self.x1 - self.x0).abs()
    }

    pub fn centre(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    fn third(&self, i: u8) -> Rect {
        let w = (self.x1 - self.x0) / 3.0;
        Rect {
            x0: self.x0 + w * i as f32,
            x1: self.x0 + w * (i + 1) as f32,
            ..*self
        }
    }

    fn half(&self, top: bool) -> Rect {
        let mid = (self.y0 + self.y1) / 2.0;
        if top {
            Rect { y1: mid, ..*self }
        } else {
            Rect { y0: mid, ..*self }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    #[default]
    Bottom,
}

/// A named part of the room: the stage, the audience, a dance floor...
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub rect: Rect,
    /// Height of this floor above the room floor (a raised stage).
    #[serde(default)]
    pub floor: f32,
    /// Which edge of the zone is its front: the stage's front faces the
    /// audience (down the plan), the audience's front faces the stage.
    #[serde(default)]
    pub front: Edge,
    /// Drawing colour on the plan.
    #[serde(default)]
    pub color: Option<String>,
}

/// A spot on the floor to steer moving heads onto while calibrating them.
/// Tape marks on the real floor at the same places.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub width: f32,
    pub depth: f32,
    /// Ceiling height: moving heads standing on the floor are set up by
    /// aiming at the corners up there.
    #[serde(default = "default_ceiling")]
    pub ceiling: f32,
    pub zones: Vec<Zone>,
    pub marks: Vec<Mark>,
    /// Practising upside down: the lights stand on the floor shining up, and
    /// the ceiling stands in for the stage floor (a hung rig, flipped). The
    /// maths is the same; only the words in the app change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upside_down: bool,
    /// How each movement has been made to suit this room.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moves: BTreeMap<Motion, Tune>,
}

/// A movement made bigger, smaller, slower and so on: 1 is as it comes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tune {
    /// How wide it goes, or how big a circle.
    pub size: f32,
    /// How far it goes towards the audience and back.
    pub deep: f32,
    /// How far each light runs behind the last: 0 is all in step.
    pub apart: f32,
    /// How fast, against the beat.
    pub pace: f32,
}

impl Default for Tune {
    fn default() -> Self {
        Self {
            size: 1.0,
            deep: 1.0,
            apart: 1.0,
            pace: 1.0,
        }
    }
}

impl Tune {
    /// Within what makes sense, whatever was asked for.
    pub fn sane(self) -> Self {
        let keep = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 1.0 };
        Self {
            size: keep(self.size, 0.1, 4.0),
            deep: keep(self.deep, 0.1, 4.0),
            apart: keep(self.apart, 0.0, 2.0),
            pace: keep(self.pace, 0.25, 4.0),
        }
    }
}

fn default_ceiling() -> f32 {
    3.0
}

impl Room {
    pub fn rect(&self) -> Rect {
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: self.width,
            y1: self.depth,
        }
    }

    pub fn zone(&self, id: &str) -> Option<&Zone> {
        self.zones.iter().find(|z| z.id == id)
    }

    /// The zone a point is in (the first, if zones overlap).
    pub fn zone_at(&self, x: f32, y: f32) -> Option<&Zone> {
        self.zones.iter().find(|z| z.rect.contains(x, y))
    }

    /// Floor height at a point.
    pub fn floor_at(&self, x: f32, y: f32) -> f32 {
        self.zone_at(x, y).map(|z| z.floor).unwrap_or(0.0)
    }
}

impl Default for Room {
    /// A stage across the top of a hall, the audience below it.
    fn default() -> Self {
        let stage = Rect {
            x0: 1.0,
            y0: 0.0,
            x1: 9.0,
            y1: 4.0,
        };
        let mark = |id: &str, name: &str, x: f32, y: f32| Mark {
            id: id.into(),
            name: name.into(),
            x,
            y,
        };
        Self {
            width: 10.0,
            depth: 12.0,
            ceiling: default_ceiling(),
            zones: vec![
                Zone {
                    id: "stage".into(),
                    name: "Stage".into(),
                    rect: stage,
                    floor: 0.0,
                    front: Edge::Bottom,
                    color: Some("#ffb547".into()),
                },
                Zone {
                    id: "audience".into(),
                    name: "Audience".into(),
                    rect: Rect {
                        x0: 0.0,
                        y0: 5.0,
                        x1: 10.0,
                        y1: 12.0,
                    },
                    floor: 0.0,
                    front: Edge::Top,
                    color: Some("#5aa9ff".into()),
                },
            ],
            marks: vec![
                mark("m1", "Back left", 2.0, 1.0),
                mark("m2", "Back right", 8.0, 1.0),
                mark("m3", "Front right", 8.0, 3.2),
                mark("m4", "Front left", 2.0, 3.2),
                mark("m5", "Centre", 5.0, 2.0),
            ],
            upside_down: false,
            moves: BTreeMap::new(),
        }
    }
}

/// Where a light shines: the middle of the patch of light it makes, and
/// roughly how big that patch is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_radius")]
    pub r: f32,
}

fn default_radius() -> f32 {
    1.0
}

/// A moving head's calibration: the marks it was steered onto, and what
/// was worked out from them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AimCalibration {
    pub samples: Vec<Sample>,
    pub pose: Option<Pose>,
    /// Spots done so far in an aim setup that isn't finished, kept so a
    /// reload or a flat phone battery doesn't lose them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft: Vec<Sample>,
    /// Roughly where the light is on the plan, as tapped during setup: used
    /// to catch marks walked mirror-wise (left and right swapped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<[f64; 2]>,
    /// Where the light is, measured (x, y on the plan and height). When
    /// known, only which way it faces is worked out from the marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
}

/// One physical light on the DMX chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    pub id: String,
    pub name: String,
    /// The driver (light type) id. `profile` was its name before drivers.
    #[serde(alias = "profile")]
    pub driver: String,
    /// DMX start address, 1-512, as set on the back of the light.
    pub address: u16,
    #[serde(default)]
    pub calibration: Calibration,
    /// Where it shines, for lights that stay put. Unplaced lights only join
    /// looks that cover the whole room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// For moving heads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<AimCalibration>,
    /// Where a light that stays put sits: x, y on the plan and its height,
    /// measured as a moving head's is. Only for the plan and the views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<[f32; 3]>,
    /// For a light with several heads: where each head's light lands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heads: Vec<Option<Place>>,
}

impl Fixture {
    pub fn pose(&self) -> Option<&Pose> {
        self.aim.as_ref()?.pose.as_ref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Every light the first colour.
    #[default]
    Solid,
    /// Lights take turns through the colours, left to right.
    Split,
    /// Everything drifts slowly from colour to colour.
    Fade,
    /// A colour runs across the lights.
    Chase,
    /// Rainbow rolling across the lights.
    Rainbow,
    /// Breathing in and out.
    Pulse,
    /// Random lights twinkle.
    Sparkle,
    /// Flashing. Use with care.
    Strobe,
}

/// How moving heads move within their area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Spread out over the area and hold still.
    #[default]
    Still,
    /// Sweep side to side.
    Sweep,
    /// Circle around.
    Circle,
    /// A figure of eight on its side.
    Eight,
    /// Side by side, going up and down one after another.
    Wave,
    /// Together in the middle, then out wide, and back.
    Fan,
    /// Wandering about, each on its own.
    Roam,
}

/// Which lights a layer may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Uses {
    #[default]
    All,
    /// Only lights that stay put.
    Fixed,
    /// Only moving heads.
    Movers,
}

/// Part of a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Left,
    Centre,
    Right,
    Front,
    Back,
}

/// Where a layer applies: some zones (none = the whole room), optionally
/// only part of each, or a box drawn on the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Area {
    #[serde(default)]
    pub zones: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
}

/// How high moving heads aim, above the floor of wherever they point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Height {
    /// Spots on the floor.
    Floor,
    /// Upper body and faces of someone standing there.
    #[default]
    People,
    /// Beams up into the air (and the haze) over the area: the ceiling, in
    /// a room with one.
    Air,
}

impl Height {
    /// Height to aim at over a floor this high: an average adult's
    /// shoulders, or up at the ceiling (and at least well overhead).
    /// Rehearsing upside down, every height lands on the stand-in floor (the
    /// ceiling): a beam aimed through a point in the air would carry on and
    /// land somewhere else, and the surface is all there is to see.
    pub fn aim_z(self, floor: f32, room: &Room) -> f32 {
        if room.upside_down {
            return floor;
        }
        match self {
            Height::Floor => floor,
            Height::People => floor + 1.5,
            Height::Air => room.ceiling.max(floor + 2.5),
        }
    }
}

/// A rectangle of the room, the floor height there and the height to aim at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub rect: Rect,
    pub aim_z: f32,
}

impl Area {
    pub fn everywhere(&self) -> bool {
        self.zones.is_empty() && self.part.is_none() && self.rect.is_none()
    }

    /// The rectangles this area covers, with moving heads aiming at people.
    pub fn targets(&self, room: &Room) -> Vec<Target> {
        self.targets_at(room, Height::People)
    }

    /// The rectangles this area covers, aiming this high above each floor.
    pub fn targets_at(&self, room: &Room, height: Height) -> Vec<Target> {
        if let Some(rect) = self.rect {
            let (cx, cy) = rect.centre();
            return vec![Target {
                rect,
                aim_z: height.aim_z(room.floor_at(cx, cy), room),
            }];
        }
        let cut = |rect: Rect, front: Edge| match self.part {
            None => rect,
            Some(Part::Left) => rect.third(0),
            Some(Part::Centre) => rect.third(1),
            Some(Part::Right) => rect.third(2),
            Some(Part::Front) => rect.half(front == Edge::Top),
            Some(Part::Back) => rect.half(front == Edge::Bottom),
        };
        if self.zones.is_empty() {
            return vec![Target {
                rect: cut(room.rect(), Edge::Bottom),
                aim_z: height.aim_z(0.0, room),
            }];
        }
        self.zones
            .iter()
            .filter_map(|id| room.zone(id))
            .map(|z| Target {
                rect: cut(z.rect, z.front),
                aim_z: height.aim_z(z.floor, room),
            })
            .collect()
    }

    pub fn contains(&self, room: &Room, x: f32, y: f32) -> bool {
        self.targets(room).iter().any(|t| t.rect.contains(x, y))
    }
}

/// One part of a look: in this area, these colours doing this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default)]
    pub area: Area,
    /// `#rrggbb` colours, at least one.
    pub colors: Vec<String>,
    #[serde(default)]
    pub effect: Effect,
    /// 0 = very slow, 1 = very fast.
    #[serde(default = "half")]
    pub speed: f32,
    #[serde(default = "one")]
    pub brightness: f32,
    #[serde(default)]
    pub lights: Uses,
    #[serde(default)]
    pub motion: Motion,
    /// How high moving heads aim.
    #[serde(default)]
    pub height: Height,
    /// Aim exactly this high instead (a follow spot up a wall).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f32>,
    /// The shape in the beam, by name, for lights that have it; open if not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gobo: Option<String>,
    /// Only these kinds of light, by the group faders' names ("Movers",
    /// "4-bar"); any kind if empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// Only these lights, by id; any if empty. For pointing one moving head.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<String>,
}

fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
}

/// A button on the main screen. Layers are applied in order, later ones on
/// top: "everything warm" then "left of the stage red".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "LookWire")]
pub struct Look {
    pub id: String,
    pub name: String,
    pub layers: Vec<Layer>,
}

/// Looks used to be a single colour set and effect for every light; those
/// become one whole-room layer.
#[derive(Deserialize)]
struct LookWire {
    id: String,
    name: String,
    #[serde(default)]
    layers: Vec<Layer>,
    colors: Option<Vec<String>>,
    effect: Option<Effect>,
    speed: Option<f32>,
    brightness: Option<f32>,
}

impl From<LookWire> for Look {
    fn from(w: LookWire) -> Self {
        let mut layers = w.layers;
        if layers.is_empty() {
            if let Some(colors) = w.colors {
                layers.push(Layer {
                    area: Area::default(),
                    colors,
                    effect: w.effect.unwrap_or_default(),
                    speed: w.speed.unwrap_or(0.5),
                    brightness: w.brightness.unwrap_or(1.0),
                    lights: Uses::All,
                    motion: Motion::Still,
                    height: Default::default(),
                    z: None,
                    gobo: None,
                    kinds: vec![],
                    only: vec![],
                });
            }
        }
        Look {
            id: w.id,
            name: w.name,
            layers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How long a tap takes to fade from one look to the next.
    pub fade_ms: u32,
    /// Leave empty to find the DMX interface automatically.
    pub dmx_port: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fade_ms: 1500,
            dmx_port: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Show {
    /// Bumped on every change. A phone saving an edit must name the revision
    /// it edited, so an old tab cannot save over newer changes.
    #[serde(default)]
    pub rev: u64,
    /// Which venue this is: each venue keeps its own room, placements and
    /// aim; the others wait in `venues/`.
    #[serde(default = "default_venue")]
    pub venue: String,
    #[serde(default)]
    pub room: Room,
    #[serde(default)]
    pub fixtures: Vec<Fixture>,
    #[serde(default)]
    pub looks: Vec<Look>,
    /// Light types made in the app; built-in drivers are added on load.
    /// (`profiles` was their name before drivers.)
    #[serde(default, alias = "profiles")]
    pub drivers: Vec<DriverDef>,
    #[serde(default)]
    pub settings: Settings,
    /// Running orders: looks in order, stepped through with Go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setlists: Vec<SetList>,
    /// Saved places to send the moving heads (the singer, the drummer).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<Position>,
}

/// A show's running order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetList {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub cues: Vec<Cue>,
}

/// One step of a set list: a look, how long to fade into it, and a note
/// (which song, which part).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub look_id: String,
    /// The show's usual fade when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// A saved place for the moving heads to point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub height: Height,
    /// A point above the floor (up a wall, on the ceiling), overriding height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f32>,
    /// When each moving head had a spot of its own: which light, and where.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub each: Vec<EachSpot>,
}

/// Where one moving head points in a saved position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EachSpot {
    pub light: String,
    pub x: f32,
    pub y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f32>,
}

fn default_venue() -> String {
    "Home".into()
}

/// A venue waiting on disk, for the list.
#[derive(Debug, Clone, Serialize)]
pub struct VenueInfo {
    pub name: String,
    pub lights: usize,
}

/// A safe file name for a venue.
fn venue_file(name: &str) -> String {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let slug = slug.trim_matches('-').to_string();
    format!(
        "{}.json",
        if slug.is_empty() {
            "venue".into()
        } else {
            slug
        }
    )
}

pub fn same_venue(a: &str, b: &str) -> bool {
    venue_file(a) == venue_file(b)
}

impl Show {
    /// The same lights, looks and light types, for a different place: no
    /// room, no placements, no aim. Addresses stay - it's the same cabling.
    pub fn for_new_venue(&self, name: &str) -> Show {
        let mut show = self.clone();
        show.venue = name.trim().to_string();
        show.room = Room::default();
        for f in &mut show.fixtures {
            f.place = None;
            f.mount = None;
            f.aim = None;
            f.heads.clear();
        }
        show
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

fn look(name: &str, colors: &[&str], effect: Effect, speed: f32) -> Look {
    Look {
        id: new_id(),
        name: name.into(),
        layers: vec![Layer {
            area: Area::default(),
            colors: colors.iter().map(|c| c.to_string()).collect(),
            effect,
            speed,
            brightness: 1.0,
            lights: Uses::All,
            motion: if effect == Effect::Solid {
                Motion::Still
            } else {
                Motion::Sweep
            },
            height: Height::People,
            z: None,
            gobo: None,
            kinds: vec![],
            only: vec![],
        }],
    }
}

impl Default for Show {
    /// A first show with looks that work on any mix of lights.
    fn default() -> Self {
        Self {
            rev: 1,
            venue: default_venue(),
            room: Room::default(),
            fixtures: vec![],
            looks: vec![
                look("Warm", &["#ff9a3c"], Effect::Solid, 0.5),
                look("White", &["#ffffff"], Effect::Solid, 0.5),
                look("Blue", &["#1b4dff"], Effect::Solid, 0.5),
                look("Red", &["#ff1a1a"], Effect::Solid, 0.5),
                look("Purple", &["#8a2cff"], Effect::Solid, 0.5),
                look(
                    "Sunset",
                    &["#ff5e00", "#ff2a6d", "#ffb000"],
                    Effect::Split,
                    0.5,
                ),
                look(
                    "Ocean",
                    &["#0050ff", "#00c2ff", "#00ffa8"],
                    Effect::Fade,
                    0.35,
                ),
                look(
                    "Party",
                    &["#ff0040", "#00ff6a", "#2b6bff", "#ffd000"],
                    Effect::Chase,
                    0.6,
                ),
                look("Rainbow", &["#ffffff"], Effect::Rainbow, 0.4),
                look("Breathe", &["#ff4a8a"], Effect::Pulse, 0.3),
                look("Twinkle", &["#fff2d8", "#9cc8ff"], Effect::Sparkle, 0.5),
            ],
            drivers: vec![],
            settings: Settings::default(),
            setlists: vec![],
            positions: vec![],
        }
    }
}

impl Show {
    /// Check what a phone is trying to save, in words a person can act on.
    pub fn validate(&self, registry: &Registry) -> Result<(), String> {
        for f in &self.fixtures {
            let Some(d) = registry.get(&f.driver) else {
                return Err(format!(
                    "{} uses a light type that no longer exists",
                    f.name
                ));
            };
            let width = d.def().channels.len();
            if f.address == 0 || f.address as usize + width - 1 > 512 {
                return Err(format!(
                    "{}: address {} does not fit (needs {width} channels)",
                    f.name, f.address
                ));
            }
        }
        for l in &self.looks {
            if l.layers.iter().any(|layer| layer.colors.is_empty()) {
                return Err(format!("Look {} has a part with no colour", l.name));
            }
        }
        if self.room.width <= 0.0 || self.room.depth <= 0.0 {
            return Err("The room needs a size".into());
        }
        Ok(())
    }
}

/// Where the show lives on disk.
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self) -> PathBuf {
        self.dir.join("show.json")
    }

    pub fn load(&self) -> Show {
        match std::fs::read_to_string(self.path()) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(show) => show,
                Err(e) => {
                    // Never throw a broken file away: keep it beside a fresh show.
                    let backup = self.dir.join("show.broken.json");
                    let _ = std::fs::write(&backup, &text);
                    tracing::error!("show.json could not be read ({e}); saved it as {backup:?} and started fresh");
                    Show::default()
                }
            },
            Err(_) => {
                tracing::info!(
                    "no show yet in {:?}; starting with the default looks",
                    self.dir
                );
                Show::default()
            }
        }
    }

    /// Write atomically, so a power cut mid-save cannot leave half a file.
    pub fn save(&self, show: &Show) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("show.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(show)?)?;
        std::fs::rename(&tmp, self.path())?;
        Ok(())
    }

    fn venues(&self) -> PathBuf {
        self.dir.join("venues")
    }

    /// Put a venue away (the one being left, when switching).
    pub fn save_venue(&self, show: &Show) -> anyhow::Result<()> {
        std::fs::create_dir_all(self.venues())?;
        let path = self.venues().join(venue_file(&show.venue));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(show)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load_venue(&self, name: &str) -> Option<Show> {
        let text = std::fs::read_to_string(self.venues().join(venue_file(name))).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn forget_venue(&self, name: &str) {
        let _ = std::fs::remove_file(self.venues().join(venue_file(name)));
    }

    /// Venues put away, not counting `current`.
    pub fn list_venues(&self, current: &str) -> Vec<VenueInfo> {
        let mut out: Vec<VenueInfo> = std::fs::read_dir(self.venues())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                serde_json::from_str::<Show>(&std::fs::read_to_string(e.path()).ok()?).ok()
            })
            .filter(|s| !same_venue(&s.venue, current))
            .map(|s| VenueInfo {
                name: s.venue,
                lights: s.fixtures.len(),
            })
            .collect();
        out.sort_by_key(|v| v.name.to_lowercase());
        out
    }

    /// Commit the show to the data directory's own git history.
    pub fn commit(&self, message: &str) {
        let dir = &self.dir;
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .env("GIT_AUTHOR_NAME", "biglight")
                .env("GIT_AUTHOR_EMAIL", "biglight@localhost")
                .env("GIT_COMMITTER_NAME", "biglight")
                .env("GIT_COMMITTER_EMAIL", "biglight@localhost")
                .output()
        };
        if !dir.join(".git").exists() && git(&["init", "-q"]).is_err() {
            return; // no git installed: saving still works, just no history
        }
        let _ = git(&["add", "show.json"]);
        if self.venues().exists() {
            let _ = git(&["add", "-A", "venues"]);
        }
        let _ = git(&["commit", "-q", "-m", message]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venues_are_put_away_and_brought_back() {
        let dir = std::env::temp_dir().join(format!("biglight-venues-{}", new_id()));
        let store = Store::new(&dir);
        let mut home = Show::default();
        home.fixtures.push(Fixture {
            id: "a".into(),
            name: "Par".into(),
            driver: "par-7".into(),
            address: 1,
            calibration: Calibration::default(),
            place: Some(Place {
                x: 1.0,
                y: 1.0,
                r: 1.0,
            }),
            mount: Some([1.0, 0.5, 2.5]),
            aim: None,
            heads: vec![],
        });
        let festival = home.for_new_venue("Festival / main stage");
        assert_eq!(festival.fixtures[0].address, 1);
        assert!(festival.fixtures[0].place.is_none());
        assert!(festival.fixtures[0].mount.is_none());
        store.save_venue(&home).unwrap();
        store.save_venue(&festival).unwrap();
        let names: Vec<String> = store
            .list_venues("Home")
            .into_iter()
            .map(|v| v.name)
            .collect();
        assert_eq!(names, ["Festival / main stage"]);
        assert_eq!(store.load_venue("Home").unwrap(), home);
        store.forget_venue("Festival / main stage");
        assert!(store.list_venues("Home").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_default_show_is_valid_and_round_trips() {
        let show = Show::default();
        show.validate(&Registry::new(&[])).unwrap();
        let text = serde_json::to_string(&show).unwrap();
        assert_eq!(serde_json::from_str::<Show>(&text).unwrap(), show);
    }

    #[test]
    fn a_light_past_channel_512_is_refused() {
        let mut show = Show::default();
        show.fixtures.push(Fixture {
            id: "a".into(),
            name: "Par".into(),
            driver: "par-7".into(),
            address: 510,
            calibration: Calibration::default(),
            place: None,
            mount: None,
            aim: None,
            heads: vec![],
        });
        assert!(show.validate(&Registry::new(&[])).is_err());
    }

    #[test]
    fn last_versions_show_still_loads() {
        let old = r##"{"rev":7,"fixtures":[{"id":"a","name":"Par","profile":"par-7","address":1}],
            "looks":[{"id":"w","name":"Warm","colors":["#ff9a3c"],"effect":"solid","speed":0.5,"brightness":1.0}],
            "profiles":[{"id":"p","name":"Mine","channels":[{"role":"red"}],"builtin":false}],
            "settings":{"fade_ms":1500,"dmx_port":null}}"##;
        let show: Show = serde_json::from_str(old).unwrap();
        assert_eq!(show.fixtures[0].driver, "par-7");
        assert_eq!(show.looks[0].layers.len(), 1);
        assert!(show.looks[0].layers[0].area.everywhere());
        assert_eq!(show.drivers[0].id, "p");
        assert_eq!(show.room.zones.len(), 2);
    }

    #[test]
    fn areas_cover_zones_and_parts_of_them() {
        let room = Room::default();
        let stage_left = Area {
            zones: vec!["stage".into()],
            part: Some(Part::Left),
            rect: None,
        };
        assert!(stage_left.contains(&room, 2.0, 2.0));
        assert!(!stage_left.contains(&room, 8.0, 2.0));
        assert!(
            !stage_left.contains(&room, 2.0, 8.0),
            "audience is not the stage"
        );
        let stage_front = Area {
            zones: vec!["stage".into()],
            part: Some(Part::Front),
            rect: None,
        };
        assert!(
            stage_front.contains(&room, 5.0, 3.5),
            "front of stage faces the audience"
        );
        let audience_front = Area {
            zones: vec!["audience".into()],
            part: Some(Part::Front),
            rect: None,
        };
        assert!(
            audience_front.contains(&room, 5.0, 6.0),
            "front rows are nearest the stage"
        );
        let both = Area {
            zones: vec!["stage".into(), "audience".into()],
            part: None,
            rect: None,
        };
        assert_eq!(both.targets(&room).len(), 2);
    }
}
