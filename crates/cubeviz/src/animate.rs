//! Animation interpolation engine (stage 8).
//!
//! This module is pure and I/O-independent: it parses a move sequence into
//! animation steps, builds a frame timeline, and evaluates the discrete
//! [`CubeState`] plus optional intermediate [`LayerTurn`] at any frame.
//!
//! Timing model:
//! - The timeline is a sequence of `start_hold`, per-step move/pause phases,
//!   and `end_hold`.
//! - Each move phase samples eased progress over its frames. The last frame of
//!   a move phase is at target angle: the discrete move is committed to
//!   `CubeState` and `layer_turn` is cleared (design.md §3.4).
//! - 90° moves use `move_duration_ms`; 180° moves use `move_duration_ms * 1.4`.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::cube::CubeState;
use crate::error::Error;
use crate::moves::{apply_op_54, parse_move_token, LayerMask, MoveOp};
use crate::scene::{Axis, LayerAngles, LayerTurn, Scene};

/// Easing curve applied to normalized move progress in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
pub enum Easing {
    /// Constant-speed interpolation.
    Linear,
    /// Smoothstep (cubic ease-in-out): `3t² - 2t³`.
    #[cfg_attr(feature = "serde", serde(alias = "easeinout"))]
    EaseInOut,
}

impl Default for Easing {
    fn default() -> Self {
        Easing::EaseInOut
    }
}

