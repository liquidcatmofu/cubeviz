//! 54-sticker cube state and solver-layout conversions.

use std::str::FromStr;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::cubie::CubieState;
use crate::error::Error;
use crate::face::{Color, Face, Sticker};
use crate::moves::{apply_op_54, parse_move_token, MoveOp};

/// `solver[j] = row_major[ROW_MAJOR_TO_SOLVER[j]]` (cube_transform.py `color_map`).
pub const ROW_MAJOR_TO_SOLVER: [usize; 9] = [0, 2, 8, 6, 1, 5, 7, 3, 4];

/// `row_major[j] = solver[SOLVER_TO_ROW_MAJOR[j]]` (inverse of `color_map`).
pub const SOLVER_TO_ROW_MAJOR: [usize; 9] = [0, 4, 1, 7, 8, 5, 3, 6, 2];

/// Convert one 9-sticker face from row-major layout to solver layout.
pub fn row_major_to_solver_face<T: Copy>(face: &[T; 9]) -> [T; 9] {
    std::array::from_fn(|j| face[ROW_MAJOR_TO_SOLVER[j]])
}

/// Convert one 9-sticker face from solver layout to row-major layout.
pub fn solver_to_row_major_face<T: Copy>(face: &[T; 9]) -> [T; 9] {
    std::array::from_fn(|j| face[SOLVER_TO_ROW_MAJOR[j]])
}

/// Convert all six faces from row-major layout to solver layout.
pub fn row_major_to_solver<T: Copy>(faces: &[[T; 9]; 6]) -> [[T; 9]; 6] {
    std::array::from_fn(|i| row_major_to_solver_face(&faces[i]))
}

/// Convert all six faces from solver layout to row-major layout.
pub fn solver_to_row_major<T: Copy>(faces: &[[T; 9]; 6]) -> [[T; 9]; 6] {
    std::array::from_fn(|i| solver_to_row_major_face(&faces[i]))
}

/// Sticker state of the cube: six faces in `U, D, F, R, B, L` order,
/// each face row-major (`0..=8`, top-left to bottom-right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CubeState(pub [[Sticker; 9]; 6]);

impl CubeState {
    pub const fn solved() -> Self {
        let mut faces = [[Sticker::Hidden; 9]; 6];
        let mut f = 0;
        while f < 6 {
            let mut i = 0;
            let c = match f {
                0 => Sticker::White,
                1 => Sticker::Yellow,
                2 => Sticker::Green,
                3 => Sticker::Red,
                4 => Sticker::Blue,
                _ => Sticker::Orange,
            };
            while i < 9 {
                faces[f][i] = c;
                i += 1;
            }
            f += 1;
        }
        CubeState(faces)
    }

    pub fn face(&self, face: Face) -> &[Sticker; 9] {
        &self.0[face.index()]
    }

    pub fn face_mut(&mut self, face: Face) -> &mut [Sticker; 9] {
        &mut self.0[face.index()]
    }

    pub fn get(&self, face: Face, index: usize) -> Option<Sticker> {
        self.0[face.index()].get(index).copied()
    }

    pub fn set(&mut self, face: Face, index: usize, sticker: Sticker) -> bool {
        if let Some(slot) = self.0[face.index()].get_mut(index) {
            *slot = sticker;
            true
        } else {
            false
        }
    }

    /// Parse the 54-character format: `U,D,F,R,B,L` face order, row-major,
    /// alphabet `w,y,g,r,b,o,x,.`.
    pub fn parse_54(s: &str) -> Result<Self, Error> {
        let chars: Vec<char> = s.chars().collect();
        if chars.len() != 54 {
            return Err(Error::InvalidStickerLength {
                expected: 54,
                actual: chars.len(),
            });
        }
        let mut faces = [[Sticker::Hidden; 9]; 6];
        for face_i in 0..6 {
            for idx in 0..9 {
                let c = chars[face_i * 9 + idx];
                let sticker = Sticker::from_symbol(c).ok_or(Error::InvalidStickerChar(c))?;
                faces[face_i][idx] = sticker;
            }
        }
        Ok(CubeState(faces))
    }

    /// Serialize to the 54-character format. Fails if any sticker is `Rgb`.
    pub fn to_54_string(&self) -> Result<String, Error> {
        let mut out = String::with_capacity(54);
        for face in Face::ALL {
            for &sticker in &self.0[face.index()] {
                match sticker.symbol() {
                    Some(c) => out.push(c),
                    None => {
                        if let Sticker::Rgb(r, g, b) = sticker {
                            return Err(Error::RgbNotRepresentable(r, g, b));
                        }
                        unreachable!("non-RGB stickers always have a symbol");
                    }
                }
            }
        }
        Ok(out)
    }

    /// Build a 54-sticker state from cubie coordinates using the design.md
    /// §3.3 sticker restoration tables and formulas.
    pub fn from_cubie(cubie: &CubieState) -> Result<Self, Error> {
        cubie.validate_structure()?;

        let mut faces = [[Sticker::Hidden; 9]; 6];

        // Centers always use the face's base color.
        for face in Face::ALL {
            faces[face.index()][4] = face.base_color().to_sticker();
        }

        // corner_color[i][k] = corner_parts_color[cp[i]][(k + co[i]) % 3]
        for i in 0..8 {
            let piece = cubie.cp[i] as usize;
            let orient = cubie.co[i] as usize;
            for k in 0..3 {
                let color = CORNER_COLORS[piece][(k + orient) % 3];
                let (face, idx) = CORNER_STICKERS[i][k];
                faces[face.index()][idx] = color.to_sticker();
            }
        }

        // edge_color[i][k] = edge_parts_color[ep[i]][(k + eo[i]) % 2]
        for i in 0..12 {
            let piece = cubie.ep[i] as usize;
            let orient = cubie.eo[i] as usize;
            for k in 0..2 {
                let color = EDGE_COLORS[piece][(k + orient) % 2];
                let (face, idx) = EDGE_STICKERS[i][k];
                faces[face.index()][idx] = color.to_sticker();
            }
        }

        Ok(CubeState(faces))
    }

