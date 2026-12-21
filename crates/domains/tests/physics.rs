use plzdiagram_core::DiagramSpec;
use plzdiagram_domains::electrical::{NominalStatus, layout::layout, nominal_operating_point};
use plzdiagram_domains::validate;

fn spec(text: &str) -> DiagramSpec {
    serde_json::from_str(text).unwrap()
}

fn issue(spec: &DiagramSpec) -> (String, String) {
    let issues = validate(spec);
    assert_eq!(issues.len(), 1, "{issues:?}");
    (issues[0].code.into(), issues[0].path.clone())
}

#[test]
fn nominal_operating_point_reports_component_voltage_current_and_meter_voltage() {
    let spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    let point = nominal_operating_point(&spec);
    assert_eq!(point.status, NominalStatus::Complete);
    assert_eq!(point.parts.len(), 4);

    let battery = point.parts.iter().find(|part| part.index == 0).unwrap();
    assert!((battery.voltage_v.unwrap() - 6.0).abs() < 1e-9);
    assert!((battery.current_a.unwrap() + 0.003).abs() < 1e-9);

    let first = point.parts.iter().find(|part| part.index == 1).unwrap();
    assert!((first.voltage_v.unwrap() - 3.0).abs() < 1e-9);
    assert!((first.current_a.unwrap() - 0.003).abs() < 1e-9);

    let second = point.parts.iter().find(|part| part.index == 2).unwrap();
    assert!((second.voltage_v.unwrap() - 3.0).abs() < 1e-9);
    assert!((second.current_a.unwrap() - 0.003).abs() < 1e-9);

    let meter = point.parts.iter().find(|part| part.index == 3).unwrap();
    assert!((meter.voltage_v.unwrap() - 3.0).abs() < 1e-9);
    assert_eq!(meter.current_a, Some(0.0));

    assert_eq!(point.load_resistance_ohm, Some(2000.0));
    assert_eq!(point.wire_voltages.len(), spec.edges.len());
    for (actual, expected) in point.wire_voltages.iter().zip([6.0, 3.0, 0.0, 3.0, 0.0]) {
        assert!((actual.unwrap() - expected).abs() < 1e-9);
    }
}

#[test]
fn nominal_operating_point_is_incomplete_for_nonlinear_unknown_loads() {
    let spec = spec(include_str!(
        "../../../examples/electrical/series-loop.json"
    ));
    assert_eq!(
        nominal_operating_point(&spec).status,
        NominalStatus::Incomplete
    );
}

#[test]
fn correct_meter_readings_pass() {
    let spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    assert!(validate(&spec).is_empty());
}

#[test]
fn ac_meters_keep_stated_ranges_and_loads_without_predicting_an_ac_reading() {
    let mut spec = spec(include_str!("../../../examples/electrical/meters.json"));
    for (index, reading, range) in [(1, "reading_a", "range_a"), (4, "reading_v", "range_v")] {
        let props = &mut spec.nodes[index].props;
        props.insert("mode".into(), "ac".into());
        props.insert(reading.into(), 0.into());
        props.insert(range.into(), 0.001.into());
    }
    spec.nodes[1]
        .props
        .insert("internal_resistance_ohm".into(), 150.into());
    spec.nodes[4]
        .props
        .insert("input_resistance_ohm".into(), 300.into());
    assert!(validate(&spec).is_empty());
    assert_eq!(
        nominal_operating_point(&spec).load_resistance_ohm,
        Some(300.)
    );
    for (index, key) in [(1, "reading_a"), (4, "reading_v")] {
        spec.nodes[index].props.insert(key.into(), 1.into());
        assert_eq!(
            issue(&spec),
            (
                "meter_out_of_range".into(),
                format!("/nodes/{index}/props/{key}")
            )
        );
        spec.nodes[index].props.remove(key);
    }
    assert!(validate(&spec).is_empty());
}

#[test]
fn voltmeter_reading_must_match_the_nominal_divider_voltage() {
    let mut spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    spec.nodes[3].props.insert("reading_v".into(), 4.into());
    assert_eq!(
        issue(&spec),
        (
            "incorrect_reading".into(),
            "/nodes/3/props/reading_v".into()
        )
    );
    assert!(
        layout(&spec).is_ok(),
        "physics warnings must not block geometry"
    );
}

#[test]
fn ammeter_reading_must_match_the_nominal_series_current() {
    let mut spec = spec(include_str!("../../../examples/electrical/meters.json"));
    spec.nodes[1].props.insert("reading_a".into(), 0.02.into());
    assert_eq!(
        issue(&spec),
        (
            "incorrect_reading".into(),
            "/nodes/1/props/reading_a".into()
        )
    );
    spec.nodes[1].props.insert("reading_a".into(), 0.03.into());
    assert!(validate(&spec).is_empty());
}

