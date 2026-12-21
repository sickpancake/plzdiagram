use plzdiagram_core::{Geometry, ResolvedLayout};
use plzdiagram_domains::electrical::layout::layout;
use plzdiagram_domains::flowchart::layout::layout as flowchart_layout;
use plzdiagram_export::{Canvas, ExportError, ExportFormat::*, ExportOptions, Exporter};
use resvg::tiny_skia::Pixmap;

const SPEC: &str = include_str!("../../../examples/electrical/series-loop.json");

fn example() -> ResolvedLayout {
    layout(&serde_json::from_str(SPEC).unwrap()).unwrap()
}

fn raster(canvas: Canvas) -> Pixmap {
    let options = ExportOptions {
        canvas,
        ..Default::default()
    };
    let bytes = options.export(&example(), Png).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    Pixmap::decode_png(&bytes).unwrap()
}

#[test]
fn svg_matches_golden_and_png_contains_symbols_and_text() {
    let options = ExportOptions::default();
    let svg = options.export(&example(), Svg).unwrap();
    assert_eq!(
        String::from_utf8(svg).unwrap(),
        include_str!("../../../examples/electrical/series-loop.svg").replace("\r\n", "\n")
    );
    let image = raster(Canvas::default());
    assert_eq!((image.width(), image.height()), (792, 672));
    assert_eq!(image.pixel(0, 0).unwrap().red(), 255);
    // Top wire, then the isolated "470 Ω" label above it.
    assert_eq!(image.pixel(150, 132).unwrap().red(), 0);
    assert!((50..100).any(|y| (260..400).any(|x| image.pixel(x, y).unwrap().red() < 128)));
    for format in [Svg, Png, LayoutJson] {
        assert_eq!(
            options.export(&example(), format).unwrap(),
            options.export(&example(), format).unwrap()
        );
    }
}

#[test]
fn sizing_letterboxing_and_alpha() {
    for (width, height, scale, expected) in [
        (Some(396), None, 1.0, (396, 336)),
        (None, Some(336), 2.0, (792, 672)),
        (None, None, 2.0, (1584, 1344)),
        (Some(500), Some(200), 1.0, (500, 200)),
    ] {
        let image = raster(Canvas {
            width,
            height,
            scale,
            background: None,
            ..Default::default()
        });
        assert_eq!((image.width(), image.height()), expected);
        assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
        assert!(image.pixels().iter().any(|p| (1..255).contains(&p.alpha())));
        if width == Some(500) {
            // A centered drawing leaves transparent space on both sides.
            assert!((0..200).all(|y| image.pixel(100, y).unwrap().alpha() == 0));
            assert!((0..200).any(|y| image.pixel(185, y).unwrap().alpha() > 0));
        }
    }
    let image = raster(Canvas {
        width: Some(500),
        height: Some(200),
        background: Some([12, 34, 56]),
        ..Default::default()
    });
    for x in [0, 499] {
        let p = image.pixel(x, 0).unwrap();
        assert_eq!([p.red(), p.green(), p.blue(), p.alpha()], [12, 34, 56, 255]);
    }
}

#[test]
fn json_round_trips_both_contracts_and_metadata() {
    let options = ExportOptions::default();
    let sample = include_bytes!("../../../examples/electrical/series-loop.layout.json");
    assert_eq!(options.export(&example(), LayoutJson).unwrap(), sample);
    for scene in [
        example(),
        serde_json::from_str(include_str!("../../../tests/contracts/plane.json")).unwrap(),
        serde_json::from_str(include_str!("../../../tests/contracts/space.json")).unwrap(),
    ] {
        for pretty in [false, true] {
            let options = ExportOptions {
                pretty,
                ..Default::default()
            };
            let bytes = options.export(&scene, LayoutJson).unwrap();
            assert_eq!(bytes.contains(&b'\n'), pretty);
            let restored: ResolvedLayout = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                serde_json::to_value(&restored).unwrap(),
                serde_json::to_value(&scene).unwrap()
            );
        }
    }
}

