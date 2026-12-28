//! The notes in the music, without the drums, however it's tuned.
//!
//! A long spectrum ten times a second. What holds steady from one to the next
//! is a note; what fills the whole range at once is a drum, and is left out
//! (median filtering, as in Fitzgerald 2010). The peaks left over say how far
//! from A 440 it's tuned, and are counted into the twelve notes from there.

use std::collections::VecDeque;
use std::f32::consts::TAU;

pub const RATE: usize = 8000;
const SIZE: usize = 4096;
/// Samples between spectra: a tenth of a second.
const HOP: usize = RATE / 10;
/// Bins worth having: up to 2 kHz.
const TOP: usize = 1024;
/// Spectra, and bins, a median is taken over.
const ACROSS: usize = 7;
const UP: usize = 17;
/// Notes under this (Hz) are the bass.
const BASS: f32 = 150.0;
/// How many bands the sound is split into, for telling one section from another.
pub const BANDS: usize = 10;

/// A moment's notes. `ago` is how many seconds back its middle was.
#[derive(Debug, Clone, Default)]
pub struct Notes {
    pub ago: f64,
    pub bass: [f32; 12],
    pub chord: [f32; 12],
    /// Loudness across the range, drums and all, in dB.
    pub bands: [f32; BANDS],
}

pub struct Pitch {
    heard: VecDeque<f32>,
    since: usize,
    window: Vec<f32>,
    turns: Vec<[f32; 2]>,
    spectra: VecDeque<Vec<f32>>,
    /// Which way, and how clearly, the peaks sit off standard tuning.
    tuning: [f32; 2],
}

fn median(v: &mut [f32]) -> f32 {
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, f32::total_cmp).1
}

impl Pitch {
    pub fn new() -> Self {
        let turn = |i: usize| TAU * i as f32 / SIZE as f32;
        Self {
            heard: VecDeque::from(vec![0.0; SIZE]),
            since: 0,
            window: (0..SIZE).map(|i| 0.5 - 0.5 * turn(i).cos()).collect(),
            turns: (0..SIZE / 2)
                .map(|i| [turn(i).cos(), -turn(i).sin()])
                .collect(),
            spectra: VecDeque::new(),
            tuning: [0.0; 2],
        }
    }

    /// How far off standard tuning it is, in semitones.
    pub fn tuned(&self) -> f32 {
        self.tuning[1].atan2(self.tuning[0]) / TAU
    }

    pub fn feed(&mut self, x: f32) -> Option<Notes> {
        self.heard.pop_front();
        self.heard.push_back(x);
        self.since += 1;
        if self.since < HOP {
            return None;
        }
        self.since = 0;
        let spectrum = self.spectrum();
        self.spectra.push_back(spectrum);
        if self.spectra.len() > ACROSS {
            self.spectra.pop_front();
        }
        (self.spectra.len() == ACROSS).then(|| self.notes())
    }

    fn spectrum(&self) -> Vec<f32> {
        let bits = SIZE.trailing_zeros();
        let mut v = vec![[0f32; 2]; SIZE];
        for (i, (x, w)) in self.heard.iter().zip(&self.window).enumerate() {
            v[(i as u32).reverse_bits() as usize >> (32 - bits)][0] = x * w;
        }
        let mut half = 1;
        while half < SIZE {
            let skip = SIZE / 2 / half;
            for block in v.chunks_mut(half * 2) {
                let (a, b) = block.split_at_mut(half);
                for (k, (a, b)) in a.iter_mut().zip(b).enumerate() {
                    let [c, s] = self.turns[k * skip];
                    let t = [b[0] * c - b[1] * s, b[0] * s + b[1] * c];
                    *b = [a[0] - t[0], a[1] - t[1]];
                    *a = [a[0] + t[0], a[1] + t[1]];
                }
            }
            half *= 2;
        }
        v[..SIZE / 2].iter().map(|c| c[0].hypot(c[1])).collect()
    }

