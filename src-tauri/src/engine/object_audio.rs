//! Object audio: place a sound on a 2-D plan of the speakers and let Cued work
//! out each speaker's level (QLab 5 "object audio" style).
//!
//! Panning is distance-based amplitude panning (DBAP, Lossius et al. 2009):
//! every speaker gets a gain falling off with its distance from the object
//! (6 dB per doubling), normalised so total power stays constant wherever
//! the object is. Unlike pairwise panning it works for any speaker layout,
//! including irregular theatre rigs. The result is the cue's level matrix,
//! so it goes through the same, already-tested routing path as hand-set
//! crosspoints and can be moved live while the cue plays.
//!
//! Plan coordinates: x −1 (stage left) … 1 (stage right), y −1 (back of the
//! house) … 1 (front / stage).

use serde::{Deserialize, Serialize};

/// Where a cue's sound sits on the plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioObject {
    /// −1 … 1, stage left → right.
    pub x: f32,
    /// −1 … 1, house → stage.
    pub y: f32,
    /// 0 = pin-point (nearest speakers dominate) … 1 = spread over all.
    #[serde(default = "default_spread")]
    pub spread: f32,
    /// Stereo sources: distance between the left and right channels on the
    /// plan, 0 … 2.
    #[serde(default = "default_width")]
    pub width: f32,
}

fn default_spread() -> f32 {
    0.2
}
fn default_width() -> f32 {
    0.5
}

/// Rolloff of 6 dB per doubling of distance: a = R / (20·log10 2).
const ROLLOFF_A: f32 = 6.0 / 6.020_6;
/// Gains below this are written as silence (dB).
const FLOOR_DB: f64 = -120.0;

/// Default speaker positions for a patch with `n` channels when none were
/// placed: mono centre, stereo L/R across the stage, otherwise a ring
/// starting front-left and going clockwise (quad, 5.0, 8-ring…).
pub fn default_layout(n: usize) -> Vec<[f32; 2]> {
    match n {
        0 => vec![],
        1 => vec![[0.0, 1.0]],
        2 => vec![[-1.0, 1.0], [1.0, 1.0]],
        _ => (0..n)
            .map(|i| {
                // Start at 135° (front-left), step clockwise.
                let a = std::f32::consts::PI * 0.75 - i as f32 * std::f32::consts::TAU / n as f32;
                [a.cos(), a.sin()]
            })
            .collect(),
    }
}

/// DBAP gains (linear, power-normalised) for one point.
pub fn dbap(x: f32, y: f32, spread: f32, speakers: &[[f32; 2]]) -> Vec<f32> {
    if speakers.is_empty() {
        return vec![];
    }
    // Spatial blur: keeps gains finite on top of a speaker and widens the
    // image as `spread` grows.
    let blur = 0.02 + spread.clamp(0.0, 1.0) * 1.2;
    let raw: Vec<f32> = speakers
        .iter()
        .map(|s| {
            let d2 = (x - s[0]).powi(2) + (y - s[1]).powi(2) + blur * blur;
            1.0 / d2.sqrt().powf(ROLLOFF_A)
        })
        .collect();
    let k = 1.0 / raw.iter().map(|g| g * g).sum::<f32>().sqrt();
    raw.into_iter().map(|g| g * k).collect()
}

/// The cue's level matrix (rows = source channels, columns = the patch's
/// channels, values in dB) for `object` on `speakers`.
pub fn object_matrix(
    object: &AudioObject,
    source_channels: usize,
    speakers: &[[f32; 2]],
) -> Vec<Vec<f64>> {
    let n = source_channels.max(1);
    (0..n)
        .map(|c| {
            // Spread multichannel sources evenly across `width`.
            let offset = if n == 1 {
                0.0
            } else {
                (c as f32 / (n - 1) as f32 - 0.5) * object.width.clamp(0.0, 2.0)
            };
            let x = (object.x + offset).clamp(-1.5, 1.5);
            // Each source channel keeps its own power; summing two
            // uncorrelated channels into one speaker adds power, as in a mix.
            dbap(x, object.y, object.spread, speakers)
                .into_iter()
                .map(|g| {
                    if g <= 0.0 {
                        FLOOR_DB
                    } else {
                        (20.0 * f64::from(g).log10()).max(FLOOR_DB)
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power(g: &[f32]) -> f32 {
        g.iter().map(|v| v * v).sum()
    }

    #[test]
    fn power_is_constant_everywhere() {
        let quad = default_layout(4);
        for &(x, y) in &[(0.0, 0.0), (0.9, 0.9), (-1.0, 0.2), (0.3, -0.7)] {
            assert!((power(&dbap(x, y, 0.2, &quad)) - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn nearest_speaker_is_loudest_and_centre_is_even() {
        let quad = default_layout(4);
        let near_first = dbap(quad[0][0], quad[0][1], 0.0, &quad);
        let loudest = near_first.iter().cloned().fold(0.0, f32::max);
        assert_eq!(near_first[0], loudest);
        assert!(
            near_first[0] > 0.9,
            "on top of a speaker it dominates: {near_first:?}"
        );
        let centre = dbap(0.0, 0.0, 0.2, &quad);
        assert!(
            centre.iter().all(|g| (g - centre[0]).abs() < 1e-4),
            "{centre:?}"
        );
    }

    #[test]
    fn spread_widens_the_image() {
        let quad = default_layout(4);
        let tight = dbap(quad[0][0], quad[0][1], 0.0, &quad);
        let wide = dbap(quad[0][0], quad[0][1], 1.0, &quad);
        assert!(
            wide[2] > tight[2] * 3.0,
            "far speaker gets more with spread"
        );
    }

    #[test]
    fn stereo_source_panned_hard_left_favours_the_left_speaker() {
        let lr = default_layout(2);
        let m = object_matrix(
            &AudioObject {
                x: -1.0,
                y: 1.0,
                spread: 0.0,
                width: 0.0,
            },
            2,
            &lr,
        );
        assert_eq!(m.len(), 2);
        for row in &m {
            assert!(row[0] > -0.5 && row[1] < -12.0, "{row:?}");
        }
    }

    #[test]
    fn layouts() {
        assert_eq!(default_layout(2), vec![[-1.0, 1.0], [1.0, 1.0]]);
        let ring = default_layout(4);
        assert!(
            ring[0][0] < 0.0 && ring[0][1] > 0.0,
            "first speaker is front-left"
        );
        assert!(ring
            .iter()
            .all(|p| ((p[0].powi(2) + p[1].powi(2)).sqrt() - 1.0).abs() < 1e-5));
    }
}
