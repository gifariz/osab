// Sub-forms for Define > Hinges: capacity-only definitions, fiber-wall definitions (even & listed),
// hinge rules, read-only generated entries (with copy as editable), and the per-object inspect dialog.

import { useEffect, useState } from "react";

import { runCommand } from "../../commands/registry";
import { messageText, t } from "../../i18n";
import { backend } from "../../ipc/backend";
import { useGeneratedHinges } from "../../ipc/hingeLibraryCache";
import { HINGE_DIRS, hingeForceQuantity } from "../../model/hingeLaws";
import {
  effectiveHingeKind,
  findHingeEntry,
  isCapacityEntry,
  isRuleSource,
  viewModelWithLibrary,
  type AppliedFiberWall,
  type GeneratedHinge,
  type MigratedWalls,
} from "../../model/hingeLibrary";
import {
  importPierCapacityList,
  modelPierIds,
  modelStoryIds,
  parseCapacityListText,
  type PierCapacityUnmatched,
} from "../../model/ops/acceptance";
import { EditError } from "../../model/ops/shared";
import type {
  CapacityOver,
  FiberWallLayout,
  HingeDirection,
  HingeProperty,
  HingeRule,
  Id,
} from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { useUnits } from "../../units/useUnits";
import { Dialog, NumberField, parseNumber, useWindowItem } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

