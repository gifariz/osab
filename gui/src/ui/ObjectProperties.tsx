// Properties of one selected object in three groups: Geometry, Assignments and Loads. Values with one
// choice or number are edited in place (a drop-down or a number field); values with several parts
// (modifiers, releases, offsets, springs, loads…) show a summary that expands, and their "…" opens the
// window that edits them (it applies to the selection: this object).

import { t } from "../i18n";
import { useGeneratedHinges } from "../ipc/hingeLibraryCache";
import type { Id, Model } from "../model/types";
import { Group } from "./properties/PropertyGroup";
import { multiProps, objectProps, type Kind } from "./properties/rows";

export { loadsOn, MAX_SHOWN_TOGETHER, multiProps, objectProps } from "./properties/rows";
export type { Edit, Prop, PropGroup } from "./properties/rows";

export function MultiObjectProperties({ model, kind, ids }: { model: Model; kind: Kind; ids: Id[] }) {
  const hingeLibrary = useGeneratedHinges(model);
  return (
    <div className="props" aria-label={t("prop.title")}>
      {multiProps(model, kind, ids, hingeLibrary).map((g) => (
        <Group key={g.key} g={g} />
      ))}
    </div>
  );
}

export function ObjectProperties({ model, kind, id }: { model: Model; kind: Kind; id: string }) {
  const hingeLibrary = useGeneratedHinges(model);
  return (
    <div className="props" aria-label={t("prop.title")}>
      {objectProps(model, kind, id, [id], hingeLibrary).map((g) => (
        <Group key={g.key} g={g} />
      ))}
    </div>
  );
}
