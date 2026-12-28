# B85 - A split frame's mass at its pieces' ends

`mass_source.frame_mass` `pieces`: a frame the mesh step splits gives half of each analysis piece's mass to
each of the piece's own ends, so its mass sits at every joint along it. A square ring of four beams, 8 m a
side, around (4, 4) at z = 3, in rigid diaphragm D1; each beam one frame object, its joints every 2 m held in
UZ, RX and RY, so the default mesh splits each into four pieces of 2 m. Lateral joint springs at the four
corners (UX 1000, UY 2000 kN/m) are the only lateral stiffness. Beams 0.3 x 0.6, weight 24 kN/m3, mu = 4.32 /
g t/m; nothing else has mass. Mass source: element mass only, lateral only, not lumped at stories,
`frame_mass` `pieces`. Modal case: 3 modes.

Hand: total mass 32 mu either way, rotational stiffness 192000 kN m about the centre. Iz with the mass at the
pieces' ends 704 mu (each side's three inner joints 2 mu at r^2 = 20, 16, 20; each corner mu from each side at
r^2 = 32); at the objects' ends (the default) 1024 mu, the torsion period 0.30455 s instead of 0.25252 s (the
model without the option gives exactly that). Checks: the three periods, the mass ratios (1 in each mode's own
direction), the story's mass and centre of mass. Both rules side by side, as named mass sources, with mass
from a pattern's self-weight and frame loads too: `solver/tests/frame_mass_pieces.rs`. Reference: hand.

Reference files: `hand.json` (10 values).
