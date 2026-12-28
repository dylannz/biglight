//! Pointing moving heads at places on the stage.
//!
//! Calibration: you steer a moving head onto four or more marks on the stage
//! floor and we record the pan and tilt at each. Nothing about the light needs
//! measuring - not where it hangs, not which way round it is.
//!
//! Why that is enough: a point P on the floor seen from the light, in the
//! light's own frame, is the direction R·(P - C), where C is where the light
//! hangs and R is how it is turned. For floor points (x, y, 0) that direction
//! is a linear function of (x, y, 1) - a 3×3 matrix H = [r1 r2 -R·C], up to
//! scale. Four marks pin H down (more average out the error). The first two
//! columns of H are columns of a rotation, which fixes the scale; from there
//! R and C fall out. With R and C we can aim at any point, at any height.
//!
//! The light's pan/tilt is turned into a direction with the usual spherical
//! convention, tilt measured from straight out of the base (the middle of
//! the tilt range). Pan direction and zero don't matter - a pan that runs the
//! other way just shows up as a mirrored R. The pan and tilt *ranges* do
//! matter, and makers' figures are often wrong or missing, so with five or
//! more marks we also work out how far off the driver's ranges are (the
//! scale that makes the marks agree best) and correct for it.

use nalgebra::{Matrix3, SMatrix, SymmetricEigen, Vector3};
use serde::{Deserialize, Serialize};

/// One calibration point: a floor mark (metres) and the pan/tilt (degrees)
/// that put the beam on it. `z` is the height of the floor the mark is on
/// (a raised stage); all the marks for one light must be at the same height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub z: f64,
    pub pan: f64,
    pub tilt: f64,
    /// The mark is overhead (on the ceiling), so the light is below it.
    /// Marks seen from below look just like their mirror image seen from
    /// above; this says which.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ceiling: bool,
}

/// Where a moving head hangs and how it is turned, worked out from samples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Stage-to-light rotation (may be a mirror image, see module docs), rows.
    pub rot: [[f64; 3]; 3],
    /// Where the light is, in stage metres (z up from the floor).
    pub pos: [f64; 3],
    /// Worst disagreement between the fit and the samples, in degrees.
    pub error_deg: f64,
    /// Real degrees per driver degree, for pan and tilt: 1 when the driver's
    /// ranges are right. Pan/tilt going in and out of a pose are in driver
    /// degrees (what the DMX value means to the driver); this corrects them.
    #[serde(default = "one")]
    pub pan_scale: f64,
    #[serde(default = "one")]
    pub tilt_scale: f64,
    /// Real degrees of tilt at the driver's tilt 0: some heads' 'straight
    /// out of the base' isn't at the middle of their tilt channel. Real tilt
    /// = driver tilt × tilt_scale + tilt_offset.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tilt_offset: f64,
}

/// How far either way of the middle a head is ever sent, in driver degrees. A
/// head that has lost its place by a few degrees is driven into its end stop
/// at the ends of its range, and then loses it by more.
pub fn safe(range: f64) -> f64 {
    range * 0.48
}

/// Going further round than this from the middle (as a part of the range)
/// starts to count against a way of reaching a point.
const EASY: f64 = 0.35;
/// It's a new place, not the next step of a movement, from this many degrees.
const JUMP: f64 = 40.0;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn one() -> f64 {
    1.0
}

/// The beam direction, in the light's own frame, for a pan and tilt.
pub fn direction(pan_deg: f64, tilt_deg: f64) -> Vector3<f64> {
    let (p, t) = (pan_deg.to_radians(), tilt_deg.to_radians());
    Vector3::new(t.sin() * p.cos(), t.sin() * p.sin(), t.cos())
}

/// Work out where a light hangs from its marks. With five or more marks the
/// pan and tilt ranges are checked too: if scaling them makes the marks agree
/// clearly better, the scaled fit is used.
pub fn solve(samples: &[Sample]) -> Result<Pose, String> {
    fit_ranges(samples.len(), |sp, st| solve_scaled(samples, sp, st))
}

/// Fit at the driver's own pan/tilt ranges, and with five or more marks see
/// whether scaled ranges explain them clearly better.
fn fit_ranges(n: usize, fit: impl Fn(f64, f64) -> Result<Fit, String>) -> Result<Pose, String> {
    let plain = fit(1.0, 1.0)?;
    // Hand-aimed marks are good to about half a degree; below a degree off,
    // the driver's ranges are as right as the marks can tell.
    if n < 5 || plain.rms < 1.0 {
        return Ok(plain.pose);
    }
    // Makers' figures are off by a fifth or so, not by half: a fit that wants
    // more is making up for something else (a mark missed, the wrong size).
    let (lo, hi) = (0.65, 1.55);
    let cost = |v: [f64; 2]| {
        let (sp, st) = (v[0].exp(), v[1].exp());
        if !(lo..=hi).contains(&sp) || !(lo..=hi).contains(&st) {
            return f64::INFINITY;
        }
        fit(sp, st).map(|f| f.rms).unwrap_or(f64::INFINITY)
    };
    // Start from a few guesses: the search surface can have shallow dips.
    let mut best = ([0.0, 0.0], plain.rms);
    for start in [
        [0.0, 0.0],
        [0.25, 0.0],
        [-0.25, 0.0],
        [0.0, 0.25],
        [0.0, -0.25],
    ] {
        let found = nelder_mead(&cost, start, 0.1);
        if found.1 < best.1 {
            best = found;
        }
    }
    // Only trust a rescale that explains the marks much better, and not
    // one pressed against the edge of what's believable.
    let (sp, st) = (best.0[0].exp(), best.0[1].exp());
    let edge = |v: f64| v < lo * 1.02 || v > hi / 1.02;
    if best.1 < plain.rms * 0.5 && !edge(sp) && !edge(st) {
        Ok(fit(sp, st)?.pose)
    } else {
        Ok(plain.pose)
    }
}

