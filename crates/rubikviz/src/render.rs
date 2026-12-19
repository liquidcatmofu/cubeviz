//! Scene -> 2D draw-list pipeline (stage 2).
//!
//! Implements:
//! - `CubeState -> LayerTurn -> Pose -> View` transformation order
//! - perspective / orthographic projection
//! - separation-plane BSP ordering (design.md §5)
//! - outer cubie faces, stickers, and layer cut surfaces
//! - sticker annotations (highlight / text label)
//! - 2D net layout (`ViewMode::Net2D`)

use crate::draw::{DrawCommand, DrawList, FillRule, Path, PathSegment, Point2, TextAnchor};
use crate::error::Error;
use crate::face::{Face, Sticker};
use crate::math::{CameraBasis, Mat3, Vec3};
use crate::moves::position_to_index;
use crate::scene::{
    Annotation, ArrowDirection, Axis, Camera, Palette, Projection, Scene, Style, ViewMode,
};

const ANGLE_EPS_DEG: f64 = 1e-4;

/// Per-layer angles for layer coordinate `-1`, `0`, `+1`.
fn layer_angle(neg: f64, mid: f64, pos: f64, layer: i32) -> f64 {
    match layer {
        -1 => neg,
        0 => mid,
        1 => pos,
        _ => 0.0,
    }
}

/// Normalize `delta` into `[0, 90)` and test whether it is a multiple of 90°
/// within `1e-4°`.
fn is_multiple_of_90(delta: f64) -> bool {
    let n = ((delta % 90.0) + 90.0) % 90.0;
    n <= ANGLE_EPS_DEG || (90.0 - n) <= ANGLE_EPS_DEG
}

/// 1D perspective BSP order for the three layers (`-1`, `0`, `+1`).
fn bsp_order_perspective(c: f64) -> [i8; 3] {
    if c < -0.5 {
        [1, 0, -1]
    } else if c > 0.5 {
        [-1, 0, 1]
    } else {
        [-1, 1, 0]
    }
}

/// 1D orthographic BSP order for the three layers (`-1`, `0`, `+1`).
fn bsp_order_orthographic(v: f64) -> [i8; 3] {
    if v >= 0.0 {
        [-1, 0, 1]
    } else {
        [1, 0, -1]
    }
}

fn axis_is_outer(p: [i32; 3], n: [i32; 3]) -> bool {
    p[0] * n[0] + p[1] * n[1] + p[2] * n[2] == 1
}

/// Face-local `(right, down)` tangent vectors in original cube coordinates.
fn face_tangents(face: Face) -> (Vec3, Vec3) {
    match face {
        Face::U => (Vec3::X, Vec3::Z),
        Face::D => (Vec3::X, Vec3::new(0.0, 0.0, -1.0)),
        Face::F => (Vec3::X, Vec3::new(0.0, -1.0, 0.0)),
        Face::R => (Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, -1.0, 0.0)),
        Face::B => (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
        Face::L => (Vec3::Z, Vec3::new(0.0, -1.0, 0.0)),
    }
}

fn sticker_color(sticker: Sticker, palette: &Palette) -> Option<String> {
    match sticker {
        Sticker::White => Some(palette.w.clone()),
        Sticker::Yellow => Some(palette.y.clone()),
        Sticker::Green => Some(palette.g.clone()),
        Sticker::Red => Some(palette.r.clone()),
        Sticker::Blue => Some(palette.b.clone()),
        Sticker::Orange => Some(palette.o.clone()),
        Sticker::Gray => Some(palette.gray.clone()),
        Sticker::Hidden => None,
        Sticker::Rgb(r, g, b) => Some(format!("#{r:02X}{g:02X}{b:02X}")),
    }
}

fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("white") {
        return Some((255, 255, 255));
    }
    if s.eq_ignore_ascii_case("black") {
        return Some((0, 0, 0));
    }
    let hex = s.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some((r, g, b))
        }
        6 | 8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some((r, g, b))
        }
        _ => None,
    }
}

fn label_color(sticker_fill: &str, palette: &Palette) -> String {
    if let Some((r, g, b)) = parse_hex_color(sticker_fill) {
        let lum = (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) / 255.0;
        if lum > 0.55 {
            palette.body.clone()
        } else {
            "#FFFFFF".to_string()
        }
    } else {
        palette.body.clone()
    }
}

struct Projector {
    projection: Projection,
    camera: Camera,
    basis: CameraBasis,
    focal: f64,
}

impl Projector {
    fn new(scene: &Scene, basis: CameraBasis) -> Self {
        let fov_rad = scene.view.camera.fov_deg.to_radians();
        let focal = 1.0 / (fov_rad * 0.5).tan();
        Self {
            projection: scene.view.projection,
            camera: scene.view.camera,
            basis,
            focal,
        }
    }

    /// Project a world-space point into raw camera 2D coordinates (Y down).
    fn project(&self, world: Vec3) -> Option<Point2> {
        if !world.is_finite() {
            return None;
        }
        let x = world.dot(self.basis.right);
        let y = -world.dot(self.basis.up);
        let p = match self.projection {
            Projection::Orthographic => Point2::new(x, y),
            Projection::Perspective => {
                let depth = self.camera.distance - world.dot(self.basis.toward_camera);
                if !(depth > self.camera.near) || !depth.is_finite() || !self.focal.is_finite() {
                    return None;
                }
                Point2::new(x * self.focal / depth, y * self.focal / depth)
            }
        };
        if p.x.is_finite() && p.y.is_finite() {
            Some(p)
        } else {
            None
        }
    }

