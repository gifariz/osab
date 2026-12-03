import { readFileSync } from "node:fs";
import Ajv from "ajv";

const schema = JSON.parse(readFileSync(new URL("../../../../docs/model.schema.json", import.meta.url), "utf8"));
const ajv = new Ajv();
const validate = ajv.compile(schema);

export function checkFile(value: unknown, name = "saved file") {
  if (!validate(value)) throw new Error(`${name}: ${ajv.errorsText(validate.errors)}`);
}

/** The JSON a save-and-reopen test hands back to the reader. */
export function savedFile<T>(value: T, name?: string): T {
  const file = JSON.parse(JSON.stringify(value));
  checkFile(file, name);
  return file;
}
