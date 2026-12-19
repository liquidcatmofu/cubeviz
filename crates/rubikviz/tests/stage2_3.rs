use rubikviz::*;

fn sticker_fill_sequence(draw: &DrawList) -> Vec<String> {
    draw.commands
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::Path {
                fill: Some(fill),
                stroke: None,
                ..
            } => Some(fill.clone()),
            _ => None,
        })
        .collect()
}

fn assert_svg_sane(svg: &str) {
    assert!(svg.starts_with("<svg"), "missing <svg> root: {svg}");
    assert!(svg.trim_end().ends_with("</svg>"), "missing closing </svg>");
    assert!(!svg.contains("NaN"), "SVG contains NaN");
    assert!(!svg.contains("Infinity"), "SVG contains Infinity");
    assert!(!svg.contains("inf"), "SVG contains inf");
}

fn assert_points_finite_in_bounds(draw: &DrawList) {
    let check = |p: Point2| {
        assert!(p.x.is_finite() && p.y.is_finite(), "non-finite point {p:?}");
        assert!(
            p.x >= -0.01 && p.x <= draw.width + 0.01 && p.y >= -0.01 && p.y <= draw.height + 0.01,
            "point {p:?} outside {}x{}",
            draw.width,
            draw.height
        );
    };
    for cmd in &draw.commands {
        match cmd {
            DrawCommand::Polygon { points, .. } => points.iter().for_each(|&p| check(p)),
            DrawCommand::Path { path, .. } => {
                for seg in &path.segments {
                    match *seg {
                        PathSegment::MoveTo(p) | PathSegment::LineTo(p) => check(p),
                        PathSegment::QuadTo { ctrl, to } => {
                            check(ctrl);
                            check(to);
                        }
                        PathSegment::CubicTo { c1, c2, to } => {
                            check(c1);
                            check(c2);
                            check(to);
                        }
                        PathSegment::Close => {}
                    }
                }
            }
            DrawCommand::Text { x, y, .. } => check(Point2::new(*x, *y)),
        }
    }
}

