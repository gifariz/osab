// A list the form picks from is empty (no time functions, no ground motions): say so plainly, and offer the dialog
// that defines them (it takes this dialog's place).

import type { DialogName } from "../../state/slices/windows";
import { useStore } from "../../state/store";

export function EmptyListHint({ text, button, dialog }: { text: string; button: string; dialog: DialogName }) {
  return (
    <div className="hint note empty-list" role="note">
      <p>{text}</p>
      <button onClick={() => useStore.getState().openDialog(dialog)}>{button}</button>
    </div>
  );
}
