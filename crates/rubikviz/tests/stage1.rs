use rubikviz::*;

fn sticker_cycle() -> [Sticker; 9] {
    [
        Sticker::White,
        Sticker::Yellow,
        Sticker::Green,
        Sticker::Red,
        Sticker::Blue,
        Sticker::Orange,
        Sticker::Gray,
        Sticker::Hidden,
        Sticker::Rgb(12, 34, 56),
    ]
}

#[test]
fn all_45_solver_moves_match_cubie_tables() {
    let opposite_pairs = [(Face::U, Face::D), (Face::R, Face::L), (Face::F, Face::B)];
    let mut checked = 0usize;

    for (f1, f2) in opposite_pairs {
        // Single-face 18 moves.
        for f in [f1, f2] {
            for q in 1..=3u8 {
                let token = format!("{}{}", f.symbol(), q);
                let mut cubie = CubieState::solved();
                cubie.apply_face_turn(f, q);
                let expected = CubeState::from_cubie(&cubie).unwrap();
                let mut actual = CubeState::solved();
                actual.apply_move(&token).unwrap();
                assert_eq!(actual, expected, "mismatch for {token}");
                checked += 1;
            }
        }

        // Opposite-face simultaneous 27 moves.
        for q1 in 1..=3u8 {
            for q2 in 1..=3u8 {
                let token = format!("{}{}{}{}", f1.symbol(), q1, f2.symbol(), q2);
                let mut cubie = CubieState::solved();
                cubie.apply_face_turn(f1, q1);
                cubie.apply_face_turn(f2, q2);
                let expected = CubeState::from_cubie(&cubie).unwrap();
                let mut actual = CubeState::solved();
                actual.apply_move(&token).unwrap();
                assert_eq!(actual, expected, "mismatch for {token}");
                checked += 1;
            }
        }
    }

    assert_eq!(checked, 45);
}

#[test]
fn row_major_solver_round_trip() {
    let row = sticker_cycle();
    let solver = row_major_to_solver_face(&row);
    for j in 0..9 {
        assert_eq!(solver[j], row[ROW_MAJOR_TO_SOLVER[j]]);
    }
    // Center is row_major[4] and solver[8].
    assert_eq!(solver[8], row[4]);

    let back = solver_to_row_major_face(&solver);
    assert_eq!(back, row);
    assert_eq!(row_major_to_solver_face(&back), solver);

    let mut faces = [[Sticker::Hidden; 9]; 6];
    for f in 0..6 {
        for i in 0..9 {
            faces[f][i] = match (f + i) % 9 {
                0 => Sticker::White,
                1 => Sticker::Yellow,
                2 => Sticker::Green,
                3 => Sticker::Red,
                4 => Sticker::Blue,
                5 => Sticker::Orange,
                6 => Sticker::Gray,
                7 => Sticker::Hidden,
                _ => Sticker::Rgb(f as u8, i as u8, 7),
            };
        }
    }
    let solver_faces = row_major_to_solver(&faces);
    assert_eq!(solver_to_row_major(&solver_faces), faces);

    let state = CubeState(faces);
    let round = CubeState::from_solver_faces(&state.to_solver_faces());
    assert_eq!(round, state);
}

#[test]
fn parse_and_format_54_characters() {
    let solved_str = concat!(
        "wwwwwwwww", // U
        "yyyyyyyyy", // D
        "ggggggggg", // F
        "rrrrrrrrr", // R
        "bbbbbbbbb", // B
        "ooooooooo", // L
    );
    assert_eq!(
        CubeState::parse_54(solved_str).unwrap(),
        CubeState::solved()
    );
    assert_eq!(CubeState::solved().to_54_string().unwrap(), solved_str);
    assert_eq!(
        "wwwwwwwwwyyyyyyyyygggggggggrrrrrrrrrbbbbbbbbbooooooooo"
            .parse::<CubeState>()
            .unwrap(),
        CubeState::solved()
    );

    // Row-major indices and available symbols including gray / hidden.
    let mut chars = vec!['w'; 54];
    chars[0] = 'y';
    chars[1] = 'g';
    chars[2] = 'r';
    chars[3] = 'b';
    chars[4] = 'o';
    chars[8] = 'x';
    chars[53] = '.';
    let s: String = chars.iter().collect();
    let state = CubeState::parse_54(&s).unwrap();
    assert_eq!(state.get(Face::U, 0), Some(Sticker::Yellow));
    assert_eq!(state.get(Face::U, 4), Some(Sticker::Orange));
    assert_eq!(state.get(Face::U, 8), Some(Sticker::Gray));
    assert_eq!(state.get(Face::L, 8), Some(Sticker::Hidden));
    assert_eq!(state.to_54_string().unwrap(), s);

    assert!(matches!(
        CubeState::parse_54("short"),
        Err(Error::InvalidStickerLength {
            expected: 54,
            actual: 5
        })
    ));
    let bad = "wwwwwwwwwyyyyyyyyygggggggggrrrrrrrrrbbbbbbbbbooooooooz";
    assert!(matches!(
        CubeState::parse_54(bad),
        Err(Error::InvalidStickerChar('z'))
    ));

    let mut rgb_state = CubeState::solved();
    rgb_state.set(Face::F, 3, Sticker::Rgb(1, 2, 3));
    assert!(matches!(
        rgb_state.to_54_string(),
        Err(Error::RgbNotRepresentable(1, 2, 3))
    ));
}