/// When you know where the light is (measured), only which way it faces is
/// left to find - far steadier than finding both from the marks. Best
/// rotation from the marks' directions (Kabsch; a mirror image is allowed,
/// for a pan that runs the other way). Mirrored walks of the marks are
/// tried too, as in [`solve_near`].
pub fn solve_at(
    samples: &[Sample],
    at: [f64; 3],
) -> Result<(Pose, Vec<Sample>, Option<String>), String> {
    if samples.len() < 2 {
        return Err(format!("Need at least 2 marks, have {}", samples.len()));
    }
    let mut tried = Vec::new();
    for (marks, what) in mirrors(samples) {
        if let Ok(pose) = fit_ranges(marks.len(), |sp, st| facing_at(&marks, at, sp, st)) {
            tried.push((pose, marks, what));
        }
    }
    let Some(first) = tried.first() else {
        return Err("Could not make sense of those marks".into());
    };
    let best = tried
        .iter()
        .min_by(|a, b| a.0.error_deg.total_cmp(&b.0.error_deg))
        .unwrap();
    let clearly =
        best.0.error_deg < first.0.error_deg * 0.7 && first.0.error_deg - best.0.error_deg > 1.0;
    let pick = if clearly { best } else { first };
    Ok((pick.0, pick.1.clone(), pick.2.clone()))
}

fn facing_at(raw: &[Sample], at: [f64; 3], pan_scale: f64, tilt_scale: f64) -> Result<Fit, String> {
    let pos = Vector3::from(at);
    let mut h = Matrix3::zeros();
    for s in raw {
        let world = Vector3::new(s.x, s.y, s.z) - pos;
        if world.norm() < 0.05 {
            return Err("A mark is right where the light is".into());
        }
        let d = direction(s.pan * pan_scale, s.tilt * tilt_scale);
        h += d * world.normalize().transpose();
    }
    let svd = h.svd(true, true);
    let rot = svd.u.unwrap() * svd.v_t.unwrap();
    let pose = Pose {
        rot: to_rows(&rot),
        pos: at,
        error_deg: 0.0,
        pan_scale,
        tilt_scale,
        tilt_offset: 0.0,
    };
    let errs: Vec<f64> = raw
        .iter()
        .map(|s| {
            let want = pose.local(Vector3::new(s.x, s.y, s.z));
            want.angle(&direction(s.pan * pan_scale, s.tilt * tilt_scale))
                .to_degrees()
        })
        .collect();
    let rms = (errs.iter().map(|e| e * e).sum::<f64>() / errs.len() as f64).sqrt();
    Ok(Fit {
        pose: Pose {
            error_deg: errs.iter().copied().fold(0.0, f64::max),
            ..pose
        },
        rms,
    })
}

/// The marks as walked, and mirrored left-right, front-back and both: the
/// usual ways of walking them wrongly.
fn mirrors(samples: &[Sample]) -> Vec<(Vec<Sample>, Option<String>)> {
    let span = |f: fn(&Sample) -> f64| {
        let lo = samples.iter().map(f).fold(f64::INFINITY, f64::min);
        let hi = samples.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
        lo + hi
    };
    let (sx, sy) = (span(|s| s.x), span(|s| s.y));
    [
        (false, false, None),
        (true, false, Some("left and right")),
        (false, true, Some("front and back")),
        (true, true, Some("left and right, and front and back,")),
    ]
    .into_iter()
    .map(|(fx, fy, what)| {
        let marks = samples
            .iter()
            .map(|s| Sample {
                x: if fx { sx - s.x } else { s.x },
                y: if fy { sy - s.y } else { s.y },
                ..*s
            })
            .collect();
        (marks, what.map(String::from))
    })
    .collect()
}

/// Marks that were walked in the wrong order (left and right swapped, say)
/// fit just as well as the right ones, mirrored - the maths can't tell.
/// Knowing roughly where the light is can: try the mirror images and keep
/// whichever puts the light nearest there. Returns the pose, the marks
/// (corrected), and what was swapped, if anything.
pub fn solve_near(
    samples: &[Sample],
    near: Option<(f64, f64)>,
) -> Result<(Pose, Vec<Sample>, Option<String>), String> {
    let Some((nx, ny)) = near else {
        return solve(samples).map(|p| (p, samples.to_vec(), None));
    };
    let mut tried = Vec::new();
    for (marks, what) in mirrors(samples) {
        if let Ok(pose) = solve(&marks) {
            let off = ((pose.pos[0] - nx).powi(2) + (pose.pos[1] - ny).powi(2)).sqrt();
            tried.push((off, pose, marks, what));
        }
    }
    let Some(first) = tried.first() else {
        return solve(samples).map(|p| (p, samples.to_vec(), None));
    };
    let best = tried.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    // Keep the marks as walked unless a mirror is clearly closer (by half a
    // metre, or by a third in a small room).
    let clearly = first.0 - best.0 >= 0.5 || best.0 < first.0 * 0.7;
    let pick = if clearly { best } else { first };
    Ok((pick.1, pick.2.clone(), pick.3.clone()))
}