impl Easing {
    /// Evaluate the easing curve at `t` (clamped to `0.0..=1.0`).
    pub fn apply(self, t: f64) -> f64 {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else if t > 0.0 { 1.0 } else { 0.0 };
        match self {
            Easing::Linear => t,
            Easing::EaseInOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// Timing and easing configuration for an animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimConfig {
    /// Frames per second. Must be > 0.
    pub fps: u32,
    /// Duration of a 90° move in milliseconds.
    pub move_duration_ms: u32,
    /// Static pause between consecutive moves in milliseconds.
    pub pause_ms: u32,
    /// Static hold before the first move in milliseconds.
    pub start_hold_ms: u32,
    /// Static hold after the last move in milliseconds.
    pub end_hold_ms: u32,
    pub easing: Easing,
    /// Play the inverse move sequence (reversed token order and negated angles).
    pub reverse: bool,
}

impl Default for AnimConfig {
    fn default() -> Self {
        Self {
            fps: 30,
            move_duration_ms: 350,
            pause_ms: 80,
            start_hold_ms: 300,
            end_hold_ms: 600,
            easing: Easing::EaseInOut,
            reverse: false,
        }
    }
}

/// One animated step (one whitespace-delimited move token).
///
/// Opposite-face simultaneous tokens (`U1D3`, `R2L1`, ...) and whole-cube
/// rotations (`x`, `y`, `z`) are a single step where multiple layers rotate
/// simultaneously to their target angles.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimStep {
    pub axis: Axis,
    /// Target right-hand rotation angles (degrees) for each layer.
    pub angles_deg: LayerAngles,
    /// Discrete operations committed to `CubeState` at step completion.
    pub ops: Vec<MoveOp>,
}

impl AnimStep {
    /// Return the inverse step (opposite rotation angles and inverse discrete ops).
    pub fn invert(&self) -> Self {
        let ops = self
            .ops
            .iter()
            .rev()
            .map(|op| MoveOp {
                axis: op.axis,
                layer: op.layer,
                quarter_turns: (4 - (op.quarter_turns % 4)) % 4,
            })
            .collect();
        Self {
            axis: self.axis,
            angles_deg: LayerAngles {
                neg: -self.angles_deg.neg,
                mid: -self.angles_deg.mid,
                pos: -self.angles_deg.pos,
            },
            ops,
        }
    }
}

/// Invert a sequence of animation steps (reverse order and invert each step).
pub fn invert_animation_steps(steps: &[AnimStep]) -> Vec<AnimStep> {
    steps.iter().rev().map(AnimStep::invert).collect()
}

/// Parse a whitespace-separated move sequence into animation steps.
pub fn parse_animation_steps(moves: &str) -> Result<Vec<AnimStep>, Error> {
    let mut steps = Vec::new();
    for token in moves.split_whitespace() {
        let ops = parse_move_token(token)?;
        if ops.is_empty() {
            continue;
        }
        let axis = ops[0].axis;
        let mut angles = LayerAngles::default();
        for op in &ops {
            let angle = target_angle(*op);
            match op.layer {
                LayerMask::Neg => angles.neg = angle,
                LayerMask::Mid => angles.mid = angle,
                LayerMask::Pos => angles.pos = angle,
                LayerMask::All => {
                    angles.neg = angle;
                    angles.mid = angle;
                    angles.pos = angle;
                }
            }
        }
        steps.push(AnimStep {
            axis,
            angles_deg: angles,
            ops,
        });
    }
    Ok(steps)
}

/// Target right-hand angle for a discrete operation.
///
/// `quarter_turns == 2` is direction-sensitive for visual interpolation:
/// clockwise face turns (R2, U2, F2...) go to -180° while counter-clockwise
/// ones (L2, D2, B2...) go to +180°, matching design.md §3.4.
fn target_angle(op: MoveOp) -> f64 {
    match op.quarter_turns {
        0 => 0.0,
        1 => 90.0,
        3 => -90.0,
        2 => base_sign(op.axis, op.layer) * 180.0,
        _ => unreachable!("quarter_turns is normalized to 0..=3"),
    }
}

fn base_sign(axis: Axis, layer: LayerMask) -> f64 {
    match (axis, layer) {
        (_, LayerMask::Pos) => -1.0,
        (_, LayerMask::Neg) => 1.0,
        (Axis::Z, LayerMask::Mid) => -1.0,
        (Axis::X, LayerMask::Mid) | (Axis::Y, LayerMask::Mid) => 1.0,
        (_, LayerMask::All) => -1.0,
    }
}

#[derive(Clone, Debug)]
struct TimedStep {
    step: AnimStep,
    state_before: CubeState,
    state_after: CubeState,
    start_frame: usize,
    move_frames: usize,
    pause_frames: usize,
}

/// Precomputed frame timeline for animating a move sequence from a base scene.
#[derive(Clone, Debug)]
pub struct AnimationTimeline {
    base_scene: Scene,
    config: AnimConfig,
    steps: Vec<TimedStep>,
    start_frames: usize,
    end_frames: usize,
    total_frames: usize,
    final_state: CubeState,
}

impl AnimationTimeline {
    /// Build a timeline starting from `base_scene.state` and animating `moves`.
    pub fn new(base_scene: Scene, moves: &str, config: AnimConfig) -> Result<Self, Error> {
        if config.fps == 0 {
            return Err(Error::InvalidAnimation(
                "animation fps must be > 0".into(),
            ));
        }
        let mut parsed = parse_animation_steps(moves)?;
        if config.reverse {
            parsed = invert_animation_steps(&parsed);
        }
        let fps = config.fps;
        let mut steps = Vec::with_capacity(parsed.len());
        let mut state = base_scene.state;
        let count = parsed.len();
        let mut acc_ms: u64 = 0;
        let mut cursor_frame: usize = 0;

        let start_frames = advance_phase_frames(
            &mut acc_ms,
            &mut cursor_frame,
            config.start_hold_ms,
            fps,
            0,
        );

        for (i, step) in parsed.into_iter().enumerate() {
            let state_before = state;
            let mut state_after = state;
            for op in &step.ops {
                apply_op_54(&mut state_after.0, *op);
            }

            let max_angle = step
                .angles_deg
                .neg
                .abs()
                .max(step.angles_deg.mid.abs())
                .max(step.angles_deg.pos.abs());
            let duration_ms = if max_angle > 90.0 + 1e-6 {
                ((config.move_duration_ms as f64) * 1.4).round() as u32
            } else {
                config.move_duration_ms
            };
            let start_frame = cursor_frame;
            let move_frames =
                advance_phase_frames(&mut acc_ms, &mut cursor_frame, duration_ms, fps, 1);
            let pause_frames = if i + 1 < count {
                advance_phase_frames(&mut acc_ms, &mut cursor_frame, config.pause_ms, fps, 0)
            } else {
                0
            };
            steps.push(TimedStep {
                step,
                state_before,
                state_after,
                start_frame,
                move_frames,
                pause_frames,
            });
            state = state_after;
        }

        let end_frames = advance_phase_frames(
            &mut acc_ms,
            &mut cursor_frame,
            config.end_hold_ms,
            fps,
            0,
        );
        let mut total_frames = cursor_frame;
        if total_frames == 0 {
            total_frames = 1;
        }

        Ok(Self {
            base_scene,
            config,
            steps,
            start_frames,
            end_frames,
            total_frames,
            final_state: state,
        })
    }

