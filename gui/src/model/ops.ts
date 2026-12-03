// Pure edit operations: each takes a model and returns a new one (the input is never changed).

export * from "./io/normalize";
export * from "./ops/objects";
export * from "./ops/supports";
export * from "./ops/assigns";
export * from "./ops/loads";
export * from "./ops/props";
export * from "./ops/cases";
export * from "./ops/settings";
export * from "./ops/copy";
export * from "./ops/new";
export { EditError, SAME_POINT, bodyRestraintConflict, checkNewId, compositeMaterial, restraintsOf, rigidBodies } from "./ops/shared";