/// Minimise `f` over two numbers by the Nelder-Mead simplex method.
fn nelder_mead(f: &dyn Fn([f64; 2]) -> f64, start: [f64; 2], step: f64) -> ([f64; 2], f64) {
    let mut pts = [
        start,
        [start[0] + step, start[1]],
        [start[0], start[1] + step],
    ];
    let mut vals = pts.map(f);
    for _ in 0..200 {
        let mut idx = [0, 1, 2];
        idx.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
        let (b, m, w) = (idx[0], idx[1], idx[2]);
        if (vals[w] - vals[b]).abs() < 1e-7 && (pts[w][0] - pts[b][0]).abs() < 1e-5 {
            break;
        }
        let c = [(pts[b][0] + pts[m][0]) / 2.0, (pts[b][1] + pts[m][1]) / 2.0];
        let at = |k: f64| [c[0] + k * (pts[w][0] - c[0]), c[1] + k * (pts[w][1] - c[1])];
        let r = at(-1.0);
        let fr = f(r);
        if fr < vals[b] {
            let e = at(-2.0);
            let fe = f(e);
            (pts[w], vals[w]) = if fe < fr { (e, fe) } else { (r, fr) };
        } else if fr < vals[m] {
            (pts[w], vals[w]) = (r, fr);
        } else {
            let k = at(0.5);
            let fk = f(k);
            if fk < vals[w] {
                (pts[w], vals[w]) = (k, fk);
            } else {
                for i in [m, w] {
                    pts[i] = [(pts[i][0] + pts[b][0]) / 2.0, (pts[i][1] + pts[b][1]) / 2.0];
                    vals[i] = f(pts[i]);
                }
            }
        }
    }
    let i = (0..3).min_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap();
    (pts[i], vals[i])
}

struct Fit {
    pose: Pose,
    rms: f64,
}

fn solve_scaled(raw: &[Sample], pan_scale: f64, tilt_scale: f64) -> Result<Fit, String> {
    let samples: Vec<Sample> = raw
        .iter()
        .map(|s| Sample {
            pan: s.pan * pan_scale,
            tilt: s.tilt * tilt_scale,
            ..*s
        })
        .collect();
    let samples = &samples[..];
    if samples.len() < 4 {
        return Err(format!("Need at least 4 marks, have {}", samples.len()));
    }
    let z0 = samples[0].z;
    if samples.iter().any(|s| (s.z - z0).abs() > 0.05) {
        return Err(
            "Use marks that are all on the same floor (all on the stage, or all in the audience)"
                .into(),
        );
    }

    // Centre and scale the floor points so the maths is well conditioned.
    let n = samples.len() as f64;
    let (cx, cy) = (
        samples.iter().map(|s| s.x).sum::<f64>() / n,
        samples.iter().map(|s| s.y).sum::<f64>() / n,
    );
    let spread = samples
        .iter()
        .map(|s| ((s.x - cx).powi(2) + (s.y - cy).powi(2)).sqrt())
        .sum::<f64>()
        / n;
    if spread < 0.1 {
        return Err("The marks are too close together - spread them over the stage".into());
    }
    let k = std::f64::consts::SQRT_2 / spread;
    let norm = Matrix3::new(k, 0.0, -k * cx, 0.0, k, -k * cy, 0.0, 0.0, 1.0);

    // Each sample says direction × (H·p) = 0: three equations (two independent)
    // in the nine entries of H. Collect them as M = AᵀA and take its null vector.
    let mut m = SMatrix::<f64, 9, 9>::zeros();
    for s in samples {
        let p = norm * Vector3::new(s.x, s.y, 1.0);
        let d = direction(s.pan, s.tilt);
        let rows: [[f64; 9]; 3] = [
            [
                0.0,
                0.0,
                0.0,
                -d.z * p.x,
                -d.z * p.y,
                -d.z * p.z,
                d.y * p.x,
                d.y * p.y,
                d.y * p.z,
            ],
            [
                d.z * p.x,
                d.z * p.y,
                d.z * p.z,
                0.0,
                0.0,
                0.0,
                -d.x * p.x,
                -d.x * p.y,
                -d.x * p.z,
            ],
            [
                -d.y * p.x,
                -d.y * p.y,
                -d.y * p.z,
                d.x * p.x,
                d.x * p.y,
                d.x * p.z,
                0.0,
                0.0,
                0.0,
            ],
        ];
        for row in rows {
            let r = SMatrix::<f64, 1, 9>::from_row_slice(&row);
            m += r.transpose() * r;
        }
    }
    let eig = SymmetricEigen::new(m);
    let mut order: Vec<usize> = (0..9).collect();
    order.sort_by(|&a, &b| eig.eigenvalues[a].total_cmp(&eig.eigenvalues[b]));
    let (next, largest) = (eig.eigenvalues[order[1]], eig.eigenvalues[order[8]]);
    if next <= largest * 1e-9 {
        return Err("Those marks are in a line - use marks spread across the stage".into());
    }
    let h = eig.eigenvectors.column(order[0]);
    let mut hm = Matrix3::new(h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8]) * norm;

    // H is only known up to sign: make it point the beams the right way.
    let agree: f64 = samples
        .iter()
        .map(|s| direction(s.pan, s.tilt).dot(&(hm * Vector3::new(s.x, s.y, 1.0))))
        .sum();
    if agree < 0.0 {
        hm = -hm;
    }

    let (h1, h2, h3) = (
        hm.column(0).into_owned(),
        hm.column(1).into_owned(),
        hm.column(2).into_owned(),
    );
    let scale = 2.0 / (h1.norm() + h2.norm());
    let (r1, r2, t) = (h1 * scale, h2 * scale, h3 * scale);

    // The third column is r1 × r2 or its mirror image; the right one puts
    // the light above the floor (or below the ceiling).
    let overhead = samples[0].ceiling;
    let mut best: Option<(Matrix3<f64>, Vector3<f64>)> = None;
    for sign in [1.0, -1.0] {
        let raw = Matrix3::from_columns(&[r1, r2, r1.cross(&r2) * sign]);
        let svd = raw.svd(true, true);
        let rot = svd.u.unwrap() * svd.v_t.unwrap();
        let pos = -(rot.transpose() * t);
        if (pos.z > 0.0) != overhead && best.is_none() {
            best = Some((rot, pos));
        }
    }
    let Some((rot, pos)) = best else {
        return Err("Could not make sense of those positions - check each mark was hit".into());
    };

    let mut pose = Pose {
        rot: to_rows(&rot),
        pos: [pos.x, pos.y, pos.z + z0],
        error_deg: 0.0,
        pan_scale,
        tilt_scale,
        tilt_offset: 0.0,
    };
    let errs: Vec<f64> = samples
        .iter()
        .map(|s| {
            let want = pose.local(Vector3::new(s.x, s.y, z0));
            let got = direction(s.pan, s.tilt);
            want.angle(&got).to_degrees()
        })
        .collect();
    pose.error_deg = errs.iter().copied().fold(0.0, f64::max);
    let rms = (errs.iter().map(|e| e * e).sum::<f64>() / errs.len() as f64).sqrt();
    Ok(Fit { pose, rms })
}

