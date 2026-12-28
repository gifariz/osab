# OpenSees values of the verification document

Made with OpenSees 3.8.0 (openseespy) for OSAB's verification document, whose script compares those of B24, B76 and B81
with OSAB's results of the same models. The table of the document shows B24 and B81. The values of B42 are kept but not compared.

- `b24.json`, `b42.json`: `tests/benchmarks/b24_*` and `b42_*` on their own meshes.
- `b76_<size>.json`: `tests/verification/floor.osab` with floor elements of 1, 0.5, 0.25, 0.125 and 0.0625 m.
  These three: `osab export <model> --to opensees`, and the script it writes run as it is.
- `p_delta.json`: the three columns of `tests/benchmarks/b81_*`, written by hand because the export writes no P-Delta:
  `elasticBeamColumn` with the `PDelta` transformation. The weight (PD) is solved first with full iteration and kept, then the side
  load on top of it; LAT is the increment. The rigid ends of KO1 are members of 0.5 m, a million times as stiff.

`values`: load case, kind, then the joint or the member's end (`B1.i`, `B1.j`), in kN, m and rad. Member forces are those at the ends
of the clear length. All kinds are in the files, also those that the script does not compare (its function `compared`).
