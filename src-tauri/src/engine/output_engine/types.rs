//! Data types shared across the output_engine module.

use std::ffi::c_void;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Type aliases
// ---------------------------------------------------------------------------

/// Unique identifier for one playing output instance (video or image).
pub type VoiceId = Uuid;
/// Identifier of one video output (one native window).
pub type OutputId = Uuid;
/// The main output — the one every visual cue without an explicit output uses,
/// configured by Preferences → Display.  It always exists.
pub const MAIN_OUTPUT: OutputId = Uuid::nil();

// ---------------------------------------------------------------------------
// Thread-safety wrapper for the raw mpv context pointer
// ---------------------------------------------------------------------------

pub(crate) struct MpvCtx(pub *mut c_void);
unsafe impl Send for MpvCtx {}
unsafe impl Sync for MpvCtx {}

// ---------------------------------------------------------------------------
// Screen info
// ---------------------------------------------------------------------------

/// Information about a connected monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenInfo {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub is_primary: bool,
}

// ---------------------------------------------------------------------------
// Visual geometry
// ---------------------------------------------------------------------------

/// How the source frame is mapped onto the output surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Letterbox: keep aspect ratio, whole frame visible (mpv default).
    #[default]
    Fit,
    /// Cover the surface, cropping the overflow (`keepaspect` + `panscan=1`).
    Fill,
    /// Ignore aspect ratio and fill the surface exactly (`keepaspect=no`).
    Stretch,
}

fn geometry_default_scale() -> f64 {
    1.0
}

/// One configured video output: a native window on a screen, with its own
/// projector-alignment transform.  The workspace stores the **extra** outputs
/// (`Workspace::video_outputs`); the main output is described by
/// `DisplayPreferences` and is addressed as [`MAIN_OUTPUT`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputConfig {
    pub id: OutputId,
    /// Operator-facing name ("Façade", "Retour"…).
    pub name: String,
    /// Monitor index (0 = primary).  `None` = a floating window.
    #[serde(default)]
    pub screen: Option<u32>,
    /// Projector alignment of this output only.
    #[serde(default)]
    pub transform: OutputTransform,
}

impl OutputConfig {
    /// A fresh output with a new id, floating, no alignment.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            screen: None,
            transform: OutputTransform::default(),
        }
    }
}

/// Per-cue visual geometry for Video and Image cues, applied to the output
/// surface via mpv properties (`video-zoom`, `video-pan-x/y`, `video-rotate`,
/// `keepaspect`, `panscan`, `video-crop`) on every load — and live when the
/// cue currently on screen is edited in the inspector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VideoGeometry {
    #[serde(default)]
    pub fit_mode: FitMode,
    /// Horizontal offset as a fraction of the scaled video width (−1 .. 1).
    #[serde(default)]
    pub pan_x: f64,
    /// Vertical offset as a fraction of the scaled video height (−1 .. 1).
    #[serde(default)]
    pub pan_y: f64,
    /// Linear scale factor (1.0 = 100 %).  mpv `video-zoom` is `log2(scale)`.
    #[serde(default = "geometry_default_scale")]
    pub scale: f64,
    /// Clockwise rotation in degrees (0–359).
    #[serde(default)]
    pub rotation: u32,
    /// Crop per edge as a fraction of the source size (0 .. 0.45 each).
    /// Converted to mpv's pixel-based `video-crop` once the source dimensions
    /// are known (the crop applies to the source rect, before rotation).
    #[serde(default)]
    pub crop_left: f64,
    #[serde(default)]
    pub crop_right: f64,
    #[serde(default)]
    pub crop_top: f64,
    #[serde(default)]
    pub crop_bottom: f64,
}

/// QLab's `translation {x} {y}` (output pixels from the centre, y up) as
/// Cued's `pan_x` / `pan_y` (fractions of the drawn picture, y down), given
/// the picture's drawn size in pixels.  Clamped to ±1, Cued's pan range.
pub fn pan_from_translation(x_px: f64, y_px: f64, drawn_w: f64, drawn_h: f64) -> (f64, f64) {
    let f = |v: f64, size: f64| {
        if size > 0.0 && v.is_finite() {
            (v / size).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    (f(x_px, drawn_w), f(-y_px, drawn_h))
}

impl Default for VideoGeometry {
    fn default() -> Self {
        Self {
            fit_mode: FitMode::Fit,
            pan_x: 0.0,
            pan_y: 0.0,
            scale: 1.0,
            rotation: 0,
            crop_left: 0.0,
            crop_right: 0.0,
            crop_top: 0.0,
            crop_bottom: 0.0,
        }
    }
}

impl VideoGeometry {
    /// `true` when every field is at its neutral value (engine defaults).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `true` when at least one crop edge is set.
    pub fn has_crop(&self) -> bool {
        self.crop_left > 0.0
            || self.crop_right > 0.0
            || self.crop_top > 0.0
            || self.crop_bottom > 0.0
    }

    /// mpv `video-zoom` value (log2 of the linear scale factor).
    pub fn mpv_video_zoom(&self) -> f64 {
        self.scale.max(0.01).log2()
    }

    /// mpv `keepaspect` / `panscan` property values for the fit mode.
    pub fn fit_props(&self) -> (&'static str, &'static str) {
        match self.fit_mode {
            FitMode::Fit => ("yes", "0"),
            FitMode::Fill => ("yes", "1"),
            FitMode::Stretch => ("no", "0"),
        }
    }

    /// Pixel rect `(w, h, x, y)` for mpv `video-crop`, computed against the
    /// actual source dimensions.  `None` = no crop configured.
    ///
    /// Edges are clamped to 0.45 each so the remaining rect is never empty.
    pub fn crop_rect_px(&self, src_w: u32, src_h: u32) -> Option<(u32, u32, u32, u32)> {
        if !self.has_crop() || src_w == 0 || src_h == 0 {
            return None;
        }
        let clamp = |v: f64| v.clamp(0.0, 0.45);
        let (l, r) = (clamp(self.crop_left), clamp(self.crop_right));
        let (t, b) = (clamp(self.crop_top), clamp(self.crop_bottom));
        let x = (src_w as f64 * l).round() as u32;
        let y = (src_h as f64 * t).round() as u32;
        let w = ((src_w as f64 * (1.0 - l - r)).round() as u32)
            .max(2)
            .min(src_w - x);
        let h = ((src_h as f64 * (1.0 - t - b)).round() as u32)
            .max(2)
            .min(src_h - y);
        Some((w, h, x, y))
    }
}

// ---------------------------------------------------------------------------
// LayerStyle — compositing properties of one visual cue
// ---------------------------------------------------------------------------

fn layer_default_opacity() -> f64 {
    1.0
}

/// How a visual cue sits in the layer compositor (QLab model): its stacking
/// order, base opacity and blend mode.  Fade in/out and Fade Cues animate a
/// separate runtime multiplier on top of `opacity`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LayerStyle {
    /// Stacking order, 1–1000 (higher = closer to the viewer).
    /// `None` = automatic: newest content stacks on top.
    #[serde(default)]
    pub layer: Option<u32>,
    /// Base opacity of the cue, 0.0–1.0 (default 1.0).
    #[serde(default = "layer_default_opacity")]
    pub opacity: f64,
    /// How the cue's pixels combine with the layers below.
    #[serde(default)]
    pub blend_mode: super::blend::BlendMode,
    /// Colour adjustments applied to the layer before it is blended.
    #[serde(default, skip_serializing_if = "ColorAdjust::is_identity")]
    pub color: ColorAdjust,
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            layer: None,
            opacity: 1.0,
            blend_mode: super::blend::BlendMode::Normal,
            color: ColorAdjust::default(),
        }
    }
}

