import { EditError } from "../model/ops/shared";
import { getLang, messageText } from "./index";

export function editErrorText(error: EditError, lang = getLang()): string {
  error.message = messageText(error, "en");
  return lang === "en" ? error.message : messageText(error, lang);
}

export function errorText(error: unknown): string {
  if (error instanceof EditError) return editErrorText(error);
  return error instanceof Error ? error.message : String(error);
}
