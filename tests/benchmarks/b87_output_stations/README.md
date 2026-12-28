# B87 - Frame output stations

Where frame results are reported (docs/SOURCES.md, "Frame output stations in the results"). The package
`st_output_stations`: five models in N and mm with zero self-weight, read in m and kN, each row's position and
forces compared row by row in order, repeated positions kept.

| Fixture | Coverage | | --- | --- | | `defaults` (`model.json`) | Two lengths each of beam, column and brace
with no station setting in the text model | | `minimum` | Minimum 3, 4 and 7, with no offsets or unequal rigid
offsets (0.7 m at I, 1.1 m at J) | | `member_loads` | Point loads on and between regular stations; a partial
uniform load (adds no rows) | | `mesh` | Three drawn pieces, a beam split by two crossing beams (minimum 4)
and an unsplit control | | `combinations` | Two load cases, a Linear Add and an Envelope: the same rows, both
rows at a point load in each branch |

Two changes from the package:

- a `count` row per frame, case and branch (the number of rows expected), so a frame with extra rows fails
  too;
- the `defaults` fixture's beams carry `"output_stations": {"min_number": 3}`: a text model with no setting
  means 3 stations for every frame (that fixture's measurement), and the importer writes it so; OSAB's own
  default for a beam with no setting is a 0.5 m spacing. The columns and braces keep no setting and so check
  the default of 3.

The mesh fixture moves the unloaded, disconnected control branches B8 and B9 10 m in Y, so the mesh step does
not join them to B5.

Reference files: `hand.json` (773 values).
