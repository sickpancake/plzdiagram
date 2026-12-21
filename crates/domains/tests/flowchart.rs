use std::time::{Duration, Instant};

use plzdiagram_core::{ExportFormat, Exporter, Geometry};
use plzdiagram_domains::{flowchart, render_svg, validate};

fn example() -> plzdiagram_core::DiagramSpec {
    serde_json::from_str(include_str!("../../../examples/flowchart/review-loop.json")).unwrap()
}

#[test]
fn example_validates_and_lays_out_in_forward_layers() {
    let spec = example();
    assert!(validate(&spec).is_empty());
    let resolved = flowchart::layout::layout(&spec).unwrap_or_else(|issues| panic!("{issues:#?}"));
    resolved.check_geometry().unwrap();
    let Geometry::Plane(scene) = &resolved.geometry else {
        panic!("flowchart should be planar")
    };
    assert_eq!(scene.nodes.len(), spec.nodes.len());
    assert_eq!(scene.routes.len(), spec.edges.len());
    for (before, after) in [
        ("start", "draft"),
        ("draft", "review"),
        ("review", "publish"),
        ("review", "revise"),
        ("publish", "end"),
    ] {
        assert!(
            scene.nodes[before].max[1] < scene.nodes[after].min[1],
            "{before} should be above {after}"
        );
    }
    let feedback = &scene.routes[4];
    assert!(
        feedback
            .iter()
            .any(|point| point[0] > scene.nodes["revise"].max[0])
    );

    let again = flowchart::layout::layout(&spec).unwrap();
    assert_eq!(
        serde_json::to_value(resolved).unwrap(),
        serde_json::to_value(again).unwrap()
    );
}

#[test]
fn input_diagnostics_name_the_type_property_and_repair() {
    let spec = serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "bad id", "type": "proces", "props": {"bad~/key": 1}},
            {"id": "end", "type": "end"}
        ],
        "edges": [{"from": "end.left", "to": "end"}]
    });
    let spec = serde_json::from_value(spec).unwrap();
    let issues = validate(&spec);
    assert_eq!(
        issues
            .iter()
            .map(|issue| (issue.code, issue.path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("unknown_port", "/edges/0/from"),
            ("invalid_id", "/nodes/0/id"),
            ("unknown_component", "/nodes/0/type"),
            ("unknown_property", "/nodes/0/props/bad~0~1key")
        ]
    );
    assert!(issues[2].hint.contains("Did you mean 'process'?"));
    assert!(issues[3].hint.contains("Remove it"));
    assert!(issues[0].hint.contains("Use 'end'"));
}

#[test]
fn transition_rules_cover_direction_and_decision_branch_labels() {
    let spec = serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "start", "type": "start"},
            {"id": "decide", "type": "decision"},
            {"id": "work", "type": "process"},
            {"id": "other", "type": "process"},
            {"id": "end", "type": "end"}
        ],
        "edges": [
            {"from": "end", "to": "work"},
            {"from": "work", "to": "start"},
            {"from": "decide", "to": "work", "label": "yes"},
            {"from": "decide", "to": "other", "label": "yes"},
            {"from": "decide", "to": "other", "label": " yes "}
        ]
    });
    let spec = serde_json::from_value(spec).unwrap();
    let issues = validate(&spec);
    assert_eq!(
        issues
            .iter()
            .map(|issue| (issue.code, issue.path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("invalid_transition", "/edges/0/from"),
            ("invalid_transition", "/edges/1/to"),
            ("duplicate_branch_label", "/edges/3/label"),
            ("duplicate_branch_label", "/edges/4/label")
        ]
    );
    assert!(
        issues[2..]
            .iter()
            .all(|issue| issue.message.contains("/edges/2/label"))
    );
    assert!(issues.iter().all(|issue| !issue.hint.is_empty()));
}

#[test]
fn svg_has_shapes_arrows_labels_and_is_deterministic() {
    let spec = example();
    let bytes = render_svg(&spec).unwrap_or_else(|issues| panic!("{issues:#?}"));
    let svg = String::from_utf8(bytes).unwrap();
    for expected in [
        "<polygon",
        "marker-end=\"url(#flowchart-arrow)\"",
        "Review passed?",
        ">yes</text>",
        ">no</text>",
        "data-type=\"decision\"",
    ] {
        assert!(svg.contains(expected), "missing {expected}");
    }
    assert_eq!(svg.as_bytes(), render_svg(&spec).unwrap());

    let resolved = flowchart::layout::layout(&spec).unwrap();
    let direct = flowchart::svg::SvgExporter
        .export(&resolved, ExportFormat::Svg)
        .unwrap();
    assert_eq!(String::from_utf8(direct).unwrap(), svg);
}