#[test]
fn math_pose_and_camera_conversions() {
    // Axis-angle right-handed rotation around +Y by +90: +Z -> +X.
    let ry = Mat3::from_axis_angle_deg(Vec3::Y, 90.0);
    let z = ry.mul_vec(Vec3::Z);
    assert!((z.x - 1.0).abs() < 1e-12);
    assert!(z.y.abs() < 1e-12);
    assert!(z.z.abs() < 1e-12);

    // UpFront identity.
    let id = Mat3::from_pose(&Pose::up_front(Face::U, Face::F)).unwrap();
    assert!((id.mul_vec(Vec3::X) - Vec3::X).length() < 1e-12);
    assert!((id.mul_vec(Vec3::Y) - Vec3::Y).length() < 1e-12);
    assert!((id.mul_vec(Vec3::Z) - Vec3::Z).length() < 1e-12);

    // UpFront with front = R displays the original R face at world +Z while
    // keeping the original U face at world +Y.
    let pose_r = Mat3::from_pose(&Pose::up_front(Face::U, Face::R)).unwrap();
    assert!((pose_r.mul_vec(Vec3::X) - Vec3::Z).length() < 1e-12);
    assert!((pose_r.mul_vec(Vec3::Y) - Vec3::Y).length() < 1e-12);
    assert!((pose_r.mul_vec(Vec3::Z) - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-12);

    // Quat [x,y,z,w]: +90 around Y.
    let q = Pose::Quat([
        0.0,
        (45.0f64).to_radians().sin(),
        0.0,
        (45.0f64).to_radians().cos(),
    ]);
    let qm = Mat3::from_pose(&q).unwrap();
    assert!((qm.mul_vec(Vec3::Z) - Vec3::X).length() < 1e-12);

    // EulerDeg [rx,ry,rz]: single Y rotation.
    let em = Mat3::from_pose(&Pose::EulerDeg([0.0, 90.0, 0.0])).unwrap();
    assert!((em.mul_vec(Vec3::Z) - Vec3::X).length() < 1e-12);

    // Camera spherical direction and up fallback.
    let front = Camera {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        ..Camera::default()
    };
    assert!((front.direction() - Vec3::Z).length() < 1e-12);
    assert!((front.up_vector() - Vec3::Y).length() < 1e-12);

    let right = Camera {
        azimuth_deg: 90.0,
        elevation_deg: 0.0,
        ..Camera::default()
    };
    assert!((right.direction() - Vec3::X).length() < 1e-12);

    let top = Camera {
        azimuth_deg: 0.0,
        elevation_deg: 90.0,
        ..Camera::default()
    };
    assert!((top.direction() - Vec3::Y).length() < 1e-12);
    assert!((top.up_vector() - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-12);
}

#[test]
fn default_3d_draw_and_svg_basics() {
    let scene = Scene::default();
    let draw = build_draw_list(&scene).unwrap();
    assert_eq!(draw.width, 400.0);
    assert_eq!(draw.height, 400.0);
    assert_eq!(draw.background, "transparent");
    assert!(!draw.commands.is_empty());
    assert_points_finite_in_bounds(&draw);

    // Default orthographic view sees U, F, R (white, green, red + body).
    let fills = sticker_fill_sequence(&draw);
    let palette = &scene.style.palette;
    assert!(fills.iter().any(|c| c == &palette.w));
    assert!(fills.iter().any(|c| c == &palette.g));
    assert!(fills.iter().any(|c| c == &palette.r));
    assert!(fills.iter().all(|c| c != &palette.y));
    assert!(fills.iter().all(|c| c != &palette.b));
    assert!(fills.iter().all(|c| c != &palette.o));

    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("<polygon"));
    assert!(svg.contains("<path"));
    // Rounded stickers use quadratic Bezier commands.
    assert!(svg.contains(" Q "));
    assert!(svg.contains(" xmlns=\"http://www.w3.org/2000/svg\""));
}

#[test]
fn perspective_vs_orthographic_bsp_center_slab_order() {
    // Camera on +Z axis looking straight at F.  Only F stickers are visible.
    // Color rows: U layer (row 0) = Red, middle (row 1) = Blue, D (row 2) = Green.
    let mut state = CubeState::solved();
    for i in 0..3 {
        state.set(Face::F, i, Sticker::Red);
        state.set(Face::F, 3 + i, Sticker::Blue);
        state.set(Face::F, 6 + i, Sticker::Green);
    }
    let camera = Camera {
        azimuth_deg: 0.0,
        elevation_deg: 0.0,
        distance: 8.0,
        ..Camera::default()
    };

    let mut ortho = Scene::default();
    ortho.state = state;
    ortho.view.camera = camera;
    ortho.view.projection = Projection::Orthographic;
    ortho.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles::default(),
    });
    let ortho_fills = sticker_fill_sequence(&build_draw_list(&ortho).unwrap());
    let p = &ortho.style.palette;
    assert_eq!(ortho_fills.len(), 9);
    // Ortho: D row (green), middle row (blue), U row (red).
    assert!(ortho_fills[0..3].iter().all(|c| c == &p.g));
    assert!(ortho_fills[3..6].iter().all(|c| c == &p.b));
    assert!(ortho_fills[6..9].iter().all(|c| c == &p.r));

    let mut persp = ortho.clone();
    persp.view.projection = Projection::Perspective;
    let persp_fills = sticker_fill_sequence(&build_draw_list(&persp).unwrap());
    assert_eq!(persp_fills.len(), 9);
    // Perspective camera is in the middle slab (c_y = 0 ∈ [-0.5, 0.5]):
    // D row (green), then U row (red), then middle row (blue) last.
    assert!(persp_fills[0..3].iter().all(|c| c == &p.g));
    assert!(persp_fills[3..6].iter().all(|c| c == &p.r));
    assert!(persp_fills[6..9].iter().all(|c| c == &p.b));

    // Direct 1D BSP rule checks including ±0.5 boundaries.
    assert_eq!(render::bsp_layer_order_perspective(-1.0), [1, 0, -1]);
    assert_eq!(render::bsp_layer_order_perspective(-0.5), [-1, 1, 0]);
    assert_eq!(render::bsp_layer_order_perspective(0.0), [-1, 1, 0]);
    assert_eq!(render::bsp_layer_order_perspective(0.5), [-1, 1, 0]);
    assert_eq!(render::bsp_layer_order_perspective(1.0), [-1, 0, 1]);
    assert_eq!(render::bsp_layer_order_orthographic(0.0), [-1, 0, 1]);
    assert_eq!(render::bsp_layer_order_orthographic(0.1), [-1, 0, 1]);
    assert_eq!(render::bsp_layer_order_orthographic(-0.1), [1, 0, -1]);
}

