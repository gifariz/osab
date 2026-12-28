# B84 - Edge constraints off

`"edge_ties": "off"`: the mesh step makes no edge constraints. A 4 x 4 m Shell-Thin floor (meshed 4 x 4 at the
default size) on a 4 x 3 m Membrane wall (one element, the default for Membrane walls) along its edge y = 0
and two columns at its far corners. With edge constraints the floor's three mesh joints on the wall's top edge
are tied to it (`engine/tests/walls.rs`, `membrane_walls_stay_one_element_tied_by_edge_constraints`); here
they are left loose and the mesh step lists them in a warning, and the floor's edge rests on the wall at its
two corners only.

Hand: the reaction totals (statics). The loose joints and the warning are checked in `engine/tests/walls.rs`
(`edge_constraints_off_leave_the_joints_loose_and_list_them`).

Reference files: `hand.json` (3 values).
