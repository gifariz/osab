// Toolbar icons: 16 x 16 line drawings in the text colour (one per toolbar command).

import type { ReactElement } from "react";

import type { CommandName } from "./commands";

const P = (d: string) => <path d={d} />;

/** The drawing of each toolbar command's icon (paths and shapes inside a 16 x 16 box). */
const SHAPES: Partial<Record<CommandName, ReactElement>> = {
  newModel: (
    <>
      {P("M4 1.5h5l3 3v10h-8z")}
      {P("M9 1.5v3h3")}
    </>
  ),
  open: (
    <>
      {P("M1.5 4.5h4l1.5 1.5h7.5v8h-13z")}
      {P("M1.5 7.5h13")}
    </>
  ),
  save: (
    <>
      {P("M2 2h10l2 2v10h-12z")}
      {P("M5 2v4h6v-4")}
      <rect x="4.5" y="9" width="7" height="5" />
    </>
  ),
  undo: (
    <>
      {P("M5 3.5l-3 3 3 3")}
      {P("M2 6.5h7a4.5 4.5 0 0 1 0 9h-2")}
    </>
  ),
  redo: (
    <>
      {P("M11 3.5l3 3-3 3")}
      {P("M14 6.5h-7a4.5 4.5 0 0 0 0 9h2")}
    </>
  ),
  select: (
    <>
      <rect x="1.5" y="1.5" width="13" height="13" strokeDasharray="2 1.5" />
      {P("M6 5l5 5-2.2.2 1.2 2.6-1 .5-1.2-2.6L6 12z")}
    </>
  ),
  drawJoint: <circle cx="8" cy="8" r="3" fill="currentColor" />,
  drawFrame: (
    <>
      {P("M2.5 13.5l11-11")}
      <circle cx="2.5" cy="13.5" r="1.3" fill="currentColor" />
      <circle cx="13.5" cy="2.5" r="1.3" fill="currentColor" />
    </>
  ),
  drawArea: P("M2 12.5l3-9h9l-3 9z"),
  drawLink: (
    <>
      {P("M1.5 8h3l1-2.5 1.5 5 1.5-5 1.5 5 1-2.5h3")}
    </>
  ),
  view3d: (
    <>
      {P("M8 1.5l6 3v7l-6 3-6-3v-7z")}
      {P("M2 4.5l6 3 6-3M8 7.5v7")}
    </>
  ),
  parallel: (
    <>
      {P("M3 5.5h8v8h-8z")}
      {P("M3 5.5l2.5-3h8l-2.5 3M13.5 2.5v8l-2.5 3")}
    </>
  ),
  viewPlan: (
    <>
      <rect x="2" y="2" width="12" height="12" />
      {P("M2 8h12M8 2v12")}
    </>
  ),
  viewXZ: (
    <>
      {P("M2 14.5h12M3.5 14.5v-11M12.5 14.5v-11M3.5 9h9M3.5 3.5h9")}
      <text x="8" y="7.6" fontSize="4.5" textAnchor="middle" stroke="none" fill="currentColor">
        X
      </text>
    </>
  ),
  viewElev: (
    <>
      {P("M2 14.5h12M3.5 14.5v-11M12.5 14.5v-11M3.5 9h9M3.5 3.5h9")}
      <text x="8" y="7.6" fontSize="4.5" textAnchor="middle" stroke="none" fill="currentColor">
        E
      </text>
    </>
  ),
  viewYZ: (
    <>
      {P("M2 14.5h12M3.5 14.5v-11M12.5 14.5v-11M3.5 9h9M3.5 3.5h9")}
      <text x="8" y="7.6" fontSize="4.5" textAnchor="middle" stroke="none" fill="currentColor">
        Y
      </text>
    </>
  ),
  viewDown: P("M3 5.5h10L8 12z"),
  viewUp: P("M3 10.5h10L8 4z"),
  fit: (
    <>
      {P("M1.5 5.5v-4h4M10.5 1.5h4v4M14.5 10.5v4h-4M5.5 14.5h-4v-4")}
      <rect x="5" y="5" width="6" height="6" />
    </>
  ),
  measure: (
    <>
      {P("M1.5 8h13M4 5.5l-2.5 2.5 2.5 2.5M12 5.5l2.5 2.5-2.5 2.5")}
    </>
  ),
  extrude: (
    <>
      <rect x="2" y="8" width="7" height="6" />
      {P("M5.5 7v-5M3.5 4l2-2 2 2M9 11h5")}
    </>
  ),
  displayOptions: (
    <>
      {P("M2 3.5h12M2 8h12M2 12.5h12")}
      <circle cx="5" cy="3.5" r="1.3" fill="currentColor" />
      <circle cx="11" cy="8" r="1.3" fill="currentColor" />
      <circle cx="7" cy="12.5" r="1.3" fill="currentColor" />
    </>
  ),
  hideSelection: (
    <>
      {P("M1.5 8s2.5-4.5 6.5-4.5 6.5 4.5 6.5 4.5-2.5 4.5-6.5 4.5S1.5 8 1.5 8z")}
      {P("M2.5 13.5l11-11")}
    </>
  ),
  showOnlySelection: (
    <>
      {P("M1.5 8s2.5-4.5 6.5-4.5 6.5 4.5 6.5 4.5-2.5 4.5-6.5 4.5S1.5 8 1.5 8z")}
      <circle cx="8" cy="8" r="2" fill="currentColor" />
    </>
  ),
  showAll: (
    <>
      {P("M1.5 8s2.5-4.5 6.5-4.5 6.5 4.5 6.5 4.5-2.5 4.5-6.5 4.5S1.5 8 1.5 8z")}
      <circle cx="8" cy="8" r="2" />
    </>
  ),
  run: P("M4.5 2.5l9 5.5-9 5.5z"),
  showModel: (
    <>
      {P("M2.5 14V5.5h11V14M2.5 5.5L8 2l5.5 3.5")}
    </>
  ),
  showDeformed: (
    <>
      {P("M2.5 14V5.5h11V14")}
      {P("M2.5 14C3 9 4 6 6 5h9")}
    </>
  ),
  showForces: (
    <>
      {P("M1.5 6h13")}
      {P("M1.5 6c3 6 10 6 13 0")}
    </>
  ),
  showShellForces: (
    <>
      <rect x="2" y="2" width="12" height="12" />
      <rect x="5" y="5" width="6" height="6" fill="currentColor" opacity="0.5" />
    </>
  ),
  showReactions: (
    <>
      {P("M8 1.5v8M5.5 4L8 1.5 10.5 4")}
      {P("M3 14.5h10M4.5 12l3.5-2.5 3.5 2.5")}
    </>
  ),
  tables: (
    <>
      <rect x="1.5" y="2.5" width="13" height="11" />
      {P("M1.5 6h13M1.5 9.5h13M6 2.5v11")}
    </>
  ),
};

/** The icon of a toolbar command (nothing when it has none). */
export function ToolIcon({ name }: { name: CommandName }) {
  const shape = SHAPES[name];
  if (!shape) return null;
  return (
    <svg className="tool-icon" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {shape}
    </svg>
  );
}

/** Every toolbar command has an icon (checked by a test). */
export const hasIcon = (name: CommandName) => name in SHAPES;
