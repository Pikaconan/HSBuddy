import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";

test("Tauri registers every frontend command exactly once", () => {
  const path = "src/lib/tauri.ts";
  const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest);
  const commands = new Set();
  function collect(node) {
    if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "invoke") {
      const name = node.arguments[0];
      assert.ok(ts.isStringLiteral(name), "Expected a literal Tauri command name");
      commands.add(name.text);
    }
    ts.forEachChild(node, collect);
  }
  collect(source);

  const rust = readFileSync("src-tauri/src/lib.rs", "utf8");
  const handler = rust.match(/tauri::generate_handler!\s*\[([^\]]+)\]/);
  assert.ok(handler);
  const registered = handler[1].split(",").map((s) => s.trim()).filter(Boolean)
    .map((path) => path.split("::").at(-1));
  assert.ok(commands.size > 0);
  assert.deepEqual(registered.sort(), [...commands].sort());
});
