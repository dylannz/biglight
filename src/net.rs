//! Beat This!, a trained model that hears where the beats and the 1s are.
//!
//! By Foscarin, Schlüter and Widmer at CPJKU, under the MIT licence:
//! <https://github.com/CPJKU/beat_this>. This runs their smaller model on one
//! core, with nothing else to install. The weights come from their checkpoint
//! by way of `tools/convert_beat_this.py`.
//!
//! Sound goes in as 50 frames a second of 128 bands, and out come two numbers
//! for each: how sure it is of a beat there, and of a 1. Over 0 is likely.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{bail, Context, Result};

pub const BANDS: usize = 128;
/// How wide one head's attention is.
const HEAD: usize = 32;
/// Numbers worked on at once.
const WIDE: usize = 16;

/// Numbers to multiply by, in strips of 16 columns so they load together.
struct Strips {
    rows: usize,
    cols: usize,
    data: Vec<[f32; WIDE]>,
}

impl Strips {
    /// From `rows` rows of `cols`; `at` says where each number is.
    fn new(rows: usize, cols: usize, at: impl Fn(usize, usize) -> f32) -> Self {
        let mut data = vec![[0f32; WIDE]; rows * cols.div_ceil(WIDE)];
        for (i, strip) in data.iter_mut().enumerate() {
            let (first, row) = (i / rows * WIDE, i % rows);
            for (c, x) in strip.iter_mut().enumerate().take(cols - first) {
                *x = at(row, first + c);
            }
        }
        Self { rows, cols, data }
    }
}

/// Four rows of `a` by a strip, and the same for what's left over.
#[inline(always)]
fn block<const R: usize>(a: &[f32], wide: usize, strip: &[[f32; WIDE]]) -> [[f32; WIDE]; R] {
    let mut sum = [[0f32; WIDE]; R];
    let rows: [&[f32]; R] = std::array::from_fn(|r| &a[r * wide..][..strip.len()]);
    for (i, s) in strip.iter().enumerate() {
        for (sum, row) in sum.iter_mut().zip(&rows) {
            let x = row[i];
            for (o, s) in sum.iter_mut().zip(s) {
                *o += x * s;
            }
        }
    }
    sum
}

#[inline(always)]
fn times_plain(a: &[f32], b: &Strips, out: &mut [f32]) {
    let (wide, cols) = (b.rows, b.cols);
    for (a, out) in a.chunks(wide * 4).zip(out.chunks_mut(cols * 4)) {
        let rows = a.len() / wide;
        for (i, strip) in b.data.chunks(wide).enumerate() {
            let first = i * WIDE;
            let n = WIDE.min(cols - first);
            let mut put = |sums: &[[f32; WIDE]], from: usize| {
                for (r, sum) in sums.iter().enumerate() {
                    out[(from + r) * cols + first..][..n].copy_from_slice(&sum[..n]);
                }
            };
            if rows == 4 {
                put(&block::<4>(a, wide, strip), 0);
            } else {
                for r in 0..rows {
                    put(&block::<1>(&a[r * wide..], wide, strip), r);
                }
            }
        }
    }
}

/// e to the x, near enough, in a way that can be done to many at once.
#[inline(always)]
fn exp(x: f32) -> f32 {
    let x = x.clamp(-87.0, 87.0) * std::f32::consts::LOG2_E;
    let whole = (x + 127.5) as i32 - 127;
    let f = x - whole as f32;
    let f = f * std::f32::consts::LN_2;
    let e = 1.0
        + f * (1.0
            + f * (0.5 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f / 720.0)))));
    e * f32::from_bits(((whole + 127) << 23) as u32)
}

#[inline(always)]
fn soften_plain(row: &mut [f32], scale: f32) {
    let most = row
        .iter()
        .fold(f32::MIN, |m, x| if *x > m { *x } else { m });
    for x in row.iter_mut() {
        *x = exp((*x - most) * scale);
    }
    let sum: f32 = row
        .as_chunks::<8>()
        .0
        .iter()
        .fold([0f32; 8], |mut s, c| {
            for (s, c) in s.iter_mut().zip(c) {
                *s += c;
            }
            s
        })
        .iter()
        .sum::<f32>()
        + row.as_chunks::<8>().1.iter().sum::<f32>();
    for x in row.iter_mut() {
        *x /= sum;
    }
}