#[test]
fn one_zero_ohm_parallel_branch_carries_the_incoming_current() {
    let mut spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":300}},
        {"id":"A1","type":"ammeter","props":{"reading_a":0.03}},
        {"id":"S1","type":"switch","props":{"state":"closed"}},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":300}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"A1.positive"},
        {"from":"A1.negative","to":"S1.a"},
        {"from":"S1.b","to":"B1.negative"},
        {"from":"R1.b","to":"R2.a"},
        {"from":"R2.b","to":"B1.negative"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty(), "{:?}", validate(&spec));

    spec.nodes[2].props.insert("reading_a".into(), 1.into());
    assert_eq!(
        issue(&spec),
        (
            "incorrect_reading".into(),
            "/nodes/2/props/reading_a".into()
        )
    );
}

#[test]
fn battery_internal_resistance_lowers_the_terminal_voltage() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":10,"internal_resistance_ohm":100}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"V1","type":"voltmeter","props":{"across":["R1"],"reading_v":5}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"B1.negative"},
        {"from":"V1.positive","to":"R1.a"},
        {"from":"V1.negative","to":"R1.b"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty());
}

#[test]
fn voltmeter_input_resistance_loads_the_measured_divider() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":6}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":1000}},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":1000}},
        {"id":"V1","type":"voltmeter","props":{"across":["R2"],"reading_v":2,"input_resistance_ohm":1000}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"R2.a"},
        {"from":"R2.b","to":"B1.negative"},
        {"from":"V1.positive","to":"R2.a"},
        {"from":"V1.negative","to":"R2.b"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty());
}

#[test]
fn open_series_branches_use_zero_current_without_inventing_voltages() {
    let mut spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":470}},
        {"id":"S1","type":"switch","props":{"state":"open"}},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":470}},
        {"id":"V1","type":"voltmeter","props":{"across":["R2"],"reading_v":0}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"B1.negative"},
        {"from":"B1.positive","to":"S1.a"},
        {"from":"S1.b","to":"R2.a"},
        {"from":"R2.b","to":"B1.negative"},
        {"from":"V1.positive","to":"R2.a"},
        {"from":"V1.negative","to":"R2.b"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty());
    spec.nodes[4].props.insert("reading_v".into(), 1.into());
    assert_eq!(
        issue(&spec),
        (
            "incorrect_reading".into(),
            "/nodes/4/props/reading_v".into()
        )
    );
}

#[test]
fn small_readings_and_ratings_use_relative_tolerance() {
    let mut spec = spec(include_str!("../../../examples/electrical/meters.json"));
    spec.nodes[2]
        .props
        .insert("resistance_ohm".into(), 8_999_999_800_u64.into());
    for (reading, valid) in [(0., false), (1e-9, true), (1.0005e-9, true), (2e-9, false)] {
        spec.nodes[1]
            .props
            .insert("reading_a".into(), reading.into());
        if valid {
            assert!(validate(&spec).is_empty());
        } else {
            assert_eq!(
                issue(&spec),
                (
                    "incorrect_reading".into(),
                    "/nodes/1/props/reading_a".into()
                )
            );
        }
    }
    spec.nodes[1].props.insert("range_a".into(), 1.5e-9.into());
    assert_eq!(issue(&spec).0, "meter_out_of_range");
    spec.nodes[1].props.remove("reading_a");
    spec.nodes[1].props.insert("range_a".into(), 5e-10.into());
    assert_eq!(issue(&spec).1, "/nodes/1/props/range_a");
    spec.nodes[1].props.remove("range_a");
    spec.nodes[3].props.insert("power_w".into(), 1e-16.into());
    assert_eq!(issue(&spec).0, "exceeds_component_rating");
}

#[test]
fn picovolt_readings_remain_visible_in_diagnostics_and_drawings() {
    let mut spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    spec.nodes[0].props.insert("voltage_v".into(), 6e-12.into());
    spec.nodes[3].props.insert("reading_v".into(), 0.into());
    let issues = validate(&spec);
    assert_eq!(issues.len(), 1);
    assert!(issues[0].message.contains("3 pV"), "{issues:?}");
    let image = plzdiagram_domains::render_svg_with_options(
        &spec,
        plzdiagram_domains::electrical::svg::DrawingOptions {
            show_measurements: true,
            ..Default::default()
        },
    )
    .unwrap();
    let svg = String::from_utf8(image).unwrap();
    assert!(svg.contains("nominal 3 pV"));
    assert!(svg.contains("6 pV red"));
    spec.nodes[3].props.insert("reading_v".into(), 3e-12.into());
    assert!(validate(&spec).is_empty());
}

