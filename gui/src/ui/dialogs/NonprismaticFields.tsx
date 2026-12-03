// Define > Frame Sections, shape Nonprismatic: the segments, each from a start to an end section (other,
// ordinary sections), with an absolute length or a share of the rest, and how EI33 and EI22 vary.

import { t, type Key } from "../../i18n";
import type { Id, Model, Nonprismatic, Section } from "../../model/types";
import { inputNumber } from "../../units/numbers";
import type { UnitFormat } from "../../units/display";
import { parseNumber } from "../Dialog";

type Segment = Nonprismatic["segments"][number];
type Variation = NonNullable<Segment["ei33"]>;

/** A segment as typed: its length text in display units (absolute) or a plain share (variable). */
export interface SegmentRow {
  start: Id;
  end: Id;
  kind: "abs" | "var";
  value: string;
  ei33: Variation;
  ei22: Variation;
}

const VARIATIONS: [Variation, Key][] = [
  ["linear", "df.npLinear"],
  ["parabolic", "df.npParabolic"],
  ["cubic", "df.npCubic"],
];

/** The sections a segment of section `self` may start or end at: ordinary ones without I23, not itself. */
export const segmentSections = (m: Model, self: Id | undefined) => m.sections.filter((s) => !s.nonprismatic && !s.I23 && s.id !== self).map((s) => s.id);

/** The rows a section's segments give (one variable segment from the first eligible section, when it has none). */
export function segmentRows(section: Section | undefined, eligible: Id[], U: UnitFormat): SegmentRow[] {
  const segs = section?.nonprismatic?.segments;
  if (!segs?.length) return [newRow(eligible)];
  return segs.map((g) => ({
    start: g.start,
    end: g.end,
    kind: g.length !== undefined ? "abs" : "var",
    value: g.length !== undefined ? U.show(g.length, "distance") : inputNumber(g.var_length ?? 1),
    ei33: g.ei33 ?? "linear",
    ei22: g.ei22 ?? "linear",
  }));
}

const newRow = (eligible: Id[]): SegmentRow => ({ start: eligible[0] ?? "", end: eligible[0] ?? "", kind: "var", value: "1", ei33: "linear", ei22: "linear" });

/** The segments as the model file has them, or null when a length is not a number. */
export function readSegments(rows: SegmentRow[], U: UnitFormat): Segment[] | null {
  const out: Segment[] = [];
  for (const r of rows) {
    const v = r.kind === "abs" ? U.read(r.value, "distance", false) : parseNumber(r.value);
    if (v === null) return null;
    out.push({ start: r.start, end: r.end, ...(r.kind === "abs" ? { length: v } : { var_length: v }), ei33: r.ei33, ei22: r.ei22 });
  }
  return out;
}

export function NonprismaticFields(props: { rows: SegmentRow[]; onChange(rows: SegmentRow[]): void; eligible: Id[]; U: UnitFormat }) {
  const { rows, onChange, eligible, U } = props;
  if (!eligible.length) return <p className="error">{t("df.npNoSections")}</p>;
  const set = (i: number, patch: Partial<SegmentRow>) => onChange(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  // A section the row names that is not offered (a file's) stays listed, so the row shows what it has.
  const choices = (current: Id) => (current && !eligible.includes(current) ? [current, ...eligible] : eligible);
  const sectionSelect = (label: string, value: Id, onPick: (v: Id) => void) => (
    <select aria-label={label} value={value} onChange={(e) => onPick(e.target.value)}>
      {choices(value).map((id) => (
        <option key={id} value={id}>
          {id}
        </option>
      ))}
    </select>
  );
  const variationSelect = (label: string, value: Variation, onPick: (v: Variation) => void) => (
    <select aria-label={label} value={value} onChange={(e) => onPick(e.target.value as Variation)}>
      {VARIATIONS.map(([k, name]) => (
        <option key={k} value={k}>
          {t(name)}
        </option>
      ))}
    </select>
  );
  return (
    <>
      <p className="hint note">{t("df.npSegments")}</p>
      <table className="data combo-rows" data-testid="np-segments">
        <thead>
          <tr>
            <th>{t("df.npColStart")}</th>
            <th>{t("df.npColEnd")}</th>
            <th>{t("df.npColLengthType")}</th>
            <th>{t("df.npColLength")}</th>
            <th>{t("df.npColEi33")}</th>
            <th>{t("df.npColEi22")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => {
            const n = i + 1;
            return (
              <tr key={i}>
                <td>{sectionSelect(t("df.npStart", { n }), r.start, (v) => set(i, { start: v }))}</td>
                <td>{sectionSelect(t("df.npEnd", { n }), r.end, (v) => set(i, { end: v }))}</td>
                <td>
                  <select
                    aria-label={t("df.npLengthType", { n })}
                    value={r.kind}
                    onChange={(e) => set(i, { kind: e.target.value as SegmentRow["kind"], value: e.target.value === "var" ? "1" : "" })}
                  >
                    <option value="abs">{t("df.npAbsolute")}</option>
                    <option value="var">{t("df.npVariable")}</option>
                  </select>
                </td>
                <td>
                  <input aria-label={t("df.npLength", { n })} value={r.value} onChange={(e) => set(i, { value: e.target.value })} style={{ width: 70 }} />
                  {r.kind === "abs" && <span className="field-unit">{U.label("distance")}</span>}
                </td>
                <td>{variationSelect(t("df.npEi33", { n }), r.ei33, (v) => set(i, { ei33: v }))}</td>
                <td>{variationSelect(t("df.npEi22", { n }), r.ei22, (v) => set(i, { ei22: v }))}</td>
                <td>
                  <button aria-label={t("df.npRemove", { n })} disabled={rows.length < 2} onClick={() => onChange(rows.filter((_, k) => k !== i))}>
                    ✕
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="buttons">
        <button onClick={() => onChange([...rows, newRow(eligible)])}>{t("df.npAdd")}</button>
      </div>
      <p className="hint">{t("df.npHint")}</p>
    </>
  );
}
