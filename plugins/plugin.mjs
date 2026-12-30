#!/usr/bin/env node
// Write a Ghost plugin and try it on your computer, without Ghost. Needs Node 22.13 or later.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const HELP = `node plugins/plugin.mjs <command>

  new <id> [--ts]                      a plugin that already works, in plugins/community/<id>
  check [folder...]                    reads plugin.json and the code, and says what is wrong
  run <folder> <action> ['{"a":1}']    runs an action with that input
  run <folder> schedule                runs what the plugin does at its time
  run <folder> message "text"          pretends that somebody wrote: also replied, needs_you, call_ended
  build <folder>                       writes index.js from index.ts

"run" really reaches the network. What it would write to you is printed. Settings are read
from settings.local.json and what the plugin remembers goes in store.local.json, both in its
folder and never in Git.`;
const HERE = path.dirname(fileURLToPath(import.meta.url)), COMMUNITY = path.join(HERE, "community");
const PRELUDE = path.join(HERE, "../native/src/extension_ghost.js");
const EVENTS = ["message", "replied", "needs_you", "call_ended"], OWN = ["calendar", "gmail", "contacts", "notifications", "search", "apps", "chatgpt", "api"];

// ---- plugin.json: the same rules as native/src/extensions.rs, tried on the same cases ----

const count = v => [...v].length, line = (v, max) => typeof v === "string" && v.trim() !== "" && count(v) <= max && !/\p{Cc}/u.test(v);
const word = (v, more) => typeof v === "string" && new RegExp(`^[a-z][a-z0-9${more}]{1,39}$`).test(v);
const clock = v => typeof v === "string" && /^([01]\d|2[0-3]):[0-5]\d$/.test(v), object = v => v !== null && typeof v === "object" && !Array.isArray(v);
function host(v) {
  const h = v.toLowerCase();
  return h.length <= 253 && h.split(".").every(p => /^[a-z0-9-]+$/.test(p)) && /\.[a-z][a-z0-9-]*$/.test(h) && !/\.(local|internal|localhost|localdomain|home\.arpa)$/.test(h);
}
/** Only these keys, of these types: "?" is one that may be missing. */
function shape(v, where, keys) {
  if (!object(v)) throw Error(`${where}: must be an object`);
  for (const k of Object.keys(v)) if (!Object.hasOwn(keys, k)) throw Error(`${where}: unknown field "${k}"`);
  for (const [k, type] of Object.entries(keys)) {
    if (v[k] === undefined) { if (type.endsWith("?")) continue; throw Error(`${where}: "${k}" is missing`); }
    const wanted = type.replace("?", ""); if (wanted === "any") continue;
    if (wanted === "array" ? !Array.isArray(v[k]) : wanted === "object" ? !object(v[k]) : typeof v[k] !== wanted) throw Error(`${where}: "${k}" must be of type ${wanted}`);
  }
}
const fits = (s, v) => s.type === "text" ? typeof v === "string" && Buffer.byteLength(v) <= 2000 : s.type === "choice" ? s.options.includes(v) : s.type !== "secret" && typeof v === s.type;
export function parse(raw) {
  if (Buffer.byteLength(raw) > 32000) throw Error("plugin.json is longer than 32 KB");
  let m; try { m = JSON.parse(raw); } catch (e) { throw Error("plugin.json: " + e.message); }
  const must = (yes, why) => { if (!yes) throw Error(why); };
  shape(m, "plugin.json", { ghost: "number", id: "string", name: "string", about: "string", version: "string", author: "string?", homepage: "string?", permissions: "object?", on: "array?", schedule: "object?", settings: "array?", actions: "array?" });
  m = { author: "", homepage: "", permissions: {}, on: [], settings: [], actions: [], ...m };
  must(m.ghost === 1, "ghost: this version reads only format 1");
  must(word(m.id, "-"), 'id: 2 to 40 lower case letters, digits or "-", starting with a letter'); must(!OWN.includes(m.id), `id: "${m.id}" is a plugin of Ghost itself`);
  must(line(m.name, 40), "name: 1 to 40 characters"); must(line(m.about, 160), "about: 1 to 160 characters, on one line");
  must(/^\d{1,9}\.\d{1,9}\.\d{1,9}$/.test(m.version) && m.version.length <= 20, "version: three numbers, as in 1.0.0");
  must(count(m.author) <= 60 && !/\p{Cc}/u.test(m.author), "author: at most 60 characters");
  must(!m.homepage || URL.canParse(m.homepage) && new URL(m.homepage).protocol === "https:" && host(new URL(m.homepage).hostname), "homepage: a public https address");
  const p = m.permissions; shape(p, "permissions", { network: "object?", messages: "boolean?", tell: "boolean?", draft: "boolean?" });
  if (p.network) {
    shape(p.network, "permissions.network", { hosts: "array", write: "boolean?" });
    must(p.network.hosts.length >= 1 && p.network.hosts.length <= 10, "permissions.network.hosts: 1 to 10 names");
    for (const h of p.network.hosts) must(typeof h === "string" && host(h), `permissions.network.hosts: "${h}" is not a public host name`);
    p.network.hosts = p.network.hosts.map(h => h.toLowerCase());
  }
  must(m.on.every(e => EVENTS.includes(e)), "on: one or more of " + EVENTS.join(", "));
  must(!m.on.length || p.messages, 'on: events carry what people write, so "messages" must be true in permissions');
  must(!p.draft || p.messages, 'permissions.draft needs "messages" too');
  if (m.schedule) {
    const { every_minutes: n, at } = m.schedule; shape(m.schedule, "schedule", { every_minutes: "number?", at: "string?" });
    must((n === undefined) !== (at === undefined) && (at === undefined ? Number.isInteger(n) && n >= 5 && n <= 10080 : clock(at)), 'schedule: either "every_minutes", from 5 to 10080, or "at", as in "07:30"');
  }
  must(m.settings.length <= 20 && m.actions.length <= 20, "at most 20 settings and 20 actions");
  let seen = new Set();
  for (const s of m.settings) {
    shape(s, "settings", { key: "string", label: "string", type: "string", default: "any?", options: "array?", optional: "boolean?", help: "string?" });
    must(word(s.key, "_") && !seen.has(s.key), `settings: "${s.key}" is not a valid key, or is there twice`); seen.add(s.key);
    s.options ??= []; s.default ??= null;
    must(line(s.label, 60) && count(s.help ?? "") <= 200, `settings.${s.key}: label up to 60 characters, help up to 200`);
    must(["text", "number", "boolean", "choice", "secret"].includes(s.type), `settings.${s.key}: type is text, number, boolean, choice or secret`);
    must((s.type === "choice") === s.options.length > 0 && s.options.length <= 30 && s.options.every(o => line(o, 60)), `settings.${s.key}: "options" goes with type choice`);
    must(s.default === null || fits(s, s.default), `settings.${s.key}: the default does not fit the type`);
  }
  seen = new Set();
  for (const a of m.actions) {
    shape(a, "actions", { id: "string", name: "string", about: "string", changes: "boolean", input: "any?" });
    must(word(a.id, "_") && !seen.has(a.id), `actions: "${a.id}" is not a valid id, or is there twice`); seen.add(a.id);
    must(line(a.name, 60) && line(a.about, 400), `actions.${a.id}: name up to 60 characters, about up to 400`);
    a.input ??= { type: "object", properties: {} };
    must(a.input.type === "object" && object(a.input.properties) && Buffer.byteLength(JSON.stringify(a.input)) <= 8000, `actions.${a.id}: input is a JSON Schema with type object and properties`);
    must(!a.changes || !p.network || p.network.write, `actions.${a.id}: it changes things, so permissions.network needs "write": true`);
  }
  must(m.actions.length || m.on.length || m.schedule, "a plugin needs at least one of actions, on, schedule");
  return m;
}

// ---- the code ----

const js = source => stripTypeScriptTypes(source);
/** The plugin in a world with nothing but the language, as inside Ghost. */
async function load(dir, answer) {
  const world = vm.createContext(Object.create(null));
  world.__ghost = raw => { try { return JSON.stringify({ value: answer(JSON.parse(raw)) ?? null }); } catch (e) { return JSON.stringify({ error: e.message }); } };
  const run = vm.runInContext(readFileSync(PRELUDE, "utf8"), world), file = path.join(dir, "index.js");
  const module = new vm.SourceTextModule(readFileSync(file, "utf8"), { context: world, identifier: file, importModuleDynamically: () => { throw Error("import() is not available"); } });
  await module.link(name => { throw Error(`"${name}" cannot be imported: a plugin is one file. Bundle what you need into index.js`); });
  await module.evaluate();
  return { plugin: module.namespace.default, run };
}
async function check(dir) {
  const m = parse(readFileSync(path.join(dir, "plugin.json"), "utf8")), name = path.basename(path.resolve(dir));
  if (m.id !== name) throw Error(`id: it is "${m.id}", but the folder is called "${name}"`);
  const code = readFileSync(path.join(dir, "index.js"), "utf8"), ts = path.join(dir, "index.ts");
  if (Buffer.byteLength(code) > 100000) throw Error("index.js is longer than 100 KB");
  if (existsSync(ts) && js(readFileSync(ts, "utf8")) !== code) throw Error(`index.js is not the one of index.ts: run "build"`);
  const { plugin } = await load(dir, () => { throw Error("the code must not do anything until it is called"); });
  const f = (o, k, where) => { if (!o || !Object.hasOwn(o, k) || typeof o[k] !== "function") throw Error(`index.js: ${where} is not a function of "export default"`); };
  for (const a of m.actions) f(plugin?.actions, a.id, `actions.${a.id}`);
  for (const e of m.on) f(plugin?.on, e, `on.${e}`);
  if (m.schedule) f(plugin, "schedule", "schedule");
  return m;
}
const read = (file, or) => existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : or;
/** One request, made by another process because the code waits for the answer. */
function request(m, write, q) {
  const n = m.permissions.network; if (!n) throw Error("the plugin does not ask for the network: add permissions.network");
  const url = new URL(q.url);
  if (url.protocol !== "https:" || url.port || url.username || url.password) throw Error("only https addresses, without a port or a user");
  if (!n.hosts.includes(url.hostname)) throw Error(`host not allowed: ${url.hostname}. Name it in permissions.network.hosts`);
  for (const [k, v] of Object.entries(q.query ?? {})) if (v !== null) url.searchParams.append(k, typeof v === "string" ? v : JSON.stringify(v));
  const method = q.method.toUpperCase();
  if (!["GET", "HEAD"].includes(method) && !(write && n.write)) throw Error(`${method} changes things: here only GET is allowed. Mark the action with "changes": true and ask for permissions.network.write`);
  console.error(`→ ${method} ${url.origin}${url.pathname}`);
  const r = spawnSync(process.execPath, ["-e", `let s="";process.stdin.on("data",d=>s+=d).on("end",async()=>{const q=JSON.parse(s);const r=await fetch(q.url,{...q,redirect:"manual",signal:AbortSignal.timeout(15000)});console.log(JSON.stringify({status:r.status,headers:Object.fromEntries(r.headers),body:await r.text()}))})`],
    { input: JSON.stringify({ url: url.href, method, headers: q.headers, body: q.body ?? undefined }), encoding: "utf8", maxBuffer: 8e6 });
  if (r.status !== 0) throw Error("the server cannot be reached");
  return JSON.parse(r.stdout);
}
async function run(dir, what, more) {
  const m = await check(dir), local = path.join(dir, "store.local.json"), store = read(local, {}), saved = read(path.join(dir, "settings.local.json"), {});
  const settings = Object.fromEntries(m.settings.map(s => [s.key, saved[s.key] ?? s.default]));
  for (const s of m.settings) if (!s.optional && (settings[s.key] === null || settings[s.key] === "")) throw Error(`settings.local.json: "${s.key}" is missing (${s.label})`);
  const at = new Date().toISOString(), away = -new Date().getTimezoneOffset(), two = n => String(Math.trunc(Math.abs(n))).padStart(2, "0"), now = new Date(Date.now() + away * 60000).toISOString().slice(0, 19) + (away < 0 ? "-" : "+") + two(away / 60) + ":" + two(away % 60), event = { id: "example", type: what, at, chat: { id: "393330000000@s.whatsapp.net", name: "Giulia", group: false } };
  let job, write = true;
  if (what === "schedule") { if (!m.schedule) throw Error("plugin.json has no schedule"); job = { kind: "schedule" }; }
  else if (EVENTS.includes(what) && !m.actions.some(a => a.id === what)) {
    if (!m.on.includes(what)) throw Error(`plugin.json: "${what}" is not in "on"`);
    if (what === "message") event.message = { id: "1", at, from_me: false, sender: event.chat.id, sender_name: "Giulia", text: more ?? "Ciao!", media: null, file: null };
    else if (what === "call_ended") event.call = { id: "1", direction: "inbound", seconds: 60, connected: true };
    else Object.assign(event, { incoming: more ?? "Ciao!", reply: "Ciao a te" });
    job = { kind: "event", event };
  } else {
    const a = m.actions.find(a => a.id === what); if (!a) throw Error(`"${what}" is not one of: ${[...m.actions.map(a => a.id), ...m.on, ...m.schedule ? ["schedule"] : []].join(", ")}`);
    write = a.changes; job = { kind: "action", action: what, input: JSON.parse(more ?? "{}") };
  }
  const may = k => { if (!m.permissions[k]) throw Error(`the plugin does not ask for "${k}" in permissions`); };
  const answer = q => {
    switch (q.op) {
      case "log": return void console.error("  " + q.text);
      case "fetch": return request(m, write, q);
      case "tell": may("tell"); console.error(`✉ to you: ${m.name}: ${q.text}`); return true;
      case "draft": may("draft"); console.error(`✎ proposed for ${q.chat}: ${q.text}${q.why ? ` (${q.why})` : ""}`); return true;
      case "get": return store[q.key];
      case "set": if (q.value === null) delete store[q.key]; else store[q.key] = q.value; writeFileSync(local, JSON.stringify(store, null, 2)); return true;
      case "keys": return Object.keys(store).sort();
    }
  };
  const { plugin, run } = await load(dir, answer);
  console.log(JSON.stringify(JSON.parse(await run(plugin, JSON.stringify({ ...job, settings, now, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone }))), null, 2));
}
function create(id, ts) {
  if (!word(id, "-") || OWN.includes(id)) throw Error('The id has 2 to 40 lower case letters, digits or "-", and starts with a letter');
  const dir = path.join(COMMUNITY, id), from = path.join(HERE, "template"); if (existsSync(dir)) throw Error(`${dir} is already there`);
  const name = id.split("-").map(w => w[0].toUpperCase() + w.slice(1)).join(" ").slice(0, 40), code = readFileSync(path.join(from, "index.js"), "utf8").replace('import("../ghost")', 'import("../../ghost")');
  mkdirSync(dir, { recursive: true });
  writeFileSync(path.join(dir, "plugin.json"), readFileSync(path.join(from, "plugin.json"), "utf8").replace('"ID"', `"${id}"`).replace('"NAME"', JSON.stringify(name)));
  if (ts) {
    const typed = code.replace(/^\/\*\* @type.*\n/, 'import type { Ghost, Plugin } from "../../ghost";\n\n').replace("(input, ghost)", "(input: { repository?: string }, ghost: Ghost)").replace(/\n};\n$/, "\n} satisfies Plugin;\n");
    writeFileSync(path.join(dir, "index.ts"), typed); writeFileSync(path.join(dir, "index.js"), js(typed));
  } else writeFileSync(path.join(dir, "index.js"), code);
  const at = path.relative(process.cwd(), dir), tool = path.relative(process.cwd(), fileURLToPath(import.meta.url));
  console.log(`${at} is ready. Try it:\n  node ${tool} run ${at} latest_release`);
}

async function main([command, ...args]) {
  if (command === "new" && args[0]) return create(args[0], args.includes("--ts"));
  if (command === "build" && args[0]) return writeFileSync(path.join(args[0], "index.js"), js(readFileSync(path.join(args[0], "index.ts"), "utf8")));
  if (command === "run" && args[1]) return run(args[0], args[1], args[2]);
  if (command === "check") {
    const dirs = args.length ? args : existsSync(COMMUNITY) ? readdirSync(COMMUNITY, { withFileTypes: true }).filter(d => d.isDirectory()).map(d => path.join(COMMUNITY, d.name)) : [];
    for (const dir of dirs) try { const m = await check(dir); console.log(`✓ ${m.name} ${m.version}`); } catch (e) { console.error(`✗ ${dir}: ${e.message}`); process.exitCode = 1; }
    return;
  }
  console.log(HELP); if (command && command !== "help") process.exitCode = 1;
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  // Modules in a world of their own are behind a flag of Node.
  if (!vm.SourceTextModule) process.exit(spawnSync(process.execPath, ["--experimental-vm-modules", "--disable-warning=ExperimentalWarning", fileURLToPath(import.meta.url), ...process.argv.slice(2)], { stdio: "inherit" }).status ?? 1);
  try { await main(process.argv.slice(2)); } catch (e) { console.error(e.message); process.exitCode = 1; }
}