#[test]
fn flowchart_exports_use_the_shared_formats() {
    let spec =
        serde_json::from_str(include_str!("../../../examples/flowchart/review-loop.json")).unwrap();
    let scene = flowchart_layout(&spec).unwrap();
    let options = ExportOptions::default();
    let svg = options.export(&scene, Svg).unwrap();
    assert!(String::from_utf8(svg).unwrap().contains("flowchart-arrow"));
    let png = options.export(&scene, Png).unwrap();
    assert!(Pixmap::decode_png(&png).unwrap().width() > 0);
    let json = options.export(&scene, LayoutJson).unwrap();
    let restored: ResolvedLayout = serde_json::from_slice(&json).unwrap();
    restored.check_geometry().unwrap();
    let pdf = options.export(&scene, Pdf).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn vector_page_uses_points_and_fixed_margins() {
    let options = ExportOptions {
        canvas: Canvas {
            width: Some(800),
            height: Some(400),
            ..Default::default()
        },
        pdf_margin: 18.0,
        ..Default::default()
    };
    let bytes = options.export(&example(), Pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.trim_end().ends_with("%%EOF"));
    assert!(text.contains("/MediaBox [0 0 636 336]"));
    assert!(!text.contains("/Subtype /Image"));
    let offset = text
        .rsplit_once("startxref")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(bytes[offset..].starts_with(b"xref"));
}

#[test]
fn invalid_options_and_geometry_are_rejected() {
    for (width, scale, padding) in [
        (0, 1.0, 0.0),
        (1, f64::NAN, 0.0),
        (100, 0.0, 1.0),
        (100, 1.0, -1.0),
        (100, 1.0, f64::MAX),
        (20000, 1.0, 0.0),
        (7000, 1.0, 0.0),
    ] {
        let opts = ExportOptions {
            canvas: Canvas {
                width: Some(width),
                scale,
                padding,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(opts.export(&example(), Png).is_err());
    }
    for invalid in [f64::NAN, f64::INFINITY, 0.0] {
        let mut diagram = example();
        let Geometry::Plane(scene) = &mut diagram.geometry else {
            unreachable!()
        };
        scene.routes[0][0][1] = invalid;
        for format in [Svg, Png, Pdf, LayoutJson] {
            assert!(matches!(
                ExportOptions::default().export(&diagram, format),
                Err(ExportError::Diagram(_))
            ));
        }
    }
}

#[test]
fn zero_padding_keeps_wide_labels_and_strokes_inside_the_canvas() {
    let mut diagram = example();
    diagram.spec.nodes[2].label = Some("W".repeat(32));
    let options = ExportOptions {
        canvas: Canvas {
            padding: 0.0,
            background: None,
            ..Default::default()
        },
        ..Default::default()
    };
    let bytes = options.export(&diagram, Png).unwrap();
    let image = Pixmap::decode_png(&bytes).unwrap();
    let (w, h) = (image.width(), image.height());
    for y in 0..h {
        for x in [0, w - 1] {
            assert_eq!(image.pixel(x, y).unwrap().alpha(), 0);
        }
    }
    for x in 0..w {
        for y in [0, h - 1] {
            assert_eq!(image.pixel(x, y).unwrap().alpha(), 0);
        }
    }
}

#[cfg(unix)]
#[test]
fn new_exports_follow_the_same_umask_as_regular_files() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let reference = dir.path().join("regular");
    std::fs::write(&reference, b"").unwrap();
    let expected = reference.metadata().unwrap().permissions().mode() & 0o777;
    let options = ExportOptions::default();
    let diagram = example();
    for name in ["scene.svg", "scene.png", "scene.pdf", "scene.layout.json"] {
        let path = dir.path().join(name);
        options.write_file(&diagram, &path, None, None).unwrap();
        assert_eq!(
            path.metadata().unwrap().permissions().mode() & 0o777,
            expected,
            "{name}"
        );
    }
}

#[cfg(unix)]
#[test]
fn replacing_an_export_keeps_private_and_shared_modes() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.svg");
    for mode in [0o600, 0o640, 0o664] {
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        ExportOptions::default()
            .write_file(&example(), &path, None, None)
            .unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, mode);
        assert!(std::fs::read(&path).unwrap().starts_with(b"<svg "));
    }
}

#[test]
fn file_api_infers_format_and_preserves_read_only_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.layout.json");
    let options = ExportOptions::default();
    let diagram = example();
    options.write_file(&diagram, &path, None, None).unwrap();
    let original = std::fs::read(&path).unwrap();
    assert_eq!(original, serde_json::to_vec(&diagram).unwrap());
    let permissions = path.metadata().unwrap().permissions();
    let mut locked = permissions.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    let result = options.write_file(&diagram, &path, Some(Svg), None);
    std::fs::set_permissions(&path, permissions).unwrap();
    assert!(matches!(result, Err(ExportError::Io(_))));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    options
        .write_file(&diagram, &path, Some(Svg), None)
        .unwrap();
    assert!(std::fs::read(&path).unwrap().starts_with(b"<svg "));
}

