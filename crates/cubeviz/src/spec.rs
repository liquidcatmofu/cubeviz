//! JSON scene specification (`SceneSpec`), three-state patches, merging, and
//! resolution into a validated [`Scene`] (design.md §6).
//!
//! This module is only compiled with the `serde` feature and contains no
//! filesystem or OS-dependent logic. File loading, relative path resolution,
//! and cycle detection belong to the CLI frontend.

use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::animate::{AnimConfig, Easing};
use crate::cube::CubeState;
use crate::cubie::CubieState;
use crate::error::Error;
use crate::face::{Face, Sticker};
use crate::scene::{
    Annotation, Axis, LayerTurn, Pose, Projection, Scene, Style, TextMode, View, ViewMode,
};

/// Three-state JSON patch value.
///
/// - `Missing`: the key was omitted, so the parent value is inherited.
/// - `Clear`: an explicit JSON `null`, resetting the value to its built-in
///   default and clearing any inherited value.
/// - `Set(T)`: an explicit value overriding the parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch<T> {
    Missing,
    Clear,
    Set(T),
}

impl<T> Default for Patch<T> {
    fn default() -> Self {
        Patch::Missing
    }
}

impl<T> Patch<T> {
    pub fn is_missing(&self) -> bool {
        matches!(self, Patch::Missing)
    }

    pub fn is_clear(&self) -> bool {
        matches!(self, Patch::Clear)
    }

    pub fn is_set(&self) -> bool {
        matches!(self, Patch::Set(_))
    }

    pub fn as_ref(&self) -> Patch<&T> {
        match self {
            Patch::Missing => Patch::Missing,
            Patch::Clear => Patch::Clear,
            Patch::Set(v) => Patch::Set(v),
        }
    }

    pub fn into_option(self) -> Option<T> {
        match self {
            Patch::Set(v) => Some(v),
            _ => None,
        }
    }
}

impl<T: Serialize> Serialize for Patch<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            // Fields marked `skip_serializing_if = "Patch::is_missing"` omit
            // `Missing`; `Clear` serializes as an explicit JSON `null`.
            Patch::Missing | Patch::Clear => serializer.serialize_none(),
            Patch::Set(v) => v.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Patch<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // `Option<T>` distinguishes a present `null` (None -> Clear) from a
        // present value (Some -> Set). A missing key is handled by the
        // enclosing struct's `#[serde(default)]`, yielding `Missing`.
        let value = Option::<T>::deserialize(deserializer)?;
        Ok(match value {
            None => Patch::Clear,
            Some(v) => Patch::Set(v),
        })
    }
}

/// Cubie initial state (`cubie` exclusive group in `state`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CubieSpec {
    pub cp: [u8; 8],
    pub co: [u8; 8],
    pub ep: [u8; 12],
    pub eo: [u8; 12],
}

impl CubieSpec {
    pub fn to_cubie_state(&self) -> Result<CubieState, Error> {
        let cubie = CubieState {
            cp: self.cp,
            co: self.co,
            ep: self.ep,
            eo: self.eo,
        };
        cubie.validate_structure()?;
        Ok(cubie)
    }
}

/// Sticker initial state accepted as either a 54-character string or a 6×9
/// array of single-character symbols / `#RRGGBB` strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickersSpec(pub CubeState);

impl StickersSpec {
    pub fn state(&self) -> CubeState {
        self.0
    }
}

fn parse_sticker_token(token: &str) -> Result<Sticker, String> {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() == 1 {
        return Sticker::from_symbol(chars[0])
            .ok_or_else(|| format!("invalid sticker character {token:?}"));
    }
    if let Some(hex) = token.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
            let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
            let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
            return Ok(Sticker::Rgb(r, g, b));
        }
        return Err(format!("invalid hex color {token:?}; expected #RRGGBB"));
    }
    Err(format!(
        "invalid sticker token {token:?}; expected one character or #RRGGBB"
    ))
}

fn sticker_to_token(sticker: Sticker) -> String {
    match sticker {
        Sticker::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        other => other
            .symbol()
            .map(|c| c.to_string())
            .unwrap_or_else(|| ".".to_string()),
    }
}