fn to_rows(m: &Matrix3<f64>) -> [[f64; 3]; 3] {
    [
        [m[(0, 0)], m[(0, 1)], m[(0, 2)]],
        [m[(1, 0)], m[(1, 1)], m[(1, 2)]],
        [m[(2, 0)], m[(2, 1)], m[(2, 2)]],
    ]
}

impl Pose {
    fn rot(&self) -> Matrix3<f64> {
        let r = &self.rot;
        Matrix3::new(
            r[0][0], r[0][1], r[0][2], r[1][0], r[1][1], r[1][2], r[2][0], r[2][1], r[2][2],
        )
    }

    /// Unit direction to a stage point, in the light's frame.
    fn local(&self, point: Vector3<f64>) -> Vector3<f64> {
        (self.rot() * (point - Vector3::from(self.pos))).normalize()
    }

    /// Pan and tilt that put the beam through `(x, y, z)`. A moving head can
    /// usually reach a point two ways (and pan wraps); pick the one nearest
    /// `near` so it doesn't swing round the long way. `None` if the point is
    /// outside what the light's pan and tilt can reach.
    pub fn aim(
        &self,
        x: f64,
        y: f64,
        z: f64,
        near: (f64, f64),
        pan_range: f64,
        tilt_range: f64,
    ) -> Option<(f64, f64)> {
        let (best, inside) = self.reach(x, y, z, near, pan_range, tilt_range, false);
        inside.then_some(best)
    }

    /// Like `aim`, but for a point it can't quite reach, the nearest it can
    /// get (pan and tilt at their limits) rather than nothing: a light that
    /// stops dead mid-sweep looks broken, one that leans as far as it can
    /// doesn't.
    pub fn aim_closest(
        &self,
        x: f64,
        y: f64,
        z: f64,
        near: (f64, f64),
        pan_range: f64,
        tilt_range: f64,
    ) -> (f64, f64) {
        let ((p, t), _) = self.reach(x, y, z, near, pan_range, tilt_range, true);
        (
            p.clamp(-safe(pan_range), safe(pan_range)),
            t.clamp(-safe(tilt_range), safe(tilt_range)),
        )
    }