#[test]
fn boundary_views_top_side_and_partial_angles() {
    // Top view (elevation = 90°): only U face visible.
    let mut top = Scene::default();
    top.view.camera.azimuth_deg = 0.0;
    top.view.camera.elevation_deg = 90.0;
    let top_draw = build_draw_list(&top).unwrap();
    assert_points_finite_in_bounds(&top_draw);
    let top_fills = sticker_fill_sequence(&top_draw);
    assert_eq!(top_fills.len(), 9);
    assert!(top_fills.iter().all(|c| c == &top.style.palette.w));
    let top_svg = render_svg(&top).unwrap();
    assert_svg_sane(&top_svg);

    // Side view (elevation 0, azimuth 0): only F face visible.
    let mut side = Scene::default();
    side.view.camera.azimuth_deg = 0.0;
    side.view.camera.elevation_deg = 0.0;
    let side_fills = sticker_fill_sequence(&build_draw_list(&side).unwrap());
    assert_eq!(side_fills.len(), 9);
    assert!(side_fills.iter().all(|c| c == &side.style.palette.g));

    // Partial layer angles including 0°, 90°, negative, and >360°.
    for angle in [0.0, 90.0, -45.0, 480.0] {
        let mut scene = Scene::default();
        scene.layer_turn = Some(LayerTurn {
            axis: Axis::Y,
            angles_deg: LayerAngles {
                neg: 0.0,
                mid: 0.0,
                pos: angle,
            },
        });
        scene.state = CubeState::from_moves("R U F'").unwrap();
        let draw = build_draw_list(&scene).unwrap();
        assert_points_finite_in_bounds(&draw);
        let svg = render_svg(&scene).unwrap();
        assert_svg_sane(&svg);
    }

    // Cut surface predicate: multiples of 90 (within eps) produce no cut.
    assert!(!render::layer_delta_has_cut(0.0));
    assert!(!render::layer_delta_has_cut(90.0));
    assert!(!render::layer_delta_has_cut(-90.0));
    assert!(!render::layer_delta_has_cut(180.0));
    assert!(!render::layer_delta_has_cut(90.00005));
    assert!(!render::layer_delta_has_cut(-0.00005));
    assert!(render::layer_delta_has_cut(-45.0));
    assert!(render::layer_delta_has_cut(480.0));
    assert!(render::layer_delta_has_cut(0.001));

    // Camera exactly on a separation plane (perspective eye at y = 0.5):
    // cut surfaces are back-face culled by the strict > 0 test and the
    // renderer still produces finite output.
    let mut plane = Scene::default();
    plane.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles {
            neg: 0.0,
            mid: 0.0,
            pos: 45.0,
        },
    });
    plane.view.projection = Projection::Perspective;
    plane.view.camera.azimuth_deg = 0.0;
    plane.view.camera.elevation_deg = 90.0;
    plane.view.camera.distance = 0.5;
    plane.view.camera.near = 0.1;
    let plane_draw = build_draw_list(&plane).unwrap();
    assert_points_finite_in_bounds(&plane_draw);
    assert_svg_sane(&render_svg(&plane).unwrap());
}