impl<'de> Deserialize<'de> for StickersSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StickersVisitor;

        impl<'de> Visitor<'de> for StickersVisitor {
            type Value = StickersSpec;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a 54-character sticker string or a 6x9 array of sticker tokens")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                CubeState::parse_54(value)
                    .map(StickersSpec)
                    .map_err(E::custom)
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                self.visit_str(&value)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut faces = [[Sticker::Hidden; 9]; 6];
                for (face_i, face) in faces.iter_mut().enumerate() {
                    let row: Vec<String> = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(face_i, &self))?;
                    if row.len() != 9 {
                        return Err(de::Error::invalid_length(row.len(), &"a 9-sticker row"));
                    }
                    for (idx, token) in row.iter().enumerate() {
                        face[idx] = parse_sticker_token(token).map_err(de::Error::custom)?;
                    }
                }
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(7, &"exactly 6 faces"));
                }
                Ok(StickersSpec(CubeState(faces)))
            }
        }

        deserializer.deserialize_any(StickersVisitor)
    }
}

impl Serialize for StickersSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut outer = serializer.serialize_seq(Some(6))?;
        for face in Face::ALL {
            let row: Vec<String> = self
                .0
                .face(face)
                .iter()
                .map(|&s| sticker_to_token(s))
                .collect();
            outer.serialize_element(&row)?;
        }
        outer.end()
    }
}

/// `state` object spec.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub cubie: Patch<CubieSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub stickers: Patch<StickersSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub moves: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub mask: Patch<String>,
}

impl StateSpec {
    fn check_exclusive(&self) -> Result<(), Error> {
        if !self.cubie.is_missing() && !self.stickers.is_missing() {
            return Err(Error::InvalidSpec(
                "state.cubie and state.stickers are mutually exclusive in the same JSON object"
                    .into(),
            ));
        }
        if let Patch::Set(cubie) = &self.cubie {
            cubie.to_cubie_state()?;
        }
        Ok(())
    }
}

/// Layer rotation angles spec (`neg`, `mid`, `pos`).
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerAnglesSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub neg: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub mid: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub pos: Patch<f64>,
}

/// `layer_turn` object spec.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerTurnSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub axis: Patch<Axis>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub angles_deg: Patch<LayerAnglesSpec>,
}

/// `pose` object spec. The three representation groups (`up/front`, `quat`,
/// `euler_deg`) are mutually exclusive in one JSON object and replaced as a
/// group during merging.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoseSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub up: Patch<Face>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub front: Patch<Face>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub quat: Patch<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub euler_deg: Patch<[f64; 3]>,
}

impl PoseSpec {
    fn check_exclusive(&self) -> Result<(), Error> {
        let up_front = !self.up.is_missing() || !self.front.is_missing();
        let quat = !self.quat.is_missing();
        let euler = !self.euler_deg.is_missing();
        let groups = up_front as u8 + quat as u8 + euler as u8;
        if groups > 1 {
            return Err(Error::InvalidSpec(
                "pose representations (up/front, quat, euler_deg) are mutually exclusive in the same JSON object"
                    .into(),
            ));
        }
        Ok(())
    }
}

/// `view.camera` object spec.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub azimuth_deg: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub elevation_deg: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub distance: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub fov_deg: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub near: Patch<f64>,
}

/// `view` object spec.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub mode: Patch<ViewMode>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub projection: Patch<Projection>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub camera: Patch<CameraSpec>,
}

/// `style.palette` object spec.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaletteSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub w: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub y: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub g: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub r: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub b: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub o: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub gray: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub body: Patch<String>,
}

/// `style` object spec.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub width: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub height: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub background: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub stroke_width: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub sticker_gap: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub corner_radius: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub text_mode: Patch<TextMode>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub font_family: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub font: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub palette: Patch<PaletteSpec>,
}

