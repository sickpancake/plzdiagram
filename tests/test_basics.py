import json
import subprocess
from dataclasses import asdict
from pathlib import Path

import pytest
from jsonschema import Draft202012Validator

from plzdiagram import validate

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT / "examples/hello.json"
CASES = ROOT / "tests/contracts"


def test_example_spec_is_valid():
    assert validate(EXAMPLE.read_text(encoding="utf-8")) == []


def test_validator_catches_unknown_node():
    issues = validate(
        json.dumps(
            {
                "domain": "example",
                "nodes": [{"id": "a", "type": "box"}],
                "edges": [{"from": "a", "to": "zzz"}],
            }
        )
    )
    assert len(issues) == 1 and "zzz" in issues[0].message


def test_shared_diagnostics():
    issues = validate((CASES / "issues.json").read_text(encoding="utf-8"))
    assert [(issue.code, issue.path) for issue in issues] == [
        ("duplicate_id", "/nodes/1/id"),
        ("unknown_node", "/edges/0/to"),
        ("unknown_node", "/edges/1/from"),
    ]


@pytest.mark.parametrize("bad", ["{", "{}", '{"domain":"x","nodes":[],"version":"v9"}'])
def test_bad_input(bad):
    with pytest.raises(ValueError) as exc:
        validate(bad)
    assert "line " in str(exc.value) and "column " in str(exc.value)
    assert ("JSON syntax" if bad == "{" else "spec.schema.json") in str(exc.value)


@pytest.mark.parametrize(
    "path,status",
    [(EXAMPLE, 0), (CASES / "issues.json", 1), (CASES / "invalid.json", 2)],
)
def test_installed_command(path, status):
    result = subprocess.run(
        ["plzdiagram", "validate", str(path)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == status
    if status == 2:
        assert result.stderr.startswith("plzdiagram:") and not result.stdout
    else:
        assert len(json.loads(result.stdout)) == (3 if status else 0)


@pytest.mark.parametrize(
    "schema,case,valid",
    [
        ("spec", EXAMPLE, True),
        ("spec", CASES / "issues.json", True),
        ("layout", CASES / "plane.json", True),
        ("layout", CASES / "space.json", True),
        ("layout", CASES / "invalid.json", False),
    ],
)
def test_contracts(schema, case, valid):
    path = ROOT / "schemas" / f"{schema}.schema.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    Draft202012Validator.check_schema(document)
    assert (
        Draft202012Validator(document).is_valid(
            json.loads(case.read_text(encoding="utf-8"))
        )
        is valid
    )


def test_electrical_port_repairs_work_in_library_and_cli(tmp_path):
    spec = {
        "domain": "electrical",
        "nodes": [
            {"id": "power", "type": "battery"},
            {"id": "r", "type": "resistor"},
            {"id": "light", "type": "led"},
        ],
        "edges": [
            {"from": "power.positve", "to": "r.a"},
            {"from": "r.b", "to": "light.positive"},
            {"from": "light.cathode", "to": "power.negative"},
        ],
    }
    path = tmp_path / "circuit.json"
    path.write_text(json.dumps(spec), encoding="utf-8")
    issues = validate(path.read_text(encoding="utf-8"))
    assert [(i.code, i.path) for i in issues] == [
        ("unknown_port", "/edges/0/from"),
        ("unknown_port", "/edges/1/to"),
    ]
    assert "positve" in issues[0].message and "battery" in issues[0].message
    assert "power.positive" in issues[0].hint and "power.negative" in issues[0].hint
    assert "light.anode" in issues[1].hint and "light.cathode" in issues[1].hint
    args = ["plzdiagram", "validate", str(path)]
    result = subprocess.run(args, capture_output=True, text=True, check=False)
    assert result.returncode == 1
    assert json.loads(result.stdout) == [asdict(issue) for issue in issues]

    spec["edges"][0]["from"] = "power.positive"
    spec["edges"][1]["to"] = "light.anode"
    path.write_text(json.dumps(spec), encoding="utf-8")
    result = subprocess.run(args, capture_output=True, text=True, check=True)
    assert json.loads(result.stdout) == []


@pytest.mark.parametrize(
    "endpoint,code,repair",
    [
        ("r", None, None),
        ("r.", "unknown_port", "r.a"),
        ("r.a.extra", "unknown_port", "r.b"),
        ("r.A", "unknown_port", "r.a"),
        ("x.pin", "unknown_port", "Use 'x'"),
        ("missing.pin", "unknown_node", "r, x"),
    ],
)
def test_endpoint_resolution(endpoint, code, repair):
    spec = {
        "domain": "electrical",
        "nodes": [{"id": "x", "type": "custom"}, {"id": "r", "type": "resistor"}],
        "edges": [{"from": endpoint, "to": "x"}],
    }
    issues = validate(json.dumps(spec))
    if code is None:
        assert issues == []
    else:
        (issue,) = issues
        assert (issue.code, issue.path) == (code, "/edges/0/from")
        assert repair in issue.hint


def test_flowchart_validation_and_example_schema():
    spec = json.loads(
        (ROOT / "examples/flowchart/review-loop.json").read_text(encoding="utf-8")
    )
    assert validate(json.dumps(spec)) == []
    schema = json.loads((ROOT / "schemas/spec.schema.json").read_text(encoding="utf-8"))
    assert Draft202012Validator(schema).is_valid(spec)

    # A resolved layout includes the empty property map from the Rust model.
    spec["nodes"][0]["props"] = {}
    assert Draft202012Validator(schema).is_valid(spec)
    assert validate(json.dumps(spec)) == []
    spec["nodes"][0]["props"]["direction"] = "down"
    assert not Draft202012Validator(schema).is_valid(spec)
    (issue,) = validate(json.dumps(spec))
    assert (issue.code, issue.path) == ("unknown_property", "/nodes/0/props/direction")
    del spec["nodes"][0]["props"]

    spec["nodes"][2]["type"] = "choice"
    spec["edges"][2]["label"] = "yes"
    spec["edges"][3]["label"] = "yes"
    issues = validate(json.dumps(spec))
    assert [(issue.code, issue.path) for issue in issues] == [
        ("unknown_component", "/nodes/2/type")
    ]
    assert "decision" in issues[0].hint

    spec["nodes"][2]["type"] = "decision"
    issues = validate(json.dumps(spec))
    assert [(issue.code, issue.path) for issue in issues] == [
        ("duplicate_branch_label", "/edges/3/label")
    ]


def test_domain_without_catalog_keeps_named_endpoints():
    spec = {
        "domain": "custom",
        "nodes": [{"id": "r", "type": "resistor"}],
        "edges": [{"from": "r.input", "to": "r.output"}],
    }
    assert validate(json.dumps(spec)) == []
