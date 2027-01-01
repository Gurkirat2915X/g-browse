#!/usr/bin/env bun
// Converts uBlock Origin's scriptlet + redirect resources into the
// `adblock::resources::Resource` JSON format consumed by adblock-rust.
//
// Usage:
//   bun scripts/build-ubo-resources.mjs <uBlock-origin-checkout> <output.json>
//
// The uBlock Origin checkout must contain:
//   - src/js/resources/scriptlets.js            (exports `builtinScriptlets`)
//   - src/js/redirect-resources.js              (default-exports the Map)
//   - src/web_accessible_resources/<files>      (redirect payloads)
//
// Pinned source for G-browse v0.2.0: uBlock Origin 1.78.2
// (commit 6e0acf8de00de87d8982f14ae58a4fdcab258b19, GPL-3.0-or-later).
// uBlock Origin is Copyright (C) Raymond Hill and contributors.
// adblock-rust's own `resource_assembler` only parses the legacy monolithic
// scriptlets.js; modern uBO exposes ES-module scriptlets, so we assemble the
// equivalent Resource descriptors here.

import { readFileSync, writeFileSync } from "node:fs";
import { extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [, , uboDirArg, outPathArg] = process.argv;
if (!uboDirArg || !outPathArg) {
  console.error("usage: bun scripts/build-ubo-resources.mjs <uBO-dir> <out.json>");
  process.exit(2);
}
const uboDir = resolve(uboDirArg);
const outPath = resolve(outPathArg);

const MIME_BY_EXT = {
  css: "text/css",
  gif: "image/gif",
  html: "text/html",
  js: "application/javascript",
  json: "application/json",
  mp3: "audio/mp3",
  mp4: "video/mp4",
  png: "image/png",
  txt: "text/plain",
  xml: "text/xml",
};

const TEXT_MIMES = new Set([
  "text/css",
  "text/html",
  "application/javascript",
  "application/json",
  "text/plain",
  "text/xml",
]);

function mimeFor(name) {
  const ext = extname(name).slice(1).toLowerCase();
  if (ext === "") {
    // uBO's extensionless `empty` placeholder is served as text.
    if (name === "empty") return "text/plain";
    throw new Error(`cannot infer MIME type for extensionless resource: ${name}`);
  }
  const mime = MIME_BY_EXT[ext];
  if (!mime) throw new Error(`unsupported redirect extension .${ext} (${name})`);
  return mime;
}

function b64(bytes) {
  return Buffer.from(bytes).toString("base64");
}

function normalizeAliases(alias) {
  if (alias == null) return [];
  return Array.isArray(alias) ? alias.filter(Boolean) : [alias];
}

const resources = [];
const seenNames = new Set();
let redirectCount = 0;
let scriptletCount = 0;

function addResource(resource) {
  if (seenNames.has(resource.name)) {
    throw new Error(`duplicate resource name: ${resource.name}`);
  }
  seenNames.add(resource.name);
  resources.push(resource);
}

// ---- Redirect resources -----------------------------------------------------

const redirectMapUrl = pathToFileURL(join(uboDir, "src/js/redirect-resources.js")).href;
const redirectMap = (await import(redirectMapUrl)).default;
const warDir = join(uboDir, "src/web_accessible_resources");

for (const [name, props = {}] of redirectMap) {
  if (props.params) continue; // parameterized resources are unsupported by adblock-rust
  const filePath = join(warDir, name);
  const raw = readFileSync(filePath);
  const mime = mimeFor(name);
  let content;
  if (TEXT_MIMES.has(mime)) {
    const text = raw.toString("utf8").replace(/\r/g, "");
    content = b64(Buffer.from(text, "utf8"));
  } else {
    content = b64(raw);
  }
  addResource({
    name,
    aliases: normalizeAliases(props.alias),
    kind: { mime },
    content,
  });
  redirectCount += 1;
}

// ---- Scriptlets -------------------------------------------------------------

const scriptletsUrl = pathToFileURL(join(uboDir, "src/js/resources/scriptlets.js")).href;
const { builtinScriptlets } = await import(scriptletsUrl);

const builtinNames = new Set(builtinScriptlets.map((s) => s.name));
const NAMED_FUNCTION_RE = /^function\s+[^\s(){}]+\s*\(/;
const NAMED_ASYNC_RE = /^async\s+function\s+[^\s(){}]+\s*\(/;
const NAMED_CLASS_RE = /^class\s+[A-Za-z_$][\w$]*/;

for (const scriptlet of builtinScriptlets) {
  const { name, fn } = scriptlet;
  if (typeof fn !== "function") {
    throw new Error(`scriptlet ${name} has no function body`);
  }
  const isHelper = name.endsWith(".fn");
  const source = fn.toString();
  const named = isHelper
    ? NAMED_FUNCTION_RE.test(source) ||
      NAMED_ASYNC_RE.test(source) ||
      NAMED_CLASS_RE.test(source)
    : NAMED_FUNCTION_RE.test(source);
  if (!named) {
    throw new Error(`scriptlet ${name} has unexpected function shape: ${source.slice(0, 60)}`);
  }
  const dependencies = (scriptlet.dependencies ?? []).filter((d) => typeof d === "string");
  for (const dep of dependencies) {
    if (!builtinNames.has(dep)) {
      throw new Error(`scriptlet ${name} references unknown dependency ${dep}`);
    }
  }
  const resource = {
    name,
    aliases: normalizeAliases(scriptlet.aliases),
    kind: { mime: isHelper ? "fn/javascript" : "application/javascript" },
    content: b64(Buffer.from(source, "utf8")),
  };
  if (dependencies.length) resource.dependencies = dependencies;
  if (scriptlet.requiresTrust) resource.permission = 1;
  addResource(resource);
  scriptletCount += 1;
}

writeFileSync(outPath, JSON.stringify(resources));
console.log(
  `wrote ${resources.length} resources (${redirectCount} redirect, ${scriptletCount} scriptlet/helper) to ${outPath}`
);
