//! Move notation parsing and exact 54-sticker discrete layer rotations.
//!
//! Supported notations:
//! - Standard: `U, D, F, R, B, L, M, E, S, x, y, z` with suffixes
//!   `""` (+90° clockwise), `"2"` (180°), `"'"` (-90°).
//! - Solver: `U1, U2, U3` and simultaneous opposite-face tokens such as
//!   `U1D1`, `R2L3`, `F1B2`.
//!
//! Right-hand angle signs follow design.md §3.4 exactly. A `MoveOp` stores
//! its rotation as positive right-hand quarter turns (`0..=3`), so symbol
//! signs have already been folded into `quarter_turns`.

use crate::error::Error;
use crate::face::{Face, Sticker};
use crate::scene::Axis;

/// Which of the three layers along the rotation axis is affected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerMask {
    /// Coordinate `-1`.
    Neg,
    /// Coordinate `0`.
    Mid,
    /// Coordinate `+1`.
    Pos,
    /// All three layers (whole-cube rotation).
    All,
}

/// One discrete layer rotation in right-hand positive quarter turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MoveOp {
    pub axis: Axis,
    pub layer: LayerMask,
    /// Right-hand positive quarter turns, normalized to `0..=3`.
    pub quarter_turns: u8,
}

/// Parse a single whitespace-delimited move token.
///
/// A solver simultaneous token yields two operations; everything else yields
/// one operation.
pub fn parse_move_token(token: &str) -> Result<Vec<MoveOp>, Error> {
    let chars: Vec<char> = token.chars().collect();
    if chars.is_empty() {
        return Err(Error::InvalidMoveToken(token.to_string()));
    }

    // Solver combined token, e.g. U1D1 / R2L3 / F1B2.
    if chars.len() == 4 {
        if let (Some(f1), Some(d1), Some(f2), Some(d2)) = (
            Face::from_symbol(chars[0]),
            solver_digit(chars[1]),
            Face::from_symbol(chars[2]),
            solver_digit(chars[3]),
        ) {
            if f1.opposite() != f2 {
                return Err(Error::InvalidMoveToken(token.to_string()));
            }
            return Ok(vec![op_for_face(f1, d1), op_for_face(f2, d2)]);
        }
    }

    // Single standard or solver token.
    let first = chars[0];
    let suffix: String = chars[1..].iter().collect();
    let allow_solver_digits = Face::from_symbol(first).is_some();
    let q = parse_suffix(&suffix, allow_solver_digits)
        .ok_or_else(|| Error::InvalidMoveToken(token.to_string()))?;

    if let Some((axis, layer, sign)) = base_for_symbol(first) {
        let qt = normalized_quarter_turns(sign, q);
        return Ok(vec![MoveOp {
            axis,
            layer,
            quarter_turns: qt,
        }]);
    }

    Err(Error::InvalidMoveToken(token.to_string()))
}

fn solver_digit(c: char) -> Option<u8> {
    match c {
        '1' => Some(1),
        '2' => Some(2),
        '3' => Some(3),
        _ => None,
    }
}

/// Parse standard suffix (`""`, `"'"`, `"2"`) or, for face turns only, solver digits (`"1"`, `"3"`).
fn parse_suffix(s: &str, allow_solver_digits: bool) -> Option<u8> {
    match s {
        "" => Some(1),
        "'" => Some(3),
        "2" => Some(2),
        "1" if allow_solver_digits => Some(1),
        "3" if allow_solver_digits => Some(3),
        _ => None,
    }
}

fn normalized_quarter_turns(sign: i8, q: u8) -> u8 {
    (sign as i16 * q as i16).rem_euclid(4) as u8
}

fn op_for_face(face: Face, q: u8) -> MoveOp {
    let (axis, layer, sign) = match face {
        Face::R => (Axis::X, LayerMask::Pos, -1),
        Face::L => (Axis::X, LayerMask::Neg, 1),
        Face::U => (Axis::Y, LayerMask::Pos, -1),
        Face::D => (Axis::Y, LayerMask::Neg, 1),
        Face::F => (Axis::Z, LayerMask::Pos, -1),
        Face::B => (Axis::Z, LayerMask::Neg, 1),
    };
    MoveOp {
        axis,
        layer,
        quarter_turns: normalized_quarter_turns(sign, q),
    }
}

