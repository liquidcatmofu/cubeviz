//! Scene-level core data types and built-in defaults (design.md §4).

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::cube::CubeState;
use crate::error::Error;
use crate::face::Face;

/// Right-handed rotation axis / world axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

/// Right-hand rotation angles (degrees) for the three layers along an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct LayerAngles {
    /// Layer at coordinate `-1`.
    pub neg: f64,
    /// Layer at coordinate `0`.
    pub mid: f64,
    /// Layer at coordinate `+1`.
    pub pos: f64,
}

impl Default for LayerAngles {
    fn default() -> Self {
        Self {
            neg: 0.0,
            mid: 0.0,
            pos: 0.0,
        }
    }
}

/// An intermediate partial rotation used only for visual presentation.
///
/// Once the animation reaches the target angle, the caller commits the
/// discrete move to `CubeState` and clears this value.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct LayerTurn {
    pub axis: Axis,
    pub angles_deg: LayerAngles,
}

impl Default for LayerTurn {
    fn default() -> Self {
        Self {
            axis: Axis::Y,
            angles_deg: LayerAngles::default(),
        }
    }
}

/// Display orientation of the whole cube.
///
/// The variants are mutually exclusive representations. `UpFront` is
/// constrained to the 24 valid cube orientations.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum Pose {
    UpFront { up: Face, front: Face },
    Quat([f64; 4]),
    EulerDeg([f64; 3]),
}

impl Default for Pose {
    fn default() -> Self {
        Pose::UpFront {
            up: Face::U,
            front: Face::F,
        }
    }
}

impl Pose {
    pub const fn up_front(up: Face, front: Face) -> Self {
        Pose::UpFront { up, front }
    }

    /// Validate this pose's representation.
    ///
    /// For `UpFront`, `up` and `front` must be perpendicular faces, which
    /// yields exactly 6 * 4 = 24 valid orientations.
    pub fn validate(&self) -> Result<(), Error> {
        match *self {
            Pose::UpFront { up, front } => {
                let u = up.normal();
                let f = front.normal();
                let dot = u[0] * f[0] + u[1] * f[1] + u[2] * f[2];
                if dot == 0 {
                    Ok(())
                } else {
                    Err(Error::InvalidPose(format!(
                        "up face {} and front {} must be perpendicular",
                        up.symbol(),
                        front.symbol()
                    )))
                }
            }
            Pose::Quat(q) => {
                if q.iter().all(|v| v.is_finite()) {
                    let max_abs = q.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
                    if max_abs > 0.0 {
                        Ok(())
                    } else {
                        Err(Error::InvalidPose("zero quaternion".into()))
                    }
                } else {
                    Err(Error::InvalidPose("quaternion contains NaN/Inf".into()))
                }
            }
            Pose::EulerDeg(e) => {
                if e.iter().all(|v| v.is_finite()) {
                    Ok(())
                } else {
                    Err(Error::InvalidPose("euler angles contain NaN/Inf".into()))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum ViewMode {
    #[default]
    #[cfg_attr(feature = "serde", serde(rename = "3d"))]
    ThreeD,
    #[cfg_attr(feature = "serde", serde(rename = "net2d"))]
    Net2D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum Projection {
    #[default]
    Orthographic,
    Perspective,
}

/// Camera spherical coordinates and projection parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Camera {
    /// `+Z` is the front (`0°`); positive rotates around `+Y` toward `+X`.
    pub azimuth_deg: f64,
    /// `XZ` plane is `0°`; positive toward `+Y`, range `-90..=+90`.
    pub elevation_deg: f64,
    pub distance: f64,
    pub fov_deg: f64,
    pub near: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            azimuth_deg: 35.0,
            elevation_deg: 25.0,
            distance: 8.0,
            fov_deg: 35.0,
            near: 0.1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct View {
    pub mode: ViewMode,
    pub projection: Projection,
    pub camera: Camera,
}

impl Default for View {
    fn default() -> Self {
        Self {
            mode: ViewMode::ThreeD,
            projection: Projection::Orthographic,
            camera: Camera::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum TextMode {
    #[default]
    Text,
    Path,
}

/// Sticker color palette. Values are CSS/SVG color strings.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Palette {
    pub w: String,
    pub y: String,
    pub g: String,
    pub r: String,
    pub b: String,
    pub o: String,
    pub gray: String,
    pub body: String,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            w: "#FFFFFF".to_string(),
            y: "#FFD500".to_string(),
            g: "#009B48".to_string(),
            r: "#B71234".to_string(),
            b: "#0046AD".to_string(),
            o: "#FF5800".to_string(),
            gray: "#9E9E9E".to_string(),
            body: "#1A1A1A".to_string(),
        }
    }
}

/// Appearance settings.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Style {
    pub width: f64,
    pub height: f64,
    pub background: String,
    pub stroke_width: f64,
    /// Sticker inset relative to cubie width.
    pub sticker_gap: f64,
    pub corner_radius: f64,
    pub text_mode: TextMode,
    pub font_family: String,
    /// Optional font file path (resolved by the CLI frontend).
    pub font: Option<String>,
    pub palette: Palette,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            width: 400.0,
            height: 400.0,
            background: "transparent".to_string(),
            stroke_width: 2.0,
            sticker_gap: 0.08,
            corner_radius: 0.06,
            text_mode: TextMode::Text,
            font_family: "sans-serif".to_string(),
            font: None,
            palette: Palette::default(),
        }
    }
}

/// Direction / angle of an out-of-face rotation arrow.
///
/// Matches the actual turn angle: `Cw` (+90°), `Ccw` (-90°), `Half` (180°).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum ArrowDirection {
    Cw,
    Ccw,
    #[cfg_attr(feature = "serde", serde(rename = "180", alias = "half"))]
    Half,
}

/// Annotation / decoration primitive attached to a scene.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)
)]
pub enum Annotation {
    /// Text on a sticker.
    Label { face: Face, index: u8, text: String },
    /// Highlight around a sticker.
    Highlight {
        face: Face,
        index: u8,
        color: String,
    },
    /// Out-of-face rotation arrow around a face (90°, -90°, or 180° arc).
    FaceArrow {
        face: Face,
        direction: ArrowDirection,
        #[cfg_attr(feature = "serde", serde(default))]
        label: Option<String>,
        #[cfg_attr(feature = "serde", serde(default))]
        color: Option<String>,
    },
    /// Replacement arrow between stickers.
    StickerArrow {
        from: (Face, u8),
        to: (Face, u8),
        #[cfg_attr(feature = "serde", serde(default))]
        color: Option<String>,
    },
}