#[test]
fn simultaneous_opposite_partial_turn_render() {
    // U1D3 mid-turn: pos = -35°, neg = -35°, mid = 0°.
    let mut scene = Scene::default();
    scene.state = CubeState::from_moves("R U R'").unwrap();
    scene.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles {
            neg: -35.0,
            mid: 0.0,
            pos: -35.0,
        },
    });
    let draw = build_draw_list(&scene).unwrap();
    assert_points_finite_in_bounds(&draw);
    // Both layer interfaces are misaligned -> cut surfaces exist.
    assert!(render::layer_delta_has_cut(-35.0 - 0.0));
    assert!(render::layer_delta_has_cut(0.0 - -35.0));
    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
}

#[test]
fn scrambled_state_svg_output() {
    let mut scene = Scene::default();
    scene.state = CubeState::from_moves("R U R' U' F2 D' L B2").unwrap();
    let draw = build_draw_list(&scene).unwrap();
    assert_points_finite_in_bounds(&draw);
    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("<polygon"));
    assert!(svg.contains("<path"));
    assert!(svg.contains(&scene.style.palette.body));
}

#[test]
fn net2d_ignores_pose_layer_camera_and_has_all_colors() {
    let base = Scene {
        view: View {
            mode: ViewMode::Net2D,
            ..View::default()
        },
        ..Scene::default()
    };
    let base_svg = render_svg(&base).unwrap();
    assert_svg_sane(&base_svg);

    // Every face color appears exactly 9 times as a sticker fill.
    let p = &base.style.palette;
    for color in [&p.w, &p.y, &p.g, &p.r, &p.b, &p.o] {
        let needle = format!("fill=\"{color}\"");
        assert_eq!(
            base_svg.matches(&needle).count(),
            9,
            "expected 9 sticker fills of {color}"
        );
    }

    // LayerTurn, Pose, camera and projection must not affect the net.
    let mut altered = base.clone();
    altered.layer_turn = Some(LayerTurn {
        axis: Axis::X,
        angles_deg: LayerAngles {
            neg: 33.0,
            mid: -17.0,
            pos: 71.0,
        },
    });
    altered.pose = Pose::EulerDeg([12.0, 34.0, 56.0]);
    altered.view.projection = Projection::Perspective;
    altered.view.camera = Camera {
        azimuth_deg: 123.0,
        elevation_deg: -42.0,
        distance: 6.0,
        fov_deg: 50.0,
        near: 0.2,
    };
    assert_eq!(base_svg, render_svg(&altered).unwrap());

    // Annotations still work in the net.
    altered.annotations = vec![
        Annotation::Label {
            face: Face::U,
            index: 4,
            text: "U".into(),
        },
        Annotation::Highlight {
            face: Face::F,
            index: 0,
            color: "#FF00FF".into(),
        },
    ];
    let annotated_svg = render_svg(&altered).unwrap();
    assert_svg_sane(&annotated_svg);
    assert!(annotated_svg.contains(">U</text>"));
    assert!(annotated_svg.contains("stroke=\"#FF00FF\""));
}

