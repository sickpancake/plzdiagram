# Electrical JSON inputs

Use `"domain": "electrical"` with the shared `0.1-draft` format.
[Try the example](../examples/electrical/meters.json) with
`plzdiagram validate examples/electrical/meters.json`. Success prints `[]`.

A node needs a unique `id` and a catalog `type`. Use ASCII letters, digits,
underscores and hyphens for IDs. Use `label` for display text such as `4.7 kΩ`.
A wire can name a whole node or a case-sensitive pin such as `B1.positive`.
Use named pins to specify an unambiguous circuit. Reuse a pin to branch.

| Type | Pins | Accepted properties |
| --- | --- | --- |
| battery | positive, negative | voltage_v, cells, capacity_ah, internal_resistance_ohm |
| resistor | a, b | resistance_ohm, power_w, tolerance |
| capacitor | a, b | capacitance_f, rated_voltage_v, tolerance |
| inductor | a, b | inductance_h, resistance_ohm, tolerance |
| switch | a, b | state (open or closed) |
| lamp | a, b | voltage_v, power_w, resistance_ohm |
| led | anode, cathode | color, forward_voltage_v, current_a |
| diode | anode, cathode | forward_voltage_v, rated_current_a |
| ground | gnd | symbol (earth, chassis or signal) |
| ammeter | positive, negative | mode, range_a, reading_a, internal_resistance_ohm |
| voltmeter | positive, negative | across (required), mode, range_v, reading_v, input_resistance_ohm |

The existing `custom` placeholder has no pins or properties. Use its ID alone.
Properties go in `props`. Omit unknown quantities. Use numbers in the named
unit, e.g. `"capacitance_f": 1e-7` for 100 nF and `"tolerance": 0.05` for 5%.
Battery voltage is the total voltage. Meter mode is `dc` or `ac`. See the
[generated schema](spec.schema.json) for all ranges and choices.

```json
{"id":"V1","type":"voltmeter","props":{"across":["R1","R2"],"range_v":10}}
```

List distinct component IDs along the measured path from the positive probe
to the negative probe. The list describes intent. Create the wires separately
in `edges`. Rust checks meter wiring after validating the properties and pins.

## Meter wiring

Use explicit pins on the measured components and meters. Whole-node
references never substitute for a specific pin. Wires are undirected.
Connected wires form one net, including branches at shared pins.

- A voltmeter spans two distinct nets. Follow the named two-pin components
  from the positive probe to the negative probe without revisiting a net.
  Another voltmeter cannot form a step. An open switch still has two pins
  and can be measured.
- An ammeter sits in a wire. Both leads need another terminal and at least
  one end must be unbranched. Voltage probes do not count as branches.
  A direct bridge across a two-pin part fails the series check.

In the example, shorten `across` to `["R1"]` while leaving the leads in place.
The CLI reports `not_parallel` at `/nodes/4/props/across`. Move
`V1.negative` to `R1.b` to measure just R1.

## Nominal DC checks

After meter wiring, Rust solves the nominal DC steady state of a single-battery
series-parallel circuit when enough values are present. Ideal wires have no
resistance. A closed switch and an ideal inductor have none either, an open
switch or capacitor is an open circuit, meters use their stated internal or
input resistance, and a lamp can use `resistance_ohm` or the resistance implied
by `voltage_v` and `power_w`. In an open branch, zero current still fixes the
voltage of regions connected to the branch terminals through resistive parts;
genuinely floating regions are skipped. Unknown parts, nonlinear diodes,
multiple batteries and unsupported topologies skip the exact calculation rather
than guessing.

For meters in `dc` mode (the default), the validator compares `reading_a` and
`reading_v` with the calculated current or probe voltage when available.
In `ac` mode the meter still loads the circuit, but the DC model cannot predict
its reading. In either mode a stated reading must fit the stated range.

The validator also checks nominal DC meter ranges,
resistor power, capacitor voltage and lamp voltage, and reports
`incorrect_reading`, `meter_out_of_range` or `exceeds_component_rating`.
Reading, range and rating comparisons use a relative tolerance of 0.1% at
every scale, including nanoampere and picovolt measurements.
It also rejects zero-resistance battery shorts (`short_circuit`). These are
nominal textbook checks, not transient or SPICE simulation: capacitor charging,
inductor current ramps, component tolerances, temperature and measurement noise
are outside the model.

Diodes and LEDs are nonlinear, so the validator does not calculate their exact
current. It does reject unsafe wiring that is clearly wrong independent of the
exact current: a forward diode or LED with no series current-limiting part
(`missing_current_limit`) and parallel diode or LED branches sharing one
limiter (`unbalanced_parallel_diodes`). Series resistance can be a resistive
network, and documented battery internal resistance counts for one diode. Give
each parallel branch its own series resistor.