#[test]
fn large_text_scales_long_node_labels_to_fit() {
    let font_size = |label: &str| {
        let spec = serde_json::json!({
            "domain": "flowchart",
            "nodes": [{"id": "work", "type": "process", "label": label}]
        });
        let spec = serde_json::from_value(spec).unwrap();
        let resolved = flowchart::layout::layout(&spec).unwrap();
        let svg = flowchart::svg::draw_with_options(
            &resolved,
            &plzdiagram_domains::svg::Canvas::default(),
            0.0,
            plzdiagram_domains::svg::DrawingOptions {
                large_text: true,
                ..Default::default()
            },
        )
        .unwrap();
        let marker = "font-size=\"";
        let start = svg.find(marker).unwrap() + marker.len();
        let end = svg[start..].find('"').unwrap() + start;
        svg[start..end].parse::<f64>().unwrap()
    };
    assert_eq!(font_size("Hi"), 18.2);
    assert!(font_size("A very long process label") < 18.2);
}

#[test]
fn long_chains_lay_out_quickly() {
    let count = 10_000;
    let spec = serde_json::json!({
        "domain": "flowchart",
        "nodes": (0..count).map(|index| serde_json::json!({"id": index.to_string(), "type": "process"})).collect::<Vec<_>>(),
        "edges": (1..count).map(|index| serde_json::json!({"from": (index - 1).to_string(), "to": index.to_string()})).collect::<Vec<_>>()
    });
    let spec = serde_json::from_value(spec).unwrap();
    let start = Instant::now();
    let resolved = flowchart::layout::layout(&spec).unwrap();
    let elapsed = start.elapsed();
    let Geometry::Plane(scene) = &resolved.geometry else {
        panic!("flowchart should be planar")
    };
    assert_eq!(scene.routes.len(), count - 1);
    assert!(
        elapsed < Duration::from_millis(500),
        "layout took {elapsed:?}"
    );
}

#[test]
fn backward_edges_use_a_lane_outside_every_node() {
    let spec = serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "a", "type": "process"},
            {"id": "b", "type": "process"},
            {"id": "c", "type": "process"},
            {"id": "d", "type": "process"},
            {"id": "e", "type": "process"}
        ],
        "edges": [
            {"from": "a", "to": "b"},
            {"from": "b", "to": "a"}
        ]
    });
    let spec = serde_json::from_value(spec).unwrap();
    let resolved = flowchart::layout::layout(&spec).unwrap();
    let Geometry::Plane(scene) = &resolved.geometry else {
        panic!("flowchart should be planar")
    };
    let right = scene
        .nodes
        .values()
        .map(|placement| placement.max[0])
        .fold(0.0, f64::max);
    let backward = &scene.routes[1];
    assert!(backward.len() >= 3);
    assert!(
        backward[1][0] > right,
        "backward lane {} should be outside node right edge {right}",
        backward[1][0]
    );
}

#[test]
fn rank_skipping_edges_use_a_lane_outside_intermediate_nodes() {
    let spec = serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "a", "type": "process"},
            {"id": "b", "type": "process"},
            {"id": "c", "type": "process"}
        ],
        "edges": [
            {"from": "a", "to": "b"},
            {"from": "b", "to": "c"},
            {"from": "a", "to": "c"}
        ]
    });
    let spec = serde_json::from_value(spec).unwrap();
    let resolved = flowchart::layout::layout(&spec).unwrap();
    let Geometry::Plane(scene) = &resolved.geometry else {
        panic!("flowchart should be planar")
    };
    let right = scene
        .nodes
        .values()
        .map(|placement| placement.max[0])
        .fold(0.0, f64::max);
    let direct = &scene.routes[2];
    assert!(
        direct[1][0] > right,
        "rank-skipping lane {} should be outside node right edge {right}",
        direct[1][0]
    );
}

#[test]
fn empty_disconnected_and_cyclic_flowcharts_still_resolve() {
    for spec in [
        serde_json::json!({"domain": "flowchart", "nodes": []}),
        serde_json::json!({
            "domain": "flowchart",
            "nodes": [
                {"id": "a", "type": "process"},
                {"id": "b", "type": "process"},
                {"id": "c", "type": "process"}
            ],
            "edges": [
                {"from": "a", "to": "b"},
                {"from": "b", "to": "a"},
                {"from": "c", "to": "c"}
            ]
        }),
    ] {
        let spec = serde_json::from_value(spec).unwrap();
        assert!(validate(&spec).is_empty());
        let resolved =
            flowchart::layout::layout(&spec).unwrap_or_else(|issues| panic!("{issues:#?}"));
        resolved.check_geometry().unwrap();
        assert!(render_svg(&spec).is_ok());
    }
}