/// x, less what the bell curve says is unlikely to matter.
#[inline(always)]
fn gelu_plain(v: &mut [f32]) {
    for x in v.iter_mut() {
        let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
        let t = 1.0 / (1.0 + 0.327_591_1 * z);
        let p = t
            * (0.254_829_6
                + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4))));
        let tail = 0.5 * p * exp(-z * z);
        *x = if *x > 0.0 {
            *x * (1.0 - tail)
        } else {
            *x * tail
        };
    }
}

/// The same, built for processors that do eight at a time.
macro_rules! quick {
    ($name:ident, $plain:ident, $($arg:ident: $t:ty),*) => {
        fn $name($($arg: $t),*) {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx")]
                unsafe fn eight($($arg: $t),*) {
                    $plain($($arg),*)
                }
                if std::arch::is_x86_feature_detected!("avx") {
                    // SAFETY: only where it has them.
                    return unsafe { eight($($arg),*) };
                }
            }
            $plain($($arg),*)
        }
    };
}
quick!(times, times_plain, a: &[f32], b: &Strips, out: &mut [f32]);
quick!(soften, soften_plain, row: &mut [f32], scale: f32);
quick!(gelu, gelu_plain, v: &mut [f32]);

pub(crate) struct Linear {
    by: Strips,
    plus: Vec<f32>,
}

impl Linear {
    pub(crate) fn run(&self, x: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; x.len() / self.by.rows * self.by.cols];
        times(x, &self.by, &mut out);
        if !self.plus.is_empty() {
            for row in out.chunks_mut(self.by.cols) {
                row.iter_mut().zip(&self.plus).for_each(|(o, p)| *o += p);
            }
        }
        out
    }
}

/// Evens out how big each row is.
struct Norm(Vec<f32>);

impl Norm {
    fn run(&self, x: &[f32]) -> Vec<f32> {
        let n = self.0.len();
        let mut out = x.to_vec();
        for row in out.chunks_mut(n) {
            let size = row.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
            let by = (n as f32).sqrt() / size;
            row.iter_mut().zip(&self.0).for_each(|(x, g)| *x *= by * g);
        }
        out
    }
}

/// Each moment looks at the others, then has a think.
struct Layer {
    norm: Norm,
    qkv: Linear,
    gates: Linear,
    out: Linear,
    think_norm: Norm,
    think: [Linear; 2],
}

impl Layer {
    /// `x` is any number of runs of `long` rows, each run on its own.
    fn run(&self, x: &mut [f32], long: usize, turns: &[[f32; 2]]) {
        let wide = self.norm.0.len();
        let heads = wide / HEAD;
        let normed = self.norm.run(x);
        let qkv = self.qkv.run(&normed);
        let gates = self.gates.run(&normed);
        let mut mixed = vec![0f32; x.len()];
        let mut look = vec![0f32; long * long];
        let mut seen = vec![0f32; long * HEAD];
        let mut q = vec![0f32; long * HEAD];
        let mut k = vec![0f32; long * HEAD];
        for run in 0..x.len() / wide / long {
            let from = run * long;
            for h in 0..heads {
                let at = |part: usize, row: usize| {
                    &qkv[(from + row) * 3 * wide + part * wide + h * HEAD..][..HEAD]
                };
                // Turned by how far along they are, so near and far differ.
                for (part, to) in [(0, &mut q), (1, &mut k)] {
                    for (row, to) in to.chunks_mut(HEAD).enumerate() {
                        let turns = &turns[row * HEAD / 2..];
                        let pairs = to.as_chunks_mut::<2>().0.iter_mut();
                        for ((to, x), [c, s]) in
                            pairs.zip(at(part, row).as_chunks::<2>().0).zip(turns)
                        {
                            *to = [x[0] * c - x[1] * s, x[1] * c + x[0] * s];
                        }
                    }
                }
                times(
                    &q,
                    &Strips::new(HEAD, long, |i, j| k[j * HEAD + i]),
                    &mut look,
                );
                for row in look.chunks_mut(long) {
                    soften(row, (HEAD as f32).powf(-0.5));
                }
                times(
                    &look,
                    &Strips::new(long, HEAD, |i, j| at(2, i)[j]),
                    &mut seen,
                );
                for (row, seen) in seen.chunks(HEAD).enumerate() {
                    let gate = 1.0 / (1.0 + (-gates[(from + row) * heads + h]).exp());
                    let to = &mut mixed[(from + row) * wide + h * HEAD..][..HEAD];
                    to.iter_mut().zip(seen).for_each(|(t, s)| *t = s * gate);
                }
            }
        }
        let add = |x: &mut [f32], y: &[f32]| x.iter_mut().zip(y).for_each(|(x, y)| *x += y);
        add(x, &self.out.run(&mixed));
        let mut thought = self.think[0].run(&self.think_norm.run(x));
        gelu(&mut thought);
        add(x, &self.think[1].run(&thought));
    }
}

