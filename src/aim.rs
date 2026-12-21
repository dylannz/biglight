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
//! other way just shows up as a mirrored R - but the pan and tilt *ranges* in
//! the driver must be right.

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
}

/// The beam direction, in the light's own frame, for a pan and tilt.
pub fn direction(pan_deg: f64, tilt_deg: f64) -> Vector3<f64> {
    let (p, t) = (pan_deg.to_radians(), tilt_deg.to_radians());
    Vector3::new(t.sin() * p.cos(), t.sin() * p.sin(), t.cos())
}

pub fn solve(samples: &[Sample]) -> Result<Pose, String> {
    if samples.len() < 4 {
        return Err(format!("Need at least 4 marks, have {}", samples.len()));
    }
    let z0 = samples[0].z;
    if samples.iter().any(|s| (s.z - z0).abs() > 0.05) {
        return Err("Use marks that are all on the same floor (all on the stage, or all in the audience)".into());
    }

    // Centre and scale the floor points so the maths is well conditioned.
    let n = samples.len() as f64;
    let (cx, cy) = (
        samples.iter().map(|s| s.x).sum::<f64>() / n,
        samples.iter().map(|s| s.y).sum::<f64>() / n,
    );
    let spread = samples.iter().map(|s| ((s.x - cx).powi(2) + (s.y - cy).powi(2)).sqrt()).sum::<f64>() / n;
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
            [0.0, 0.0, 0.0, -d.z * p.x, -d.z * p.y, -d.z * p.z, d.y * p.x, d.y * p.y, d.y * p.z],
            [d.z * p.x, d.z * p.y, d.z * p.z, 0.0, 0.0, 0.0, -d.x * p.x, -d.x * p.y, -d.x * p.z],
            [-d.y * p.x, -d.y * p.y, -d.y * p.z, d.x * p.x, d.x * p.y, d.x * p.z, 0.0, 0.0, 0.0],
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

    let (h1, h2, h3) = (hm.column(0).into_owned(), hm.column(1).into_owned(), hm.column(2).into_owned());
    let scale = 2.0 / (h1.norm() + h2.norm());
    let (r1, r2, t) = (h1 * scale, h2 * scale, h3 * scale);

    // The third column is r1 × r2 or its mirror image; the right one puts
    // the light above the floor.
    let mut best: Option<(Matrix3<f64>, Vector3<f64>)> = None;
    for sign in [1.0, -1.0] {
        let raw = Matrix3::from_columns(&[r1, r2, r1.cross(&r2) * sign]);
        let svd = raw.svd(true, true);
        let rot = svd.u.unwrap() * svd.v_t.unwrap();
        let pos = -(rot.transpose() * t);
        if pos.z > 0.0 && best.is_none() {
            best = Some((rot, pos));
        }
    }
    let Some((rot, pos)) = best else {
        return Err("Could not make sense of those positions - check each mark was hit".into());
    };

    let mut pose = Pose { rot: to_rows(&rot), pos: [pos.x, pos.y, pos.z + z0], error_deg: 0.0 };
    pose.error_deg = samples
        .iter()
        .map(|s| {
            let want = pose.local(Vector3::new(s.x, s.y, z0));
            let got = direction(s.pan, s.tilt);
            want.angle(&got).to_degrees()
        })
        .fold(0.0, f64::max);
    Ok(pose)
}

fn to_rows(m: &Matrix3<f64>) -> [[f64; 3]; 3] {
    [[m[(0, 0)], m[(0, 1)], m[(0, 2)]], [m[(1, 0)], m[(1, 1)], m[(1, 2)]], [m[(2, 0)], m[(2, 1)], m[(2, 2)]]]
}

impl Pose {
    fn rot(&self) -> Matrix3<f64> {
        let r = &self.rot;
        Matrix3::new(r[0][0], r[0][1], r[0][2], r[1][0], r[1][1], r[1][2], r[2][0], r[2][1], r[2][2])
    }

    /// Unit direction to a stage point, in the light's frame.
    fn local(&self, point: Vector3<f64>) -> Vector3<f64> {
        (self.rot() * (point - Vector3::from(self.pos))).normalize()
    }