/// Complete drawing target.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Scene {
    pub state: CubeState,
    pub layer_turn: Option<LayerTurn>,
    pub pose: Pose,
    pub view: View,
    pub style: Style,
    pub annotations: Vec<Annotation>,
}

impl LayerTurn {
    pub fn validate(&self) -> Result<(), Error> {
        let a = self.angles_deg;
        if a.neg.is_finite() && a.mid.is_finite() && a.pos.is_finite() {
            Ok(())
        } else {
            Err(Error::InvalidScene(
                "layer_turn angles must be finite".into(),
            ))
        }
    }
}

impl Camera {
    pub fn validate(&self) -> Result<(), Error> {
        if !self.azimuth_deg.is_finite()
            || !self.elevation_deg.is_finite()
            || !self.distance.is_finite()
            || !self.fov_deg.is_finite()
            || !self.near.is_finite()
        {
            return Err(Error::InvalidScene(
                "camera parameters must be finite".into(),
            ));
        }
        if !(-90.0..=90.0).contains(&self.elevation_deg) {
            return Err(Error::InvalidScene(format!(
                "elevation_deg {} must be in -90..=90",
                self.elevation_deg
            )));
        }
        if !(self.fov_deg > 0.0 && self.fov_deg < 180.0) {
            return Err(Error::InvalidScene(format!(
                "fov_deg {} must be in (0, 180)",
                self.fov_deg
            )));
        }
        if !(self.near > 0.0 && self.distance > self.near) {
            return Err(Error::InvalidScene(format!(
                "camera distance ({}) must be > near ({}) > 0",
                self.distance, self.near
            )));
        }
        Ok(())
    }
}

impl Style {
    pub fn validate(&self) -> Result<(), Error> {
        if !self.width.is_finite() || self.width <= 0.0 {
            return Err(Error::InvalidScene(format!(
                "style.width ({}) must be finite and > 0",
                self.width
            )));
        }
        if !self.height.is_finite() || self.height <= 0.0 {
            return Err(Error::InvalidScene(format!(
                "style.height ({}) must be finite and > 0",
                self.height
            )));
        }
        if !self.stroke_width.is_finite() || self.stroke_width < 0.0 {
            return Err(Error::InvalidScene(format!(
                "style.stroke_width ({}) must be finite and >= 0",
                self.stroke_width
            )));
        }
        if !self.sticker_gap.is_finite() || !(0.0..0.5).contains(&self.sticker_gap) {
            return Err(Error::InvalidScene(format!(
                "style.sticker_gap ({}) must be in [0, 0.5)",
                self.sticker_gap
            )));
        }
        if !self.corner_radius.is_finite() || !(0.0..=0.5).contains(&self.corner_radius) {
            return Err(Error::InvalidScene(format!(
                "style.corner_radius ({}) must be in [0, 0.5]",
                self.corner_radius
            )));
        }
        Ok(())
    }
}

impl Annotation {
    pub fn validate(&self) -> Result<(), Error> {
        match self {
            Annotation::Label { index, .. } | Annotation::Highlight { index, .. } => {
                if *index > 8 {
                    return Err(Error::InvalidScene(format!(
                        "annotation sticker index {index} out of range 0..=8"
                    )));
                }
            }
            Annotation::FaceArrow { .. } => {}
            Annotation::StickerArrow { from, to, .. } => {
                if from.1 > 8 || to.1 > 8 {
                    return Err(Error::InvalidScene(format!(
                        "sticker_arrow indices ({}, {}) out of range 0..=8",
                        from.1, to.1
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Scene {
    /// Validate structural constraints of the scene (design.md §6).
    pub fn validate(&self) -> Result<(), Error> {
        if let Some(turn) = &self.layer_turn {
            turn.validate()?;
        }
        self.pose.validate()?;
        self.view.camera.validate()?;
        self.style.validate()?;
        for ann in &self.annotations {
            ann.validate()?;
        }
        Ok(())
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            state: CubeState::solved(),
            layer_turn: None,
            pose: Pose::default(),
            view: View::default(),
            style: Style::default(),
            annotations: Vec::new(),
        }
    }
}
