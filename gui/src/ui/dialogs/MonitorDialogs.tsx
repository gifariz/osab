// Define > Monitors (a4 adds joint velocity/acceleration, plastic link measures,
// wall fiber strains, and frame hinge measures): the model's monitors, each a name and one measure. Saved through
// the named commands `monitor.set` and `monitor.delete`.

import { useState } from "react";

import { runCommand } from "../../commands/registry";
import { t, type Key } from "../../i18n";
import {
  ALL_LINK_MEASURES,
  BASE_COMPONENTS,
  FIBER_MEASURES,
  JOINT_MEASURES,
  LINK_MEASURES,
  MONITOR_DOFS,
  MONITOR_KINDS,
  availableMonitorKinds,
  framesWithHinges,
  hasDirectHistory,
  hingeMeasuresFor,
  linkPlasticMeasures,
  monitorKind,
  monitorProblem,
  reinforcedWalls,
  unknownMonitorFields,
  type MonitorKind,
} from "../../model/monitors";
import { storyLevels } from "../../model/stories";
import type { BaseComponent, FiberMeasure, JointMeasure, LinkMeasure, Model, Monitor, MonitorDof, PlasticMeasure } from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";
import { runInForm } from "./runInForm";

type JointMeasureChoice = "displacement" | JointMeasure;
type LinkOrPlasticMeasure = LinkMeasure | PlasticMeasure;

/** A monitor's measure in a few words (lists, plot axes): ids and technical names as they are. */
export function measureText(mon: Monitor, model?: Pick<Model, "frames">): string {
  switch (monitorKind(mon)) {
    case "joint":
      return mon.measure ? `${mon.joint} ${mon.dof} ${mon.measure}` : `${mon.joint} ${mon.dof}`;
    case "storyDrift":
      return t("mon.text.drift", { story: mon.story_drift!.story, dir: mon.story_drift!.direction });
    case "base":
      return t("mon.text.base", { c: mon.base! });
    case "link":
      return `${mon.link} ${mon.measure}`;
    case "fiber":
      return `${mon.wall} ${mon.measure}`;
    case "hinge": {
      const h = model?.frames.find((f) => f.id === mon.frame)?.hinges?.[mon.hinge!];
      return h ? `${mon.frame} @ ${inputNumber(h.at)} ${mon.measure}` : `${mon.frame}[${mon.hinge}] ${mon.measure}`;
    }
    case "strain":
      return t("mon.text.strain", { i: mon.strain!.joints[0], j: mon.strain!.joints[1] });
    case "terms":
      return mon
        .terms!.map((term, i) => {
          const f = term.factor ?? 1;
          const sign = f < 0 ? (i ? " − " : "−") : i ? " + " : "";
          return `${sign}${Math.abs(f) !== 1 ? `${inputNumber(Math.abs(f))}·` : ""}${term.joint} ${term.dof}`;
        })
        .join("");
    default:
      return "";
  }
}

