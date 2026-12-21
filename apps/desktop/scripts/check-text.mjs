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
const disk = read('crates/batch/src/disk.rs');
const problems = [...disk.slice(disk.indexOf('fn name(self)'), disk.indexOf('fn retry(self)')).matchAll(/=> "([a-z_]+)"/g)].map(m => m[1]);

const bad = [];
if (!['movie_location', 'movie_time', 'movie_device', 'movie_lens', 'samsung_edit', 'maker_note', 'hdr_index', 'movie_layout'].every(c => losses.has(c))) bad.push('the list of codes was not found in the core: ' + [...losses]);
if (problems.length < 14) bad.push('the list of problems was not found: ' + problems);
const words = {};
for (const lang of ['zh-CN', 'en']) for (const os of ['mac', 'win']) {
  const box = { document: { documentElement: { lang, dataset: { os } } } };
  vm.runInNewContext(read('ui/js/text.js'), box);
  const other = box.loss('nobody_knows_this');
  if (!other[0] || !other[1] || /_/.test(other.join())) bad.push(`${lang}: an unknown code shows as ${other}`);
  for (const [kind, list] of [['loss', losses], ['problem', problems]]) for (const c of list) {
    const w = box[kind](c), text = w[0] + w[w.length - 1];
    if (!w[0] || !w[w.length - 1]) bad.push(`${lang} ${kind} ${c}: no words`);
    if (kind === 'loss' && w[0] === other[0]) bad.push(`${lang} loss ${c}: has no entry of its own`);
    if (/[a-z]_[a-z]/.test(text)) bad.push(`${lang} ${kind} ${c}: shows a code: ${text}`);
    if (/[\u4e00-\u9fff]/.test(text) !== (lang === 'zh-CN')) bad.push(`${lang} ${kind} ${c}: wrong language: ${text}`);
    (words[c] ??= []).push(w[0]);
  }
}
console.log(`${losses.size} kinds of loss, ${problems.length} problems`);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