export function CapacityDefForm({ prop, onSaved }: { prop?: HingeProperty; onSaved(id: Id | null): void }) {
  const U = useUnits();
  const initDir: HingeDirection = prop?.direction ?? "V2";
  const [id, setId] = useState(prop?.id ?? "");
  const [direction, setDirection] = useState<HingeDirection>(initDir);
  const [capacity, setCapacity] = useState(() =>
    typeof prop?.capacity === "number" ? U.show(prop.capacity, hingeForceQuantity(initDir)) : "",
  );
  const [over, setOver] = useState<CapacityOver>(prop?.over === "pier" ? "pier" : "wall");
  const [horizontal, setHorizontal] = useState(() =>
    prop?.horizontal !== undefined ? inputNumber(prop.horizontal) : "",
  );
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  const fq = hingeForceQuantity(direction);

  const save = () => {
    if (prop && !dirty) {
      setError("");
      return;
    }
    let horiz: number | undefined;
    if (horizontal.trim()) {
      const hv = parseNumber(horizontal);
      if (hv === null || !(hv >= 0 && hv < 1)) return setError(t("err.hingeHorizontalRange"));
      horiz = hv;
    }
    let cap: number | undefined;
    if (capacity.trim()) {
      const cv = U.read(capacity, fq);
      if (cv === null || !(cv > 0)) return setError(t("err.hingeCapacityPositive"));
      cap = cv;
    } else if (horiz === undefined) {
      return setError(t("err.hingeCapacityPositive"));
    }
    const next: HingeProperty = {
      ...(prop ? structuredClone(prop) : {}),
      id: id.trim(),
      type: "single",
      behaviour: "capacity",
      direction,
      ...(cap !== undefined ? { capacity: cap } : {}),
      ...(over === "pier" ? { over: "pier" } : {}),
      ...(horiz !== undefined ? { horizontal: horiz } : {}),
    };
    if (cap === undefined) delete next.capacity;
    if (over !== "pier") delete next.over;
    if (horiz === undefined) delete next.horizontal;

    if (runCommand("hingeProperty.set", { oldId: prop?.id ?? null, property: next })) {
      setError("");
      setDirty(false);
      onSaved(next.id);
    }
  };

  const remove = () => {
    if (prop && runCommand("hingeProperty.delete", { id: prop.id })) onSaved(null);
  };

  return (
    <>
      <NumberField label={t("dlg.name")} value={id} onChange={(v) => { setId(v); setDirty(true); }} width={140} />
      <label className="row">
        <span>{t("df.hpDirection")}</span>
        <select aria-label={t("df.hpDirection")} value={direction} onChange={(e) => { setDirection(e.target.value as HingeDirection); setDirty(true); }}>
          {HINGE_DIRS.map((d) => (
            <option key={d} value={d}>{d}</option>
          ))}
        </select>
      </label>
      <NumberField label={t("df.hlCapacity")} value={capacity} onChange={(v) => { setCapacity(v); setDirty(true); }} unit={U.label(fq)} width={110} />
      <label className="row">
        <span>{t("df.hlOver")}</span>
        <select aria-label={t("df.hlOver")} value={over} onChange={(e) => { setOver(e.target.value as CapacityOver); setDirty(true); }}>
          <option value="wall">{t("df.hlOverWall")}</option>
          <option value="pier">{t("df.hlOverPier")}</option>
        </select>
      </label>
      <NumberField label={t("df.hlHorizontal")} value={horizontal} onChange={(v) => { setHorizontal(v); setDirty(true); }} width={90} />
      <p className="hint note">{t("df.hlCapacityHint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>{prop ? t("dlg.apply") : t("dlg.add")}</button>
        {prop && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </>
  );
}

interface FiberRow {
  x: string;
  area: string;
  material: Id;
}

export function FiberWallDefForm({
  prop,
  refusal,
  migrated,
  onSaved,
}: {
  prop?: HingeProperty;
  refusal?: string;
  migrated?: MigratedWalls;
  onSaved(id: Id | null): void;
}) {
  const U = useUnits();
  const materials = useStore((s) => s.model.materials);
  const defaultConc = materials.find((m) => m.type === "concrete")?.id ?? materials[0]?.id ?? "";
  const defaultSteel = materials.find((m) => m.type === "steel")?.id ?? materials[0]?.id ?? "";

  const [id, setId] = useState(prop?.id ?? "");
  const [layout, setLayout] = useState<FiberWallLayout>(prop?.layout === "listed" ? "listed" : "even");
  const [thickness, setThickness] = useState(() => (prop?.thickness !== undefined ? U.show(prop.thickness, "distance") : U.show(0.2, "distance")));
  const [vertical, setVertical] = useState(() => (prop?.vertical !== undefined ? inputNumber(prop.vertical) : "0.005"));
  const [concStrips, setConcStrips] = useState(() => String(prop?.strips?.concrete ?? 7));
  const [steelStrips, setSteelStrips] = useState(() => String(prop?.strips?.steel ?? 6));
  const [concrete, setConcrete] = useState<Id>(prop?.concrete ?? defaultConc);
  const [steel, setSteel] = useState<Id>(prop?.steel ?? defaultSteel);
  const [barsOut, setBarsOut] = useState<boolean>(prop?.bars_out_of_concrete ?? true);
  const [width, setWidth] = useState(() => (prop?.width !== undefined ? U.show(prop.width, "distance") : U.show(3.0, "distance")));
  const [fibers, setFibers] = useState<FiberRow[]>(() =>
    prop?.fibers?.length
      ? prop.fibers.map((f) => ({ x: U.show(f.x, "distance"), area: U.show(f.area, "sectionArea"), material: f.material }))
      : [{ x: "0", area: U.show(0.1, "sectionArea"), material: defaultConc }],
  );
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  const save = () => {
    if (prop && !dirty) {
      setError("");
      return;
    }
    const base: HingeProperty = {
      ...(prop ? structuredClone(prop) : {}),
      id: id.trim(),
      type: "fiber-wall",
      layout,
    };
    if (layout === "listed") {
      const w = U.read(width, "distance");
      if (w === null || !(w > 0)) return setError(t("err.hingeWidthPositive"));
      const parsed: { x: number; area: number; material: Id }[] = [];
      for (const r of fibers) {
        const xv = U.read(r.x, "distance");
        const av = U.read(r.area, "sectionArea");
        if (xv === null || av === null || !(av > 0) || !r.material.trim()) return setError(t("err.hingeFiberInvalid"));
        parsed.push({ x: xv, area: av, material: r.material });
      }
      if (!parsed.length) return setError(t("err.hingeFibersEmpty"));
      base.width = w;
      base.fibers = parsed;
    } else {
      const th = U.read(thickness, "distance");
      if (th === null || !(th > 0)) return setError(t("err.hingeThicknessPositive"));
      const vr = parseNumber(vertical);
      if (vr === null || !(vr > 0 && vr < 1)) return setError(t("err.hingeVerticalRange"));
      const nc = Number(concStrips);
      const ns = Number(steelStrips);
      if (!(Number.isInteger(nc) && nc >= 2 && Number.isInteger(ns) && ns >= 1)) return setError(t("err.hingeStripsInvalid"));
      if (!concrete || !steel) return setError(t("err.hingeMaterialsRequired"));
      base.thickness = th;
      base.vertical = vr;
      base.strips = { concrete: nc, steel: ns };
      base.concrete = concrete;
      base.steel = steel;
      base.bars_out_of_concrete = barsOut;
    }

    if (runCommand("hingeProperty.set", { oldId: prop?.id ?? null, property: base, ...(migrated ? { migrated } : {}) })) {
      setError("");
      setDirty(false);
      onSaved(base.id);
    }
  };

  const remove = () => {
    if (prop && runCommand("hingeProperty.delete", { id: prop.id })) onSaved(null);
  };

  return (
    <>
      <NumberField label={t("dlg.name")} value={id} onChange={(v) => { setId(v); setDirty(true); }} width={140} />
      <label className="row">
        <span>{t("df.hlLayout")}</span>
        <select aria-label={t("df.hlLayout")} value={layout} onChange={(e) => { setLayout(e.target.value as FiberWallLayout); setDirty(true); }}>
          <option value="even">{t("df.hlLayoutEven")}</option>
          <option value="listed">{t("df.hlLayoutListed")}</option>
        </select>
      </label>

      {layout === "even" ? (
        <>
          <NumberField label={t("df.hlThickness")} value={thickness} onChange={(v) => { setThickness(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <NumberField label={t("df.hlVertical")} value={vertical} onChange={(v) => { setVertical(v); setDirty(true); }} width={90} />
          <NumberField label={t("df.hlConcStrips")} value={concStrips} onChange={(v) => { setConcStrips(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlSteelStrips")} value={steelStrips} onChange={(v) => { setSteelStrips(v); setDirty(true); }} width={70} />
          <label className="row">
            <span>{t("df.hlConcrete")}</span>
            <select aria-label={t("df.hlConcrete")} value={concrete} onChange={(e) => { setConcrete(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <label className="row">
            <span>{t("df.hlSteel")}</span>
            <select aria-label={t("df.hlSteel")} value={steel} onChange={(e) => { setSteel(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <label className="check">
            <input type="checkbox" checked={barsOut} onChange={(e) => { setBarsOut(e.target.checked); setDirty(true); }} /> {t("df.hlBarsOut")}
          </label>
        </>
      ) : (
        <>
          <NumberField label={t("df.hlWidth")} value={width} onChange={(v) => { setWidth(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <table className="nl-table" aria-label={t("df.hlFibers")}>
            <thead>
              <tr>
                <th>{t("df.hlFiberX")} ({U.label("distance")})</th>
                <th>{t("df.hlFiberArea")} ({U.label("sectionArea")})</th>
                <th>{t("df.hlFiberMat")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {fibers.map((f, i) => (
                <tr key={i}>
                  <td>
                    <input
                      aria-label={`${t("df.hlFiberX")} ${i + 1}`}
                      value={f.x}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, x: e.target.value } : r))); setDirty(true); }}
                      style={{ width: 70 }}
                    />
                  </td>
                  <td>
                    <input
                      aria-label={`${t("df.hlFiberArea")} ${i + 1}`}
                      value={f.area}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, area: e.target.value } : r))); setDirty(true); }}
                      style={{ width: 80 }}
                    />
                  </td>
                  <td>
                    <select
                      aria-label={`${t("df.hlFiberMat")} ${i + 1}`}
                      value={f.material}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, material: e.target.value } : r))); setDirty(true); }}
                    >
                      {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
                    </select>
                  </td>
                  <td>
                    <button
                      type="button"
                      disabled={fibers.length <= 1}
                      onClick={() => { setFibers(fibers.filter((_, j) => j !== i)); setDirty(true); }}
                    >
                      {t("dlg.delete")}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="nl-table-buttons">
            <button type="button" onClick={() => { setFibers([...fibers, { x: "0", area: U.show(0.05, "sectionArea"), material: defaultConc }]); setDirty(true); }}>
              {t("df.nlAddRow")}
            </button>
          </div>
        </>
      )}

      {refusal && <p className="error" data-testid="hinge-refusal">{refusal}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>{prop ? t("dlg.apply") : t("dlg.add")}</button>
        {prop && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </>
  );
}

type ActionsPreset = "P-M2-M3" | "P-M3" | "P-M2";

function actionsToPreset(actions: HingeDirection[] | undefined): ActionsPreset {
  if (!actions || !actions.length) return "P-M2-M3";
  const hasM2 = actions.includes("M2");
  const hasM3 = actions.includes("M3");
  if (hasM2 && !hasM3) return "P-M2";
  if (hasM3 && !hasM2) return "P-M3";
  return "P-M2-M3";
}

function presetToActions(preset: ActionsPreset): HingeDirection[] {
  if (preset === "P-M2") return ["P", "M2"];
  if (preset === "P-M3") return ["P", "M3"];
  return ["P", "M2", "M3"];
}

export function FiberFrameDefForm({
  prop,
  refusal,
  onSaved,
}: {
  prop?: HingeProperty;
  refusal?: string;
  onSaved(id: Id | null): void;
}) {
  const U = useUnits();
  const materials = useStore((s) => s.model.materials);
  const defaultConc = materials.find((m) => m.type === "concrete")?.id ?? materials[0]?.id ?? "";
  const defaultSteel = materials.find((m) => m.type === "steel")?.id ?? materials[0]?.id ?? "";

  const initRect = prop?.section?.rectangle;
  const initListed = prop?.section?.fibers;
  const [id, setId] = useState(prop?.id ?? "");
  const [actionsPreset, setActionsPreset] = useState<ActionsPreset>(() => actionsToPreset(prop?.actions));
  const [length, setLength] = useState(() => U.show(prop?.length ?? 0.5, "distance"));
  const [secMode, setSecMode] = useState<"rectangle" | "fibers">(() => (initListed?.length && !initRect ? "fibers" : "rectangle"));
  const [b, setB] = useState(() => U.show(initRect?.b ?? 0.5, "distance"));
  const [h, setH] = useState(() => U.show(initRect?.h ?? 0.5, "distance"));
  const [concrete, setConcrete] = useState<Id>(initRect?.concrete ?? defaultConc);
  const [steel, setSteel] = useState<Id>(initRect?.steel ?? defaultSteel);
  const [cover, setCover] = useState(() => U.show(initRect?.cover ?? 0.04, "distance"));
  const [barArea, setBarArea] = useState(() => U.show(initRect?.bars?.area ?? 0.0003142, "sectionArea"));
  const [n2, setN2] = useState(() => String(initRect?.bars?.count?.[0] ?? 4));
  const [n3, setN3] = useState(() => String(initRect?.bars?.count?.[1] ?? 4));
  const [ny, setNy] = useState(() => (initRect?.fibers ? String(initRect.fibers[0]) : ""));
  const [nz, setNz] = useState(() => (initRect?.fibers ? String(initRect.fibers[1]) : ""));
  const [barsOut, setBarsOut] = useState<boolean>(initRect?.bars_out_of_concrete ?? true);
  const [fibers, setFibers] = useState<{ y: string; z: string; area: string; material: Id }[]>(() =>
    initListed?.length
      ? initListed.map((f) => ({ y: U.show(f.y, "distance"), z: U.show(f.z, "distance"), area: U.show(f.area, "sectionArea"), material: f.material }))
      : [
          { y: U.show(-0.15, "distance"), z: "0", area: U.show(0.05, "sectionArea"), material: defaultConc },
          { y: U.show(0.15, "distance"), z: "0", area: U.show(0.05, "sectionArea"), material: defaultConc },
        ],
  );
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  const save = () => {
    if (prop && !dirty) {
      setError("");
      return;
    }
    const lenVal = U.read(length, "distance");
    if (lenVal === null || !(lenVal > 0)) return setError(t("err.hingeFfLength"));
    const next: HingeProperty = {
      ...(prop ? structuredClone(prop) : {}),
      id: id.trim(),
      type: "fiber-frame",
      actions: presetToActions(actionsPreset),
      length: lenVal,
    };
    if (secMode === "rectangle") {
      const bVal = U.read(b, "distance");
      const hVal = U.read(h, "distance");
      if (bVal === null || !(bVal > 0) || hVal === null || !(hVal > 0)) return setError(t("err.hingeFfRectDims"));
      if (!concrete || !steel) return setError(t("err.hingeMaterialsRequired"));
      const covVal = U.read(cover, "distance");
      if (covVal === null || covVal < 0 || 2 * covVal >= Math.min(bVal, hVal)) return setError(t("err.hingeFfCover"));
      const baVal = U.read(barArea, "sectionArea");
      const c2 = Number(n2);
      const c3 = Number(n3);
      if (baVal === null || !(baVal > 0) || !Number.isInteger(c2) || c2 < 2 || !Number.isInteger(c3) || c3 < 2) {
        return setError(t("err.hingeFfBars"));
      }
      let grid: [number, number] | undefined;
      if (ny.trim() || nz.trim()) {
        const gy = Number(ny);
        const gz = Number(nz);
        if (!Number.isInteger(gy) || gy < 1 || !Number.isInteger(gz) || gz < 1) return setError(t("err.hingeFfFibersGrid"));
        grid = [gy, gz];
      }
      next.section = {
        rectangle: {
          b: bVal,
          h: hVal,
          concrete,
          steel,
          cover: covVal,
          bars: { area: baVal, count: [c2, c3] },
          ...(grid ? { fibers: grid } : {}),
          bars_out_of_concrete: barsOut,
        },
      };
    } else {
      const parsed: { y: number; z: number; area: number; material: Id }[] = [];
      for (const f of fibers) {
        const yv = U.read(f.y, "distance");
        const zv = U.read(f.z, "distance");
        const av = U.read(f.area, "sectionArea");
        if (yv === null || zv === null || av === null || !(av > 0) || !f.material) return setError(t("err.hingeFiberInvalid"));
        parsed.push({ y: yv, z: zv, area: av, material: f.material });
      }
      if (!parsed.length) return setError(t("err.hingeFibersEmpty"));
      next.section = { fibers: parsed };
    }
    if (runCommand("hingeProperty.set", { oldId: prop?.id ?? null, property: next })) {
      setError("");
      setDirty(false);
      onSaved(next.id);
    }
  };

  const remove = () => {
    if (prop && runCommand("hingeProperty.delete", { id: prop.id })) onSaved(null);
  };

  return (
    <>
      <NumberField label={t("dlg.name")} value={id} onChange={(v) => { setId(v); setDirty(true); }} width={140} />
      <label className="row">
        <span>{t("df.hlFfActions")}</span>
        <select aria-label={t("df.hlFfActions")} value={actionsPreset} onChange={(e) => { setActionsPreset(e.target.value as ActionsPreset); setDirty(true); }}>
          <option value="P-M2-M3">P, M2, M3</option>
          <option value="P-M3">P, M3</option>
          <option value="P-M2">P, M2</option>
        </select>
      </label>
      <NumberField label={t("df.hlFfLength")} value={length} onChange={(v) => { setLength(v); setDirty(true); }} unit={U.label("distance")} width={100} />
      <label className="row">
        <span>{t("df.hlFfSection")}</span>
        <select aria-label={t("df.hlFfSection")} value={secMode} onChange={(e) => { setSecMode(e.target.value as "rectangle" | "fibers"); setDirty(true); }}>
          <option value="rectangle">{t("df.hlFfRect")}</option>
          <option value="fibers">{t("df.hlLayoutListed")}</option>
        </select>
      </label>
      {secMode === "rectangle" ? (
        <>
          <NumberField label={t("df.hlFfWidthB")} value={b} onChange={(v) => { setB(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <NumberField label={t("df.hlFfDepthH")} value={h} onChange={(v) => { setH(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <label className="row">
            <span>{t("df.hlConcrete")}</span>
            <select aria-label={t("df.hlConcrete")} value={concrete} onChange={(e) => { setConcrete(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <label className="row">
            <span>{t("df.hlSteel")}</span>
            <select aria-label={t("df.hlSteel")} value={steel} onChange={(e) => { setSteel(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <NumberField label={t("df.hlFfCover")} value={cover} onChange={(v) => { setCover(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <NumberField label={t("df.hlFfBarArea")} value={barArea} onChange={(v) => { setBarArea(v); setDirty(true); }} unit={U.label("sectionArea")} width={100} />
          <NumberField label={t("df.hlFfBarsAlong2")} value={n2} onChange={(v) => { setN2(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfBarsAlong3")} value={n3} onChange={(v) => { setN3(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfGrid2")} value={ny} onChange={(v) => { setNy(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfGrid3")} value={nz} onChange={(v) => { setNz(v); setDirty(true); }} width={70} />
          <p className="hint note">{t("df.hlFfGridHint")}</p>
          <label className="check">
            <input type="checkbox" checked={barsOut} onChange={(e) => { setBarsOut(e.target.checked); setDirty(true); }} /> {t("df.hlBarsOut")}
          </label>
        </>
      ) : (
        <>
          <div className="row"><span>{t("df.hlFibers")}</span></div>
          <table className="nl-table" aria-label={t("df.hlFibers")}>
            <thead>
              <tr>
                <th>{t("df.hlFiberY")} ({U.label("distance")})</th>
                <th>{t("df.hlFiberZ")} ({U.label("distance")})</th>
                <th>{t("df.hlFiberArea")} ({U.label("sectionArea")})</th>
                <th>{t("df.hlFiberMat")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {fibers.map((f, i) => (
                <tr key={i}>
                  <td>
                    <input
                      aria-label={`${t("df.hlFiberY")} ${i + 1}`}
                      value={f.y}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, y: e.target.value } : r))); setDirty(true); }}
                      style={{ width: 65 }}
                    />
                  </td>
                  <td>
                    <input
                      aria-label={`${t("df.hlFiberZ")} ${i + 1}`}
                      value={f.z}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, z: e.target.value } : r))); setDirty(true); }}
                      style={{ width: 65 }}
                    />
                  </td>
                  <td>
                    <input
                      aria-label={`${t("df.hlFiberArea")} ${i + 1}`}
                      value={f.area}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, area: e.target.value } : r))); setDirty(true); }}
                      style={{ width: 75 }}
                    />
                  </td>
                  <td>
                    <select
                      aria-label={`${t("df.hlFiberMat")} ${i + 1}`}
                      value={f.material}
                      onChange={(e) => { setFibers(fibers.map((r, j) => (j === i ? { ...r, material: e.target.value } : r))); setDirty(true); }}
                    >
                      {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
                    </select>
                  </td>
                  <td>
                    <button type="button" disabled={fibers.length <= 1} onClick={() => { setFibers(fibers.filter((_, j) => j !== i)); setDirty(true); }}>
                      {t("dlg.delete")}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="nl-table-buttons">
            <button type="button" onClick={() => { setFibers([...fibers, { y: "0", z: "0", area: U.show(0.05, "sectionArea"), material: defaultConc }]); setDirty(true); }}>
              {t("df.nlAddRow")}
            </button>
          </div>
        </>
      )}
      {refusal && <p className="error" data-testid="hinge-refusal">{refusal}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>{prop ? t("dlg.apply") : t("dlg.add")}</button>
        {prop && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </>
  );
}

export function HingeRuleForm({
  rule,
  refusal,
  migrated,
  onSaved,
}: {
  rule?: HingeRule;
  refusal?: string;
  migrated?: MigratedWalls;
  onSaved(id: Id | null): void;
}) {
  const U = useUnits();
  const materials = useStore((s) => s.model.materials);
  const defaultConc = materials.find((m) => m.type === "concrete")?.id ?? materials[0]?.id ?? "";
  const defaultSteel = materials.find((m) => m.type === "steel")?.id ?? materials[0]?.id ?? "";

  const [ruleKind, setRuleKind] = useState<"fiber-wall" | "fiber-frame">(rule?.type === "fiber-frame" ? "fiber-frame" : "fiber-wall");
  const [id, setId] = useState(rule?.id ?? "");
  const [thickMode, setThickMode] = useState<"section" | "typed">(() =>
    rule?.thickness !== undefined && !isRuleSource(rule.thickness) ? "typed" : "section",
  );
  const [thickness, setThickness] = useState(() =>
    rule?.thickness !== undefined && !isRuleSource(rule.thickness) ? U.show(rule.thickness, "distance") : U.show(0.2, "distance"),
  );
  const rr0 = rule?.section?.rectangle;
  const [concMode, setConcMode] = useState<"section" | "typed">(() => {
    const c = rule?.type === "fiber-frame" ? rr0?.concrete : rule?.concrete;
    return c !== undefined && !isRuleSource(c) ? "typed" : "section";
  });
  const [concrete, setConcrete] = useState<Id>(() => {
    const c = rule?.type === "fiber-frame" ? rr0?.concrete : rule?.concrete;
    return c !== undefined && !isRuleSource(c) ? c : defaultConc;
  });
  const [steel, setSteel] = useState<Id>(() => {
    const s = rule?.type === "fiber-frame" ? rr0?.steel : rule?.steel;
    return s !== undefined && !isRuleSource(s) ? s : defaultSteel;
  });
  const [vertical, setVertical] = useState(() =>
    rule?.vertical !== undefined && !isRuleSource(rule.vertical) ? inputNumber(rule.vertical) : "0.005",
  );
  const [concStrips, setConcStrips] = useState(() => String(rule?.strips?.concrete ?? 7));
  const [steelStrips, setSteelStrips] = useState(() => String(rule?.strips?.steel ?? 6));
  const [barsOut, setBarsOut] = useState<boolean>(
    rule?.type === "fiber-frame" ? (rr0?.bars_out_of_concrete ?? true) : (rule?.bars_out_of_concrete ?? true),
  );
  // Fiber-frame rule fields
  const [ffActions, setFfActions] = useState<ActionsPreset>(() => actionsToPreset(rule?.actions));
  const [ffLength, setFfLength] = useState(() => U.show(rule?.length ?? 0.5, "distance"));
  const [bMode, setBMode] = useState<"section" | "typed">(() => (rr0?.b !== undefined && !isRuleSource(rr0.b) ? "typed" : "section"));
  const [bVal, setBVal] = useState(() => (rr0?.b !== undefined && !isRuleSource(rr0.b) ? U.show(rr0.b, "distance") : U.show(0.5, "distance")));
  const [hMode, setHMode] = useState<"section" | "typed">(() => (rr0?.h !== undefined && !isRuleSource(rr0.h) ? "typed" : "section"));
  const [hVal, setHVal] = useState(() => (rr0?.h !== undefined && !isRuleSource(rr0.h) ? U.show(rr0.h, "distance") : U.show(0.5, "distance")));
  const [ffCover, setFfCover] = useState(() => U.show(rr0?.cover ?? 0.04, "distance"));
  const [ffBarArea, setFfBarArea] = useState(() => U.show(rr0?.bars?.area ?? 0.0003142, "sectionArea"));
  const [ffN2, setFfN2] = useState(() => String(rr0?.bars?.count?.[0] ?? 4));
  const [ffN3, setFfN3] = useState(() => String(rr0?.bars?.count?.[1] ?? 4));
  const [ffNy, setFfNy] = useState(() => (rr0?.fibers ? String(rr0.fibers[0]) : ""));
  const [ffNz, setFfNz] = useState(() => (rr0?.fibers ? String(rr0.fibers[1]) : ""));
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  const save = () => {
    if (rule && !dirty) {
      setError("");
      return;
    }
    if (ruleKind === "fiber-frame") {
      const len = U.read(ffLength, "distance");
      if (len === null || !(len > 0)) return setError(t("err.hingeFfLength"));
      let bOut: { from: string } | number = { from: "section" };
      if (bMode === "typed") {
        const bv = U.read(bVal, "distance");
        if (bv === null || !(bv > 0)) return setError(t("err.hingeFfRectDims"));
        bOut = bv;
      }
      let hOut: { from: string } | number = { from: "section" };
      if (hMode === "typed") {
        const hv = U.read(hVal, "distance");
        if (hv === null || !(hv > 0)) return setError(t("err.hingeFfRectDims"));
        hOut = hv;
      }
      if (!steel) return setError(t("err.hingeMaterialsRequired"));
      if (concMode === "typed" && !concrete) return setError(t("err.hingeMaterialsRequired"));
      const cov = U.read(ffCover, "distance");
      if (cov === null || cov < 0) return setError(t("err.hingeFfCover"));
      const ba = U.read(ffBarArea, "sectionArea");
      const c2 = Number(ffN2);
      const c3 = Number(ffN3);
      if (ba === null || !(ba > 0) || !Number.isInteger(c2) || c2 < 2 || !Number.isInteger(c3) || c3 < 2) {
        return setError(t("err.hingeFfBars"));
      }
      let grid: [number, number] | undefined;
      if (ffNy.trim() || ffNz.trim()) {
        const gy = Number(ffNy);
        const gz = Number(ffNz);
        if (!Number.isInteger(gy) || gy < 1 || !Number.isInteger(gz) || gz < 1) return setError(t("err.hingeFfFibersGrid"));
        grid = [gy, gz];
      }
      const next: HingeRule = {
        ...(rule ? structuredClone(rule) : {}),
        id: id.trim(),
        type: "fiber-frame",
        actions: presetToActions(ffActions),
        length: len,
        section: {
          rectangle: {
            b: bOut,
            h: hOut,
            concrete: concMode === "typed" ? concrete : { from: "section" },
            steel,
            cover: cov,
            bars: { area: ba, count: [c2, c3] },
            ...(grid ? { fibers: grid } : {}),
            bars_out_of_concrete: barsOut,
          },
        },
      };
      if (runCommand("hingeRule.set", { oldId: rule?.id ?? null, rule: next, ...(migrated ? { migrated } : {}) })) {
        setError("");
        setDirty(false);
        onSaved(next.id);
      }
      return;
    }

    let thickVal: HingeRule["thickness"] = { from: "section" };
    if (thickMode === "typed") {
      const th = U.read(thickness, "distance");
      if (th === null || !(th > 0)) return setError(t("err.hingeThicknessPositive"));
      thickVal = th;
    }
    const vr = parseNumber(vertical);
    if (vr === null || !(vr > 0 && vr < 1)) return setError(t("err.hingeVerticalRange"));
    const nc = Number(concStrips);
    const ns = Number(steelStrips);
    if (!(Number.isInteger(nc) && nc >= 2 && Number.isInteger(ns) && ns >= 1)) return setError(t("err.hingeStripsInvalid"));
    if (!steel) return setError(t("err.hingeMaterialsRequired"));
    if (concMode === "typed" && !concrete) return setError(t("err.hingeMaterialsRequired"));

    const next: HingeRule = {
      ...(rule ? structuredClone(rule) : {}),
      id: id.trim(),
      type: "fiber-wall",
      layout: "even",
      thickness: thickVal,
      vertical: vr,
      strips: { concrete: nc, steel: ns },
      concrete: concMode === "typed" ? concrete : { from: "section" },
      steel,
      bars_out_of_concrete: barsOut,
    };

    if (runCommand("hingeRule.set", { oldId: rule?.id ?? null, rule: next, ...(migrated ? { migrated } : {}) })) {
      setError("");
      setDirty(false);
      onSaved(next.id);
    }
  };

  const remove = () => {
    if (rule && runCommand("hingeRule.delete", { id: rule.id, ...(migrated ? { migrated } : {}) })) onSaved(null);
  };

  return (
    <div className="define-form">
      <h4>{rule ? t("df.hlRuleOne", { id: rule.id }) : t("df.hlRuleNew")}</h4>
      <NumberField label={t("dlg.name")} value={id} onChange={(v) => { setId(v); setDirty(true); }} width={140} />
      <label className="row">
        <span>{t("df.hlKind")}</span>
        <select aria-label={t("df.hlKind")} value={ruleKind} onChange={(e) => { setRuleKind(e.target.value as "fiber-wall" | "fiber-frame"); setDirty(true); }}>
          <option value="fiber-wall">{t("df.hlKindFiberWall")} ({t("df.hlLayoutEven")})</option>
          <option value="fiber-frame">{t("df.hlKindFiberFrame")}</option>
        </select>
      </label>

      {ruleKind === "fiber-frame" ? (
        <>
          <label className="row">
            <span>{t("df.hlFfActions")}</span>
            <select aria-label={t("df.hlFfActions")} value={ffActions} onChange={(e) => { setFfActions(e.target.value as ActionsPreset); setDirty(true); }}>
              <option value="P-M2-M3">P, M2, M3</option>
              <option value="P-M3">P, M3</option>
              <option value="P-M2">P, M2</option>
            </select>
          </label>
          <NumberField label={t("df.hlFfLength")} value={ffLength} onChange={(v) => { setFfLength(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <label className="row">
            <span>{t("df.hlFfWidthB")}</span>
            <select aria-label={`${t("df.hlFfWidthB")} ${t("df.hlSource")}`} value={bMode} onChange={(e) => { setBMode(e.target.value as "section" | "typed"); setDirty(true); }}>
              <option value="section">{t("df.hlFromSection")}</option>
              <option value="typed">{t("df.hlTyped")}</option>
            </select>
          </label>
          {bMode === "typed" && <NumberField label={t("df.hlFfWidthB")} value={bVal} onChange={(v) => { setBVal(v); setDirty(true); }} unit={U.label("distance")} width={100} />}
          <label className="row">
            <span>{t("df.hlFfDepthH")}</span>
            <select aria-label={`${t("df.hlFfDepthH")} ${t("df.hlSource")}`} value={hMode} onChange={(e) => { setHMode(e.target.value as "section" | "typed"); setDirty(true); }}>
              <option value="section">{t("df.hlFromSection")}</option>
              <option value="typed">{t("df.hlTyped")}</option>
            </select>
          </label>
          {hMode === "typed" && <NumberField label={t("df.hlFfDepthH")} value={hVal} onChange={(v) => { setHVal(v); setDirty(true); }} unit={U.label("distance")} width={100} />}
          <label className="row">
            <span>{t("df.hlConcrete")}</span>
            <select aria-label={`${t("df.hlConcrete")} ${t("df.hlSource")}`} value={concMode} onChange={(e) => { setConcMode(e.target.value as "section" | "typed"); setDirty(true); }}>
              <option value="section">{t("df.hlFromSection")}</option>
              <option value="typed">{t("df.hlTyped")}</option>
            </select>
          </label>
          {concMode === "typed" && (
            <label className="row">
              <span>{t("df.hlConcrete")}</span>
              <select aria-label={t("df.hlConcrete")} value={concrete} onChange={(e) => { setConcrete(e.target.value); setDirty(true); }}>
                {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
              </select>
            </label>
          )}
          <label className="row">
            <span>{t("df.hlSteel")}</span>
            <select aria-label={t("df.hlSteel")} value={steel} onChange={(e) => { setSteel(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <NumberField label={t("df.hlFfCover")} value={ffCover} onChange={(v) => { setFfCover(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          <NumberField label={t("df.hlFfBarArea")} value={ffBarArea} onChange={(v) => { setFfBarArea(v); setDirty(true); }} unit={U.label("sectionArea")} width={100} />
          <NumberField label={t("df.hlFfBarsAlong2")} value={ffN2} onChange={(v) => { setFfN2(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfBarsAlong3")} value={ffN3} onChange={(v) => { setFfN3(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfGrid2")} value={ffNy} onChange={(v) => { setFfNy(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlFfGrid3")} value={ffNz} onChange={(v) => { setFfNz(v); setDirty(true); }} width={70} />
          <p className="hint note">{t("df.hlFfGridHint")}</p>
          <label className="check">
            <input type="checkbox" checked={barsOut} onChange={(e) => { setBarsOut(e.target.checked); setDirty(true); }} /> {t("df.hlBarsOut")}
          </label>
        </>
      ) : (
        <>
          <label className="row">
            <span>{t("df.hlThickness")}</span>
            <select aria-label={`${t("df.hlThickness")} ${t("df.hlSource")}`} value={thickMode} onChange={(e) => { setThickMode(e.target.value as "section" | "typed"); setDirty(true); }}>
              <option value="section">{t("df.hlFromSection")}</option>
              <option value="typed">{t("df.hlTyped")}</option>
            </select>
          </label>
          {thickMode === "typed" && (
            <NumberField label={t("df.hlThickness")} value={thickness} onChange={(v) => { setThickness(v); setDirty(true); }} unit={U.label("distance")} width={100} />
          )}

          <label className="row">
            <span>{t("df.hlConcrete")}</span>
            <select aria-label={`${t("df.hlConcrete")} ${t("df.hlSource")}`} value={concMode} onChange={(e) => { setConcMode(e.target.value as "section" | "typed"); setDirty(true); }}>
              <option value="section">{t("df.hlFromSection")}</option>
              <option value="typed">{t("df.hlTyped")}</option>
            </select>
          </label>
          {concMode === "typed" && (
            <label className="row">
              <span>{t("df.hlConcrete")}</span>
              <select aria-label={t("df.hlConcrete")} value={concrete} onChange={(e) => { setConcrete(e.target.value); setDirty(true); }}>
                {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
              </select>
            </label>
          )}

          <label className="row">
            <span>{t("df.hlSteel")}</span>
            <select aria-label={t("df.hlSteel")} value={steel} onChange={(e) => { setSteel(e.target.value); setDirty(true); }}>
              {materials.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
            </select>
          </label>
          <NumberField label={t("df.hlVertical")} value={vertical} onChange={(v) => { setVertical(v); setDirty(true); }} width={90} />
          <NumberField label={t("df.hlConcStrips")} value={concStrips} onChange={(v) => { setConcStrips(v); setDirty(true); }} width={70} />
          <NumberField label={t("df.hlSteelStrips")} value={steelStrips} onChange={(v) => { setSteelStrips(v); setDirty(true); }} width={70} />
          <label className="check">
            <input type="checkbox" checked={barsOut} onChange={(e) => { setBarsOut(e.target.checked); setDirty(true); }} /> {t("df.hlBarsOut")}
          </label>
        </>
      )}

      {refusal && <p className="error" data-testid="hinge-refusal">{refusal}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>{rule ? t("dlg.apply") : t("dlg.add")}</button>
        {rule && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </div>
  );
}

export function GeneratedHingeView({
  gen,
  migrated,
  onSelectObjects,
  onCopied,
}: {
  gen: GeneratedHinge;
  migrated?: MigratedWalls;
  onSelectObjects(): void;
  onCopied(newId: Id): void;
}) {
  const U = useUnits();
  const [newId, setNewId] = useState(() => `${gen.rule}-copy`);
  const [picked, setPicked] = useState<Set<Id>>(() => new Set(gen.objects));
  const [error, setError] = useState("");
  const def = gen.definition;

  const toggle = (oid: Id) => {
    const next = new Set(picked);
    if (next.has(oid)) next.delete(oid);
    else next.add(oid);
    setPicked(next);
  };

  const copyEditable = () => {
    const trimmed = newId.trim();
    if (!trimmed) return setError(t("err.nameEmpty", { what: t("err.what.hingeProperty") }));
    if (runCommand("hingeGenerated.copy", { generated: gen, newId: trimmed, targetAreas: [...picked], ...(migrated ? { migrated } : {}) })) {
      setError("");
      onCopied(trimmed);
    }
  };

  return (
    <div className="define-form" data-testid="generated-hinge-view">
      <h4>{t("df.hlGenOne", { name: gen.name })}</h4>
      <p className="hint note">{t("df.hlGenFromRule", { rule: gen.rule })}</p>
      <p>{t("df.hlUsedBy", { n: gen.objects.length })}</p>

      <table className="nl-table">
        <tbody>
          <tr>
            <td>{t("df.hlKind")}</td>
            <td>
              {gen.kind === "fiber-frame"
                ? t("df.hlKindFiberFrame")
                : `${t("df.hlKindFiberWall")} (${t("df.hlLayoutEven")})`}
            </td>
          </tr>
          {def.length !== undefined && (
            <tr><td>{t("df.hlFfLength")}</td><td>{U.fmt(def.length, "distance")} {U.label("distance")}</td></tr>
          )}
          {def.actions && def.actions.length > 0 && (
            <tr><td>{t("df.hlFfActions")}</td><td>{def.actions.join(", ")}</td></tr>
          )}
          {def.section?.rectangle && (
            <>
              <tr><td>{t("df.hlFfWidthB")} × {t("df.hlFfDepthH")}</td><td>{U.fmt(def.section.rectangle.b, "distance")} × {U.fmt(def.section.rectangle.h, "distance")} {U.label("distance")}</td></tr>
              <tr><td>{t("df.hlConcrete")}</td><td>{def.section.rectangle.concrete}</td></tr>
              <tr><td>{t("df.hlSteel")}</td><td>{def.section.rectangle.steel}</td></tr>
              <tr><td>{t("df.hlFfCover")}</td><td>{U.fmt(def.section.rectangle.cover, "distance")} {U.label("distance")}</td></tr>
            </>
          )}
          {def.thickness !== undefined && (
            <tr><td>{t("df.hlThickness")}</td><td>{U.fmt(def.thickness, "distance")} {U.label("distance")}</td></tr>
          )}
          {def.vertical !== undefined && <tr><td>{t("df.hlVertical")}</td><td>{inputNumber(def.vertical)}</td></tr>}
          {def.concrete && <tr><td>{t("df.hlConcrete")}</td><td>{def.concrete}</td></tr>}
          {def.steel && <tr><td>{t("df.hlSteel")}</td><td>{def.steel}</td></tr>}
          {def.strips && (
            <tr><td>{t("df.hlConcStrips")} / {t("df.hlSteelStrips")}</td><td>{def.strips.concrete ?? 7} / {def.strips.steel ?? 6}</td></tr>
          )}
        </tbody>
      </table>

      {gen.sources.length > 0 && (
        <>
          <div className="row"><span>{t("df.hlSources")}</span></div>
          <ul>
            {gen.sources.map((s) => (
              <li key={s.field}>{s.field}: {s.value} — {s.from}</li>
            ))}
          </ul>
        </>
      )}

      <div className="buttons">
        <button type="button" onClick={onSelectObjects}>{t("df.hlSelectObjects", { n: gen.objects.length })}</button>
      </div>

      <div className="row"><span>{t("df.hlCopyTitle")}</span></div>
      <NumberField label={t("df.hlCopyNewId")} value={newId} onChange={setNewId} width={150} />
      <p className="hint note">{t("df.hlCopyObjects")}</p>
      <div className="unused-list">
        {gen.objects.map((oid) => (
          <label key={oid} className="check">
            <input type="checkbox" checked={picked.has(oid)} onChange={() => toggle(oid)} /> {oid}
          </label>
        ))}
      </div>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button type="button" className="primary" onClick={copyEditable}>{t("df.hlCopyBtn")}</button>
      </div>
    </div>
  );
}

/** Read-only hinge details dialog opened from an object's Properties panel. */
export function HingeInspectDialog() {
  const model = useStore((s) => s.model);
  const hingeLib = useGeneratedHinges(model);
  const viewModel = viewModelWithLibrary(model, hingeLib);
  const U = useUnits();
  const item = useWindowItem() ?? "";
  // Format: "area:<areaId>:<propertyId>" or "frame:<frameId>:<propertyId>"
  const parts = item.split(":");
  const objKind = parts[0];
  const objId = parts[1] ?? "";
  const propId = parts.slice(2).join(":");

  const entry = findHingeEntry(viewModel, propId);
  const isFiberWallArea = objKind === "area" && !!entry && entry.item.type === "fiber-wall" && !isCapacityEntry(entry.item);
  const [applied, setApplied] = useState<AppliedFiberWall | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [loading, setLoading] = useState(isFiberWallArea);

  useEffect(() => {
    if (!isFiberWallArea) {
      setApplied(null);
      setRefusal(null);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setApplied(null);
    setRefusal(null);
    backend
      .appliedWallHinge(model, objId, propId)
      .then((res) => {
        if (!cancelled) {
          setApplied(res);
          setLoading(false);
        }
      })
      .catch((e: unknown) => {
        if (!cancelled) {
          setRefusal(e instanceof Error ? e.message : String(e));
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [model, objId, propId, isFiberWallArea]);

  const titleName = applied?.generated_name ?? propId;

  return (
    <Dialog title={t("df.hlInspectTitle", { name: titleName })} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-form" data-testid="hinge-inspect-dialog">
        {entry && (
          <table className="nl-table">
            <tbody>
              <tr><td>{t("dlg.name")}</td><td>{entry.item.id}</td></tr>
              <tr><td>{t("df.hlKind")}</td><td>{entry.source === "rule" ? `${entry.item.type} (${t("df.hlRulesGroup")})` : effectiveHingeKind(entry.item)}</td></tr>
              <tr><td>{t("df.hlBehaviour")}</td><td>{isCapacityEntry(entry.item) ? t("df.hlBehCapacity") : t("df.hlBehBackbone")}</td></tr>
              {entry.item.direction && <tr><td>{t("df.hpDirection")}</td><td>{entry.item.direction}</td></tr>}
              {typeof entry.item.capacity === "number" && (
                <tr>
                  <td>{t("df.hlCapacity")}</td>
                  <td>{U.fmt(entry.item.capacity, hingeForceQuantity(entry.item.direction ?? "V2"))} {U.label(hingeForceQuantity(entry.item.direction ?? "V2"))}</td>
                </tr>
              )}
            </tbody>
          </table>
        )}

        {loading && <p className="hint note">{t("df.hlLoading")}</p>}
        {refusal && <p className="error" data-testid="hinge-refusal">{refusal}</p>}

        {applied && applied.sources.length > 0 && (
          <>
            <div className="row"><span>{t("df.hlSources")}</span></div>
            <ul data-testid="hinge-inspect-sources">
              {applied.sources.map((s) => (
                <li key={s.field}>{s.field}: {s.value} — {s.from}</li>
              ))}
            </ul>
          </>
        )}

        {applied && (
          <>
            <h4>{t("df.hlAsApplied", { area: applied.area })}</h4>
            <p className="hint note">
              {t("df.hlAppliedSummary", {
                width: `${U.fmt(applied.width, "distance")} ${U.label("distance")}`,
                thickness: `${U.fmt(applied.thickness, "distance")} ${U.label("distance")}`,
                n: applied.fibers.length,
              })}
            </p>
            <table className="data" aria-label={t("df.hlAsApplied", { area: applied.area })} data-testid="hinge-applied-fibers">
              <thead>
                <tr>
                  <th>#</th>
                  <th>{t("df.hlFiberX")} ({U.label("distance")})</th>
                  <th>{t("df.hlFiberArea")} ({U.label("sectionArea")})</th>
                  <th>{t("df.hlFiberMat")}</th>
                  <th>{t("df.hpType")}</th>
                </tr>
              </thead>
              <tbody>
                {applied.fibers.map((f, i) => (
                  <tr key={i}>
                    <td>{i + 1}</td>
                    <td>{U.fmt(f.x, "distance")}</td>
                    <td>{U.fmt(f.area, "sectionArea")}</td>
                    <td>{f.material}</td>
                    <td>{f.steel ? t("df.hlSteelKind") : t("df.hlConcKind")}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </>
        )}
      </div>
    </Dialog>
  );
}

/** Import a (pier, story, capacity) list into capacity-only V2 over-pier entries and assign them to walls. */
export function CapacityListImportForm({
  migrated,
}: {
  migrated?: MigratedWalls;
}) {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const [text, setText] = useState("");
  const [summary, setSummary] = useState<{
    matchedRows: number;
    createdProperties: Id[];
    assignedAreas: number;
    unmatched: PierCapacityUnmatched[];
  } | null>(null);
  const [error, setError] = useState("");

  const onFile = (file: File | undefined) => {
    if (!file) return;
    setError("");
    file.text().then(
      (content) => {
        setText(content);
        setSummary(null);
      },
      () => setError(t("df.hlImportReadError")),
    );
  };

  const doImport = () => {
    setError("");
    const known = {
      piers: new Set(modelPierIds(model)),
      stories: new Set(modelStoryIds(model)),
    };
    const parsed = parseCapacityListText(text, known);
    if (parsed.length === 0) {
      setSummary(null);
      setError(t("df.hlImportEmpty"));
      return;
    }
    const converted = parsed.map((r) => ({
      ...r,
      capacity: r.capacity !== null ? U.read(r.capacityText, "force") : null,
    }));
    let preview;
    try {
      preview = importPierCapacityList(model, converted, migrated);
    } catch (e) {
      setSummary(null);
      setError(e instanceof EditError ? messageText({ key: e.key, params: e.params }) : String(e));
      return;
    }
    if (preview.matchedRows > 0) {
      const ok = runCommand("hinge.importCapacityList", {
        rows: converted,
        ...(migrated ? { migrated } : {}),
      });
      if (!ok) {
        setSummary(null);
        return;
      }
    }
    setSummary({
      matchedRows: preview.matchedRows,
      createdProperties: preview.createdProperties,
      assignedAreas: preview.assignedAreas,
      unmatched: preview.unmatched,
    });
  };

  const reasonLabel = (r: PierCapacityUnmatched["reason"]): string => {
    if (r === "pier") return t("df.hlImportReasonPier");
    if (r === "story") return t("df.hlImportReasonStory");
    if (r === "no_walls") return t("df.hlImportReasonNoWalls");
    if (r === "duplicate") return t("df.hlImportReasonDup");
    if (r === "columns") return t("df.hlImportReasonColumns");
    return t("df.hlImportReasonCap");
  };

  return (
    <div className="define-form" data-testid="capacity-import-form">
      <h4>{t("df.hlImportTitle")}</h4>
      <p className="hint note">{t("df.hlImportHint", { unit: U.label("force") })}</p>
      <div className="row">
        <label className="row" style={{ gap: 6 }}>
          <span>{t("df.hlImportFile")}</span>
          <input
            type="file"
            aria-label={t("df.hlImportFile")}
            accept=".csv,.tsv,.txt"
            onChange={(e) => onFile(e.target.files?.[0])}
          />
        </label>
      </div>
      <textarea
        aria-label={t("df.hlImportText")}
        data-testid="capacity-import-text"
        rows={6}
        placeholder={t("df.hlImportPlaceholder")}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setError("");
        }}
      />
      <div className="row">
        <button type="button" className="primary" onClick={doImport}>
          {t("df.hlImportApply")}
        </button>
      </div>
      {error && (
        <p className="err" role="alert">
          {error}
        </p>
      )}
      {summary && (
        <div data-testid="capacity-import-summary" style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <p className="hint note">
            {t("df.hlImportDone", {
              rows: summary.matchedRows,
              entries: summary.createdProperties.length,
              walls: summary.assignedAreas,
            })}
          </p>
          {summary.unmatched.length > 0 && (
            <>
              <p className="err" role="status">
                {t("df.hlImportUnmatchedTitle", { n: summary.unmatched.length })}
              </p>
              <table className="grid-table" data-testid="capacity-import-unmatched" style={{ width: "100%" }}>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>{t("acc.force.pier")}</th>
                    <th>{t("acc.force.story")}</th>
                    <th>{t("acc.force.capacity")}</th>
                    <th>{t("col.note")}</th>
                  </tr>
                </thead>
                <tbody>
                  {summary.unmatched.map((u, idx) => (
                    <tr key={`${u.line}-${idx}`}>
                      <td>{u.line}</td>
                      <td>{u.pier || "—"}</td>
                      <td>{u.story || "—"}</td>
                      <td>{u.capacityText || "—"}</td>
                      <td>{reasonLabel(u.reason)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </div>
      )}
    </div>
  );
}
