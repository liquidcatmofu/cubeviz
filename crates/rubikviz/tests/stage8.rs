use rubikviz::*;

fn assert_close(a: f64, b: f64, eps: f64) {
    assert!((a - b).abs() <= eps, "expected {b}, got {a}");
}

fn all_turns(timeline: &AnimationTimeline) -> Vec<(usize, LayerTurn)> {
    (0..timeline.total_frames())
        .filter_map(|i| {
            let scene = timeline.scene_at_frame(i);
            scene.layer_turn.map(|t| (i, t))
        })
        .collect()
}

fn assert_turns_match_moves(moves: &str) {
    let mut base = Scene::default();
    base.state = CubeState::solved();
    let config = AnimConfig::default();
    let timeline = AnimationTimeline::new(base, moves, config).unwrap();
    let expected = CubeState::from_moves(moves).unwrap();
    assert_eq!(timeline.final_state(), expected, "final_state mismatch for {moves:?}");

    let last = timeline.scene_at_frame(timeline.total_frames() - 1);
    assert_eq!(last.state, expected, "last frame state mismatch for {moves:?}");
    assert!(last.layer_turn.is_none(), "last frame must clear layer_turn for {moves:?}");

    // Intermediate frames during the first step must have a turn; at least one
    // nonzero intermediate frame should exist with default timing.
    let turns = all_turns(&timeline);
    assert!(!turns.is_empty(), "expected intermediate LayerTurn frames for {moves:?}");
    let first_step_axis = parse_animation_steps(moves).unwrap()[0].axis;
    assert!(
        turns.iter().all(|(_, t)| t.axis == first_step_axis),
        "all turns should use the step axis for {moves:?}"
    );
    assert!(
        turns.iter().any(|(_, t)| {
            t.angles_deg.neg != 0.0 || t.angles_deg.mid != 0.0 || t.angles_deg.pos != 0.0
        }),
        "expected nonzero intermediate turn for {moves:?}"
    );
    for (i, turn) in &turns {
        let scene = timeline.scene_at_frame(*i);
        assert_eq!(scene.state, CubeState::solved(), "pre-commit state should remain base for {moves:?}");
        assert!(turn.angles_deg.neg.abs() <= 180.0 + 1e-9);
        assert!(turn.angles_deg.mid.abs() <= 180.0 + 1e-9);
        assert!(turn.angles_deg.pos.abs() <= 180.0 + 1e-9);
        assert_ne!(turn.angles_deg.neg, 180.0);
    }
    assert_eq!(
        timeline.scene_at_frame(timeline.total_frames() - 1).state,
        expected
    );
}

#[test]
fn easing_endpoints_and_monotonicity() {
    for easing in [Easing::Linear, Easing::EaseInOut] {
        assert_eq!(easing.apply(0.0), 0.0);
        assert_eq!(easing.apply(1.0), 1.0);
        let mut prev = easing.apply(0.0);
        for i in 1..=100 {
            let t = i as f64 / 100.0;
            let v = easing.apply(t);
            assert!(v >= prev, "easing {easing:?} must be monotonic at t={t}");
            assert!((0.0..=1.0).contains(&v));
            prev = v;
        }
    }
    assert_close(Easing::Linear.apply(0.25), 0.25, 1e-12);
    assert_close(Easing::EaseInOut.apply(0.5), 0.5, 1e-12);
    // Smoothstep is below linear in the first half.
    assert!(Easing::EaseInOut.apply(0.25) < 0.25);
    // Out-of-range input is clamped.
    assert_eq!(Easing::Linear.apply(-1.0), 0.0);
    assert_eq!(Easing::Linear.apply(2.0), 1.0);
}