#[test]
fn cubie_structure_and_solvability_validation() {
    assert!(CubieState::solved().validate_structure().is_ok());
    assert!(CubieState::solved().validate_solvable().is_ok());

    // A valid scrambled cubie state produced by face turns.
    let mut scrambled = CubieState::solved();
    scrambled.apply_face_turn(Face::R, 1);
    scrambled.apply_face_turn(Face::U, 1);
    scrambled.apply_face_turn(Face::F, 2);
    scrambled.apply_face_turn(Face::L, 3);
    assert!(scrambled.validate_solvable().is_ok());

    // Structural range failures.
    let mut bad = CubieState::solved();
    bad.cp[0] = 8;
    assert!(bad.validate_structure().is_err());
    assert!(bad.validate_solvable().is_err());

    let mut bad = CubieState::solved();
    bad.co[0] = 3;
    assert!(bad.validate_structure().is_err());

    let mut bad = CubieState::solved();
    bad.ep[0] = 12;
    assert!(bad.validate_structure().is_err());

    let mut bad = CubieState::solved();
    bad.eo[0] = 2;
    assert!(bad.validate_structure().is_err());

    // Duplicate pieces.
    let mut bad = CubieState::solved();
    bad.cp[0] = bad.cp[1];
    assert!(bad.validate_solvable().is_err());

    let mut bad = CubieState::solved();
    bad.ep[0] = bad.ep[1];
    assert!(bad.validate_solvable().is_err());

    // Twisted corner (sum(co) % 3 != 0).
    let mut bad = CubieState::solved();
    bad.co[0] = 1;
    assert!(bad.validate_solvable().is_err());

    // Flipped edge (sum(eo) % 2 != 0).
    let mut bad = CubieState::solved();
    bad.eo[0] = 1;
    assert!(bad.validate_solvable().is_err());

    // Odd permutation parity mismatch (corner swap only, edge swap only).
    let mut bad = CubieState::solved();
    bad.cp.swap(0, 1);
    assert!(bad.validate_solvable().is_err());

    let mut bad = CubieState::solved();
    bad.ep.swap(0, 1);
    assert!(bad.validate_solvable().is_err());

    // Matching odd parities are solvable (both swapped).
    let mut paired = CubieState::solved();
    paired.cp.swap(0, 1);
    paired.ep.swap(0, 1);
    assert!(paired.validate_solvable().is_ok());
}

#[test]
fn from_cubie_round_trip_and_validation() {
    assert_eq!(
        CubeState::from_cubie(&CubieState::solved()).unwrap(),
        CubeState::solved()
    );
    assert_eq!(
        CubeState::from_cubie_parts(
            CubieState::solved().cp,
            CubieState::solved().co,
            CubieState::solved().ep,
            CubieState::solved().eo
        )
        .unwrap(),
        CubeState::solved()
    );

    let mut invalid = CubieState::solved();
    invalid.cp[0] = 9;
    assert!(CubeState::from_cubie(&invalid).is_err());
}

#[test]
fn standard_and_solver_notation_equivalence() {
    for f in Face::ALL {
        let s = f.symbol();
        let standard = CubeState::from_moves(&format!("{s}")).unwrap();
        let solver = CubeState::from_moves(&format!("{s}1")).unwrap();
        assert_eq!(standard, solver);

        let standard2 = CubeState::from_moves(&format!("{s}2")).unwrap();
        let twice = CubeState::from_moves(&format!("{s} {s}")).unwrap();
        assert_eq!(standard2, twice);

        let prime = CubeState::from_moves(&format!("{s}'")).unwrap();
        let three = CubeState::from_moves(&format!("{s}3")).unwrap();
        assert_eq!(prime, three);
    }

    assert_eq!(
        CubeState::from_moves("U D").unwrap(),
        CubeState::from_moves("U1D1").unwrap()
    );
    assert_eq!(
        CubeState::from_moves("U2 D'").unwrap(),
        CubeState::from_moves("U2D3").unwrap()
    );
    assert_eq!(
        CubeState::from_moves("R2 L'").unwrap(),
        CubeState::from_moves("R2L3").unwrap()
    );
    assert_eq!(
        CubeState::from_moves("F' B").unwrap(),
        CubeState::from_moves("F3B1").unwrap()
    );
}