    /// Pan and tilt that put the beam through `(x, y, z)`. A moving head can
    /// usually reach a point two ways (and pan wraps); pick the one nearest
    /// `near` so it doesn't swing round the long way. `None` if the point is
    /// outside what the light's pan and tilt can reach.
    pub fn aim(&self, x: f64, y: f64, z: f64, near: (f64, f64), pan_range: f64, tilt_range: f64) -> Option<(f64, f64)> {
        let d = self.local(Vector3::new(x, y, z));
        let tilt = d.z.clamp(-1.0, 1.0).acos().to_degrees();
        let pan = d.y.atan2(d.x).to_degrees();
        let (half_pan, half_tilt) = (pan_range / 2.0 + 1e-6, tilt_range / 2.0 + 1e-6);
        let mut best = (f64::INFINITY, (0.0, 0.0), false);
        for k in -2..=2 {
            for (p, t) in [(pan + 360.0 * k as f64, tilt), (pan + 180.0 + 360.0 * k as f64, -tilt)] {
                let outside = (p.abs() - half_pan).max(0.0) + (t.abs() - half_tilt).max(0.0);
                let cost = outside * 1e6 + (p - near.0).powi(2) + (t - near.1).powi(2);
                if cost < best.0 {
                    best = (cost, (p, t), outside == 0.0);
                }
            }
        }
        best.2.then_some(best.1)
    }

    /// Where the beam crosses height `z` at this pan and tilt, if it does.
    pub fn floor_hit(&self, pan: f64, tilt: f64, z: f64) -> Option<(f64, f64)> {
        let world = self.rot().transpose() * direction(pan, tilt);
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
            Rig { rot: world_from_light.inverse().into_inner(), pos: Vector3::new(3.0, -1.0, 5.0), mirror }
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
                    Sample { x, y, z: 0.0, pan: pan + wobble, tilt: tilt - wobble }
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
                assert!((hx - x).abs() < 0.01 && (hy - y).abs() < 0.01, "mirror {mirror}: {x},{y} -> {hx},{hy}");
            }
        }
    }

    #[test]
    fn a_bit_of_slop_in_the_marks_still_works_and_is_reported() {
        let pose = solve(&Rig::new(false).samples(0.4)).unwrap();
        assert!(pose.error_deg > 0.05 && pose.error_deg < 2.0, "{}", pose.error_deg);
        let (pan, tilt) = pose.aim(4.0, 2.5, 0.0, (0.0, 0.0), 540.0, 270.0).unwrap();
        let (hx, hy) = pose.floor_hit(pan, tilt, 0.0).unwrap();
        assert!((hx - 4.0).abs() < 0.15 && (hy - 2.5).abs() < 0.15);
    }

    #[test]
    fn aims_higher_than_the_floor() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        let (pan, tilt) = pose.aim(4.0, 2.0, 1.5, (0.0, 0.0), 540.0, 270.0).unwrap();
        let d = direction(pan, tilt);
        let want = (Rig::new(false).rot * (Vector3::new(4.0, 2.0, 1.5) - Vector3::new(3.0, -1.0, 5.0))).normalize();
        assert!(d.angle(&want).to_degrees() < 0.05);
    }

    #[test]
    fn prefers_the_nearest_way_round() {
        let pose = solve(&Rig::new(false).samples(0.0)).unwrap();
        let a = pose.aim(4.0, 2.0, 0.0, (200.0, 0.0), 540.0, 270.0).unwrap();
        let b = pose.aim(4.0, 2.0, 0.0, (-200.0, 0.0), 540.0, 270.0).unwrap();
        assert!(a.0 > b.0, "{a:?} {b:?}");
        assert!((a.0 - 200.0).abs() <= 180.0 && (b.0 + 200.0).abs() <= 180.0);
    }

    #[test]
    fn marks_on_a_raised_stage() {
        let rig = Rig::new(false);
        let samples: Vec<Sample> = [(1.0, 1.0), (7.0, 1.0), (7.0, 4.0), (1.0, 4.0)]
            .iter()
            .map(|&(x, y)| {
                let d = (rig.rot * (Vector3::new(x, y, 0.8) - rig.pos)).normalize();
                Sample { x, y, z: 0.8, pan: d.y.atan2(d.x).to_degrees(), tilt: d.z.acos().to_degrees() }
            })
            .collect();
        let pose = solve(&samples).unwrap();
        assert!((pose.pos[2] - 5.0).abs() < 0.01, "{:?}", pose.pos);
        let mut mixed = samples.clone();
        mixed[0].z = 0.0;
        assert!(solve(&mixed).is_err());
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
                Sample { x, y: 2.0, z: 0.0, pan, tilt }
            })
            .collect();
        assert!(solve(&line).is_err());
    }
}
