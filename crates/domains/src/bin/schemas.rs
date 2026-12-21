use std::{fs, path::Path};

use plzdiagram_core::{DiagramSpec, ResolvedLayout};
use plzdiagram_domains::{
    electrical::{
        DOMAIN as ELECTRICAL_DOMAIN, ENDPOINT_PATTERN as ELECTRICAL_ENDPOINT_PATTERN, ID_PATTERN,
        catalog::{Argument, PARTS},
    },
    flowchart::{DOMAIN as FLOWCHART_DOMAIN, ID_PATTERN as FLOWCHART_ID_PATTERN, KINDS},
};
use schemars::{
    Schema, schema_for,
    transform::{RecursiveTransform, Transform},
};
use serde_json::{Value, json};

fn argument(arg: Argument) -> Value {
    match arg {
        Argument::Number => json!({"type": "number"}),
        Argument::Positive => json!({"type": "number", "exclusiveMinimum": 0}),
        Argument::NonNegative => json!({"type": "number", "minimum": 0}),
        Argument::Count => json!({"type": "integer", "minimum": 1}),
        Argument::Fraction => json!({"type": "number", "minimum": 0, "maximum": 1}),
        Argument::Choice(choices) => json!({"type": "string", "enum": choices}),
        Argument::Across => json!({
            "type": "array", "uniqueItems": true, "minItems": 1,
            "description": "Distinct component IDs in order from positive to negative probe.",
            "items": {"type": "string", "pattern": ID_PATTERN}
        }),
    }
}

fn input_schema() -> Schema {
    let mut schema = schema_for!(DiagramSpec);
    let spec = schema.as_object_mut().unwrap();

    let mut electrical = spec["properties"].clone();
    electrical["domain"] = json!({"enum": [ELECTRICAL_DOMAIN.id]});
    electrical["nodes"]["items"] = json!({"$ref": "#/$defs/ElectricalNode"});
    electrical["edges"]["items"] = spec["$defs"]["Edge"].clone();
    for key in ["from", "to"] {
        electrical["edges"]["items"]["properties"][key]["pattern"] =
            json!(ELECTRICAL_ENDPOINT_PATTERN);
    }
    let mut variants = Vec::new();
    for part in PARTS {
        let mut node = spec["$defs"]["Node"].clone();
        let ports = part.ports;
        node["description"] = if ports.is_empty() {
            json!("Use the node ID alone.")
        } else {
            json!(format!("Pins: {}.", ports.join(", ")))
        };
        node["properties"]["id"]["pattern"] = json!(ID_PATTERN);
        node["properties"]["type"]["enum"] = json!([part.kind]);
        let mut props = json!({"type": "object", "additionalProperties": false, "properties": {}});
        let mut required = Vec::new();
        for &(name, arg) in part.props {
            props["properties"][name] = argument(arg);
            if matches!(arg, Argument::Across) {
                required.push(name);
            }
        }
        if !required.is_empty() {
            node["required"]
                .as_array_mut()
                .unwrap()
                .push(json!("props"));
            props["required"] = json!(required);
        }
        node["properties"]["props"] = props;
        variants.push(node);
    }
    spec["$defs"]["ElectricalNode"] = json!({"oneOf": variants});
    spec["$defs"]["ElectricalSpec"] = json!({
        "type": "object", "properties": electrical, "additionalProperties": false,
        "required": spec["required"]
    });

    let mut flowchart = spec["properties"].clone();
    flowchart["domain"] = json!({"enum": [FLOWCHART_DOMAIN.id]});
    flowchart["nodes"]["items"] = json!({"$ref": "#/$defs/FlowchartNode"});
    flowchart["edges"]["items"] = spec["$defs"]["Edge"].clone();
    for key in ["from", "to"] {
        flowchart["edges"]["items"]["properties"][key]["pattern"] = json!(FLOWCHART_ID_PATTERN);
    }
    let mut node = spec["$defs"]["Node"].clone();
    node["description"] = json!(
        "Flowchart node. Use the node ID alone for transitions; start and end are rounded, process is a rectangle and decision is a diamond."
    );
    node["properties"]["id"]["pattern"] = json!(FLOWCHART_ID_PATTERN);
    node["properties"]["type"]["enum"] = json!(KINDS);
    // Rust serializes empty maps. Reject every key, including in generated TypeScript.
    node["properties"]["props"] = json!({
        "title": "FlowchartProperties", "type": "object", "patternProperties": {".*": false}
    });
    spec["$defs"]["FlowchartNode"] = node;
    spec["$defs"]["FlowchartSpec"] = json!({
        "type": "object", "properties": flowchart, "additionalProperties": false,
        "required": spec["required"]
    });

    spec.insert(
        "allOf".into(),
        json!([
            {
                "if": {"properties": {"domain": {"const": ELECTRICAL_DOMAIN.id}}},
                "then": {"$ref": "#/$defs/ElectricalSpec"}
            },
            {
                "if": {"properties": {"domain": {"const": FLOWCHART_DOMAIN.id}}},
                "then": {"$ref": "#/$defs/FlowchartSpec"}
            }
        ]),
    );
    schema
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    fs::create_dir_all(&out)?;
    for (name, mut schema) in [
        ("spec", input_schema()),
        ("layout", schema_for!(ResolvedLayout)),
    ] {
        // "double" is an OpenAPI hint that strict JSON Schema validators reject.
        RecursiveTransform(|part: &mut Schema| {
            if part.get("format").and_then(|v| v.as_str()) == Some("double") {
                part.remove("format");
            }
        })
        .transform(&mut schema);
        fs::write(
            out.join(format!("{name}.schema.json")),
            format!("{}\n", serde_json::to_string_pretty(&schema)?),
        )?;
    }

    Ok(())
}