/// Looks at a few bands and three frames at a time.
struct Patch {
    by: Linear,
    tall: usize,
    /// How the numbers it makes are evened out.
    scale: Vec<f32>,
}

impl Patch {
    /// `x` is bands of frames of `deep` numbers.
    fn run(&self, x: &[f32], frames: usize, deep: usize) -> Vec<f32> {
        let bands = x.len() / frames / deep / self.tall;
        let size = self.tall * 3 * deep;
        let mut patches = vec![0f32; bands * frames * size];
        for (i, patch) in patches.chunks_mut(size).enumerate() {
            let (band, t) = (i / frames * self.tall, i % frames);
            for (j, to) in patch.chunks_mut(deep).enumerate() {
                // One frame either side; nothing beyond the ends.
                let (b, t) = (band + j / 3, t + j % 3);
                if (1..=frames).contains(&t) {
                    to.copy_from_slice(&x[(b * frames + t - 1) * deep..][..deep]);
                }
            }
        }
        let mut out = self.by.run(&patches);
        for row in out.chunks_mut(self.scale.len()) {
            row.iter_mut().zip(&self.scale).for_each(|(x, s)| *x *= s);
        }
        gelu(&mut out);
        out
    }
}

struct Front {
    across: Layer,
    along: Layer,
    patch: Patch,
}

pub struct Net {
    even: [Vec<f32>; 2],
    stem: Patch,
    front: Vec<Front>,
    narrow: Linear,
    layers: Vec<Layer>,
    norm: Norm,
    head: Linear,
    freqs: Vec<f32>,
}

/// The file's numbers, by name.
pub(crate) struct Weights(HashMap<String, (Vec<usize>, Vec<f32>)>);