/// `animation` object spec for JSON-defined animations.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationSpec {
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub moves: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub reverse: Patch<bool>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub fps: Patch<u32>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub move_ms: Patch<u32>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub pause_ms: Patch<u32>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub start_hold_ms: Patch<u32>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub end_hold_ms: Patch<u32>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub easing: Patch<Easing>,
}

/// Resolved animation settings extracted from a [`SceneSpec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedAnimation {
    pub moves: String,
    pub config: AnimConfig,
}

/// JSON scene specification with three-state inheritance fields.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub state: Patch<StateSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub layer_turn: Patch<LayerTurnSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub pose: Patch<PoseSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub view: Patch<ViewSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub style: Patch<StyleSpec>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub annotations: Patch<Vec<Annotation>>,
    #[serde(default, skip_serializing_if = "Patch::is_missing")]
    pub animation: Patch<AnimationSpec>,
}

fn merge_patch<T: Clone>(parent: &Patch<T>, child: &Patch<T>) -> Patch<T> {
    match child {
        Patch::Missing => parent.clone(),
        Patch::Clear => Patch::Clear,
        Patch::Set(v) => Patch::Set(v.clone()),
    }
}

fn merge_obj_patch<T: Clone>(
    parent: &Patch<T>,
    child: &Patch<T>,
    merge_fields: impl FnOnce(&T, &T) -> T,
) -> Patch<T> {
    match child {
        Patch::Missing => parent.clone(),
        Patch::Clear => Patch::Clear,
        Patch::Set(child_value) => match parent {
            Patch::Set(parent_value) => Patch::Set(merge_fields(parent_value, child_value)),
            _ => Patch::Set(child_value.clone()),
        },
    }
}

fn merge_state_spec(parent: &StateSpec, child: &StateSpec) -> StateSpec {
    // The initial-state group (`cubie` vs `stickers`) is replaced as a unit
    // when the child mentions either member.
    let child_mentions_initial = !child.cubie.is_missing() || !child.stickers.is_missing();
    let (cubie, stickers) = if child_mentions_initial {
        (child.cubie.clone(), child.stickers.clone())
    } else {
        (parent.cubie.clone(), parent.stickers.clone())
    };
    StateSpec {
        cubie,
        stickers,
        moves: merge_patch(&parent.moves, &child.moves),
        mask: merge_patch(&parent.mask, &child.mask),
    }
}

fn merge_layer_angles(parent: &LayerAnglesSpec, child: &LayerAnglesSpec) -> LayerAnglesSpec {
    LayerAnglesSpec {
        neg: merge_patch(&parent.neg, &child.neg),
        mid: merge_patch(&parent.mid, &child.mid),
        pos: merge_patch(&parent.pos, &child.pos),
    }
}

fn merge_layer_turn(parent: &LayerTurnSpec, child: &LayerTurnSpec) -> LayerTurnSpec {
    LayerTurnSpec {
        axis: merge_patch(&parent.axis, &child.axis),
        angles_deg: merge_obj_patch(&parent.angles_deg, &child.angles_deg, merge_layer_angles),
    }
}

fn merge_pose_spec(parent: &PoseSpec, child: &PoseSpec) -> PoseSpec {
    let child_up_front = !child.up.is_missing() || !child.front.is_missing();
    let child_other = !child.quat.is_missing() || !child.euler_deg.is_missing();
    if child_other {
        return *child;
    }
    if child_up_front {
        let parent_is_up_front = parent.quat.is_missing() && parent.euler_deg.is_missing();
        if parent_is_up_front {
            return PoseSpec {
                up: merge_patch(&parent.up, &child.up),
                front: merge_patch(&parent.front, &child.front),
                quat: Patch::Missing,
                euler_deg: Patch::Missing,
            };
        }
        return *child;
    }
    *parent
}