    /// Convenience wrapper around [`CubeState::from_cubie`] accepting raw arrays.
    pub fn from_cubie_parts(
        cp: [u8; 8],
        co: [u8; 8],
        ep: [u8; 12],
        eo: [u8; 12],
    ) -> Result<Self, Error> {
        Self::from_cubie(&CubieState { cp, co, ep, eo })
    }

    /// Convert this state to solver layout (`solver[j] = row_major[color_map[j]]`).
    pub fn to_solver_faces(&self) -> [[Sticker; 9]; 6] {
        row_major_to_solver(&self.0)
    }

    /// Build a state from solver layout.
    pub fn from_solver_faces(faces: &[[Sticker; 9]; 6]) -> Self {
        CubeState(solver_to_row_major(faces))
    }

    /// Apply a single discrete [`MoveOp`] directly.
    pub fn apply_op(&mut self, op: MoveOp) {
        apply_op_54(&mut self.0, op);
    }

    /// Apply one move token (standard or solver notation).
    pub fn apply_move(&mut self, token: &str) -> Result<(), Error> {
        let ops = parse_move_token(token)?;
        for op in ops {
            apply_op_54(&mut self.0, op);
        }
        Ok(())
    }

    /// Apply a whitespace-separated move sequence. Parsing is transactional:
    /// if any token is invalid, the state is left unchanged.
    pub fn apply_moves(&mut self, moves: &str) -> Result<(), Error> {
        let mut ops = Vec::new();
        for token in moves.split_whitespace() {
            ops.extend(parse_move_token(token)?);
        }
        for op in ops {
            apply_op_54(&mut self.0, op);
        }
        Ok(())
    }

    /// Start from a solved cube and apply a whitespace-separated move sequence.
    pub fn from_moves(moves: &str) -> Result<Self, Error> {
        let mut state = Self::solved();
        state.apply_moves(moves)?;
        Ok(state)
    }
}

impl Default for CubeState {
    fn default() -> Self {
        Self::solved()
    }
}

impl TryFrom<&str> for CubeState {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse_54(value)
    }
}

impl FromStr for CubeState {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_54(s)
    }
}

use Color::{Blue, Green, Orange, Red, White, Yellow};

// corner_parts_color[0..8] from cube_transform.py / design.md §3.3.
const CORNER_COLORS: [[Color; 3]; 8] = [
    [White, Blue, Orange],   // 0 UBL
    [White, Red, Blue],      // 1 UBR
    [White, Green, Red],     // 2 UFR
    [White, Orange, Green],  // 3 UFL
    [Yellow, Orange, Blue],  // 4 DBL
    [Yellow, Blue, Red],     // 5 DBR
    [Yellow, Red, Green],    // 6 DFR
    [Yellow, Green, Orange], // 7 DFL
];

// edge_parts_color[0..12] from cube_transform.py / design.md §3.3.
const EDGE_COLORS: [[Color; 2]; 12] = [
    [Blue, Orange],   // 0 BL
    [Blue, Red],      // 1 BR
    [Green, Red],     // 2 FR
    [Green, Orange],  // 3 FL
    [White, Blue],    // 4 UB
    [White, Red],     // 5 UR
    [White, Green],   // 6 UF
    [White, Orange],  // 7 UL
    [Yellow, Blue],   // 8 DB
    [Yellow, Red],    // 9 DR
    [Yellow, Green],  // 10 DF
    [Yellow, Orange], // 11 DL
];

// Corner position sticker references (k = 0,1,2) from design.md §3.3.
const CORNER_STICKERS: [[(Face, usize); 3]; 8] = [
    [(Face::U, 0), (Face::B, 2), (Face::L, 0)], // 0 UBL
    [(Face::U, 2), (Face::R, 2), (Face::B, 0)], // 1 UBR
    [(Face::U, 8), (Face::F, 2), (Face::R, 0)], // 2 UFR
    [(Face::U, 6), (Face::L, 2), (Face::F, 0)], // 3 UFL
    [(Face::D, 6), (Face::L, 6), (Face::B, 8)], // 4 DBL
    [(Face::D, 8), (Face::B, 6), (Face::R, 8)], // 5 DBR
    [(Face::D, 2), (Face::R, 6), (Face::F, 8)], // 6 DFR
    [(Face::D, 0), (Face::F, 6), (Face::L, 8)], // 7 DFL
];

// Edge position sticker references (k = 0,1) from design.md §3.3.
const EDGE_STICKERS: [[(Face, usize); 2]; 12] = [
    [(Face::B, 5), (Face::L, 3)], // 0 BL
    [(Face::B, 3), (Face::R, 5)], // 1 BR
    [(Face::F, 5), (Face::R, 3)], // 2 FR
    [(Face::F, 3), (Face::L, 5)], // 3 FL
    [(Face::U, 1), (Face::B, 1)], // 4 UB
    [(Face::U, 5), (Face::R, 1)], // 5 UR
    [(Face::U, 7), (Face::F, 1)], // 6 UF
    [(Face::U, 3), (Face::L, 1)], // 7 UL
    [(Face::D, 7), (Face::B, 7)], // 8 DB
    [(Face::D, 5), (Face::R, 7)], // 9 DR
    [(Face::D, 1), (Face::F, 7)], // 10 DF
    [(Face::D, 3), (Face::L, 7)], // 11 DL
];