    /// The pan and tilt nearest `near` that put the beam through the point,
    /// and whether it is within the ranges. With `room` it goes for the way
    /// that leaves it room to carry on, rather than the nearest: always the
    /// nearest winds it round to its end stop.
    #[allow(clippy::too_many_arguments)]
    fn reach(
        &self,
        x: f64,
        y: f64,
        z: f64,
        near: (f64, f64),
        pan_range: f64,
        tilt_range: f64,
        room: bool,
    ) -> ((f64, f64), bool) {
        let d = self.local(Vector3::new(x, y, z));
        // The real pan and tilt, then the ways of reaching them, in driver
        // degrees: that is what the DMX limits are in.
        let (ps, ts, off) = (self.pan_scale, self.tilt_scale, self.tilt_offset);
        let tilt = d.z.clamp(-1.0, 1.0).acos().to_degrees();
        let pan = d.y.atan2(d.x).to_degrees();
        let (half_pan, half_tilt) = (safe(pan_range) + 1e-6, safe(tilt_range) + 1e-6);
        let mut ways = vec![];
        for k in -2..=2 {
            for (rp, rt) in [
                (pan + 360.0 * k as f64, tilt),
                (pan + 180.0 + 360.0 * k as f64, -tilt),
            ] {
                let (p, t) = (rp / ps, (rt - off) / ts);
                let outside = (p.abs() - half_pan).max(0.0) + (t.abs() - half_tilt).max(0.0);
                let far = (p - near.0).powi(2) + (t - near.1).powi(2);
                ways.push((p, t, outside, far));
            }
        }
        let nearest = ways.iter().filter(|w| w.2 == 0.0).map(|w| w.3);
        let jump = room && nearest.fold(f64::INFINITY, f64::min) > JUMP * JUMP;
        let cost = |&(p, _, outside, far): &(f64, f64, f64, f64)| {
            let wound = (p.abs() - EASY * pan_range).max(0.0);
            let way = match (room, jump) {
                // Travelling anyway, so end up near the middle.
                (_, true) => 0.3 * far + p * p,
                (true, false) => far + 25.0 * wound * wound,
                (false, false) => far,
            };
            outside * 1e6 + way
        };
        let best = ways.iter().min_by(|a, b| cost(a).total_cmp(&cost(b)));
        let (p, t, outside, _) = *best.expect("there are always some ways");
        ((p, t), outside == 0.0)
    }

    /// Which way the beam goes in the room at this pan and tilt.
    fn beam(&self, pan: f64, tilt: f64) -> Vector3<f64> {
        self.rot().transpose()
            * direction(
                pan * self.pan_scale,
                tilt * self.tilt_scale + self.tilt_offset,
            )
    }

    /// Where the beam ends up in a room this wide, deep and high: on the
    /// floor, a wall or the ceiling.
    pub fn lands(&self, pan: f64, tilt: f64, size: [f64; 3]) -> [f64; 3] {
        let way = self.beam(pan, tilt);
        let far = (0..3)
            .filter(|&i| way[i].abs() > 1e-9)
            .map(|i| {
                let edge = if way[i] > 0.0 { size[i] } else { 0.0 };
                ((edge - self.pos[i]) / way[i]).max(0.0)
            })
            .fold(f64::INFINITY, f64::min);
        if !far.is_finite() {
            return self.pos;
        }
        std::array::from_fn(|i| self.pos[i] + far * way[i])
    }