#[test]
fn parallel_circuit_exports_share_the_resolved_ladder() {
    let json = include_str!("../../../examples/electrical/parallel.json");
    let diagram = layout(&serde_json::from_str(json).unwrap()).unwrap();
    let options = ExportOptions::default();
    let bytes = options.export(&diagram, Png).unwrap();
    let image = Pixmap::decode_png(&bytes).unwrap();
    assert_eq!((image.width(), image.height()), (962, 615));
    let pdf = options.export(&diagram, Pdf).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/MediaBox [0 0 721.5 461.25]"));
    let json = options.export(&diagram, LayoutJson).unwrap();
    assert_eq!(json, serde_json::to_vec(&diagram).unwrap());
    let svg = options.export(&diagram, Svg).unwrap();
    let expected = include_str!("../../../examples/electrical/parallel.svg");
    assert_eq!(
        String::from_utf8(svg).unwrap(),
        expected.replace("\r\n", "\n")
    );
}

#[test]
fn auto_fit_adds_the_same_margin_on_all_sides() {
    let mut scene = example();
    scene.spec.nodes[2].label = Some("Long indicator name".into());
    let dimensions = |padding| {
        let canvas = Canvas {
            padding,
            ..Default::default()
        };
        let options = ExportOptions {
            canvas,
            ..Default::default()
        };
        let image = Pixmap::decode_png(&options.export(&scene, Png).unwrap()).unwrap();
        (image.width(), image.height())
    };
    let (w, h) = dimensions(10.);
    assert_eq!(dimensions(20.), (w + 60, h + 60));
}

#[test]
fn dark_and_transparent_circuits_use_current_color() {
    let options = ExportOptions {
        canvas: Canvas::dark(),
        ..Default::default()
    };
    let spec =
        serde_json::from_str(include_str!("../../../examples/electrical/meters.json")).unwrap();
    let scene = layout(&spec).unwrap();
    let svg = String::from_utf8(options.export(&scene, Svg).unwrap()).unwrap();
    assert!(svg.contains(r#"color="white""#));
    assert!(svg.contains(r#"stroke="currentColor""#));
    assert!(svg.contains(r#"fill="currentColor""#));
    assert!(!svg.contains("black"));
    let png = Pixmap::decode_png(&options.export(&scene, Png).unwrap()).unwrap();
    assert_eq!(png.pixel(0, 0).unwrap().red(), 17);
    assert!(png.pixels().iter().any(|p| p.red() == 255));
    assert!(options.export(&scene, Pdf).unwrap().starts_with(b"%PDF"));
    let clear = ExportOptions {
        canvas: Canvas {
            background: None,
            ..Canvas::light()
        },
        ..Default::default()
    };
    let svg = String::from_utf8(clear.export(&scene, Svg).unwrap()).unwrap();
    assert!(!svg.contains(" color="));
    assert_eq!(Canvas::light(), Canvas::default());
}

#[test]
fn caption_options_apply_to_drawing_formats_only() {
    let options = plzdiagram_export::DrawingOptions {
        caption: Some("Series loop"),
        ..Default::default()
    };
    let export = |format| ExportOptions::default().export_with_options(&example(), format, options);
    assert!(
        String::from_utf8(export(Svg).unwrap())
            .unwrap()
            .contains(">Series loop</text>")
    );
    assert!(Pixmap::decode_png(&export(Png).unwrap()).unwrap().height() > 672);
    assert!(export(Pdf).unwrap().starts_with(b"%PDF"));
    assert!(export(LayoutJson).is_err());
}

#[test]
fn contrast_and_text_size_are_independent() {
    use plzdiagram_export::DrawingOptions;
    for dark in [false, true] {
        let canvas = if dark {
            Canvas::dark()
        } else {
            Canvas::light()
        };
        let export = ExportOptions {
            canvas,
            ..Default::default()
        };
        for high_contrast in [false, true] {
            for large_text in [false, true] {
                let options = DrawingOptions {
                    high_contrast,
                    large_text,
                    ..Default::default()
                };
                let draw = |format| {
                    export
                        .export_with_options(&example(), format, options)
                        .unwrap()
                };
                let svg = String::from_utf8(draw(Svg)).unwrap();
                assert_eq!(svg.contains(r#"stroke-width="2.25""#), high_contrast);
                assert_eq!(svg.contains(r#"font-size="14""#), large_text);
                let image = Pixmap::decode_png(&draw(Png)).unwrap();
                let background = image.pixel(0, 0).unwrap().red();
                assert_eq!(
                    background,
                    if dark {
                        if high_contrast { 0 } else { 17 }
                    } else {
                        255
                    }
                );
                assert!(
                    image
                        .pixels()
                        .iter()
                        .any(|p| p.red().abs_diff(background) > 220)
                );
            }
        }
    }
}
