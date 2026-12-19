#![cfg(feature = "serde")]

use rubikviz::*;

fn assert_svg_sane(svg: &str) {
    assert!(svg.starts_with("<svg"), "missing <svg> root: {svg}");
    assert!(svg.trim_end().ends_with("</svg>"), "missing closing </svg>");
    assert!(!svg.contains("NaN"), "SVG contains NaN");
    assert!(!svg.contains("Infinity"), "SVG contains Infinity");
}

fn solved_54() -> String {
    let faces = ["w", "y", "g", "r", "b", "o"];
    let mut s = String::new();
    for c in faces {
        for _ in 0..9 {
            s.push_str(c);
        }
    }
    s
}

#[test]
fn minimal_json_resolves_and_renders_svg() {
    let spec = SceneSpec::from_json_str(r####"{"state":{"moves":"R U R' U'"}}"####).unwrap();
    let scene = spec.resolve().unwrap();
    assert_eq!(scene.state, CubeState::from_moves("R U R' U'").unwrap());
    assert_eq!(scene.style.width, 400.0);
    assert_eq!(scene.view.camera.azimuth_deg, 35.0);
    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("<polygon"));
    assert!(svg.contains("<path"));
}

#[test]
fn three_state_patch_inherit_clear_and_set() {
    let parent = SceneSpec::from_json_str(
        r####"{
            "state": {"moves": "R", "mask": "oll"},
            "layer_turn": {"axis": "y", "angles_deg": {"pos": -35.0}},
            "annotations": [
                {"type": "label", "face": "U", "index": 4, "text": "U"}
            ]
        }"####,
    )
    .unwrap();

    // Omitted fields inherit from the parent.
    let child_inherit = SceneSpec::from_json_str(r####"{}"####).unwrap();
    let merged_inherit = parent.merge(&child_inherit);
    assert!(matches!(merged_inherit.layer_turn, Patch::Set(_)));
    assert!(matches!(merged_inherit.annotations, Patch::Set(_)));
    let scene_inherit = merged_inherit.resolve().unwrap();
    assert!(scene_inherit.layer_turn.is_some());
    assert_eq!(scene_inherit.annotations.len(), 1);
    // Parent had mask "oll": U face remains colored, D face is masked gray.
    assert_eq!(scene_inherit.state.get(Face::D, 0), Some(Sticker::Gray));

    // Explicit null clears layer_turn, moves, mask, and annotations.
    let child_clear = SceneSpec::from_json_str(
        r####"{
            "state": {"moves": null, "mask": null},
            "layer_turn": null,
            "annotations": null
        }"####,
    )
    .unwrap();
    let clear_state = match &child_clear.state {
        Patch::Set(s) => s,
        other => panic!("expected state Set, got {other:?}"),
    };
    assert_eq!(clear_state.moves, Patch::Clear);
    assert_eq!(clear_state.mask, Patch::Clear);
    assert_eq!(child_clear.layer_turn, Patch::Clear);
    assert_eq!(child_clear.annotations, Patch::Clear);

    let scene_clear = parent.merge(&child_clear).resolve().unwrap();
    assert!(scene_clear.layer_turn.is_none());
    assert!(scene_clear.annotations.is_empty());
    assert_eq!(scene_clear.state, CubeState::solved());

    // Explicit value overrides while omitted sibling fields still inherit.
    let child_set = SceneSpec::from_json_str(
        r####"{"state":{"moves":"U"},"layer_turn":{"angles_deg":{"neg":12.5}}}"####,
    )
    .unwrap();
    let scene_set = parent.merge(&child_set).resolve().unwrap();
    let turn = scene_set.layer_turn.unwrap();
    assert_eq!(turn.axis, Axis::Y);
    assert_eq!(turn.angles_deg.pos, -35.0);
    assert_eq!(turn.angles_deg.neg, 12.5);
    assert_eq!(scene_set.annotations.len(), 1);
    // State initial was solved, moves U then inherited mask oll applied.
    assert_eq!(scene_set.state.get(Face::D, 4), Some(Sticker::Gray));
    assert_ne!(scene_set.state, CubeState::solved());
}