fn merge_camera(parent: &CameraSpec, child: &CameraSpec) -> CameraSpec {
    CameraSpec {
        azimuth_deg: merge_patch(&parent.azimuth_deg, &child.azimuth_deg),
        elevation_deg: merge_patch(&parent.elevation_deg, &child.elevation_deg),
        distance: merge_patch(&parent.distance, &child.distance),
        fov_deg: merge_patch(&parent.fov_deg, &child.fov_deg),
        near: merge_patch(&parent.near, &child.near),
    }
}

fn merge_view(parent: &ViewSpec, child: &ViewSpec) -> ViewSpec {
    ViewSpec {
        mode: merge_patch(&parent.mode, &child.mode),
        projection: merge_patch(&parent.projection, &child.projection),
        camera: merge_obj_patch(&parent.camera, &child.camera, merge_camera),
    }
}

fn merge_palette(parent: &PaletteSpec, child: &PaletteSpec) -> PaletteSpec {
    PaletteSpec {
        w: merge_patch(&parent.w, &child.w),
        y: merge_patch(&parent.y, &child.y),
        g: merge_patch(&parent.g, &child.g),
        r: merge_patch(&parent.r, &child.r),
        b: merge_patch(&parent.b, &child.b),
        o: merge_patch(&parent.o, &child.o),
        gray: merge_patch(&parent.gray, &child.gray),
        body: merge_patch(&parent.body, &child.body),
    }
}

fn merge_style(parent: &StyleSpec, child: &StyleSpec) -> StyleSpec {
    StyleSpec {
        width: merge_patch(&parent.width, &child.width),
        height: merge_patch(&parent.height, &child.height),
        background: merge_patch(&parent.background, &child.background),
        stroke_width: merge_patch(&parent.stroke_width, &child.stroke_width),
        sticker_gap: merge_patch(&parent.sticker_gap, &child.sticker_gap),
        corner_radius: merge_patch(&parent.corner_radius, &child.corner_radius),
        text_mode: merge_patch(&parent.text_mode, &child.text_mode),
        font_family: merge_patch(&parent.font_family, &child.font_family),
        font: merge_patch(&parent.font, &child.font),
        palette: merge_obj_patch(&parent.palette, &child.palette, merge_palette),
    }
}

/// Options controlling [`SceneSpec::resolve_with_options`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResolveOptions {
    /// Run physical solvability checks on an explicitly supplied `state.cubie`
    /// initial state before applying moves/masks.
    pub validate_solvable: bool,
}

fn merge_animation(parent: &AnimationSpec, child: &AnimationSpec) -> AnimationSpec {
    AnimationSpec {
        moves: merge_patch(&parent.moves, &child.moves),
        reverse: merge_patch(&parent.reverse, &child.reverse),
        fps: merge_patch(&parent.fps, &child.fps),
        move_ms: merge_patch(&parent.move_ms, &child.move_ms),
        pause_ms: merge_patch(&parent.pause_ms, &child.pause_ms),
        start_hold_ms: merge_patch(&parent.start_hold_ms, &child.start_hold_ms),
        end_hold_ms: merge_patch(&parent.end_hold_ms, &child.end_hold_ms),
        easing: merge_patch(&parent.easing, &child.easing),
    }
}

impl SceneSpec {
    /// Parse a `SceneSpec` from JSON text and check intra-object exclusivity.
    pub fn from_json_str(s: &str) -> Result<SceneSpec, Error> {
        let spec: SceneSpec =
            serde_json::from_str(s).map_err(|e| Error::InvalidJson(e.to_string()))?;
        spec.check_exclusive()?;
        Ok(spec)
    }

    /// Check exclusivity rules that apply within a single JSON object.
    fn check_exclusive(&self) -> Result<(), Error> {
        if let Patch::Set(state) = &self.state {
            state.check_exclusive()?;
        }
        if let Patch::Set(pose) = &self.pose {
            pose.check_exclusive()?;
        }
        Ok(())
    }