#[test]
fn stated_reading_cannot_exceed_the_meter_range() {
    let mut spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    spec.nodes[3].props.insert("range_v".into(), 10.into());
    spec.nodes[3].props.insert("reading_v".into(), 11.into());
    assert_eq!(
        issue(&spec),
        (
            "meter_out_of_range".into(),
            "/nodes/3/props/reading_v".into()
        )
    );
}

#[test]
fn calculated_value_cannot_exceed_the_meter_range() {
    let mut spec = spec(include_str!(
        "../../../examples/electrical/voltage-divider.json"
    ));
    spec.nodes[3].props.remove("reading_v");
    spec.nodes[3].props.insert("range_v".into(), 2.5.into());
    assert_eq!(
        issue(&spec),
        ("meter_out_of_range".into(), "/nodes/3/props/range_v".into())
    );
}

#[test]
fn resistor_power_rating_is_checked_against_nominal_dissipation() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100,"power_w":0.25}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        (
            "exceeds_component_rating".into(),
            "/nodes/1/props/power_w".into()
        )
    );
}

#[test]
fn lamp_voltage_rating_is_checked() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"L1","type":"lamp","props":{"voltage_v":6,"power_w":6}}
        ],"edges":[
        {"from":"B1.positive","to":"L1.a"},
        {"from":"L1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        (
            "exceeds_component_rating".into(),
            "/nodes/1/props/voltage_v".into()
        )
    );
}

#[test]
fn capacitor_voltage_rating_is_checked_across_a_parallel_branch() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001,"rated_voltage_v":6}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"B1.negative"},
        {"from":"B1.positive","to":"C1.a"},
        {"from":"C1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        (
            "exceeds_component_rating".into(),
            "/nodes/2/props/rated_voltage_v".into()
        )
    );
}

#[test]
fn ideal_voltmeter_directly_across_a_battery_is_still_solved() {
    let mut spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"V1","type":"voltmeter","props":{"across":["B1"],"reading_v":3}}
        ],"edges":[
        {"from":"B1.positive","to":"V1.positive"},
        {"from":"V1.negative","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        (
            "incorrect_reading".into(),
            "/nodes/1/props/reading_v".into()
        )
    );
    spec.nodes[1].props.insert("reading_v".into(), 9.into());
    assert!(validate(&spec).is_empty(), "{:?}", validate(&spec));
}

#[test]
fn open_circuit_capacitor_voltage_is_checked() {
    let direct = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001,"rated_voltage_v":6}}
        ],"edges":[
        {"from":"B1.positive","to":"C1.a"},
        {"from":"C1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&direct),
        (
            "exceeds_component_rating".into(),
            "/nodes/1/props/rated_voltage_v".into()
        )
    );

    let series_rc = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001,"rated_voltage_v":6}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"C1.a"},
        {"from":"C1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&series_rc),
        (
            "exceeds_component_rating".into(),
            "/nodes/2/props/rated_voltage_v".into()
        )
    );
}

#[test]
fn open_branch_beside_a_live_path_is_still_analyzed() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001,"rated_voltage_v":6}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"B1.negative"},
        {"from":"B1.positive","to":"R2.a"},
        {"from":"R2.b","to":"C1.a"},
        {"from":"C1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        (
            "exceeds_component_rating".into(),
            "/nodes/3/props/rated_voltage_v".into()
        )
    );
}

#[test]
fn unknown_parts_keep_open_branch_voltages_unsolved() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":100}},
        {"id":"X1","type":"custom"},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001,"rated_voltage_v":6}}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"B1.positive","to":"X1"},
        {"from":"R1.b","to":"C1.a"},
        {"from":"X1","to":"C1.a"},
        {"from":"C1.b","to":"B1.negative"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty(), "{:?}", validate(&spec));
}

#[test]
fn floating_nodes_between_series_opens_do_not_get_invented_voltages() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":12}},
        {"id":"C1","type":"capacitor","props":{"capacitance_f":0.00001}},
        {"id":"C2","type":"capacitor","props":{"capacitance_f":0.00001}},
        {"id":"V1","type":"voltmeter","props":{"across":["C1"],"reading_v":1}}
        ],"edges":[
        {"from":"B1.positive","to":"C1.a"},
        {"from":"C1.b","to":"C2.a"},
        {"from":"C2.b","to":"B1.negative"},
        {"from":"V1.positive","to":"C1.a"},
        {"from":"V1.negative","to":"C1.b"}
        ]}"#,
    );
    assert!(validate(&spec).is_empty(), "{:?}", validate(&spec));
}