    /// Strict backface test: `dot(normal, to_camera) > 0.0`.
    fn is_front_facing(&self, normal_world: Vec3, center_world: Vec3) -> bool {
        let to_camera = match self.projection {
            Projection::Orthographic => self.basis.toward_camera,
            Projection::Perspective => self.basis.eye - center_world,
        };
        normal_world.dot(to_camera) > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
struct RawRect {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl RawRect {
    fn from_points(points: &[Point2]) -> Option<Self> {
        let first = *points.first()?;
        let mut r = RawRect {
            min_x: first.x,
            min_y: first.y,
            max_x: first.x,
            max_y: first.y,
        };
        for p in &points[1..] {
            r.min_x = r.min_x.min(p.x);
            r.min_y = r.min_y.min(p.y);
            r.max_x = r.max_x.max(p.x);
            r.max_y = r.max_y.max(p.y);
        }
        Some(r)
    }
}

#[derive(Clone, Debug)]
struct RawSticker {
    path: Vec<PathSegment>,
    center: Point2,
    bounds: RawRect,
    fill: String,
    face: Face,
    index: usize,
}

#[derive(Clone, Debug)]
enum RawItem {
    /// Black cubie body face or black layer cut polygon.
    Body { points: Vec<Point2> },
    /// Projected sticker (and its annotations, applied during finalization).
    Sticker(RawSticker),
}
#[derive(Clone, Copy, Debug)]
struct VisibleSticker {
    center: Point2,
    /// Approximate projected sticker edge length in raw coordinates.
    size: f64,
}

/// Front overlay primitives (arrows & badges), drawn after the cube body/stickers.
#[derive(Clone, Debug)]
enum RawOverlayPrimitive {
    /// Open polyline stroked with a white halo + core color.
    Line {
        points: Vec<Point2>,
        color: String,
    },
    /// Filled arrowhead polygon with a thin white outline.
    Head {
        points: Vec<Point2>,
        color: String,
    },
    /// Circular label badge attached to an arrow (e.g. step order `"1"`, `"2"`).
    Badge {
        center: Point2,
        radius: f64,
        text: String,
        color: String,
    },
}

fn raw_point_sub(a: Point2, b: Point2) -> Point2 {
    Point2::new(a.x - b.x, a.y - b.y)
}

fn raw_point_unit(v: Point2) -> Option<Point2> {
    let len = (v.x * v.x + v.y * v.y).sqrt();
    if len > 1e-12 && len.is_finite() {
        Some(Point2::new(v.x / len, v.y / len))
    } else {
        None
    }
}

fn raw_point_scale(v: Point2, s: f64) -> Point2 {
    Point2::new(v.x * s, v.y * s)
}

/// Build a closed path from a 4-corner polygon, rounding corners with
/// quadratic Bezier (`Q`) segments when `radius > 0`.
fn rounded_polygon_path(corners: &[Point2; 4], radius: f64) -> Vec<PathSegment> {
    let r = if radius.is_finite() && radius > 0.0 {
        radius
    } else {
        0.0
    };
    if r <= 1e-12 {
        return vec![
            PathSegment::MoveTo(corners[0]),
            PathSegment::LineTo(corners[1]),
            PathSegment::LineTo(corners[2]),
            PathSegment::LineTo(corners[3]),
            PathSegment::Close,
        ];
    }

    let mut starts = [Point2::default(); 4];
    let mut ends = [Point2::default(); 4];
    for i in 0..4 {
        let corner = corners[i];
        let prev = corners[(i + 3) % 4];
        let next = corners[(i + 1) % 4];
        let in_vec = raw_point_sub(prev, corner);
        let out_vec = raw_point_sub(next, corner);
        let in_len = (in_vec.x * in_vec.x + in_vec.y * in_vec.y).sqrt();
        let out_len = (out_vec.x * out_vec.x + out_vec.y * out_vec.y).sqrt();
        let in_trim = r.min(in_len * 0.49);
        let out_trim = r.min(out_len * 0.49);
        starts[i] = match raw_point_unit(in_vec) {
            Some(u) => {
                let p = raw_point_scale(u, in_trim);
                Point2::new(corner.x + p.x, corner.y + p.y)
            }
            None => corner,
        };
        ends[i] = match raw_point_unit(out_vec) {
            Some(u) => {
                let p = raw_point_scale(u, out_trim);
                Point2::new(corner.x + p.x, corner.y + p.y)
            }
            None => corner,
        };
    }

    let mut segs = Vec::with_capacity(9);
    segs.push(PathSegment::MoveTo(starts[0]));
    for i in 0..4 {
        segs.push(PathSegment::QuadTo {
            ctrl: corners[i],
            to: ends[i],
        });
        if i < 3 {
            segs.push(PathSegment::LineTo(starts[i + 1]));
        }
    }
    segs.push(PathSegment::Close);
    segs
}

fn make_raw_sticker(
    corners: [Point2; 4],
    center: Point2,
    corner_radius: f64,
    sticker_half: f64,
    fill: String,
    face: Face,
    index: usize,
) -> RawSticker {
    let bounds = RawRect::from_points(&corners).unwrap_or(RawRect {
        min_x: center.x,
        min_y: center.y,
        max_x: center.x,
        max_y: center.y,
    });
    let side_world = 2.0 * sticker_half;
    let avg_edge = if side_world > 1e-12 {
        let mut total = 0.0;
        for i in 0..4 {
            total += corners[i].distance(corners[(i + 1) % 4]);
        }
        let avg = total / 4.0;
        let r_world = corner_radius.min(sticker_half).max(0.0);
        avg * (r_world / side_world)
    } else {
        0.0
    };
    let path = rounded_polygon_path(&corners, avg_edge);
    RawSticker {
        path,
        center,
        bounds,
        fill,
        face,
        index,
    }
}

fn project_corners<const N: usize>(
    projector: &Projector,
    points: &[Vec3; N],
) -> Option<[Point2; N]> {
    let mut out = [Point2::default(); N];
    for (i, &p) in points.iter().enumerate() {
        out[i] = projector.project(p)?;
    }
    Some(out)
}

const ARROW_DARK: &str = "#111111";
const ARROW_LIGHT: &str = "#FFFFFF";

const NET_PLACEMENTS: [(Face, f64, f64); 6] = [
    (Face::U, 1.0, 0.0),
    (Face::L, 0.0, 1.0),
    (Face::F, 1.0, 1.0),
    (Face::R, 2.0, 1.0),
    (Face::B, 3.0, 1.0),
    (Face::D, 1.0, 2.0),
];

fn net_face_center(face: Face) -> Point2 {
    for &(f, gx, gy) in &NET_PLACEMENTS {
        if f == face {
            return Point2::new(gx * 3.0 + 1.5, gy * 3.0 + 1.5);
        }
    }
    Point2::default()
}

fn point_is_finite(p: Point2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn points_all_finite(points: &[Point2]) -> bool {
    points.iter().all(|&p| point_is_finite(p))
}

fn avg_edge_length(pts: &[Point2; 4]) -> f64 {
    let mut total = 0.0;
    for i in 0..4 {
        total += pts[i].distance(pts[(i + 1) % 4]);
    }
    total / 4.0
}

/// Build a replacement arrow between two visible sticker centers. Both ends
/// are trimmed inward so the arrow does not cover the sticker centers.
fn build_sticker_arrow(
    from: &VisibleSticker,
    to: &VisibleSticker,
    color: Option<&str>,
    overlays: &mut Vec<RawOverlayPrimitive>,
) {
    let color = color.unwrap_or(ARROW_DARK).to_string();
    let dx = to.center.x - from.center.x;
    let dy = to.center.y - from.center.y;
    let len = (dx * dx + dy * dy).sqrt();
    if !len.is_finite() || len <= 1e-9 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;

    let trim_from = (0.28 * from.size).min(len * 0.35);
    let trim_to = (0.28 * to.size).min(len * 0.35);
    let start = Point2::new(
        from.center.x + ux * trim_from,
        from.center.y + uy * trim_from,
    );
    let end = Point2::new(
        to.center.x - ux * trim_to,
        to.center.y - uy * trim_to,
    );
    let remaining = start.distance(end);
    if !remaining.is_finite() || remaining <= 1e-9 {
        return;
    }

    let head_len = (0.30 * to.size).min(remaining * 0.50);
    let head_half = head_len * 0.52;
    if !head_len.is_finite() || head_len <= 1e-9 {
        return;
    }
    let base = Point2::new(end.x - ux * head_len, end.y - uy * head_len);
    let perp_x = -uy;
    let perp_y = ux;

    let head = vec![
        end,
        Point2::new(base.x + perp_x * head_half, base.y + perp_y * head_half),
        Point2::new(base.x - perp_x * head_half, base.y - perp_y * head_half),
    ];
    if !point_is_finite(start) || !points_all_finite(&head) {
        return;
    }
    if start.distance(base) > 1e-9 {
        overlays.push(RawOverlayPrimitive::Line {
            points: vec![start, base],
            color: color.clone(),
        });
    }
    overlays.push(RawOverlayPrimitive::Head {
        points: head,
        color,
    });
}

/// Arc start/end angles (degrees) around a face as seen from outside.
/// Increasing angle goes `right (+u) -> down (+v)`, i.e. clockwise on screen.
/// The sweep literally matches the actual rotation angle: +90°, -90°, or 180°.
fn face_arrow_angles(direction: ArrowDirection) -> (f64, f64) {
    match direction {
        ArrowDirection::Cw => (-135.0, -45.0),
        ArrowDirection::Ccw => (-45.0, -135.0),
        ArrowDirection::Half => (-180.0, 0.0),
    }
}

fn build_face_arrow_3d(
    face: Face,
    direction: ArrowDirection,
    label: Option<&str>,
    color: Option<&str>,
    pose: &Mat3,
    projector: &Projector,
    overlays: &mut Vec<RawOverlayPrimitive>,
) {
    let color = color.unwrap_or(ARROW_DARK).to_string();
    let n_local = Vec3::from_array(face.normal().map(|v| v as f64));
    let n_world = pose.mul_vec(n_local);
    let face_center_world = pose.mul_vec(n_local.scale(1.5));
    if !projector.is_front_facing(n_world, face_center_world) {
        return;
    }

    let (u_local, v_local) = face_tangents(face);
    let u_world = pose.mul_vec(u_local);
    let v_world = pose.mul_vec(v_local);
    // Lift the arc slightly off the face along the outward normal.
    let center_world = face_center_world + n_world.scale(0.2);
    let radius = 1.15;
    let head_len = 0.34;
    let head_half = 0.19;

    let (start_deg, end_deg) = face_arrow_angles(direction);
    let start_rad = start_deg.to_radians();
    let end_rad = end_deg.to_radians();
    let sweep = end_rad - start_rad;
    let segments = if direction == ArrowDirection::Half {
        28usize
    } else {
        18usize
    };

    let mut line_points = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let theta = start_rad + sweep * t;
        let radial = u_world.scale(theta.cos()) + v_world.scale(theta.sin());
        let world = center_world + radial.scale(radius);
        let Some(p) = projector.project(world) else {
            return;
        };
        if !point_is_finite(p) {
            return;
        }
        line_points.push(p);
    }

    let radial = u_world.scale(end_rad.cos()) + v_world.scale(end_rad.sin());
    let deriv = u_world.scale(-end_rad.sin()) + v_world.scale(end_rad.cos());
    let sign = if sweep >= 0.0 { 1.0 } else { -1.0 };
    let tangent = deriv.scale(sign).normalized();
    let tip_world = center_world + radial.scale(radius);
    let base_world = tip_world - tangent.scale(head_len);
    let b1_world = base_world + radial.scale(head_half);
    let b2_world = base_world - radial.scale(head_half);

    let (Some(tip), Some(b1), Some(b2)) = (
        projector.project(tip_world),
        projector.project(b1_world),
        projector.project(b2_world),
    ) else {
        return;
    };
    let head = vec![tip, b1, b2];
    if !points_all_finite(&head) {
        return;
    }
    overlays.push(RawOverlayPrimitive::Line {
        points: line_points,
        color: color.clone(),
    });
    overlays.push(RawOverlayPrimitive::Head {
        points: head,
        color: color.clone(),
    });

    if let Some(text) = label {
        let mid_rad = 0.5 * (start_rad + end_rad);
        let mid_radial = u_world.scale(mid_rad.cos()) + v_world.scale(mid_rad.sin());
        let badge_world = center_world + mid_radial.scale(radius + 0.34);
        let ref_world = badge_world + u_world.scale(0.24);
        if let (Some(badge_center), Some(ref_pt)) =
            (projector.project(badge_world), projector.project(ref_world))
        {
            let badge_r = badge_center.distance(ref_pt).max(1e-4);
            if point_is_finite(badge_center) && badge_r.is_finite() {
                overlays.push(RawOverlayPrimitive::Badge {
                    center: badge_center,
                    radius: badge_r,
                    text: text.to_string(),
                    color,
                });
            }
        }
    }
}

fn build_face_arrow_net(
    face: Face,
    direction: ArrowDirection,
    label: Option<&str>,
    color: Option<&str>,
    overlays: &mut Vec<RawOverlayPrimitive>,
) {
    let color = color.unwrap_or(ARROW_DARK).to_string();
    let center = net_face_center(face);
    let radius = 1.15;
    let head_len = 0.34;
    let head_half = 0.19;
    let (start_deg, end_deg) = face_arrow_angles(direction);
    let start_rad = start_deg.to_radians();
    let end_rad = end_deg.to_radians();
    let sweep = end_rad - start_rad;
    let segments = if direction == ArrowDirection::Half {
        28usize
    } else {
        18usize
    };

    let mut line_points = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let theta = start_rad + sweep * t;
        line_points.push(Point2::new(
            center.x + theta.cos() * radius,
            center.y + theta.sin() * radius,
        ));
    }

    let radial = Point2::new(end_rad.cos(), end_rad.sin());
    let deriv = Point2::new(-end_rad.sin(), end_rad.cos());
    let sign = if sweep >= 0.0 { 1.0 } else { -1.0 };
    let tangent = match raw_point_unit(raw_point_scale(deriv, sign)) {
        Some(t) => t,
        None => return,
    };
    let tip = Point2::new(
        center.x + radial.x * radius,
        center.y + radial.y * radius,
    );
    let base = raw_point_sub(tip, raw_point_scale(tangent, head_len));
    let b1 = raw_point_sub(base, raw_point_scale(radial, -head_half));
    let b2 = raw_point_sub(base, raw_point_scale(radial, head_half));
    let head = vec![tip, b1, b2];
    if !points_all_finite(&line_points) || !points_all_finite(&head) {
        return;
    }
    overlays.push(RawOverlayPrimitive::Line {
        points: line_points,
        color: color.clone(),
    });
    overlays.push(RawOverlayPrimitive::Head {
        points: head,
        color: color.clone(),
    });

    if let Some(text) = label {
        let mid_rad = 0.5 * (start_rad + end_rad);
        let badge_center = Point2::new(
            center.x + mid_rad.cos() * (radius + 0.34),
            center.y + mid_rad.sin() * (radius + 0.34),
        );
        overlays.push(RawOverlayPrimitive::Badge {
            center: badge_center,
            radius: 0.24,
            text: text.to_string(),
            color,
        });
    }
}

fn build_annotation_overlays(
    scene: &Scene,
    visible: &[[Option<VisibleSticker>; 9]; 6],
    face_arrows: impl FnMut(
        Face,
        ArrowDirection,
        Option<&str>,
        Option<&str>,
        &mut Vec<RawOverlayPrimitive>,
    ),
) -> Vec<RawOverlayPrimitive> {
    let mut face_arrow_fn = face_arrows;
    let mut overlays = Vec::new();
    for annotation in &scene.annotations {
        match annotation {
            Annotation::StickerArrow { from, to, color } => {
                let from_visible = visible
                    .get(from.0.index())
                    .and_then(|face| face.get(from.1 as usize))
                    .and_then(|v| *v);
                let to_visible = visible
                    .get(to.0.index())
                    .and_then(|face| face.get(to.1 as usize))
                    .and_then(|v| *v);
                if let (Some(a), Some(b)) = (from_visible, to_visible) {
                    build_sticker_arrow(&a, &b, color.as_deref(), &mut overlays);
                }
            }
            Annotation::FaceArrow {
                face,
                direction,
                label,
                color,
            } => {
                face_arrow_fn(
                    *face,
                    *direction,
                    label.as_deref(),
                    color.as_deref(),
                    &mut overlays,
                );
            }
            Annotation::Label { .. } | Annotation::Highlight { .. } => {}
        }
    }
    overlays
}

fn build_3d_items(scene: &Scene) -> Result<(Vec<RawItem>, Vec<RawOverlayPrimitive>), Error> {
    let pose = Mat3::from_pose(&scene.pose)?;
    let camera = scene.view.camera;
    let basis = camera.basis();
    let projector = Projector::new(scene, basis);
    let projection = scene.view.projection;

    let axis = scene.layer_turn.map(|t| t.axis).unwrap_or(Axis::Y);
    let angles = scene.layer_turn.map(|t| t.angles_deg).unwrap_or_default();

    let pose_t = pose.transpose();
    let cam_local = pose_t.mul_vec(basis.eye);
    let v_local = pose_t.mul_vec(basis.toward_camera);

    let layer_order = match projection {
        Projection::Perspective => bsp_order_perspective(cam_local.component(axis)),
        Projection::Orthographic => bsp_order_orthographic(v_local.component(axis)),
    };

    let remaining: [Axis; 2] = match axis {
        Axis::X => [Axis::Y, Axis::Z],
        Axis::Y => [Axis::X, Axis::Z],
        Axis::Z => [Axis::X, Axis::Y],
    };
    let axis_vec = Vec3::axis(axis);
    let mut items = Vec::new();
    let mut visible: [[Option<VisibleSticker>; 9]; 6] = [[None; 9]; 6];

    for &layer in &layer_order {
        let layer = layer as i32;
        let theta = layer_angle(angles.neg, angles.mid, angles.pos, layer);
        let rot = Mat3::from_axis_angle_deg(axis_vec, theta);
        let rot_t = rot.transpose();

        // Order the 9 cubies within this layer using the remaining two axes.
        let (order0, order1) = match projection {
            Projection::Perspective => {
                let cam_layer = rot_t.mul_vec(cam_local);
                (
                    bsp_order_perspective(cam_layer.component(remaining[0])),
                    bsp_order_perspective(cam_layer.component(remaining[1])),
                )
            }
            Projection::Orthographic => {
                let v_layer = rot_t.mul_vec(v_local);
                (
                    bsp_order_orthographic(v_layer.component(remaining[0])),
                    bsp_order_orthographic(v_layer.component(remaining[1])),
                )
            }
        };

        for &c0 in &order0 {
            for &c1 in &order1 {
                let mut p = [0i32; 3];
                p[axis.index()] = layer;
                p[remaining[0].index()] = c0 as i32;
                p[remaining[1].index()] = c1 as i32;
                let p_f = Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64);

                for face in Face::ALL {
                    let n_i = face.normal();
                    if !axis_is_outer(p, n_i) {
                        continue;
                    }
                    let n_f = Vec3::new(n_i[0] as f64, n_i[1] as f64, n_i[2] as f64);
                    let (u_local, v_local_face) = face_tangents(face);
                    let center_local = p_f + n_f.scale(0.5);

                    let center_rot = rot.mul_vec(center_local);
                    let n_rot = rot.mul_vec(n_f);
                    let u_rot = rot.mul_vec(u_local);
                    let v_rot = rot.mul_vec(v_local_face);

                    let center_world = pose.mul_vec(center_rot);
                    let n_world = pose.mul_vec(n_rot);
                    let u_world = pose.mul_vec(u_rot);
                    let v_world = pose.mul_vec(v_rot);

                    if !projector.is_front_facing(n_world, center_world) {
                        continue;
                    }

                    // Body face polygon (outer shell face of the cubie).
                    let body_half = 0.5;
                    let body_world = [
                        center_world + u_world * -body_half + v_world * -body_half,
                        center_world + u_world * body_half + v_world * -body_half,
                        center_world + u_world * body_half + v_world * body_half,
                        center_world + u_world * -body_half + v_world * body_half,
                    ];
                    let Some(body_pts) = project_corners(&projector, &body_world) else {
                        continue;
                    };
                    items.push(RawItem::Body {
                        points: body_pts.to_vec(),
                    });

                    let index = position_to_index(face, p);
                    let sticker = scene.state.get(face, index).unwrap_or(Sticker::Hidden);

                    let sticker_half = 0.5 - scene.style.sticker_gap;
                    let sticker_world = [
                        center_world + u_world * -sticker_half + v_world * -sticker_half,
                        center_world + u_world * sticker_half + v_world * -sticker_half,
                        center_world + u_world * sticker_half + v_world * sticker_half,
                        center_world + u_world * -sticker_half + v_world * sticker_half,
                    ];
                    let Some(sticker_pts) = project_corners(&projector, &sticker_world) else {
                        continue;
                    };
                    let center_raw = projector.project(center_world).unwrap_or_else(|| {
                        Point2::new(
                            (sticker_pts[0].x + sticker_pts[2].x) * 0.5,
                            (sticker_pts[0].y + sticker_pts[2].y) * 0.5,
                        )
                    });
                    if points_all_finite(&sticker_pts) && point_is_finite(center_raw) {
                        if let Some(slot) = visible[face.index()].get_mut(index) {
                            *slot = Some(VisibleSticker {
                                center: center_raw,
                                size: avg_edge_length(&sticker_pts),
                            });
                        }
                    }
                    let Some(fill) = sticker_color(sticker, &scene.style.palette) else {
                        continue;
                    };
                    let raw_sticker = make_raw_sticker(
                        sticker_pts,
                        center_raw,
                        scene.style.corner_radius,
                        sticker_half,
                        fill,
                        face,
                        index,
                    );
                    items.push(RawItem::Sticker(raw_sticker));
                }
            }
        }

        // Cut surfaces on separation planes adjacent to this layer.
        for side in [-1i32, 1i32] {
            let neighbor = layer + side;
            if !(-1..=1).contains(&neighbor) {
                continue;
            }
            let neighbor_theta = layer_angle(angles.neg, angles.mid, angles.pos, neighbor);
            let delta = theta - neighbor_theta;
            if is_multiple_of_90(delta) {
                continue;
            }

            let boundary = layer as f64 + 0.5 * side as f64;
            let normal_local = axis_vec.scale(side as f64);
            let normal_rot = rot.mul_vec(normal_local);
            let normal_world = pose.mul_vec(normal_rot);
            let center_world = pose.mul_vec(rot.mul_vec(axis_vec.scale(boundary)));
            if !projector.is_front_facing(normal_world, center_world) {
                continue;
            }

            let mut corners_local = [Vec3::ZERO; 4];
            let quad_uv = [(-1.5, -1.5), (1.5, -1.5), (1.5, 1.5), (-1.5, 1.5)];
            for (i, &(ca, cb)) in quad_uv.iter().enumerate() {
                let mut coords = [0.0f64; 3];
                coords[axis.index()] = boundary;
                coords[remaining[0].index()] = ca;
                coords[remaining[1].index()] = cb;
                corners_local[i] = Vec3::from_array(coords);
            }
            let corners_world = corners_local.map(|c| pose.mul_vec(rot.mul_vec(c)));
            let Some(cut_pts) = project_corners(&projector, &corners_world) else {
                continue;
            };
            items.push(RawItem::Body {
                points: cut_pts.to_vec(),
            });
        }
    }

    let overlays = build_annotation_overlays(
        scene,
        &visible,
        |face, direction, label, color, overlays| {
            build_face_arrow_3d(face, direction, label, color, &pose, &projector, overlays);
        },
    );
    Ok((items, overlays))
}

fn build_net_items(scene: &Scene) -> (Vec<RawItem>, Vec<RawOverlayPrimitive>) {
    // 4 x 3 grid (in face units); each face is 3 x 3 cubies.
    let mut body_items = Vec::new();
    let mut sticker_items = Vec::new();
    let mut visible: [[Option<VisibleSticker>; 9]; 6] = [[None; 9]; 6];
    let gap = scene.style.sticker_gap;
    let sticker_half = 0.5 - gap;

    for (face, gx, gy) in NET_PLACEMENTS {
        for index in 0..9usize {
            let r = (index / 3) as f64;
            let c = (index % 3) as f64;
            let center = Point2::new(gx * 3.0 + c + 0.5, gy * 3.0 + r + 0.5);
            visible[face.index()][index] = Some(VisibleSticker {
                center,
                size: (2.0 * sticker_half).max(0.1),
            });
        }
        for index in 0..9usize {
            let r = (index / 3) as f64;
            let c = (index % 3) as f64;
            let x = gx * 3.0 + c;
            let y = gy * 3.0 + r;
            let body = [
                Point2::new(x, y),
                Point2::new(x + 1.0, y),
                Point2::new(x + 1.0, y + 1.0),
                Point2::new(x, y + 1.0),
            ];
            body_items.push(RawItem::Body {
                points: body.to_vec(),
            });

            let sticker = scene.state.get(face, index).unwrap_or(Sticker::Hidden);
            let Some(fill) = sticker_color(sticker, &scene.style.palette) else {
                continue;
            };
            let cx = x + 0.5;
            let cy = y + 0.5;
            let corners = [
                Point2::new(cx - sticker_half, cy - sticker_half),
                Point2::new(cx + sticker_half, cy - sticker_half),
                Point2::new(cx + sticker_half, cy + sticker_half),
                Point2::new(cx - sticker_half, cy + sticker_half),
            ];
            let raw_sticker = make_raw_sticker(
                corners,
                Point2::new(cx, cy),
                scene.style.corner_radius,
                sticker_half,
                fill,
                face,
                index,
            );
            sticker_items.push(RawItem::Sticker(raw_sticker));
        }
    }

    body_items.extend(sticker_items);
    let overlays = build_annotation_overlays(
        scene,
        &visible,
        |face, direction, label, color, overlays| {
            build_face_arrow_net(face, direction, label, color, overlays);
        },
    );
    (body_items, overlays)
}

#[derive(Clone, Copy, Debug)]
struct FitTransform {
    scale: f64,
    tx: f64,
    ty: f64,
}

impl FitTransform {
    fn apply(&self, p: Point2) -> Point2 {
        let x = p.x * self.scale + self.tx;
        let y = p.y * self.scale + self.ty;
        Point2::new(
            if x.is_finite() { x } else { 0.0 },
            if y.is_finite() { y } else { 0.0 },
        )
    }
}

fn path_points(path: &[PathSegment]) -> Vec<Point2> {
    let mut pts = Vec::new();
    for seg in path {
        match *seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => pts.push(p),
            PathSegment::QuadTo { ctrl, to } => {
                pts.push(ctrl);
                pts.push(to);
            }
            PathSegment::CubicTo { c1, c2, to } => {
                pts.push(c1);
                pts.push(c2);
                pts.push(to);
            }
            PathSegment::Close => {}
        }
    }
    pts
}

