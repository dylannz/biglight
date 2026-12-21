//! The show: the lights we have, what each kind of light expects on its DMX
//! channels, and the looks you can tap on the phone.
//!
//! It is one JSON file in the data directory. That directory is its own little
//! git repository, and every save is committed, so a bad edit on the phone can
//! always be rolled back.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What one DMX channel of a light does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Dimmer,
    Red,
    Green,
    Blue,
    White,
    Amber,
    Uv,
    /// Always sent as `value`: strobe off, "manual" mode, a pan position...
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A kind of light: its channels in DMX order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub channels: Vec<Channel>,
    /// True for the ones that ship with biglight; they cannot be edited.
    #[serde(default)]
    pub builtin: bool,
}

impl Profile {
    pub fn has(&self, role: Role) -> bool {
        self.channels.iter().any(|c| c.role == role)
    }
}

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
        Self { red: 1.0, green: 1.0, blue: 1.0, white: 1.0, level: 1.0 }
    }
}

/// One physical light on the DMX chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    pub id: String,
    pub name: String,
    pub profile: String,
    /// DMX start address, 1-512, as set on the back of the light.
    pub address: u16,
    #[serde(default)]
    pub calibration: Calibration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Every light the first colour.
    #[default]
    Solid,
    /// Lights alternate through the colours along the chain.
    Split,
    /// Everything drifts slowly from colour to colour.
    Fade,
    /// A colour runs along the chain.
    Chase,
    /// Rainbow rolling along the chain.
    Rainbow,
    /// Breathing in and out.
    Pulse,
    /// Random lights twinkle.
    Sparkle,
    /// Flashing. Use with care.
    Strobe,
}

/// A button on the main screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub id: String,
    pub name: String,
    /// `#rrggbb` colours, at least one.
    pub colors: Vec<String>,
    #[serde(default)]
    pub effect: Effect,
    /// 0 = very slow, 1 = very fast.
    #[serde(default = "half")]
    pub speed: f32,
    /// 0-1.
    #[serde(default = "one")]
    pub brightness: f32,
}

fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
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
        Self { fade_ms: 1500, dmx_port: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Show {
    /// Bumped on every change. A phone saving an edit must name the revision
    /// it edited, so an old tab cannot save over newer changes.
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub fixtures: Vec<Fixture>,
    #[serde(default)]
    pub looks: Vec<Look>,
    /// Light kinds made in the setup wizard; the built-ins are added on load.
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub settings: Settings,
}

pub fn builtin_profiles() -> Vec<Profile> {
    let mut list: Vec<Profile> =
        serde_json::from_str(include_str!("../profiles/builtin.json")).expect("profiles/builtin.json is valid");
    for p in &mut list {
        p.builtin = true;
    }
    list
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

fn look(name: &str, colors: &[&str], effect: Effect, speed: f32) -> Look {
    Look {
        id: new_id(),
        name: name.into(),
        colors: colors.iter().map(|c| c.to_string()).collect(),
        effect,
        speed,
        brightness: 1.0,
    }
}

impl Default for Show {
    /// A first show with looks that work on any mix of lights.
    fn default() -> Self {
        Self {
            rev: 1,
            fixtures: vec![],
            looks: vec![
                look("Warm", &["#ff9a3c"], Effect::Solid, 0.5),
                look("White", &["#ffffff"], Effect::Solid, 0.5),
                look("Blue", &["#1b4dff"], Effect::Solid, 0.5),
                look("Red", &["#ff1a1a"], Effect::Solid, 0.5),
                look("Purple", &["#8a2cff"], Effect::Solid, 0.5),
                look("Sunset", &["#ff5e00", "#ff2a6d", "#ffb000"], Effect::Split, 0.5),
                look("Ocean", &["#0050ff", "#00c2ff", "#00ffa8"], Effect::Fade, 0.35),
                look("Party", &["#ff0040", "#00ff6a", "#2b6bff", "#ffd000"], Effect::Chase, 0.6),
                look("Rainbow", &["#ffffff"], Effect::Rainbow, 0.4),
                look("Breathe", &["#ff4a8a"], Effect::Pulse, 0.3),
                look("Twinkle", &["#fff2d8", "#9cc8ff"], Effect::Sparkle, 0.5),
            ],
            profiles: vec![],
            settings: Settings::default(),
        }
    }
}

impl Show {
    /// Built-in light kinds followed by the ones made in setup.
    pub fn all_profiles(&self) -> Vec<Profile> {
        let mut list = builtin_profiles();
        list.extend(self.profiles.iter().cloned().map(|mut p| {
            p.builtin = false;
            p
        }));
        list
    }

    /// Check what a phone is trying to save, in words a person can act on.
    pub fn validate(&self) -> Result<(), String> {
        let profiles = self.all_profiles();
        for f in &self.fixtures {
            let Some(p) = profiles.iter().find(|p| p.id == f.profile) else {
                return Err(format!("{} uses a light type that no longer exists", f.name));
            };
            let last = f.address as usize + p.channels.len() - 1;
            if f.address == 0 || last > 512 {
                return Err(format!("{}: address {} does not fit (needs {} channels)", f.name, f.address, p.channels.len()));
            }
        }
        for l in &self.looks {
            if l.colors.is_empty() {
                return Err(format!("Look {} needs at least one colour", l.name));
            }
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
                tracing::info!("no show yet in {:?}; starting with the default looks", self.dir);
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
        let _ = git(&["commit", "-q", "-m", message]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_profiles_load() {
        let p = builtin_profiles();
        assert!(p.len() >= 5);
        assert!(p.iter().all(|p| p.builtin && !p.channels.is_empty()));
    }

    #[test]
    fn the_default_show_is_valid_and_round_trips() {
        let show = Show::default();
        show.validate().unwrap();
        let text = serde_json::to_string(&show).unwrap();
        assert_eq!(serde_json::from_str::<Show>(&text).unwrap(), show);
    }

    #[test]
    fn a_light_past_channel_512_is_refused() {
        let mut show = Show::default();
        show.fixtures.push(Fixture {
            id: "a".into(),
            name: "Par".into(),
            profile: "par-7".into(),
            address: 510,
            calibration: Calibration::default(),
        });
        assert!(show.validate().is_err());
    }
}