#[test]
fn easing_changes_intermediate_turn_angles() {
    let make = |easing| {
        let mut scene = Scene::default();
        scene.style.width = 40.0;
        scene.style.height = 40.0;
        let config = AnimConfig {
            fps: 10,
            move_duration_ms: 400,
            pause_ms: 0,
            start_hold_ms: 0,
            end_hold_ms: 0,
            easing,
            reverse: false,
        };
        AnimationTimeline::new(scene, "R", config).unwrap()
    };
    let linear = make(Easing::Linear);
    let eased = make(Easing::EaseInOut);
    // move_frames = 4, so frame 0 samples progress 0.25 (before the 0.5 midpoint).
    let mid_linear = linear.scene_at_frame(0).layer_turn.unwrap().angles_deg.pos;
    let mid_eased = eased.scene_at_frame(0).layer_turn.unwrap().angles_deg.pos;
    assert!(mid_linear < 0.0 && mid_eased < 0.0);
    assert!(mid_linear.abs() > mid_eased.abs(), "ease-in-out should lag linear early in move");
}

#[test]
fn single_face_and_half_turn_timelines() {
    assert_turns_match_moves("R");
    assert_turns_match_moves("R2");
    assert_turns_match_moves("F'");
    assert_turns_match_moves("U2");

    // Direction of R2 is -180° (clockwise) per design.md §3.4.
    let timeline = AnimationTimeline::new(Scene::default(), "R2", AnimConfig::default()).unwrap();
    let turns = all_turns(&timeline);
    assert!(turns.iter().all(|(_, t)| t.angles_deg.pos <= 0.0));
    let min = turns
        .iter()
        .map(|(_, t)| t.angles_deg.pos)
        .fold(f64::INFINITY, f64::min);
    assert!(min < -90.0 && min > -180.0, "R2 intermediate should approach -180, got {min}");

    // L2 (counter-clockwise layer) goes toward +180°.
    let timeline = AnimationTimeline::new(Scene::default(), "L2", AnimConfig::default()).unwrap();
    let turns = all_turns(&timeline);
    assert!(turns.iter().all(|(_, t)| t.angles_deg.neg >= 0.0));
    let max = turns
        .iter()
        .map(|(_, t)| t.angles_deg.neg)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(max > 90.0 && max < 180.0, "L2 intermediate should approach +180, got {max}");
}

#[test]
fn simultaneous_opposite_face_turns() {
    assert_turns_match_moves("U1D3");
    assert_turns_match_moves("U1D1");
    assert_turns_match_moves("R2L1");
    assert_turns_match_moves("F1B2");

    // U1D3: Y axis, pos -θ, neg -θ (design.md §3.4 example).
    let timeline = AnimationTimeline::new(Scene::default(), "U1D3", AnimConfig::default()).unwrap();
    let turns = all_turns(&timeline);
    assert!(turns.iter().all(|(_, t)| t.axis == Axis::Y));
    assert!(turns.iter().all(|(_, t)| {
        t.angles_deg.pos < 0.0 && t.angles_deg.neg < 0.0 && t.angles_deg.mid == 0.0
    }));

    // U1D1: Y axis, pos -θ, neg +θ.
    let timeline = AnimationTimeline::new(Scene::default(), "U1D1", AnimConfig::default()).unwrap();
    let turns = all_turns(&timeline);
    assert!(turns.iter().all(|(_, t)| {
        t.angles_deg.pos < 0.0 && t.angles_deg.neg > 0.0 && t.angles_deg.mid == 0.0
    }));

    // R2L1: X axis, pos toward -180°, neg toward +90° (design.md §3.4 example).
    let timeline = AnimationTimeline::new(Scene::default(), "R2L1", AnimConfig::default()).unwrap();
    let turns = all_turns(&timeline);
    assert!(turns.iter().all(|(_, t)| t.axis == Axis::X));
    assert!(turns.iter().all(|(_, t)| {
        t.angles_deg.pos < 0.0 && t.angles_deg.pos >= -180.0 && t.angles_deg.neg > 0.0
    }));
    assert!(turns.iter().all(|(_, t)| t.angles_deg.mid == 0.0));
    let max_neg = turns
        .iter()
        .map(|(_, t)| t.angles_deg.neg)
        .fold(0.0_f64, f64::max);
    assert!(max_neg > 0.0 && max_neg <= 90.0);

    let steps = parse_animation_steps("U1D3 R2L1").unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].ops.len(), 2);
    assert_eq!(steps[1].ops.len(), 2);
}