    /// Deep-merge `child` over `self` (parent -> child, child wins).
    pub fn merge(&self, child: &SceneSpec) -> SceneSpec {
        SceneSpec {
            extends: child.extends.clone().or_else(|| self.extends.clone()),
            state: merge_obj_patch(&self.state, &child.state, merge_state_spec),
            layer_turn: merge_obj_patch(&self.layer_turn, &child.layer_turn, merge_layer_turn),
            pose: merge_obj_patch(&self.pose, &child.pose, merge_pose_spec),
            view: merge_obj_patch(&self.view, &child.view, merge_view),
            style: merge_obj_patch(&self.style, &child.style, merge_style),
            annotations: merge_patch(&self.annotations, &child.annotations),
            animation: merge_obj_patch(&self.animation, &child.animation, merge_animation),
        }
    }

    /// Resolve animation settings (`moves` + `AnimConfig`) on top of built-in defaults.
    pub fn resolve_animation(&self) -> ResolvedAnimation {
        let mut moves = String::new();
        let mut config = AnimConfig::default();
        if let Patch::Set(anim) = &self.animation {
            if let Patch::Set(m) = &anim.moves {
                moves = m.clone();
            }
            apply_patch(&mut config.reverse, &anim.reverse);
            apply_patch(&mut config.fps, &anim.fps);
            apply_patch(&mut config.move_duration_ms, &anim.move_ms);
            apply_patch(&mut config.pause_ms, &anim.pause_ms);
            apply_patch(&mut config.start_hold_ms, &anim.start_hold_ms);
            apply_patch(&mut config.end_hold_ms, &anim.end_hold_ms);
            apply_patch(&mut config.easing, &anim.easing);
        }
        ResolvedAnimation { moves, config }
    }

    /// Resolve this spec on top of the built-in defaults and validate it.
    pub fn resolve(&self) -> Result<Scene, Error> {
        self.resolve_with_options(ResolveOptions::default())
    }

    /// Resolve this spec with explicit options (for example physical
    /// solvability validation for a `state.cubie` initial state).
    pub fn resolve_with_options(&self, options: ResolveOptions) -> Result<Scene, Error> {
        self.check_exclusive()?;

        let mut scene = Scene::default();

        // --- state (initial state -> moves -> mask) ---
        let mut state = CubeState::solved();
        if let Patch::Set(state_spec) = &self.state {
            state_spec.check_exclusive()?;
            if let Patch::Set(cubie) = &state_spec.cubie {
                let cubie_state = cubie.to_cubie_state()?;
                if options.validate_solvable {
                    cubie_state.validate_solvable()?;
                }
                state = CubeState::from_cubie(&cubie_state)?;
            } else if let Patch::Set(stickers) = &state_spec.stickers {
                state = stickers.0;
            }
            if let Patch::Set(moves) = &state_spec.moves {
                state.apply_moves(moves)?;
            }
            if let Patch::Set(mask) = &state_spec.mask {
                apply_mask(&mut state, mask)?;
            }
        }
        scene.state = state;

        // --- layer_turn ---
        if let Patch::Set(turn_spec) = &self.layer_turn {
            let mut turn = LayerTurn::default();
            apply_patch(&mut turn.axis, &turn_spec.axis);
            if let Patch::Set(angles) = &turn_spec.angles_deg {
                apply_patch(&mut turn.angles_deg.neg, &angles.neg);
                apply_patch(&mut turn.angles_deg.mid, &angles.mid);
                apply_patch(&mut turn.angles_deg.pos, &angles.pos);
            }
            scene.layer_turn = Some(turn);
        }

        // --- pose ---
        if let Patch::Set(pose_spec) = &self.pose {
            pose_spec.check_exclusive()?;
            let pose = if let Patch::Set(quat) = &pose_spec.quat {
                Pose::Quat(*quat)
            } else if let Patch::Set(euler) = &pose_spec.euler_deg {
                Pose::EulerDeg(*euler)
            } else {
                let up = patch_value_or(&pose_spec.up, Face::U);
                let front = patch_value_or(&pose_spec.front, Face::F);
                Pose::UpFront { up, front }
            };
            scene.pose = pose;
        }

        // --- view ---
        if let Patch::Set(view_spec) = &self.view {
            let mut view = View::default();
            apply_patch(&mut view.mode, &view_spec.mode);
            apply_patch(&mut view.projection, &view_spec.projection);
            if let Patch::Set(camera_spec) = &view_spec.camera {
                apply_patch(&mut view.camera.azimuth_deg, &camera_spec.azimuth_deg);
                apply_patch(&mut view.camera.elevation_deg, &camera_spec.elevation_deg);
                apply_patch(&mut view.camera.distance, &camera_spec.distance);
                apply_patch(&mut view.camera.fov_deg, &camera_spec.fov_deg);
                apply_patch(&mut view.camera.near, &camera_spec.near);
            }
            scene.view = view;
        }

        // --- style ---
        if let Patch::Set(style_spec) = &self.style {
            let mut style = Style::default();
            apply_patch(&mut style.width, &style_spec.width);
            apply_patch(&mut style.height, &style_spec.height);
            apply_patch(&mut style.background, &style_spec.background);
            apply_patch(&mut style.stroke_width, &style_spec.stroke_width);
            apply_patch(&mut style.sticker_gap, &style_spec.sticker_gap);
            apply_patch(&mut style.corner_radius, &style_spec.corner_radius);
            apply_patch(&mut style.text_mode, &style_spec.text_mode);
            apply_patch(&mut style.font_family, &style_spec.font_family);
            style.font = match &style_spec.font {
                Patch::Set(font) => Some(font.clone()),
                _ => None,
            };
            if let Patch::Set(palette_spec) = &style_spec.palette {
                apply_patch(&mut style.palette.w, &palette_spec.w);
                apply_patch(&mut style.palette.y, &palette_spec.y);
                apply_patch(&mut style.palette.g, &palette_spec.g);
                apply_patch(&mut style.palette.r, &palette_spec.r);
                apply_patch(&mut style.palette.b, &palette_spec.b);
                apply_patch(&mut style.palette.o, &palette_spec.o);
                apply_patch(&mut style.palette.gray, &palette_spec.gray);
                apply_patch(&mut style.palette.body, &palette_spec.body);
            }
            scene.style = style;
        }

        // --- annotations ---
        if let Patch::Set(annotations) = &self.annotations {
            scene.annotations = annotations.clone();
        }

        scene.validate()?;
        Ok(scene)
    }
}

