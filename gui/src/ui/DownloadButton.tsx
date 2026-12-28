// The web version's way to the Windows app: the button that opens the download window (at the right end of the menu
// bar, in Help > Web Demo and in the message for a model above the browser's limit). The desktop app has none.

import { isDemo } from "../demo";
import { t } from "../i18n";
import { useStore } from "../state/store";

export function DownloadButton({ className }: { className: string }) {
  if (!isDemo) return null;
  const label = t("dl.button");
  return (
    <button className={className} onClick={() => useStore.getState().openDialog("download")} title={label} aria-label={label}>
      <svg className="tool-icon" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M8 2v8M4.5 6.8L8 10.2l3.5-3.4M2.5 13.5h11" />
      </svg>
      <span className="label">{label}</span>
    </button>
  );
}
