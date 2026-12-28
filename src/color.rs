//! Colours as the engine thinks of them: 0-1 floats, with brightness folded in
//! (so black means off).

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const WHITE: Rgb = Rgb {
        r: 1.0,
        g: 1.0,
        b: 1.0,
    };
    pub const BLACK: Rgb = Rgb {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };

    /// Every colour a light has, lit at once, for lights with a setting for
    /// that: written as a white no one would pick, a hair short of blue.
    pub const ALL_AT_ONCE: &'static str = "#fffffe";

    pub fn is_all_at_once(self) -> bool {
        let h = self.hue();
        h.r == h.g && h.r > 0.999 && (h.b - 254.0 / 255.0).abs() < 1e-3
    }

    pub fn parse(hex: &str) -> Rgb {
        let h = hex.trim_start_matches('#');
        if h.len() != 6 {
            return Rgb::WHITE;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(255) as f32 / 255.0;
        Rgb {
            r: byte(0),
            g: byte(2),
            b: byte(4),
        }
    }

    pub fn hex(self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
    }

    pub fn scale(self, k: f32) -> Rgb {
        Rgb {
            r: self.r * k,
            g: self.g * k,
            b: self.b * k,
        }
    }

    pub fn lerp(self, other: Rgb, t: f32) -> Rgb {
        Rgb {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
        }
    }

    pub fn max(self) -> f32 {
        self.r.max(self.g).max(self.b)
    }

    /// The colour at full brightness (black stays black).
    pub fn hue(self) -> Rgb {
        let m = self.max();
        if m > 0.0 {
            self.scale(1.0 / m)
        } else {
            Rgb::BLACK
        }
    }

    /// 0 for white or grey, 1 for a pure colour.
    pub fn saturation(self) -> f32 {
        let m = self.max();
        if m <= 0.0 {
            0.0
        } else {
            1.0 - self.r.min(self.g).min(self.b) / m
        }
    }

    /// How different two colours look, ignoring brightness: 0 same, ~1.7 opposite.
    pub fn distance(self, other: Rgb) -> f32 {
        let (a, b) = (self.hue(), other.hue());
        ((a.r - b.r).powi(2) + (a.g - b.g).powi(2) + (a.b - b.b).powi(2)).sqrt()
    }

    pub fn hsv(h: f32, s: f32, v: f32) -> Rgb {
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
        Rgb {
            r: r + m,
            g: g + m,
            b: b + m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(Rgb::parse("#ff8000").hex(), "#ff8000");
        assert_eq!(Rgb::parse("junk"), Rgb::WHITE);
    }

    #[test]
    fn distance_ignores_brightness() {
        assert!(Rgb::parse("#ff0000").distance(Rgb::parse("#800000")) < 0.01);
        assert!(Rgb::parse("#ff0000").distance(Rgb::parse("#0000ff")) > 1.0);
    }
}