#[test]
fn closed_switch_can_short_the_battery_in_dc_steady_state() {
    let mut spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"S1","type":"switch","props":{"state":"closed"}}
        ],"edges":[
        {"from":"B1.positive","to":"S1.a"},
        {"from":"S1.b","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(issue(&spec), ("short_circuit".into(), "/nodes/0".into()));
    spec.nodes[0].props.insert("voltage_v".into(), 0.into());
    assert!(validate(&spec).is_empty());
}

#[test]
fn forward_led_needs_a_series_current_limit() {
    let direct = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&direct),
        ("missing_current_limit".into(), "/nodes/1".into())
    );

    let zero = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":0}},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&zero),
        ("missing_current_limit".into(), "/nodes/2".into())
    );
}

#[test]
fn diode_protection_still_runs_with_two_powered_batteries() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"D1","type":"led"},
        {"id":"B2","type":"battery","props":{"voltage_v":9}}
        ],"edges":[
        {"from":"B1.positive","to":"D1.anode"},
        {"from":"D1.cathode","to":"B2.positive"},
        {"from":"B2.negative","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        ("missing_current_limit".into(), "/nodes/1".into())
    );
}

#[test]
fn diode_protection_still_runs_without_a_battery_voltage() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery"},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&spec),
        ("missing_current_limit".into(), "/nodes/1".into())
    );
}

#[test]
fn separate_diode_protection_problems_are_all_reported() {
    let spec = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"D1","type":"led"},
        {"id":"D2","type":"led"},
        {"id":"D3","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"D1.anode"},
        {"from":"D1.cathode","to":"D2.anode"},
        {"from":"D1.cathode","to":"D3.anode"},
        {"from":"D2.cathode","to":"B1.negative"},
        {"from":"D3.cathode","to":"B1.negative"}
        ]}"#,
    );
    let issues = validate(&spec);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert_eq!(issues[0].code, "unbalanced_parallel_diodes");
    assert_eq!(issues[1].code, "missing_current_limit");
    assert_eq!(issues[1].path, "/nodes/1");
}

#[test]
fn resistive_networks_and_source_resistance_can_limit_an_led() {
    let parallel_resistors = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":440}},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":440}},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"B1.positive","to":"R2.a"},
        {"from":"R1.b","to":"D1.anode"},
        {"from":"R2.b","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert!(
        validate(&parallel_resistors).is_empty(),
        "{:?}",
        validate(&parallel_resistors)
    );

    let bypassed_resistor = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":440}},
        {"id":"S1","type":"switch","props":{"state":"closed"}},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"B1.positive","to":"S1.a"},
        {"from":"R1.b","to":"D1.anode"},
        {"from":"S1.b","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&bypassed_resistor),
        ("missing_current_limit".into(), "/nodes/3".into())
    );

    let source_resistance = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9,"internal_resistance_ohm":100}},
        {"id":"D1","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert!(
        validate(&source_resistance).is_empty(),
        "{:?}",
        validate(&source_resistance)
    );
}

#[test]
fn parallel_leds_need_one_current_limit_per_branch() {
    let shared = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":220}},
        {"id":"D1","type":"led"},
        {"id":"D2","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"D1.anode"},
        {"from":"R1.b","to":"D2.anode"},
        {"from":"D1.cathode","to":"B1.negative"},
        {"from":"D2.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert_eq!(
        issue(&shared),
        ("unbalanced_parallel_diodes".into(), "/nodes/2".into())
    );

    let separate = spec(
        r#"{"domain":"electrical","nodes":[
        {"id":"B1","type":"battery","props":{"voltage_v":9}},
        {"id":"R1","type":"resistor","props":{"resistance_ohm":470}},
        {"id":"D1","type":"led"},
        {"id":"R2","type":"resistor","props":{"resistance_ohm":470}},
        {"id":"D2","type":"led"}
        ],"edges":[
        {"from":"B1.positive","to":"R1.a"},
        {"from":"R1.b","to":"D1.anode"},
        {"from":"D1.cathode","to":"B1.negative"},
        {"from":"B1.positive","to":"R2.a"},
        {"from":"R2.b","to":"D2.anode"},
        {"from":"D2.cathode","to":"B1.negative"}
        ]}"#,
    );
    assert!(validate(&separate).is_empty());
}
