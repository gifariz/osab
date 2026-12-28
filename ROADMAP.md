# Roadmap

OSAB is a structural analysis program for buildings: a desktop app (with a Windows installer and portable
build), a browser demo and a command-line tool to model frames, floors and walls, analyse them and inspect
the results. This page says what it does today and what comes next. Plans change; nothing here is a promise
of dates.

## What OSAB does today
- **Modelling:** frames and trusses (sections from shapes, a steel list or nonprismatic segments, releases,
  end offsets, insertion points, property modifiers), orthotropic and nonlinear materials, floors and walls
  (thin and thick shells, membrane and deck floors, simplified rectangular walls and slabs, openings, warped
  quads), joint, line and area springs (including one-sided springs), rigid and partly fixed links (gap,
  hook, multilinear and plastic laws), the hinge library (lumped frame hinges, fiber column hinges, fiber
  walls and capacity-only strength entries), rigid and semi-rigid diaphragms, stories, several grid
  systems (moved, turned, general lines), groups, pier and spandrel labels; input tables that can be edited in
  place, by pasting or through Excel.
- **Meshing:** automatic floor and wall meshes (general or rectangular, finer near openings and corners),
  stored meshes, areas kept as one element, frames joined where they cross and split at area edges, tolerant
  merging and edge ties for untidy drawings.
- **Loads:** load patterns (joint, frame and area loads, self-weight, shell load sets, notional loads, user
  and automatic ASCE 7 / KDS seismic and wind loads), time functions, ground motions, record sets with
  scaling, multi-step load cases and load combinations (linear add, envelope, SRSS, mean).
- **Analysis:** linear static, P-Delta (from mass or iteratively from loads), cracked floor deflections
  (with floor and beam bar design), multiple modal cases (Eigen or Ritz vectors) and mass sources, response
  spectrum cases (user, ASCE 7-16/22 and KDS 41 17 00; CQC, SRSS, absolute; directional rules, eccentricity),
  linear buckling, nonlinear static and pushover (load or displacement control), large displacements of
  frames, construction stages with nonlinear parts, P-Delta, creep, shrinkage and strength gain, and the cases
  that go on from them, periods and lateral loads on cracked floors, modal time history (also with nonlinear
  links), and linear and nonlinear direct-integration time history (Newmark, HHT-alpha, Rayleigh and modal
  damping, continuing histories, stop and resume).
- **Results and checks:** results on request and live-streamed history folders, displacements, reactions,
  frame, link and shell forces, shell stresses, base reactions, story drifts and forces, pier and spandrel
  forces, diaphragm centres and accelerations, modal periods, mass ratios and load participation, monitors,
  acceptance and strength checks across record sets, and the run log; contour, hinge-state and deformed
  views, tables, export to Excel and CSV.
- **Import and export:** ETABS text model (.e2k) and SAFE text model (.f2k) import and export with
  conversion reports; export of an OpenSeesPy script (command line, linear static and modal cases).
- **Verification:** every feature is checked on benchmark models and nonlinear and staged-construction
  packages against hand calculations and OpenSees ([docs/VERIFICATION.md](docs/VERIFICATION.md)).

## Next
- Large displacements together with frame hinges and construction stages.
- More of the benchmark models checked against OpenSees, through the script export.
- Faster and lighter results views for very large models.

## Later
- Member design checks (steel and concrete frames and walls beyond cracked-floor reinforcement and
  acceptance checks).
- The desktop app for macOS and Linux (the web demo and the command-line tool already run there).

## Not planned for now
General section cuts, automatic load combinations.
