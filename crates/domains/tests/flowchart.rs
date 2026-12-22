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
fn a_broken_endpoint_does_not_hide_other_transition_errors() {
    let spec = serde_json::from_value(serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id":"s","type":"start"}, {"id":"q","type":"decision"},
            {"id":"e","type":"end"}
        ],
        "edges": [
            {"from":"s","to":"missing"}, {"from":"e","to":"s"},
            {"from":"q","to":"e","label":"yes"}, {"from":"q","to":"q","label":"yes"}
        ]
    }))
    .unwrap();
    let issues = validate(&spec);
    assert_eq!(
        issues
            .iter()
            .map(|i| (i.code, i.path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("unknown_node", "/edges/0/to"),
            ("invalid_transition", "/edges/1/from"),
            ("invalid_transition", "/edges/1/to"),
            ("duplicate_branch_label", "/edges/3/label"),
        ]
    );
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
    assert_eq!(
        svg,
        include_str!("../../../examples/flowchart/review-loop.svg").replace("\r\n", "\n")
    );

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
    assert!(
        backward
            .array_windows()
            .any(|[a, b]| a[0] == b[0] && a[0] > right),
        "backward path {backward:?} needs a lane beyond {right}"
    );
    assert_eq!(backward.last().unwrap()[1], scene.nodes["a"].min[1]);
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

#[test]
fn repeated_transitions_and_loops_have_separate_paths_around_other_nodes() {
    let spec = serde_json::from_value(serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "a", "type": "process"}, {"id": "b", "type": "process"},
            {"id": "c", "type": "process"}, {"id": "d", "type": "process"},
            {"id": "e", "type": "process"}, {"id": "f", "type": "process"},
            {"id": "g", "type": "process", "label": "Tall\nobstacle\nhere"},
            {"id": "h", "type": "process"}
        ],
        "edges": [
            {"from":"a","to":"d","label":"yes"},
            {"from":"b","to":"e"}, {"from":"c","to":"f"},
            {"from":"d","to":"g"}, {"from":"e","to":"h"},
            {"from":"g","to":"a","label":"again"}, {"from":"a","to":"h","label":"skip"},
            {"from":"a","to":"d","label":"no"},
            {"from":"d","to":"d","label":"self"}, {"from":"d","to":"d","label":"repeat"},
            {"from":"g","to":"a","label":"back"}
        ]
    }))
    .unwrap();
    let resolved = flowchart::layout::layout(&spec).unwrap();
    resolved.check_geometry().unwrap();
    let Geometry::Plane(scene) = resolved.geometry else {
        unreachable!()
    };
    for (i, route) in scene.routes.iter().enumerate() {
        for [a, b] in route.array_windows() {
            assert_ne!(a, b);
            assert!(a[0] == b[0] || a[1] == b[1]);
            for (id, node) in &scene.nodes {
                assert!(
                    (0..2).any(|axis| {
                        a[axis].max(b[axis]) <= node.min[axis]
                            || a[axis].min(b[axis]) >= node.max[axis]
                    }),
                    "transition {i} goes through {id}: {route:?}"
                );
            }
        }
    }
    for (a, b) in [(0, 7), (8, 9), (5, 10)] {
        let (first, second) = (&scene.routes[a], &scene.routes[b]);
        assert_ne!(first.first(), second.first());
        assert_ne!(first.last(), second.last());
    }
}

#[test]
fn parallel_branches_attach_to_the_diamond_and_keep_distinct_labels() {
    let spec = serde_json::from_value(serde_json::json!({
        "domain": "flowchart",
        "nodes": [{"id": "q", "type": "decision"}, {"id": "done", "type": "end"}],
        "edges": [
            {"from": "q", "to": "done", "label": "approved"},
            {"from": "q", "to": "done", "label": "rejected"}
        ]
    }))
    .unwrap();
    let layout = flowchart::layout::layout(&spec).unwrap();
    let Geometry::Plane(scene) = &layout.geometry else {
        unreachable!()
    };
    let diamond = &scene.nodes["q"];
    let svg = String::from_utf8(render_svg(&spec).unwrap()).unwrap();
    for (i, path) in scene.routes.iter().enumerate() {
        let [x, y] = path[0];
        let [w, h] = [
            diamond.max[0] - diamond.min[0],
            diamond.max[1] - diamond.min[1],
        ];
        assert_eq!(y, diamond.max[1] - x.abs() * h / w);
        assert_eq!(path[1], [x, scene.nodes["done"].min[1]]);
        assert!(svg.contains(&format!(r#"data-edge="{i}" x="{x}""#)));
    }
    assert!(scene.routes[1][0][0] - scene.routes[0][0][0] >= 80.0);
}

#[test]
fn adjacent_columns_leave_space_for_long_transition_labels() {
    let spec = serde_json::from_value(serde_json::json!({
        "domain": "flowchart",
        "nodes": [
            {"id": "a", "type": "process"}, {"id": "b", "type": "process"},
            {"id": "c", "type": "process"}, {"id": "d", "type": "process"}
        ],
        "edges": [
            {"from": "a", "to": "c", "label": "Return to the original application for additional details"},
            {"from": "b", "to": "d", "label": "Forward automatically to another person for review"}
        ]
    })).unwrap();
    let layout = flowchart::layout::layout(&spec).unwrap();
    let Geometry::Plane(scene) = layout.geometry else {
        unreachable!()
    };
    let gap = (scene.routes[0][0][0] - scene.routes[1][0][0]).abs();
    assert!(gap > 500.0, "only {gap} units for two labels");
    assert_eq!(scene.nodes["a"].max[0] - scene.nodes["a"].min[0], 120.0);
}

#[test]
fn wide_transition_labels_fit_in_the_exported_view_box() {
    let label = "W".repeat(46);
    let spec = serde_json::from_value(serde_json::json!({
        "domain": "flowchart",
        "nodes": [{"id":"a", "type":"start"}, {"id":"b", "type":"end"}],
        "edges": [{"from":"a","to":"b","label":label}]
    }))
    .unwrap();
    let svg = String::from_utf8(render_svg(&spec).unwrap()).unwrap();
    let (_, view_box) = svg.split_once("viewBox=\"").unwrap();
    let width = view_box
        .split_whitespace()
        .nth(2)
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert!(width >= label.len() as f64 * 11.0);
}
