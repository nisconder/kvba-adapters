const { test } = require("node:test");
const assert = require("node:assert/strict");
const { checkImports } = require("../tools/lint-hook-imports.cjs");

const plugin = "adapters/opencode-plugin/kvba-plugin.ts";
const wrapper = "adapters/codex-notify/kvba-codex-hook.mjs";
const shared = "adapters/kvba-hook.mjs";

test("standalone plugin can use types and Node built-ins", () => {
  assert.deepEqual(checkImports(plugin, [
    'import type { Plugin } from "@opencode-ai/plugin";',
    'import { type Other } from "types";',
    'export type { Result } from "./types";',
    'import { readFileSync } from "node:fs";',
    'await import("timers/promises");',
    '// import "not-a-dependency"',
  ].join("\n")), []);
});

test("only hook entries may load the shared runtime", () => {
  const code = 'await import("../kvba-hook.mjs");';
  assert.deepEqual(checkImports(wrapper, code), []);
  for (const file of [shared, plugin]) {
    assert.match(checkImports(file, code).join("\n"), /Cannot ship "\.\.\/kvba-hook\.mjs"/);
  }
});

test("report all runtime dependencies with positions, including nested and mixed imports", () => {
  const errors = checkImports(plugin, [
    'import { type Data, run } from "third-party";',
    'export * from "./helper";',
    'if (debug) await import("debug");',
    'await import(moduleName);',
  ].join("\n"));
  assert.equal(errors.length, 4);
  for (const [index, name] of ["third-party", "./helper", "debug", "computed import"].entries()) {
    assert.ok(errors[index].startsWith(plugin + ":" + (index + 1) + ":"));
    assert.ok(errors[index].includes(name));
  }
});

test("report a malformed entry instead of silently skipping it", () => {
  assert.ok(checkImports(wrapper, 'import {').length > 0);
});
