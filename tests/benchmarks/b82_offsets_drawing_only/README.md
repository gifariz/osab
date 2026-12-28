# B82 - Insertion offsets moving the drawing only, model-wide

B62's model (offset cantilevers K1, K2; T-beam floors T1, T2 at cardinal point 8 and Top) with
`"insertion_offsets": "drawing-only"`. K1 and T1 have the stiffness transform on their frames and areas, K2
and T2 do not; with the setting every transform is ignored, so K1 and T1 must give what K2 and T2 give: each
element between its joints, beam and floor each bending about its own axis (T2's mid-span deflection 5.13 mm
under Q against T1's 2.65 mm with the transform, B62).

Reference files: none published; `osab bench` runs the model to check that it solves.
