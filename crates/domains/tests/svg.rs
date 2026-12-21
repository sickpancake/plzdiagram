use std::{env, fs};

use plzdiagram_core::{ExportFormat, Exporter, Geometry, ResolvedLayout};
use plzdiagram_domains::electrical::{layout::layout, svg::SvgExporter};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/electrical/series-loop.svg"
);

fn example() -> ResolvedLayout {
    let json = include_str!("../../../examples/electrical/series-loop.json");
    layout(&serde_json::from_str(json).unwrap()).unwrap()
}

fn svg(layout: &ResolvedLayout) -> String {
    let bytes = SvgExporter.export(layout, ExportFormat::Svg).unwrap();
    String::from_utf8(bytes).unwrap()
}

/// Regenerate with `UPDATE_GOLDEN=1 cargo test --locked`, then look at the SVG before committing.
#[test]
fn example_matches_golden_file() {
    let actual = svg(&example());
    if env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(GOLDEN, &actual).unwrap();
    }
    let expected = fs::read_to_string(GOLDEN).expect("golden file; run with UPDATE_GOLDEN=1");
    // A Windows checkout may turn line endings into CRLF.
    assert_eq!(actual, expected.replace("\r\n", "\n"));
    assert_eq!(
        actual,
        svg(&example()),
        "output must be byte-identical every time"
    );
}