fn fit_items(
    scene: &Scene,
    items: &[RawItem],
    overlays: &[RawOverlayPrimitive],
    width: f64,
    height: f64,
    min_pad: f64,
) -> FitTransform {
    let bounds = match scene.view.mode {
        ViewMode::ThreeD => {
            // Rotation-invariant bounding sphere of the 3x3x3 cube (half-diagonal = sqrt(3 * 1.5^2) ≈ 2.598)
            // so the cube never shifts or "breathes" during partial rotations or pose changes.
            const CUBE_BOUNDING_RADIUS: f64 = 2.60;
            let mut half_extent = match scene.view.projection {
                Projection::Orthographic => CUBE_BOUNDING_RADIUS,
                Projection::Perspective => {
                    let fov_rad = scene.view.camera.fov_deg.to_radians();
                    let focal = 1.0 / (fov_rad * 0.5).tan();
                    let d = scene.view.camera.distance;
                    if d > CUBE_BOUNDING_RADIUS + 1e-6 {
                        focal * CUBE_BOUNDING_RADIUS / (d * d - CUBE_BOUNDING_RADIUS * CUBE_BOUNDING_RADIUS).sqrt()
                    } else {
                        // Camera is inside or on the bounding sphere; fall back to actual projected points.
                        0.0
                    }
                }
            };

            if half_extent > 0.0 && half_extent.is_finite() {
                // Expand symmetrically if overlays (e.g. face arrow badges) extend beyond the sphere.
                for overlay in overlays {
                    match overlay {
                        RawOverlayPrimitive::Line { points, .. }
                        | RawOverlayPrimitive::Head { points, .. } => {
                            for p in points {
                                if p.x.is_finite() && p.y.is_finite() {
                                    half_extent = half_extent.max(p.x.abs()).max(p.y.abs());
                                }
                            }
                        }
                        RawOverlayPrimitive::Badge { center, radius, .. } => {
                            if center.x.is_finite() && center.y.is_finite() && radius.is_finite() {
                                half_extent = half_extent
                                    .max(center.x.abs() + *radius)
                                    .max(center.y.abs() + *radius);
                            }
                        }
                    }
                }
                RawRect {
                    min_x: -half_extent,
                    min_y: -half_extent,
                    max_x: half_extent,
                    max_y: half_extent,
                }
            } else {
                let mut all_points: Vec<Point2> = Vec::new();
                collect_all_points(items, overlays, &mut all_points);
                match RawRect::from_points(&all_points) {
                    Some(b) => b,
                    None => {
                        return FitTransform {
                            scale: 1.0,
                            tx: width * 0.5,
                            ty: height * 0.5,
                        };
                    }
                }
            }
        }
        ViewMode::Net2D => {
            let mut all_points: Vec<Point2> = Vec::new();
            collect_all_points(items, overlays, &mut all_points);
            match RawRect::from_points(&all_points) {
                Some(b) => b,
                None => {
                    return FitTransform {
                        scale: 1.0,
                        tx: width * 0.5,
                        ty: height * 0.5,
                    };
                }
            }
        }
    };

    let pad = (0.05 * width.min(height)).max(min_pad);
    let avail_w = (width - 2.0 * pad).max(width * 0.1);
    let avail_h = (height - 2.0 * pad).max(height * 0.1);
    let bw = bounds.max_x - bounds.min_x;
    let bh = bounds.max_y - bounds.min_y;
    let sx = if bw > 1e-12 {
        avail_w / bw
    } else {
        f64::INFINITY
    };
    let sy = if bh > 1e-12 {
        avail_h / bh
    } else {
        f64::INFINITY
    };
    let mut scale = sx.min(sy);
    if !scale.is_finite() || scale <= 0.0 {
        scale = 1.0;
    }
    let cx = (bounds.min_x + bounds.max_x) * 0.5;
    let cy = (bounds.min_y + bounds.max_y) * 0.5;
    let tx = width * 0.5 - cx * scale;
    let ty = height * 0.5 - cy * scale;
    FitTransform {
        scale,
        tx: if tx.is_finite() { tx } else { 0.0 },
        ty: if ty.is_finite() { ty } else { 0.0 },
    }
}

