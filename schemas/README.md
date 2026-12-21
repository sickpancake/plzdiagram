# Diagram contracts

The Rust [models](../crates/core/src/model.rs) define the shared JSON format.
The electrical and flowchart catalogs add domain-specific constraints to the
input schema. Follow the [regeneration steps](../README.md#checks-and-contract-updates)
after changing a field. Both schemas use JSON Schema Draft 2020-12.

- [Input](spec.schema.json) describes nodes and edges. Omitted versions
  default to `0.1-draft` for the existing example. Edge endpoints use a node
  ID with an optional dot and port name in the general case.
- [Electrical input](electrical.md) selects `$defs.ElectricalSpec` in the input
  schema. The shared Rust validator checks actual port names.
- [Flowchart input](flowchart.md) selects `$defs.FlowchartSpec` in the input
  schema. Rust checks transition direction and decision branch labels.
- [Resolved layout](layout.schema.json) requires a version, the source spec,
  and one scene. Its embedded spec uses only the shared envelope. Check the
  source separately against the input schema and validator. The layout is a
  draft contract written by Rust `render` as `.layout.json`.
  Unknown versions are rejected. Changes to the draft can break consumers.
  Before stabilizing it, incompatible changes need a new version and fixtures.

## Coordinate conventions

All points in a scene use the same abstract drawing unit. There is no
implicit physical scale or screen resolution. The coordinate origin is zero
on every axis. Coordinates may be negative.

| Dimension | Point | Axes | Fixture |
| --- | --- | --- | --- |
| `2d` | `[x, y]` | x right, y down | [Plane](../tests/contracts/plane.json) |
| `3d` | `[x, y, z]` | Right-handed, x right, y up, positive z toward the viewer in the front view | [Space](../tests/contracts/space.json) |

Scene nodes are keyed by spec node ID. Each placement has axis-aligned
bounds (`min`, `max`) and absolute port positions. Routes are ordered by
the corresponding spec edges and list points from source to destination.

Schema validation checks shape and dimension. It cannot verify that the
placements cover every node, bounds are ordered, or routes attach to the
correct ports. `ResolvedLayout::check_geometry` checks placement coverage, ordered finite bounds,
route counts and named endpoint anchors before export.
