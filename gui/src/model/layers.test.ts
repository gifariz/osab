// Parse every JS and TS file under model/ with Vite's syntax parser, including tests. Read static
// imports and re-exports, type imports, dynamic import() and require() with their source positions.
// Resolve paths from the importing file (or the app root for / paths). Allow model/ and units/,
// Node built-ins and packages declared by the app. Computed imports and glob imports fail the check.

import { readFileSync, readdirSync } from "node:fs";
import { isBuiltin } from "node:module";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { parseSync, Visitor, type ESTree } from "vite";
import { expect, it } from "vitest";

const model = fileURLToPath(new URL(".", import.meta.url));
const src = resolve(model, "..");
const app = resolve(src, "..");
const manifest = JSON.parse(readFileSync(join(app, "package.json"), "utf8"));
const packages = new Set([...Object.keys(manifest.dependencies), ...Object.keys(manifest.devDependencies)]);

function allowed(file: string, specifier: string): boolean {
  if (specifier.startsWith(".") || specifier.startsWith("/")) {
    const target = specifier.startsWith("/") ? resolve(app, `.${specifier}`) : resolve(dirname(file), specifier);
    const dir = relative(src, target).split(sep)[0];
    return dir === "model" || dir === "units";
  }
  const packageName = specifier.split("/").slice(0, specifier.startsWith("@") ? 2 : 1).join("/");
  return !isAbsolute(specifier) && (isBuiltin(specifier) || packages.has(packageName));
}

it("keeps model imports in model, units and packages", () => {
  const problems: string[] = [];
  for (const entry of readdirSync(model, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !/\.[cm]?[jt]sx?$/.test(entry.name)) continue;
    const file = join(entry.parentPath, entry.name);
    const source = readFileSync(file, "utf8");
    const parsed = parseSync(file, source);
    expect(parsed.errors, relative(src, file)).toEqual([]);
    const check = (node: ESTree.Node) => {
      const specifier = node.type === "Literal" ? node.value
        : node.type === "TemplateLiteral" && !node.expressions.length ? node.quasis[0].value.cooked : undefined;
      if (typeof specifier === "string" && allowed(file, specifier)) return;
      const line = source.slice(0, node.start).split("\n").length;
      problems.push(`${relative(src, file)}:${line}: ${source.slice(node.start, node.end)}`);
    };
    new Visitor({
      ImportDeclaration: (node) => check(node.source),
      ExportNamedDeclaration: (node) => { if (node.source) check(node.source); },
      ExportAllDeclaration: (node) => check(node.source),
      ImportExpression: (node) => check(node.source),
      TSImportType: (node) => check(node.source),
      TSExternalModuleReference: (node) => check(node.expression),
      CallExpression: ({ callee, arguments: args }) => {
        if (callee.type === "Identifier" && callee.name === "require") check(args[0] ?? callee);
        if (callee.type === "MemberExpression" && callee.object.type === "MetaProperty"
            && callee.property.type === "Identifier" && callee.property.name === "glob") check(callee);
      },
    }).visit(parsed.program);
  }
  expect(problems).toEqual([]);
});