#[test]
fn middle_slice_and_whole_cube_rotations() {
    for token in ["M", "E", "S", "x", "y", "z"] {
        let once = CubeState::from_moves(token).unwrap();
        assert_ne!(once, CubeState::solved(), "{token} should move stickers");
        let four = CubeState::from_moves(&format!("{token} {token} {token} {token}")).unwrap();
        assert_eq!(four, CubeState::solved(), "{token}^4 should be solved");
    }

    // R turns preserve center stickers.
    let r = CubeState::from_moves("R").unwrap();
    for face in Face::ALL {
        assert_eq!(
            r.face(face)[4],
            face.base_color().to_sticker(),
            "R must not move {} center",
            face.symbol()
        );
    }

    // x/y/z move centers in the fixed face frame.
    let x = CubeState::from_moves("x").unwrap();
    assert_eq!(x.face(Face::B)[4], Sticker::White);
    let y = CubeState::from_moves("y").unwrap();
    // y = -90 about +Y: U center stays U, F center moves to L? -> check changed.
    assert_eq!(y.face(Face::U)[4], Sticker::White);
    let z = CubeState::from_moves("z").unwrap();
    assert_eq!(z.face(Face::U)[4], Sticker::Orange);

    // Slice/rotation identities around the same axis.
    assert_eq!(
        CubeState::from_moves("M").unwrap(),
        CubeState::from_moves("R L' x'").unwrap()
    );
    assert_eq!(
        CubeState::from_moves("E").unwrap(),
        CubeState::from_moves("U D' y'").unwrap()
    );
    assert_eq!(
        CubeState::from_moves("S").unwrap(),
        CubeState::from_moves("F' B z").unwrap()
    );

    // Prime is the inverse for every supported symbol.
    for token in ["U", "D", "F", "R", "B", "L", "M", "E", "S", "x", "y", "z"] {
        let state = CubeState::from_moves(&format!("{token} {token}'")).unwrap();
        assert_eq!(state, CubeState::solved(), "{token} inverse failed");
    }
}

#[test]
fn move_order_and_transactional_application() {
    let mut state = CubeState::solved();
    for _ in 0..6 {
        state.apply_moves("R U R' U'").unwrap();
    }
    assert_eq!(state, CubeState::solved());

    let mut snapshot = CubeState::from_moves("R U").unwrap();
    let before = snapshot;
    assert!(snapshot.apply_moves("U NOPE").is_err());
    assert_eq!(snapshot, before);

    assert!(snapshot.apply_move("").is_err());
    assert!(snapshot.apply_move("U4").is_err());
    assert!(snapshot.apply_move("U''").is_err());
    assert!(snapshot.apply_move("U2'").is_err());
    assert!(snapshot.apply_move("U1R1").is_err());
    assert!(snapshot.apply_move("U1D").is_err());
    assert!(snapshot.apply_move("r").is_err());
    assert!(snapshot.apply_move("M1").is_err());
    assert!(snapshot.apply_move("E3").is_err());
    assert!(snapshot.apply_move("x1").is_err());
    assert!(snapshot.apply_move("y3").is_err());
}

#[test]
fn multi_move_scramble_matches_cubie_state() {
    let steps: &[(Face, u8, &str)] = &[
        (Face::R, 1, "R"),
        (Face::U, 3, "U'"),
        (Face::F, 2, "F2"),
        (Face::L, 1, "L1"),
        (Face::B, 3, "B3"),
        (Face::D, 1, "D"),
        (Face::F, 1, "F"),
        (Face::R, 2, "R2"),
        (Face::U, 1, "U"),
        (Face::B, 1, "B"),
        (Face::L, 3, "L'"),
        (Face::D, 2, "D2"),
        (Face::R, 3, "R'"),
        (Face::F, 3, "F'"),
        (Face::U, 2, "U2"),
    ];

    let mut cubie = CubieState::solved();
    let mut seq = Vec::new();
    for &(face, turns, token) in steps {
        cubie.apply_face_turn(face, turns);
        seq.push(token);
    }
    assert!(cubie.validate_solvable().is_ok());

    let expected = CubeState::from_cubie(&cubie).unwrap();
    let actual = CubeState::from_moves(&seq.join(" ")).unwrap();
    assert_eq!(actual, expected);

    // turns >= 4 normalization.
    let mut c4 = CubieState::solved();
    c4.apply_face_turn(Face::R, 4);
    assert_eq!(c4, CubieState::solved());
    let mut c5 = CubieState::solved();
    c5.apply_face_turn(Face::R, 5);
    let mut c1 = CubieState::solved();
    c1.apply_face_turn(Face::R, 1);
    assert_eq!(c5, c1);
}

