// Shipping hooks run without npm install. Parse imports without executing the hooks.
const { readFileSync } = require("node:fs");
const { isBuiltin } = require("node:module");
const ts = require("typescript");

const shared = "adapters/kvba-hook.mjs";
const plugin = "adapters/opencode-plugin/kvba-plugin.ts";

function checkImports(file, source) {
  const tree = ts.createSourceFile(file, source, ts.ScriptTarget.Latest);
  const errors = [];
  function report(offset, message) {
    const { line, character } = tree.getLineAndCharacterOfPosition(offset);
    errors.push(file + ":" + (line + 1) + ":" + (character + 1) + " " + message);
  }
  for (const problem of tree.parseDiagnostics) {
    report(problem.start, ts.flattenDiagnosticMessageText(problem.messageText, "\n"));
  }

  function check(specifier) {
    const name = ts.isStringLiteralLike(specifier) ? specifier.text : null;
    if (name && isBuiltin(name)) return;
    if (file !== shared && file !== plugin && name === "../kvba-hook.mjs") return;
    report(specifier.getStart(tree), "Use a literal Node built-in or a type-only import. Cannot ship " +
      (name === null ? "a computed import" : JSON.stringify(name)));
  }

  function visit(node) {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      const clause = node.importClause ?? node.exportClause;
      const bindings = clause?.namedBindings ?? clause;
      const types = node.isTypeOnly || clause?.isTypeOnly ||
        (!clause?.name && bindings?.elements?.length && bindings.elements.every(item => item.isTypeOnly));
      if (!types && node.moduleSpecifier) check(node.moduleSpecifier);
    } else if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
      check(node.arguments[0] ?? node);
    }
    ts.forEachChild(node, visit);
  }
  visit(tree);
  return errors;
}

if (require.main === module) {
  const entries = ts.sys.readDirectory("adapters", [".mjs"], [], ["*/kvba-*-hook.mjs"]);
  if (!entries.length) throw new Error("No hook entries under adapters/. Run from the repository root.");
  const files = [shared, plugin, ...entries];
  const errors = files.flatMap(file => checkImports(file, readFileSync(file, "utf8")));
  if (errors.length) {
    console.error(errors.join("\n"));
    process.exitCode = 1;
  } else {
    console.log("Verified runtime imports in", files.length, "hook and plugin files");
  }
}

module.exports = { checkImports };