impl Weights {
    pub(crate) fn read(path: &Path) -> Result<Self> {
        let raw = std::fs::read(path)?;
        let end = raw.iter().position(|b| *b == b'\n').context("no heading")?;
        let head: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&raw[..end])?;
        // The numbers are in the order they were written, which may not be the
        // order the names are read in.
        let mut names: Vec<_> = head.iter().collect();
        let text = std::str::from_utf8(&raw[..end])?;
        names.sort_by_key(|(k, _)| text.find(&format!("\"{k}\"")));
        let mut rest = raw[end + 1..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b));
        let mut all = HashMap::new();
        for (name, shape) in names {
            let shape: Vec<usize> = serde_json::from_value(shape.clone())?;
            let n = shape.iter().product();
            let v: Vec<f32> = rest.by_ref().take(n).collect();
            if v.len() != n {
                bail!("{name} is cut short");
            }
            all.insert(name.clone(), (shape, v));
        }
        Ok(Self(all))
    }

    fn take(&mut self, name: &str) -> Result<(Vec<usize>, Vec<f32>)> {
        self.0.remove(name).with_context(|| format!("no {name}"))
    }

    pub(crate) fn vec(&mut self, name: &str) -> Result<Vec<f32>> {
        Ok(self.take(name)?.1)
    }

    /// Written with what goes in down the side, and out along the top.
    pub(crate) fn across(&mut self, name: &str) -> Result<Linear> {
        let (shape, w) = self.take(name)?;
        let [into, out] = shape[..] else {
            bail!("{name} is an odd shape");
        };
        Ok(Linear {
            by: Strips::new(into, out, |i, o| w[i * out + o]),
            plus: self.vec(&format!("{name}.plus"))?,
        })
    }

    fn linear(&mut self, name: &str) -> Result<Linear> {
        let (shape, w) = self.take(&format!("{name}.weight"))?;
        let [out, into] = shape[..] else {
            bail!("{name} is an odd shape");
        };
        Ok(Linear {
            by: Strips::new(into, out, |i, o| w[o * into + i]),
            plus: self.vec(&format!("{name}.bias")).unwrap_or_default(),
        })
    }

    fn patch(&mut self, conv: &str, norm: &str) -> Result<Patch> {
        let (shape, w) = self.take(&format!("{conv}.weight"))?;
        let [out, deep, tall, 3] = shape[..] else {
            bail!("{conv} is an odd shape");
        };
        let scale = self.vec(&format!("{norm}.scale"))?;
        let shift = self.vec(&format!("{norm}.shift"))?;
        let size = tall * 3 * deep;
        // By place in the patch, then depth.
        let at = |i: usize, o: usize| w[(o * deep + i % deep) * tall * 3 + i / deep];
        Ok(Patch {
            by: Linear {
                by: Strips::new(size, out, at),
                plus: shift.iter().zip(&scale).map(|(p, s)| p / s).collect(),
            },
            tall,
            scale,
        })
    }

    fn layer(&mut self, look: &str, think: &str) -> Result<Layer> {
        Ok(Layer {
            norm: Norm(self.vec(&format!("{look}.norm.gamma"))?),
            qkv: self.linear(&format!("{look}.to_qkv"))?,
            gates: self.linear(&format!("{look}.to_gates"))?,
            out: self.linear(&format!("{look}.to_out.0"))?,
            think_norm: Norm(self.vec(&format!("{think}.net.0.gamma"))?),
            think: [
                self.linear(&format!("{think}.net.1"))?,
                self.linear(&format!("{think}.net.4"))?,
            ],
        })
    }
}

/// `x` is `a` runs of `b` rows; the other way about.
fn swap(x: &[f32], a: usize, b: usize) -> Vec<f32> {
    let wide = x.len() / a / b;
    let mut out = Vec::with_capacity(x.len());
    for j in 0..b {
        for i in 0..a {
            out.extend_from_slice(&x[(i * b + j) * wide..][..wide]);
        }
    }
    out
}

impl Net {
    pub fn load(path: &Path) -> Result<Self> {
        let mut w = Weights::read(path)?;
        let front = (0..3).map(|i| {
            let at = format!("frontend.blocks.{i}");
            Ok(Front {
                across: w.layer(&format!("{at}.partial.attnF"), &format!("{at}.partial.ffF"))?,
                along: w.layer(&format!("{at}.partial.attnT"), &format!("{at}.partial.ffT"))?,
                patch: w.patch(&format!("{at}.conv2d"), &format!("{at}.norm"))?,
            })
        });
        let front = front.collect::<Result<_>>()?;
        let mut layers = vec![];
        while w.0.contains_key(&format!(
            "transformer_blocks.layers.{}.0.norm.gamma",
            layers.len()
        )) {
            let at = format!("transformer_blocks.layers.{}", layers.len());
            layers.push(w.layer(&format!("{at}.0"), &format!("{at}.1"))?);
        }
        Ok(Self {
            even: [
                w.vec("frontend.stem.bn1d.scale")?,
                w.vec("frontend.stem.bn1d.shift")?,
            ],
            stem: w.patch("frontend.stem.conv2d", "frontend.stem.bn2d")?,
            front,
            narrow: w.linear("frontend.linear")?,
            layers,
            norm: Norm(w.vec("transformer_blocks.norm.gamma")?),
            head: w.linear("task_heads.beat_downbeat_lin")?,
            freqs: w.vec("freqs")?,
        })
    }

