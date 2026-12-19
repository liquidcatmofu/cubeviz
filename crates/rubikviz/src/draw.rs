//! Backend-neutral 2D drawing command list.
//!
//! The renderer produces a `DrawList` in SVG canvas coordinates (origin at
//! top-left, Y pointing down).  Backends such as the SVG writer (stage 3)
//! and the future CPU rasterizer consume the same command list.

/// 2D point in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    pub fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    pub fn distance(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// One segment of a vector path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    MoveTo(Point2),
    LineTo(Point2),
    QuadTo { ctrl: Point2, to: Point2 },
    CubicTo { c1: Point2, c2: Point2, to: Point2 },
    Close,
}

/// A vector path.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Path {
    pub segments: Vec<PathSegment>,
}

impl Path {
    pub fn new(segments: Vec<PathSegment>) -> Self {
        Self { segments }
    }

    /// Return a copy with every point transformed by `f`.
    pub fn map_points(&self, mut f: impl FnMut(Point2) -> Point2) -> Path {
        let segments = self
            .segments
            .iter()
            .map(|seg| match *seg {
                PathSegment::MoveTo(p) => PathSegment::MoveTo(f(p)),
                PathSegment::LineTo(p) => PathSegment::LineTo(f(p)),
                PathSegment::QuadTo { ctrl, to } => PathSegment::QuadTo {
                    ctrl: f(ctrl),
                    to: f(to),
                },
                PathSegment::CubicTo { c1, c2, to } => PathSegment::CubicTo {
                    c1: f(c1),
                    c2: f(c2),
                    to: f(to),
                },
                PathSegment::Close => PathSegment::Close,
            })
            .collect();
        Path { segments }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextAnchor {
    Left,
    #[default]
    Middle,
    Right,
}

/// One 2D drawing command.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    Polygon {
        points: Vec<Point2>,
        fill: Option<String>,
        stroke: Option<String>,
        stroke_width: f64,
    },
    Path {
        path: Path,
        fill: Option<String>,
        stroke: Option<String>,
        stroke_width: f64,
        fill_rule: FillRule,
    },
    Text {
        x: f64,
        y: f64,
        text: String,
        font_size: f64,
        fill: String,
        font_family: String,
        anchor: TextAnchor,
    },
}

/// A complete frame of drawing commands.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawList {
    pub width: f64,
    pub height: f64,
    pub background: String,
    pub commands: Vec<DrawCommand>,
}

impl DrawList {
    pub fn new(width: f64, height: f64, background: impl Into<String>) -> Self {
        Self {
            width,
            height,
            background: background.into(),
            commands: Vec::new(),
        }
    }
}
