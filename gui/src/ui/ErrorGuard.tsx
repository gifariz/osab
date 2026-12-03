// Errors in the app's own code: a drawing step that fails reports its message and draws nothing for that
// part (`safely`), and an error anywhere else in the window shows its message with a way back (`ErrorGuard`),
// instead of a blank window.

import { Component, type ReactNode } from "react";

import { t } from "../i18n";
import { errorText as errorMessage } from "../i18n/editError";
import { useStore } from "../state/store";

/** An error's message, with its first lines of stack when there is one (for reports). */
export function errorText(e: unknown): string {
  if (e instanceof Error) {
    const message = errorMessage(e);
    const stack = (e.stack ?? "").split("\n").slice(1, 4).map((l) => l.trim()).join(" | ");
    return stack ? `${e.name}: ${message} (${stack})` : `${e.name}: ${message}`;
  }
  return String(e);
}

const reported = new Set<string>();

/** Runs `f`; if it throws, says so once in the status line (`what` names the step) and returns `fallback`. */
export function safely<T>(what: string, f: () => T, fallback: () => T): T {
  try {
    return f();
  } catch (e) {
    const text = t("err.drawFailed", { what, msg: errorText(e) });
    console.error(e);
    if (!reported.has(text)) {
      reported.add(text);
      // Not while React is drawing: the notice is a change of state of its own.
      queueMicrotask(() => useStore.getState().notify(text, "error", true));
    }
    return fallback();
  }
}

/** Shows an error of the window's own code with its message instead of a blank window; Try Again draws it again. */
export class ErrorGuard extends Component<{ children: ReactNode }, { error: unknown }> {
  state = { error: null as unknown };

  static getDerivedStateFromError(error: unknown) {
    return { error };
  }

  componentDidCatch(error: unknown) {
    console.error(error);
  }

  render() {
    if (this.state.error === null) return this.props.children;
    const text = errorText(this.state.error);
    return (
      <div className="crash" role="alert">
        <h2>{t("crash.title")}</h2>
        <p>{t("crash.hint")}</p>
        <pre>{text}</pre>
        <div className="crash-buttons">
          <button onClick={() => void navigator.clipboard?.writeText(text)}>{t("crash.copy")}</button>
          <button className="primary" onClick={() => this.setState({ error: null })}>
            {t("crash.retry")}
          </button>
        </div>
      </div>
    );
  }
}