    /// Where the beam crosses height `z` at this pan and tilt, if it does.
    pub fn floor_hit(&self, pan: f64, tilt: f64, z: f64) -> Option<(f64, f64)> {
        let world = self.beam(pan, tilt);
        if world.z > -1e-6 {
            return None;
        }
        let s = (z - self.pos[2]) / world.z;
        Some((self.pos[0] + s * world.x, self.pos[1] + s * world.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::Rotation3;

    /// A light hung 5 m up, 1 m in front of the stage, turned at an odd angle,
    /// and the pan/tilt it would need to hit `point`.
    struct Rig {
        rot: Matrix3<f64>,
        pos: Vector3<f64>,
        mirror: bool,
    }

    impl Rig {
        fn new(mirror: bool) -> Self {
            let world_from_light = Rotation3::from_euler_angles(std::f64::consts::PI, 0.2, 0.6);
            Rig {
                rot: world_from_light.inverse().into_inner(),
                pos: Vector3::new(3.0, -1.0, 5.0),
                mirror,
            }
        }

        fn pan_tilt(&self, x: f64, y: f64) -> (f64, f64) {
            let d = (self.rot * (Vector3::new(x, y, 0.0) - self.pos)).normalize();
            let pan = d.y.atan2(d.x).to_degrees();
            let tilt = d.z.acos().to_degrees();
            if self.mirror {
                (-pan, tilt)
            } else {
                (pan, tilt)
            }
        }

        fn samples(&self, noise: f64) -> Vec<Sample> {
            let marks = [(1.0, 1.0), (7.0, 1.0), (7.0, 4.0), (1.0, 4.0), (4.0, 2.5)];
            marks
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| {
                    let (pan, tilt) = self.pan_tilt(x, y);
                    let wobble = noise * if i % 2 == 0 { 1.0 } else { -1.0 };
                    Sample {
                        x,
                        y,
                        z: 0.0,
                        pan: pan + wobble,
                        tilt: tilt - wobble,
                        ceiling: false,
                    }
                })
                .collect()
        }
    }

    #[test]
    fn finds_where_the_light_hangs() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        assert!((pose.pos[0] - 3.0).abs() < 0.01, "{:?}", pose.pos);
        assert!((pose.pos[1] + 1.0).abs() < 0.01, "{:?}", pose.pos);
        assert!((pose.pos[2] - 5.0).abs() < 0.01, "{:?}", pose.pos);
        assert!(pose.error_deg < 0.01);
    }

    #[test]
    fn aims_at_new_points_and_lands_on_them() {
        for mirror in [false, true] {
            let pose = solve(&Rig::new(mirror).samples(0.0)).unwrap();
            for (x, y) in [(2.0, 2.0), (6.5, 3.7), (4.0, 0.2)] {
                let (pan, tilt) = pose.aim(x, y, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
                let (hx, hy) = pose.floor_hit(pan, tilt, 0.0).unwrap();
                assert!(
                    (hx - x).abs() < 0.01 && (hy - y).abs() < 0.01,
                    "mirror {mirror}: {x},{y} -> {hx},{hy}"
                );
            }
        }
    }

    #[test]
    fn a_bit_of_slop_in_the_marks_still_works_and_is_reported() {
        let pose = solve(&Rig::new(false).samples(0.4)).unwrap();
        assert!(
            pose.error_deg > 0.05 && pose.error_deg < 2.0,
            "{}",
            pose.error_deg
        );
        let (pan, tilt) = pose.aim(4.0, 2.5, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
        let (hx, hy) = pose.floor_hit(pan, tilt, 0.0).unwrap();
        assert!((hx - 4.0).abs() < 0.15 && (hy - 2.5).abs() < 0.15);
    }

    #[test]
    fn aims_higher_than_the_floor() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        let (pan, tilt) = pose.aim(4.0, 2.0, 1.5, (0.0, 0.0), 540.0, 270.0).unwrap();
        let d = direction(pan, tilt);
        let want = (Rig::new(false).rot
            * (Vector3::new(4.0, 2.0, 1.5) - Vector3::new(3.0, -1.0, 5.0)))
        .normalize();
        assert!(d.angle(&want).to_degrees() < 0.05);
    }

    #[test]
    fn prefers_the_nearest_way_round() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        let a = pose.aim(4.0, 2.0, 0.0, (200.0, 0.0), 540.0, 270.0).unwrap();
        let b = pose
            .aim(4.0, 2.0, 0.0, (-200.0, 0.0), 540.0, 270.0)
            .unwrap();
        assert!(a.0 > b.0, "{a:?} {b:?}");
        assert!((a.0 - 200.0).abs() <= 180.0 && (b.0 + 200.0).abs() <= 180.0);
    }

    #[test]
    fn marks_on_the_ceiling_for_a_light_standing_on_the_floor() {
        // Base on the floor, facing up, turned a little; the room's ceiling
        // corners and two wall middles, 2.6 m up.
        let rot = Rotation3::from_euler_angles(0.05, -0.08, 0.7).into_inner();
        let pos = Vector3::new(4.0, 5.0, 0.3);
        let (w, d, h) = (8.0, 10.0, 2.6);
        let marks = [
            (0.0, 0.0),
            (w, 0.0),
            (w, d),
            (0.0, d),
            (w / 2.0, 0.0),
            (0.0, d / 2.0),
        ];
        let sample = |ceiling| {
            marks
                .iter()
                .map(|&(x, y)| {
                    let v = (rot * (Vector3::new(x, y, h) - pos)).normalize();
                    Sample {
                        x,
                        y,
                        z: h,
                        pan: v.y.atan2(v.x).to_degrees(),
                        tilt: v.z.acos().to_degrees(),
                        ceiling,
                    }
                })
                .collect::<Vec<_>>()
        };
        let pose = solve(&sample(true)).unwrap();
        let at = Vector3::from(pose.pos);
        assert!((at - pos).norm() < 0.01, "found it on the floor: {at:?}");
        // and it can be sent anywhere, at any height, from there
        let want = (rot * (Vector3::new(6.0, 2.0, 1.5) - pos)).normalize();
        let (p, t) = pose.aim(6.0, 2.0, 1.5, (0.0, 0.0), 540.0, 270.0).unwrap();
        let got = direction(p, t);
        assert!(want.angle(&got).to_degrees() < 0.1);
        // Without saying the marks are overhead, it puts the light above
        // the ceiling instead: the mirror image.
        let mirrored = solve(&sample(false)).unwrap();
        assert!(mirrored.pos[2] > h, "{:?}", mirrored.pos);
    }

    #[test]
    fn knowing_where_the_light_is_undoes_swapped_marks() {
        // The real marks from a living room: two movers walked with left and
        // right swapped. They stand at the left and in the middle.
        let walk = |m: &[(f64, f64, f64, f64)]| -> Vec<Sample> {
            m.iter()
                .map(|&(pan, tilt, x, y)| Sample {
                    x,
                    y,
                    z: 0.0,
                    pan,
                    tilt,
                    ceiling: false,
                })
                .collect()
        };
        let m1 = walk(&[
            (60.6, 37.8, 0.2, 0.8),
            (-11.1, 61.1, 1.8, 0.8),
            (5.5, 69.8, 1.8, 0.0),
            (62.0, 55.2, 0.2, 0.0),
            (14.53, 38.48, 1.0, 0.8),
            (28.34, 52.88, 1.0, 0.4),
        ]);
        let m2 = walk(&[
            (-61.8, -45.6, 0.2, 0.8),
            (-137.4, -58.7, 1.8, 0.8),
            (-126.8, -69.1, 1.8, 0.0),
            (-65.3, -61.2, 0.2, 0.0),
            (-103.59, -36.08, 1.0, 0.8),
            (-94.45, -54.8, 1.0, 0.4),
        ]);
        let (pose, marks, fixed) = solve_near(&m2, Some((0.3, 1.0))).unwrap();
        assert_eq!(fixed.as_deref(), Some("left and right"));
        assert!(pose.pos[0] < 1.0, "now on the left half: {:?}", pose.pos);
        assert!(
            (marks[0].x - 1.8).abs() < 1e-6,
            "the first mark was really on the right"
        );
        let (pose, _, fixed) = solve_near(&m1, Some((0.7, 1.0))).unwrap();
        assert!(
            fixed.is_some() && pose.pos[0] < 1.1,
            "{fixed:?} {:?}",
            pose.pos
        );
        // Said to be in the middle, where it already nearly is: left alone.
        let (_, _, fixed) = solve_near(&m1, Some((1.0, 1.0))).unwrap();
        assert!(fixed.is_none());
        // Without a hint nothing changes, and the range fit stays believable.
        let (pose, _, fixed) = solve_near(&m1, None).unwrap();
        assert!(fixed.is_none());
        assert!(
            (0.65..=1.55).contains(&pose.tilt_scale) && pose.pos[0] < 2.0,
            "{:?}",
            pose
        );
        // A light already where it was said to be is left alone.
        let rig = Rig::new(false);
        let (pose, _, fixed) = solve_near(&rig.samples(0.0), Some((rig.pos.x, rig.pos.y))).unwrap();
        assert!(fixed.is_none() && (Vector3::from(pose.pos) - rig.pos).norm() < 0.01);
    }

    #[test]
    fn told_where_the_light_is_it_only_works_out_which_way_it_faces() {
        for mirror in [false, true] {
            let rig = Rig::new(mirror);
            let at = [rig.pos.x, rig.pos.y, rig.pos.z];
            // Even a little off, and with rough marks, aims land close.
            let (pose, _, fixed) =
                solve_at(&rig.samples(0.5), [at[0] + 0.1, at[1], at[2]]).unwrap();
            assert!(fixed.is_none());
            let (p, t) = pose.aim(4.0, 2.0, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
            let (wp, wt) = rig.pan_tilt(4.0, 2.0);
            assert!(
                direction(p, t).angle(&direction(wp, wt)).to_degrees() < 2.5,
                "mirror {mirror}"
            );
            // Marks walked left-right swapped are spotted and put right.
            let swapped: Vec<Sample> = rig
                .samples(0.0)
                .iter()
                .map(|s| Sample { x: 8.0 - s.x, ..*s })
                .collect();
            let (pose, marks, fixed) = solve_at(&swapped, at).unwrap();
            assert_eq!(fixed.as_deref(), Some("left and right"));
            assert!(pose.error_deg < 0.1 && (marks[0].x - 1.0).abs() < 1e-9);
        }
        // Two marks are enough.
        let rig = Rig::new(false);
        let two = &rig.samples(0.0)[..2];
        let (pose, _, _) = solve_at(two, [rig.pos.x, rig.pos.y, rig.pos.z]).unwrap();
        assert!(pose.error_deg < 0.1);
    }

    #[test]
    fn marks_on_a_raised_stage() {
        let rig = Rig::new(false);
        let samples: Vec<Sample> = [(1.0, 1.0), (7.0, 1.0), (7.0, 4.0), (1.0, 4.0)]
            .iter()
            .map(|&(x, y)| {
                let d = (rig.rot * (Vector3::new(x, y, 0.8) - rig.pos)).normalize();
                Sample {
                    x,
                    y,
                    z: 0.8,
                    pan: d.y.atan2(d.x).to_degrees(),
                    tilt: d.z.acos().to_degrees(),
                    ceiling: false,
                }
            })
            .collect();
        let pose = solve(&samples).unwrap();
        assert!((pose.pos[2] - 5.0).abs() < 0.01, "{:?}", pose.pos);
        let mut mixed = samples.clone();
        mixed[0].z = 0.0;
        assert!(solve(&mixed).is_err());
    }

    #[test]
    fn works_out_wrong_pan_and_tilt_ranges() {
        // The driver says 540/270 but the light really does 630/200: the
        // DMX value for a real angle reads as a different driver angle.
        let rig = Rig::new(false);
        let (sp, st) = (630.0 / 540.0, 200.0 / 270.0);
        let marks = [
            (1.0, 1.0),
            (7.0, 1.0),
            (7.0, 4.0),
            (1.0, 4.0),
            (4.0, 2.5),
            (2.5, 3.0),
        ];
        let samples: Vec<Sample> = marks
            .iter()
            .map(|&(x, y)| {
                let (pan, tilt) = rig.pan_tilt(x, y);
                Sample {
                    x,
                    y,
                    z: 0.0,
                    pan: pan / sp,
                    tilt: tilt / st,
                    ceiling: false,
                }
            })
            .collect();
        let pose = solve(&samples).unwrap();
        assert!(
            (pose.pan_scale - sp).abs() < 0.02 && (pose.tilt_scale - st).abs() < 0.02,
            "{pose:?}"
        );
        assert!(pose.error_deg < 0.2, "{}", pose.error_deg);
        assert!((pose.pos[2] - 5.0).abs() < 0.1, "{:?}", pose.pos);
        let (pan, tilt) = pose.aim(5.0, 3.5, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
        let (hx, hy) = pose.floor_hit(pan, tilt, 0.0).unwrap();
        assert!(
            (hx - 5.0).abs() < 0.05 && (hy - 3.5).abs() < 0.05,
            "{hx},{hy}"
        );
        // and the same marks with right ranges are left alone
        let right: Vec<Sample> = samples
            .iter()
            .map(|s| Sample {
                pan: s.pan * sp,
                tilt: s.tilt * st,
                ..*s
            })
            .collect();
        let pose = solve(&right).unwrap();
        assert_eq!((pose.pan_scale, pose.tilt_scale), (1.0, 1.0));
    }

    #[test]
    fn says_when_a_point_is_out_of_reach() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        assert!(pose.aim(4.0, 2.0, 0.0, (0.0, 0.0), 540.0, 20.0).is_none());
    }

    #[test]
    fn refuses_too_few_or_lined_up_marks() {
        let s = Rig::new(false).samples(0.0);
        assert!(solve(&s[..3]).is_err());
        let rig = Rig::new(false);
        let line: Vec<Sample> = (0..5)
            .map(|i| {
                let x = 1.0 + i as f64;
                let (pan, tilt) = rig.pan_tilt(x, 2.0);
                Sample {
                    x,
                    y: 2.0,
                    z: 0.0,
                    pan,
                    tilt,
                    ceiling: false,
                }
            })
            .collect();
        assert!(solve(&line).is_err());
    }

    #[test]
    fn a_tilt_offset_is_honoured_both_ways() {
        // Hung 2 m up pointing straight down, its tilt 0 really 38 degrees off.
        let pose = Pose {
            rot: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
            pos: [1.0, 1.0, 2.0],
            error_deg: 0.0,
            pan_scale: 1.0,
            tilt_scale: 1.0,
            tilt_offset: 38.0,
        };
        for (x, y) in [(1.0, 1.0), (0.2, 0.4), (1.8, 0.0), (0.5, 1.9)] {
            let (p, t) = pose.aim(x, y, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
            let (hx, hy) = pose.floor_hit(p, t, 0.0).unwrap();
            assert!(
                (hx - x).abs() < 1e-6 && (hy - y).abs() < 1e-6,
                "{x},{y} -> {hx},{hy}"
            );
        }
        // Straight down needs the driver at -38.
        let (_, t) = pose.aim(1.0, 1.0, 0.0, (0.0, -30.0), 540.0, 270.0).unwrap();
        assert!((t + 38.0).abs() < 1e-6, "{t}");
    }

    #[test]
    fn out_of_reach_leans_as_far_as_it_can() {
        let pose = Pose {
            rot: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
            pos: [1.0, 1.0, 2.0],
            error_deg: 0.0,
            pan_scale: 1.0,
            tilt_scale: 1.0,
            tilt_offset: 0.0,
        };
        // Only 20 degrees of tilt each way: a point far off is out of reach...
        assert!(pose.aim(4.0, 1.0, 0.0, (0.0, 0.0), 540.0, 40.0).is_none());
        // ...but it still leans that way, to just short of its limit.
        let (_, t) = pose.aim_closest(4.0, 1.0, 0.0, (0.0, 0.0), 540.0, 40.0);
        assert!((t.abs() - safe(40.0)).abs() < 1e-9, "{t}");
        let (hx, _) = pose
            .floor_hit(
                pose.aim_closest(4.0, 1.0, 0.0, (0.0, 0.0), 540.0, 40.0).0,
                t,
                0.0,
            )
            .unwrap();
        assert!(hx > 1.5, "{hx}");
    }

    #[test]
    fn going_to_the_audience_and_back_stays_off_the_end_stops() {
        // Three real heads. Always going the nearest way took the second to
        // -298 of its 270, on the first walk out from the stage.
        let heads = [
            (
                [
                    [0.9943, 0.1036, -0.0239],
                    [0.069, -0.7994, -0.5968],
                    [-0.081, 0.5918, -0.802],
                ],
                [0.558, 0.861, 2.0],
                [0.862, 0.839],
                (-81.5, -46.1),
            ),
            (
                [
                    [0.925, 0.3163, 0.2107],
                    [0.3712, -0.6328, -0.6796],
                    [-0.0817, 0.7068, -0.7027],
                ],
                [0.912, 0.861, 2.0],
                [0.762, 0.862],
                (-53.9, -57.5),
            ),
            (
                [
                    [0.6158, -0.524, -0.5884],
                    [-0.7872, -0.3782, -0.4871],
                    [0.0327, 0.7631, -0.6454],
                ],
                [1.301, 0.853, 2.0],
                [0.733, 0.883],
                (105.3, 68.2),
            ),
        ];
        for (rot, pos, [pan_scale, tilt_scale], start) in heads {
            let pose = Pose {
                rot,
                pos,
                error_deg: 0.0,
                pan_scale,
                tilt_scale,
                tilt_offset: 0.0,
            };
            let (mut at, mut swings) = (start, 0);
            for i in 0..4000 {
                // To and fro, never quite the same way.
                let t = i as f64 / 100.0;
                let y = 1.15 - 0.75 * t.cos();
                let x = 1.0 + 0.7 * (t * 0.37).sin();
                let z = if y > 0.8 { 1.6 } else { 0.0 };
                let to = pose.aim_closest(x, y, z, at, 540.0, 270.0);
                assert!(to.0.abs() < 250.0 && to.1.abs() < 130.0, "{to:?}");
                let there = pose.beam(to.0, to.1);
                let want = (Vector3::new(x, y, z) - Vector3::from(pos)).normalize();
                assert!(there.angle(&want).to_degrees() < 0.01);
                // The height jumps at the edge of the stage; round it doesn't.
                if (to.0 - at.0).abs() > 150.0 {
                    swings += 1;
                }
                at = to;
            }
            assert!(swings <= 8, "{swings}");
        }
    }
}