#[test]
fn scene_structural_validation() {
    assert!(Scene::default().validate().is_ok());

    let mut s = Scene::default();
    s.style.width = 0.0;
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.style.stroke_width = -1.0;
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.view.camera.fov_deg = 180.0;
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.view.camera.distance = 0.1;
    s.view.camera.near = 0.1;
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.view.camera.elevation_deg = 95.0;
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles {
            neg: f64::NAN,
            mid: 0.0,
            pos: 0.0,
        },
    });
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.annotations.push(Annotation::Label {
        face: Face::U,
        index: 9,
        text: "bad".into(),
    });
    assert!(s.validate().is_err());

    let mut s = Scene::default();
    s.annotations.push(Annotation::StickerArrow {
        from: (Face::U, 0),
        to: (Face::F, 9),
        color: None,
    });
    assert!(s.validate().is_err());
}

#[test]
fn pose_validation_24_orientations() {
    assert_eq!(
        Pose::default(),
        Pose::UpFront {
            up: Face::U,
            front: Face::F
        }
    );
    assert!(Pose::default().validate().is_ok());

    let mut valid_count = 0;
    for up in Face::ALL {
        for front in Face::ALL {
            let pose = Pose::UpFront { up, front };
            let u = up.normal();
            let f = front.normal();
            let dot = u[0] * f[0] + u[1] * f[1] + u[2] * f[2];
            if dot == 0 {
                assert!(pose.validate().is_ok(), "{:?}", pose);
                valid_count += 1;
            } else {
                assert!(pose.validate().is_err(), "{:?}", pose);
            }
        }
        assert!(Pose::UpFront { up, front: up }.validate().is_err());
        assert!(Pose::UpFront {
            up,
            front: up.opposite()
        }
        .validate()
        .is_err());
    }
    assert_eq!(valid_count, 24);

    assert!(Pose::Quat([0.0, 0.0, 0.0, 1.0]).validate().is_ok());
    assert!(Pose::Quat([0.0, 0.0, 0.0, 0.0]).validate().is_err());
    assert!(Pose::Quat([f64::NAN, 0.0, 0.0, 1.0]).validate().is_err());
    assert!(Pose::EulerDeg([0.0, 0.0, 0.0]).validate().is_ok());
    assert!(Pose::EulerDeg([f64::INFINITY, 0.0, 0.0])
        .validate()
        .is_err());
}

#[test]
fn built_in_defaults_match_design() {
    let scene = Scene::default();
    assert_eq!(scene.state, CubeState::solved());
    assert_eq!(scene.layer_turn, None);
    assert_eq!(scene.pose, Pose::up_front(Face::U, Face::F));
    assert!(scene.annotations.is_empty());

    let view = &scene.view;
    assert_eq!(view.mode, ViewMode::ThreeD);
    assert_eq!(view.projection, Projection::Orthographic);
    assert_eq!(view.camera.azimuth_deg, 35.0);
    assert_eq!(view.camera.elevation_deg, 25.0);
    assert_eq!(view.camera.distance, 8.0);
    assert_eq!(view.camera.fov_deg, 35.0);
    assert_eq!(view.camera.near, 0.1);

    let style = &scene.style;
    assert_eq!(style.width, 400.0);
    assert_eq!(style.height, 400.0);
    assert_eq!(style.background, "transparent");
    assert_eq!(style.stroke_width, 2.0);
    assert_eq!(style.sticker_gap, 0.08);
    assert_eq!(style.corner_radius, 0.06);
    assert_eq!(style.text_mode, TextMode::Text);
    assert_eq!(style.font_family, "sans-serif");
    assert_eq!(style.font, None);

    let p = &style.palette;
    assert_eq!(p.w, "#FFFFFF");
    assert_eq!(p.y, "#FFD500");
    assert_eq!(p.g, "#009B48");
    assert_eq!(p.r, "#B71234");
    assert_eq!(p.b, "#0046AD");
    assert_eq!(p.o, "#FF5800");
    assert_eq!(p.gray, "#9E9E9E");
    assert_eq!(p.body, "#1A1A1A");
}
