//! Faces, base colors, and sticker states.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// Face indices follow design.md §3.1: `U, D, F, R, B, L` = `0..=5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[repr(u8)]
pub enum Face {
    U = 0,
    D = 1,
    F = 2,
    R = 3,
    B = 4,
    L = 5,
}

impl Face {
    pub const ALL: [Face; 6] = [Face::U, Face::D, Face::F, Face::R, Face::B, Face::L];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(i: u8) -> Option<Self> {
        match i {
            0 => Some(Face::U),
            1 => Some(Face::D),
            2 => Some(Face::F),
            3 => Some(Face::R),
            4 => Some(Face::B),
            5 => Some(Face::L),
            _ => None,
        }
    }

    pub const fn symbol(self) -> char {
        match self {
            Face::U => 'U',
            Face::D => 'D',
            Face::F => 'F',
            Face::R => 'R',
            Face::B => 'B',
            Face::L => 'L',
        }
    }

    pub const fn from_symbol(c: char) -> Option<Self> {
        match c {
            'U' => Some(Face::U),
            'D' => Some(Face::D),
            'F' => Some(Face::F),
            'R' => Some(Face::R),
            'B' => Some(Face::B),
            'L' => Some(Face::L),
            _ => None,
        }
    }

    /// Base color of the face in the fixed color scheme (w/y/g/r/b/o).
    pub const fn base_color(self) -> Color {
        match self {
            Face::U => Color::White,
            Face::D => Color::Yellow,
            Face::F => Color::Green,
            Face::R => Color::Red,
            Face::B => Color::Blue,
            Face::L => Color::Orange,
        }
    }

    /// Outward unit normal in the right-handed coordinate system.
    pub const fn normal(self) -> [i32; 3] {
        match self {
            Face::U => [0, 1, 0],
            Face::D => [0, -1, 0],
            Face::F => [0, 0, 1],
            Face::R => [1, 0, 0],
            Face::B => [0, 0, -1],
            Face::L => [-1, 0, 0],
        }
    }

    /// Opposite face across the cube.
    pub const fn opposite(self) -> Face {
        match self {
            Face::U => Face::D,
            Face::D => Face::U,
            Face::F => Face::B,
            Face::B => Face::F,
            Face::R => Face::L,
            Face::L => Face::R,
        }
    }
}

/// The six reference sticker colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum Color {
    White,
    Yellow,
    Green,
    Red,
    Blue,
    Orange,
}

impl Color {
    pub const fn symbol(self) -> char {
        match self {
            Color::White => 'w',
            Color::Yellow => 'y',
            Color::Green => 'g',
            Color::Red => 'r',
            Color::Blue => 'b',
            Color::Orange => 'o',
        }
    }

    pub const fn from_symbol(c: char) -> Option<Self> {
        match c {
            'w' => Some(Color::White),
            'y' => Some(Color::Yellow),
            'g' => Some(Color::Green),
            'r' => Some(Color::Red),
            'b' => Some(Color::Blue),
            'o' => Some(Color::Orange),
            _ => None,
        }
    }

    pub const fn to_sticker(self) -> Sticker {
        match self {
            Color::White => Sticker::White,
            Color::Yellow => Sticker::Yellow,
            Color::Green => Sticker::Green,
            Color::Red => Sticker::Red,
            Color::Blue => Sticker::Blue,
            Color::Orange => Sticker::Orange,
        }
    }
}

/// State of one sticker on the 54-sticker face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum Sticker {
    White,
    Yellow,
    Green,
    Red,
    Blue,
    Orange,
    Gray,
    Hidden,
    Rgb(u8, u8, u8),
}

impl Sticker {
    /// Parse the single-character symbols used in the 54-character format.
    pub const fn from_symbol(c: char) -> Option<Self> {
        match c {
            'w' => Some(Sticker::White),
            'y' => Some(Sticker::Yellow),
            'g' => Some(Sticker::Green),
            'r' => Some(Sticker::Red),
            'b' => Some(Sticker::Blue),
            'o' => Some(Sticker::Orange),
            'x' => Some(Sticker::Gray),
            '.' => Some(Sticker::Hidden),
            _ => None,
        }
    }

    /// Inverse of [`Sticker::from_symbol`]; RGB stickers have no 1-char symbol.
    pub const fn symbol(self) -> Option<char> {
        match self {
            Sticker::White => Some('w'),
            Sticker::Yellow => Some('y'),
            Sticker::Green => Some('g'),
            Sticker::Red => Some('r'),
            Sticker::Blue => Some('b'),
            Sticker::Orange => Some('o'),
            Sticker::Gray => Some('x'),
            Sticker::Hidden => Some('.'),
            Sticker::Rgb(_, _, _) => None,
        }
    }

    pub const fn from_color(c: Color) -> Self {
        c.to_sticker()
    }
}
