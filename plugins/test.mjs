// The command that checks a plugin agrees with Ghost itself, and what it makes works.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { parse } from "./plugin.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
test("the same descriptions are taken and refused, for the same reason", () => {
  const { base, cases } = JSON.parse(readFileSync(path.join(HERE, "../native/src/extension_cases.json"), "utf8"));
  for (const c of cases) {
    const raw = JSON.stringify({ ...base, ...c.with });
    if (c.wrong) assert.throws(() => parse(raw), e => e.message.includes(c.wrong), JSON.stringify(c)); else parse(raw);
  }
});
test("new, check, run and build", t => {
  const root = mkdtempSync(path.join(tmpdir(), "ghost-plugin-")); t.after(() => rmSync(root, { recursive: true }));
  for (const f of ["plugin.mjs", "ghost.d.ts", "template"]) cpSync(path.join(HERE, f), path.join(root, "plugins", f), { recursive: true });
  mkdirSync(path.join(root, "native/src"), { recursive: true }); cpSync(path.join(HERE, "../native/src/extension_ghost.js"), path.join(root, "native/src/extension_ghost.js"));
  const go = (...a) => { const r = spawnSync(process.execPath, ["plugins/plugin.mjs", ...a], { cwd: root, encoding: "utf8" }); return { code: r.status, out: r.stdout, err: r.stderr }; };
  assert.equal(go("new", "first").code, 0); assert.equal(go("new", "second", "--ts").code, 0); assert.equal(go("new", "first").code, 1);
  assert.match(go("check").out, /✓ First 1\.0\.0\n✓ Second 1\.0\.0/);
  const dir = path.join(root, "plugins/community/first"), put = (m, code) => { writeFileSync(path.join(dir, "plugin.json"), JSON.stringify({ ghost: 1, id: "first", name: "First", about: "Test", version: "1.0.0", ...m })); writeFileSync(path.join(dir, "index.js"), code); };
  put({ permissions: { messages: true, tell: true }, on: ["message"], settings: [{ key: "word", label: "Word", type: "text" }] }, `export default{on:{async message(e,g){const n=(await g.store.get("n")??0)+1;await g.store.set("n",n);await g.tell(e.message.text+n);return typeof process+typeof URL}}}`);
  assert.match(go("run", "plugins/community/first", "message", "ehi").err, /"word" is missing/);
  writeFileSync(path.join(dir, "settings.local.json"), '{"word":"x"}');
  assert.match(go("run", "plugins/community/first", "message", "ehi").err, /to you: First: ehi1/);
  const again = go("run", "plugins/community/first", "message", "ehi"); assert.match(again.err, /ehi2/); assert.equal(again.out, '"undefinedundefined"\n');
  const action = { id: "go", name: "Go", about: "Goes", changes: false }, one = body => `export default{actions:{async go(i,g){${body}}}}`;
  put({ permissions: { network: { hosts: ["api.example.com"] } }, actions: [action] }, one(`await g.fetch("https://other.example.com")`)); assert.match(go("run", "plugins/community/first", "go").err, /host not allowed: other\.example\.com/);
  put({ permissions: { network: { hosts: ["api.example.com"], write: true } }, actions: [action] }, one(`await g.fetch("https://api.example.com",{method:"POST"})`)); assert.match(go("run", "plugins/community/first", "go").err, /POST changes things/);
  put({ actions: [action] }, `export default{actions:{}}`); assert.match(go("check").err, /actions\.go is not a function/);
  put({ actions: [action] }, `import x from "lodash";export default{actions:{go(){}}}`); assert.match(go("check").err, /"lodash" cannot be imported/);
  const ts = path.join(root, "plugins/community/second/index.ts"); writeFileSync(ts, readFileSync(ts, "utf8") + "// more\n"); assert.match(go("check").err, /run "build"/); assert.equal(go("build", "plugins/community/second").code, 0); assert.match(go("check").out, /✓ Second/);
});