#[test]
fn middle_slice_and_whole_cube_rotations() {
    assert_turns_match_moves("M");
    assert_turns_match_moves("E'");
    assert_turns_match_moves("S2");
    assert_turns_match_moves("x");
    assert_turns_match_moves("y'");
    assert_turns_match_moves("z2");

    for (moves, axis, expected_sign) in [
        ("M", Axis::X, 1.0),
        ("E", Axis::Y, 1.0),
        ("S", Axis::Z, -1.0),
    ] {
        let timeline = AnimationTimeline::new(Scene::default(), moves, AnimConfig::default()).unwrap();
        let turns = all_turns(&timeline);
        assert!(turns.iter().all(|(_, t)| {
            t.axis == axis
                && t.angles_deg.mid * expected_sign > 0.0
                && t.angles_deg.neg == 0.0
                && t.angles_deg.pos == 0.0
        }));
    }

    for (moves, axis) in [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)] {
        let timeline = AnimationTimeline::new(Scene::default(), moves, AnimConfig::default()).unwrap();
        let turns = all_turns(&timeline);
        assert!(turns.iter().all(|(_, t)| {
            t.axis == axis
                && t.angles_deg.neg < 0.0
                && t.angles_deg.mid < 0.0
                && t.angles_deg.pos < 0.0
                && (t.angles_deg.neg - t.angles_deg.mid).abs() < 1e-9
                && (t.angles_deg.mid - t.angles_deg.pos).abs() < 1e-9
        }));
    }
}

#[test]
fn half_turn_is_longer_than_quarter_turn() {
    let cfg = AnimConfig {
        fps: 100,
        move_duration_ms: 100,
        pause_ms: 0,
        start_hold_ms: 0,
        end_hold_ms: 0,
        easing: Easing::Linear,
        reverse: false,
    };
    let quarter = AnimationTimeline::new(Scene::default(), "R", cfg).unwrap();
    let half = AnimationTimeline::new(Scene::default(), "R2", cfg).unwrap();
    assert!(
        half.total_frames() > quarter.total_frames(),
        "180° move should take longer (140ms) than 90° (100ms)"
    );
}

#[test]
fn sexy_move_repeated_six_times_returns_to_solved() {
    let moves = vec!["R U R' U'"; 6].join(" ");
    let timeline = AnimationTimeline::new(Scene::default(), &moves, AnimConfig::default()).unwrap();
    assert_eq!(timeline.final_state(), CubeState::solved());
    let last = timeline.scene_at_frame(timeline.total_frames() - 1);
    assert_eq!(last.state, CubeState::solved());
    assert!(last.layer_turn.is_none());
    assert_eq!(
        timeline.final_state(),
        CubeState::from_moves(&moves).unwrap()
    );
}

#[test]
fn empty_move_sequence_holds_without_panicking() {
    let mut base = Scene::default();
    base.state = CubeState::from_moves("R U").unwrap();
    let timeline = AnimationTimeline::new(base.clone(), "", AnimConfig::default()).unwrap();
    assert!(timeline.total_frames() >= 2);
    assert_eq!(timeline.final_state(), base.state);
    assert_eq!(timeline.frame_delay_ms(), 33);
    for i in 0..timeline.total_frames() {
        let scene = timeline.scene_at_frame(i);
        assert_eq!(scene.state, base.state);
        assert!(scene.layer_turn.is_none());
        assert_eq!(scene.style, base.style);
    }
    // Out-of-range frames clamp to the terminal frame.
    let clamped = timeline.scene_at_frame(timeline.total_frames() + 100);
    assert_eq!(clamped.state, base.state);

    // Even with every duration zero, at least one frame is returned.
    let zero_cfg = AnimConfig {
        fps: 30,
        move_duration_ms: 0,
        pause_ms: 0,
        start_hold_ms: 0,
        end_hold_ms: 0,
        easing: Easing::Linear,
        reverse: false,
    };
    let timeline = AnimationTimeline::new(Scene::default(), "", zero_cfg).unwrap();
    assert_eq!(timeline.total_frames(), 1);
    assert_eq!(
        timeline.scene_at_frame(0).state,
        CubeState::solved()
    );
}

