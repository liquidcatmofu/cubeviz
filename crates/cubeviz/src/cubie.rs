//! Cubie-level cube state (`cp, co, ep, eo`) matching `rubiks_cube_core/cube.cpp`.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::face::Face;

/// Cubie representation: `cp[i]`/`ep[i]` is the piece currently at position `i`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CubieState {
    pub cp: [u8; 8],
    pub co: [u8; 8],
    pub ep: [u8; 12],
    pub eo: [u8; 12],
}

#[derive(Clone, Copy)]
struct BaseMove {
    cp: [u8; 8],
    co: [u8; 8],
    ep: [u8; 12],
    eo: [u8; 12],
}

// Transcribed verbatim from rubik_cube_core/cube.cpp `base_moves[]`
// (source order there is U, D, R, L, F, B; here indexed by Face order U, D, F, R, B, L).
const BASE_MOVES: [BaseMove; 6] = [
    // U
    BaseMove {
        cp: [3, 0, 1, 2, 4, 5, 6, 7],
        co: [0, 0, 0, 0, 0, 0, 0, 0],
        ep: [0, 1, 2, 3, 7, 4, 5, 6, 8, 9, 10, 11],
        eo: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    },
    // D
    BaseMove {
        cp: [0, 1, 2, 3, 5, 6, 7, 4],
        co: [0, 0, 0, 0, 0, 0, 0, 0],
        ep: [0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 8],
        eo: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    },
    // F
    BaseMove {
        cp: [0, 1, 3, 7, 4, 5, 2, 6],
        co: [0, 0, 1, 2, 0, 0, 2, 1],
        ep: [0, 1, 6, 10, 4, 5, 3, 7, 8, 9, 2, 11],
        eo: [0, 0, 1, 1, 0, 0, 1, 0, 0, 0, 1, 0],
    },
    // R
    BaseMove {
        cp: [0, 2, 6, 3, 4, 1, 5, 7],
        co: [0, 1, 2, 0, 0, 2, 1, 0],
        ep: [0, 5, 9, 3, 4, 2, 6, 7, 8, 1, 10, 11],
        eo: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    },
    // B
    BaseMove {
        cp: [1, 5, 2, 3, 0, 4, 6, 7],
        co: [1, 2, 0, 0, 2, 1, 0, 0],
        ep: [4, 8, 2, 3, 1, 5, 6, 7, 0, 9, 10, 11],
        eo: [1, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
    },
    // L
    BaseMove {
        cp: [4, 1, 2, 0, 7, 5, 6, 3],
        co: [2, 0, 0, 1, 1, 0, 0, 2],
        ep: [11, 1, 2, 7, 4, 5, 6, 0, 8, 9, 10, 3],
        eo: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    },
];

impl Default for CubieState {
    fn default() -> Self {
        Self::solved()
    }
}

impl CubieState {
    pub const fn solved() -> Self {
        Self {
            cp: [0, 1, 2, 3, 4, 5, 6, 7],
            co: [0, 0, 0, 0, 0, 0, 0, 0],
            ep: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            eo: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }

    /// Structural check: index ranges only (arrays are fixed-size in Rust).
    pub fn validate_structure(&self) -> Result<(), Error> {
        for (i, &v) in self.cp.iter().enumerate() {
            if v > 7 {
                return Err(Error::InvalidCubieStructure(format!(
                    "cp[{i}] = {v} is out of range 0..=7"
                )));
            }
        }
        for (i, &v) in self.co.iter().enumerate() {
            if v > 2 {
                return Err(Error::InvalidCubieStructure(format!(
                    "co[{i}] = {v} is out of range 0..=2"
                )));
            }
        }
        for (i, &v) in self.ep.iter().enumerate() {
            if v > 11 {
                return Err(Error::InvalidCubieStructure(format!(
                    "ep[{i}] = {v} is out of range 0..=11"
                )));
            }
        }
        for (i, &v) in self.eo.iter().enumerate() {
            if v > 1 {
                return Err(Error::InvalidCubieStructure(format!(
                    "eo[{i}] = {v} is out of range 0..=1"
                )));
            }
        }
        Ok(())
    }

    /// Physical solvability check:
    /// - structural ranges
    /// - cp and ep are permutations (no missing/duplicate pieces)
    /// - `sum(co) % 3 == 0`, `sum(eo) % 2 == 0`
    /// - corner and edge permutation parities match
    pub fn validate_solvable(&self) -> Result<(), Error> {
        self.validate_structure()?;

        check_corner_permutation(&self.cp)?;
        check_edge_permutation(&self.ep)?;

        let co_sum: u32 = self.co.iter().map(|&v| v as u32).sum();
        if co_sum % 3 != 0 {
            return Err(Error::Unsolvable(format!(
                "twisted corner: sum(co) = {co_sum} is not divisible by 3"
            )));
        }

        let eo_sum: u32 = self.eo.iter().map(|&v| v as u32).sum();
        if eo_sum % 2 != 0 {
            return Err(Error::Unsolvable(format!(
                "flipped edge: sum(eo) = {eo_sum} is not divisible by 2"
            )));
        }

        if permutation_parity(&self.cp) != permutation_parity(&self.ep) {
            return Err(Error::Unsolvable(
                "corner and edge permutation parities differ".into(),
            ));
        }

        Ok(())
    }

    /// Apply a clockwise face turn `turns` times (1 = `U`, 2 = `U2`, 3 = `U'`/`U3`).
    pub fn apply_face_turn(&mut self, face: Face, turns: u8) {
        let base = &BASE_MOVES[face.index()];
        for _ in 0..(turns % 4) {
            self.apply_base(base);
        }
    }

    fn apply_base(&mut self, base: &BaseMove) {
        let old = *self;
        for i in 0..8 {
            let src = base.cp[i] as usize;
            self.cp[i] = old.cp[src];
            self.co[i] = (old.co[src] + base.co[i]) % 3;
        }
        for i in 0..12 {
            let src = base.ep[i] as usize;
            self.ep[i] = old.ep[src];
            self.eo[i] = (old.eo[src] + base.eo[i]) % 2;
        }
    }
}

fn check_corner_permutation(cp: &[u8; 8]) -> Result<(), Error> {
    let mut seen = [false; 8];
    for &v in cp {
        if v > 7 {
            return Err(Error::InvalidCubieStructure(format!(
                "cp contains out-of-range value {v}"
            )));
        }
        if seen[v as usize] {
            return Err(Error::Unsolvable(format!("duplicate corner piece {v}")));
        }
        seen[v as usize] = true;
    }
    Ok(())
}

fn check_edge_permutation(ep: &[u8; 12]) -> Result<(), Error> {
    let mut seen = [false; 12];
    for &v in ep {
        if v > 11 {
            return Err(Error::InvalidCubieStructure(format!(
                "ep contains out-of-range value {v}"
            )));
        }
        if seen[v as usize] {
            return Err(Error::Unsolvable(format!("duplicate edge piece {v}")));
        }
        seen[v as usize] = true;
    }
    Ok(())
}

fn permutation_parity(perm: &[u8]) -> u8 {
    let mut inversions = 0u32;
    for i in 0..perm.len() {
        for j in (i + 1)..perm.len() {
            if perm[i] > perm[j] {
                inversions += 1;
            }
        }
    }
    (inversions % 2) as u8
}