fn collect_all_points(
    items: &[RawItem],
    overlays: &[RawOverlayPrimitive],
    all_points: &mut Vec<Point2>,
) {
    for item in items {
        match item {
            RawItem::Body { points } => all_points.extend_from_slice(points),
            RawItem::Sticker(st) => {
                all_points.extend(path_points(&st.path));
                all_points.push(st.center);
            }
        }
    }
    for overlay in overlays {
        match overlay {
            RawOverlayPrimitive::Line { points, .. } | RawOverlayPrimitive::Head { points, .. } => {
                all_points.extend_from_slice(points);
            }
            RawOverlayPrimitive::Badge { center, radius, .. } => {
                all_points.push(Point2::new(center.x - *radius, center.y - *radius));
                all_points.push(Point2::new(center.x + *radius, center.y + *radius));
            }
        }
    }
}

fn transform_path(path: &[PathSegment], fit: FitTransform) -> Path {
    let segments = path
        .iter()
        .map(|seg| match *seg {
            PathSegment::MoveTo(p) => PathSegment::MoveTo(fit.apply(p)),
            PathSegment::LineTo(p) => PathSegment::LineTo(fit.apply(p)),
            PathSegment::QuadTo { ctrl, to } => PathSegment::QuadTo {
                ctrl: fit.apply(ctrl),
                to: fit.apply(to),
            },
            PathSegment::CubicTo { c1, c2, to } => PathSegment::CubicTo {
                c1: fit.apply(c1),
                c2: fit.apply(c2),
                to: fit.apply(to),
            },
            PathSegment::Close => PathSegment::Close,
        })
        .collect();
    Path::new(segments)
}

