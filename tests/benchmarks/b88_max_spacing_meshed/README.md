# B88 - Largest station spacing on meshed beams

Where frame results are reported with a largest station spacing (docs/SOURCES.md, "Frame output stations in
the results"). The package `st2_max_spacing_meshed`: six 6 m beams in one linear static case A, read in kN and
m.

| Beam | Variable | | --- | --- | | B1 | 0.5 m spacing, crossed at 1, 2.35 and 4.1 m, a 17 kN point load at 3
m (inside a piece) | | B2 | The same crossings plus one at 0.2 m inside the 0.25 m rigid offset at I; a 0.4 m
rigid offset at J | | B3 | Crossings at 1.0001, 2.001 and 4.01 m: 0.1, 1 and 10 mm past the unmeshed grid | |
B4 | Unsplit, a 17 kN point load at 3 m on a regular station | | B5 | Unsplit, no station setting in the text
| | B6 | Unsplit, B2's offsets |

The spacing goes by analysis piece and restarts at each point load: every stretch [a, b] is divided into
max(1, ceil((b - a - 1 mm) / 0.5 m)) equal parts, both ends included. A piece wholly inside an offset has no
rows.

Two changes from the package:

- a `count` row per frame (the number of rows expected), so a frame with extra rows fails too;
- the frames with no station setting in the text (B5 and the crossing arms) carry `"output_stations":
  {"min_number": 3}`: a text model with no setting means 3 stations (text models save MINNUMSTA 3 for them),
  and the importer writes it so; OSAB's own default for a beam with no setting is a 0.5 m spacing.

The package's `"mesh": "off"` (the older word: areas whole, frames still split) is left out: the model has no
areas, so its run is the same, and the solver-alone deflection test (`solver/tests/station_displacements.rs`)
then leaves it to the mesh step its crossings need. The mesh step turns ten crossing arms to OSAB's end order;
their reference forces are zero and their three stations symmetric.

Reference files: `hand.json` (863 values).