#[test]
fn parse_animation_steps_rejects_invalid_and_accepts_empty() {
    assert!(parse_animation_steps("").unwrap().is_empty());
    assert!(parse_animation_steps("   \t\n ").unwrap().is_empty());
    let err = parse_animation_steps("R Z").unwrap_err();
    assert!(matches!(err, Error::InvalidMoveToken(_)));

    let steps = parse_animation_steps("R U2 M' x").unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0].axis, Axis::X);
    assert_eq!(steps[1].angles_deg.pos, -180.0);
    assert_eq!(steps[2].axis, Axis::X);
    assert_eq!(steps[2].angles_deg.mid, -90.0);
    assert_eq!(steps[3].angles_deg.neg, -90.0);
}

#[test]
fn invalid_fps_is_rejected() {
    let mut cfg = AnimConfig::default();
    cfg.fps = 0;
    let err = AnimationTimeline::new(Scene::default(), "R", cfg).unwrap_err();
    assert!(matches!(err, Error::InvalidAnimation(_)));
}

#[test]
fn reverse_animation_inverts_steps_and_returns_to_solved() {
    let moves = "R U2 F' U1D3 R2L1 M x";
    let mut scrambled = Scene::default();
    scrambled.state = CubeState::from_moves(moves).unwrap();
    assert_ne!(scrambled.state, CubeState::solved());

    let mut cfg = AnimConfig::default();
    cfg.start_hold_ms = 0;
    cfg.end_hold_ms = 0;
    cfg.pause_ms = 0;
    cfg.reverse = true;

    let timeline = AnimationTimeline::new(scrambled, moves, cfg).unwrap();
    assert_eq!(timeline.final_state(), CubeState::solved());

    // First animated step should be the inverse of `x` (+90° around X on all layers).
    let first_turn = timeline.scene_at_frame(0).layer_turn.expect("turning");
    assert_eq!(first_turn.axis, Axis::X);
    assert!(first_turn.angles_deg.pos > 0.0);
    assert!(first_turn.angles_deg.mid > 0.0);
    assert!(first_turn.angles_deg.neg > 0.0);
}

#[cfg(feature = "serde")]
#[test]
fn json_animation_spec_merges_and_resolves() {
    let parent = SceneSpec::from_json_str(
        r##"{
            "animation": {
                "fps": 24,
                "move_ms": 300,
                "easing": "linear",
                "reverse": true
            }
        }"##,
    )
    .unwrap();
    let child = SceneSpec::from_json_str(
        r##"{
            "animation": {
                "moves": "R U R' U'",
                "move_ms": 200,
                "reverse": null
            }
        }"##,
    )
    .unwrap();

    let resolved = parent.merge(&child).resolve_animation();
    assert_eq!(resolved.moves, "R U R' U'");
    assert_eq!(resolved.config.fps, 24);
    assert_eq!(resolved.config.move_duration_ms, 200);
    assert_eq!(resolved.config.easing, Easing::Linear);
    // `null` cleared parent's `reverse: true` back to default `false`.
    assert!(!resolved.config.reverse);
}

#[test]
fn cumulative_phase_timing_prevents_rounding_drift() {
    // 30 fps, start=300ms, 4 quarter moves=4*350ms, 3 pauses=3*80ms, end=600ms
    // Total = 2540ms -> round(2540 * 30 / 1000) = 76 frames (within 0.5 frame of exact).
    let timeline =
        AnimationTimeline::new(Scene::default(), "R U R' U'", AnimConfig::default()).unwrap();
    assert_eq!(timeline.total_frames(), 76);
}
