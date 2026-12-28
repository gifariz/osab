# B83 - Shells without drilling stiffness

`"drilling_stiffness": "off"`: no shell resists a joint's turn about its normal (each element's corner turns
condensed out of its membrane). One model of two parts:

- B22's walls (6 x 1.2 m, t 0.3, 6 x 2 areas; Membrane at y = 0, Shell-Thin at y = 3) under end moments M = 30
  kN m, held at the middle joint of the left end and, here, in UZ at the middle joint of the right end
  (without drilling stiffness a wall held at one joint turns freely in its plane). Hand: pure bending in plane
  stress, uz = kappa x (L - x) / 2 - nu kappa z^2 / 2, kappa = M / EI: exact at every joint.
- B25's 3 x 3 m wall with a beam framing into its top corner in its plane, and the column at the beam's other
  end (names with a leading B, 10 m along Y). Hand: the beam is pinned at the wall (its end moment there zero)
  under LAT and GRAV; B25's reaction totals.

The joints' turns about the walls' normal (RY) are restrained automatically and listed in the run's notes, but
the one where the beam meets the wall. Reference: hand.

Reference files: `hand.json` (48 values).
