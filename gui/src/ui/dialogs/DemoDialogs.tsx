// File > Open Example, and the web demo's welcome (Help > Web Demo) and download window (the Windows app).

import { openExample } from "../../actions";
import { LANGUAGES, t, type Lang } from "../../i18n";
import { BROWSER_MAX_JOINTS } from "../../ipc/backend";
import { EXAMPLES } from "../../examples/examples";
import { usePrefs } from "../../state/prefs";
import { RELEASE, megabytes } from "../../release";
import { useStore } from "../../state/store";
import { Dialog } from "../Dialog";
import { DownloadButton } from "../DownloadButton";

const close = () => useStore.getState().openDialog(null);

/** The example models, each with an Open button. */
function ExampleList() {
  return (
    <ul className="example-list">
      {EXAMPLES.map((ex) => (
        <li key={ex.id}>
          <button onClick={() => void openExample(ex.id)}>{t(ex.title)}</button>
          <span className="hint note">{t(ex.description)}</span>
        </li>
      ))}
    </ul>
  );
}

export function ExamplesDialog() {
  return (
    <Dialog title={t("demo.examplesTitle")} wide buttons={<button onClick={close}>{t("dlg.cancel")}</button>}>
      <p>{t("demo.examplesHint")}</p>
      <ExampleList />
    </Dialog>
  );
}

export function WelcomeDialog() {
  const lang = usePrefs((p) => p.lang);
  return (
    <Dialog
      title={t("demo.welcomeTitle")}
      wide
      buttons={
        <>
          <button onClick={() => useStore.getState().openDialog("new")}>{t("demo.newModel")}</button>
          <button className="primary" onClick={close}>
            {t("dlg.close")}
          </button>
        </>
      }
    >
      <div className="welcome">
        <label className="row">
          <span>{t("md2.language")}</span>
          <select aria-label={t("md2.language")} value={lang} onChange={(e) => usePrefs.getState().set({ lang: e.target.value as Lang })}>
            {LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.name}
              </option>
            ))}
          </select>
        </label>
        <p>{t("demo.welcomeLine1")}</p>
        <p>{t("demo.welcomeLine2", { limit: BROWSER_MAX_JOINTS })}</p>
        <p>{t("md2.aboutWarning")}</p>
        <p className="welcome-download">
          <span>{t("demo.downloadLine")}</span>
          <DownloadButton className="" />
        </p>
        <h4>{t("demo.examplesHeading")}</h4>
        <p className="hint">{t("demo.examplesHint")}</p>
        <ExampleList />
      </div>
    </Dialog>
  );
}

/** The Windows app of this version's release: its two files and the release page, each in a tab of its own, so the model stays open. */
export function DownloadDialog() {
  const files = [
    { file: RELEASE.portable, title: t("dl.portable"), hint: t("dl.portableHint") },
    { file: RELEASE.installer, title: t("dl.installer"), hint: t("dl.installerHint") },
  ];
  return (
    <Dialog title={t("dl.title", { version: RELEASE.version })} buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <ul className="download-list">
        {files.map(({ file, title, hint }) => (
          <li key={file.name}>
            <a className="download-file" href={file.url} target="_blank" rel="noopener">
              <strong>{file.bytes === null ? title : t("dl.withSize", { title, mb: megabytes(file.bytes) })}</strong>
              <span>{hint}</span>
            </a>
          </li>
        ))}
      </ul>
      <a href={RELEASE.page} target="_blank" rel="noopener">
        {t("dl.more")}
      </a>
    </Dialog>
  );
}
