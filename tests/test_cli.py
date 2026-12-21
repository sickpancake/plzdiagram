import json
import subprocess
from pathlib import Path

import pytest

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"
LOOP = EXAMPLES / "electrical/series-loop.json"
FLOWCHART = EXAMPLES / "flowchart/review-loop.json"


@pytest.fixture
def plz(tmp_path):
    def run(*args, data=None, status=0):
        result = subprocess.run(
            ["plz", *args], cwd=tmp_path, input=data, capture_output=True, check=False
        )
        assert result.returncode == status, (result.stdout, result.stderr)
        if status == 2:
            assert result.stderr and not result.stdout
        return result.stdout

    return run


def test_switch_and_edit(plz):
    plz("new", "loop", "--domain", "electrical")
    plz("add", "B", "battery", "--props", '{"voltage_v":9}')
    plz("new", "other")
    plz("--diagram", "loop", "add", "R", "resistor", "--label", "470 Ω")
    assert json.loads(plz("show"))["nodes"] == []
    assert plz("list").splitlines() == [b"  loop", b"* other"]
    plz("use", "loop")
    plz("connect", "B.positive", "R.a")
    plz("connect", "R.b", "B.negative")
    nodes = json.loads(plz("show"))["nodes"]
    assert nodes[0]["props"] == {"voltage_v": 9}
    assert nodes[1]["label"] == "470 Ω"
    assert json.loads(plz("validate")) == []
    assert b"<svg" in plz("render")


def test_failed_edits_preserve_selection_and_spec(plz):
    plz("show", status=2)
    plz("new", "loop", "--from", LOOP)
    before = plz("show")
    plz("use", "missing", status=2)
    plz("new", "loop", status=2)
    plz("new", "invalid", "--from", "[]", status=2)
    plz("add", "X", "resistor", "--props", "{", status=2)
    (issue,) = json.loads(plz("connect", "R1.bad", "B1.negative", status=1))
    assert issue["code"] == "unknown_port" and issue["path"] == "/edges/3/from"
    assert issue["hint"]
    (issue,) = json.loads(plz("add", "B1", "battery", status=1))
    assert issue["code"] == "duplicate_id"
    assert plz("show") == before


def test_agent_render(plz, tmp_path):
    expected = LOOP.with_suffix(".svg").read_bytes()
    assert plz(LOOP) == expected
    assert plz(LOOP.read_text(encoding="utf-8")) == expected
    assert plz("-", data=LOOP.read_bytes()) == expected
    spec = json.loads(LOOP.read_bytes())
    spec["title"] = "x" * 200_000
    payload = json.dumps(spec).encode()
    plz("render", "-", "-o", "circuit.svg", data=payload)
    assert (tmp_path / "circuit.svg").read_bytes() == expected
    assert json.loads(plz("validate", "-", data=payload)) == []
    assert not (tmp_path / ".plz").exists()


def test_flowchart_render(plz, tmp_path):
    expected = FLOWCHART.with_suffix(".svg").read_bytes()
    assert plz(FLOWCHART) == expected
    assert json.loads(plz("validate", str(FLOWCHART))) == []
    plz("render", str(FLOWCHART), "-o", "review.svg")
    assert (tmp_path / "review.svg").read_bytes() == expected

    spec = json.loads(FLOWCHART.read_bytes())
    spec["edges"][3]["label"] = "yes"
    (issue,) = json.loads(
        plz("validate", "-", data=json.dumps(spec).encode(), status=1)
    )
    assert (
        issue["code"] == "duplicate_branch_label" and issue["path"] == "/edges/3/label"
    )


def test_flowchart_edit_rejects_duplicate_branch_without_changing_source(plz):
    plz("new", "review", "--domain", "flowchart")
    plz("add", "check", "decision", "--label", "Ready?")
    plz("add", "done", "end")
    plz("connect", "check", "done", "--label", "yes")
    before = plz("show")
    (issue,) = json.loads(
        plz("connect", "check", "check", "--label", " yes ", status=1)
    )
    assert (issue["code"], issue["path"]) == (
        "duplicate_branch_label",
        "/edges/1/label",
    )
    assert plz("show") == before
    plz("connect", "check", "check", "--label", "no")
    assert plz("render") == plz("-", data=plz("show"))


def test_bad_input_preserves_files(plz, tmp_path):
    source = tmp_path / "source.json"
    source.write_bytes(LOOP.read_bytes())
    plz(source, "-o", source, status=2)
    plz("render", "-", "-o", source, data=b"{", status=2)
    (issue,) = json.loads(plz(EXAMPLES / "hello.json", "-o", source, status=1))
    assert issue["code"] == "unsupported_domain" and issue["path"] == "/domain"
    assert source.read_bytes() == LOOP.read_bytes()


def test_render_protects_workspace_and_aliases(plz, tmp_path):
    plz("new", "loop", "--from", LOOP)
    before = plz("show")
    db = tmp_path / ".plz/diagrams.db"
    alias = tmp_path / "alias.svg"
    alias.hardlink_to(db)
    plz(LOOP, "-o", db, status=2)
    plz("-", "-o", alias, data=LOOP.read_bytes(), status=2)
    assert plz("show") == before


def test_large_agent_graph(plz):
    nodes = [{"id": str(i), "type": "process"} for i in range(10_000)]
    edges = [{"from": str(i), "to": str(i + 1)} for i in range(len(nodes) - 1)]
    graph = {"domain": "flowchart", "nodes": nodes, "edges": edges}
    data = json.dumps(graph).encode()
    assert json.loads(plz("validate", "-", data=data)) == []
    plz("new", "big", "--from", "-", data=data)
    assert json.loads(plz("show")) == graph
