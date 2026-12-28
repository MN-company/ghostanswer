import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {sourceCatalog} from './source-catalog.mjs';

const root = path.dirname(fileURLToPath(import.meta.url)), dist = path.join(root, 'dist');
const read = file => fs.readFileSync(path.join(dist, file), 'utf8');
const walk = dir => fs.readdirSync(dir, {withFileTypes: true}).flatMap(e => e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]);

assert.deepEqual(JSON.parse(read('tools.json')), sourceCatalog(), 'The published tools are those of the source');
assert.ok(read('index.html').includes('v' + sourceCatalog().version));

// Every guide is reachable, and every internal link leads somewhere.
for (const file of fs.readdirSync(path.join(root, 'content'))) assert.ok(fs.existsSync(path.join(dist, 'docs', file.replace('.md', ''), 'index.html')), 'Not in the menu: ' + file);
for (const file of walk(dist).filter(f => f.endsWith('.html'))) {
  for (const [, link] of fs.readFileSync(file, 'utf8').matchAll(/(?:href|src)="(\/[^"]*)"/g)) {
    const [page, id] = link.split('#'), target = path.join(dist, page, page.endsWith('/') ? 'index.html' : '');
    assert.ok(fs.existsSync(target), link + ' in ' + file);
    if (id) assert.ok(fs.readFileSync(target, 'utf8').includes('id="' + id + '"'), link + ' in ' + file);
  }
}

// Each guide is in English and in Italian, and the Italian landing page leads to Italian pages.
const guides = fs.readdirSync(path.join(root, 'content'));
for (const file of guides.filter(f => !f.endsWith('-it.md'))) assert.ok(guides.includes(file.replace('.md', '-it.md')), 'Not in Italian: ' + file);
assert.deepEqual([...read('index.html').matchAll(/href="(\/docs\/[^"]*)"/g)].map(m => m[1]).filter(l => !l.endsWith('-it/') && l !== '/docs/tools/'), []);

// Every command in the guide and on the public page exists, and the earlier name of the command still runs them.
const landings = ['index.html', 'en/index.html'].map(read);
const help = execFileSync('python3', [path.join(root, '../ghostanswer'), '--help'], {encoding: 'utf8'});
assert.equal(execFileSync(path.join(root, '../bea'), ['--help'], {encoding: 'utf8'}), help, './bea runs ./ghostanswer');
const text = ['../README.md', ...fs.readdirSync(path.join(root, 'content')).map(f => 'content/' + f)].map(f => fs.readFileSync(path.join(root, f), 'utf8')).concat(landings).join('\n');
const commands = [...text.matchAll(/\.\/(?:bea|ghostanswer) ([a-z-]+)/g)].filter(([, command]) => command);
assert.ok(commands.some(([full]) => full === './ghostanswer install'));
for (const [full, command] of commands) assert.ok(help.includes('./ghostanswer ' + command), 'Unknown command: ' + full);

// The public page: both languages, one name, the video only when it exists.
for (const page of landings) {
  assert.doesNotMatch(page, /\bbea\b/i, 'The earlier name is not on the public page');
  for (const lang of ['it', 'en', 'x-default']) assert.ok(page.includes('hreflang="' + lang + '"'), lang);
  assert.match(page, /id="level-propone"[^>]* checked/, 'Without scripts the page shows a draft');
  assert.equal(page.includes('<video'), fs.existsSync(path.join(root, 'assets/demo.mp4')));
}
assert.ok(landings[0].includes('<html lang="it">') && landings[1].includes('<html lang="en">'));

// The content security policy forbids inline styles and scripts.
for (const file of walk(dist).filter(f => f.endsWith('.html'))) {
  const html = fs.readFileSync(file, 'utf8');
  assert.doesNotMatch(html, /<[^>]+ style=|<style|<script(?![^>]* src=)|<[^>]+ on[a-z]+=/, 'Inline code in ' + file);
}
console.log('Tools, links, commands and public page verified');
