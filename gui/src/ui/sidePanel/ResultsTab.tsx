import { t } from "../../i18n";
import { useStore } from "../../state/store";
import { DisplayPanel } from "./DisplayPanel";

/** The Results pane: what the views show of the results (case, display, components, scale) and the run's
 * messages, or a hint before a run. */
export function ResultsTab() {
  const results = useStore((s) => s.results);
  return (
    <>
      {!results && <p className="hint note side-empty">{t("side.noResultsYet")}</p>}
      <DisplayPanel />
    </>
  );
}