    /// How likely each frame is a beat, and a 1.
    pub fn hear(&self, sound: &[[f32; BANDS]]) -> Vec<[f32; 2]> {
        let frames = sound.len();
        let turns: Vec<[f32; 2]> = (0..frames.max(BANDS))
            .flat_map(|i| self.freqs.iter().map(move |f| i as f32 * f))
            .map(|a| [a.cos(), a.sin()])
            .collect();
        let mut x: Vec<f32> = (0..BANDS)
            .flat_map(|b| {
                sound
                    .iter()
                    .map(move |s| s[b] * self.even[0][b] + self.even[1][b])
            })
            .collect();
        x = self.stem.run(&x, frames, 1);
        let mut bands = BANDS / 4;
        for f in &self.front {
            let deep = x.len() / frames / bands;
            x = swap(&x, bands, frames);
            f.across.run(&mut x, bands, &turns);
            x = swap(&x, frames, bands);
            f.along.run(&mut x, frames, &turns);
            x = f.patch.run(&x, frames, deep);
            bands /= 2;
        }
        // All of a frame's bands side by side, each depth's together.
        let deep = x.len() / frames / bands;
        let mut flat = vec![0f32; x.len()];
        for (i, v) in x.iter().enumerate() {
            let (b, t, d) = (i / deep / frames, i / deep % frames, i % deep);
            flat[(t * deep + d) * bands + b] = *v;
        }
        x = self.narrow.run(&flat);
        for l in &self.layers {
            l.run(&mut x, frames, &turns);
        }
        let out = self.head.run(&self.norm.run(&x));
        // A 1 is a beat too.
        out.as_chunks::<2>()
            .0
            .iter()
            .map(|[b, d]| [b + d, *d])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplies_any_size() {
        for (n, wide, cols) in [(1, 1, 1), (4, 5, 16), (7, 12, 33), (9, 32, 20)] {
            let a: Vec<f32> = (0..n * wide).map(|i| (i as f32 * 0.7).sin()).collect();
            let b = |i: usize, j: usize| ((i * cols + j) as f32 * 0.3).cos();
            let mut out = vec![0.0; n * cols];
            times(&a, &Strips::new(wide, cols, b), &mut out);
            for (k, o) in out.iter().enumerate() {
                let (r, c) = (k / cols, k % cols);
                let real: f32 = (0..wide).map(|i| a[r * wide + i] * b(i, c)).sum();
                assert!((o - real).abs() < 1e-4, "{n} {wide} {cols}");
            }
        }
    }

    #[test]
    fn quick_sums_are_near_enough() {
        for i in -400..400 {
            let x = i as f32 / 20.0;
            assert!((exp(x) / x.exp() - 1.0).abs() < 1e-5, "{x}");
        }
        // The real thing, from a table.
        let mut v = [-3.0, -1.0, 0.0, 0.5, 2.0];
        gelu(&mut v);
        let real = [-0.004_049_7, -0.158_655_26, 0.0, 0.345_731_2, 1.954_499_7];
        for (a, b) in v.iter().zip(real) {
            assert!((a - b).abs() < 1e-5, "{a} {b}");
        }
    }

    /// `BIGLIGHT_NET=beat.net BIGLIGHT_NET_CHECK=check.bin`: frames in, then
    /// what the original makes of them.
    #[test]
    #[ignore = "needs the model and what the original made of something"]
    fn agrees_with_the_original() {
        let path = |k: &str| std::env::var(k).unwrap();
        let net = Net::load(Path::new(&path("BIGLIGHT_NET"))).unwrap();
        let raw = std::fs::read(path("BIGLIGHT_NET_CHECK")).unwrap();
        let v: Vec<f32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let frames = v.len() / (BANDS + 2);
        let (sound, real) = v.split_at(frames * BANDS);
        let began = std::time::Instant::now();
        let out = net.hear(sound.as_chunks::<BANDS>().0);
        println!("{frames} frames in {} ms", began.elapsed().as_millis());
        let off = out.iter().zip(real.as_chunks::<2>().0);
        let off = off.map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()));
        let off = off.fold(0.0, f32::max);
        println!("furthest off {off}");
        assert!(off < 0.05);
    }
}
