import { messageText } from "../i18n";
import { editErrorText } from "../i18n/editError";
import { checkModel } from "../model/check";
import type { Text } from "../model/messages";
import { EditError } from "../model/ops/shared";
import type { Model } from "../model/types";

export function withEnglishEditError(run: () => unknown): () => unknown {
  return () => {
    try {
      return run();
    } catch (error) {
      if (error instanceof EditError) editErrorText(error, "en");
      throw error;
    }
  };
}

export function englishText(text: Text | null): string | null {
  return text === null ? null : messageText(text, "en");
}

export function checkModelText(model: Model) {
  return checkModel(model).map((issue) => ({ ...issue, message: messageText(issue.message, "en") }));
}
