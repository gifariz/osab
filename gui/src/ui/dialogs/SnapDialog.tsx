// Draw > Snap Options: what drawing snaps to (grid crossings, joints, members' midpoints), and drawing with snaps
// only (no free points between them). Kept with the preferences.

import { t } from "../../i18n";
import { usePrefs } from "../../state/prefs";
import { useStore } from "../../state/store";
import { Dialog } from "../Dialog";

export function SnapOptionsDialog() {
  const snaps = usePrefs((p) => p.snaps);
  const set = (patch: Partial<typeof snaps>) => usePrefs.getState().set({ snaps: { ...snaps, ...patch } });
  const close = () => useStore.getState().openDialog(null);
  const box = (key: keyof typeof snaps, label: string) => (
    <label className="check">
      <input type="checkbox" checked={snaps[key]} onChange={(e) => set({ [key]: e.target.checked })} /> {label}
    </label>
  );
  return (
    <Dialog title={t("snap.title")} buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <fieldset>
        <legend>{t("snap.to")}</legend>
        {box("grid", t("snap.grid"))}
        {box("joints", t("snap.joints"))}
        {box("midpoints", t("snap.midpoints"))}
      </fieldset>
      {box("only", t("snap.only"))}
      <p className="hint">{t("snap.hint")}</p>
    </Dialog>
  );
}
