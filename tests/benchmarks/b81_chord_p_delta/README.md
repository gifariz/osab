# B81 - P-Delta with the chord-only geometric stiffness

`p_delta.geometric_stiffness` `chord-only`: each frame's geometric stiffness is P / l on the transverse
translations of its flexible length's ends, no rotation terms. Structures 10 m apart, E 25e6, no weight;
columns 0.3 x 0.6 (the 0.6 depth along X), 3 m, no shear deformation. P-Delta iterative from loads: pattern PD
x 1 (3000 kN down on each top). Cases PD and LAT (10 kN X, 5 kN Y on each top), combination PDLAT. Its
buckling factors with the chord only (a buckling case needs file format 3, which benchmark files do not use)
are checked in `engine/tests/buckling.rs` (`chord_only_buckling_factors_are_the_hand_values`).

- K1 one element: lateral stiffness 3 EI / L³ - P / L exactly (14000 kN/m in X, 2750 in Y; the consistent
  geometric stiffness gives 3 EI / L³ - 1.2 P / L); its buckling factors 3 EI / L² / P (15 and 3.75).
- K4 four elements of 0.75 m: the chord on each piece.
- KO1 end offsets 0.5 m with rigid-zone factor 1: the chord over the flexible 2 m, the rigid arms as bars.

Checks: tip displacements, base moments H L + P u, K1's moments at mid-height from the chord (H L / 2 + P u /
2, linear between the ends). Reference: hand (small direct-stiffness solves).

Reference files: `hand.json` (20 values).
