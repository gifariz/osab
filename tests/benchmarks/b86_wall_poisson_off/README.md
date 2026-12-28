# B86 - Walls without the Poisson coupling

`"wall_poisson": "off"`: every wall element has no Poisson coupling between its two in-plane directions, with
the same shear modulus G = E / 2 (1 + nu); floors keep their material. Panels 4 m long, 3 m high, 0.3 thick, E
25e6, nu 0.2, four elements of 1 x 3 m each (mesh off):

- VM, VT, VK (Membrane, Shell-Thin, Shell-Thick), fixed at the base, their top joints held along and across
  the wall (as a rigid floor holds them), under 1200 kN down spread as a uniform stress. The strain along the
  wall is zero everywhere, so with the option the top settles P h / (E t L) = 1.2e-4 m; with the coupling (the
  default) it would settle P h (1 - nu^2) / (E t L) = 1.152e-4, 1 / (1 - nu^2) stiffer
  (`solver/tests/wall_poisson.rs` runs both).
- S (Shell-Thin), its top joints in a rigid diaphragm and held vertically, its base free to turn in the wall's
  plane, under 500 kN along the wall: simple shear, the top moves H h / (G t L) = 1.2e-4 either way.
- F, the same panel laid flat as a Shell-Thin floor, one edge fixed, every joint held across, pulled 1200 kN
  at the far edge: a floor keeps its coupling, P h (1 - nu^2) / (E t L) = 1.152e-4 with the option too.

Checks: the top displacements and the reaction totals. Reference: hand.

Reference files: `hand.json` (26 values).