    /// Configured frames per second.
    pub fn fps(&self) -> u32 {
        self.config.fps
    }

    /// Reference to the base scene used to construct this timeline.
    pub fn base_scene(&self) -> &Scene {
        &self.base_scene
    }

    /// Total number of frames in the animation (always >= 1).
    pub fn total_frames(&self) -> usize {
        self.total_frames
    }

    /// Delay between frames in integer milliseconds (`1000 / fps`, min 1).
    pub fn frame_delay_ms(&self) -> u32 {
        (1000 / self.config.fps.max(1)).max(1)
    }

    /// Discrete cube state after all moves have been committed.
    pub fn final_state(&self) -> CubeState {
        self.final_state
    }

    /// Number of frames in the terminal hold (useful for encoders/tests).
    pub fn end_hold_frames(&self) -> usize {
        self.end_frames
    }

    /// Evaluate the scene at `frame_idx`.
    ///
    /// Out-of-range indices are clamped to the last frame. During a move
    /// phase the returned scene carries the interpolated [`LayerTurn`]; on the
    /// last frame of the move the discrete state is committed and
    /// `layer_turn` is `None`.
    pub fn scene_at_frame(&self, frame_idx: usize) -> Scene {
        let idx = frame_idx.min(self.total_frames - 1);
        let mut scene = self.base_scene.clone();
        scene.layer_turn = None;

        if idx < self.start_frames {
            scene.state = self.base_scene.state;
            return scene;
        }

        // Binary search for the step covering `idx` in O(log N).
        let pos = self.steps.partition_point(|s| s.start_frame <= idx);
        if pos > 0 {
            let timed = &self.steps[pos - 1];
            let move_end = timed.start_frame + timed.move_frames;
            if idx < move_end {
                let local = idx - timed.start_frame;
                if local + 1 == timed.move_frames {
                    scene.state = timed.state_after;
                    return scene;
                }
                // Sample before reaching the target; the final frame commits.
                let progress = (local + 1) as f64 / timed.move_frames as f64;
                let eased = self.config.easing.apply(progress);
                let target = timed.step.angles_deg;
                scene.state = timed.state_before;
                scene.layer_turn = Some(LayerTurn {
                    axis: timed.step.axis,
                    angles_deg: LayerAngles {
                        neg: target.neg * eased,
                        mid: target.mid * eased,
                        pos: target.pos * eased,
                    },
                });
                return scene;
            }
            if idx < move_end + timed.pause_frames {
                scene.state = timed.state_after;
                return scene;
            }
        }

        // Terminal hold (also covers zero-move timelines).
        scene.state = self.final_state;
        scene
    }
}

/// Advance the cumulative millisecond clock and compute the frame count for
/// this phase from `round(acc_ms * fps / 1000) - cursor_frame`, carrying
/// fractional-frame remainders across phases so total duration does not drift.
fn advance_phase_frames(
    acc_ms: &mut u64,
    cursor_frame: &mut usize,
    duration_ms: u32,
    fps: u32,
    min_frames: usize,
) -> usize {
    if duration_ms == 0 {
        *cursor_frame += min_frames;
        return min_frames;
    }
    *acc_ms = acc_ms.saturating_add(duration_ms as u64);
    let target_frame = ((*acc_ms * fps as u64 + 500) / 1000) as usize;
    let frames = target_frame.saturating_sub(*cursor_frame).max(min_frames);
    *cursor_frame += frames;
    frames
}
