// A right click on an object in the view: that object's properties in a window (the Properties tab stays for
// the selection, several objects at once).

import { t } from "../../i18n";
import { objectTypes, typeName } from "../../model/objectTypes";
import type { Model } from "../../model/types";
import type { PickRef } from "../../scene/types";
import { useStore } from "../../state/store";
import { useWindowItem, Dialog } from "../Dialog";
import { ObjectProperties } from "../ObjectProperties";

const close = () => useStore.getState().openDialog(null);

/** "frame:B12" (the dialog's item) -> the object, when it is in the model. */
function objectOf(model: Model, item: string | null): PickRef | null {
  const i = item?.indexOf(":") ?? -1;
  if (!item || i < 0) return null;
  const kind = item.slice(0, i) as PickRef["kind"];
  const id = item.slice(i + 1);
  const list = kind === "node" ? model.nodes : kind === "frame" ? model.frames : kind === "link" ? model.links : kind === "area" ? model.areas : null;
  return list?.some((o) => o.id === id) ? { kind, id } : null;
}

/** "Beam B12", "Joint 7", "Floor F3". */
function title(model: Model, o: PickRef): string {
  const types = objectTypes(model);
  const name =
    o.kind === "node"
      ? t("obj.joint")
      : o.kind === "link"
        ? t("ctx.link")
        : o.kind === "frame"
          ? t(typeName(types.frames.get(o.id) ?? "beam", "frame"))
          : t(typeName(types.areas.get(o.id) ?? "floor", "area"));
  return `${name} ${o.id}`;
}

export function ObjectPropsDialog() {
  const model = useStore((s) => s.model);
  const item = useWindowItem();
  const o = objectOf(model, item);
  const buttons = <button onClick={close}>{t("dlg.close")}</button>;
  if (!o)
    return (
      <Dialog title={t("prop.title")} buttons={buttons}>
        <p className="hint note">{t("ctx.gone")}</p>
      </Dialog>
    );
  return (
    <Dialog title={title(model, o)} buttons={buttons}>
      <ObjectProperties model={model} kind={o.kind} id={o.id} />
    </Dialog>
  );
}