#[test]
fn one_wire_per_edge_and_one_group_per_node_ending_on_pins() {
    let layout = example();
    let Geometry::Plane(scene) = &layout.geometry else {
        panic!("expected a 2d scene");
    };
    let svg = svg(&layout);
    assert_eq!(
        svg.matches(r#"<g class="part""#).count(),
        layout.spec.nodes.len()
    );
    for node in &layout.spec.nodes {
        assert!(svg.contains(&format!(r#"data-node="{}""#, node.id)));
    }
    // The wires come first; polylines after them belong to symbols.
    let wire_group = &svg[..svg.find("</g>").unwrap()];
    let wires: Vec<Vec<[f64; 2]>> = wire_group
        .split("<polyline points=\"")
        .skip(1)
        .map(|rest| {
            let pair = |p: &str| {
                p.split(',')
                    .map(|v| v.parse().unwrap())
                    .collect::<Vec<f64>>()
            };
            let points = &rest[..rest.find('"').unwrap()];
            points
                .split(' ')
                .map(|p| pair(p).try_into().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(wires.len(), layout.spec.edges.len());
    let pin = |endpoint: &str| {
        let (id, port) = endpoint.split_once('.').unwrap();
        scene.nodes[id].ports[port]
    };
    for (edge, wire) in layout.spec.edges.iter().zip(&wires) {
        assert_eq!(wire.first(), Some(&pin(&edge.from)));
        assert_eq!(wire.last(), Some(&pin(&edge.to)));
    }
}

#[test]
fn unknown_types_get_a_plain_box_and_labels_are_escaped() {
    let mut layout = example();
    layout.spec.nodes[1].kind = "unknown".into();
    layout.spec.nodes[1].label = Some("<C1 & co>".into());
    let svg = svg(&layout);
    let group = &svg[svg.find(r#"data-type="unknown""#).unwrap()..];
    let group = &group[..group.find("</g>").unwrap()];
    assert!(group.contains("<rect "));
    assert!(group.contains("&lt;C1 &amp; co&gt;"));
}

#[test]
fn svg_only_adapter_rejects_other_formats() {
    let issue = SvgExporter
        .export(&example(), ExportFormat::Png)
        .unwrap_err();
    assert_eq!(issue.code, "unsupported_format");
    assert!(issue.hint.contains("ExportOptions"));
}

#[test]
fn xml_character_checks_cover_attributes_and_unicode_labels() {
    let mut layout = example();
    layout.spec.nodes[0].label = Some("Ω\t💡\n".into());
    assert!(svg(&layout).contains("Ω\t💡\n"));
    layout.spec.nodes[0].kind.push('\u{ffff}');
    let issue = SvgExporter.export(&layout, ExportFormat::Svg).unwrap_err();
    assert_eq!(issue.path, "/spec/nodes/0/type");
    assert_eq!(issue.code, "invalid_xml_character");
}

#[test]
fn symbol_goldens() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/electrical/symbols");
    for kind in [
        "capacitor",
        "inductor",
        "switch",
        "lamp",
        "diode",
        "led",
        "ammeter",
        "voltmeter",
        "ground",
        "custom",
    ] {
        let scene = if kind == "ground" {
            let json = fs::read(root.join("ground.layout.json")).unwrap();
            serde_json::from_slice(&json).unwrap()
        } else {
            let json = fs::read(root.join(format!("{kind}.json"))).unwrap();
            layout(&serde_json::from_slice(&json).unwrap()).unwrap()
        };
        let actual = svg(&scene);
        let golden = root.join(format!("{kind}.svg"));
        if env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
            fs::write(&golden, &actual).unwrap();
        }
        assert_eq!(
            actual,
            fs::read_to_string(golden).unwrap().replace("\r\n", "\n"),
            "{kind}"
        );
    }
}

#[test]
fn reversing_inductor_pins_keeps_the_coil_on_the_same_side() {
    let mut spec: plzdiagram_core::DiagramSpec = serde_json::from_str(include_str!(
        "../../../examples/electrical/symbols/inductor.json"
    ))
    .unwrap();
    for edge in &mut spec.edges {
        for endpoint in [&mut edge.from, &mut edge.to] {
            if let Some((id, pin)) = endpoint.split_once('.')
                && id.starts_with('L')
            {
                *endpoint = format!("{id}.{}", if pin == "a" { "b" } else { "a" });
            }
        }
    }
    let image = svg(&layout(&spec).unwrap());
    assert_eq!(image.matches(" A3 3 0 0 0 ").count(), 8);
}

#[test]
fn a_switch_without_a_state_defaults_to_open() {
    let mut spec: plzdiagram_core::DiagramSpec = serde_json::from_str(include_str!(
        "../../../examples/electrical/symbols/switch.json"
    ))
    .unwrap();
    let original = svg(&layout(&spec).unwrap());
    spec.nodes[1].props.clear();
    assert_eq!(svg(&layout(&spec).unwrap()), original);
    spec.nodes[1]
        .props
        .insert("state".into(), serde_json::json!("closed"));
    assert_ne!(svg(&layout(&spec).unwrap()), original);
}

#[test]
fn a_diode_has_the_led_body_without_light_arrows() {
    let mut scene = example();
    let body = |image: String| {
        let (_, after) = image.split_once(r#"data-node="D1""#).unwrap();
        after
            .split_once("</g>")
            .unwrap()
            .0
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let led = body(svg(&scene));
    scene.spec.nodes[2].kind = "diode".into();
    let diode = body(svg(&scene));
    assert!(diode.contains("<polygon "));
    assert_eq!(led.matches("<polyline ").count(), 2);
    assert_eq!(diode.matches("<polyline ").count(), 0);
    assert_eq!(
        led.lines().take(4).collect::<Vec<_>>(),
        diode.lines().take(4).collect::<Vec<_>>()
    );
}

#[test]
fn custom_boxes_connect_whole_nodes_without_exposing_ports() {
    let mut spec: plzdiagram_core::DiagramSpec = serde_json::from_str(include_str!(
        "../../../examples/electrical/symbols/custom.json"
    ))
    .unwrap();
    let result = layout(&spec).unwrap();
    result.check_geometry().unwrap();
    let image = svg(&result);
    assert!(image.contains("Filter &amp; sensor"));
    let Geometry::Plane(scene) = result.geometry else {
        panic!()
    };
    let part = &scene.nodes["X1"];
    assert!(part.ports.is_empty());
    assert_eq!(scene.routes[0].last().unwrap()[0], part.min[0]);
    assert_eq!(scene.routes[1].first().unwrap()[0], part.max[0]);

    let mut extra = spec.edges[0].clone();
    extra.from = "B1.negative".into();
    spec.edges.push(extra);
    let issue = &layout(&spec).unwrap_err()[0];
    assert_eq!(issue.path, "/nodes/1");
    assert!(issue.hint.contains("X1"));
    spec.edges.truncate(1);
    assert!(
        layout(&spec)
            .unwrap_err()
            .iter()
            .any(|i| i.message.contains("X1"))
    );
}

#[test]
fn values_use_engineering_units_and_respect_display_text() {
    let mut scene = example();
    for node in &mut scene.spec.nodes {
        node.label = None;
    }
    let text = svg(&scene);
    assert!(text.contains(">9 V</text>"));
    assert!(text.contains(">R1 470 Ω</text>"));
    assert!(text.contains(">D1 red</text>"));
    scene.spec.nodes[1].label = Some("R1 1 kΩ".into());
    assert!(svg(&scene).contains(">R1 1 kΩ</text>"));
    scene.spec.nodes[1].kind = "capacitor".into();
    scene.spec.nodes[1].label = None;
    scene.spec.nodes[1]
        .props
        .insert("capacitance_f".into(), serde_json::json!(1e-7));
    assert!(svg(&scene).contains(">R1 100 nF</text>"));
}

#[test]
fn polarity_follows_the_named_pins() {
    let mut circuit = example();
    let original = svg(&circuit);
    assert_eq!(original.matches("class=\"polarity\"").count(), 2);
    assert!(original.contains("M-9 65h4M-7 63v4M-9 95h4"));
    for edge in &mut circuit.spec.edges {
        for endpoint in [&mut edge.from, &mut edge.to] {
            if endpoint == "D1.anode" {
                *endpoint = "D1.cathode".into();
            } else if endpoint == "D1.cathode" {
                *endpoint = "D1.anode".into();
            }
        }
    }
    let reversed = svg(&layout(&circuit.spec).unwrap());
    assert!(original.contains("M151 65h4M153 63v4M151 95h4"));
    assert!(reversed.contains("M151 95h4M153 93v4M151 65h4"));
}

#[test]
fn captions_are_optional_escaped_and_inside_the_canvas() {
    use plzdiagram_domains::{
        electrical::svg::{DrawingOptions, draw_with_options},
        svg::Canvas,
    };
    let scene = example();
    let render = |options| draw_with_options(&scene, &Canvas::default(), 0., options);
    let bare = svg(&scene);
    assert_eq!(bare, render(DrawingOptions::default()).unwrap());
    let image = render(DrawingOptions {
        show_title: true,
        caption: Some("A < B & C"),
        ..Default::default()
    })
    .unwrap();
    assert!(image.contains("A &lt; B &amp; C"));
    assert!(
        image.rfind(scene.spec.title.as_ref().unwrap()).unwrap() > image.rfind("</g>").unwrap()
    );
    let height = |s: &str| {
        s.split("height=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap()
    };
    assert!(height(&image) > height(&bare));
    let invalid = DrawingOptions {
        caption: Some("bad\u{1}"),
        ..Default::default()
    };
    assert_eq!(render(invalid).unwrap_err().path, "/options/caption");
}

#[test]
fn nominal_measurements_and_current_arrows_are_optional() {
    use plzdiagram_domains::{
        electrical::svg::{DrawingOptions, draw_with_options},
        svg::Canvas,
    };
    let json = include_str!("../../../examples/electrical/voltage-divider.json");
    let resolved = layout(&serde_json::from_str(json).unwrap()).unwrap();
    let render = |options| {
        String::from_utf8(
            draw_with_options(&resolved, &Canvas::default(), 0., options)
                .unwrap()
                .into_bytes(),
        )
        .unwrap()
    };
    let bare = render(DrawingOptions::default());
    assert!(!bare.contains("measurement-current"));
    assert!(!bare.contains("3 V · 3 mA"));

    let image = render(DrawingOptions {
        show_measurements: true,
        ..Default::default()
    });
    assert_eq!(image.matches(r#"class="measurement""#).count(), 3);
    assert!(image.contains("6 V · 3 mA"));
    assert_eq!(image.matches("3 V · 3 mA").count(), 2);
    assert!(!image.contains("nominal 3 V"));
    assert_eq!(image.matches("measurement-current").count(), 6);
    assert_eq!(image.matches(r##"stroke="#d62728""##).count(), 1);
    assert_eq!(image.matches(r##"stroke="#f58c00""##).count(), 2);
    assert_eq!(image.matches(r##"stroke="#202020""##).count(), 2);
    assert!(image.contains("Wire color: 0 V black · 3 V orange · 6 V red"));
    assert!(!image.contains("\\n"));

    let mut incorrect = layout(&serde_json::from_str(json).unwrap()).unwrap();
    incorrect.spec.nodes[3]
        .props
        .insert("reading_v".into(), serde_json::json!(2));
    let corrected = String::from_utf8(
        draw_with_options(
            &incorrect,
            &Canvas::default(),
            0.,
            DrawingOptions {
                show_measurements: true,
                ..Default::default()
            },
        )
        .unwrap()
        .into_bytes(),
    )
    .unwrap();
    assert!(corrected.contains("nominal 3 V"));
    incorrect.spec.nodes[3]
        .props
        .insert("mode".into(), "ac".into());
    let ac = draw_with_options(
        &incorrect,
        &Canvas::default(),
        0.,
        DrawingOptions {
            show_measurements: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!ac.contains("nominal 3 V"));
    assert!(ac.contains("3 V · 3 mA"));
}

#[test]
fn accessible_text_follows_the_circuit_and_escapes_titles() {
    let mut scene = example();
    let expected = svg(&scene);
    scene.spec.title = Some("x".repeat(200_000));
    let image = svg(&scene);
    assert_eq!(image, expected);
    assert!(image.contains("<title>Electrical circuit with battery, resistor and LED</title>"));
    assert!(image.contains("resistor R1 470 Ω, then LED D1 Red"));
    assert!(image.find("<desc>").unwrap() < image.find("<rect ").unwrap());
    use plzdiagram_domains::{
        electrical::svg::{DrawingOptions, draw_with_options},
        svg::Canvas,
    };
    let titled = |circuit: &ResolvedLayout| {
        draw_with_options(
            circuit,
            &Canvas::default(),
            0.,
            DrawingOptions {
                show_title: true,
                ..Default::default()
            },
        )
    };
    scene.spec.title = Some("A & B <loop>".into());
    assert!(
        titled(&scene)
            .unwrap()
            .contains("<title>A &amp; B &lt;loop&gt;</title>")
    );
    scene.spec.title = Some("bad\u{1}".into());
    assert_eq!(titled(&scene).unwrap_err().path, "/spec/title");
}

#[test]
fn description_distinguishes_a_parallel_meter_and_series_loads() {
    let spec =
        serde_json::from_str(include_str!("../../../examples/electrical/meters.json")).unwrap();
    let image = svg(&layout(&spec).unwrap());
    assert!(image.contains("2 parallel branches"));
    assert!(image.contains("resistor R1 100 Ω, then resistor R2 200 Ω"));
    assert!(image.contains("(voltmeter V1"));
}