fn finish_draw_list(
    scene: &Scene,
    items: &[RawItem],
    overlays: &[RawOverlayPrimitive],
) -> DrawList {
    let style: &Style = &scene.style;
    let palette = &style.palette;
    let body_fill = palette.body.clone();
    let body_stroke_width = (style.stroke_width * 0.25).max(0.5);
    let outline_width = style.stroke_width * 0.5;
    let highlight_width = (style.stroke_width * 1.5).max(1.0);
    let fit = fit_items(scene, items, overlays, style.width, style.height, highlight_width);
    let mut draw = DrawList::new(style.width, style.height, style.background.clone());

    for item in items {
        match item {
            RawItem::Body { points } => {
                let mapped: Vec<Point2> = points.iter().map(|&p| fit.apply(p)).collect();
                draw.commands.push(DrawCommand::Polygon {
                    points: mapped,
                    fill: Some(body_fill.clone()),
                    stroke: Some(body_fill.clone()),
                    stroke_width: body_stroke_width,
                });
            }
            RawItem::Sticker(st) => {
                let path = transform_path(&st.path, fit);
                draw.commands.push(DrawCommand::Path {
                    path: path.clone(),
                    fill: Some(st.fill.clone()),
                    stroke: None,
                    stroke_width: 0.0,
                    fill_rule: FillRule::NonZero,
                });
                if outline_width > 0.0 {
                    draw.commands.push(DrawCommand::Path {
                        path: path.clone(),
                        fill: None,
                        stroke: Some(body_fill.clone()),
                        stroke_width: outline_width,
                        fill_rule: FillRule::NonZero,
                    });
                }

                for ann in &scene.annotations {
                    match ann {
                        Annotation::Highlight { face, index, color }
                            if *face == st.face && *index as usize == st.index =>
                        {
                            draw.commands.push(DrawCommand::Path {
                                path: path.clone(),
                                fill: None,
                                stroke: Some(color.clone()),
                                stroke_width: highlight_width,
                                fill_rule: FillRule::NonZero,
                            });
                        }
                        Annotation::Label { face, index, text }
                            if *face == st.face && *index as usize == st.index =>
                        {
                            let center = fit.apply(st.center);
                            let w = (st.bounds.max_x - st.bounds.min_x) * fit.scale.abs();
                            let h = (st.bounds.max_y - st.bounds.min_y) * fit.scale.abs();
                            let font_size = (0.55 * w.min(h)).max(1.0);
                            draw.commands.push(DrawCommand::Text {
                                x: center.x,
                                y: center.y,
                                text: text.clone(),
                                font_size,
                                fill: label_color(&st.fill, palette),
                                font_family: style.font_family.clone(),
                                anchor: TextAnchor::Middle,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // Front overlay layer: arrows are drawn after every cube/sticker/body item.
    let arrow_width = (style.stroke_width * 1.1).max(1.5);
    let halo_width = arrow_width + 2.0;
    let head_outline = (arrow_width * 1.2).max(1.5);
    for overlay in overlays {
        match overlay {
            RawOverlayPrimitive::Line { points, color } => {
                if points.len() < 2 {
                    continue;
                }
                let segments: Vec<PathSegment> = points
                    .iter()
                    .enumerate()
                    .map(|(i, &p)| {
                        if i == 0 {
                            PathSegment::MoveTo(fit.apply(p))
                        } else {
                            PathSegment::LineTo(fit.apply(p))
                        }
                    })
                    .collect();
                let path = Path::new(segments);
                draw.commands.push(DrawCommand::Path {
                    path: path.clone(),
                    fill: None,
                    stroke: Some(ARROW_LIGHT.to_string()),
                    stroke_width: halo_width,
                    fill_rule: FillRule::NonZero,
                });
                draw.commands.push(DrawCommand::Path {
                    path,
                    fill: None,
                    stroke: Some(color.clone()),
                    stroke_width: arrow_width,
                    fill_rule: FillRule::NonZero,
                });
            }
            RawOverlayPrimitive::Head { points, color } => {
                if points.len() < 3 {
                    continue;
                }
                draw.commands.push(DrawCommand::Polygon {
                    points: points.iter().map(|&p| fit.apply(p)).collect(),
                    fill: Some(color.clone()),
                    stroke: Some(ARROW_LIGHT.to_string()),
                    stroke_width: head_outline,
                });
            }
            RawOverlayPrimitive::Badge {
                center,
                radius,
                text,
                color,
            } => {
                let c = fit.apply(*center);
                let r = (*radius * fit.scale.abs()).max(8.0);
                let circle: Vec<Point2> = (0..24)
                    .map(|i| {
                        let theta = (i as f64 / 24.0) * std::f64::consts::TAU;
                        Point2::new(c.x + r * theta.cos(), c.y + r * theta.sin())
                    })
                    .collect();
                draw.commands.push(DrawCommand::Polygon {
                    points: circle,
                    fill: Some(color.clone()),
                    stroke: Some(ARROW_LIGHT.to_string()),
                    stroke_width: 1.5,
                });
                draw.commands.push(DrawCommand::Text {
                    x: c.x,
                    y: c.y,
                    text: text.clone(),
                    font_size: (r * 1.15).max(8.0),
                    fill: label_color(color, palette),
                    font_family: style.font_family.clone(),
                    anchor: TextAnchor::Middle,
                });
            }
        }
    }

    draw
}

/// Build the backend-neutral 2D draw list for a scene.
///
/// `scene.validate()` is always run first.  For `text_mode = "path"` this is
/// equivalent to calling [`build_draw_list_with_font`] with no font bytes,
/// which returns a clear error.
pub fn build_draw_list(scene: &Scene) -> Result<DrawList, Error> {
    build_draw_list_with_font(scene, None)
}

/// Build the backend-neutral 2D draw list with optional font bytes for
/// `style.text_mode == TextMode::Path`.
pub fn build_draw_list_with_font(
    scene: &Scene,
    font_bytes: Option<&[u8]>,
) -> Result<DrawList, Error> {
    scene.validate()?;
    let (items, overlays) = match scene.view.mode {
        ViewMode::ThreeD => build_3d_items(scene)?,
        ViewMode::Net2D => build_net_items(scene),
    };
    let mut draw = finish_draw_list(scene, &items, &overlays);
    crate::font::convert_text_commands(&mut draw, scene, font_bytes)?;
    Ok(draw)
}

/// Build the backend-neutral 2D draw list using a pre-parsed [`OutlineFont`]
/// to avoid re-parsing font bytes across frames in animations or real-time rendering.
#[cfg(feature = "text-path")]
pub fn build_draw_list_with_outline_font(
    scene: &Scene,
    outline_font: Option<&crate::font::OutlineFont<'_>>,
) -> Result<DrawList, Error> {
    scene.validate()?;
    let (items, overlays) = match scene.view.mode {
        ViewMode::ThreeD => build_3d_items(scene)?,
        ViewMode::Net2D => build_net_items(scene),
    };
    let mut draw = finish_draw_list(scene, &items, &overlays);
    crate::font::convert_text_commands_with_outline_font(&mut draw, scene, outline_font)?;
    Ok(draw)
}

/// Convenience helper returning whether a relative layer delta generates a
/// cut surface (exposed for tests / diagnostics).
pub fn layer_delta_has_cut(delta_deg: f64) -> bool {
    !is_multiple_of_90(delta_deg)
}

/// Convenience helper: 1D perspective BSP layer order.
pub fn bsp_layer_order_perspective(c: f64) -> [i8; 3] {
    bsp_order_perspective(c)
}

/// Convenience helper: 1D orthographic BSP layer order.
pub fn bsp_layer_order_orthographic(v: f64) -> [i8; 3] {
    bsp_order_orthographic(v)
}
