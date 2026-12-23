#!/usr/bin/env node
// Does the page say what really happened? Real batches end, stop, are killed and opened again in every way
// (src-tauri/src/pages.rs), and here a browser without a window draws what the program would send for each of them.
// Then its words and numbers are compared with where the files are, and every list that it offers has to open.
// usage: STILLMOVES_PAGES=pages.json cargo test -p stillmoves-desktop the_window
//        node scripts/check-pages.mjs pages.json        needs Chrome, or another Chromium named in CHROME
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ui = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'ui');
const pages = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const kinds = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.woff2': 'font/woff2' };

const server = http.createServer((q, r) => {
  try {
    const f = path.join(ui, new URL(q.url, 'http://x').pathname), b = fs.readFileSync(f);
    r.writeHead(200, { 'content-type': kinds[path.extname(f)] ?? 'text/plain' }).end(b);
  } catch { r.writeHead(404).end(); }
}).listen(0, '127.0.0.1');
await new Promise(ok => server.once('listening', ok));

const home = fs.mkdtempSync(path.join(os.tmpdir(), 'stillmoves-pages-'));
const browser = spawn(chrome, ['--headless', '--remote-debugging-port=0', `--user-data-dir=${home}`, '--no-first-run', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
const address = await new Promise((ok, no) => {
  let s = '';
  browser.stderr.on('data', d => { s += d; const m = s.match(/ws:\/\/\S+/); if (m) ok(m[0]); });
  browser.on('error', no).on('exit', () => no(new Error(s)));
});
const ws = new WebSocket(address), waiting = new Map(), listeners = new Set();
await new Promise(ok => { ws.onopen = ok; });
ws.onmessage = e => {
  const m = JSON.parse(e.data);
  if (!m.id) return listeners.forEach(f => f(m));
  const [ok, no] = waiting.get(m.id);
  waiting.delete(m.id);
  if (m.error) no(new Error(JSON.stringify(m.error))); else ok(m.result);
};
let last = 0;
const send = (method, params = {}, sessionId) => new Promise((ok, no) => { waiting.set(++last, [ok, no]); ws.send(JSON.stringify({ id: last, method, params, sessionId })); });

/** Runs in the page before its own scripts: the program's side, for a batch that has come to rest. */
function program({ state, lists, os, zh, me }) {
  const mark = () => { const e = document.documentElement; if (e) { e.dataset.os = os; e.lang = zh ? 'zh-CN' : 'en'; } return !!e; };
  if (!mark()) new MutationObserver((_, m) => { if (mark()) m.disconnect(); }).observe(document, { childList: true });
  const codes = r => [r.why ?? r.code].concat((r.notes ?? []).map(n => n.code), r.keep ? 'keep' : 'minor');
  window.__TAURI__ = {
    event: { listen: async () => {} },
    core: {
      invoke: async (n, a) => {
        if (n === 'state') return structuredClone(state);
        if (n === 'ready') window.__ready = me;
        if (n === 'space') return window.__space;
        if (n === 'reveal' || n === 'reveal_new') return window.__shown;
        if (!lists[n]) return null;
        const all = lists[n].rows, k = a.filter.kinds, rows = all.filter(r => !k.length || codes(r).some(c => k.includes(c)));
        return { rows, shown: rows.length, all: all.length, retry: rows.filter(r => r.retry).length };
      },
    },
  };
}
/** In the page: opens every list that is offered, and comes back. */
async function open() {
  const main = document.querySelector('#main'), nap = () => new Promise(r => setTimeout(r, 0));
  const offered = () => [...main.querySelectorAll('[data-act]')].map(b => b.dataset.act).filter(a => /^(stays|problems|losses|skips|hints)\b/.test(a));
  // what it says when the system has shown a place, when that is gone, and when it could not be opened
  const show = async b => {
    const said = {};
    for (const r of ['yes', 'gone', 'failed']) { window.__shown = r; b.click(); await nap(); said[r] = document.querySelector('#toast').innerText; document.querySelector('#toast').innerHTML = ''; }
    return said;
  };
  const out = { text: main.innerText, bar: document.querySelector('#sub').textContent, acts: [...main.querySelectorAll('[data-act]')].map(b => b.dataset.act), lists: {}, shows: {} };
  // before originals move, the numbers are shown once more
  const start = main.querySelector('[data-act="start"]');
  if (window.__TAURI__ && start && document.querySelector('.f2-review')) {
    out.space = {};
    for (const s of ['enough', 'tight', 'off', 'unknown', null]) {
      window.__space = s; start.click(); await nap(); await nap();
      out.space[s] = document.querySelector('#overlay').innerText;
      document.querySelector('#overlay [data-act="close"]').click(); await nap();
    }
    start.click(); await nap();
    out.dialog = document.querySelector('#overlay').innerText; out.buttons = [...document.querySelectorAll('#overlay [data-act]')].map(b => b.dataset.act);
    document.querySelector('#overlay [data-act="close"]').click(); await nap();
  }
  const folder = main.querySelector('[data-act="new"]');
  if (folder) out.shows.new = await show(folder);
  for (const act of new Set(offered())) {
    main.querySelector(`[data-act="${act}"]`).click();
    for (let i = 0; i < 4; i++) await nap();
    const chips = [...main.querySelectorAll('.rn-chip')].map(c => [c.dataset.act.slice(5), +c.textContent.match(/([\d,]+)\s*$/)[1].replace(',', '')]);
    out.lists[act] = { open: !!main.querySelector('#list'), rows: main.querySelectorAll('[data-row]').length, chips, retry: !!main.querySelector('#retry'), can: main.querySelector('#retry-button')?.disabled === false, note: main.querySelector('#retry-note:not([hidden])')?.innerText ?? '', why: main.querySelector('#why')?.textContent ?? '' };
    const row = main.querySelector('[data-act^="reveal:"]');
    if (row) out.shows.reveal = await show(row);
    main.querySelector('[data-act="back"]')?.click();
    await nap();
  }
  return out;
}

const bad = [], seen = {};
async function tab() {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  await send('Runtime.enable', {}, sessionId);
  await send('Page.enable', {}, sessionId);
  // a page that is not in front cannot turn over from day to night
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] }, sessionId);
  return sessionId;
}
let turn = 0;
async function look(sessionId, { name, state, lists, truth, then }, zh, win) {
  const me = ++turn, errors = [], s = (m, p) => send(m, p, sessionId);
  const hear = m => { if (m.sessionId === sessionId && m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description ?? 'an error'); };
  listeners.add(hear);
  const run = async expression => {
    const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description);
    return r.result.value;
  };
  const st = { ...state, zh, os: win ? 'win' : 'mac' };
  const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: st, lists: Object.fromEntries(Object.entries(lists).map(([k, rows]) => [k, { rows }])), os: st.os, zh, me })})` });
  await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
  for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) {
    if (i > 1500) throw new Error(`${name}: never ready ${errors}`);
    await new Promise(r => setTimeout(r, 20));
  }
  const p = await run(`(${open})()`);
  await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  listeners.delete(hear);

  const T = state.tally, n = { here: 0, trash: 0, apart: 0, lost: 0, user: 0, ...truth }, text = p.text.replace(/\s+/g, ' ');
  const wrong = what => bad.push(`${name} [${state.stage}${state.stop ? ' ' + state.stop : ''}, ${zh ? 'zh' : 'en'}, ${st.os}]: ${what}`);
  errors.forEach(wrong);
  if (/undefined|NaN|null|\[object/.test(text)) wrong('not words: ' + text);
  if (/(^|\s)[。，]|(^|\s)[.,] /.test(text)) wrong('a sentence without a beginning: ' + text.match(/(^|\s)[。，.,].{0,20}/)[0]);
  const elsewhere = n.trash + n.apart + n.lost;
  // of the photos without their movie, those that the page does not already mention as lost or interrupted
  const others = n.user + Math.max(0, n.apart - T.vanished - T.cut);
  const claims = zh ? [
    [/(?<!这些的)原片(没动|还没动)/, elsewhere], [/原片都在原处|原片都还在/, elsewhere + n.user], [/原片都留着/, n.user], [/别的都在原处/, others],
  ] : [
    [/(?<!Their |The )originals are untouched|(?<!Their )The originals are untouched/, elsewhere], [/All originals are where|originals are all there/, elsewhere + n.user], [/not converted are all kept/, n.user], [/the others are where they were/, others],
  ];
  for (const [re, not] of claims) if (not && re.test(text)) wrong(`says “${text.match(re)[0]}”, but the truth is ${JSON.stringify(n)}`);
  if (!zh && /[\u4e00-\u9fff]/.test(text.replace(/[-“]?照样”?/g, ''))) wrong('Chinese in English: ' + text.match(/.{0,20}[\u4e00-\u9fff]+/)[0]);
  // gone, and no word about it?
  const cut = zh ? /被打断/ : /interrupted/, away = state.stop === 'source_gone';
  if (n.lost && !away && !(zh ? /下落不明|不在原处，也没法确认/ : /not accounted for|not confirmed to be/).test(text) && !cut.test(text)) wrong('not a word about what is lost');
  if (n.apart && !away && !(zh ? /分开了|下落不明|不在原处，也没法确认/ : / apart|not accounted for|not confirmed to be/).test(text) && !cut.test(text)) wrong('not a word about a photo without its movie');
  if (T.cut && !away && !cut.test(text)) wrong('not a word about the one that was interrupted');
  if (T.vanished && !p.acts.includes('stays:vanished')) wrong('no way to see which are lost');
  // what is said before starting, and what then happened
  if (then) {
    seen.before = (seen.before ?? 0) + 1;
    const d = (p.dialog ?? '').replace(/\s+/g, ' '), get = re => +(d.match(re)?.[1] ?? 0), none = zh ? /这批的原片都会留下/ : /[Aa]ll originals of this batch will stay/;
    const most = get(zh ? /最多移走 (\d+) 张/ : /At most (\d+) photos? moved/), stay = get(zh ? /一定留下 (\d+) 张/ : /(\d+) photos? always stays?/);
    const lose = get(zh ? /(\d+) 张会丢东西/ : /(\d+) loses? something/), share = get(zh ? /(\d+) 张和别的照片共用/ : /(\d+) shares? /);
    if (most + stay !== T.total) wrong(`at most ${most} and ${stay} for certain are not ${T.total}: ${d}`);
    if (most !== then.moved || stay !== then.stayed) wrong(`said ${most} and ${stay}, but ${then.moved} moved and ${then.stayed} stayed`);
    if (lose !== (then.by.lost ?? 0) || share !== (then.by.shared ?? 0)) wrong(`said ${lose} lose and ${share} share, but ${JSON.stringify(then.by)}`);
    if (none.test(d) !== !then.moved || none.test(text) !== !then.moved) wrong('all stay, or not? ' + d);
    // the trash is only called too small where it is
    const says = zh ? { enough: /回收站放得下/, tight: /可能不够放/, off: /设成了直接删除/, unknown: /每移一张以前都会查/ } : { enough: /has room for them now/, tight: /may not have room/, off: /set to delete at once/, unknown: /Before each one, the room/ };
    for (const [s, x] of Object.entries(p.space)) for (const [k, re] of Object.entries(says)) if (re.test(x) !== (win && !!then.moved && k === (s === 'null' ? 'unknown' : s))) wrong(`room is ${s}, but it says: ${x}`);
    if (p.buttons.includes('go') !== !!then.moved) wrong('buttons: ' + p.buttons);
    if (stay && !(zh ? new RegExp(`(一定留下 ${stay} 张|都会留下)`) : new RegExp(`(Staying for certain: ${stay} photo|will stay)`)).test(text)) wrong(`the page does not say that ${stay} stay: ${text}`);
  }
  // everything is converted, but not everything is done
  if (/^(stopped|resume)$/.test(state.stage) && T.total === T.done + T.failed) {
    const all = text + ' ' + p.bar, move = zh ? /(\d+) 张原片(?:还)?没移/ : /(\d+) originals? not moved/, photos = zh ? /(\d+) 张还没放进“照片”/ : /(\d+) photos? not in Photos yet/;
    seen[`${state.stage} after converting`] = (seen[`${state.stage} after converting`] ?? 0) + 1;
    if (all.includes('100%') || new RegExp(`${T.total} / ${T.total}\\b`).test(all)) wrong('looks finished: ' + all);
    if (!/^(vanished|photos_denied)$/.test(state.stop)) for (const [re, n] of [[move, T.to_move], [photos, T.not_in_photos]]) if (+(text.match(re)?.[1] ?? 0) !== n) wrong(`left to do: ${text.match(re)?.[0]}, really ${n}`);
    if (state.stop === 'paused' && T.to_move + T.not_in_photos && !move.test(p.bar) && !photos.test(p.bar)) wrong(`the title only says “${p.bar}”`);
  }
  // the numbers
  if (zh && state.plan.trash) {
    const num = re => { const m = text.match(re); return m && +m[1]; }, is = (what, got, want) => { if (got !== null && got !== want) wrong(`${what}: ${got}, really ${want}`); };
    const lost = num(/下落不明 (\d+) 张/) ?? num(/(\d+) 张的原片不在原处，也没法确认/) ?? 0;
    const moved = num(/原片(?:已经)?移到(?:废纸篓|回收站) (\d+) 张/);
    // what went without a note is in the trash, but only said to be lost
    if (moved !== null && (moved > n.trash || moved + lost + n.apart < n.trash + n.lost)) wrong(`moved ${moved}, lost ${lost}, really ${JSON.stringify(n)}`);
    is('lost', lost, T.vanished);
    if (state.stage === 'finished' && T.done) {
      const kept = num(/留下 (\d+) 张/), gone = num(/早就不在原处 (\d+) 张/) ?? 0;
      if (kept === null || moved === null) wrong('no bill of the originals');
      is('kept', kept, n.here + n.apart + n.trash + n.lost - moved - lost - T.left - T.before);
      is('gone before', gone, n.user);
      if (moved + kept + lost + gone !== T.done + T.failed) wrong('the originals do not add up');
    }
  }
  for (const [act, said] of Object.entries(p.shows)) {
    seen[`${state.stage} ${act}`] = (seen[`${state.stage} ${act}`] ?? 0) + 1;
    const gone = zh ? /不在了/ : /is gone/, there = zh ? /还在，.*没能打开/ : /still there.*could not open/;
    if (said.yes || !gone.test(said.gone) || there.test(said.gone) || !there.test(said.failed) || gone.test(said.failed) || /undefined/.test(said.failed)) wrong(`${act} says ${JSON.stringify(said)}`);
  }
  // every list
  for (const [act, l] of Object.entries(p.lists)) {
    const [list, kind] = act.split(':');
    seen[`${state.stage} ${act}`] = (seen[`${state.stage} ${act}`] ?? 0) + 1;
    if (!l.open) { wrong(`${act} does not open`); continue; }
    if (!l.rows) wrong(`${act} is empty`);
    if (list === 'stays') {
      const want = kind ? T.stay_by[kind] : lists.stays.length;
      if (l.rows !== want) wrong(`${act}: ${l.rows} rows, not ${want}`);
      for (const [k, v] of l.chips) { const c = lists.stays.filter(r => r.why === k).length; if (c !== v) wrong(`${act}: ${k} ${v}, really ${c}`); }
    }
    if (l.retry && state.stage === 'resume') wrong('offers to try again, which it cannot do now');
    // trying again goes on with moving originals, if that was chosen
    if (list === 'problems') {
      const moves = l.can && state.plan.trash && !T.vanished;
      if (moves) seen[`${state.stage} try again and move`] = (seen[`${state.stage} try again and move`] ?? 0) + 1;
      if (moves !== (zh ? /原片也会移到(废纸篓|回收站)/ : /originals go to the/).test(l.note)) wrong(`${act}: trying again ${moves ? 'moves originals' : 'moves nothing'}, but it says “${l.note}”`);
    }
    if (T.failed_by.missing && (zh ? /都还在/ : /all still there/).test(l.why)) wrong(`${act} says “${l.why}”`);
  }
}

/** In the page: draws a list with every reason there is, and measures whether its labels stay in their places. */
async function measure(names) {
  const main = document.querySelector('#main'), nap = () => new Promise(r => setTimeout(r, 0)), out = { wide: 0, tags: 0, wrong: [] };
  await document.fonts.ready;
  for (const view of names) {
    main.querySelector(`[data-act^="${view}"]`).click();
    for (let i = 0; i < 4; i++) await nap();
    const box = e => e.getBoundingClientRect(), all = [...main.querySelectorAll('.zy-issues > li')].filter(li => li.offsetParent);
    for (const li of all) {
      const head = li.classList.contains('zy-issues__head'), parts = [...li.children].filter(c => c.textContent.trim() || c.children.length);
      const say = what => out.wrong.push(`${view} at ${innerWidth}: “${(head ? li : li.querySelector('.zy-issue__kind')).innerText}” ${what}`);
      parts.forEach((a, i) => parts.slice(i + 1).forEach(b => { const p = box(a), q = box(b); if (p.left < q.right - .5 && q.left < p.right - .5 && p.top < q.bottom - .5 && q.top < p.bottom - .5) say('places overlap'); }));
      for (const e of head ? li.children : li.querySelectorAll('.rn-tag')) {
        const place = box(head ? e : e.parentNode), r = document.createRange(); r.selectNodeContents(e); const text = box(r), t = box(e);
        out.tags++;
        if (t.right > place.right + .5 || t.left < place.left - .5 || t.bottom > place.bottom + .5) say('is larger than its place');
        if (text.right > t.right + .5 || text.bottom > t.bottom + .5) say('does not fit into its label');
      }
      if (head) out.wide++;
    }
    if (main.scrollWidth > main.clientWidth) out.wrong.push(`${view} at ${innerWidth}: wider than the window`);
    out.why ??= main.querySelector('#why')?.textContent;
    main.querySelector('[data-act="back"]').click(); await nap();
  }
  return out;
}
/** Every reason of every list, in both languages and at several widths. */
async function layout(sessionId) {
  const text = fs.readFileSync(path.join(ui, 'js/text.js'), 'utf8');
  const codes = f => { const s = text.slice(text.indexOf(`function ${f}(code)`)); return [...s.slice(0, s.indexOf('\n}')).matchAll(/^    ([a-z_]+): \[/gm)].map(m => m[1]); };
  const at = (i, o) => ({ i, name: `20261224_${100000 + i}.heic`, folder: 'DCIM/Camera/2026 New Zealand', detail: '', retry: true, ...o });
  const by = l => Object.fromEntries(l.map(c => [c, 1])), base = pages.find(p => p.state.stage === 'finished' && p.state.plan.trash).state;
  const [problems, stays, losses, hints] = ['problem', 'stay', 'loss', 'hint'].map(codes);
  if (problems.length < 15 || stays.length < 19 || losses.length < 16 || hints.length < 4) bad.push('the reasons were not found in text.js');
  const T = { ...base.tally, total: 60, done: 40, failed: 20, before: 0, before_by: {}, failed_by: by(problems.filter(c => c !== 'coming')), stayed: 19, stay_by: by(stays), keep: 9, keep_by: by(losses), hinted: 4, hint_by: by(hints), skipped: 1, vanished: 1, minor: 1, to_move: 0 };
  const lists = {
    problems: problems.map((code, i) => at(i, { code })), stays: stays.map((why, i) => at(i, { why, made: [] })),
    losses: losses.map((code, i) => at(i, { keep: true, notes: [{ code, important: true, detail: 'x' }] })), hints: hints.map((code, i) => at(i, { notes: [{ code, detail: 'x' }] })),
    skips: ['iphone', 'samsung', 'coming'].map((why, i) => at(i, { why, maker: 'Xiaomi' })),
  };
  let tags = 0;
  for (const zh of [true, false]) for (const os of ['mac', 'win']) for (const width of [640, 1024, 1080, 1600]) {
    const me = ++turn, s = (m, p) => send(m, p, sessionId);
    await s('Emulation.setDeviceMetricsOverride', { width, height: 720, deviceScaleFactor: 1, mobile: false });
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: { ...base, tally: T, zh, os }, lists: Object.fromEntries(Object.entries(lists).map(([k, rows]) => [k, { rows }])), os, zh, me })})` });
    await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
    const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('the lists: never ready'); await new Promise(r => setTimeout(r, 20)); }
    const m = await run(`(${measure})(['problems', 'stays', 'losses', 'hints', 'skips'])`);
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    tags += m.tags;
    m.wrong.forEach(w => bad.push(`${zh ? 'zh' : 'en'} ${os}, ${w}`));
    if ((width >= 1024) !== m.wide > 0) bad.push(`at ${width} the names of the columns are ${m.wide ? '' : 'not '}there`);
    // the columns have names only in a wide window, so nothing may refer to them
    if (/怎么办|右边|on the right/.test(m.why)) bad.push(`at ${width} it says “${m.why}”`);
  }
  await send('Emulation.clearDeviceMetricsOverride', {}, sessionId);
  return tags;
}

let count = 0, tags = 0;
const jobs = pages.flatMap(p => [[true, false], [true, true], [false, false]].map(([zh, win]) => [p, zh, win]));
// Photos is only on the Mac
const todo = jobs.filter(([p, , win]) => !win || p.state.plan.place !== 'library');
try {
  tags = await layout(await tab());
  await Promise.all(Array.from({ length: 4 }, async () => { const t = await tab(); for (let j; (j = todo.shift());) { await look(t, ...j); count++; } }));
} finally {
  const over = new Promise(ok => browser.on('exit', ok));
  ws.close(); browser.kill(); await over; server.close();
  fs.rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}

// what has to have been tried, or the checks above mean nothing
for (const need of ['before', 'stopped stays:vanished', 'finished stays:vanished', 'resume stays:vanished', 'finished stays:split', 'stopped stays:split', 'resume stays:split', 'resume problems', 'finished new', 'finished reveal', 'finished try again and move', 'stopped after converting', 'resume after converting']) if (!seen[need]) bad.push(`never tried: ${need}`);
console.log(`${pages.length} endings, ${count} pages, ${tags} labels measured, lists opened: ${Object.entries(seen).map(x => x.join(' ')).join(', ')}`);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
