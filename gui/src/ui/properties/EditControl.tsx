import { useState } from "react";

import { VARIES, type Edit } from "./rows";

export function EditControl({ e, label }: { e: Edit; label: string }) {
  if (e.kind === "select") {
    return (
      <select
        className="prop-edit"
        aria-label={label}
        value={e.value}
        onChange={(ev) => {
          if (ev.target.value !== VARIES) e.apply(ev.target.value);
          // Done: the keys (Ctrl+Z, Delete…) go to the app again.
          ev.target.blur();
        }}
      >
        {e.options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    );
  }
  return <NumberEdit e={e} label={label} />;
}

/** A number typed in place: applied on Enter or when the field is left, Esc puts the value back. */
function NumberEdit({ e, label }: { e: Extract<Edit, { kind: "number" }>; label: string }) {
  const [text, setText] = useState(e.text);
  const [shown, setShown] = useState(e.text);
  // A new value from the model (an undo, another object) replaces what is typed.
  if (shown !== e.text) {
    setShown(e.text);
    setText(e.text);
  }
  const commit = () => {
    if (text === e.text) return;
    const v = e.read(text);
    if (v === null) setText(e.text);
    else e.apply(v);
  };
  const input = (
    <input
      className="prop-edit"
      aria-label={label}
      value={text}
      onChange={(ev) => setText(ev.target.value)}
      onBlur={commit}
      onKeyDown={(ev) => {
        if (ev.key === "Enter")
          ev.currentTarget.blur(); // commits (onBlur); the keys go to the app again
        else if (ev.key === "Escape") {
          setText(e.text);
          ev.stopPropagation();
        }
      }}
    />
  );
  return e.unit ? (
    <>
      {input}
      <span className="prop-unit">{e.unit}</span>
    </>
  ) : (
    input
  );
}