/// Per-layer video effects, applied in the compositor's GPU pass:
/// pixelate and blur, then hue rotation, saturation, contrast, brightness,
/// gamma, sepia, posterize and invert, a vignette, and a chroma or luma key
/// that cuts the layer's alpha.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorAdjust {
    /// Added to every channel, −1.0 … 1.0 (0 = unchanged).
    #[serde(default)]
    pub brightness: f64,
    /// Around mid-grey, 0.0 … 2.0 (1 = unchanged).
    #[serde(default = "one")]
    pub contrast: f64,
    /// 0.0 (greyscale) … 2.0 (1 = unchanged).
    #[serde(default = "one")]
    pub saturation: f64,
    /// Hue rotation in degrees, −180 … 180 (0 = unchanged).
    #[serde(default)]
    pub hue: f64,
    /// Gamma, 0.2 … 5.0 (1 = unchanged; above 1 brightens the mid-tones).
    #[serde(default = "one")]
    pub gamma: f64,
    /// Negative image.
    #[serde(default)]
    pub invert: bool,
    /// Blur radius in output pixels, 0 … 64 (0 = sharp).
    #[serde(default)]
    pub blur: f64,
    /// Keying: make part of the picture transparent.
    #[serde(default)]
    pub key: KeyMode,
    /// Chroma key colour, RGB 0–1 (default green screen).
    #[serde(default = "default_key_color")]
    pub key_color: [f64; 3],
    /// How close to the key a pixel must be to go transparent, 0 … 1.
    /// For a luma key: pixels darker than this go transparent.
    #[serde(default = "default_key_threshold")]
    pub key_threshold: f64,
    /// Width of the soft edge above the threshold, 0 … 1.
    #[serde(default = "default_key_softness")]
    pub key_softness: f64,
    /// Sepia tone, 0 … 1 (0 = off).
    #[serde(default)]
    pub sepia: f64,
    /// Posterize to this many levels per channel, 2 … 32 (0 = off).
    #[serde(default)]
    pub posterize: f64,
    /// Pixelate: block size in output pixels, 0 … 256 (0 = off).
    #[serde(default)]
    pub pixelate: f64,
    /// Darken towards the edges, 0 … 1 (0 = off).
    #[serde(default)]
    pub vignette: f64,
}

/// What a layer's key cuts out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    #[default]
    None,
    /// Pixels near `key_color` (green/blue screen).
    Chroma,
    /// Dark pixels (white-on-black graphics over other layers).
    Luma,
}

fn default_key_color() -> [f64; 3] {
    [0.0, 1.0, 0.0]
}
fn default_key_threshold() -> f64 {
    0.25
}
fn default_key_softness() -> f64 {
    0.1
}

fn one() -> f64 {
    1.0
}

/// Posterize levels for the shader: 0 (off) or 2 … 32.
fn posterize_levels(v: f64) -> f32 {
    if !v.is_finite() || v < 2.0 {
        0.0
    } else {
        v.round().min(32.0) as f32
    }
}

impl Default for ColorAdjust {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            hue: 0.0,
            gamma: 1.0,
            invert: false,
            blur: 0.0,
            key: KeyMode::None,
            key_color: default_key_color(),
            key_threshold: default_key_threshold(),
            key_softness: default_key_softness(),
            sepia: 0.0,
            posterize: 0.0,
            pixelate: 0.0,
            vignette: 0.0,
        }
    }
}

impl ColorAdjust {
    /// `true` when it changes nothing.  The key settings only count while a
    /// key is on.
    pub fn is_identity(&self) -> bool {
        let d = Self::default();
        let key_off = self.key == KeyMode::None;
        Self {
            key_color: if key_off { d.key_color } else { self.key_color },
            key_threshold: if key_off {
                d.key_threshold
            } else {
                self.key_threshold
            },
            key_softness: if key_off {
                d.key_softness
            } else {
                self.key_softness
            },
            ..*self
        } == d
    }