#[test]
fn exclusive_initial_state_group_replaces_parent() {
    let cubie = r####"{
        "cp": [0, 1, 2, 3, 4, 5, 6, 7],
        "co": [0, 0, 0, 0, 0, 0, 0, 0],
        "ep": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        "eo": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }"####;
    let parent =
        SceneSpec::from_json_str(&format!(r####"{{"state":{{"cubie":{cubie}}}}}"####)).unwrap();

    let stickers = solved_54();
    let child =
        SceneSpec::from_json_str(&format!(r####"{{"state":{{"stickers":"{stickers}"}}}}"####))
            .unwrap();
    let merged = parent.merge(&child);
    let state_spec = match &merged.state {
        Patch::Set(s) => s,
        _ => panic!("expected state"),
    };
    assert!(matches!(state_spec.cubie, Patch::Missing));
    assert!(matches!(state_spec.stickers, Patch::Set(_)));
    let scene = merged.resolve().unwrap();
    assert_eq!(scene.state, CubeState::parse_54(&stickers).unwrap());

    // Both groups in the same JSON object are rejected.
    let err = SceneSpec::from_json_str(&format!(
        r####"{{"state":{{"cubie":{cubie},"stickers":"{stickers}"}}}}"####
    ))
    .unwrap_err();
    assert!(matches!(err, Error::InvalidSpec(_)), "got {err:?}");

    // Reverse direction: child cubie replaces parent stickers.
    let scene_reverse = child.merge(&parent).resolve().unwrap();
    assert_eq!(scene_reverse.state, CubeState::solved());
}

#[test]
fn exclusive_pose_groups_replace_and_reject_mixing() {
    let parent = SceneSpec::from_json_str(r####"{"pose":{"up":"U","front":"R"}}"####).unwrap();
    assert_eq!(
        parent.resolve().unwrap().pose,
        Pose::UpFront {
            up: Face::U,
            front: Face::R
        }
    );

    let child_quat =
        SceneSpec::from_json_str(r####"{"pose":{"quat":[0.0,0.0,0.0,1.0]}}"####).unwrap();
    let merged = parent.merge(&child_quat);
    let pose_spec = match &merged.pose {
        Patch::Set(p) => p,
        _ => panic!("expected pose"),
    };
    assert!(matches!(pose_spec.up, Patch::Missing));
    assert!(matches!(pose_spec.front, Patch::Missing));
    assert!(matches!(pose_spec.quat, Patch::Set(_)));
    assert_eq!(
        merged.resolve().unwrap().pose,
        Pose::Quat([0.0, 0.0, 0.0, 1.0])
    );

    let child_euler =
        SceneSpec::from_json_str(r####"{"pose":{"euler_deg":[10.0,20.0,30.0]}}"####).unwrap();
    let merged_euler = child_quat.merge(&child_euler).resolve().unwrap();
    assert_eq!(merged_euler.pose, Pose::EulerDeg([10.0, 20.0, 30.0]));

    let child_upfront =
        SceneSpec::from_json_str(r####"{"pose":{"up":"D","front":"F"}}"####).unwrap();
    let merged_upfront = child_euler.merge(&child_upfront).resolve().unwrap();
    assert_eq!(
        merged_upfront.pose,
        Pose::UpFront {
            up: Face::D,
            front: Face::F
        }
    );

    // Partial up/front merge preserves parent's `up` when child only overrides `front`.
    let child_front_only = SceneSpec::from_json_str(r####"{"pose":{"front":"B"}}"####).unwrap();
    let merged_partial = child_upfront
        .merge(&child_front_only)
        .resolve()
        .unwrap();
    assert_eq!(
        merged_partial.pose,
        Pose::UpFront {
            up: Face::D,
            front: Face::B
        }
    );

    // Mixing representations in one JSON object is an error.
    let err = SceneSpec::from_json_str(
        r####"{"pose":{"up":"U","front":"F","quat":[0.0,0.0,0.0,1.0]}}"####,
    )
    .unwrap_err();
    assert!(matches!(err, Error::InvalidSpec(_)), "got {err:?}");

    let err2 = SceneSpec::from_json_str(
        r####"{"pose":{"quat":[0.0,0.0,0.0,1.0],"euler_deg":[0.0,0.0,0.0]}}"####,
    )
    .unwrap_err();
    assert!(matches!(err2, Error::InvalidSpec(_)), "got {err2:?}");

    // Clear (`null`) alongside a `Set` in the same exclusive group is allowed.
    let clear_and_set = SceneSpec::from_json_str(
        r####"{
            "state": {"cubie": null, "stickers": "wwwwwwwwwyyyyyyyyygggggggggrrrrrrrrrbbbbbbbbbooooooooo"},
            "pose": {"quat": null, "euler_deg": [10.0, 20.0, 30.0]}
        }"####,
    )
    .unwrap()
    .resolve()
    .unwrap();
    assert_eq!(clear_and_set.state, CubeState::solved());
    assert_eq!(clear_and_set.pose, Pose::EulerDeg([10.0, 20.0, 30.0]));
}

#[test]
fn deep_merge_style_palette_view_camera() {
    let parent = SceneSpec::from_json_str(
        r####"{
            "style": {
                "width": 500.0,
                "background": "#111111",
                "stroke_width": 1.5,
                "palette": {"w": "#AABBCC", "g": "#00FF00"}
            },
            "view": {
                "mode": "3d",
                "projection": "perspective",
                "camera": {"azimuth_deg": 10.0, "elevation_deg": 15.0, "distance": 7.0}
            }
        }"####,
    )
    .unwrap();
    let child = SceneSpec::from_json_str(
        r####"{
            "style": {"palette": {"w": "#112233"}, "corner_radius": 0.2},
            "view": {"camera": {"azimuth_deg": 20.0}}
        }"####,
    )
    .unwrap();
    let scene = parent.merge(&child).resolve().unwrap();

    assert_eq!(scene.style.width, 500.0);
    assert_eq!(scene.style.height, 400.0);
    assert_eq!(scene.style.background, "#111111");
    assert_eq!(scene.style.stroke_width, 1.5);
    assert_eq!(scene.style.corner_radius, 0.2);
    assert_eq!(scene.style.palette.w, "#112233");
    assert_eq!(scene.style.palette.g, "#00FF00");
    assert_eq!(scene.style.palette.y, "#FFD500");

    assert_eq!(scene.view.mode, ViewMode::ThreeD);
    assert_eq!(scene.view.projection, Projection::Perspective);
    assert_eq!(scene.view.camera.azimuth_deg, 20.0);
    assert_eq!(scene.view.camera.elevation_deg, 15.0);
    assert_eq!(scene.view.camera.distance, 7.0);
    assert_eq!(scene.view.camera.fov_deg, 35.0);
    assert_eq!(scene.view.camera.near, 0.1);

    // Clearing a nested object resets the whole sub-object to defaults.
    let clear_palette = SceneSpec::from_json_str(r####"{"style":{"palette":null}}"####).unwrap();
    let scene_cleared = parent.merge(&clear_palette).resolve().unwrap();
    assert_eq!(scene_cleared.style.width, 500.0);
    assert_eq!(scene_cleared.style.palette, Palette::default());
}

#[test]
fn unknown_fields_are_rejected() {
    for json in [
        r####"{"unknown": 1}"####,
        r####"{"state": {"moves": "R", "bogus": true}}"####,
        r####"{"style": {"widht": 500}}"####,
        r####"{"style": {"palette": {"white": "#FFFFFF"}}}"####,
        r####"{"view": {"camera": {"azimuth": 10}}}"####,
        r####"{"pose": {"up": "U", "front": "F", "extra": 1}}"####,
        r####"{"layer_turn": {"axis": "y", "angles_deg": {"pos": 1.0, "foo": 2.0}}}"####,
        r####"{"annotations": [{"type": "label", "face": "U", "index": 4, "text": "U", "extra": 1}]}"####,
    ] {
        let err = SceneSpec::from_json_str(json).unwrap_err();
        assert!(
            matches!(err, Error::InvalidJson(_)),
            "json={json}, err={err:?}"
        );
    }
}

#[test]
fn stickers_6x9_array_with_rgb_and_mask_application() {
    let rows = r####"[
        ["#FF0080","w","w","w","w","w","w","w","w"],
        ["y","y","y","y","y","y","y","y","y"],
        ["g","g","g","g","g","g","g","g","g"],
        ["r","r","r","r","r","r","r","r","r"],
        ["b","b","b","b","b","b","b","b","b"],
        ["o","o","o","o","o","o","o","o","o"]
    ]"####;
    let spec =
        SceneSpec::from_json_str(&format!(r####"{{"state":{{"stickers":{rows}}}}}"####)).unwrap();
    let scene = spec.resolve().unwrap();
    assert_eq!(
        scene.state.get(Face::U, 0),
        Some(Sticker::Rgb(0xFF, 0x00, 0x80))
    );
    assert_eq!(scene.state.get(Face::U, 1), Some(Sticker::White));
    assert_eq!(scene.state.get(Face::L, 8), Some(Sticker::Orange));
    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("#FF0080"));

    // Known mask names apply; unknown names are an error.
    let oll_masked = SceneSpec::from_json_str(r####"{"state":{"moves":"R U R' U'","mask":"oll"}}"####)
        .unwrap()
        .resolve()
        .unwrap();
    // OLL keeps only stickers matching U-center color (White) and grays out others.
    assert_eq!(oll_masked.state.get(Face::U, 4), Some(Sticker::White));
    assert_eq!(oll_masked.state.get(Face::D, 0), Some(Sticker::Gray));
    for face in Face::ALL {
        for idx in 0..9 {
            let st = oll_masked.state.get(face, idx).unwrap();
            assert!(matches!(st, Sticker::White | Sticker::Gray));
        }
    }

    let pll_masked = SceneSpec::from_json_str(r####"{"state":{"mask":"pll"}}"####)
        .unwrap()
        .resolve()
        .unwrap();
    // PLL keeps U face and top rows of side faces, graying out lower layers.
    assert_eq!(pll_masked.state.get(Face::U, 4), Some(Sticker::White));
    assert_eq!(pll_masked.state.get(Face::F, 0), Some(Sticker::Green));
    assert_eq!(pll_masked.state.get(Face::R, 2), Some(Sticker::Red));
    assert_eq!(pll_masked.state.get(Face::D, 0), Some(Sticker::Gray));
    assert_eq!(pll_masked.state.get(Face::F, 3), Some(Sticker::Gray));
    assert_eq!(pll_masked.state.get(Face::L, 8), Some(Sticker::Gray));

    for name in ["oll", "pll", "f2l", "cross"] {
        let scene = SceneSpec::from_json_str(&format!(
            r####"{{"state":{{"moves":"R U","mask":"{name}"}}}}"####
        ))
        .unwrap()
        .resolve()
        .unwrap();
        assert_svg_sane(&render_svg(&scene).unwrap());
    }

    let err = SceneSpec::from_json_str(r####"{"state":{"mask":"not_a_mask"}}"####)
        .unwrap()
        .resolve()
        .unwrap_err();
    assert!(matches!(err, Error::UnknownMask(_)), "got {err:?}");

    // Invalid sticker string length / char are rejected by JSON parsing.
    let err = SceneSpec::from_json_str(r####"{"state":{"stickers":"wwww"}}"####).unwrap_err();
    assert!(matches!(err, Error::InvalidJson(_)), "got {err:?}");
    let bad_array = r####"{"state":{"stickers":[["zz","w","w","w","w","w","w","w","w"],["y","y","y","y","y","y","y","y","y"],["g","g","g","g","g","g","g","g","g"],["r","r","r","r","r","r","r","r","r"],["b","b","b","b","b","b","b","b","b"],["o","o","o","o","o","o","o","o","o"]]}}"####;
    let err = SceneSpec::from_json_str(bad_array).unwrap_err();
    assert!(matches!(err, Error::InvalidJson(_)), "got {err:?}");
}
