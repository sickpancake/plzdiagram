use std::{fs, process::Command};

#[test]
fn render_preserves_input_and_reports_failures() {
    let dir = std::env::temp_dir().join(format!("plzdiagram-render-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("input.json");
    let svg = dir.join("out.svg");
    let run = |output: &str| {
        Command::new(env!("CARGO_BIN_EXE_render"))
            .current_dir(&dir)
            .args(["input.json", output])
            .output()
            .unwrap()
    };
    let example = include_str!("../../../examples/electrical/series-loop.json");
    assert_eq!(run("out.svg").status.code(), Some(2));
    assert!(!svg.exists());
    fs::write(&input, example).unwrap();
    fs::hard_link(&input, dir.join("alias")).unwrap();
    for path in ["input.json", "alias", "missing/out.svg"] {
        let result = run(path);
        assert_eq!(result.status.code(), Some(2));
        assert!(!result.stderr.is_empty());
        assert_eq!(fs::read_to_string(&input).unwrap(), example);
    }
    assert!(run("out.svg").status.success());
    let original = fs::read_to_string(&svg).unwrap();
    assert!(original.starts_with("<svg "));
    for (text, code, path) in [
        (
            example.replace("electrical", "math"),
            "unsupported_domain",
            "/domain",
        ),
        (
            example.replace("Red", r"Red\u0000"),
            "invalid_xml_character",
            "/nodes/2/label",
        ),
    ] {
        fs::write(&input, text).unwrap();
        let result = run("out.svg");
        assert_eq!(result.status.code(), Some(1));
        let issues: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(issues[0]["code"], code);
        assert_eq!(issues[0]["path"], path);
    }
    fs::write(&input, "{").unwrap();
    assert_eq!(run("out.svg").status.code(), Some(2));
    assert_eq!(fs::read_to_string(&svg).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cli_renders_flowcharts_through_the_shared_formats() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.json"),
        include_bytes!("../../../examples/flowchart/review-loop.json"),
    )
    .unwrap();
    for output in ["flow.svg", "flow.png", "flow.layout.json", "flow.pdf"] {
        let result = Command::new(env!("CARGO_BIN_EXE_render"))
            .current_dir(dir.path())
            .args(["flow.json", output])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{output}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let svg = fs::read(dir.path().join("flow.svg")).unwrap();
    assert!(String::from_utf8(svg).unwrap().contains("flowchart-arrow"));
    let png = fs::read(dir.path().join("flow.png")).unwrap();
    assert!(resvg::tiny_skia::Pixmap::decode_png(&png).is_ok());
    let layout = fs::read(dir.path().join("flow.layout.json")).unwrap();
    let scene: plzdiagram_core::ResolvedLayout = serde_json::from_slice(&layout).unwrap();
    scene.check_geometry().unwrap();
    assert!(
        fs::read(dir.path().join("flow.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
}

#[test]
fn cli_formats_options_and_atomic_failures() {
    let dir = tempfile::tempdir().unwrap();
    let input = include_bytes!("../../../examples/electrical/series-loop.json");
    fs::write(dir.path().join("in.json"), input).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_render"))
            .current_dir(dir.path())
            .arg("in.json")
            .args(args)
            .output()
            .unwrap()
    };
    let read = |name: &str| fs::read(dir.path().join(name)).unwrap();
    for args in [
        &[
            "out.PNG",
            "--width",
            "400",
            "--height",
            "250",
            "--scale",
            "2",
            "--transparent",
        ][..],
        &["out.layout.json", "--pretty"],
        &["out.bin", "--format", "pdf", "--margin", "12"],
        &["out.svg", "--padding", "24", "--background", "#aabbcc"],
    ] {
        let result = run(args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let png = resvg::tiny_skia::Pixmap::decode_png(&read("out.PNG")).unwrap();
    assert_eq!((png.width(), png.height()), (800, 500));
    assert_eq!(png.pixel(0, 0).unwrap().alpha(), 0);
    let json = read("out.layout.json");
    assert!(json.contains(&b'\n'));
    let scene: plzdiagram_core::ResolvedLayout = serde_json::from_slice(&json).unwrap();
    scene.check_geometry().unwrap();
    assert!(read("out.bin").starts_with(b"%PDF-"));
    let svg = read("out.svg");
    assert!(String::from_utf8_lossy(&svg).contains("#aabbcc"));
    fs::hard_link(dir.path().join("in.json"), dir.path().join("alias.png")).unwrap();
    for args in [
        &["out.svg", "--background", "red"][..],
        &["out.svg", "--transparent", "--background", "#010203"],
        &["out.svg", "--format", "png", "--scale", "1000"],
        &["out.svg", "--format", "xyz"],
        &["out.svg", "--scale", "NaN"],
        &["out.svg", "--width", "0"],
        &["out.svg", "--height"],
        &["out.svg", "--pretty"],
        &["out.svg", "--margin", "1"],
        &["out.layout.json", "--padding", "20"],
        &["alias.png"],
        &["out.unknown"],
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(!result.stderr.is_empty());
        assert_eq!(read("in.json"), input);
        assert_eq!(read("out.svg"), svg);
    }
}
