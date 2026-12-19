use std::fmt;

/// Error type shared by the stage-1 core APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A 54-character sticker string did not have exactly 54 characters.
    InvalidStickerLength { expected: usize, actual: usize },
    /// A 54-character sticker string contained an unsupported character.
    InvalidStickerChar(char),
    /// `CubeState::to_54_string` encountered an RGB sticker that has no 1-char symbol.
    RgbNotRepresentable(u8, u8, u8),
    /// Cubie state failed structural validation (range checks).
    InvalidCubieStructure(String),
    /// Cubie state failed physical solvability checks.
    Unsolvable(String),
    /// A move token could not be parsed.
    InvalidMoveToken(String),
    /// A pose was not a valid orientation or contained invalid numbers.
    InvalidPose(String),
    /// A scene parameter (camera, style, layer turn, or annotation) was invalid.
    InvalidScene(String),
    /// JSON input could not be parsed or had the wrong shape.
    InvalidJson(String),
    /// A `SceneSpec` combined mutually exclusive fields or was otherwise invalid.
    InvalidSpec(String),
    /// A mask name was not recognized.
    UnknownMask(String),
    /// `text_mode = "path"` was requested but the `text-path` feature is off.
    TextPathUnsupported,
    /// `text_mode = "path"` was requested without font bytes.
    MissingFont,
    /// Font bytes could not be parsed or had unsupported values.
    InvalidFont(String),
    /// A character had no glyph in the supplied font.
    MissingGlyph(char),
    /// A draw list contained `DrawCommand::Text`, which the CPU rasterizer
    /// does not support (`text_mode = "path"` with a font is required).
    RasterTextUnsupported,
    /// A color string could not be parsed for rasterization.
    InvalidColor(String),
    /// The CPU rasterizer failed (invalid canvas size, allocation, or PNG
    /// encoding).
    Raster(String),
    /// Animation configuration or timeline construction was invalid.
    InvalidAnimation(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidStickerLength { expected, actual } => {
                write!(
                    f,
                    "invalid sticker string length: expected {expected}, got {actual}"
                )
            }
            Error::InvalidStickerChar(c) => write!(f, "invalid sticker character: {c:?}"),
            Error::RgbNotRepresentable(r, g, b) => {
                write!(
                    f,
                    "RGB sticker ({r}, {g}, {b}) cannot be represented by a single character"
                )
            }
            Error::InvalidCubieStructure(msg) => write!(f, "invalid cubie structure: {msg}"),
            Error::Unsolvable(msg) => write!(f, "cubie state is not solvable: {msg}"),
            Error::InvalidMoveToken(tok) => write!(f, "invalid move token: {tok:?}"),
            Error::InvalidPose(msg) => write!(f, "invalid pose: {msg}"),
            Error::InvalidScene(msg) => write!(f, "invalid scene: {msg}"),
            Error::InvalidJson(msg) => write!(f, "invalid JSON: {msg}"),
            Error::InvalidSpec(msg) => write!(f, "invalid scene spec: {msg}"),
            Error::UnknownMask(name) => write!(f, "unknown mask: {name:?}"),
            Error::TextPathUnsupported => write!(
                f,
                "text_mode \"path\" requires the rubikviz \"text-path\" feature"
            ),
            Error::MissingFont => write!(
                f,
                "text_mode \"path\" requires font bytes (style.font or --font)"
            ),
            Error::InvalidFont(msg) => write!(f, "invalid font: {msg}"),
            Error::MissingGlyph(ch) => {
                write!(f, "font has no glyph for character {ch:?} (U+{:04X})", *ch as u32)
            }
            Error::RasterTextUnsupported => write!(
                f,
                "CPU rasterization does not support text commands; use text_mode \"path\" with a font"
            ),
            Error::InvalidColor(color) => write!(f, "invalid color: {color:?}"),
            Error::Raster(msg) => write!(f, "rasterization failed: {msg}"),
            Error::InvalidAnimation(msg) => write!(f, "invalid animation: {msg}"),
        }
    }
}

impl std::error::Error for Error {}