    /// Clamped values for the shader's `u_color[5]`:
    /// `[brightness, contrast, saturation, hue (radians)]`,
    /// `[gamma, invert 0/1, blur px, key mode 0/1/2]`,
    /// `[key r, g, b, threshold]`, `[softness, pixelate px, posterize levels, vignette]`,
    /// `[sepia, 0, 0, 0]`.
    pub fn shader_params(&self) -> [f32; 20] {
        let f = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d } as f32;
        let key = match self.key {
            KeyMode::None => 0.0,
            KeyMode::Chroma => 1.0,
            KeyMode::Luma => 2.0,
        };
        let [r, g, b] = self.key_color.map(|c| f(c, 0.0, 1.0, 0.0));
        [
            f(self.brightness, -1.0, 1.0, 0.0),
            f(self.contrast, 0.0, 2.0, 1.0),
            f(self.saturation, 0.0, 2.0, 1.0),
            f(self.hue, -180.0, 180.0, 0.0).to_radians(),
            f(self.gamma, 0.2, 5.0, 1.0),
            if self.invert { 1.0 } else { 0.0 },
            f(self.blur, 0.0, 64.0, 0.0),
            key,
            r,
            g,
            b,
            f(self.key_threshold, 0.0, 1.0, 0.25),
            f(self.key_softness, 0.0, 1.0, 0.1),
            f(self.pixelate, 0.0, 256.0, 0.0),
            posterize_levels(self.posterize),
            f(self.vignette, 0.0, 1.0, 0.0),
            f(self.sepia, 0.0, 1.0, 0.0),
            0.0,
            0.0,
            0.0,
        ]
    }

    /// CPU reference of the shader maths (straight RGB, 0–1), for tests and
    /// thumbnails.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let p = self.shader_params();
        let [b, c, s, h] = [p[0], p[1], p[2], p[3]];
        let (gamma, invert) = (p[4], p[5] > 0.5);
        let k = 1.0f32 / 3.0f32.sqrt();
        let (sn, cs) = h.sin_cos();
        let dot = k * (rgb[0] + rgb[1] + rgb[2]);
        let cross = [
            k * (rgb[2] - rgb[1]),
            k * (rgb[0] - rgb[2]),
            k * (rgb[1] - rgb[0]),
        ];
        let mut v = [0.0f32; 3];
        for i in 0..3 {
            v[i] = rgb[i] * cs + cross[i] * sn + k * dot * (1.0 - cs);
        }
        let luma = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
        for x in &mut v {
            *x = luma + (*x - luma) * s;
            *x = (*x - 0.5) * c + 0.5 + b;
            *x = x.clamp(0.0, 1.0).powf(1.0 / gamma);
        }
        let sepia = p[16];
        if sepia > 0.0 {
            let t = [
                0.393 * v[0] + 0.769 * v[1] + 0.189 * v[2],
                0.349 * v[0] + 0.686 * v[1] + 0.168 * v[2],
                0.272 * v[0] + 0.534 * v[1] + 0.131 * v[2],
            ];
            for i in 0..3 {
                v[i] = (v[i] + (t[i].min(1.0) - v[i]) * sepia).clamp(0.0, 1.0);
            }
        }
        let levels = p[14];
        for x in &mut v {
            if levels >= 2.0 {
                *x = ((*x * levels).floor() / (levels - 1.0)).clamp(0.0, 1.0);
            }
            if invert {
                *x = 1.0 - *x;
            }
        }
        v
    }

    /// The effects `t` (0–1) of the way from `self` to `to`, for a Fade cue.
    /// Every amount moves smoothly; the switches (invert, key on/off) take
    /// the target's setting from the start, so a key fades in by its
    /// threshold rather than popping on at the end.
    pub fn lerp(&self, to: &ColorAdjust, t: f64) -> ColorAdjust {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let m = |a: f64, b: f64| a + (b - a) * t;
        // A key that is switched on fades from "nothing keyed" (threshold 0).
        let (from_thr, from_soft) = if self.key == KeyMode::None && to.key != KeyMode::None {
            (0.0, to.key_softness)
        } else {
            (self.key_threshold, self.key_softness)
        };
        let from_color = if self.key == to.key {
            self.key_color
        } else {
            to.key_color
        };
        // Posterize "off" is 0; fading into it starts from the finest steps.
        let post_from = if self.posterize < 2.0 && to.posterize >= 2.0 {
            32.0
        } else {
            self.posterize
        };
        let post_to = if to.posterize < 2.0 && self.posterize >= 2.0 {
            32.0
        } else {
            to.posterize
        };
        let post = m(post_from, post_to);
        ColorAdjust {
            brightness: m(self.brightness, to.brightness),
            contrast: m(self.contrast, to.contrast),
            saturation: m(self.saturation, to.saturation),
            hue: m(self.hue, to.hue),
            gamma: m(self.gamma, to.gamma),
            invert: to.invert,
            blur: m(self.blur, to.blur),
            key: to.key,
            key_color: [0, 1, 2].map(|i| m(from_color[i], to.key_color[i])),
            key_threshold: m(from_thr, to.key_threshold),
            key_softness: m(from_soft, to.key_softness),
            sepia: m(self.sepia, to.sepia),
            posterize: if t >= 1.0 { to.posterize } else { post },
            pixelate: m(self.pixelate, to.pixelate),
            vignette: m(self.vignette, to.vignette),
        }
    }

    /// CPU reference of the vignette: the brightness multiplier at `(u, v)`
    /// (0–1 across the picture).
    pub fn vignette_gain(&self, u: f32, v: f32) -> f32 {
        let amount = self.shader_params()[15];
        let d = (((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() / std::f32::consts::FRAC_1_SQRT_2)
            .min(1.0);
        let t = ((d - 0.35) / 0.65).clamp(0.0, 1.0);
        1.0 - amount * t * t * (3.0 - 2.0 * t)
    }

    /// CPU reference of the key: the alpha multiplier (0 = cut out) for a
    /// pixel of the *original* picture.
    pub fn key_alpha(&self, rgb: [f32; 3]) -> f32 {
        let p = self.shader_params();
        let (thr, soft) = (p[11], p[12].max(1e-4));
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let smooth = |x: f32| {
            let t = ((x - thr) / soft).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        match self.key {
            KeyMode::None => 1.0,
            KeyMode::Luma => smooth(luma(rgb)),
            KeyMode::Chroma => {
                // Distance in the colour (Cb/Cr) plane, so shadows on the
                // screen key as well as the lit parts.
                let chroma = |c: [f32; 3]| {
                    let y = luma(c);
                    [(c[2] - y) * 0.5389, (c[0] - y) * 0.6350]
                };
                // How far the pixel's colour is from the key's hue (sideways)
                // and how much less of that colour it has (grey and white
                // have none, so they stay), both relative to the key.
                let (a, k) = (chroma(rgb), chroma([p[8], p[9], p[10]]));
                let kl = (k[0] * k[0] + k[1] * k[1]).sqrt().max(1e-4);
                let kn = [k[0] / kl, k[1] / kl];
                let along_raw = a[0] * kn[0] + a[1] * kn[1];
                let perp = ((a[0] - kn[0] * along_raw).powi(2)
                    + (a[1] - kn[1] * along_raw).powi(2))
                .sqrt()
                    / kl;
                let along = along_raw / kl;
                smooth(perp.max((1.0 - along).max(0.0) * 0.4))
            }
        }
    }
}

#[cfg(test)]
mod edge_blend_tests {
    use super::*;

    #[test]
    fn qlab_translation_becomes_a_fraction_of_the_drawn_picture() {
        // A 1920×1080 picture: 480 px right, 270 px up.
        assert_eq!(
            pan_from_translation(480.0, 270.0, 1920.0, 1080.0),
            (0.25, -0.25)
        );
        assert_eq!(pan_from_translation(0.0, 0.0, 1920.0, 1080.0), (0.0, 0.0));
        assert_eq!(
            pan_from_translation(5000.0, -5000.0, 1920.0, 1080.0),
            (1.0, 1.0)
        );
        assert_eq!(pan_from_translation(10.0, 10.0, 0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn no_blend_is_identity_and_full_brightness() {
        let t = OutputTransform::default();
        assert!(t.is_identity());
        assert_eq!(t.blend_factor(0.0, 0.5), 1.0);
        let g = OutputTransform {
            blend_gamma: 1.5,
            ..Default::default()
        };
        assert!(g.is_identity(), "gamma alone changes nothing");
        let old: OutputTransform = serde_json::from_str(r#"{"scale":1.0}"#).unwrap();
        assert!(old.is_identity());
    }

    #[test]
    fn overlapping_edges_add_up_to_full_light() {
        // Projector A blends its right 20 %, projector B its left 20 %; the
        // same screen point is at x in A and x − 0.8 in B.
        let a = OutputTransform {
            edge_blend: [0.0, 0.2, 0.0, 0.0],
            blend_gamma: 1.0,
            ..Default::default()
        };
        let b = OutputTransform {
            edge_blend: [0.2, 0.0, 0.0, 0.0],
            blend_gamma: 1.0,
            ..Default::default()
        };
        assert!(!a.is_identity());
        for i in 0..=20 {
            let xa = 0.8 + i as f32 * 0.01;
            let sum = a.blend_factor(xa, 0.5) + b.blend_factor(xa - 0.8, 0.5);
            assert!((sum - 1.0).abs() < 1e-4, "at {xa}: {sum}");
        }
        assert_eq!(a.blend_factor(0.5, 0.5), 1.0);
        assert_eq!(a.blend_factor(1.0, 0.5), 0.0);
    }

    #[test]
    fn gamma_brightens_the_ramp_and_widths_clamp() {
        let t = OutputTransform {
            edge_blend: [0.9, 0.0, 0.0, 0.0],
            ..Default::default()
        };
        assert_eq!(t.blend_uniforms()[0], 0.5);
        let mid = t.blend_factor(0.25, 0.5);
        assert!((mid - 0.5f32.powf(1.0 / 2.2)).abs() < 1e-4, "{mid}");
    }
}

#[cfg(test)]
mod color_adjust_tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn identity_changes_nothing_and_is_not_saved() {
        let c = ColorAdjust::default();
        assert!(close(c.apply([0.2, 0.5, 0.9]), [0.2, 0.5, 0.9]));
        let json = serde_json::to_value(LayerStyle::default()).unwrap();
        assert!(json.get("color").is_none());
        let old: LayerStyle =
            serde_json::from_str(r#"{"opacity":1.0,"blend_mode":"normal"}"#).unwrap();
        assert!(old.color.is_identity());
    }

    #[test]
    fn saturation_zero_is_greyscale_and_hue_120_cycles_primaries() {
        let grey = ColorAdjust {
            saturation: 0.0,
            ..Default::default()
        }
        .apply([1.0, 0.0, 0.0]);
        assert!((grey[0] - grey[1]).abs() < 1e-4 && (grey[1] - grey[2]).abs() < 1e-4);
        let rot = ColorAdjust {
            hue: 120.0,
            ..Default::default()
        }
        .apply([1.0, 0.0, 0.0]);
        assert!(close(rot, [0.0, 1.0, 0.0]), "{rot:?}");
    }

    #[test]
    fn brightness_and_contrast_clamp_and_bad_values_fall_back() {
        assert!(close(
            ColorAdjust {
                brightness: 1.0,
                ..Default::default()
            }
            .apply([0.5; 3]),
            [1.0; 3]
        ));
        assert!(close(
            ColorAdjust {
                contrast: 0.0,
                ..Default::default()
            }
            .apply([0.1, 0.9, 0.3]),
            [0.5; 3]
        ));
        let bad = ColorAdjust {
            contrast: f64::NAN,
            brightness: 9.0,
            ..Default::default()
        };
        assert_eq!(bad.shader_params()[..2], [1.0, 1.0]);
    }

    #[test]
    fn effects_fade_smoothly_between_settings() {
        let from = ColorAdjust::default();
        let to = ColorAdjust {
            blur: 20.0,
            saturation: 0.0,
            sepia: 1.0,
            key: KeyMode::Luma,
            key_threshold: 0.4,
            ..Default::default()
        };
        assert_eq!(from.lerp(&to, 0.0).blur, 0.0);
        let half = from.lerp(&to, 0.5);
        assert_eq!((half.blur, half.saturation, half.sepia), (10.0, 0.5, 0.5));
        // The key is on from the start, keying nothing yet, then more.
        assert_eq!(half.key, KeyMode::Luma);
        assert_eq!(from.lerp(&to, 0.0).key_threshold, 0.0);
        assert!((half.key_threshold - 0.2).abs() < 1e-9);
        assert_eq!(from.lerp(&to, 1.0), to);
        // Nonsense progress is the start.
        assert_eq!(from.lerp(&to, f64::NAN).blur, 0.0);
        // Posterize fades in from fine steps and lands exactly.
        let post = ColorAdjust {
            posterize: 4.0,
            ..Default::default()
        };
        assert_eq!(from.lerp(&post, 0.0).posterize, 32.0);
        assert_eq!(from.lerp(&post, 1.0).posterize, 4.0);
        assert_eq!(post.lerp(&from, 1.0).posterize, 0.0);
    }

    #[test]
    fn sepia_posterize_vignette_pixelate() {
        // Sepia: full turns a grey into the classic warm brown, none leaves it.
        let full = ColorAdjust {
            sepia: 1.0,
            ..Default::default()
        };
        let [r, g, b] = full.apply([0.5, 0.5, 0.5]);
        assert!(r > g && g > b, "warm: {r} {g} {b}");
        assert_eq!(
            ColorAdjust::default().apply([0.3, 0.6, 0.9]),
            [0.3, 0.6, 0.9]
        );
        // Posterize: 2 levels makes every channel black or white.
        let two = ColorAdjust {
            posterize: 2.0,
            ..Default::default()
        };
        assert_eq!(two.apply([0.2, 0.7, 0.49]), [0.0, 1.0, 0.0]);
        // Below 2 levels is off; above 32 is held at 32.
        assert_eq!(
            ColorAdjust {
                posterize: 1.0,
                ..Default::default()
            }
            .shader_params()[14],
            0.0
        );
        assert_eq!(
            ColorAdjust {
                posterize: 99.0,
                ..Default::default()
            }
            .shader_params()[14],
            32.0
        );
        // Vignette: the centre stays, the corners darken by the amount.
        let vig = ColorAdjust {
            vignette: 0.8,
            ..Default::default()
        };
        assert_eq!(vig.vignette_gain(0.5, 0.5), 1.0);
        assert!((vig.vignette_gain(0.0, 0.0) - 0.2).abs() < 1e-4);
        assert_eq!(ColorAdjust::default().vignette_gain(0.0, 0.0), 1.0);
        // Pixelate is clamped and nonsense is off.
        assert_eq!(
            ColorAdjust {
                pixelate: 1e9,
                ..Default::default()
            }
            .shader_params()[13],
            256.0
        );
        assert_eq!(
            ColorAdjust {
                pixelate: f64::NAN,
                ..Default::default()
            }
            .shader_params()[13],
            0.0
        );
        // None of them is an identity, and old shows read without them.
        for c in [
            full,
            two,
            vig,
            ColorAdjust {
                pixelate: 8.0,
                ..Default::default()
            },
        ] {
            assert!(!c.is_identity());
        }
        let old: ColorAdjust = serde_json::from_value(serde_json::json!({ "blur": 2.0 })).unwrap();
        assert_eq!(
            (old.sepia, old.posterize, old.pixelate, old.vignette),
            (0.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn gamma_and_invert() {
        let g = ColorAdjust {
            gamma: 2.0,
            ..Default::default()
        }
        .apply([0.25; 3]);
        assert!(close(g, [0.5; 3]), "{g:?}");
        let i = ColorAdjust {
            invert: true,
            ..Default::default()
        }
        .apply([0.2, 0.5, 1.0]);
        assert!(close(i, [0.8, 0.5, 0.0]), "{i:?}");
    }

    #[test]
    fn chroma_key_cuts_green_and_keeps_skin_tones() {
        let k = ColorAdjust {
            key: KeyMode::Chroma,
            ..Default::default()
        };
        assert_eq!(k.key_alpha([0.0, 1.0, 0.0]), 0.0);
        assert_eq!(
            k.key_alpha([0.1, 0.6, 0.1]),
            0.0,
            "a darker green still keys"
        );
        assert_eq!(k.key_alpha([0.9, 0.6, 0.5]), 1.0);
        assert_eq!(k.key_alpha([1.0, 0.0, 1.0]), 1.0);
        assert!(!k.is_identity());
    }

    #[test]
    fn luma_key_cuts_black_and_keeps_white() {
        let k = ColorAdjust {
            key: KeyMode::Luma,
            ..Default::default()
        };
        assert_eq!(k.key_alpha([0.0; 3]), 0.0);
        assert_eq!(k.key_alpha([1.0; 3]), 1.0);
        let off = ColorAdjust::default();
        assert_eq!(off.key_alpha([0.0; 3]), 1.0);
    }

    #[test]
    fn key_settings_alone_are_identity_and_old_files_load() {
        let c = ColorAdjust {
            key_threshold: 0.9,
            ..Default::default()
        };
        assert!(c.is_identity());
        let old: ColorAdjust = serde_json::from_str(r#"{"brightness":0.1}"#).unwrap();
        assert_eq!(
            (old.gamma, old.invert, old.blur, old.key),
            (1.0, false, 0.0, KeyMode::None)
        );
        let blur = ColorAdjust {
            blur: 500.0,
            ..Default::default()
        };
        assert_eq!(blur.shader_params()[6], 64.0);
    }
}

impl LayerStyle {
    /// `true` when every field is at its default.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

// ---------------------------------------------------------------------------
// OutputTransform — global projector alignment
// ---------------------------------------------------------------------------

fn transform_default_scale() -> f64 {
    1.0
}

/// Venue-level output transform applied to **everything** on the output
/// window (all Video/Image cues and test patterns), on top of each cue's own
/// [`VideoGeometry`].  Lets the operator re-frame a projector inside its
/// screen: shift / shrink / finely rotate the whole picture, plus a full
/// four-corner pin (perspective warp) for keystone-style correction.
///
/// The whole transform (including fractional rotation and the corner pin) is
/// a dedicated warp render pass in `render.rs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputTransform {
    /// Horizontal offset as a fraction of the output width (−1 .. 1).
    #[serde(default)]
    pub pan_x: f64,
    /// Vertical offset as a fraction of the output height (−1 .. 1).
    #[serde(default)]
    pub pan_y: f64,
    /// Linear scale factor (1.0 = 100 %).
    #[serde(default = "transform_default_scale")]
    pub scale: f64,
    /// Clockwise rotation in degrees.  Fractional values are honoured on the
    /// GL path (e.g. 0.4° to square up a slightly tilted projector).
    #[serde(default)]
    pub rotation: f64,
    /// Per-corner offsets in fractions of the output size, storage order
    /// **TL, TR, BL, BR** (reading order, matching the editor UI); positive =
    /// right / down.  Applied after scale/rotation/pan.
    #[serde(default)]
    pub corners: [[f64; 2]; 4],
    /// Edge blend for overlapping projectors: width of the soft edge on the
    /// **left, right, top, bottom** of this projector's picture, as a
    /// fraction of the output (0 = hard edge, up to 0.5).
    #[serde(default)]
    pub edge_blend: [f64; 4],
    /// Gamma of the blend ramp — match the projector (about 2.2; higher
    /// darkens the overlap less).
    #[serde(default = "default_blend_gamma")]
    pub blend_gamma: f64,
    /// Mask image (PNG) stretched over this output after the warp and blend:
    /// white/opaque shows the picture, black/transparent hides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_path: Option<String>,
}

fn default_blend_gamma() -> f64 {
    2.2
}

impl Default for OutputTransform {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            corners: [[0.0; 2]; 4],
            edge_blend: [0.0; 4],
            blend_gamma: default_blend_gamma(),
            mask_path: None,
        }
    }
}

impl OutputTransform {
    /// `true` when the transform is the identity (engine defaults).  The
    /// blend gamma only matters while an edge is blended.
    pub fn is_identity(&self) -> bool {
        Self {
            blend_gamma: default_blend_gamma(),
            mask_path: self.mask_path.clone().filter(|p| !p.trim().is_empty()),
            ..self.clone()
        } == Self::default()
    }

    /// Clamped shader uniforms: `[left, right, top, bottom, gamma]`.
    pub fn blend_uniforms(&self) -> [f32; 5] {
        let w = |v: f64| if v.is_finite() { v.clamp(0.0, 0.5) } else { 0.0 } as f32;
        let g = if self.blend_gamma.is_finite() {
            self.blend_gamma.clamp(0.5, 4.0)
        } else {
            2.2
        };
        [
            w(self.edge_blend[0]),
            w(self.edge_blend[1]),
            w(self.edge_blend[2]),
            w(self.edge_blend[3]),
            g as f32,
        ]
    }

    /// CPU reference of the shader's blend: brightness multiplier at window
    /// position `(x, y)` in `[0, 1]²` (y down).  Each soft edge ramps light
    /// with an S-curve, so two overlapping projectors sum to full light, then
    /// the result is gamma-encoded for the projector.
    pub fn blend_factor(&self, x: f32, y: f32) -> f32 {
        let [l, r, t, b, g] = self.blend_uniforms();
        let ramp = |d: f32, w: f32| -> f32 {
            if w <= 0.0 {
                return 1.0;
            }
            let u = (d / w).clamp(0.0, 1.0);
            if u < 0.5 {
                0.5 * (2.0 * u).powi(2)
            } else {
                1.0 - 0.5 * (2.0 * (1.0 - u)).powi(2)
            }
        };
        let light = ramp(x, l) * ramp(1.0 - x, r) * ramp(y, t) * ramp(1.0 - y, b);
        light.powf(1.0 / g)
    }
}

/// The final mpv display properties after composing a cue's [`VideoGeometry`]
/// with the global [`OutputTransform`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EffectiveDisplayProps {
    /// mpv `video-zoom` (log2 of the combined linear scale).
    pub zoom_log2: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    /// mpv `video-rotate` (0–359).
    pub rotation: u32,
}

/// Compose a cue's geometry with an output transform into mpv properties.
/// The engine calls this with the identity transform (the global transform
/// is a warp render pass instead); the composition math is kept unit-tested.
///
/// Scales multiply (mpv `video-zoom` is log2, so the logs add), pans add
/// (both are fractions of the scaled video size), rotations add mod 360.
/// Fit mode and crop stay cue-only — the transform re-frames the *output*,
/// it does not re-crop the source.
pub(crate) fn compose_display_props(
    cue: &VideoGeometry,
    transform: &OutputTransform,
) -> EffectiveDisplayProps {
    let rotation = (cue.rotation.min(359) as f64 + transform.rotation).rem_euclid(360.0);
    EffectiveDisplayProps {
        zoom_log2: cue.mpv_video_zoom() + transform.scale.max(0.01).log2(),
        pan_x: cue.pan_x + transform.pan_x,
        pan_y: cue.pan_y + transform.pan_y,
        rotation: (rotation.round() as u32) % 360,
    }
}

// ---------------------------------------------------------------------------
// TestPattern — projector calibration sources
// ---------------------------------------------------------------------------

/// Built-in calibration patterns rendered by libavfilter (`av://lavfi:`),
/// sized to the target screen.  `CustomImage` shows an operator-supplied
/// file (e.g. a colorimetry reference chart).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "path")]
pub enum TestPattern {
    /// Alignment grid: fine cells + centre cross + frame border.
    Grid,
    /// SMPTE HD colour bars.
    SmpteBars,
    /// RGB test chart.
    RgbTest,
    /// FFmpeg `testsrc2` — fine detail, useful for focus.
    TestCard,
    /// Full white (light output / uniformity).
    White,
    /// 50 % grey.
    Gray,
    /// Full black (black-level / ambient light).
    Black,
    /// Operator-supplied image file.
    CustomImage(String),
}

impl TestPattern {
    /// The mpv URL that renders this pattern at `width`×`height`.
    pub fn mpv_url(&self, width: u32, height: u32) -> String {
        let w = width.max(2);
        let h = height.max(2);
        match self {
            Self::Grid => format!(
                "av://lavfi:color=c=black:s={w}x{h}:r=1,\
                 drawgrid=w=iw/16:h=ih/9:t=1:c=white@0.5,\
                 drawgrid=w=iw/2:h=ih/2:t=3:c=white@0.9,\
                 drawbox=x=0:y=0:w=iw:h=ih:t=6:c=white@0.9"
            ),
            Self::SmpteBars => format!("av://lavfi:smptehdbars=s={w}x{h}:r=1"),
            Self::RgbTest => format!("av://lavfi:rgbtestsrc=s={w}x{h}:r=1"),
            Self::TestCard => format!("av://lavfi:testsrc2=s={w}x{h}:r=1"),
            Self::White => format!("av://lavfi:color=c=white:s={w}x{h}:r=1"),
            Self::Gray => format!("av://lavfi:color=c=gray:s={w}x{h}:r=1"),
            Self::Black => format!("av://lavfi:color=c=black:s={w}x{h}:r=1"),
            Self::CustomImage(path) => path.replace('\\', "/"),
        }
    }

    /// `true` for the file-based pattern (loaded like an image, not lavfi).
    pub fn is_file(&self) -> bool {
        matches!(self, Self::CustomImage(_))
    }
}

// ---------------------------------------------------------------------------
// ContentRequest
// ---------------------------------------------------------------------------

/// Everything [`super::OutputEngine::show_content`] needs to display one piece
/// of content (video or image) on the output window.
pub struct ContentRequest<'a> {
    pub file_path: &'a Path,
    pub is_image: bool,
    /// Visual fade-from-black duration when the first frame is revealed.
    pub fade_in_ms: u32,
    /// Extra loop repetitions (0 = play once, `u32::MAX` = infinite).
    pub loop_count: u32,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    /// The output to show this content on.  `None` = the main output.
    pub output: Option<OutputId>,
    /// The AudioEngine voice carrying this video's audio track, if any.
    pub audio_voice_id: Option<VoiceId>,
    /// Image cues: how long the image stays before auto-completing
    /// (`None` = hold until stopped).
    pub display_duration_ms: Option<u64>,
    /// Video cues: freeze on the last frame at natural EOF instead of
    /// cutting to black (mpv `keep-open`).
    pub hold_last_frame: bool,
    /// Per-cue visual geometry (fit / pan / scale / rotate / crop).
    pub geometry: VideoGeometry,
    /// Camera / network feeds: apply low-latency demuxer options (no cache,
    /// minimal analyzeduration) instead of the file-playback defaults.
    pub live_source: bool,
    /// Compositing properties (stacking order, base opacity, blend mode).
    pub layer_style: LayerStyle,
    /// QLab-style slice segments as `(start_s, end_s, play_count)`;
    /// `u32::MAX` = vamp.  Empty = plain playback.  When present,
    /// `loop_count` is ignored (the segments own the looping via ab-loop).
    pub slices: Vec<(f64, f64, u32)>,
    /// Preload only (Load Cue): open the file and decode its first frame, but
    /// **do not put anything on screen**. The slot stays at zero opacity and
    /// paused until `start_preloaded` reveals it. Without this, "loading" a
    /// video would display its first frame — the opposite of what a Load Cue
    /// is for.
    pub preload: bool,
    /// Playback speed of a video (1.0 = normal). Images and live sources
    /// ignore it.
    pub speed: f64,
}

// ---------------------------------------------------------------------------
// OutputStatus
// ---------------------------------------------------------------------------

/// Status events produced by the mpv event thread.
#[derive(Debug, Clone)]
pub enum OutputStatus {
    /// Playback reached its natural end.
    Completed { voice_id: VoiceId },
    /// The content was taken off its output — its slot was needed for newer
    /// content, a test pattern replaced it, or its output was deleted.  The
    /// cue resets like a stopped one: no Auto-Follow.
    Withdrawn { voice_id: VoiceId },
    /// File metadata loaded; total duration is now known.
    Duration { voice_id: VoiceId, duration_ms: u64 },
    /// A playback error occurred inside mpv.
    Error { voice_id: VoiceId, message: String },
}

// ---------------------------------------------------------------------------
// Crossfade
// ---------------------------------------------------------------------------

/// A crossfade for the output engine to render: `incoming` dissolves in while
/// every `outgoing` layer leaves (see `crossfade.rs`).
#[derive(Debug, Clone, PartialEq)]
pub struct CrossfadeRequest {
    pub incoming: VoiceId,
    pub outgoing: Vec<VoiceId>,
    pub duration_ms: u32,
    /// Rising shape: the incoming picture, and the whole dissolve on one output.
    pub up: crate::engine::ring_command::FadeCurve,
    /// Falling shape: an outgoing picture on another output.
    pub down: crate::engine::ring_command::FadeCurve,
    /// How the new picture replaces the old on the same output.
    pub transition: Transition,
    /// Edge softness of a wipe or iris, as a share of the picture (0–1).
    pub softness: f32,
}

/// How a crossfade's new picture replaces the old one on an output — a
/// vision mixer's transitions (QLab cookbook "Wipes & Transitions").
///
/// Every transition is a mix of the two whole pictures, like a dissolve
/// (`crossfade.rs`), only with a weight that varies across the frame:
/// [`Transition::mask`] is that weight, and the executable spec of the
/// shader in `render.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    /// The whole picture at once.
    #[default]
    Dissolve,
    /// An edge sweeping left to right.
    WipeRight,
    /// An edge sweeping right to left.
    WipeLeft,
    /// An edge sweeping bottom to top.
    WipeUp,
    /// An edge sweeping top to bottom.
    WipeDown,
    /// A circle opening from the centre.
    Iris,
    /// Two doors opening from the centre to the sides.
    BarnDoors,
}

impl Transition {
    /// The shader's number for it (0 = dissolve).
    pub fn shader_kind(self) -> i32 {
        match self {
            Self::Dissolve => 0,
            Self::WipeRight => 1,
            Self::WipeLeft => 2,
            Self::WipeUp => 3,
            Self::WipeDown => 4,
            Self::Iris => 5,
            Self::BarnDoors => 6,
        }
    }

    /// How much of the new picture shows at `(u, v)` (0–1 across the frame,
    /// `v` up) when the transition is `progress` (0–1) of the way through.
    /// `aspect` = width ÷ height keeps the iris round.
    pub fn mask(self, u: f32, v: f32, aspect: f32, progress: f32, softness: f32) -> f32 {
        let s = match self {
            Self::Dissolve => return progress.clamp(0.0, 1.0),
            Self::WipeRight => u,
            Self::WipeLeft => 1.0 - u,
            Self::WipeUp => v,
            Self::WipeDown => 1.0 - v,
            Self::Iris => {
                let (dx, dy) = ((u - 0.5) * aspect, v - 0.5);
                let corner = (0.25 * aspect * aspect + 0.25).sqrt();
                (dx * dx + dy * dy).sqrt() / corner
            }
            Self::BarnDoors => (u - 0.5).abs() * 2.0,
        };
        let e = softness.clamp(0.0001, 1.0);
        // The edge runs from just before the frame to just past it, so the
        // transition starts on the old picture and lands on the new one.
        let edge = progress.clamp(0.0, 1.0) * (1.0 + e);
        ((edge - s) / e).clamp(0.0, 1.0)
    }
}

/// Where a crossfade stands, as the Fade Cue driving it sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossfadePhase {
    /// No dissolve on this voice: never linked, cancelled, or the incoming
    /// content is gone.
    None,
    /// Linked, waiting for the incoming content's first frame.
    Waiting,
    /// Dissolving since `started_at` — the Fade Cue anchors its own clock on
    /// it, so the sound moves with the picture.
    Started { started_at: Instant },
}

// ---------------------------------------------------------------------------
// Fade overlay state
// ---------------------------------------------------------------------------

pub(crate) struct FadeAnimState {
    pub current_alpha: u8,
    pub target_alpha: u8,
    pub start_alpha: u8,
    pub duration_ms: u32,
    pub start_time: Instant,
}

impl FadeAnimState {
    /// Resting state at startup: opaque black, matching the convention used
    /// everywhere else (overlay stays at alpha=255 until content fades in).
    /// Also load-bearing on the GL path: the render loop only swaps a buffer
    /// when there's an mpv frame OR alpha > 0, so an idle alpha of 0 means the
    /// output window's surface never commits a single frame on Wayland — the
    /// compositor then refuses to map the window no matter what `set_visible`
    /// says, which is why toggling it manually used to show nothing until a
    /// video/image cue forced the first real frame.
    pub fn idle() -> Self {
        Self {
            current_alpha: 255,
            target_alpha: 255,
            start_alpha: 255,
            duration_ms: 0,
            start_time: Instant::now(),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_config_roundtrips_and_defaults_missing_fields() {
        let mut cfg = OutputConfig::new("Façade");
        cfg.screen = Some(1);
        cfg.transform.pan_x = 0.05;
        let back: OutputConfig =
            serde_json::from_value(serde_json::to_value(&cfg).unwrap()).unwrap();
        assert_eq!(back, cfg);

        let minimal: OutputConfig = serde_json::from_value(serde_json::json!({
            "id": cfg.id, "name": "Retour"
        }))
        .unwrap();
        assert_eq!(minimal.screen, None, "no screen = a floating window");
        assert!(minimal.transform.is_identity());
    }

    #[test]
    fn a_new_output_never_collides_with_the_main_output() {
        assert_ne!(OutputConfig::new("x").id, MAIN_OUTPUT);
    }

    #[test]
    fn geometry_default_is_neutral() {
        let g = VideoGeometry::default();
        assert!(g.is_default());
        assert!(!g.has_crop());
        assert_eq!(g.scale, 1.0);
        assert_eq!(g.fit_mode, FitMode::Fit);
        assert_eq!(g.mpv_video_zoom(), 0.0);
        assert_eq!(g.crop_rect_px(1920, 1080), None);
    }

    #[test]
    fn geometry_serde_roundtrip() {
        let g = VideoGeometry {
            fit_mode: FitMode::Fill,
            pan_x: -0.25,
            pan_y: 0.1,
            scale: 1.5,
            rotation: 90,
            crop_left: 0.1,
            crop_right: 0.2,
            crop_top: 0.0,
            crop_bottom: 0.05,
        };
        let json = serde_json::to_value(g).unwrap();
        let back: VideoGeometry = serde_json::from_value(json).unwrap();
        assert_eq!(g, back);
        assert!(!back.is_default());
    }

    #[test]
    fn geometry_deserializes_from_empty_object_with_defaults() {
        let g: VideoGeometry = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(g.is_default());
    }

    #[test]
    fn geometry_zoom_is_log2_of_scale() {
        let mut g = VideoGeometry {
            scale: 2.0,
            ..Default::default()
        };
        assert_eq!(g.mpv_video_zoom(), 1.0);
        g.scale = 0.5;
        assert_eq!(g.mpv_video_zoom(), -1.0);
        // Degenerate scale never produces -inf.
        g.scale = 0.0;
        assert!(g.mpv_video_zoom().is_finite());
    }

    #[test]
    fn geometry_fit_props_mapping() {
        let mut g = VideoGeometry::default();
        assert_eq!(g.fit_props(), ("yes", "0"));
        g.fit_mode = FitMode::Fill;
        assert_eq!(g.fit_props(), ("yes", "1"));
        g.fit_mode = FitMode::Stretch;
        assert_eq!(g.fit_props(), ("no", "0"));
    }

    #[test]
    fn geometry_crop_rect_px_math() {
        let g = VideoGeometry {
            crop_left: 0.1,
            crop_right: 0.1,
            crop_top: 0.25,
            crop_bottom: 0.25,
            ..Default::default()
        };
        // 1920x1080: 10% off each side, 25% off top/bottom.
        let (w, h, x, y) = g.crop_rect_px(1920, 1080).unwrap();
        assert_eq!((w, h, x, y), (1536, 540, 192, 270));
    }

    #[test]
    fn geometry_crop_clamps_excessive_edges() {
        let g = VideoGeometry {
            crop_left: 0.9,
            crop_right: 0.9,
            ..Default::default()
        };
        // 0.9 per edge clamps to 0.45 each — the rect never collapses.
        let (w, _h, x, _y) = g.crop_rect_px(1000, 1000).unwrap();
        assert!(w >= 2);
        assert!(x + w <= 1000);
    }

    #[test]
    fn geometry_crop_zero_source_is_none() {
        let g = VideoGeometry {
            crop_left: 0.1,
            ..Default::default()
        };
        assert_eq!(g.crop_rect_px(0, 1080), None);
    }

    #[test]
    fn layer_style_default_and_serde() {
        let d = LayerStyle::default();
        assert!(d.is_default());
        assert_eq!(d.opacity, 1.0);
        assert_eq!(d.layer, None);

        let s = LayerStyle {
            layer: Some(42),
            opacity: 0.35,
            blend_mode: super::super::blend::BlendMode::Screen,
            ..Default::default()
        };
        let json = serde_json::to_value(s).unwrap();
        assert_eq!(json["blend_mode"], "screen");
        let back: LayerStyle = serde_json::from_value(json).unwrap();
        assert_eq!(s, back);

        // Pre-1.3 workspaces have no layer_style: empty object = defaults.
        let empty: LayerStyle = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(empty.is_default());
    }

    #[test]
    fn transform_default_is_identity() {
        let t = OutputTransform::default();
        assert!(t.is_identity());
        assert_eq!(t.scale, 1.0);
    }

    #[test]
    fn transform_serde_roundtrip_and_empty_defaults() {
        let t = OutputTransform {
            pan_x: -0.1,
            pan_y: 0.05,
            scale: 0.8,
            rotation: 180.5,
            corners: [[0.01, 0.02], [0.0; 2], [0.0; 2], [-0.03, 0.0]],
            edge_blend: [0.0, 0.15, 0.0, 0.0],
            blend_gamma: 1.8,
            mask_path: Some("/shows/mask.png".into()),
        };
        let json = serde_json::to_value(&t).unwrap();
        let back: OutputTransform = serde_json::from_value(json).unwrap();
        assert_eq!(t, back);
        let masked = OutputTransform {
            mask_path: Some("/m.png".into()),
            ..Default::default()
        };
        assert!(!masked.is_identity(), "a mask needs the warp pass");
        let blank = OutputTransform {
            mask_path: Some("  ".into()),
            ..Default::default()
        };
        assert!(blank.is_identity());

        let empty: OutputTransform = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(empty.is_identity());

        // A workspace saved when rotation was an integer still loads.
        let legacy: OutputTransform =
            serde_json::from_value(serde_json::json!({ "rotation": 90, "scale": 1.0 })).unwrap();
        assert_eq!(legacy.rotation, 90.0);
    }

    #[test]
    fn compose_identity_transform_keeps_cue_props() {
        let cue = VideoGeometry {
            pan_x: 0.2,
            scale: 2.0,
            rotation: 90,
            ..Default::default()
        };
        let props = compose_display_props(&cue, &OutputTransform::default());
        assert_eq!(props.zoom_log2, 1.0);
        assert_eq!(props.pan_x, 0.2);
        assert_eq!(props.pan_y, 0.0);
        assert_eq!(props.rotation, 90);
    }

    #[test]
    fn compose_scales_multiply_and_pans_add() {
        let cue = VideoGeometry {
            pan_x: 0.1,
            pan_y: -0.1,
            scale: 2.0,
            ..Default::default()
        };
        let t = OutputTransform {
            pan_x: 0.05,
            pan_y: 0.05,
            scale: 0.5,
            ..Default::default()
        };
        let props = compose_display_props(&cue, &t);
        // 2.0 × 0.5 = 1.0 → log2 = 0.
        assert_eq!(props.zoom_log2, 0.0);
        assert!((props.pan_x - 0.15).abs() < 1e-12);
        assert!((props.pan_y + 0.05).abs() < 1e-12);
    }

    #[test]
    fn compose_rotations_wrap_mod_360() {
        let cue = VideoGeometry {
            rotation: 270,
            ..Default::default()
        };
        let t = OutputTransform {
            rotation: 180.0,
            ..Default::default()
        };
        assert_eq!(compose_display_props(&cue, &t).rotation, 90);
    }

    #[test]
    fn compose_rounds_fractional_rotation_for_mpv() {
        // The win32 fallback rounds fine rotation to whole degrees.
        let t = OutputTransform {
            rotation: 45.6,
            ..Default::default()
        };
        assert_eq!(
            compose_display_props(&VideoGeometry::default(), &t).rotation,
            46
        );
    }

    #[test]
    fn compose_degenerate_transform_scale_stays_finite() {
        let t = OutputTransform {
            scale: 0.0,
            ..Default::default()
        };
        let props = compose_display_props(&VideoGeometry::default(), &t);
        assert!(props.zoom_log2.is_finite());
    }

    #[test]
    fn test_pattern_urls() {
        assert!(TestPattern::Grid
            .mpv_url(1920, 1080)
            .starts_with("av://lavfi:color=c=black:s=1920x1080"));
        assert_eq!(
            TestPattern::SmpteBars.mpv_url(1280, 720),
            "av://lavfi:smptehdbars=s=1280x720:r=1"
        );
        assert_eq!(
            TestPattern::CustomImage("C:\\charts\\macbeth.png".into()).mpv_url(1920, 1080),
            "C:/charts/macbeth.png",
        );
        assert!(TestPattern::CustomImage("x".into()).is_file());
        assert!(!TestPattern::Grid.is_file());
        // Degenerate size never emits 0x0.
        assert!(TestPattern::White.mpv_url(0, 0).contains("s=2x2"));
    }

    #[test]
    fn test_pattern_serde_tagging() {
        let json = serde_json::to_value(TestPattern::Grid).unwrap();
        assert_eq!(json["kind"], "grid");
        let custom: TestPattern =
            serde_json::from_value(serde_json::json!({ "kind": "custom_image", "path": "a.png" }))
                .unwrap();
        assert_eq!(custom, TestPattern::CustomImage("a.png".into()));
    }
}