fn apply_patch<T: Clone>(dst: &mut T, patch: &Patch<T>) {
    if let Patch::Set(value) = patch {
        *dst = value.clone();
    }
}

fn patch_value_or<T: Clone>(patch: &Patch<T>, default: T) -> T {
    match patch {
        Patch::Set(value) => value.clone(),
        _ => default,
    }
}

fn apply_mask(state: &mut CubeState, name: &str) -> Result<(), Error> {
    if name == "oll" {
        // OLL: keep only stickers matching the U-face center color (orientation of last layer).
        let u_color = state.get(Face::U, 4).unwrap_or(Sticker::White);
        for face in Face::ALL {
            for idx in 0..9 {
                if state.get(face, idx) != Some(u_color) {
                    state.set(face, idx, Sticker::Gray);
                }
            }
        }
        return Ok(());
    }

    let keep: fn(Face, usize) -> bool = match name {
        // PLL: U face plus the top row of the four side faces.
        "pll" => |face, idx| {
            face == Face::U || (idx < 3 && matches!(face, Face::F | Face::R | Face::B | Face::L))
        },
        // F2L: D face plus the lower two rows of the four side faces.
        "f2l" => |face, idx| {
            face == Face::D || (idx >= 3 && matches!(face, Face::F | Face::R | Face::B | Face::L))
        },
        // Cross: D-face cross (center + 4 edges) and their side stickers.
        "cross" => |face, idx| match face {
            Face::D => matches!(idx, 1 | 3 | 4 | 5 | 7),
            Face::F | Face::R | Face::B | Face::L => idx == 7,
            _ => false,
        },
        other => return Err(Error::UnknownMask(other.to_string())),
    };

    for face in Face::ALL {
        for idx in 0..9 {
            if !keep(face, idx) {
                state.set(face, idx, Sticker::Gray);
            }
        }
    }
    Ok(())
}
