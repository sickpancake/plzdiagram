# How a circuit becomes a drawing

The [electrical layout engine](../crates/domains/src/electrical/layout.rs)
takes parts and wires from a JSON spec. It returns a rectangle and pin
positions for each part, plus a list of points for each wire. The
[SVG renderer](../crates/domains/src/electrical/svg.rs) then places the
symbols and labels. You can inspect the geometry before drawing anything.

## Follow a series loop

![A battery at left connects clockwise through a resistor above it and an LED on the right. The bottom wire returns to the battery.](../examples/electrical/series-loop.svg)

Open the [input](../examples/electrical/series-loop.json) alongside the
[resolved layout](../examples/electrical/series-loop.layout.json). Wire
endpoints name pins. Each group of pins joined by uninterrupted wire forms
one **net**. A component separates its two nets, so walking through the
resistor takes us from the battery's positive net to the LED's anode net.

In a single loop every pin has one wire. The engine starts at the positive
pin, follows each wire to the next part and exits that part on its other
pin. The walk must visit every load before it returns to the battery.
Reversing a JSON edge changes the order of points in its route. It does
not swap the LED's anode and cathode.

The engine places the battery upright at the left and distributes the
remaining parts clockwise over the top, right and bottom. Each two-pin
part spans 40 drawing units between pins. The nominal slot is 80 units,
leaving room for wire on either side. Pin positions and wire bends use
a 20-unit grid. Symbol strokes and text can sit between grid lines.

In this example, the first edge runs from `B1.positive` to `R1.a`.
Under `geometry.scene.routes[0]` you will find

```json
[[0, 60], [0, 0], [60, 0]]
```

Start at the battery, go up to the top-left corner, then turn right toward
the resistor. The y coordinate increases down the page. The first and last
points match the corresponding entries in `geometry.scene.nodes`.

## Reduce parallel branches

![Two LED branches with their own resistors between horizontal rails. The dots show where current can divide and recombine.](../examples/electrical/parallel.svg)

The [parallel example](../examples/electrical/parallel.json) has six
wires and four nets.

| Net | Pins on the net |
| --- | --- |
| Supply | B1.positive, R1.a, R2.a |
| Red branch midpoint | R1.b, D1.anode |
| Green branch midpoint | R2.b, D2.anode |
| Return | D1.cathode, D2.cathode, B1.negative |

Each resistor and LED pair shares a midpoint net with no other load
attached, so the engine joins each pair in series. The two series branches
share the supply and return nets, so the engine combines them into one
parallel block spanning the battery terminals.

```text
Parallel
├── Series
│   ├── R1
│   └── D1
└── Series
    ├── R2
    └── D2
```

For larger circuits the engine repeats the same two reductions. A series
join must occur away from the battery terminals. Each block remembers its
entry pin so the engine can reverse its drawing direction while preserving
pin identities. If reduction stalls, inspect the parts named in the
`unsupported_topology` issue. For example, a wire or component connecting
the midpoints of two branches can form a bridge.

## Place the ladder

Series parts before the first parallel block occupy the top rail. Parts
after the last block sit on the bottom rail, running right to left toward
the battery. The wider rail determines where the first rung starts.

A series chain within a rung adds the heights of its parts. A parallel
block takes the height of its tallest branch and the sum of the branch
widths. This rule applies recursively, so a nested branch reserves space
for its own rungs before its neighbour is placed. Long labels can widen
the column of an upright part.

Each wire leaves its first pin, reaches a rail, follows it, then goes to
its second pin. The engine removes redundant points on straight segments.
Several routes can follow the same rail. Their input order stays intact
so the viewer can match route number `i` to edge number `i`. A junction
dot marks three or more distinct wire directions at a route vertex.

## Try it

From the repository root, generate two files from the same spec.

```sh
cargo run --locked --bin render -- examples/electrical/parallel.json parallel.layout.json --pretty
cargo run --locked --bin render -- examples/electrical/parallel.json parallel.svg
```

Compare each route with its input edge, then follow the two shared rails
in the SVG. See the [pin guide](../schemas/electrical.md) for valid part
connections and the [export guide](../crates/export/README.md) for sizing.
