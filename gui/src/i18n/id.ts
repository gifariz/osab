// Indonesian UI text.
// English technical words that Indonesian engineers use as they are (Joint, Frame, Shell-Thin, F11, UX…) are kept.

import type { Key } from "./en";
import { commands } from "./id/commands";
import { viewport } from "./id/viewport";
import { define } from "./id/define";
import { side } from "./id/side";
import { errors } from "./id/errors";
import { assign } from "./id/assign";
import { model } from "./id/model";
import { tables } from "./id/tables";
import { lateral } from "./id/lateral";
import { design } from "./id/design";
import { steps } from "./id/steps";

export const id: Record<Key, string> = {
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
};