/// (axis, layer, right-hand sign multiplier for a clockwise `1` turn).
fn base_for_symbol(c: char) -> Option<(Axis, LayerMask, i8)> {
    match c {
        'R' => Some((Axis::X, LayerMask::Pos, -1)),
        'L' => Some((Axis::X, LayerMask::Neg, 1)),
        'M' => Some((Axis::X, LayerMask::Mid, 1)),
        'x' => Some((Axis::X, LayerMask::All, -1)),
        'U' => Some((Axis::Y, LayerMask::Pos, -1)),
        'D' => Some((Axis::Y, LayerMask::Neg, 1)),
        'E' => Some((Axis::Y, LayerMask::Mid, 1)),
        'y' => Some((Axis::Y, LayerMask::All, -1)),
        'F' => Some((Axis::Z, LayerMask::Pos, -1)),
        'B' => Some((Axis::Z, LayerMask::Neg, 1)),
        'S' => Some((Axis::Z, LayerMask::Mid, -1)),
        'z' => Some((Axis::Z, LayerMask::All, -1)),
        _ => None,
    }
}

/// Apply one discrete layer rotation to the 54-sticker array.
pub(crate) fn apply_op_54(stickers: &mut [[Sticker; 9]; 6], op: MoveOp) {
    let old = *stickers;
    let mut new = old;

    for face in Face::ALL {
        for index in 0..9usize {
            let (pos, normal) = sticker_geometry(face, index);
            if !in_layer(pos, op.axis, op.layer) {
                continue;
            }
            let new_pos = rotate_quarter_turns(pos, op.axis, op.quarter_turns);
            let new_normal = rotate_quarter_turns(normal, op.axis, op.quarter_turns);
            let dest_face =
                face_from_normal(new_normal).expect("rotated face normal must stay axis-aligned");
            let dest_index = position_to_index(dest_face, new_pos);
            new[dest_face.index()][dest_index] = old[face.index()][index];
        }
    }

    *stickers = new;
}

fn in_layer(pos: [i32; 3], axis: Axis, layer: LayerMask) -> bool {
    let c = pos[axis.index()];
    match layer {
        LayerMask::All => true,
        LayerMask::Neg => c == -1,
        LayerMask::Mid => c == 0,
        LayerMask::Pos => c == 1,
    }
}

fn rotate_quarter_turns(mut v: [i32; 3], axis: Axis, quarter_turns: u8) -> [i32; 3] {
    for _ in 0..quarter_turns {
        v = match axis {
            Axis::X => [v[0], -v[2], v[1]],
            Axis::Y => [v[2], v[1], -v[0]],
            Axis::Z => [-v[1], v[0], v[2]],
        };
    }
    v
}

/// Position of a sticker's face center and its outward normal.
///
/// Face row/column layout is design.md §3.2 (row-major, top-left = 0).
fn sticker_geometry(face: Face, index: usize) -> ([i32; 3], [i32; 3]) {
    let r = (index / 3) as i32;
    let c = (index % 3) as i32;
    let pos = match face {
        Face::U => [c - 1, 1, r - 1],
        Face::D => [c - 1, -1, 1 - r],
        Face::F => [c - 1, 1 - r, 1],
        Face::R => [1, 1 - r, 1 - c],
        Face::B => [1 - c, 1 - r, -1],
        Face::L => [-1, 1 - r, c - 1],
    };
    (pos, face.normal())
}

fn face_from_normal(n: [i32; 3]) -> Option<Face> {
    match n {
        [0, 1, 0] => Some(Face::U),
        [0, -1, 0] => Some(Face::D),
        [0, 0, 1] => Some(Face::F),
        [1, 0, 0] => Some(Face::R),
        [0, 0, -1] => Some(Face::B),
        [-1, 0, 0] => Some(Face::L),
        _ => None,
    }
}

pub(crate) fn position_to_index(face: Face, pos: [i32; 3]) -> usize {
    let (r, c) = match face {
        Face::U => (pos[2] + 1, pos[0] + 1),
        Face::D => (1 - pos[2], pos[0] + 1),
        Face::F => (1 - pos[1], pos[0] + 1),
        Face::R => (1 - pos[1], 1 - pos[2]),
        Face::B => (1 - pos[1], 1 - pos[0]),
        Face::L => (1 - pos[1], pos[2] + 1),
    };
    debug_assert!((0..3).contains(&r) && (0..3).contains(&c));
    (r * 3 + c) as usize
}
