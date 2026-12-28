// A named command run from a form: its refusal is the form's message.

import { useStore } from "../../state/store";

/**
 * Runs a named command from a form: true when applied, else the refusal is shown as the form's message (and only
 * there: the status bar's copy is cleared).
 */
export function runInForm(run: () => boolean, setError: (e: string) => void): boolean {
  const ok = run();
  const notice = useStore.getState().notice;
  setError(ok ? "" : (notice?.text ?? ""));
  if (!ok && notice?.level === "error") useStore.setState({ notice: null });
  return ok;
}
