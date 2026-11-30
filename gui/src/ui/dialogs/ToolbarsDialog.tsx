// View > Toolbars: which toolbar groups show, and whether the buttons show their texts.

import { t } from "../../i18n";
import { usePrefs } from "../../state/prefs";
import { useStore } from "../../state/store";
import { Dialog } from "../Dialog";
import { TOOL_GROUPS } from "../Toolbar";

export function ToolbarsDialog() {
  const { toolbarTexts, toolbarHidden, toolbarShrunk, set } = usePrefs();
  const close = () => useStore.getState().openDialog(null);
  return (
    <Dialog title={t("tbg.title")} buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="radio-list">
        {TOOL_GROUPS.map((g) => (
          <label key={g.id}>
            <input
              type="checkbox"
              checked={!toolbarHidden.includes(g.id)}
              onChange={(e) => set({ toolbarHidden: e.target.checked ? toolbarHidden.filter((x) => x !== g.id) : [...toolbarHidden, g.id] })}
            />{" "}
            {t(g.label)}
          </label>
        ))}
      </div>
      <label className="row">
        <input type="checkbox" checked={toolbarTexts} onChange={(e) => set({ toolbarTexts: e.target.checked })} /> {t("tbg.texts")}
      </label>
      <div className="buttons">
        <button onClick={() => set({ toolbarHidden: [], toolbarShrunk: [], toolbarTexts: true })} disabled={!toolbarHidden.length && !toolbarShrunk.length && toolbarTexts}>
          {t("tbg.reset")}
        </button>
      </div>
      <p className="hint">{t("tbg.hint")}</p>
    </Dialog>
  );
}