    fn notes(&mut self) -> Notes {
        let now = &self.spectra[ACROSS / 2];
        let hz = RATE as f32 / SIZE as f32;
        let mut held = vec![0f32; TOP];
        for k in 2..TOP {
            let mut across: [f32; ACROSS] = std::array::from_fn(|i| self.spectra[i][k]);
            let mut up: [f32; UP] = std::array::from_fn(|i| now[(k + i).saturating_sub(UP / 2)]);
            let (note, drum) = (median(&mut across).powi(2), median(&mut up).powi(2));
            held[k] = now[k] * note / (note + drum + 1e-9);
        }
        let most = held.iter().copied().fold(1e-6, f32::max);
        let mut peaks: Vec<(f32, f32)> = vec![];
        for k in (40.0 / hz) as usize..TOP - 1 {
            let (a, b, c) = (held[k - 1], held[k], held[k + 1]);
            if b > a && b >= c && b > most * 0.03 {
                let off = 0.5 * (a - c) / (a - 2.0 * b + c - 1e-9);
                peaks.push(((k as f32 + off) * hz, b.sqrt()));
            }
        }
        let note = |f: f32| 69.0 + 12.0 * (f / 440.0).log2();
        self.tuning = self.tuning.map(|t| t * 0.997);
        for (f, much) in peaks.iter().filter(|p| p.0 > BASS) {
            let at = TAU * note(*f);
            self.tuning[0] += much * at.cos();
            self.tuning[1] += much * at.sin();
        }
        let off = self.tuned();
        let mut out = Notes {
            // Half a spectrum, and the ones waited for.
            ago: (SIZE / 2 + ACROSS / 2 * HOP) as f64 / RATE as f64,
            ..Notes::default()
        };
        for (i, (f, much)) in peaks.iter().enumerate() {
            let n = note(*f) - off;
            if (n - n.round()).abs() > 0.35 {
                continue;
            }
            // The third and fifth overtones sound like other notes, and would make
            // everything major. Louder than that, it's a note of its own.
            let over = peaks[..i].iter().any(|(low, m)| {
                let times = f / low;
                m * 0.6 > *much && ((times - 3.0).abs() < 0.04 || (times - 5.0).abs() < 0.06)
            });
            let much = if over { much * 0.4 } else { *much };
            let name = (n.round() as i32).rem_euclid(12) as usize;
            if *f < BASS {
                out.bass[name] += much;
            } else {
                out.chord[name] += much;
            }
        }
        // 40 Hz to 4 kHz, each the same share of the way up.
        let edge = |i: usize| (40.0 * 100f32.powf(i as f32 / BANDS as f32) / hz) as usize;
        for (i, b) in out.bands.iter_mut().enumerate() {
            let (from, to) = (edge(i), edge(i + 1).min(SIZE / 2));
            let power: f32 = now[from..to].iter().map(|x| x * x).sum();
            *b = 10.0 * (power / (SIZE * SIZE) as f32).max(1e-10).log10();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chord notes a bit off standard tuning, with overtones and noisy hits.
    fn play(notes: &[f32], off: f32) -> (Pitch, Notes) {
        let mut pitch = Pitch::new();
        let mut last = Notes::default();
        let mut seed = 1u32;
        for i in 0..RATE * 4 {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = (seed >> 16) as f32 / 32768.0 - 1.0;
            let mut x = 0.3 * hiss * (-(t % 0.5) * 30.0).exp();
            for n in notes {
                let f = 440.0 * 2f32.powf((n - 69.0 + off) / 12.0);
                for k in 1..6 {
                    x += 0.1 / k as f32 * (TAU * (f * k as f32 * t).fract()).sin();
                }
            }
            if let Some(n) = pitch.feed(x) {
                last = n;
            }
        }
        (pitch, last)
    }

    #[test]
    fn hears_a_chord_however_it_is_tuned() {
        for off in [0.0, 0.3, -0.4] {
            // C minor, over a low C.
            let (pitch, heard) = play(&[36.0, 60.0, 63.0, 67.0], off);
            assert!(
                (pitch.tuned() - off).abs() < 0.06,
                "{off}: {}",
                pitch.tuned()
            );
            let mut most: Vec<usize> = (0..12).collect();
            most.sort_by(|a, b| heard.chord[*b].total_cmp(&heard.chord[*a]));
            let mut most = most[..3].to_vec();
            most.sort();
            assert_eq!(most, [0, 3, 7], "{off}: {:?}", heard.chord);
            assert!(heard.bass[0] > 0.0 && heard.bass[1..].iter().all(|b| *b < heard.bass[0]));
        }
    }
}
