# Flowchart JSON inputs

Use `"domain": "flowchart"` with the shared `0.1-draft` format.
[Try the example](../examples/flowchart/review-loop.json) with
`plzdiagram validate examples/flowchart/review-loop.json`. Success prints `[]`.

A node needs a unique `id` and one catalog `type`. Use ASCII letters, digits,
underscores and hyphens for IDs. Use `label` for display text. Flowchart
transitions use the whole node ID; unlike electrical pins, dotted endpoints
such as `review.yes` are invalid.

| Type | Shape | Use |
| --- | --- | --- |
| start | rounded rectangle | entry point |
| process | rectangle | work or state |
| decision | diamond | branch point |
| end | rounded rectangle | terminal point |

Edges are directed transitions in the order written. `label` is optional display
text, typically `yes` and `no` on decision branches. Omit `props` or leave it
empty as in an exported layout. Any property inside it is rejected.

```json
{"from":"review","to":"publish","label":"yes"}
```

After shape and endpoint validation, Rust checks domain semantics:

- `end` nodes cannot have outgoing transitions (`invalid_transition` at `/edges/<n>/from`).
- `start` nodes cannot have incoming transitions (`invalid_transition` at `/edges/<n>/to`).
- Outgoing edges from one `decision` cannot reuse the same non-empty label
  (`duplicate_branch_label` at `/edges/<n>/label`). Leading and trailing
  whitespace is ignored when comparing labels.

## Layout and drawing

`flowchart::layout::layout` ranks nodes in a layered top-to-bottom graph,
orders each layer deterministically, and returns the shared 2D
`ResolvedLayout`. It accepts disconnected and cyclic flowcharts by choosing
the first unplaced node in input order as a deterministic restart. Edges route
at right angles. Repeated transitions have separate attachment points.
Column spacing and the drawing bounds account for transition label widths.
Self-loops, backward edges and edges that skip rows use distinct outside lanes.
Where another node blocks a side exit, the transition turns in the gap between
rows. Lines can still cross each other in dense graphs.

The Rust SVG renderer draws start and end nodes as rounded rectangles,
process nodes as rectangles, decision nodes as diamonds, and arrowheads on
transition ends. The renderer is deterministic; the example's bytes are kept
at [review-loop.svg](../examples/flowchart/review-loop.svg).

Presentation title and caption options match electrical exports but are hidden
by default. Flowcharts have no domain-specific layout controls yet.
