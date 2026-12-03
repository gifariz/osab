# B80 - Twisting tower on a podium (the web demo's model)

A 15-story concrete building with a machine room over the core, 57.5 m high; kN, m; written by
`checks/make_demo_building.py`. Objects as the app draws them (frame ends in the end-order rule, story joints
in the diaphragm, automatic end offsets), C35 (E = 27.8e6 kN/m², weight 24 kN/m³).

- **Plan**: 16 rays from O = (28, 12). An 8 x 8 m core round O's bay (x 24 to 32, y 8 to 16), 0.3 m Shell-Thin
  walls, drawn per story in two bands (to the door's 2.2 m and above), so every wall's mesh lines meet at the
  corners; a 2 m door in the south wall on every story (the piece above it is spandrel SD; piers PE, PN, PW,
  PS).
- **Podium** (L1 to L3, 4.5, 4 and 4 m): three rings of columns on the rays (the oval, a middle ring, the
  outline): round C90 (0.9 m) on the oval, C80 and C70 squares on the others; a 56 x 28 m outline with a
  curved front (y = -6 sin(pi x / 56)), where the first story's columns are raked (CR60, their bases 3 m
  further in); 0.22 m floors; an atrium through L2 and L3 (two inner bays left out); B40x70 beams on every
  ring and ray.
- **Tower** (L4 to L15, 3.5 m): a 34 x 22 m oval of 16 sides that turns 4 degrees a story (48 degrees at L15),
  the top floor 0.85 of the oval (a tapering crown); its round columns (0.8 m to L9, 0.7 m above) run from
  each floor's corner to the next floor's, so all are sloped (braces by the default angle limits); B35x60
  beams round the oval and from each corner to the core (to the next core point every 22.5 degrees of turn);
  0.2 m floors. A roof over the core at MR.
- **Floors** are four-cornered bays between rays and rings, each with a **stored mesh** of bilinear pieces
  (tower 2 x 5, podium 2 x 5, 2 x 3 and 2 x 3; a bay round an outline corner is split there), so the shared
  edges line up; walls and the core roof are meshed by the mesh step (2 m). 4,631 analysis joints, 4,481 shell
  elements.
- **Loads**: DEAD (self weight), SDL 1.5 kN/m² and 6 or 4 kN/m on the podium edge and tower ring beams, LIVE 4
  / 2.5 / 1 kN/m² (podium, tower, roofs); EQX, EQY: ASCE 7-16 seismic (Ss 1, S1 0.4, site D, R 7, the period
  from the modal case, Ct 0.016, x 0.9); WX, WY: ASCE 7-16 wind at 0 and 90 degrees (115 mph, exposure C, case
  1, exposure from the diaphragm). Mass from the elements, SDL and 0.25 LIVE; modal case of 12 modes; RSX, RSY
  on an ASCE-shaped function (SDS 0.8, SD1 0.45) times g / 7 (CQC). Combinations GRAV, EQ-X (with RSX), WIND-X
  and the envelope LATENV. One rigid diaphragm D1 on every floor.

**Hand** (`hand.json`): the base reactions FZ, MX, MY of SDL and LIVE by statics (each bay's load at its
centroid, each beam's at its middle).

Values: displacements of the model's joints and reactions of every restrained joint (the load cases and GRAV);
frame end forces of the first story's and the tower's columns and of the radial beams of L4 and L10 (DEAD,
EQX, RSX, WY, GRAV); base reactions and story drifts of every case and combination (a story drift only where
the largest is at one of the model's joints: in the twin every mesh joint is an object point, which the
program's drifts also scan; OSAB on the twin gives the program's value there too, e.g. MR's Y drift under DEAD
at a roof mesh joint); pier and spandrel forces (not of EQ-X and LATENV, whose program rows carry no step);
periods and mass ratios (UX, UY, RZ). `osab bench`: all within tolerance, the largest error 0.00148%.

Reference files: `hand.json` (6 values).