#[test]
fn labels_highlights_and_xml_escaping() {
    let mut scene = Scene::default();
    scene.annotations = vec![
        Annotation::Highlight {
            face: Face::F,
            index: 4,
            color: "#FF00FF".into(),
        },
        Annotation::Label {
            face: Face::F,
            index: 4,
            text: "a<b>&\"'".into(),
        },
        Annotation::Label {
            face: Face::U,
            index: 0,
            text: "X".into(),
        },
    ];
    let draw = build_draw_list(&scene).unwrap();
    assert_points_finite_in_bounds(&draw);

    // Highlight and label must come after the sticker fill in the same BSP
    // order (here just verify relative ordering in the command stream).
    let mut highlight_index = None;
    let mut label_index = None;
    for (i, cmd) in draw.commands.iter().enumerate() {
        match cmd {
            DrawCommand::Path {
                fill: None,
                stroke: Some(s),
                ..
            } if s == "#FF00FF" => highlight_index = Some(i),
            DrawCommand::Text { text, .. } if text == "a<b>&\"'" => label_index = Some(i),
            _ => {}
        }
    }
    let hl = highlight_index.expect("highlight missing");
    let lb = label_index.expect("label missing");
    // Find the sticker fill immediately preceding the highlight (outline sits
    // between the fill and the highlight).
    let mut sticker_idx = None;
    for i in (0..hl).rev() {
        if let DrawCommand::Path {
            fill: Some(f),
            stroke: None,
            ..
        } = &draw.commands[i]
        {
            if f == &scene.style.palette.g {
                sticker_idx = Some(i);
                break;
            }
        }
    }
    let si = sticker_idx.expect("sticker fill before highlight");
    assert!(
        si < hl && hl < lb,
        "order must be sticker -> highlight -> label"
    );

    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("stroke=\"#FF00FF\""));
    assert!(svg.contains(">a&lt;b&gt;&amp;&quot;&apos;</text>"));
    assert!(svg.contains(">X</text>"));
    assert!(svg.contains("font-family=\"sans-serif\""));

    // Hidden sticker: no sticker path / annotation emitted for it.
    let mut hidden = scene.clone();
    hidden.state.set(Face::F, 4, Sticker::Hidden);
    hidden.annotations = vec![
        Annotation::Highlight {
            face: Face::F,
            index: 4,
            color: "#FF00FF".into(),
        },
        Annotation::Label {
            face: Face::F,
            index: 4,
            text: "hidden".into(),
        },
    ];
    let hidden_svg = render_svg(&hidden).unwrap();
    assert_svg_sane(&hidden_svg);
    assert!(!hidden_svg.contains("stroke=\"#FF00FF\""));
    assert!(!hidden_svg.contains(">hidden</text>"));
}

#[test]
fn svg_writer_escapes_and_handles_non_finite_commands() {
    let draw = DrawList {
        width: 100.0,
        height: 50.0,
        background: "#123456".into(),
        commands: vec![
            DrawCommand::Polygon {
                points: vec![
                    Point2::new(0.0, 0.0),
                    Point2::new(f64::NAN, f64::INFINITY),
                    Point2::new(50.0, 25.0),
                ],
                fill: Some("#ABCDEF".into()),
                stroke: Some("#000000".into()),
                stroke_width: 1.0,
            },
            DrawCommand::Text {
                x: 10.0,
                y: 20.0,
                text: "a&b<c>\"'".into(),
                font_size: 12.0,
                fill: "#111111".into(),
                font_family: "F&\"ont".into(),
                anchor: TextAnchor::Middle,
            },
        ],
    };
    let mut out = String::new();
    write_svg(&draw, &mut out).unwrap();
    assert_svg_sane(&out);
    assert!(out.contains("fill=\"#123456\""));
    assert!(out.contains("fill=\"#ABCDEF\""));
    assert!(out.contains(">a&amp;b&lt;c&gt;&quot;&apos;</text>"));
    assert!(out.contains("font-family=\"F&amp;&quot;ont\""));
    assert_eq!(escape_xml("&<>\"'"), "&amp;&lt;&gt;&quot;&apos;");
    assert_eq!(escape_xml("ok\x00\x07\t\n!"), "ok\t\n!");
}

#[test]
fn non_ascii_palette_color_and_large_quaternion_do_not_panic_or_overflow() {
    // Regression: non-ASCII "#あ" in palette.w with a U-face label must not panic.
    let mut scene = Scene::default();
    scene.style.palette.w = "#あ".into();
    scene.annotations.push(Annotation::Label {
        face: Face::U,
        index: 4,
        text: "U".into(),
    });
    let svg = render_svg(&scene).unwrap();
    assert_svg_sane(&svg);

    // Regression: huge finite quaternion components must not overflow norm^2 to Inf.
    let m = Mat3::from_quat([1e200, 0.0, 0.0, 1e200]).expect("should normalize cleanly");
    for row in m.m {
        for v in row {
            assert!(v.is_finite(), "non-finite matrix entry {v}");
        }
    }
}
