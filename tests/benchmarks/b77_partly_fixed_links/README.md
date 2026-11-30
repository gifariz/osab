# B77 Links fixed in some directions only (expansion joints)
Thirteen independent pairs of L-shaped cantilevers (a 3 m column, then a 2 m beam; fixed bases) whose tips A
and B one linear link joins; each link fixed in some directions and free in the others. U2: the vertical shear
only (an expansion joint); U2D: the same with dj2 = 0.25 m; U2L: a 2 m link; U1, U3, U23, R1, R3: other fixed
directions; SKW: skew in plan with its local axes turned 20 degrees; VER: a vertical link; RIG: all six fixed;
RU2D, RSKW: drawn from B to A, against the frames' end order (a link keeps its ends as drawn: swapping RSKW's
ends changes its values by 5 to 10 %; RU2D's dj2 is at the link's middle, where the end order makes no
difference). Cases UAux ... UBrz: a unit force or moment at A or at B (the full flexibility of both link
ends). Hand: each L's tip flexibility from closed-form cantilever flexibilities (shear deformation included)
carried by statics, the fixed directions as rows of the link's deformation definitions, the forces they pass
from the compatibility solve, reactions by statics (`checks/make_link_benchmarks.py`). For a U2 link with dj2
= 0 between two straight cantilevers (length a, link length g) the shear passed is P (a^3/3) / (2a^3/3 + g a^2
+ g^2 a) for a load P at end j and P (a^3/3 + g a^2/2) / (2a^3/3 + g a^2 + g^2 a) for one at end i (end i also
takes the moment of the shear). Link forces: a fixed direction reports the force its constraint carries (the
hand values: the forces of the compatibility solve), a free direction none. Reference: the sub-models of the
partly fixed links probes a and d (`checks/probe_data/links`), without the link forces of fixed directions
(the reference program reports none there).

Reference files: `hand.json` (7,488 values).
