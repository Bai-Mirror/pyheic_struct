#!/usr/bin/env node
// Every code the converter and the batch engine can give has words in both languages, and an unknown one never
// shows up as a bare code. usage: node scripts/check-text.mjs
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const here = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const read = f => fs.readFileSync(path.join(here, f), 'utf8');
const core = ['notice', 'convert', 'mp4'].map(f => read(`../../core/crates/motion-core/src/${f}.rs`)).join('\n');
// `drop("code", …)`, and the pairs `("code", important)` whose first part is handed to it
const losses = new Set(['file_date', 'earlier_spoiled']);
for (const m of core.matchAll(/\bdrop\(\s*"([a-z_]+)"/g)) losses.add(m[1]);
for (const m of core.matchAll(/[^\w]\(\s*"([a-z]+(?:_[a-z0-9]+)+)",\s*(?:true|false|!|photo\.)/g)) losses.add(m[1]);
// hints: every call in the whole core, and a call whose code cannot be read here is an error, too
const src = '../../core/crates/motion-core/src', hints = new Set();
let calls = 0;
for (const f of fs.readdirSync(path.join(here, src), { recursive: true }).filter(f => f.endsWith('.rs'))) {
  const text = read(path.join(src, f));
  calls += [...text.matchAll(/\.hint\(/g)].length + [...text.matchAll(/\bhints\s*\.\s*(?:push|extend|insert)\b/g)].length;
  for (const m of text.matchAll(/\.hint\(\s*"([a-z0-9_]+)"/g)) { hints.add(m[1]); calls--; }
}
const disk = read('crates/batch/src/disk.rs');
const problems = [...disk.slice(disk.indexOf('fn name(self)'), disk.indexOf('fn retry(self)')).matchAll(/=> "([a-z_]+)"/g)].map(m => m[1]);

const after = read('crates/batch/src/after.rs'), listed = after.slice(after.indexOf('pub const STAYS'));
const stays = [...listed.slice(0, listed.indexOf('];')).matchAll(/"([a-z_]+)"/g)].map(m => m[1]);

const bad = [];
if (stays.length < 24) bad.push('the reasons for an original to stay were not found: ' + stays);
if (!['movie_location', 'movie_time', 'movie_device', 'movie_lens', 'samsung_edit', 'maker_note', 'hdr_index', 'movie_layout'].every(c => losses.has(c))) bad.push('the list of codes was not found in the core: ' + [...losses]);
if (problems.length < 14) bad.push('the list of problems was not found: ' + problems);
if (!['no_capture_time', 'time_from_samsung_data', 'hdr_index_corrected', 'android_mark_unusual'].every(c => hints.has(c))) bad.push('the list of hints was not found in the core: ' + [...hints]);
// the one `push` inside `fn hint` itself
if (calls !== 1) bad.push(`${calls - 1} hints in the core are given in a way this script cannot read`);
const words = {};
for (const lang of ['zh-CN', 'en']) for (const os of ['mac', 'win']) {
  const box = { document: { documentElement: { lang, dataset: { os } } } };
  vm.runInNewContext(read('ui/js/text.js'), box);
  const other = box.loss('nobody_knows_this');
  if (!other[0] || !other[1] || /_/.test(other.join())) bad.push(`${lang}: an unknown code shows as ${other}`);
  const odd = box.hint('nobody_knows_this');
  if (odd[0] !== (lang === 'en' ? 'Other' : '其他') || odd[1]) bad.push(`${lang}: an unknown hint shows as ${odd}`);
  const still = box.stay('nobody_knows_this')[0];
  // it is looked at once, and may be changed or gone again: so that is told, and not what is there now. And it may
  // never have been away
  for (const one of [true, false]) { const x = box.stay('back', one).join(' | '); if (!/后来看|looked again/.test(x) || /现在|放回|\bnow\b|put back|back in/i.test(x)) bad.push(`${lang} stay back: speaks of now, or says that the user put it back: ${x}`); }
  // it looks the same whether it never moved or was put back: neither is claimed, and nothing of what is there now
  for (const one of [true, false]) { const x = box.stay('unclear', one).join(' | '); if (!/后来看过.*分不清.*没移成.*放回来.*自己移/.test(x) && !/looked again.*may never have moved.*put (it|them) back.*cannot be told.*yourself/.test(x) || /现在|\bnow\b/i.test(x)) bad.push(`${lang} stay unclear: does not say that it cannot be told, or speaks of now: ${x}`); }
  // what can happen to a single file is told without a MOV
  const two = ['shared', 'split', 'swapped'];
  for (const c of stays) if (!two.includes(c) && /MOV/.test(box.stay(c, true).join())) bad.push(`${lang} stay ${c}: speaks of a MOV where there is none`);
  for (const c of stays) if (box.stay(c)[0] === still) bad.push(`${lang} stay ${c}: has no entry of its own`);
  for (const [kind, list] of [['loss', losses], ['hint', hints], ['problem', problems], ['stay', stays], ['skip', ['iphone', 'samsung', 'coming']]]) for (const c of list) {
    const w = box[kind](c), text = w[0] + w[w.length - 1];
    if (!w[0] || !w[w.length - 1]) bad.push(`${lang} ${kind} ${c}: no words`);
    if (kind === 'loss' && w[0] === other[0]) bad.push(`${lang} loss ${c}: has no entry of its own`);
    if (kind === 'hint' && w[0] === odd[0]) bad.push(`${lang} hint ${c}: has no entry of its own`);
    if (/[a-z]_[a-z]/.test(text)) bad.push(`${lang} ${kind} ${c}: shows a code: ${text}`);
    if (/[\u4e00-\u9fff]/.test(text) !== (lang === 'zh-CN')) bad.push(`${lang} ${kind} ${c}: wrong language: ${text}`);
    (words[c] ??= []).push(w[0]);
  }
}
// Links: the page may only name addresses the program knows, the program knows exactly these, and the page itself
// has no right to open anything.
const rust = read('src-tauri/src/main.rs'), page = read('ui/js/app.js'), rights = JSON.parse(read('src-tauri/capabilities/main.json')).permissions;
const body = rust.slice(rust.indexOf('fn link(name'), rust.indexOf('fn open_link('));
const known = Object.fromEntries([...body.matchAll(/"(\w+)" => "([^"]+)"/g)].map(m => [m[1], m[2]]));
const want = { mail: 'mailto:stillmoves@nymiro.moe', issues: 'https://github.com/Bai-Mirror/pyheic_struct/issues', privacy: 'https://stillmoves.nymiro.moe/privacy.html' };
if (JSON.stringify(known) !== JSON.stringify(want)) bad.push('addresses differ: ' + JSON.stringify(known));
const linked = [...page.matchAll(/act\('link:(\w+)'\)/g)].map(m => m[1]);
if (linked.sort().join() !== Object.keys(want).sort().join()) bad.push('the page links to ' + linked);
if (!page.includes('stillmoves@nymiro.moe')) bad.push('the address cannot be read or copied');
if (!rights.includes('allow-open-link') || rights.some(r => /^(opener|shell|http)/.test(r))) bad.push('rights: ' + rights);
if (/https?:\/\/|mailto:/.test(page)) bad.push('the page has an address of its own');

// What has not been seen on a real phone is not claimed.
for (const f of ['ui/js/app.js', 'ui/js/text.js']) {
  const m = read(f).match(/.{0,12}(安卓系统|三星相册|真机|Samsung Gallery|real phones?).{0,12}/);
  if (m) bad.push(`${f}: a claim about real phones: ${m[0]}`);
}
console.log(`${losses.size} kinds of loss, ${hints.size} hints, ${problems.length} problems, ${stays.length} reasons to stay`);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
