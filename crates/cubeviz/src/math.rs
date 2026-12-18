//! Small self-contained 3D math used by the renderer.
//!
//! The crate deliberately avoids external math dependencies.  All matrices
//! are row-major 3x3 matrices acting on column vectors.

use crate::error::Error;
use crate::scene::{Axis, Camera, Pose};

/// 3D vector (right-handed coordinates).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const X: Vec3 = Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    pub const Y: Vec3 = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    pub const Z: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub const fn from_array(v: [f64; 3]) -> Self {
        Self {
            x: v[0],
            y: v[1],
            z: v[2],
        }
    }

    pub const fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    pub fn length_sq(self) -> f64 {
        self.dot(self)
    }

    pub fn length(self) -> f64 {
        self.length_sq().sqrt()
    }

    /// Normalize, returning the zero vector for zero/invalid input.
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 0.0 && len.is_finite() {
            self * (1.0 / len)
        } else {
            Self::ZERO
        }
    }

    pub fn scale(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn component(self, axis: Axis) -> f64 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }

    pub const fn axis(axis: Axis) -> Self {
        match axis {
            Axis::X => Self::X,
            Axis::Y => Self::Y,
            Axis::Z => Self::Z,
        }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl std::ops::Add for Vec3 {
    type Output = Vec3;
    fn add(self, rhs: Self) -> Self::Output {
        Vec3::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, rhs: Self) -> Self::Output {
        Vec3::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl std::ops::Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Self::Output {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

impl std::ops::Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, rhs: f64) -> Self::Output {
        self.scale(rhs)
    }
}

/// Row-major 3x3 matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3 {
    /// `m[row][col]`.
    pub m: [[f64; 3]; 3],
}

impl Default for Mat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat3 {
    pub const IDENTITY: Mat3 = Mat3 {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    pub const fn new(m: [[f64; 3]; 3]) -> Self {
        Self { m }
    }

    /// Right-handed rotation by `angle_rad` about `axis` (Rodrigues formula).
    pub fn from_axis_angle(axis: Vec3, angle_rad: f64) -> Self {
        let a = axis.normalized();
        if a.length_sq() == 0.0 || !angle_rad.is_finite() {
            return Self::IDENTITY;
        }
        let (s, c) = sin_cos_snap(angle_rad);
        let t = 1.0 - c;
        let (x, y, z) = (a.x, a.y, a.z);
        Self::new([
            [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
            [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
            [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
        ])
    }

    pub fn from_axis_angle_deg(axis: Vec3, angle_deg: f64) -> Self {
        Self::from_axis_angle(axis, angle_deg.to_radians())
    }

    pub fn from_axis_angle_deg_axis(axis: Axis, angle_deg: f64) -> Self {
        Self::from_axis_angle_deg(Vec3::axis(axis), angle_deg)
    }

    pub fn rotation_x_deg(deg: f64) -> Self {
        Self::from_axis_angle_deg(Vec3::X, deg)
    }

    pub fn rotation_y_deg(deg: f64) -> Self {
        Self::from_axis_angle_deg(Vec3::Y, deg)
    }

    pub fn rotation_z_deg(deg: f64) -> Self {
        Self::from_axis_angle_deg(Vec3::Z, deg)
    }

    /// Quaternion `[x, y, z, w]` to rotation matrix.  Returns `None` for a
    /// zero or non-finite quaternion.
    pub fn from_quat(q: [f64; 4]) -> Option<Self> {
        if !q.iter().all(|v| v.is_finite()) {
            return None;
        }
        let [x, y, z, w] = q;
        let max_abs = x.abs().max(y.abs()).max(z.abs()).max(w.abs());
        if !(max_abs > 0.0) {
            return None;
        }
        let (sx, sy, sz, sw) = (x / max_abs, y / max_abs, z / max_abs, w / max_abs);
        let n = (sx * sx + sy * sy + sz * sz + sw * sw).sqrt();
        if !(n > 0.0) || !n.is_finite() {
            return None;
        }
        let (x, y, z, w) = (sx / n, sy / n, sz / n, sw / n);
        Some(Self::new([
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
            ],
            [
                2.0 * (x * y + z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - x * w),
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ]))
    }

    /// Convert a `Pose` into a rotation matrix.
    ///
    /// - `UpFront`: rotates the cube so that the original face named `up`
    ///   points to world `+Y` and the face named `front` points to world `+Z`.
    /// - `Quat`: quaternion is `[x, y, z, w]`.
    /// - `EulerDeg`: `[rx, ry, rz]` in degrees applied as `Rz * Ry * Rx`.
    pub fn from_pose(pose: &Pose) -> Result<Self, Error> {
        match *pose {
            Pose::UpFront { up, front } => {
                let u = Vec3::from_array(up.normal().map(|v| v as f64));
                let f = Vec3::from_array(front.normal().map(|v| v as f64));
                let dot = u.dot(f);
                if dot != 0.0 {
                    return Err(Error::InvalidPose(format!(
                        "up face {} and front {} must be perpendicular",
                        up.symbol(),
                        front.symbol()
                    )));
                }
                // R * u = +Y, R * f = +Z, so R * (u x f) = +X.
                // With L = [w, u, f] as columns (w = u x f), R = L^T.
                let w = u.cross(f);
                Ok(Self::new([
                    [w.x, w.y, w.z],
                    [u.x, u.y, u.z],
                    [f.x, f.y, f.z],
                ]))
            }
            Pose::Quat(q) => {
                Self::from_quat(q).ok_or_else(|| Error::InvalidPose("invalid quaternion".into()))
            }
            Pose::EulerDeg(e) => {
                if !e.iter().all(|v| v.is_finite()) {
                    return Err(Error::InvalidPose("euler angles contain NaN/Inf".into()));
                }
                let rx = Self::rotation_x_deg(e[0]);
                let ry = Self::rotation_y_deg(e[1]);
                let rz = Self::rotation_z_deg(e[2]);
                Ok(rz.mul_mat(&ry).mul_mat(&rx))
            }
        }
    }

    pub fn transpose(&self) -> Self {
        let m = self.m;
        Self::new([
            [m[0][0], m[1][0], m[2][0]],
            [m[0][1], m[1][1], m[2][1]],
            [m[0][2], m[1][2], m[2][2]],
        ])
    }

    pub fn mul_vec(&self, v: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3::new(
            m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
            m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
            m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
        )
    }

    pub fn mul_mat(&self, rhs: &Mat3) -> Mat3 {
        let a = &self.m;
        let b = &rhs.m;
        let mut out = [[0.0; 3]; 3];
        for row in 0..3 {
            for col in 0..3 {
                out[row][col] =
                    a[row][0] * b[0][col] + a[row][1] * b[1][col] + a[row][2] * b[2][col];
            }
        }
        Mat3::new(out)
    }

    /// Apply the inverse rotation (transpose, since rotations are orthonormal).
    pub fn inverse_transform_vec(&self, v: Vec3) -> Vec3 {
        self.transpose().mul_vec(v)
    }
}

impl Pose {
    /// Convenience wrapper around [`Mat3::from_pose`].
    pub fn to_matrix(&self) -> Result<Mat3, Error> {
        Mat3::from_pose(self)
    }
}

/// Convert a pose to a rotation matrix.
pub fn pose_to_matrix(pose: &Pose) -> Result<Mat3, Error> {
    Mat3::from_pose(pose)
}

/// Snap tiny trigonometric residuals (e.g. `cos(90°) == 6e-17`) to zero so
/// exact axis-aligned boundary views behave predictably.
fn sin_cos_snap(angle_rad: f64) -> (f64, f64) {
    let (s, c) = angle_rad.sin_cos();
    let snap = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    (snap(s), snap(c))
}

/// Camera basis in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraBasis {
    /// Unit vector from origin toward the camera.
    pub toward_camera: Vec3,
    /// Camera position in world space (`toward_camera * distance`).
    pub eye: Vec3,
    /// Screen right direction (world space).
    pub right: Vec3,
    /// Screen up direction (world space).
    pub up: Vec3,
    /// Forward viewing direction (from camera toward origin).
    pub forward: Vec3,
}

impl Camera {
    /// Unit vector from the origin toward the camera position.
    ///
    /// `+Z` is azimuth `0°`; positive azimuth rotates around `+Y` toward
    /// `+X`.  `elevation_deg` is measured from the `XZ` plane toward `+Y`.
    pub fn direction(&self) -> Vec3 {
        let az = self.azimuth_deg.to_radians();
        let el = self.elevation_deg.to_radians();
        let (sa, ca) = sin_cos_snap(az);
        let (se, ce) = sin_cos_snap(el);
        Vec3::new(sa * ce, se, ca * ce).normalized()
    }

    /// Alias for [`Camera::direction`].
    pub fn view_direction(&self) -> Vec3 {
        self.direction()
    }

    /// Camera position in world space.
    pub fn position(&self) -> Vec3 {
        self.direction().scale(self.distance)
    }

    /// Up hint: `+Y`, falling back to `-Z` for near-polar views
    /// (`|dot(view_dir, +Y)| > 0.999`).
    pub fn up_vector(&self) -> Vec3 {
        let dir = self.direction();
        if dir.dot(Vec3::Y).abs() > 0.999 {
            Vec3::new(0.0, 0.0, -1.0)
        } else {
            Vec3::Y
        }
    }

    /// Alias for [`Camera::up_vector`].
    pub fn up(&self) -> Vec3 {
        self.up_vector()
    }

    /// Build the camera right/up/forward basis and eye position.
    pub fn basis(&self) -> CameraBasis {
        let toward_camera = self.direction();
        let forward = -toward_camera;
        let up_hint = self.up_vector();
        let right = forward.cross(up_hint).normalized();
        let up = right.cross(forward).normalized();
        CameraBasis {
            toward_camera,
            eye: toward_camera.scale(self.distance),
            right,
            up,
            forward,
        }
    }
}
