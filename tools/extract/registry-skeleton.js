#!/usr/bin/env node
/*
 * Prints the behavior registry skeleton of one lib/ file from parity/inventory.json:
 * one [[fn]] table per named function (methods, getters, constructors, top-level
 * functions), with the line range and the nested functions (callbacks, handlers,
 * timers) that the entry must describe in its `nested` table.
 *
 * Usage: node tools/extract/registry-skeleton.js lib/Client.js
 */
"use strict";

const path = require("path");
const inventory = require(path.join(__dirname, "..", "..", "parity", "inventory.json"));

const file = process.argv[2];
if (!file) {
  throw new Error("Usage: registry-skeleton.js <lib file>");
}
const fns = inventory.entries.filter((e) => e.kind === "js.function" && e.file === file);
const byId = new Map(fns.map((f) => [f.id, f]));
const NESTED = new Set(["callback", "array_callback", "timer", "event_handler", "nested_function", "object_function", "object_method"]);

function owner(fn) {
  // The closest ancestor that is not itself nested
  let cur = fn;
  while (cur.parent && NESTED.has(cur.fn_kind)) {
    cur = byId.get(cur.parent);
  }
  return cur;
}

const roots = fns.filter((f) => !NESTED.has(f.fn_kind) || !f.parent);
const nestedByRoot = new Map();
for (const f of fns) {
  if (roots.includes(f)) {
    continue;
  }
  const r = owner(f);
  if (!nestedByRoot.has(r.id)) {
    nestedByRoot.set(r.id, []);
  }
  nestedByRoot.get(r.id).push(f);
}

const q = (s) => JSON.stringify(s);
const lines = [`# Behavior registry of ${file}`, `source = ${q(file)}`, ""];
for (const r of roots) {
  lines.push("[[fn]]");
  lines.push(`id = ${q(r.id)}`);
  lines.push(`lines = ${q(`${r.line}-${r.end_line}`)}`);
  lines.push("read = true");
  lines.push(`summary = ""`);
  const nested = nestedByRoot.get(r.id) || [];
  if (nested.length) {
    lines.push("[fn.nested]");
    for (const n of nested) {
      lines.push(`${q(n.id.slice(r.id.length + 1))} = "" # ${n.fn_kind} L${n.line}-${n.end_line}`);
    }
  }
  lines.push("[fn.cases]");
  lines.push("");
}
process.stdout.write(lines.join("\n"));
