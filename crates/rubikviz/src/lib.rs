//! Core, I/O-independent model, rendering pipeline, and SVG backend for rubikviz.
//!
//! Stage 1 provides:
//! - face / color / sticker definitions and the 54-sticker `CubeState`
//! - solver-layout (`color_map`) conversions
//! - cubie state (`cp/co/ep/eo`) with structural and solvability validation
//! - standard and solver move notation parsing plus discrete state transitions
//! - scene data types and built-in defaults
//!
//! Stage 2 adds:
//! - lightweight 3D math (`math`) with pose/camera conversions
//! - backend-neutral 2D drawing commands (`draw`)
//! - 3D projection, BSP occlusion sorting, cut surfaces, and 2D net layout (`render`)
//!
//! Stage 3 adds:
//! - SVG serialization (`svg`)
//!
//! Stage 7 adds:
//! - CPU rasterization (`raster`, requires the `raster` feature)
//!
//! Stage 8 adds:
//! - animation interpolation timeline (`animate`)
//! - GIF / animated WebP encoding in the CLI frontend

pub mod animate;
pub mod cube;
pub mod cubie;
pub mod draw;
pub mod error;
pub mod face;
pub mod font;
pub mod math;
pub mod moves;
#[cfg(feature = "raster")]
pub mod raster;
pub mod render;
pub mod scene;
#[cfg(feature = "serde")]
pub mod spec;
pub mod svg;

pub use animate::{
    invert_animation_steps, parse_animation_steps, AnimConfig, AnimStep, AnimationTimeline, Easing,
};
pub use cube::{
    row_major_to_solver, row_major_to_solver_face, solver_to_row_major, solver_to_row_major_face,
    CubeState, ROW_MAJOR_TO_SOLVER, SOLVER_TO_ROW_MAJOR,
};
pub use cubie::CubieState;
pub use draw::{DrawCommand, DrawList, FillRule, Path, PathSegment, Point2, TextAnchor};
pub use error::Error;
pub use face::{Color, Face, Sticker};
#[cfg(feature = "text-path")]
pub use font::OutlineFont;
pub use math::{pose_to_matrix, CameraBasis, Mat3, Vec3};
pub use moves::{parse_move_token, LayerMask, MoveOp};
pub use render::{build_draw_list, build_draw_list_with_font};
#[cfg(feature = "text-path")]
pub use render::build_draw_list_with_outline_font;
#[cfg(feature = "raster")]
pub use raster::{
    rasterize_draw_list, render_png, render_rgba, Rasterizer, RgbaFrame,
};
pub use scene::{
    Annotation, ArrowDirection, Axis, Camera, LayerAngles, LayerTurn, Palette, Pose, Projection,
    Scene, Style, TextMode, View, ViewMode,
};
pub use svg::{escape_xml, render_svg, render_svg_with_font, write_svg};

#[cfg(feature = "serde")]
pub use spec::{
    apply_mask, AnimationSpec, CameraSpec, CubieSpec, LayerAnglesSpec, LayerTurnSpec, PaletteSpec,
    Patch, PoseSpec, ResolveOptions, ResolvedAnimation, SceneSpec, StateSpec, StickersSpec,
    StyleSpec, ViewSpec,
};
