// English UI text: the source for every language file. Keys are grouped by where the text appears.
// Placeholders are written {name}; `tn` uses the key with "_one" appended when the count is 1.
// Technical names (Shell-Thin, F11, UX, kN…) and model data (section and case names) are not translated.

import { commands } from "./en/commands";
import { viewport } from "./en/viewport";
import { define } from "./en/define";
import { side } from "./en/side";
import { errors } from "./en/errors";
import { assign } from "./en/assign";
import { model } from "./en/model";
import { tables } from "./en/tables";
import { lateral } from "./en/lateral";
import { design } from "./en/design";
import { steps } from "./en/steps";

export const en = {
  ...commands,
  ...viewport,
  ...define,
  ...side,
  ...errors,
  ...assign,
  ...model,
  ...tables,
  ...lateral,
  ...design,
  ...steps,
} as const;

export type Key = keyof typeof en;

type EnglishKeys = Record<Key, true>;
declare module "../model/messages" {
  interface MessageKeys extends EnglishKeys {}
}