/** Define > Monitors: the list, and the form of the one picked (or a new one). */
export function MonitorsDialog() {
  const model = useStore((s) => s.model);
  const list = model.monitors ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  const current = list.find((x) => x.id === selected);
  return (
    <Dialog title={t("mon.title")} wide buttons={<button onClick={() => useStore.getState().openDialog(null)}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker
          label={t("mon.list")}
          items={list.map((x) => x.id)}
          labelOf={(id) => {
            const mon = list.find((x) => x.id === id);
            const prob = mon && monitorProblem(model, mon);
            return prob ? `${id} — ${t(prob.key, prob.params)}` : id;
          }}
          selected={selected}
          onSelect={setSelected}
        />
        <MonitorForm key={selected ?? "(new)"} monitor={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

interface TermRow {
  joint: string;
  dof: MonitorDof;
  factor: string;
}

function MonitorForm({ monitor, onSaved }: { monitor?: Monitor; onSaved(id: string | null): void }) {
  const model = useStore((s) => s.model);
  const stories = storyLevels(model).map((s) => s.id);
  const walls = reinforcedWalls(model).map((a) => a.id);
  const hingeFrames = framesWithHinges(model);
  const direct = hasDirectHistory(model);
  const currentKind = monitor && monitorKind(monitor);
  const kinds = availableMonitorKinds(model, currentKind);
  const currentProblem = monitor ? monitorProblem(model, monitor) : null;

  const [id, setId] = useState(monitor?.id ?? "");
  const [kind, setKind] = useState<MonitorKind>(() => {
    return currentKind && (MONITOR_KINDS as readonly string[]).includes(currentKind) ? currentKind : "joint";
  });
  const [joint, setJoint] = useState(monitor?.joint ?? monitor?.strain?.joints[0] ?? "");
  const [jointJ, setJointJ] = useState(monitor?.strain?.joints[1] ?? "");
  const [dof, setDof] = useState<MonitorDof>(monitor?.dof ?? "UX");
  const [jointMeasure, setJointMeasure] = useState<JointMeasureChoice>(() =>
    monitor?.measure && (JOINT_MEASURES as readonly string[]).includes(monitor.measure) ? (monitor.measure as JointMeasure) : "displacement",
  );
  const [story, setStory] = useState(monitor?.story_drift?.story ?? stories[stories.length - 1] ?? "");
  const [direction, setDirection] = useState<"X" | "Y">(monitor?.story_drift?.direction ?? "X");
  const [base, setBase] = useState<BaseComponent>(monitor?.base ?? "FX");
  const [link, setLink] = useState(monitor?.link ?? "");
  const [linkMeasure, setLinkMeasure] = useState<LinkOrPlasticMeasure>(() =>
    monitor?.link !== undefined && monitor?.measure && (ALL_LINK_MEASURES as readonly string[]).includes(monitor.measure)
      ? (monitor.measure as LinkOrPlasticMeasure)
      : "deformation.U1",
  );
  const [wall, setWall] = useState(monitor?.wall ?? walls[0] ?? "");
  const [fiberMeasure, setFiberMeasure] = useState<FiberMeasure>(() =>
    monitor?.measure && (FIBER_MEASURES as readonly string[]).includes(monitor.measure)
      ? (monitor.measure as FiberMeasure)
      : "fiber.concrete_compression",
  );
  const [frame, setFrame] = useState(monitor?.frame ?? hingeFrames[0]?.id ?? "");
  const [hingeIndex, setHingeIndex] = useState(() => (monitor?.hinge !== undefined ? String(monitor.hinge) : "0"));
  const [hingeMeasure, setHingeMeasure] = useState<LinkOrPlasticMeasure>(() => {
    if (monitor?.frame !== undefined && monitor?.measure && (ALL_LINK_MEASURES as readonly string[]).includes(monitor.measure)) {
      return monitor.measure as LinkOrPlasticMeasure;
    }
    const f0 = monitor?.frame ?? hingeFrames[0]?.id ?? "";
    const idx0 = monitor?.hinge ?? 0;
    return hingeMeasuresFor(model, f0, idx0)[0] ?? "deformation.R3";
  });
  const [terms, setTerms] = useState<TermRow[]>(() =>
    (monitor?.terms ?? [{ joint: "", dof: "UX" }]).map((x) => ({ joint: x.joint, dof: x.dof, factor: inputNumber(x.factor ?? 1) })),
  );
  const [error, setError] = useState("");

  const plasticMeasures = linkPlasticMeasures(model, link.trim());
  const linkMeasureOptions: LinkOrPlasticMeasure[] = [
    ...LINK_MEASURES,
    ...plasticMeasures,
    ...(!(LINK_MEASURES as readonly string[]).includes(linkMeasure) && !plasticMeasures.includes(linkMeasure as PlasticMeasure) ? [linkMeasure] : []),
  ];

  const selectedFrame = model.frames.find((f) => f.id === frame);
  const frameHinges = selectedFrame?.hinges ?? [];
  const parsedHingeIndex = Number(hingeIndex);
  const hingeMeasures = hingeMeasuresFor(model, frame, parsedHingeIndex);
  const hingeMeasureOptions: LinkOrPlasticMeasure[] = [
    ...hingeMeasures,
    ...(hingeMeasures.includes(hingeMeasure) ? [] : [hingeMeasure]),
  ];

  const jointMeasureOptions: JointMeasureChoice[] = [
    "displacement",
    ...(direct || jointMeasure === "velocity" ? (["velocity"] as const) : []),
    ...(direct || jointMeasure === "acceleration" ? (["acceleration"] as const) : []),
  ];

  const onFrameChange = (nextFrame: string) => {
    setFrame(nextFrame);
    setHingeIndex("0");
    const nextMeasures = hingeMeasuresFor(model, nextFrame, 0);
    if (!nextMeasures.includes(hingeMeasure)) setHingeMeasure(nextMeasures[0] ?? "deformation.R3");
  };

  const onHingeChange = (nextIdx: string) => {
    setHingeIndex(nextIdx);
    const nextMeasures = hingeMeasuresFor(model, frame, Number(nextIdx));
    if (!nextMeasures.includes(hingeMeasure)) setHingeMeasure(nextMeasures[0] ?? "deformation.R3");
  };

  const build = (): Monitor | null => {
    const out: Monitor = { ...(unknownMonitorFields(monitor) as Partial<Monitor>), id };
    switch (kind) {
      case "joint":
        return { ...out, joint: joint.trim(), dof, ...(jointMeasure !== "displacement" ? { measure: jointMeasure } : {}) };
      case "storyDrift":
        return { ...out, story_drift: { story, direction } };
      case "base":
        return { ...out, base };
      case "link":
        return { ...out, link: link.trim(), measure: linkMeasure };
      case "fiber":
        return { ...out, wall, measure: fiberMeasure };
      case "hinge":
        return { ...out, frame, hinge: Number(hingeIndex), measure: hingeMeasure };
      case "strain":
        return { ...out, strain: { joints: [joint.trim(), jointJ.trim()] } };
      case "terms": {
        const list: NonNullable<Monitor["terms"]> = [];
        for (const row of terms) {
          const f = parseNumber(row.factor);
          if (f === null) {
            setError(t("err.monitor", { id, problem: t("err.monitorFactor", { joint: row.joint }) }));
            return null;
          }
          list.push({ joint: row.joint.trim(), dof: row.dof, ...(f !== 1 ? { factor: f } : {}) });
        }
        return { ...out, terms: list };
      }
    }
  };
  const save = () => {
    const mon = build();
    if (mon && runInForm(() => runCommand("monitor.set", { oldId: monitor?.id ?? null, monitor: mon }), setError)) onSaved(id.trim());
  };
  const dofSelect = (label: string, value: MonitorDof, set: (d: MonitorDof) => void) => (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value} onChange={(e) => set(e.target.value as MonitorDof)}>
        {MONITOR_DOFS.map((d) => (
          <option key={d}>{d}</option>
        ))}
      </select>
    </label>
  );
  return (
    <div className="define-form">
      <h4>{monitor ? t("mon.monitor", { id: monitor.id }) : t("mon.new")}</h4>
      {currentProblem && !error && (
        <p className="error">{t("err.monitor", { id: monitor!.id, problem: t(currentProblem.key, currentProblem.params) })}</p>
      )}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("mon.kind")}</span>
        <select aria-label={t("mon.kind")} value={kind} onChange={(e) => setKind(e.target.value as MonitorKind)}>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {t(`mon.kind.${k}` as Key)}
            </option>
          ))}
        </select>
      </label>
      {kind === "joint" && (
        <>
          <NumberField label={t("mon.joint")} value={joint} onChange={setJoint} width={100} />
          {dofSelect(t("mon.dof"), dof, setDof)}
          <label className="row">
            <span>{t("mon.jointMeasure")}</span>
            <select aria-label={t("mon.jointMeasure")} value={jointMeasure} onChange={(e) => setJointMeasure(e.target.value as JointMeasureChoice)}>
              {jointMeasureOptions.map((m) => (
                <option key={m} value={m}>
                  {t(`mon.joint.${m}` as Key)}
                </option>
              ))}
            </select>
          </label>
          {(direct || jointMeasure !== "displacement") && <p className="hint">{t("mon.jointKinematicsHint")}</p>}
        </>
      )}
      {kind === "storyDrift" && (
        <>
          <label className="row">
            <span>{t("mon.story")}</span>
            <select aria-label={t("mon.story")} value={story} onChange={(e) => setStory(e.target.value)}>
              {[...new Set([...stories, ...(story ? [story] : [])])].map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          </label>
          <label className="row">
            <span>{t("mon.direction")}</span>
            <select aria-label={t("mon.direction")} value={direction} onChange={(e) => setDirection(e.target.value as "X" | "Y")}>
              <option>X</option>
              <option>Y</option>
            </select>
          </label>
        </>
      )}
      {kind === "base" && (
        <label className="row">
          <span>{t("mon.base")}</span>
          <select aria-label={t("mon.base")} value={base} onChange={(e) => setBase(e.target.value as BaseComponent)}>
            {BASE_COMPONENTS.map((c) => (
              <option key={c}>{c}</option>
            ))}
          </select>
        </label>
      )}
      {kind === "link" && (
        <>
          <NumberField label={t("mon.link")} value={link} onChange={setLink} width={100} />
          <label className="row">
            <span>{t("mon.measure")}</span>
            <select aria-label={t("mon.measure")} value={linkMeasure} onChange={(e) => setLinkMeasure(e.target.value as LinkOrPlasticMeasure)}>
              {linkMeasureOptions.map((x) => (
                <option key={x} value={x}>
                  {x}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {kind === "fiber" && (
        <>
          <label className="row">
            <span>{t("mon.wall")}</span>
            <select aria-label={t("mon.wall")} value={wall} onChange={(e) => setWall(e.target.value)}>
              {[...new Set([...walls, ...(wall ? [wall] : [])])].map((w) => (
                <option key={w} value={w}>
                  {w}
                </option>
              ))}
            </select>
          </label>
          <label className="row">
            <span>{t("mon.fiberMeasure")}</span>
            <select aria-label={t("mon.fiberMeasure")} value={fiberMeasure} onChange={(e) => setFiberMeasure(e.target.value as FiberMeasure)}>
              {FIBER_MEASURES.map((fm) => (
                <option key={fm} value={fm}>
                  {t(`mon.${fm}` as Key)}
                </option>
              ))}
            </select>
          </label>
          <p className="hint">{t("mon.fiberHint")}</p>
        </>
      )}
      {kind === "hinge" && (
        <>
          <label className="row">
            <span>{t("mon.frame")}</span>
            <select aria-label={t("mon.frame")} value={frame} onChange={(e) => onFrameChange(e.target.value)}>
              {[...new Set([...hingeFrames.map((f) => f.id), ...(frame ? [frame] : [])])].map((fid) => (
                <option key={fid} value={fid}>
                  {fid}
                </option>
              ))}
            </select>
          </label>
          <label className="row">
            <span>{t("mon.hinge")}</span>
            <select aria-label={t("mon.hinge")} value={hingeIndex} onChange={(e) => onHingeChange(e.target.value)}>
              {frameHinges.map((h, i) => (
                <option key={i} value={String(i)}>
                  {t("mon.hingeOption", { at: inputNumber(h.at), prop: h.property })}
                </option>
              ))}
              {(!Number.isInteger(parsedHingeIndex) || parsedHingeIndex < 0 || parsedHingeIndex >= frameHinges.length) && (
                <option value={hingeIndex}>#{hingeIndex}</option>
              )}
            </select>
          </label>
          <label className="row">
            <span>{t("mon.hingeMeasure")}</span>
            <select aria-label={t("mon.hingeMeasure")} value={hingeMeasure} onChange={(e) => setHingeMeasure(e.target.value as LinkOrPlasticMeasure)}>
              {hingeMeasureOptions.map((hm) => (
                <option key={hm} value={hm}>
                  {hm}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {kind === "strain" && (
        <>
          <NumberField label={t("mon.jointI")} value={joint} onChange={setJoint} width={100} />
          <NumberField label={t("mon.jointJ")} value={jointJ} onChange={setJointJ} width={100} />
        </>
      )}
      {kind === "terms" && (
        <>
          <h4>{t("mon.terms")}</h4>
          {terms.map((row, i) => {
            const put = (patch: Partial<TermRow>) => setTerms(terms.map((x, k) => (k === i ? { ...x, ...patch } : x)));
            return (
              <div key={i} className="row">
                <NumberField label={t("mon.termJoint", { n: i + 1 })} value={row.joint} onChange={(v) => put({ joint: v })} width={80} />
                <select aria-label={t("mon.termDof", { n: i + 1 })} value={row.dof} onChange={(e) => put({ dof: e.target.value as MonitorDof })}>
                  {MONITOR_DOFS.map((d) => (
                    <option key={d}>{d}</option>
                  ))}
                </select>
                <NumberField label={t("mon.termFactor", { n: i + 1 })} value={row.factor} onChange={(v) => put({ factor: v })} width={60} />
                <button onClick={() => setTerms(terms.filter((_, k) => k !== i))}>{t("dlg.delete")}</button>
              </div>
            );
          })}
          <button onClick={() => setTerms([...terms, { joint: "", dof: "UX", factor: "1" }])}>{t("mon.addTerm")}</button>
        </>
      )}
      <p className="hint">{t("mon.hint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {monitor ? t("dlg.apply") : t("dlg.add")}
        </button>
        {monitor && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("monitor.delete", { id: monitor.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}
