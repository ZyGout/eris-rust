#!/usr/bin/env node
/*
 * Extracts the complete surface and behavior inventory of the Eris JavaScript
 * library (the @zygout/eris fork) by walking its syntax trees with the
 * TypeScript compiler API found in the source project's node_modules.
 *
 * Nothing in the source is read with regular expressions: index.d.ts,
 * lib/Constants.d.ts, index.js, esm.mjs and every file of lib/ are parsed into
 * ASTs, and JSDoc comments are parsed with TypeScript's JSDoc parser.
 *
 * Whatever cannot be resolved statically is never dropped: it goes to the
 * `manual_review` list of the inventory with its file and line.
 *
 * Usage:
 *   node tools/extract/extract.js --source <path to the eris checkout> [--out parity/inventory.json]
 *
 * The source path can also come from the ERIS_JS_SOURCE environment variable.
 */
"use strict";

const fs = require("fs");
const path = require("path");
const childProcess = require("child_process");
const vm = require("vm");

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

function parseArgs(argv) {
  const args = { source: process.env.ERIS_JS_SOURCE, out: null, quiet: false };
  for (let i = 2; i < argv.length; ++i) {
    const arg = argv[i];
    if (arg === "--source") {
      args.source = argv[++i];
    } else if (arg === "--out") {
      args.out = argv[++i];
    } else if (arg === "--quiet") {
      args.quiet = true;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  if (!args.source) {
    throw new Error("Missing --source <path to the eris checkout> (or ERIS_JS_SOURCE)");
  }
  args.source = path.resolve(args.source);
  args.out = path.resolve(args.out || path.join(__dirname, "..", "..", "parity", "inventory.json"));
  return args;
}

const ARGS = parseArgs(process.argv);
const SOURCE = ARGS.source;
const ts = require(path.join(SOURCE, "node_modules", "typescript"));

// ---------------------------------------------------------------------------
// Inventory storage
// ---------------------------------------------------------------------------

const entries = [];
const entryIds = new Map();
const manualReview = [];
const reviewIds = new Set();

function addEntry(entry) {
  if (!entry.id || !entry.kind) {
    throw new Error("Entry without id or kind: " + JSON.stringify(entry));
  }
  if (entryIds.has(entry.id)) {
    throw new Error(`Duplicate inventory id ${entry.id} (${entry.file}:${entry.line}), first seen at ${entryIds.get(entry.id).file}:${entryIds.get(entry.id).line}`);
  }
  entryIds.set(entry.id, entry);
  entries.push(entry);
  return entry;
}

/** Returns a unique id: `base` if free, otherwise `base~2`, `base~3`... */
function uniqueId(base) {
  if (!entryIds.has(base)) {
    return base;
  }
  let n = 2;
  while (entryIds.has(`${base}~${n}`)) {
    ++n;
  }
  return `${base}~${n}`;
}

function addReview(file, line, code, reason, text, related) {
  let id = `review:${file}:L${line}:${code}`;
  let n = 2;
  while (reviewIds.has(id)) {
    id = `review:${file}:L${line}:${code}~${n++}`;
  }
  reviewIds.add(id);
  manualReview.push({
    id,
    kind: "review",
    file,
    line,
    code,
    reason,
    text: text === undefined ? null : truncate(text, 400),
    related: related || null,
  });
}

function truncate(str, max) {
  if (typeof str !== "string") {
    return str;
  }
  // Collapse whitespace of already-extracted text (character scan, no regular expression)
  let flat = "";
  let pendingSpace = false;
  for (const ch of str) {
    if (ch === " " || ch === "\t" || ch === "\n" || ch === "\r") {
      pendingSpace = flat.length > 0;
    } else {
      if (pendingSpace) {
        flat += " ";
        pendingSpace = false;
      }
      flat += ch;
    }
  }
  return flat.length > max ? flat.slice(0, max - 1) + "…" : flat;
}

// ---------------------------------------------------------------------------
// Source helpers
// ---------------------------------------------------------------------------

function rel(file) {
  return path.relative(SOURCE, file).split(path.sep).join("/");
}

function parseFile(file, kind) {
  const text = fs.readFileSync(file, "utf8");
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, kind);
  sf.__rel = rel(file);
  return sf;
}

function lineOf(node, sf) {
  sf = sf || node.getSourceFile();
  return sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
}

function endLineOf(node, sf) {
  sf = sf || node.getSourceFile();
  return sf.getLineAndCharacterOfPosition(node.getEnd()).line + 1;
}

function posLine(sf, pos) {
  return sf.getLineAndCharacterOfPosition(pos).line + 1;
}

function textOf(node) {
  return node.getText(node.getSourceFile());
}

function propName(name) {
  if (!name) {
    return null;
  }
  if (ts.isIdentifier(name) || ts.isPrivateIdentifier(name)) {
    return name.text;
  }
  if (ts.isStringLiteral(name) || ts.isNumericLiteral(name) || ts.isNoSubstitutionTemplateLiteral(name)) {
    return name.text;
  }
  if (ts.isComputedPropertyName(name)) {
    return "[" + textOf(name.expression) + "]";
  }
  return textOf(name);
}

function jsDocNodes(node) {
  return node.jsDoc || [];
}

function hasDeprecatedJSDoc(node) {
  for (const doc of jsDocNodes(node)) {
    for (const tag of doc.tags || []) {
      if (tag.tagName.text === "deprecated") {
        return true;
      }
    }
  }
  return false;
}

function jsDocComment(node) {
  const parts = [];
  for (const doc of jsDocNodes(node)) {
    const c = commentText(doc.comment);
    if (c) {
      parts.push(c);
    }
  }
  return parts.length ? truncate(parts.join(" "), 300) : null;
}

function commentText(comment) {
  if (!comment) {
    return "";
  }
  if (typeof comment === "string") {
    return comment;
  }
  return comment.map((c) => c.text || (c.name ? textOf(c.name) : "")).join("");
}

// ---------------------------------------------------------------------------
// Source identity
// ---------------------------------------------------------------------------

function gitHead(dir) {
  try {
    return childProcess.execFileSync("git", ["rev-parse", "HEAD"], { cwd: dir, encoding: "utf8" }).trim();
  } catch {
    return null;
  }
}

function gitBranch(dir) {
  try {
    return childProcess.execFileSync("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: dir, encoding: "utf8" }).trim();
  } catch {
    return null;
  }
}

// ===========================================================================
// Part 1: index.d.ts and lib/Constants.d.ts
// ===========================================================================

const dtsStats = {
  classes: 0,
  interfaces: 0,
  eventInterfaces: 0,
  typeAliases: 0,
  constants: 0,
  functions: 0,
};

/** Event interfaces discovered from `on<K extends keyof X>` signatures, keyed by interface name. */
const eventInterfaceOwners = new Map();

function typeLiteralsIn(typeNode) {
  // Returns the type literals directly reachable from a type (through unions,
  // intersections, arrays, parentheses and generic arguments of Array/Record/Partial...).
  const out = [];
  function visit(t, suffix) {
    if (!t) {
      return;
    }
    if (ts.isTypeLiteralNode(t)) {
      out.push({ node: t, suffix });
    } else if (ts.isUnionTypeNode(t) || ts.isIntersectionTypeNode(t)) {
      const literals = t.types.filter((x) => containsTypeLiteral(x));
      t.types.forEach((x) => visit(x, literals.length > 1 && containsTypeLiteral(x) ? `${suffix}|${literals.indexOf(x)}` : suffix));
    } else if (ts.isArrayTypeNode(t)) {
      visit(t.elementType, suffix + "[]");
    } else if (ts.isParenthesizedTypeNode(t)) {
      visit(t.type, suffix);
    } else if (ts.isTypeReferenceNode(t) && t.typeArguments) {
      t.typeArguments.forEach((a, i) => visit(a, t.typeArguments.length > 1 ? `${suffix}<${i}>` : `${suffix}<>`));
    } else if (ts.isTupleTypeNode(t)) {
      t.elements.forEach((e, i) => visit(ts.isNamedTupleMember(e) ? e.type : e, `${suffix}[${i}]`));
    }
  }
  visit(typeNode, "");
  return out;
}

function containsTypeLiteral(t) {
  let found = false;
  (function visit(n) {
    if (found) {
      return;
    }
    if (ts.isTypeLiteralNode(n)) {
      found = true;
      return;
    }
    ts.forEachChild(n, visit);
  })(t);
  return found;
}

function literalMembersOfUnion(typeNode) {
  // `"a" | "b" | 3` -> ["\"a\"", "\"b\"", "3"]; null when the union is not made only of literals
  if (!typeNode) {
    return null;
  }
  const types = ts.isUnionTypeNode(typeNode) ? typeNode.types : [typeNode];
  const out = [];
  for (const t of types) {
    if (ts.isLiteralTypeNode(t)) {
      out.push(textOf(t));
    } else {
      return null;
    }
  }
  return out.length > 1 || (out.length === 1 && !ts.isUnionTypeNode(typeNode)) ? out : null;
}

function emitTypeMembers(members, baseId, ctx) {
  // Members of an interface or type literal: properties, methods, index/call signatures.
  for (const m of members) {
    const line = lineOf(m);
    const deprecated = hasDeprecatedJSDoc(m);
    if (ts.isPropertySignature(m)) {
      const name = propName(m.name);
      const id = uniqueId(`${baseId}.${name}`);
      addEntry({
        id,
        kind: ctx.fieldKind,
        file: ctx.file,
        line,
        name,
        type: m.type ? textOf(m.type) : "any",
        optional: !!m.questionToken,
        readonly: !!(m.modifiers && m.modifiers.some((x) => x.kind === ts.SyntaxKind.ReadonlyKeyword)),
        deprecated,
        doc: jsDocComment(m),
      });
      for (const lit of typeLiteralsIn(m.type)) {
        emitTypeMembers(lit.node.members, `${id}${lit.suffix}`, ctx);
      }
    } else if (ts.isMethodSignature(m)) {
      const name = propName(m.name);
      const params = m.parameters.map((p) => textOf(p.name)).join(",");
      const id = uniqueId(`${baseId}.${name}(${params})`);
      addEntry({
        id,
        kind: ctx.fieldKind,
        file: ctx.file,
        line,
        name,
        method: true,
        type: textOf(m),
        optional: !!m.questionToken,
        deprecated,
        doc: jsDocComment(m),
      });
      emitParams(m.parameters, id, ctx.file);
    } else if (ts.isIndexSignatureDeclaration(m)) {
      const id = uniqueId(`${baseId}.[${m.parameters.map((p) => textOf(p.type || p.name)).join(",")}]`);
      addEntry({ id, kind: ctx.fieldKind, file: ctx.file, line, name: "[index]", type: textOf(m), optional: false, deprecated, doc: jsDocComment(m) });
      for (const lit of typeLiteralsIn(m.type)) {
        emitTypeMembers(lit.node.members, `${id}${lit.suffix}`, ctx);
      }
    } else if (ts.isCallSignatureDeclaration(m) || ts.isConstructSignatureDeclaration(m)) {
      const id = uniqueId(`${baseId}.(call)`);
      addEntry({ id, kind: ctx.fieldKind, file: ctx.file, line, name: "(call)", type: textOf(m), optional: false, deprecated, doc: jsDocComment(m) });
      emitParams(m.parameters, id, ctx.file);
    } else {
      addReview(ctx.file, line, "dts-unknown-member", `Unhandled type member kind ${ts.SyntaxKind[m.kind]}`, textOf(m), baseId);
    }
  }
}

function emitParams(parameters, ownerId, file) {
  for (const p of parameters) {
    const name = ts.isIdentifier(p.name) ? p.name.text : textOf(p.name);
    const id = uniqueId(`${ownerId}/param:${name}`);
    addEntry({
      id,
      kind: "dts.param",
      file,
      line: lineOf(p),
      name,
      type: p.type ? textOf(p.type) : "any",
      optional: !!p.questionToken || !!p.initializer,
      rest: !!p.dotDotDotToken,
    });
    for (const lit of typeLiteralsIn(p.type)) {
      emitTypeMembers(lit.node.members, `${id}${lit.suffix}`, { file, fieldKind: "dts.param_field" });
    }
  }
}

function heritage(node) {
  const out = { extends: [], implements: [] };
  for (const clause of node.heritageClauses || []) {
    const list = clause.token === ts.SyntaxKind.ExtendsKeyword ? out.extends : out.implements;
    for (const t of clause.types) {
      list.push(textOf(t));
    }
  }
  return out;
}

function discoverEventInterfaces(namespaceBody) {
  // `on<K extends keyof ClientEvents>(event: K, ...)` in class Client => ClientEvents belongs to Client
  for (const stmt of namespaceBody.statements) {
    if (!ts.isClassDeclaration(stmt)) {
      continue;
    }
    const className = stmt.name.text;
    for (const m of stmt.members) {
      if (!ts.isMethodDeclaration(m) || propName(m.name) !== "on" || !m.typeParameters) {
        continue;
      }
      for (const tp of m.typeParameters) {
        if (tp.constraint && ts.isTypeOperatorNode(tp.constraint) && tp.constraint.operator === ts.SyntaxKind.KeyOfKeyword) {
          const target = textOf(tp.constraint.type);
          if (!eventInterfaceOwners.has(target)) {
            eventInterfaceOwners.set(target, []);
          }
          eventInterfaceOwners.get(target).push(className);
        }
      }
    }
  }
  // Interfaces extended by an event interface are event interfaces too (ClientEvents extends EventListeners)
  let changed = true;
  while (changed) {
    changed = false;
    for (const stmt of namespaceBody.statements) {
      if (ts.isInterfaceDeclaration(stmt) && eventInterfaceOwners.has(stmt.name.text)) {
        const owners = eventInterfaceOwners.get(stmt.name.text);
        for (const base of heritage(stmt).extends) {
          if (!eventInterfaceOwners.has(base)) {
            eventInterfaceOwners.set(base, []);
            changed = true;
          }
          const baseOwners = eventInterfaceOwners.get(base);
          for (const o of owners) {
            if (!baseOwners.includes(o)) {
              baseOwners.push(o);
              changed = true;
            }
          }
        }
      }
    }
  }
}

function emitEventInterface(stmt, file) {
  const name = stmt.name.text;
  dtsStats.eventInterfaces++;
  addEntry({
    id: `dts:events:${name}`,
    kind: "dts.event_interface",
    file,
    line: lineOf(stmt),
    name,
    extends: heritage(stmt).extends,
    emitted_by: eventInterfaceOwners.get(name),
    deprecated: hasDeprecatedJSDoc(stmt),
  });
  for (const m of stmt.members) {
    if (!ts.isPropertySignature(m)) {
      addReview(file, lineOf(m), "dts-event-member", "Event interface member that is not a property", textOf(m), `dts:events:${name}`);
      continue;
    }
    const event = propName(m.name);
    const eventId = `dts:event:${name}.${event}`;
    addEntry({
      id: eventId,
      kind: "dts.event",
      file,
      line: lineOf(m),
      name: event,
      interface: name,
      emitted_by: eventInterfaceOwners.get(name),
      type: textOf(m.type),
      deprecated: hasDeprecatedJSDoc(m),
    });
    emitEventArgs(m.type, eventId, file);
  }
}

function emitEventArgs(type, eventId, file) {
  const variants = ts.isUnionTypeNode(type) ? type.types : [type];
  variants.forEach((variant, vi) => {
    const prefix = variants.length > 1 ? `${eventId}/v${vi}` : eventId;
    if (ts.isParenthesizedTypeNode(variant)) {
      variant = variant.type;
    }
    if (!ts.isTupleTypeNode(variant)) {
      addReview(file, lineOf(variant), "dts-event-args", "Event arguments are not a tuple type", textOf(variant), eventId);
      return;
    }
    variant.elements.forEach((el, i) => {
      const named = ts.isNamedTupleMember(el);
      const argName = named ? el.name.text : `arg${i}`;
      addEntry({
        id: `${prefix}/arg:${argName}`,
        kind: "dts.event_arg",
        file,
        line: lineOf(el),
        name: argName,
        position: i,
        type: textOf(named ? el.type : el),
        optional: named ? !!el.questionToken : ts.isOptionalTypeNode(el),
      });
      if (!named) {
        addReview(file, lineOf(el), "dts-event-arg-unnamed", "Unnamed event argument", textOf(el), eventId);
      }
    });
  });
}

function emitClass(stmt, file) {
  const className = stmt.name.text;
  dtsStats.classes++;
  const classId = `dts:class:${className}`;
  const h = heritage(stmt);
  addEntry({
    id: classId,
    kind: "dts.class",
    file,
    line: lineOf(stmt),
    name: className,
    extends: h.extends,
    implements: h.implements,
    type_params: stmt.typeParameters ? stmt.typeParameters.map(textOf) : [],
    deprecated: hasDeprecatedJSDoc(stmt),
  });
  for (const m of stmt.members) {
    const line = lineOf(m);
    const deprecated = hasDeprecatedJSDoc(m);
    const isStatic = !!(m.modifiers && m.modifiers.some((x) => x.kind === ts.SyntaxKind.StaticKeyword));
    const staticPrefix = isStatic ? "static:" : "";
    if (ts.isPropertyDeclaration(m)) {
      const name = propName(m.name);
      const id = `${classId}#prop:${staticPrefix}${name}`;
      addEntry({
        id,
        kind: "dts.property",
        file,
        line,
        class: className,
        name,
        type: m.type ? textOf(m.type) : "any",
        optional: !!m.questionToken,
        readonly: !!(m.modifiers && m.modifiers.some((x) => x.kind === ts.SyntaxKind.ReadonlyKeyword)),
        static: isStatic,
        deprecated,
        doc: jsDocComment(m),
      });
      for (const lit of typeLiteralsIn(m.type)) {
        emitTypeMembers(lit.node.members, `${id}${lit.suffix}`, { file, fieldKind: "dts.property_field" });
      }
    } else if (ts.isMethodDeclaration(m) || ts.isConstructorDeclaration(m)) {
      const name = ts.isConstructorDeclaration(m) ? "constructor" : propName(m.name);
      const params = m.parameters.map((p) => (ts.isIdentifier(p.name) ? p.name.text : textOf(p.name))).join(",");
      const id = uniqueId(`${classId}#method:${staticPrefix}${name}(${params})`);
      addEntry({
        id,
        kind: ts.isConstructorDeclaration(m) ? "dts.constructor" : "dts.method",
        file,
        line,
        class: className,
        name,
        signature: textOf(m),
        type_params: m.typeParameters ? m.typeParameters.map(textOf) : [],
        returns: m.type ? textOf(m.type) : null,
        static: isStatic,
        deprecated,
        doc: jsDocComment(m),
      });
      emitParams(m.parameters, id, file);
      // `on(event: "data", listener: ...)`: a literal event name declares an event of the class
      if (name === "on" && m.parameters.length && m.parameters[0].type && ts.isLiteralTypeNode(m.parameters[0].type)) {
        const event = m.parameters[0].type.literal.text;
        const eventId = `dts:event:${className}.${event}`;
        const listener = m.parameters[1];
        addEntry({
          id: eventId,
          kind: "dts.event",
          file,
          line,
          name: event,
          interface: null,
          emitted_by: [className],
          type: listener && listener.type ? textOf(listener.type) : "any",
          deprecated,
        });
        if (listener && listener.type && ts.isFunctionTypeNode(listener.type)) {
          listener.type.parameters.forEach((p, i) => {
            addEntry({
              id: `${eventId}/arg:${p.name.text}`,
              kind: "dts.event_arg",
              file,
              line: lineOf(p),
              name: p.name.text,
              position: i,
              type: p.type ? textOf(p.type) : "any",
              optional: !!p.questionToken,
            });
          });
        }
      }
    } else if (ts.isGetAccessorDeclaration(m) || ts.isSetAccessorDeclaration(m)) {
      const name = propName(m.name);
      const kindName = ts.isGetAccessorDeclaration(m) ? "get" : "set";
      addEntry({
        id: `${classId}#${kindName}:${staticPrefix}${name}`,
        kind: "dts.accessor",
        file,
        line,
        class: className,
        name,
        accessor: kindName,
        type: m.type ? textOf(m.type) : null,
        static: isStatic,
        deprecated,
        doc: jsDocComment(m),
      });
    } else if (ts.isIndexSignatureDeclaration(m)) {
      addEntry({ id: `${classId}#index`, kind: "dts.property", file, line, class: className, name: "[index]", type: textOf(m), static: false, deprecated });
    } else {
      addReview(file, line, "dts-unknown-class-member", `Unhandled class member kind ${ts.SyntaxKind[m.kind]}`, textOf(m), classId);
    }
  }
}

function emitInterface(stmt, file) {
  const name = stmt.name.text;
  dtsStats.interfaces++;
  const id = `dts:interface:${name}`;
  addEntry({
    id,
    kind: "dts.interface",
    file,
    line: lineOf(stmt),
    name,
    extends: heritage(stmt).extends,
    type_params: stmt.typeParameters ? stmt.typeParameters.map(textOf) : [],
    deprecated: hasDeprecatedJSDoc(stmt),
    doc: jsDocComment(stmt),
  });
  emitTypeMembers(stmt.members, id, { file, fieldKind: "dts.field" });
}

function emitTypeAlias(stmt, file) {
  const name = stmt.name.text;
  dtsStats.typeAliases++;
  const id = `dts:type:${name}`;
  const literals = literalMembersOfUnion(stmt.type);
  addEntry({
    id,
    kind: "dts.type",
    file,
    line: lineOf(stmt),
    name,
    type: textOf(stmt.type),
    type_params: stmt.typeParameters ? stmt.typeParameters.map(textOf) : [],
    deprecated: hasDeprecatedJSDoc(stmt),
    doc: jsDocComment(stmt),
  });
  if (literals) {
    for (const lit of literals) {
      addEntry({ id: `${id}=${lit}`, kind: "dts.type_literal", file, line: lineOf(stmt), name: lit, type: name });
    }
  }
  for (const lit of typeLiteralsIn(stmt.type)) {
    emitTypeMembers(lit.node.members, `${id}${lit.suffix}`, { file, fieldKind: "dts.type_field" });
  }
}

function extractIndexDts() {
  const file = path.join(SOURCE, "index.d.ts");
  const sf = parseFile(file, ts.ScriptKind.TS);
  const relFile = sf.__rel;
  for (const stmt of sf.statements) {
    if (ts.isImportDeclaration(stmt) || ts.isImportEqualsDeclaration(stmt)) {
      addEntry({ id: `dts:import:${textOf(stmt.moduleSpecifier || stmt.moduleReference)}`, kind: "dts.import", file: relFile, line: lineOf(stmt), text: textOf(stmt) });
    } else if (ts.isFunctionDeclaration(stmt)) {
      dtsStats.functions++;
      const params = stmt.parameters.map((p) => textOf(p.name)).join(",");
      const id = `dts:function:${stmt.name.text}(${params})`;
      addEntry({ id, kind: "dts.function", file: relFile, line: lineOf(stmt), name: stmt.name.text, signature: textOf(stmt), returns: stmt.type ? textOf(stmt.type) : null });
      emitParams(stmt.parameters, id, relFile);
    } else if (ts.isModuleDeclaration(stmt)) {
      const body = stmt.body;
      discoverEventInterfaces(body);
      for (const inner of body.statements) {
        if (ts.isClassDeclaration(inner)) {
          emitClass(inner, relFile);
        } else if (ts.isInterfaceDeclaration(inner)) {
          if (eventInterfaceOwners.has(inner.name.text)) {
            emitEventInterface(inner, relFile);
          } else {
            emitInterface(inner, relFile);
          }
        } else if (ts.isTypeAliasDeclaration(inner)) {
          emitTypeAlias(inner, relFile);
        } else if (ts.isVariableStatement(inner)) {
          for (const decl of inner.declarationList.declarations) {
            dtsStats.constants++;
            addEntry({
              id: `dts:const:${decl.name.text}`,
              kind: "dts.const",
              file: relFile,
              line: lineOf(decl),
              name: decl.name.text,
              type: decl.type ? textOf(decl.type) : null,
              deprecated: hasDeprecatedJSDoc(inner),
            });
          }
        } else {
          addReview(relFile, lineOf(inner), "dts-unknown-statement", `Unhandled namespace statement ${ts.SyntaxKind[inner.kind]}`, textOf(inner));
        }
      }
    } else if (ts.isExportAssignment(stmt)) {
      addEntry({ id: "dts:export-assignment", kind: "dts.export", file: relFile, line: lineOf(stmt), text: textOf(stmt) });
    } else {
      addReview(relFile, lineOf(stmt), "dts-unknown-statement", `Unhandled top-level statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
    }
  }
}

/** Values declared by lib/Constants.d.ts, keyed by dotted path, for the cross-check with Constants.js. */
const dtsConstantValues = new Map();

function extractConstantsDts() {
  const file = path.join(SOURCE, "lib", "Constants.d.ts");
  const sf = parseFile(file, ts.ScriptKind.TS);
  const relFile = sf.__rel;
  for (const stmt of sf.statements) {
    if (!ts.isInterfaceDeclaration(stmt)) {
      addReview(relFile, lineOf(stmt), "constants-dts-statement", `Unhandled statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
      continue;
    }
    const visit = (members, prefix) => {
      for (const m of members) {
        if (!ts.isPropertySignature(m)) {
          addReview(relFile, lineOf(m), "constants-dts-member", "Unhandled member", textOf(m));
          continue;
        }
        const name = propName(m.name);
        const key = prefix ? `${prefix}.${name}` : name;
        const deprecated = hasDeprecatedJSDoc(m);
        if (m.type && ts.isTypeLiteralNode(m.type)) {
          addEntry({ id: `dts:constants:${key}`, kind: "dts.constant", file: relFile, line: lineOf(m), name: key, type: "object", deprecated });
          visit(m.type.members, key);
        } else if (m.type && ts.isTupleTypeNode(m.type)) {
          const values = m.type.elements.map((e) => dtsLiteralValue(e));
          addEntry({ id: `dts:constants:${key}`, kind: "dts.constant", file: relFile, line: lineOf(m), name: key, type: "array", value: values, deprecated });
          dtsConstantValues.set(key, values);
        } else {
          const value = dtsLiteralValue(m.type);
          addEntry({ id: `dts:constants:${key}`, kind: "dts.constant", file: relFile, line: lineOf(m), name: key, type: m.type ? textOf(m.type) : "any", value, deprecated });
          dtsConstantValues.set(key, value);
        }
      }
    };
    visit(stmt.members, "");
  }
}

function dtsLiteralValue(typeNode) {
  if (!typeNode) {
    return undefined;
  }
  if (ts.isLiteralTypeNode(typeNode)) {
    const lit = typeNode.literal;
    if (ts.isStringLiteral(lit)) {
      return lit.text;
    }
    if (ts.isNumericLiteral(lit)) {
      return Number(lit.text);
    }
    if (ts.isBigIntLiteral(lit)) {
      return { bigint: BigInt(lit.text.slice(0, -1)).toString() };
    }
    if (ts.isPrefixUnaryExpression(lit) && lit.operator === ts.SyntaxKind.MinusToken && ts.isNumericLiteral(lit.operand)) {
      return -Number(lit.operand.text);
    }
    if (lit.kind === ts.SyntaxKind.TrueKeyword) {
      return true;
    }
    if (lit.kind === ts.SyntaxKind.FalseKeyword) {
      return false;
    }
    if (lit.kind === ts.SyntaxKind.NullKeyword) {
      return null;
    }
  }
  return { type: textOf(typeNode) };
}

// ===========================================================================
// Part 2: index.js and esm.mjs exports
// ===========================================================================

function extractExports() {
  const cjsFile = path.join(SOURCE, "index.js");
  const cjs = parseFile(cjsFile, ts.ScriptKind.JS);
  const cjsNames = [];
  for (const stmt of cjs.statements) {
    if (ts.isExpressionStatement(stmt) && ts.isBinaryExpression(stmt.expression) && stmt.expression.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const left = stmt.expression.left;
      const right = stmt.expression.right;
      if (ts.isPropertyAccessExpression(left) && ts.isIdentifier(left.expression) && left.expression.text === "Eris") {
        const name = left.name.text;
        cjsNames.push(name);
        addEntry({
          id: `export:cjs:${name}`,
          kind: "export.cjs",
          file: cjs.__rel,
          line: lineOf(stmt),
          name,
          value: textOf(right),
          deprecated: hasDeprecatedJSDoc(stmt),
        });
        continue;
      }
      if (textOf(left) === "module.exports") {
        addEntry({ id: "export:cjs:default", kind: "export.cjs", file: cjs.__rel, line: lineOf(stmt), name: "default", value: textOf(right), deprecated: false });
        continue;
      }
    }
    if (ts.isFunctionDeclaration(stmt)) {
      addEntry({ id: `export:cjs:function:${stmt.name.text}`, kind: "export.cjs", file: cjs.__rel, line: lineOf(stmt), name: stmt.name.text, value: textOf(stmt), deprecated: false });
      continue;
    }
    if (ts.isVariableStatement(stmt) || (ts.isExpressionStatement(stmt) && ts.isStringLiteral(stmt.expression))) {
      continue; // `const Client = require(...)` and "use strict"
    }
    addReview(cjs.__rel, lineOf(stmt), "export-statement", `Unhandled statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
  }

  const esmFile = path.join(SOURCE, "esm.mjs");
  const esm = parseFile(esmFile, ts.ScriptKind.JS);
  const esmNames = [];
  for (const stmt of esm.statements) {
    if (ts.isImportDeclaration(stmt)) {
      continue;
    }
    if (ts.isExportAssignment(stmt)) {
      addEntry({ id: "export:esm:default", kind: "export.esm", file: esm.__rel, line: lineOf(stmt), name: "default", value: textOf(stmt.expression) });
      continue;
    }
    if (ts.isVariableStatement(stmt) && stmt.modifiers && stmt.modifiers.some((m) => m.kind === ts.SyntaxKind.ExportKeyword)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isObjectBindingPattern(decl.name)) {
          for (const el of decl.name.elements) {
            const name = el.name.text;
            esmNames.push(name);
            addEntry({ id: `export:esm:${name}`, kind: "export.esm", file: esm.__rel, line: lineOf(el), name, value: `${textOf(decl.initializer)}.${el.propertyName ? textOf(el.propertyName) : name}` });
          }
        } else {
          esmNames.push(decl.name.text);
          addEntry({ id: `export:esm:${decl.name.text}`, kind: "export.esm", file: esm.__rel, line: lineOf(decl), name: decl.name.text, value: decl.initializer ? textOf(decl.initializer) : null });
        }
      }
      continue;
    }
    addReview(esm.__rel, lineOf(stmt), "export-statement", `Unhandled statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
  }
  for (const n of cjsNames) {
    if (!esmNames.includes(n)) {
      addReview(esm.__rel, 1, "export-missing-esm", `CommonJS export ${n} has no named ESM export`, n);
    }
  }
  for (const n of esmNames) {
    if (!cjsNames.includes(n)) {
      addReview(cjs.__rel, 1, "export-missing-cjs", `ESM export ${n} has no CommonJS export`, n);
    }
  }
}

// ===========================================================================
// Part 3: lib/Constants.js
// ===========================================================================

const constantValues = new Map(); // "Intents.guildMembers" -> value (JSON-safe)

class Unresolved {
  constructor(reason) {
    this.reason = reason;
  }
}

function jsonValue(v) {
  if (typeof v === "bigint") {
    return { bigint: v.toString() };
  }
  if (v === Infinity) {
    return { number: "Infinity" };
  }
  if (v === -Infinity) {
    return { number: "-Infinity" };
  }
  if (typeof v === "number" && Number.isNaN(v)) {
    return { number: "NaN" };
  }
  if (Array.isArray(v)) {
    return v.map(jsonValue);
  }
  if (v && typeof v === "object") {
    const out = {};
    for (const k of Object.keys(v)) {
      out[k] = jsonValue(v[k]);
    }
    return out;
  }
  if (typeof v === "function") {
    return { function: String(v) };
  }
  return v;
}

/**
 * Statically evaluates a constant expression of Constants.js. `env` resolves
 * `module.exports.X` and identifiers declared earlier in the file.
 */
function evalConst(node, env) {
  switch (node.kind) {
    case ts.SyntaxKind.NumericLiteral:
      return Number(node.text);
    case ts.SyntaxKind.BigIntLiteral:
      return BigInt(node.text.slice(0, -1));
    case ts.SyntaxKind.StringLiteral:
    case ts.SyntaxKind.NoSubstitutionTemplateLiteral:
      return node.text;
    case ts.SyntaxKind.TrueKeyword:
      return true;
    case ts.SyntaxKind.FalseKeyword:
      return false;
    case ts.SyntaxKind.NullKeyword:
      return null;
    case ts.SyntaxKind.ParenthesizedExpression:
      return evalConst(node.expression, env);
    case ts.SyntaxKind.PrefixUnaryExpression: {
      const v = evalConst(node.operand, env);
      if (v instanceof Unresolved) {
        return v;
      }
      switch (node.operator) {
        case ts.SyntaxKind.MinusToken: return -v;
        case ts.SyntaxKind.PlusToken: return +v;
        case ts.SyntaxKind.TildeToken: return ~v;
        case ts.SyntaxKind.ExclamationToken: return !v;
      }
      return new Unresolved(`prefix operator ${ts.SyntaxKind[node.operator]}`);
    }
    case ts.SyntaxKind.BinaryExpression: {
      const l = evalConst(node.left, env);
      if (l instanceof Unresolved) {
        return l;
      }
      const r = evalConst(node.right, env);
      if (r instanceof Unresolved) {
        return r;
      }
      switch (node.operatorToken.kind) {
        case ts.SyntaxKind.LessThanLessThanToken: return l << r;
        case ts.SyntaxKind.GreaterThanGreaterThanToken: return l >> r;
        case ts.SyntaxKind.BarToken: return l | r;
        case ts.SyntaxKind.AmpersandToken: return l & r;
        case ts.SyntaxKind.CaretToken: return l ^ r;
        case ts.SyntaxKind.PlusToken: return l + r;
        case ts.SyntaxKind.MinusToken: return l - r;
        case ts.SyntaxKind.AsteriskToken: return l * r;
        case ts.SyntaxKind.SlashToken: return l / r;
        case ts.SyntaxKind.AsteriskAsteriskToken: return l ** r;
      }
      return new Unresolved(`binary operator ${ts.SyntaxKind[node.operatorToken.kind]}`);
    }
    case ts.SyntaxKind.Identifier:
      if (node.text === "Infinity") {
        return Infinity;
      }
      if (node.text === "undefined") {
        return undefined;
      }
      if (env.locals.has(node.text)) {
        return env.locals.get(node.text);
      }
      return new Unresolved(`identifier ${node.text}`);
    case ts.SyntaxKind.PropertyAccessExpression: {
      const t = textOf(node);
      const chain = [];
      let cur = node;
      while (ts.isPropertyAccessExpression(cur)) {
        chain.unshift(cur.name.text);
        cur = cur.expression;
      }
      let base;
      if (ts.isIdentifier(cur) && cur.text === "module" && chain[0] === "exports") {
        chain.shift();
        base = env.exports;
      } else if (ts.isIdentifier(cur) && env.locals.has(cur.text)) {
        base = env.locals.get(cur.text);
      } else {
        return new Unresolved(`property access ${t}`);
      }
      for (const key of chain) {
        if (base === null || base === undefined || !(key in Object(base))) {
          return new Unresolved(`property access ${t}`);
        }
        base = base[key];
      }
      return base;
    }
    case ts.SyntaxKind.ObjectLiteralExpression: {
      const out = {};
      for (const p of node.properties) {
        if (ts.isPropertyAssignment(p)) {
          const v = evalConst(p.initializer, env);
          if (v instanceof Unresolved) {
            return v;
          }
          out[propName(p.name)] = v;
        } else if (ts.isSpreadAssignment(p)) {
          const v = evalConst(p.expression, env);
          if (v instanceof Unresolved) {
            return v;
          }
          Object.assign(out, v);
        } else if (ts.isShorthandPropertyAssignment(p)) {
          const v = evalConst(p.name, env);
          if (v instanceof Unresolved) {
            return v;
          }
          out[p.name.text] = v;
        } else {
          return new Unresolved(`object member ${ts.SyntaxKind[p.kind]}`);
        }
      }
      return out;
    }
    case ts.SyntaxKind.ArrayLiteralExpression: {
      const out = [];
      for (const el of node.elements) {
        if (ts.isSpreadElement(el)) {
          const v = evalConst(el.expression, env);
          if (v instanceof Unresolved) {
            return v;
          }
          out.push(...v);
        } else {
          const v = evalConst(el, env);
          if (v instanceof Unresolved) {
            return v;
          }
          out.push(v);
        }
      }
      return out;
    }
    case ts.SyntaxKind.TemplateExpression: {
      let s = node.head.text;
      for (const span of node.templateSpans) {
        const v = evalConst(span.expression, env);
        if (v instanceof Unresolved) {
          return v;
        }
        s += String(v) + span.literal.text;
      }
      return s;
    }
  }
  return new Unresolved(`expression kind ${ts.SyntaxKind[node.kind]}`);
}

function sameValue(a, b) {
  return JSON.stringify(jsonValue(a)) === JSON.stringify(jsonValue(b));
}

function extractConstantsJs() {
  const file = path.join(SOURCE, "lib", "Constants.js");
  const sf = parseFile(file, ts.ScriptKind.JS);
  const relFile = sf.__rel;

  // Runtime values, used to cross-check the static evaluation and to resolve what it cannot
  const sandbox = { module: { exports: {} }, require: () => { throw new Error("Constants.js must not require anything"); } };
  sandbox.exports = sandbox.module.exports;
  vm.runInNewContext(fs.readFileSync(file, "utf8"), sandbox, { filename: file });
  const runtime = sandbox.module.exports;

  const env = { exports: {}, locals: new Map() };
  const topLevel = [];
  const localMutations = [];
  for (const stmt of sf.statements) {
    if (ts.isExpressionStatement(stmt) && ts.isStringLiteral(stmt.expression)) {
      continue; // "use strict"
    }
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        const v = decl.initializer ? evalConst(decl.initializer, env) : undefined;
        if (v instanceof Unresolved) {
          addReview(relFile, lineOf(decl), "constant-local-unresolved", `Local ${textOf(decl.name)} could not be evaluated statically: ${v.reason}`, textOf(decl));
        } else {
          env.locals.set(textOf(decl.name), v);
        }
      }
      continue;
    }
    if (ts.isExpressionStatement(stmt) && ts.isBinaryExpression(stmt.expression) && stmt.expression.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const left = stmt.expression.left;
      const chain = [];
      let cur = left;
      while (ts.isPropertyAccessExpression(cur)) {
        chain.unshift(cur.name.text);
        cur = cur.expression;
      }
      if (ts.isIdentifier(cur) && env.locals.has(cur.text) && chain.length >= 1) {
        // Mutation of a local object before it is exported: `Intents.all = Intents.a | Intents.b`
        const value = evalConst(stmt.expression.right, env);
        const key = [cur.text].concat(chain).join(".");
        if (value instanceof Unresolved) {
          addReview(relFile, lineOf(stmt), "constant-local-unresolved", `${key} could not be evaluated statically: ${value.reason}`, textOf(stmt));
        } else {
          let target = env.locals.get(cur.text);
          for (let i = 0; i < chain.length - 1; ++i) {
            target = target[chain[i]];
          }
          target[chain[chain.length - 1]] = value;
          localMutations.push({ key, node: stmt, value });
        }
        continue;
      }
      if (ts.isIdentifier(cur) && cur.text === "module" && chain[0] === "exports" && chain.length >= 2) {
        chain.shift();
        const key = chain.join(".");
        let value = evalConst(stmt.expression.right, env);
        let runtimeValue = runtime;
        for (const k of chain) {
          runtimeValue = runtimeValue[k];
        }
        if (value instanceof Unresolved) {
          addReview(relFile, lineOf(stmt), "constant-unresolved", `${key} could not be evaluated statically (${value.reason}); the inventory uses the runtime value`, textOf(stmt.expression.right), `const:${key}`);
          value = runtimeValue;
        } else if (!sameValue(value, runtimeValue)) {
          addReview(relFile, lineOf(stmt), "constant-mismatch", `${key}: static value differs from the runtime value`, textOf(stmt), `const:${key}`);
          value = runtimeValue;
        }
        // Assign into the static env
        let target = env.exports;
        for (let i = 0; i < chain.length - 1; ++i) {
          target = target[chain[i]];
        }
        target[chain[chain.length - 1]] = value;
        if (chain.length === 1) {
          topLevel.push({ key, node: stmt, value });
        } else {
          // Late assignment into an existing constant object (e.g. computed aggregate)
          topLevel.push({ key, node: stmt, value, late: true });
        }
        continue;
      }
    }
    addReview(relFile, lineOf(stmt), "constant-statement", `Unhandled statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
  }

  // Deprecated keys: JSDoc @deprecated on object literal properties
  const deprecatedKeys = new Set();
  const propLines = new Map();
  function collectObjectProps(objNode, prefix) {
    for (const p of objNode.properties) {
      const name = ts.isPropertyAssignment(p) || ts.isShorthandPropertyAssignment(p) ? propName(p.name) : null;
      if (!name) {
        continue;
      }
      const key = `${prefix}.${name}`;
      propLines.set(key, lineOf(p));
      if (hasDeprecatedJSDoc(p)) {
        deprecatedKeys.add(key);
      }
      if (ts.isPropertyAssignment(p) && ts.isObjectLiteralExpression(p.initializer)) {
        collectObjectProps(p.initializer, key);
      }
    }
  }
  for (const t of topLevel) {
    const right = t.node.expression.right;
    if (ts.isObjectLiteralExpression(right)) {
      collectObjectProps(right, t.key);
    }
    if (hasDeprecatedJSDoc(t.node)) {
      deprecatedKeys.add(t.key);
    }
  }

  let topCount = 0;
  const emitValue = (key, value, line, isTop) => {
    const jv = jsonValue(value);
    const valueKind = Array.isArray(value) ? "array" : value === null ? "null" : typeof value;
    const deprecated = deprecatedKeys.has(key);
    if (valueKind === "object") {
      addEntry({ id: `const:${key}`, kind: isTop ? "const.group" : "const.object", file: relFile, line, name: key, value_kind: "object", keys: Object.keys(value), deprecated });
      for (const k of Object.keys(value)) {
        emitValue(`${key}.${k}`, value[k], propLines.get(`${key}.${k}`) || line, false);
      }
    } else if (valueKind === "array") {
      addEntry({ id: `const:${key}`, kind: isTop ? "const.group" : "const.array", file: relFile, line, name: key, value_kind: "array", length: value.length, value: jv, deprecated });
      value.forEach((v, i) => {
        const vk = typeof v === "string" ? JSON.stringify(v) : String(i);
        addEntry({ id: `const:${key}[${vk}]`, kind: "const.element", file: relFile, line, name: key, index: i, value: jsonValue(v), deprecated });
      });
    } else {
      addEntry({ id: `const:${key}`, kind: isTop ? "const.scalar" : "const.value", file: relFile, line, name: key, value_kind: valueKind, value: jv, deprecated });
    }
    constantValues.set(key, value);
  };
  for (const t of topLevel) {
    if (t.late) {
      // value already part of its parent object: emitted when the parent is emitted below if parent is later; record a marker entry
      continue;
    }
  }
  // Emit from the final runtime-equivalent state so late assignments are included
  for (const t of topLevel) {
    if (t.late) {
      continue;
    }
    topCount++;
    emitValue(t.key, env.exports[t.key], lineOf(t.node), true);
  }
  for (const m of localMutations) {
    addEntry({ id: `const-assign:${m.key}`, kind: "const.late_assignment", file: relFile, line: lineOf(m.node), name: m.key, value: jsonValue(m.value), text: truncate(textOf(m.node), 300) });
  }
  for (const t of topLevel) {
    if (t.late) {
      addEntry({ id: `const-assign:${t.key}`, kind: "const.late_assignment", file: relFile, line: lineOf(t.node), name: t.key, value: jsonValue(t.value), text: truncate(textOf(t.node), 300) });
    }
  }
  // Every runtime key must have been emitted
  const runtimeKeys = Object.keys(runtime);
  for (const k of runtimeKeys) {
    if (!entryIds.has(`const:${k}`)) {
      addReview(relFile, 1, "constant-missing", `Runtime constant ${k} was not found statically`, k);
    }
  }
  // Cross-check with lib/Constants.d.ts
  for (const [key, dtsValue] of dtsConstantValues) {
    if (!constantValues.has(key)) {
      addReview("lib/Constants.d.ts", 1, "constant-dts-only", `Constants.d.ts declares ${key}, absent from Constants.js`, key, `dts:constants:${key}`);
      continue;
    }
    if (dtsValue && typeof dtsValue === "object" && !Array.isArray(dtsValue) && dtsValue.type) {
      continue; // non-literal type (e.g. number), nothing to compare
    }
    const jsValue = jsonValue(constantValues.get(key));
    if (JSON.stringify(dtsValue) !== JSON.stringify(jsValue)) {
      addReview("lib/Constants.d.ts", 1, "constant-dts-mismatch", `Constants.d.ts value of ${key} (${JSON.stringify(dtsValue)}) differs from Constants.js (${JSON.stringify(jsValue)})`, key, `const:${key}`);
    }
  }
  for (const key of constantValues.keys()) {
    const v = constantValues.get(key);
    if (v !== null && typeof v === "object" && !Array.isArray(v)) {
      continue;
    }
    if (!dtsConstantValues.has(key) && !entryIds.has(`dts:constants:${key}`)) {
      addReview("lib/Constants.d.ts", 1, "constant-js-only", `Constants.js defines ${key}, absent from Constants.d.ts`, key, `const:${key}`);
    }
  }
  return topCount;
}

// ===========================================================================
// Part 4: lib/rest/Endpoints.js
// ===========================================================================

let endpointCount = 0;
const endpointNames = new Set();

function extractEndpoints() {
  const file = path.join(SOURCE, "lib", "rest", "Endpoints.js");
  const sf = parseFile(file, ts.ScriptKind.JS);
  const relFile = sf.__rel;
  const env = { exports: {}, locals: new Map() };
  for (const stmt of sf.statements) {
    if (ts.isExpressionStatement(stmt) && ts.isStringLiteral(stmt.expression)) {
      continue;
    }
    if (ts.isVariableStatement(stmt)) {
      // const { REST_VERSION } = require("../Constants");
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isObjectBindingPattern(decl.name)) {
          for (const el of decl.name.elements) {
            const key = el.propertyName ? textOf(el.propertyName) : el.name.text;
            if (constantValues.has(key)) {
              env.locals.set(el.name.text, constantValues.get(key));
            } else {
              addReview(relFile, lineOf(el), "endpoint-local", `Unresolved import ${key}`, textOf(decl));
            }
          }
        }
      }
      continue;
    }
    if (ts.isExpressionStatement(stmt) && ts.isBinaryExpression(stmt.expression) && textOf(stmt.expression.left).startsWith("module.exports.")) {
      const name = stmt.expression.left.name.text;
      const right = stmt.expression.right;
      const line = lineOf(stmt);
      endpointNames.add(name);
      if (ts.isArrowFunction(right) || ts.isFunctionExpression(right)) {
        endpointCount++;
        const params = right.parameters.map((p) => p.name.text);
        let template = null;
        const body = right.body;
        if (ts.isTemplateExpression(body)) {
          template = body.head.text;
          for (const span of body.templateSpans) {
            if (ts.isIdentifier(span.expression) && params.includes(span.expression.text)) {
              template += `{${span.expression.text}}` + span.literal.text;
            } else {
              template += "${" + textOf(span.expression) + "}" + span.literal.text;
              addReview(relFile, line, "endpoint-expression", `Endpoint ${name} interpolates a non-parameter expression`, textOf(span.expression), `endpoint:${name}`);
            }
          }
        } else if (ts.isNoSubstitutionTemplateLiteral(body) || ts.isStringLiteral(body)) {
          template = body.text;
        } else {
          addReview(relFile, line, "endpoint-body", `Endpoint ${name} has a non-template body`, textOf(body), `endpoint:${name}`);
        }
        addEntry({
          id: `endpoint:${name}`,
          kind: "endpoint",
          file: relFile,
          line,
          name,
          params,
          template,
          cdn: posLine(sf, stmt.pos) > cdnSectionLine(sf) && posLine(sf, stmt.pos) < clientSectionLine(sf),
          client_url: posLine(sf, stmt.pos) > clientSectionLine(sf),
        });
      } else {
        const v = evalConst(right, env);
        if (v instanceof Unresolved) {
          addReview(relFile, line, "endpoint-constant", `Endpoint constant ${name} could not be evaluated`, textOf(right), `endpoint:${name}`);
        }
        endpointCount++;
        addEntry({
          id: `endpoint:${name}`,
          kind: "endpoint",
          file: relFile,
          line,
          name,
          params: [],
          template: v instanceof Unresolved ? textOf(right) : v,
          constant: true,
          cdn: false,
          client_url: false,
        });
      }
      continue;
    }
    addReview(relFile, lineOf(stmt), "endpoint-statement", `Unhandled statement ${ts.SyntaxKind[stmt.kind]}`, textOf(stmt));
  }
}

let cachedCdnLine = null;
let cachedClientLine = null;
function sectionLines(sf) {
  if (cachedCdnLine !== null) {
    return;
  }
  // Section comments "// CDN Endpoints" and "// Client Endpoints" (comment ranges from the scanner, not text search)
  cachedCdnLine = Infinity;
  cachedClientLine = Infinity;
  for (const c of allComments(sf)) {
    const t = sf.text.slice(c.pos, c.end);
    if (c.kind === ts.SyntaxKind.SingleLineCommentTrivia) {
      const body = t.slice(2).trim();
      if (body === "CDN Endpoints") {
        cachedCdnLine = posLine(sf, c.pos);
      } else if (body === "Client Endpoints") {
        cachedClientLine = posLine(sf, c.pos);
      }
    }
  }
}
function cdnSectionLine(sf) {
  sectionLines(sf);
  return cachedCdnLine;
}
function clientSectionLine(sf) {
  sectionLines(sf);
  return cachedClientLine;
}

/** Every comment of a file, gathered from the leading and trailing trivia of every token. */
function allComments(sf) {
  if (sf.__comments) {
    return sf.__comments;
  }
  const seen = new Map();
  const text = sf.text;
  function collect(ranges) {
    if (!ranges) {
      return;
    }
    for (const r of ranges) {
      if (!seen.has(r.pos)) {
        seen.set(r.pos, r);
      }
    }
  }
  function visit(node) {
    collect(ts.getLeadingCommentRanges(text, node.pos));
    collect(ts.getTrailingCommentRanges(text, node.end));
    if (node.kind === ts.SyntaxKind.JSDoc || ts.isJSDoc && ts.isJSDoc(node)) {
      return;
    }
    for (const child of node.getChildren(sf)) {
      visit(child);
    }
  }
  visit(sf);
  sf.__comments = [...seen.values()].sort((a, b) => a.pos - b.pos);
  return sf.__comments;
}

// ===========================================================================
// Part 5: every file of lib/
// ===========================================================================

const libStats = {
  files: 0,
  functions: 0,
  byKind: Object.create(null),
  jsdocArg: 0,
  jsdocProp: 0,
  jsdocEvent: 0,
  jsdocEventByOwner: Object.create(null),
};

const CALLBACK_REGISTRARS = new Set(["on", "once", "addListener", "prependListener", "prependOnceListener", "removeListener", "off", "addEventListener", "removeEventListener"]);
const ARRAY_METHODS = new Set(["map", "filter", "find", "findIndex", "some", "every", "sort", "reduce", "forEach", "flatMap", "findLast", "includes"]);

function isFunctionLike(node) {
  return ts.isFunctionDeclaration(node) || ts.isFunctionExpression(node) || ts.isArrowFunction(node) || ts.isMethodDeclaration(node) || ts.isConstructorDeclaration(node) || ts.isGetAccessorDeclaration(node) || ts.isSetAccessorDeclaration(node);
}

function calleeName(expr) {
  if (ts.isIdentifier(expr)) {
    return expr.text;
  }
  if (ts.isPropertyAccessExpression(expr)) {
    return expr.name.text;
  }
  return textOf(expr);
}

function memberChain(node) {
  // `a.b.c` -> { root: a-node, path: ["b","c"], dynamic: false }
  const path = [];
  let cur = node;
  let dynamic = false;
  while (true) {
    if (ts.isPropertyAccessExpression(cur)) {
      path.unshift(cur.name.text);
      cur = cur.expression;
    } else if (ts.isElementAccessExpression(cur)) {
      const arg = cur.argumentExpression;
      if (ts.isStringLiteral(arg) || ts.isNoSubstitutionTemplateLiteral(arg)) {
        path.unshift(arg.text);
      } else if (ts.isNumericLiteral(arg)) {
        path.unshift("[]");
      } else {
        path.unshift("[" + textOf(arg) + "]");
        dynamic = true;
      }
      cur = cur.expression;
    } else if (ts.isNonNullExpression(cur) || ts.isParenthesizedExpression(cur)) {
      cur = cur.expression;
    } else {
      break;
    }
  }
  return { root: cur, path, dynamic };
}

function isOutermostChain(node) {
  const p = node.parent;
  return !((ts.isPropertyAccessExpression(p) || ts.isElementAccessExpression(p)) && p.expression === node);
}

function bindingNames(nameNode, out, prefix) {
  if (ts.isIdentifier(nameNode)) {
    out.push({ name: nameNode.text, path: prefix });
  } else if (ts.isObjectBindingPattern(nameNode)) {
    for (const el of nameNode.elements) {
      const key = el.propertyName ? propName(el.propertyName) : (ts.isIdentifier(el.name) ? el.name.text : null);
      bindingNames(el.name, out, prefix.concat(key === null ? [] : [key]));
    }
  } else if (ts.isArrayBindingPattern(nameNode)) {
    nameNode.elements.forEach((el) => {
      if (!ts.isOmittedExpression(el)) {
        bindingNames(el.name, out, prefix.concat(["[]"]));
      }
    });
  }
  return out;
}

function classNameOf(node) {
  if (node.name) {
    return node.name.text;
  }
  const p = node.parent;
  if (ts.isVariableDeclaration(p) && ts.isIdentifier(p.name)) {
    return p.name.text;
  }
  if (ts.isBinaryExpression(p)) {
    return textOf(p.left).split(".").pop(); // property name of an assignment target, already isolated by the AST
  }
  return "AnonymousClass";
}

function describeFunction(node, scope, sf) {
  // Returns { id, kind, descriptor } for a function-like node.
  const file = sf.__rel;
  const prefix = `js:${file}#`;
  const parent = node.parent;
  const cls = scope.className;
  if (ts.isConstructorDeclaration(node)) {
    return { local: `${cls}.constructor`, kind: "constructor", named: true };
  }
  if (ts.isMethodDeclaration(node) || ts.isGetAccessorDeclaration(node) || ts.isSetAccessorDeclaration(node)) {
    const isStatic = !!(node.modifiers && node.modifiers.some((m) => m.kind === ts.SyntaxKind.StaticKeyword));
    const name = propName(node.name);
    const k = ts.isGetAccessorDeclaration(node) ? "get:" : ts.isSetAccessorDeclaration(node) ? "set:" : "";
    if (ts.isClassLike(parent)) {
      return { local: `${cls}.${isStatic ? "static:" : ""}${k}${name}`, kind: ts.isMethodDeclaration(node) ? (isStatic ? "static_method" : "method") : (k === "get:" ? "getter" : "setter"), named: true };
    }
    // object literal method
    return { nested: `prop:${k}${name}`, kind: "object_method", named: true };
  }
  if (ts.isFunctionDeclaration(node)) {
    const name = node.name ? node.name.text : "anonymous";
    return scope.fnId ? { nested: `fn:${name}`, kind: "nested_function", named: true } : { local: name, kind: "function", named: true };
  }
  // FunctionExpression / ArrowFunction
  if (ts.isPropertyDeclaration(parent) && ts.isClassLike(parent.parent)) {
    return { local: `${cls}.${propName(parent.name)}`, kind: "class_field_function", named: true };
  }
  if (ts.isVariableDeclaration(parent) && ts.isIdentifier(parent.name)) {
    return scope.fnId ? { nested: `var:${parent.name.text}`, kind: "nested_function", named: true } : { local: parent.name.text, kind: "function", named: true };
  }
  if (ts.isPropertyAssignment(parent)) {
    return { nested: `prop:${propName(parent.name)}`, kind: scope.fnId ? "object_function" : "object_function", named: true, topObject: !scope.fnId };
  }
  if (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && parent.right === node) {
    const target = textOf(parent.left);
    if (!scope.fnId) {
      const chain = memberChain(parent.left);
      if (ts.isIdentifier(chain.root) && chain.root.text === "module" && chain.path[0] === "exports") {
        return { local: chain.path.length > 1 ? `exports.${chain.path.slice(1).join(".")}` : "exports", kind: "function", named: true };
      }
      if (chain.path.includes("prototype")) {
        return { local: `${textOf(chain.root)}.${chain.path.filter((p) => p !== "prototype").join(".")}`, kind: "method", named: true };
      }
      return { local: target, kind: "function", named: true };
    }
    return { nested: `assign:${target}`, kind: "callback", named: false };
  }
  if (ts.isCallExpression(parent) && parent.arguments.includes(node)) {
    const callee = parent.expression;
    const name = calleeName(callee);
    if (ts.isPropertyAccessExpression(callee) && CALLBACK_REGISTRARS.has(name) && parent.arguments.length > 1 && (ts.isStringLiteral(parent.arguments[0]) || ts.isNoSubstitutionTemplateLiteral(parent.arguments[0]))) {
      return { nested: `${name}:${parent.arguments[0].text}`, kind: "event_handler", named: false };
    }
    if (name === "setTimeout" || name === "setInterval" || name === "setImmediate" || name === "nextTick") {
      return { nested: name, kind: "timer", named: false };
    }
    return { nested: `call:${name}`, kind: ARRAY_METHODS.has(name) ? "array_callback" : "callback", named: false };
  }
  if (ts.isNewExpression(parent) && parent.arguments && parent.arguments.includes(node)) {
    return { nested: `new:${calleeName(parent.expression)}`, kind: "callback", named: false };
  }
  if (ts.isReturnStatement(parent)) {
    return { nested: "return", kind: "callback", named: false };
  }
  if (ts.isParenthesizedExpression(parent) && ts.isCallExpression(parent.parent) && parent.parent.expression === parent) {
    return { nested: "iife", kind: "callback", named: false };
  }
  if (ts.isConditionalExpression(parent) || ts.isBinaryExpression(parent)) {
    return { nested: "expr", kind: "callback", named: false };
  }
  return { nested: "anon", kind: "callback", named: false };
}

/**
 * Per-function analysis record, filled while walking its body.
 */
function newFnRecord(entry) {
  return {
    entry,
    emits: [],
    restCalls: [],
    clientCalls: new Set(),
    deprecations: new Set(),
    throws: [],
    timers: [],
    requires: [],
  };
}

const optionEntries = new Map(); // id -> entry (aggregated option)
const paramEntries = new Map(); // id -> entry (aggregated parameter field access)
const emitByEvent = new Map();

function optionOwnerFor(rootText, className) {
  // rootText is the expression before `.options`
  if (rootText === "this") {
    return className;
  }
  const last = rootText.split(".").pop(); // last property name of a member chain already isolated by the AST
  if (last === "client" || last === "_client") {
    return "Client";
  }
  return null;
}

const OPTION_CONTAINERS = new Set(["options", "commandOptions"]);

/** `prefix.[i]` -> `prefix.[]`; a trailing `.length` is a read of the parent value. */
function normalizePath(p) {
  const out = p.map((seg) => (seg.startsWith("[") && seg.endsWith("]") ? "[]" : seg));
  while (out.length > 1 && out[out.length - 1] === "length") {
    out.pop();
  }
  return out;
}

function recordOption(owner, optPath, site) {
  // owner is "<Class>.<container>", e.g. "Client.options" or "CommandClient.commandOptions"
  optPath = normalizePath(optPath);
  const id = `${site.idPrefix || "option"}:${owner}.${optPath.join(".")}`;
  let e = optionEntries.get(id);
  if (!e) {
    e = { id, kind: site.idPrefix === "field-default" ? "js.field_default" : "option", owner, name: optPath.join("."), file: site.file, line: site.line, defaults: [], sites: [], access: [] };
    optionEntries.set(id, e);
  }
  if (site.default !== undefined) {
    e.defaults.push({ value: site.default, file: site.file, line: site.line, via: site.via });
  }
  if (!e.access.includes(site.access)) {
    e.access.push(site.access);
  }
  e.sites.push(`${site.fn}@${site.line}`);
}

function recordParamAccess(fnId, paramName, accessPath, site) {
  accessPath = normalizePath(accessPath);
  if (!accessPath.length) {
    return;
  }
  const id = `param:${fnId}/${[paramName].concat(accessPath).join(".")}`;
  let e = paramEntries.get(id);
  if (!e) {
    e = { id, kind: "js.param_access", function: fnId, param: paramName, path: accessPath.join("."), file: site.file, line: site.line, access: [], defaults: [], lines: [] };
    paramEntries.set(id, e);
  }
  if (!e.access.includes(site.access)) {
    e.access.push(site.access);
  }
  if (site.default !== undefined) {
    e.defaults.push(site.default);
  }
  if (!e.lines.includes(site.line)) {
    e.lines.push(site.line);
  }
}

function accessKind(node) {
  // node is the outermost chain node
  const p = node.parent;
  if (ts.isBinaryExpression(p) && p.left === node && isAssignmentOperator(p.operatorToken.kind)) {
    return "write";
  }
  if (ts.isDeleteExpression(p)) {
    return "delete";
  }
  if ((ts.isPrefixUnaryExpression(p) || ts.isPostfixUnaryExpression(p)) && (p.operator === ts.SyntaxKind.PlusPlusToken || p.operator === ts.SyntaxKind.MinusMinusToken)) {
    return "write";
  }
  if (ts.isCallExpression(p) && p.expression === node) {
    return "call";
  }
  return "read";
}

function isAssignmentOperator(kind) {
  return kind >= ts.SyntaxKind.FirstAssignment && kind <= ts.SyntaxKind.LastAssignment;
}

function defaultAt(node) {
  // `x || d`, `x ?? d`, `x !== undefined ? x : d`, `x === undefined ? d : x`, `typeof x === ... ? x : d`
  const p = node.parent;
  if (ts.isBinaryExpression(p) && p.left === node && (p.operatorToken.kind === ts.SyntaxKind.BarBarToken || p.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken)) {
    return { value: textOf(p.right), via: p.operatorToken.kind === ts.SyntaxKind.BarBarToken ? "||" : "??" };
  }
  if (ts.isBinaryExpression(p) && (p.operatorToken.kind === ts.SyntaxKind.BarBarEqualsToken || p.operatorToken.kind === ts.SyntaxKind.QuestionQuestionEqualsToken) && p.left === node) {
    return { value: textOf(p.right), via: textOf(p.operatorToken) };
  }
  // Conditional: find the enclosing conditional whose condition compares this chain
  let cond = p;
  if (ts.isBinaryExpression(p) && [ts.SyntaxKind.EqualsEqualsEqualsToken, ts.SyntaxKind.ExclamationEqualsEqualsToken, ts.SyntaxKind.EqualsEqualsToken, ts.SyntaxKind.ExclamationEqualsToken].includes(p.operatorToken.kind)) {
    cond = p.parent;
    if (ts.isConditionalExpression(cond) && cond.condition === p) {
      const other = p.left === node ? p.right : p.left;
      if (other.kind === ts.SyntaxKind.UndefinedKeyword || (ts.isIdentifier(other) && other.text === "undefined") || other.kind === ts.SyntaxKind.NullKeyword) {
        const negated = p.operatorToken.kind === ts.SyntaxKind.ExclamationEqualsEqualsToken || p.operatorToken.kind === ts.SyntaxKind.ExclamationEqualsToken;
        return { value: textOf(negated ? cond.whenFalse : cond.whenTrue), via: "?:" };
      }
    }
  }
  return undefined;
}

function extractLibFile(file) {
  const sf = parseFile(file, ts.ScriptKind.JS);
  const relFile = sf.__rel;
  libStats.files++;
  const fnRecords = new Map(); // node -> record
  const fnByNode = new Map();
  const classDocs = [];

  // --- Pass A: function-like nodes, classes, and naming
  const counters = new Map();
  function nextOrdinal(parentId, desc) {
    const key = `${parentId}|${desc}`;
    const n = (counters.get(key) || 0) + 1;
    counters.set(key, n);
    return n;
  }

  function walk(node, scope) {
    if (ts.isClassDeclaration(node) || ts.isClassExpression(node)) {
      const className = classNameOf(node);
      const classId = `js:${relFile}#${className}`;
      if (!entryIds.has(classId)) {
        const h = heritage(node);
        addEntry({ id: classId, kind: "js.class", file: relFile, line: lineOf(node, sf), end_line: endLineOf(node, sf), name: className, extends: h.extends });
        classDocs.push({ node, classId });
      }
      ts.forEachChild(node, (c) => walk(c, { fnId: scope.fnId, className, file: relFile, objectPath: null }));
      return;
    }
    if (isFunctionLike(node)) {
      const d = describeFunction(node, scope, sf);
      if (relFile === "lib/rest/Endpoints.js" && !scope.fnId && d.local && d.local.startsWith("exports.")) {
        return; // inventoried as an `endpoint` entry
      }
      let id;
      if (d.local) {
        id = `js:${relFile}#${d.local}`;
        if (entryIds.has(id)) {
          id = uniqueId(id);
        }
      } else {
        const parentId = scope.fnId || `js:${relFile}#${scope.objectPath || "<top>"}`;
        const base = `${parentId}/${d.nested}`;
        if (d.named) {
          id = entryIds.has(base) ? uniqueId(base) : base;
        } else {
          id = `${base}#${nextOrdinal(parentId, d.nested)}`;
        }
      }
      const params = node.parameters.map((p) => ({
        name: ts.isIdentifier(p.name) ? p.name.text : textOf(p.name),
        default: p.initializer ? textOf(p.initializer) : null,
        rest: !!p.dotDotDotToken,
      }));
      const isAsync = !!(node.modifiers && node.modifiers.some((m) => m.kind === ts.SyntaxKind.AsyncKeyword));
      const entry = addEntry({
        id,
        kind: "js.function",
        fn_kind: d.kind,
        file: relFile,
        line: lineOf(node, sf),
        end_line: endLineOf(node, sf),
        class: scope.className || null,
        parent: scope.fnId || null,
        params,
        async: isAsync,
        generator: !!node.asteriskToken,
        inline_expression: ts.isArrowFunction(node) && !ts.isBlock(node.body),
        statements: node.body && ts.isBlock(node.body) ? node.body.statements.length : (node.body ? 1 : 0),
      });
      libStats.functions++;
      libStats.byKind[d.kind] = (libStats.byKind[d.kind] || 0) + 1;
      const record = newFnRecord(entry);
      fnRecords.set(node, record);
      fnByNode.set(node, id);
      ts.forEachChild(node, (c) => walk(c, { fnId: id, className: scope.className, file: relFile, objectPath: null }));
      return;
    }
    // Top-level object literal assigned to module.exports.X / const X: name its function properties after it
    if (!scope.fnId && ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isObjectLiteralExpression(node.right)) {
      const chain = memberChain(node.left);
      const name = ts.isIdentifier(chain.root) && chain.root.text === "module" && chain.path[0] === "exports" ? ["exports"].concat(chain.path.slice(1)).join(".") : textOf(node.left);
      ts.forEachChild(node, (c) => walk(c, Object.assign({}, scope, { objectPath: name })));
      return;
    }
    if (!scope.fnId && ts.isVariableDeclaration(node) && node.initializer && ts.isObjectLiteralExpression(node.initializer) && ts.isIdentifier(node.name)) {
      ts.forEachChild(node, (c) => walk(c, Object.assign({}, scope, { objectPath: node.name.text })));
      return;
    }
    ts.forEachChild(node, (c) => walk(c, scope));
  }
  walk(sf, { fnId: null, className: null, file: relFile, objectPath: null });

  function enclosingFn(node) {
    let cur = node.parent;
    while (cur) {
      if (fnRecords.has(cur)) {
        return cur;
      }
      cur = cur.parent;
    }
    return null;
  }
  function enclosingClassName(node) {
    let cur = node.parent;
    while (cur) {
      if (ts.isClassDeclaration(cur) || ts.isClassExpression(cur)) {
        return classNameOf(cur);
      }
      cur = cur.parent;
    }
    return null;
  }

  // Scope resolution for parameter tracking: identifier -> { fnNode, param, basePath }
  function lookupBinding(identNode) {
    const name = identNode.text;
    let cur = identNode.parent;
    while (cur) {
      if (fnRecords.has(cur)) {
        for (const p of cur.parameters) {
          for (const b of bindingNames(p.name, [], [])) {
            if (b.name === name) {
              const paramRoot = ts.isIdentifier(p.name) ? p.name.text : `{${p.parameters ? "" : ""}${cur.parameters.indexOf(p)}}`;
              return { fnNode: cur, param: ts.isIdentifier(p.name) ? p.name.text : `$${cur.parameters.indexOf(p)}`, basePath: b.path, isParam: true, paramRoot };
            }
          }
        }
      }
      // Local aliases: `const d = packet.d` or `const { x } = options` declared in a block/function body
      if (ts.isBlock(cur) || ts.isSourceFile(cur) || ts.isCaseClause(cur)) {
        const stmts = cur.statements;
        for (const s of stmts) {
          if (!ts.isVariableStatement(s)) {
            continue;
          }
          for (const decl of s.declarationList.declarations) {
            const names = bindingNames(decl.name, [], []);
            const hit = names.find((b) => b.name === name);
            if (!hit) {
              continue;
            }
            if (decl.initializer) {
              const init = skipParens(decl.initializer);
              if (ts.isIdentifier(init) || ts.isPropertyAccessExpression(init) || ts.isElementAccessExpression(init)) {
                const chain = memberChain(init);
                if (ts.isIdentifier(chain.root) && !chain.dynamic) {
                  const outer = lookupBinding(chain.root);
                  if (outer && outer.isParam) {
                    return Object.assign({}, outer, { basePath: outer.basePath.concat(chain.path).concat(hit.path), viaAlias: name });
                  }
                }
              }
            }
            return { local: true };
          }
        }
      }
      cur = cur.parent;
    }
    return null;
  }

  function skipParens(n) {
    while (ts.isParenthesizedExpression(n) || ts.isAsExpression && ts.isAsExpression(n)) {
      n = n.expression;
    }
    return n;
  }

  // --- Pass B: analysis of each node inside functions
  function analyze(node) {
    const fnNode = enclosingFn(node);
    const record = fnNode ? fnRecords.get(fnNode) : null;
    const fnId = record ? record.entry.id : `js:${relFile}#<top>`;
    const line = lineOf(node, sf);

    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      const name = calleeName(callee);
      // emit("event", ...)
      if (ts.isPropertyAccessExpression(callee) && name === "emit" && node.arguments.length) {
        const first = node.arguments[0];
        const emitter = textOf(callee.expression);
        let names = null;
        if (ts.isStringLiteral(first) || ts.isNoSubstitutionTemplateLiteral(first)) {
          names = [first.text];
        } else if (ts.isConditionalExpression(first) && (ts.isStringLiteral(first.whenTrue) || ts.isNoSubstitutionTemplateLiteral(first.whenTrue)) && (ts.isStringLiteral(first.whenFalse) || ts.isNoSubstitutionTemplateLiteral(first.whenFalse))) {
          names = [first.whenTrue.text, first.whenFalse.text];
        }
        if (!names) {
          addReview(relFile, line, "emit-dynamic", "emit() with an event name that is not a literal", textOf(node), fnId);
        } else {
          for (const ev of names) {
            const eid = `emit:${fnId}!${ev}#${(record ? record.emits.filter((x) => x.event === ev).length : 0) + 1}`;
            const e = { event: ev, emitter, args: node.arguments.slice(1).map((a) => truncate(textOf(a), 120)), line };
            if (record) {
              record.emits.push(e);
            }
            addEntry({ id: eid, kind: "js.emit", file: relFile, line, function: fnId, event: ev, emitter, args: e.args });
            if (!emitByEvent.has(ev)) {
              emitByEvent.set(ev, []);
            }
            emitByEvent.get(ev).push(eid);
          }
        }
      }
      // REST: <...>.requestHandler.request(method, url, auth, body, file)
      if (ts.isPropertyAccessExpression(callee) && name === "request" && (textOf(callee.expression).endsWith("requestHandler") || (relFile === "lib/rest/RequestHandler.js" && textOf(callee.expression) === "this"))) {
        extractRestCall(node, record, fnId, relFile, line);
      }
      // Calls delegating to the client: this._client.X(...), this.client.X(...)
      if (ts.isPropertyAccessExpression(callee)) {
        const objText = textOf(callee.expression);
        const objLast = ts.isPropertyAccessExpression(callee.expression) ? callee.expression.name.text : objText;
        if ((objLast === "_client" || objLast === "client") && record) {
          record.clientCalls.add(name);
        }
      }
      if (ts.isIdentifier(callee) && callee.text === "emitDeprecation" && record) {
        record.deprecations.add(node.arguments[0] ? (ts.isStringLiteral(node.arguments[0]) ? node.arguments[0].text : textOf(node.arguments[0])) : "?");
      }
      if (ts.isIdentifier(callee) && (callee.text === "setTimeout" || callee.text === "setInterval" || callee.text === "setImmediate") && record) {
        record.timers.push({ kind: callee.text, delay: node.arguments[1] ? truncate(textOf(node.arguments[1]), 120) : null, line });
      }
      if (ts.isIdentifier(callee) && callee.text === "require" && node.arguments.length && ts.isStringLiteral(node.arguments[0])) {
        let inTry = false;
        let cur = node.parent;
        while (cur) {
          if (ts.isTryStatement(cur)) {
            inTry = true;
            break;
          }
          cur = cur.parent;
        }
        const mod = node.arguments[0].text;
        const rid = uniqueId(`require:${relFile}:${mod}`);
        addEntry({ id: rid, kind: "js.require", file: relFile, line, module: mod, optional: inTry, local: mod.startsWith("."), function: record ? fnId : null });
      }
      if (ts.isPropertyAccessExpression(callee) && textOf(callee.expression) === "Promise" && name === "reject" && record) {
        record.throws.push({ kind: "Promise.reject", text: truncate(textOf(node), 200), line });
      }
      // Object.assign({...defaults}, options)
      if (ts.isPropertyAccessExpression(callee) && textOf(callee) === "Object.assign" && node.arguments.length >= 2 && ts.isObjectLiteralExpression(node.arguments[0])) {
        let p = node.parent;
        // Chained assignment `this.options = options = Object.assign({...}, options)`: prefer the member target
        while (ts.isBinaryExpression(p) && p.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(p.left) && ts.isBinaryExpression(p.parent) && p.parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && p.parent.right === p) {
          p = p.parent;
        }
        if (ts.isBinaryExpression(p) && p.operatorToken.kind === ts.SyntaxKind.EqualsToken && (p.right === node || ts.isBinaryExpression(p.right))) {
          const target = memberChain(p.left);
          const rootText = textOf(target.root);
          const container = target.path.length ? target.path[target.path.length - 1] : null;
          if (container && OPTION_CONTAINERS.has(container)) {
            const owner = optionOwnerFor([rootText].concat(target.path.slice(0, -1)).join("."), enclosingClassName(node));
            if (owner) {
              collectDefaults(node.arguments[0], `${owner}.${container}`, [], fnId, relFile);
            } else {
              addReview(relFile, line, "option-owner", "Object.assign defaults on an unknown options owner", textOf(p.left), fnId);
            }
          } else {
            const owner = `${enclosingClassName(node) || relFile}.${target.path.join(".") || rootText}`;
            collectDefaults(node.arguments[0], owner, [], fnId, relFile, "field-default");
          }
        } else {
          // Defaults object merged into something else (e.g. a request body); record as defaults of the function
          addEntry({ id: uniqueId(`defaults:${fnId}`), kind: "js.defaults", file: relFile, line, function: fnId, keys: node.arguments[0].properties.map((x) => (x.name ? propName(x.name) : textOf(x))), text: truncate(textOf(node), 300) });
        }
      }
    }

    if (ts.isThrowStatement(node) && record) {
      record.throws.push({ kind: "throw", text: truncate(textOf(node), 200), line });
    }

    // Member chains: options and parameter accesses
    if ((ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) && isOutermostChain(node)) {
      const chain = memberChain(node);
      const access = accessKind(node);
      let path = chain.path.slice();
      if (access === "call" && path.length) {
        path = path.slice(0, -1); // method call on the value, not a field
      }
      // options of a known owner: <root>.options.<path>
      const optIndex = chain.path.findIndex((p) => OPTION_CONTAINERS.has(p));
      if (optIndex >= 0) {
        const container = chain.path[optIndex];
        const rootText = [textOf(chain.root)].concat(chain.path.slice(0, optIndex)).join(".");
        const owner = optionOwnerFor(rootText, enclosingClassName(node));
        const optPath = path.slice(optIndex + 1);
        if (owner && optPath.length) {
          const d = defaultAt(node);
          recordOption(`${owner}.${container}`, optPath, { file: relFile, line, fn: fnId, access, default: d ? d.value : undefined, via: d ? d.via : undefined });
          if (chain.dynamic) {
            addReview(relFile, line, "option-dynamic", "Dynamic property access on options", textOf(node), fnId);
          }
        } else if (!owner && optPath.length && textOf(chain.root) !== "options") {
          // `foo.options.x` where foo is not a known owner (e.g. a voice resource): keep as param access if rooted at a parameter
        }
      }
      if (ts.isIdentifier(chain.root) && path.length) {
        const b = lookupBinding(chain.root);
        if (b && b.isParam) {
          const fullPath = b.basePath.concat(path);
          const d = defaultAt(node);
          const ownerRecord = fnRecords.get(b.fnNode);
          recordParamAccess(ownerRecord.entry.id, b.param, fullPath, { file: relFile, line, access, default: d ? d.value : undefined });
          if (chain.dynamic) {
            addReview(relFile, line, "param-dynamic", `Dynamic property access on parameter ${b.param}`, textOf(node), ownerRecord.entry.id);
          }
        }
      }
    }

    // Field assignments of structures: this.x = <expr reading data.y>
    if (relFile.startsWith("lib/structures/") && record && ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const chain = memberChain(node.left);
      if (chain.root.kind === ts.SyntaxKind.ThisKeyword && chain.path.length) {
        const reads = [];
        const visitReads = (x) => {
          if ((ts.isPropertyAccessExpression(x) || ts.isElementAccessExpression(x)) && isOutermostChain(x)) {
            const c = memberChain(x);
            if (ts.isIdentifier(c.root)) {
              const b = lookupBinding(c.root);
              if (b && b.isParam) {
                let pth = c.path.slice();
                if (accessKind(x) === "call" && pth.length) {
                  pth = pth.slice(0, -1);
                }
                reads.push([b.param].concat(normalizePath(b.basePath.concat(pth))).join("."));
              }
            }
          } else if (ts.isIdentifier(x)) {
            const b = lookupBinding(x);
            if (b && b.isParam && !(ts.isPropertyAccessExpression(x.parent) && x.parent.expression === x)) {
              reads.push([b.param].concat(b.basePath).join("."));
            }
          }
          ts.forEachChild(x, visitReads);
        };
        visitReads(node.right);
        const target = normalizePath(chain.path).join(".");
        const base = `assign:${fnId}/this.${target}`;
        addEntry({
          id: uniqueId(base),
          kind: "js.field_assign",
          file: relFile,
          line,
          function: fnId,
          class: enclosingClassName(node),
          field: target,
          reads: [...new Set(reads)],
          value: truncate(textOf(node.right), 200),
        });
      }
    }

    // Destructuring of parameters: const { a = 1, b } = options;
    if (ts.isVariableDeclaration(node) && node.initializer && (ts.isObjectBindingPattern(node.name) || ts.isArrayBindingPattern(node.name))) {
      const init = skipParens(node.initializer);
      if (ts.isIdentifier(init) || ts.isPropertyAccessExpression(init)) {
        const chain = memberChain(init);
        if (ts.isIdentifier(chain.root)) {
          const b = lookupBinding(chain.root);
          if (b && b.isParam) {
            const ownerRecord = fnRecords.get(b.fnNode);
            const visitPattern = (pattern, base) => {
              for (const el of pattern.elements) {
                if (ts.isOmittedExpression(el)) {
                  continue;
                }
                const key = ts.isObjectBindingPattern(pattern) ? (el.propertyName ? propName(el.propertyName) : el.name.text) : "[]";
                const p2 = base.concat([key]);
                recordParamAccess(ownerRecord.entry.id, b.param, p2, { file: relFile, line: lineOf(el, sf), access: "read", default: el.initializer ? textOf(el.initializer) : undefined });
                if (!ts.isIdentifier(el.name)) {
                  visitPattern(el.name, p2);
                }
              }
            };
            visitPattern(node.name, b.basePath.concat(chain.path));
          }
        }
      }
    }

    ts.forEachChild(node, analyze);
  }

  function collectDefaults(obj, owner, prefix, fnId, file, idPrefix) {
    for (const p of obj.properties) {
      if (ts.isPropertyAssignment(p) || ts.isShorthandPropertyAssignment(p) || ts.isMethodDeclaration(p)) {
        const key = propName(p.name);
        const value = ts.isPropertyAssignment(p) ? p.initializer : ts.isShorthandPropertyAssignment(p) ? p.name : p;
        recordOption(owner, prefix.concat([key]), { file, line: lineOf(p, sf), fn: fnId, access: "default", default: truncate(textOf(value), 300), via: "Object.assign", idPrefix });
        if (ts.isPropertyAssignment(p) && ts.isObjectLiteralExpression(p.initializer)) {
          collectDefaults(p.initializer, owner, prefix.concat([key]), fnId, file, idPrefix);
        }
      } else {
        addReview(file, lineOf(p, sf), "option-default-member", "Unhandled member in a defaults object", textOf(p), fnId);
      }
    }
  }

  ts.forEachChild(sf, analyze);

  // --- Module exports and static properties assigned at the top level
  const classNames = new Set(entries.filter((e) => e.kind === "js.class" && e.file === relFile).map((e) => e.name));
  for (const stmt of sf.statements) {
    if (!ts.isExpressionStatement(stmt) || !ts.isBinaryExpression(stmt.expression) || stmt.expression.operatorToken.kind !== ts.SyntaxKind.EqualsToken) {
      continue;
    }
    const left = stmt.expression.left;
    const right = stmt.expression.right;
    const chain = memberChain(left);
    if (!ts.isIdentifier(chain.root)) {
      continue;
    }
    if (chain.root.text === "module" && chain.path[0] === "exports") {
      if (relFile === "lib/rest/Endpoints.js" || relFile === "lib/Constants.js") {
        continue; // inventoried as endpoints and constants
      }
      const name = chain.path.length > 1 ? chain.path.slice(1).join(".") : "default";
      addEntry({ id: `js-export:${relFile}:${name}`, kind: "js.module_export", file: relFile, line: lineOf(stmt, sf), name, value: truncate(textOf(right), 200) });
    } else if (classNames.has(chain.root.text) && chain.path.length && !isFunctionLike(right)) {
      addEntry({ id: `js:${relFile}#${chain.root.text}.static:${chain.path.join(".")}`, kind: "js.static_prop", file: relFile, line: lineOf(stmt, sf), class: chain.root.text, name: chain.path.join("."), value: truncate(textOf(right), 200) });
    }
  }

  // --- Pass C: JSDoc comments
  extractJSDoc(sf, fnRecords, classDocs);

  // --- Pass D: finalize per-function records
  for (const record of fnRecords.values()) {
    const e = record.entry;
    if (record.clientCalls.size) {
      e.client_calls = [...record.clientCalls].sort();
    }
    if (record.deprecations.size) {
      e.deprecation_codes = [...record.deprecations].sort();
    }
    if (record.timers.length) {
      e.timers = record.timers;
    }
    if (record.emits.length) {
      e.emits = [...new Set(record.emits.map((x) => x.event))];
    }
    record.throws.forEach((t, i) => {
      addEntry({ id: `throw:${e.id}#${i + 1}`, kind: "js.throw", file: relFile, line: t.line, function: e.id, throw_kind: t.kind, text: t.text });
    });
  }

  // --- Pass E: file-specific structures (dispatch, opcodes, close codes, statuses)
  extractSwitchesAndCodes(sf, fnRecords, enclosingFn);
}

function extractRestCall(node, record, fnId, relFile, line) {
  const args = node.arguments;
  const method = args[0] && (ts.isStringLiteral(args[0]) || ts.isNoSubstitutionTemplateLiteral(args[0])) ? args[0].text : (args[0] ? textOf(args[0]) : null);
  if (args[0] && !(ts.isStringLiteral(args[0]) || ts.isNoSubstitutionTemplateLiteral(args[0]))) {
    addReview(relFile, line, "rest-method-dynamic", "REST call with a non-literal HTTP method", textOf(node), fnId);
  }
  let endpoint = null;
  let endpointArgs = null;
  let urlText = args[1] ? textOf(args[1]) : null;
  if (args[1]) {
    const u = args[1];
    const visitUrl = (n) => {
      if (ts.isCallExpression(n) && ts.isPropertyAccessExpression(n.expression) && textOf(n.expression.expression) === "Endpoints") {
        endpoint = n.expression.name.text;
        endpointArgs = n.arguments.map((a) => truncate(textOf(a), 120));
        return true;
      }
      if (ts.isPropertyAccessExpression(n) && textOf(n.expression) === "Endpoints") {
        endpoint = n.name.text;
        endpointArgs = [];
        return true;
      }
      return ts.forEachChild(n, visitUrl);
    };
    visitUrl(u);
    if (!endpoint) {
      addReview(relFile, line, "rest-url", "REST call whose URL does not come from Endpoints", urlText, fnId);
    } else if (!(ts.isCallExpression(u) || ts.isPropertyAccessExpression(u))) {
      addReview(relFile, line, "rest-url-composed", "REST call whose URL is composed around an endpoint (query string or suffix)", urlText, fnId);
    }
  }
  const auth = args[2] ? textOf(args[2]) : null;
  let body = null;
  if (args[3]) {
    body = describeBody(args[3], node, relFile, line, fnId);
  }
  const file = args[4] ? textOf(args[4]) : null;
  const extra = args.slice(5).map((a) => textOf(a));
  const n = record ? record.restCalls.length + 1 : 1;
  const id = `rest:${fnId}#${n}`;
  if (record) {
    record.restCalls.push(id);
  }
  addEntry({ id, kind: "js.rest_call", file: relFile, line, function: fnId, method, endpoint, endpoint_args: endpointArgs, url: truncate(urlText, 200), auth, body, file_arg: file, extra_args: extra });
}

function describeBody(bodyNode, callNode, relFile, line, fnId) {
  const n = bodyNode;
  if (ts.isObjectLiteralExpression(n)) {
    return { form: "literal", fields: objectFields(n) };
  }
  if (ts.isIdentifier(n)) {
    // Trace the identifier within the enclosing function
    let fn = callNode.parent;
    while (fn && !isFunctionLike(fn)) {
      fn = fn.parent;
    }
    const name = n.text;
    const result = { form: "variable", name, fields: [], writes: [], deletes: [], param: false, merges: [] };
    if (fn) {
      if (fn.parameters.some((p) => ts.isIdentifier(p.name) && p.name.text === name)) {
        result.param = true;
      }
      const visit = (x) => {
        if (ts.isVariableDeclaration(x) && ts.isIdentifier(x.name) && x.name.text === name && x.initializer) {
          const init = x.initializer;
          if (ts.isObjectLiteralExpression(init)) {
            result.fields.push(...objectFields(init));
          } else {
            result.init = truncate(textOf(init), 200);
          }
        }
        if (ts.isBinaryExpression(x) && isAssignmentOperator(x.operatorToken.kind)) {
          const chain = memberChain(x.left);
          if (ts.isIdentifier(chain.root) && chain.root.text === name && chain.path.length) {
            result.writes.push({ key: chain.path.join("."), value: truncate(textOf(x.right), 160), line: lineOf(x) });
          } else if (ts.isIdentifier(x.left) && x.left.text === name) {
            result.reassigned = truncate(textOf(x.right), 200);
          }
        }
        if (ts.isDeleteExpression(x)) {
          const chain = memberChain(x.expression);
          if (ts.isIdentifier(chain.root) && chain.root.text === name) {
            result.deletes.push(chain.path.join("."));
          }
        }
        if (ts.isCallExpression(x) && textOf(x.expression) === "Object.assign" && x.arguments[0] && ts.isIdentifier(x.arguments[0]) && x.arguments[0].text === name) {
          result.merges.push(truncate(textOf(x), 200));
        }
        ts.forEachChild(x, visit);
      };
      visit(fn.body);
    }
    if (result.param || result.init || result.reassigned || result.merges.length) {
      addReview(relFile, line, "rest-body-traced", `REST body \`${name}\` is ${result.param ? "a parameter passed through" : "built dynamically"}; its fields must be checked by hand`, textOf(callNode), fnId);
    }
    return result;
  }
  if (n.kind === ts.SyntaxKind.UndefinedKeyword || (ts.isIdentifier(n) && n.text === "undefined") || n.kind === ts.SyntaxKind.NullKeyword) {
    return { form: "none" };
  }
  addReview(relFile, line, "rest-body-expression", "REST body is an expression", textOf(n), fnId);
  return { form: "expression", text: truncate(textOf(n), 300) };
}

function objectFields(obj) {
  const out = [];
  for (const p of obj.properties) {
    if (ts.isPropertyAssignment(p)) {
      const f = { key: propName(p.name), value: truncate(textOf(p.initializer), 160) };
      if (ts.isObjectLiteralExpression(p.initializer)) {
        f.fields = objectFields(p.initializer);
      }
      out.push(f);
    } else if (ts.isShorthandPropertyAssignment(p)) {
      out.push({ key: p.name.text, value: p.name.text });
    } else if (ts.isSpreadAssignment(p)) {
      out.push({ key: "...", value: truncate(textOf(p.expression), 160) });
    } else {
      out.push({ key: propName(p.name) || "?", value: truncate(textOf(p), 160) });
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// JSDoc
// ---------------------------------------------------------------------------

/** Parses the bracketed name of a JSDoc tag text: `[options.x=default]` -> { name, optional, default }. */
function parseTagName(tagText) {
  // tagText starts after the tag name and the optional {type}
  let i = 0;
  while (i < tagText.length && (tagText[i] === " " || tagText[i] === "\t")) {
    i++;
  }
  if (tagText[i] === "[") {
    let depth = 0;
    let j = i;
    for (; j < tagText.length; ++j) {
      const ch = tagText[j];
      if (ch === "[") {
        depth++;
      } else if (ch === "]") {
        depth--;
        if (depth === 0) {
          break;
        }
      }
    }
    const inner = tagText.slice(i + 1, j);
    const eq = inner.indexOf("=");
    return {
      name: (eq >= 0 ? inner.slice(0, eq) : inner).trim(),
      optional: true,
      default: eq >= 0 ? inner.slice(eq + 1).trim() : null,
      rest: tagText.slice(j + 1),
    };
  }
  let j = i;
  while (j < tagText.length && tagText[j] !== " " && tagText[j] !== "\t" && tagText[j] !== "\n" && tagText[j] !== "\r") {
    j++;
  }
  return { name: tagText.slice(i, j), optional: false, default: null, rest: tagText.slice(j) };
}

/** Splits `{Type} rest` respecting nested braces. */
function splitType(text) {
  let i = 0;
  while (i < text.length && (text[i] === " " || text[i] === "\t")) {
    i++;
  }
  if (text[i] !== "{") {
    return { type: null, rest: text.slice(i) };
  }
  let depth = 0;
  let j = i;
  for (; j < text.length; ++j) {
    if (text[j] === "{") {
      depth++;
    } else if (text[j] === "}") {
      depth--;
      if (depth === 0) {
        break;
      }
    }
  }
  return { type: text.slice(i + 1, j), rest: text.slice(j + 1) };
}

function cleanDescription(text) {
  // Remove the leading " * " of continuation lines produced by the comment layout
  return truncate(text.split("\n").map((l) => {
    let s = l.trim();
    if (s.startsWith("*")) {
      s = s.slice(1);
    }
    return s.trim();
  }).filter((l) => l !== "*/" && l !== "/").join(" "), 400);
}

function extractJSDoc(sf, fnRecords, classDocs) {
  const relFile = sf.__rel;
  const comments = allComments(sf).filter((c) => c.kind === ts.SyntaxKind.MultiLineCommentTrivia && sf.text.startsWith("/**", c.pos));
  // Owner lookup: the node whose leading trivia contains the comment (outermost node starting at the next token)
  const ownerByPos = new Map();
  (function visit(node) {
    const leading = ts.getLeadingCommentRanges(sf.text, node.pos);
    if (leading) {
      for (const r of leading) {
        if (!ownerByPos.has(r.pos)) {
          ownerByPos.set(r.pos, node);
        }
      }
    }
    ts.forEachChild(node, visit);
  })(sf);

  const fnNodes = new Map();
  for (const [node, record] of fnRecords) {
    fnNodes.set(node, record.entry.id);
  }

  function functionIdFor(owner) {
    // The function documented by a comment attached to `owner`
    let n = owner;
    if (ts.isVariableStatement(n)) {
      const decl = n.declarationList.declarations[0];
      if (decl && decl.initializer && fnNodes.has(decl.initializer)) {
        return fnNodes.get(decl.initializer);
      }
    }
    if (ts.isExpressionStatement(n) && ts.isBinaryExpression(n.expression) && fnNodes.has(n.expression.right)) {
      return fnNodes.get(n.expression.right);
    }
    if (ts.isPropertyAssignment(n) && fnNodes.has(n.initializer)) {
      return fnNodes.get(n.initializer);
    }
    if (ts.isPropertyDeclaration(n) && n.initializer && fnNodes.has(n.initializer)) {
      return fnNodes.get(n.initializer);
    }
    if (fnNodes.has(n)) {
      return fnNodes.get(n);
    }
    return null;
  }
  function classIdFor(owner) {
    for (const cd of classDocs) {
      if (cd.node === owner) {
        return cd.classId;
      }
      // `module.exports = class X {}` or `class X` preceded by the doc
      if (ts.isExpressionStatement(owner) && owner.expression && ts.isBinaryExpression(owner.expression) && owner.expression.right === cd.node) {
        return cd.classId;
      }
    }
    return null;
  }
  function enclosingFunctionId(pos) {
    let best = null;
    for (const [node, id] of fnNodes) {
      if (node.getStart(sf) <= pos && node.getEnd() >= pos) {
        if (!best || node.getStart(sf) >= best.node.getStart(sf)) {
          best = { node, id };
        }
      }
    }
    return best ? best.id : null;
  }

  for (const c of comments) {
    const parsed = ts.parseIsolatedJSDocComment(sf.text, c.pos, c.end - c.pos);
    if (!parsed || !parsed.jsDoc) {
      addReview(relFile, posLine(sf, c.pos), "jsdoc-unparsed", "JSDoc comment TypeScript could not parse", sf.text.slice(c.pos, c.end));
      continue;
    }
    const doc = parsed.jsDoc;
    const owner = ownerByPos.get(c.pos);
    const fnId = owner ? functionIdFor(owner) : null;
    const classId = owner ? classIdFor(owner) : null;
    const tags = doc.tags || [];
    const eventTags = tags.filter((t) => t.tagName.text === "event");
    const line = posLine(sf, c.pos);
    let target = fnId || classId;
    let eventId = null;
    if (eventTags.length) {
      for (const et of eventTags) {
        const name = commentText(et.comment).trim();
        const sep = name.indexOf("#");
        const ownerName = sep >= 0 ? name.slice(0, sep) : "?";
        const eventName = sep >= 0 ? name.slice(sep + 1) : name;
        const base = `event:${ownerName}#${eventName}`;
        eventId = uniqueId(base);
        libStats.jsdocEvent++;
        libStats.jsdocEventByOwner[ownerName] = (libStats.jsdocEventByOwner[ownerName] || 0) + 1;
        addEntry({
          id: eventId,
          kind: "js.jsdoc_event",
          file: relFile,
          line,
          owner: ownerName,
          name: eventName,
          documented_in: enclosingFunctionId(c.pos),
          description: cleanDescription(commentText(doc.comment)),
          duplicate_of: eventId !== base ? base : null,
        });
      }
      target = eventId;
    }
    if (!target) {
      // A doc block that documents neither a function, a class nor an event
      const meaningful = tags.filter((t) => ["arg", "param", "argument", "prop", "property", "returns", "return"].includes(t.tagName.text));
      if (meaningful.length) {
        target = enclosingFunctionId(c.pos) || `js:${relFile}#<top>`;
        addReview(relFile, line, "jsdoc-unattached", "JSDoc block with @arg/@prop tags not attached to a function, class or event; attributed to the enclosing function", sf.text.slice(c.pos, Math.min(c.end, c.pos + 300)), target);
      } else {
        continue;
      }
    }
    // Store description and misc tags on the target entry
    const targetEntry = entryIds.get(target);
    if (targetEntry && !eventTags.length) {
      const desc = cleanDescription(commentText(doc.comment));
      if (desc) {
        targetEntry.doc = desc;
      }
      const misc = tags.filter((t) => !["arg", "param", "argument", "prop", "property"].includes(t.tagName.text));
      for (const t of misc) {
        const tn = t.tagName.text;
        const tagText = sf.text.slice(t.pos, t.end);
        if (tn === "returns" || tn === "return") {
          targetEntry.returns = cleanDescription(tagText.slice(tagText.indexOf(tn) + tn.length));
        } else if (tn === "deprecated") {
          targetEntry.jsdoc_deprecated = true;
        } else {
          targetEntry.jsdoc_tags = targetEntry.jsdoc_tags || [];
          if (!targetEntry.jsdoc_tags.includes(tn)) {
            targetEntry.jsdoc_tags.push(tn);
          }
        }
      }
    }
    // TypeScript nests `@arg {Object} options` + `@arg [options.x]` into a JSDocTypeLiteral:
    // flatten it, cutting each parent tag's text where its first child starts
    const flat = [];
    const flatten = (list) => {
      for (const t of list) {
        const lit = t.typeExpression && t.typeExpression.type && t.typeExpression.type.jsDocPropertyTags ? t.typeExpression.type : null;
        const children = lit ? lit.jsDocPropertyTags : [];
        flat.push({ t, end: children.length ? children[0].pos : t.end });
        if (children.length) {
          flatten(children);
        }
      }
    };
    flatten(tags);
    for (const { t, end: tagEnd } of flat) {
      const tn = t.tagName.text;
      if (!["arg", "param", "argument", "prop", "property"].includes(tn)) {
        continue;
      }
      // The tag text, sliced with the parser's own (absolute) positions
      const tagText = sf.text.slice(t.pos, tagEnd);
      const afterTag = tagText.slice(tagText.indexOf("@" + tn) + tn.length + 1);
      const split = splitType(afterTag);
      const nm = parseTagName(split.rest);
      const isArg = tn === "arg" || tn === "param" || tn === "argument";
      const description = cleanDescription(nm.rest);
      const deprecated = description.includes("[DEPRECATED]");
      if (isArg) {
        libStats.jsdocArg++;
      } else {
        libStats.jsdocProp++;
      }
      const id = uniqueId(`${target}@${isArg ? "arg" : "prop"}:${nm.name}`);
      addEntry({
        id,
        kind: isArg ? "js.jsdoc_arg" : "js.jsdoc_prop",
        file: relFile,
        line: posLine(sf, t.pos),
        owner: target,
        name: nm.name,
        type: split.type,
        optional: nm.optional || (split.type ? split.type.trim().endsWith("?") : false),
        default: nm.default,
        description,
        deprecated,
      });
      if (!nm.name) {
        addReview(relFile, posLine(sf, t.pos), "jsdoc-tag-noname", `@${tn} without a name`, tagText, target);
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Dispatch, opcodes, close codes, HTTP statuses
// ---------------------------------------------------------------------------

function resolveConstantRef(node) {
  // Constants.GatewayOPCodes.HELLO or VoiceOPCodes.READY (destructured from Constants)
  const chain = memberChain(node);
  if (!ts.isIdentifier(chain.root)) {
    return null;
  }
  let key;
  if (chain.root.text === "Constants") {
    key = chain.path.join(".");
  } else {
    key = [chain.root.text].concat(chain.path).join(".");
  }
  return constantValues.has(key) ? { key, value: constantValues.get(key) } : null;
}

function extractSwitchesAndCodes(sf, fnRecords, enclosingFn) {
  const relFile = sf.__rel;
  const isGateway = relFile === "lib/gateway/Shard.js";
  const isVoice = relFile === "lib/voice/VoiceConnection.js";
  const isRest = relFile === "lib/rest/RequestHandler.js";
  const scope = isGateway ? "gateway" : isVoice ? "voice" : isRest ? "rest" : relFile;

  function fnIdOf(node) {
    const fn = enclosingFn(node);
    return fn ? fnRecords.get(fn).entry.id : `js:${relFile}#<top>`;
  }

  function emitsIn(nodes) {
    const out = [];
    const visit = (n) => {
      if (ts.isCallExpression(n) && ts.isPropertyAccessExpression(n.expression) && n.expression.name.text === "emit" && n.arguments[0]) {
        const a = n.arguments[0];
        if (ts.isStringLiteral(a)) {
          out.push(a.text);
        } else if (ts.isConditionalExpression(a) && ts.isStringLiteral(a.whenTrue) && ts.isStringLiteral(a.whenFalse)) {
          out.push(a.whenTrue.text, a.whenFalse.text);
        }
      }
      ts.forEachChild(n, visit);
    };
    nodes.forEach(visit);
    return [...new Set(out)];
  }

  const visit = (node) => {
    if (ts.isSwitchStatement(node)) {
      const disc = textOf(node.expression);
      const fnId = fnIdOf(node);
      const clauses = node.caseBlock.clauses;
      const isDispatch = disc === "packet.t";
      const isOp = disc === "packet.op" || disc === "op";
      const isCode = disc === "code";
      clauses.forEach((clause, idx) => {
        // statements of fallthrough groups: the first following clause with statements
        let bodyClause = clause;
        let k = idx;
        while (bodyClause.statements.length === 0 && k + 1 < clauses.length) {
          bodyClause = clauses[++k];
        }
        if (ts.isDefaultClause(clause)) {
          if (isDispatch || isOp || isCode) {
            addEntry({ id: isDispatch ? `dispatch:default` : isOp ? `opcode:${scope}:${disc === "op" ? "binary" : "json"}:recv:default` : `closecode:${scope}:case:default`, kind: isDispatch ? "dispatch" : isOp ? "opcode" : "closecode", file: relFile, line: lineOf(clause), function: fnId, name: "default", emits: emitsIn(bodyClause.statements), default: true });
          }
          return;
        }
        const expr = clause.expression;
        if (isDispatch) {
          if (!ts.isStringLiteral(expr)) {
            addReview(relFile, lineOf(clause), "dispatch-case", "Dispatch case that is not a string literal", textOf(expr), fnId);
            return;
          }
          addEntry({
            id: `dispatch:${expr.text}`,
            kind: "dispatch",
            file: relFile,
            line: lineOf(clause),
            end_line: endLineOf(bodyClause),
            function: fnId,
            name: expr.text,
            emits: emitsIn(bodyClause.statements),
            shares_body_with: bodyClause !== clause ? textOf(bodyClause.expression) : null,
          });
        } else if (isOp) {
          const ref = resolveConstantRef(expr);
          const name = ref ? ref.key.split(".").pop() : textOf(expr);
          const group = ref ? ref.key.split(".").slice(0, -1).join(".") : null;
          if (!ref) {
            addReview(relFile, lineOf(clause), "opcode-case", "Opcode case that does not resolve to a constant", textOf(expr), fnId);
          }
          addEntry({
            id: uniqueId(`opcode:${scope}:${disc === "op" ? "binary" : "json"}:recv:${name}`),
            kind: "opcode",
            file: relFile,
            line: lineOf(clause),
            function: fnId,
            direction: "receive",
            transport: disc === "op" ? "binary" : "json",
            name,
            group,
            value: ref ? jsonValue(ref.value) : null,
            emits: emitsIn(bodyClause.statements),
            shares_body_with: bodyClause !== clause ? textOf(bodyClause.expression) : null,
          });
        } else if (isCode) {
          addEntry({ id: uniqueId(`closecode:${scope}:case:${textOf(expr)}`), kind: "closecode", file: relFile, line: lineOf(clause), function: fnId, comparison: "case", value: textOf(expr) });
        }
      });
    }
    // Sent opcodes: sendWS(Constants.GatewayOPCodes.X, ...) / sendWSBinary(VoiceOPCodes.X, ...)
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && ["sendWS", "sendWSBinary"].includes(node.expression.name.text) && node.arguments[0]) {
      const ref = resolveConstantRef(node.arguments[0]);
      const fnId = fnIdOf(node);
      if (!ref) {
        if (!(ts.isIdentifier(node.arguments[0]) && ["op"].includes(node.arguments[0].text))) {
          addReview(relFile, lineOf(node), "opcode-send", "Sent opcode that does not resolve to a constant", textOf(node), fnId);
        }
      } else {
        const name = ref.key.split(".").pop();
        addEntry({
          id: uniqueId(`opcode:${scope}:${node.expression.name.text === "sendWSBinary" ? "binary" : "json"}:send:${name}`),
          kind: "opcode",
          file: relFile,
          line: lineOf(node),
          function: fnId,
          direction: "send",
          transport: node.expression.name.text === "sendWSBinary" ? "binary" : "json",
          name,
          group: ref.key.split(".").slice(0, -1).join("."),
          value: jsonValue(ref.value),
          payload: node.arguments[1] ? truncate(textOf(node.arguments[1]), 300) : null,
        });
      }
    }
    // Close codes and HTTP statuses: comparisons of `code`/`*.code`/`*.statusCode` with numbers
    if (ts.isBinaryExpression(node) && [ts.SyntaxKind.EqualsEqualsEqualsToken, ts.SyntaxKind.ExclamationEqualsEqualsToken, ts.SyntaxKind.EqualsEqualsToken, ts.SyntaxKind.ExclamationEqualsToken, ts.SyntaxKind.LessThanToken, ts.SyntaxKind.GreaterThanToken, ts.SyntaxKind.LessThanEqualsToken, ts.SyntaxKind.GreaterThanEqualsToken].includes(node.operatorToken.kind)) {
      const sides = [[node.left, node.right], [node.right, node.left]];
      for (const [subject, other] of sides) {
        if (!ts.isNumericLiteral(other)) {
          continue;
        }
        const subj = textOf(subject);
        const last = ts.isPropertyAccessExpression(subject) ? subject.name.text : ts.isIdentifier(subject) ? subject.text : null;
        const fnId = fnIdOf(node);
        if ((isGateway || isVoice) && (last === "code" || last === "closeCode")) {
          addEntry({ id: uniqueId(`closecode:${scope}:${textOf(node.operatorToken)}${other.text}`), kind: "closecode", file: relFile, line: lineOf(node), function: fnId, comparison: textOf(node.operatorToken), value: Number(other.text), subject: subj, expression: truncate(textOf(node.parent), 200) });
        } else if (last === "statusCode" || last === "status" || (isRest && last === "code")) {
          addEntry({ id: uniqueId(`httpstatus:${relFile}:${textOf(node.operatorToken)}${other.text}`), kind: "httpstatus", file: relFile, line: lineOf(node), function: fnId, comparison: textOf(node.operatorToken), value: Number(other.text), subject: subj });
        }
      }
    }
    // Close codes sent by Eris: ws.close(4000, ...) / terminate
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "close" && node.arguments[0] && ts.isNumericLiteral(node.arguments[0]) && (isGateway || isVoice)) {
      addEntry({ id: uniqueId(`closecode:${scope}:send:${node.arguments[0].text}`), kind: "closecode", file: relFile, line: lineOf(node), function: fnIdOf(node), comparison: "send", value: Number(node.arguments[0].text), expression: truncate(textOf(node), 200) });
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
}

// ===========================================================================
// Main
// ===========================================================================

function listLibFiles() {
  const out = [];
  const walk = (dir) => {
    for (const name of fs.readdirSync(dir).sort()) {
      const full = path.join(dir, name);
      if (fs.statSync(full).isDirectory()) {
        walk(full);
      } else if (name.endsWith(".js")) {
        out.push(full);
      } else if (!name.endsWith(".d.ts")) {
        addReview(rel(full), 1, "lib-non-js", "File in lib/ that is neither .js nor .d.ts", name);
      }
    }
  };
  walk(path.join(SOURCE, "lib"));
  return out;
}

function main() {
  const head = gitHead(SOURCE);
  extractIndexDts();
  extractConstantsDts();
  extractExports();
  const topLevelConstants = extractConstantsJs();
  extractEndpoints();
  const libFiles = listLibFiles();
  for (const f of libFiles) {
    extractLibFile(f);
  }
  for (const e of optionEntries.values()) {
    addEntry(e);
  }
  for (const e of paramEntries.values()) {
    addEntry(e);
  }

  // Counts
  const byKind = {};
  for (const e of entries) {
    byKind[e.kind] = (byKind[e.kind] || 0) + 1;
  }
  const clientJsMethods = entries.filter((e) => e.kind === "js.function" && e.file === "lib/Client.js" && e.class === "Client" && e.fn_kind === "method");
  const clientPublic = clientJsMethods.filter((e) => !e.id.split("#Client.")[1].startsWith("_"));
  const clientDtsMethods = new Set(entries.filter((e) => e.kind === "dts.method" && e.class === "Client").map((e) => e.name));
  const clientOptionsDocumented = entries.filter((e) => e.kind === "js.jsdoc_arg" && e.owner === "js:lib/Client.js#Client.constructor" && e.name.startsWith("options.") && e.name.split(".").length === 2);
  const dispatchCases = entries.filter((e) => e.kind === "dispatch" && e.name !== "default");
  const counts = {
    entries: entries.length,
    manual_review: manualReview.length,
    by_kind: byKind,
    reference_points: {
      dts_classes: dtsStats.classes,
      dts_interfaces_including_event_interfaces: dtsStats.interfaces + dtsStats.eventInterfaces,
      dts_interfaces: dtsStats.interfaces,
      dts_event_interfaces: dtsStats.eventInterfaces,
      dts_type_aliases: dtsStats.typeAliases,
      client_js_public_methods: clientPublic.length,
      client_js_private_methods: clientJsMethods.length - clientPublic.length,
      client_dts_method_names: clientDtsMethods.size,
      client_documented_options_top_level: clientOptionsDocumented.length,
      endpoints: endpointCount,
      endpoint_functions: entries.filter((e) => e.kind === "endpoint" && !e.constant).length,
      endpoint_constants: entries.filter((e) => e.kind === "endpoint" && e.constant).length,
      constants_top_level: topLevelConstants,
      dispatch_cases: dispatchCases.length,
      jsdoc_events: libStats.jsdocEvent,
      jsdoc_events_by_owner: libStats.jsdocEventByOwner,
      lib_js_files: libStats.files,
      lib_functions: libStats.functions,
      lib_functions_by_kind: libStats.byKind,
      jsdoc_arg_tags: libStats.jsdocArg,
      jsdoc_prop_tags: libStats.jsdocProp,
    },
  };

  const pkg = JSON.parse(fs.readFileSync(path.join(SOURCE, "package.json"), "utf8"));
  const out = {
    format: 1,
    generated_by: "tools/extract/extract.js",
    source: {
      package: pkg.name,
      version: pkg.version,
      commit: head,
      branch: gitBranch(SOURCE),
      typescript: ts.version,
    },
    counts,
    entries,
    manual_review: manualReview,
  };
  fs.mkdirSync(path.dirname(ARGS.out), { recursive: true });
  // One entry per line keeps the file diffable
  const lines = [];
  lines.push("{");
  lines.push(`  "format": ${JSON.stringify(out.format)},`);
  lines.push(`  "generated_by": ${JSON.stringify(out.generated_by)},`);
  lines.push(`  "source": ${JSON.stringify(out.source)},`);
  lines.push(`  "counts": ${JSON.stringify(out.counts, null, 2).split("\n").join("\n  ")},`);
  lines.push("  \"entries\": [");
  lines.push(entries.map((e) => "    " + JSON.stringify(e)).join(",\n"));
  lines.push("  ],");
  lines.push("  \"manual_review\": [");
  lines.push(manualReview.map((e) => "    " + JSON.stringify(e)).join(",\n"));
  lines.push("  ]");
  lines.push("}");
  fs.writeFileSync(ARGS.out, lines.join("\n") + "\n");
  if (!ARGS.quiet) {
    process.stdout.write(JSON.stringify(counts, null, 2) + "\n");
    process.stdout.write(`Wrote ${entries.length} entries and ${manualReview.length} manual review items to ${ARGS.out}\n`);
  }
}

main();
