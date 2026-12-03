import { useShallow } from "zustand/react/shallow";

import { t, tn } from "../../i18n";
import { selectionCount, useStore } from "../../state/store";
import { AreaSectionOptions } from "../dialogs/AreaDialogs";
import { MAX_SHOWN_TOGETHER, MultiObjectProperties, ObjectProperties } from "../ObjectProperties";

/** The Opening choice of the area section list (not a section name: those cannot start with a NUL). */
const OPENING = "\u0000opening";

function DrawPanel() {
  const model = useStore((s) => s.model);
  const tool = useStore((s) => s.tool);
  const drawProps = useStore((s) => s.drawProps);
  const setDrawProps = useStore((s) => s.setDrawProps);
  if (tool === "select" || tool === "measure") return null;
  const title =
    tool === "frame" ? "side.drawFrame" : tool === "link" ? "side.drawLink" : tool === "area" ? "side.drawArea" : "side.drawJoint";
  // "None" draws null objects (section "None").
  const none = <option value="">{t("obj.noSection")}</option>;
  return (
    <section className="panel">
      <h3>{t(title)}</h3>
      {tool === "area" ? (
        <>
          <label className="row">
            <span>{t("side.areaSection")}</span>
            {/* Sections, None (null areas) and Opening (openings cut a hole in the floor or wall they lie in). */}
            <select
              aria-label={t("side.drawAreaSection")}
              value={drawProps.opening ? OPENING : drawProps.areaSection}
              onChange={(e) => setDrawProps(e.target.value === OPENING ? { opening: true } : { areaSection: e.target.value, opening: false })}
            >
              <AreaSectionOptions sections={model.area_sections} />
              {none}
              <option value={OPENING}>{t("side.opening")}</option>
            </select>
          </label>
          <p className="hint">{t(drawProps.opening ? "side.hintOpening" : "side.hintArea")}</p>
        </>
      ) : tool === "frame" ? (
        <>
          <label className="row">
            <span>{t("side.type")}</span>
            <select aria-label={t("side.memberType")} value={drawProps.type} onChange={(e) => setDrawProps({ type: e.target.value as "frame" | "truss" })}>
              <option value="frame">{t("side.typeFrame")}</option>
              <option value="truss">{t("side.typeTruss")}</option>
            </select>
          </label>
          <label className="row">
            <span>{t("side.section")}</span>
            <select aria-label={t("side.drawSection")} value={drawProps.section} onChange={(e) => setDrawProps({ section: e.target.value })}>
              {model.sections.map((s) => (
                <option key={s.id}>{s.id}</option>
              ))}
              {none}
            </select>
          </label>
          <label className="row">
            <span>{t("side.material")}</span>
            <select aria-label={t("side.drawMaterial")} value={drawProps.material} onChange={(e) => setDrawProps({ material: e.target.value })}>
              {model.materials.map((m) => (
                <option key={m.id}>{m.id}</option>
              ))}
            </select>
          </label>
          <p className="hint">{t("side.hintFrame")}</p>
        </>
      ) : tool === "link" ? (
        <>
          <label className="row">
            <span>{t("side.linkProperty")}</span>
            <select aria-label={t("lk.type")} value={drawProps.linkProperty ?? ""} onChange={(e) => setDrawProps({ linkProperty: e.target.value || undefined })}>
              <option value="">{t("lk.rigid")}</option>
              {(model.link_properties ?? []).map((p) => (
                <option key={p.id} value={p.id}>
                  {p.id}
                </option>
              ))}
            </select>
          </label>
          <p className="hint">{t(drawProps.linkProperty ? "side.hintLinearLink" : "side.hintLink")}</p>
        </>
      ) : (
        <p className="hint">{t("side.hintJoint")}</p>
      )}
    </section>
  );
}

function SelectionPanel() {
  const model = useStore((s) => s.model);
  const sel = useStore((s) => s.selection);
  const tool = useStore((s) => s.tool);
  // Nothing selected, no tool and no results: what the pane is for.
  if (selectionCount(sel) === 0) return tool === "select" ? <p className="hint note side-empty">{t("side.nothingSelected")}</p> : null;
  // One object: all its assignments and loads.
  const one = selectionCount(sel) === 1;
  const kind = sel.nodes.length ? "node" : sel.frames.length ? "frame" : sel.links.length ? "link" : "area";
  const id = sel.nodes[0] ?? sel.frames[0] ?? sel.links[0] ?? sel.areas[0];
  // Several objects of one kind (not too many): their properties together, shared values or Varies.
  const ids = sel.nodes.length ? sel.nodes : sel.frames.length ? sel.frames : sel.links.length ? sel.links : sel.areas;
  const oneKind = [sel.nodes, sel.frames, sel.links, sel.areas].filter((l) => l.length).length === 1;
  const detail = one ? (
    <ObjectProperties model={model} kind={kind} id={id} />
  ) : oneKind && ids.length <= MAX_SHOWN_TOGETHER ? (
    <MultiObjectProperties model={model} kind={kind} ids={ids} />
  ) : oneKind ? (
    <p className="hint">{t("side.tooManyForProps", { n: MAX_SHOWN_TOGETHER })}</p>
  ) : null;
  return (
    <section className="panel">
      <h3>{t("side.selection")}</h3>
      <p>
        {t("side.selCount", {
          joints: tn("side.nJoints", sel.nodes.length),
          members: tn("side.nMembers", sel.frames.length),
          links: sel.links.length ? tn("side.nLinks", sel.links.length) : "",
          areas: sel.areas.length ? tn("side.nAreas", sel.areas.length) : "",
        })}
      </p>
      {detail}
    </section>
  );
}

export function PropertiesPanel() {
  useStore(useShallow((s) => [s.tool, s.selection]));
  return (
    <>
      <DrawPanel />
      <SelectionPanel />
    </>
  );
}
