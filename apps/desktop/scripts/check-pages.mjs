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
  // what the batch has come to later on
  window.__later = l => { lists = l; };
  window.__TAURI__ = {
    event: { listen: async (n, f) => { if (n === 'state') window.__take = f; if (n === 'drag') window.__drag = f; } },
    core: {
      invoke: async (n, a) => {
        if (n === 'state') return structuredClone(state);
        if (n === 'try_dest') return new Promise(ok => { (window.__tries ??= []).push([a.parent, ok]); });
        if (n === 'ready') window.__ready = me;
        if (n === 'space') return window.__space;
        if (n === 'stop_here') return window.__noted;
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
    out.lists[act] = { open: !!main.querySelector('#list'), rows: main.querySelectorAll('[data-row]').length, each: [...main.querySelectorAll('[data-row]')].map(r => r.innerText), chips, retry: !!main.querySelector('#retry'), text: main.innerText, can: main.querySelector('#retry-button')?.disabled === false, note: main.querySelector('#retry-note:not([hidden])')?.innerText ?? '', why: main.querySelector('#why')?.textContent ?? '' };
    const row = main.querySelector('[data-act^="reveal:"]');
    if (row) out.shows.reveal = await show(row);
    main.querySelector('[data-act="back"]')?.click();
    await nap();
  }
  // “Stop Here”: what the program answers is whether that could be noted
  const here = main.querySelector('[data-act="here"]');
  if (window.__TAURI__ && here) {
    out.here = {};
    for (const noted of [true, false]) { window.__noted = noted; here.click(); await nap(); await nap(); out.here[noted] = document.querySelector('#toast').innerText; document.querySelector('#toast').innerHTML = ''; }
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
async function look(sessionId, { name, state, lists, truth, then, again, goes, turns }, zh, win) {
  const me = ++turn, errors = [], s = (m, p) => send(m, p, sessionId);
  const hear = m => { if (m.sessionId === sessionId && m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description ?? 'an error'); };
  listeners.add(hear);
  const run = async expression => {
    const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description);
    return r.result.value;
  };
  const st = { ...state, zh, os: win ? 'win' : 'mac' };
  // one folder among several; which one the engine names is tried in crates/batch/tests/flow.rs
  if (st.shut && !/\.stillmoves-imported$/.test(st.shut)) st.shut += '/only this one';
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
  const others = n.user + Math.max(0, n.apart - T.vanished - T.cut - ((zh ? /又有了/ : /there again/).test(text) ? T.stay_by.swapped ?? 0 : 0));
  const claims = zh ? [
    [/(?<!这些的|它的)原片(没动|还没动)/, elsewhere], [/原片都在原处|原片都还在/, elsewhere + n.user], [/原片都留着/, n.user], [/别的都在原处/, others], [/一张都没移/, elsewhere],
  ] : [
    [/(?<!Their |The )originals are untouched|(?<!Their )The originals are untouched/, elsewhere], [/All originals are where|originals are all there/, elsewhere + n.user], [/not converted (are all|is) kept/, n.user], [/the others are where they were/, others], [/ None\./, elsewhere],
  ];
  for (const [re, not] of claims) if (not && re.test(text)) wrong(`says “${text.match(re)[0]}”, but the truth is ${JSON.stringify(n)}`);
  if (!zh && /[\u4e00-\u9fff]/.test(text.replace(/[-“]?照样”?/g, ''))) wrong('Chinese in English: ' + text.match(/.{0,20}[\u4e00-\u9fff]+/)[0]);
  // gone, and no word about it?
  const cut = zh ? /被打断/ : /interrupted/, away = /^source_/.test(state.stop);
  if (n.lost && !away && !(zh ? /下落不明|不在原处，也没法确认|原处的文件变了|原处的文件已经不是原来那个|看不到还在不在/ : /not accounted for|not confirmed to be|different file in|could not be looked at/).test(text) && !cut.test(text)) wrong('not a word about what is lost');
  if (n.apart && !away && !(zh ? /分开了|又有了|下落不明|不在原处，也没法确认|原处的文件变了|原处的文件已经不是原来那个|看不到还在不在/ : / apart|there again|not accounted for|not confirmed to be|different file in|could not be looked at/).test(text) && !cut.test(text)) wrong('not a word about a photo without its movie');
  const busy = state.stage === 'working';
  if (T.cut && !away && !busy && !cut.test(text)) wrong('not a word about the one that was interrupted');
  // each kind of doubt has its own words, and only where it is true
  const kinds = {
    vanished: zh ? /下落不明|不在原处，也没法确认|(?<!放新文件的地方)不见了/ : /not accounted for|not confirmed to be|[Nn]ot where (it|they) w|disappeared/,
    altered: zh ? /原处的文件变了|原处的文件已经不是原来那个|变了样/ : /different file in|not the original any more|not the same any more/i,
    unseen: zh ? /看不到还在不在/ : /could not be looked at/i,
  };
  for (const [k, re] of Object.entries(kinds)) {
    const n = T.stay_by[k] ?? 0, there = lists.stays?.find(r => r.why === k);
    if (n && !busy && !away) { seen[`${state.stage} says ${k}`] = 1; if (!p.acts.includes('stays:' + k)) wrong(`no way to see which are ${k}`); if (!re.test(text)) wrong(`not a word about ${k}`); }
    if (!n && !away && re.test(text)) wrong(`says “${text.match(re)[0]}”, but none is ${k}`);
    if (!n !== !there) wrong(`${k}: ${n}, and the list has ${there ? 'one' : 'none'}`);
    const l = p.lists['stays:' + k]?.text;
    // what is known to be in the trash is named, and that it can be put back
    if (there?.went.length && l) { seen[`${k}, and its movie went`] = 1; if (!there.went.every(f => l.includes(f)) || !(zh ? /已经移到.*可以放回原处/ : /has moved to .* can be put back/).test(l)) wrong(`${k}: does not say that ${there.went} can be put back`); }
    if (l && !there.went.length && (zh ? /可以放回原处/ : /can be put back/).test(l)) wrong(`${k}: says that something can be put back`);
  }
  // one that was missing and is there again: that is said wherever it counts, and what is in the list agrees
  if (T.stay_by.back && !busy) {
    seen[`${state.stage} says back`] = 1;
    if (state.stage !== 'finished' && !(zh ? /后来看到在原处/ : /found in place later/i).test(text)) wrong('not a word about the one that is back');
    if (state.stage === 'finished' && !(zh ? /后来看到在原处/ : /found in place later/i).test(text)) wrong('the bill does not say that one is back');
    if ((zh ? /放回原处了|内容没变过/ : /back in place|content is unchanged/i).test(text)) wrong('says what is there now, or that it was away');
    if (lists.stays.filter(r => r.why === 'back').length !== T.stay_by.back) wrong('the list does not have the one that is back');
  }
  if (T.stay_by.swapped && !busy) { seen.swapped = 1; if (!away && !(zh ? /又有了/ : /there again/).test(text)) wrong('not a word about the MOV that is there again'); }
  // its move was cut off, and it was in its place: why it stays is said on every page and in the list
  if (T.stay_by.unclear && !busy) {
    seen[`${state.stage} says unclear`] = 1;
    if (!away && !(zh ? /分不清是没移成，还是你放回来的.*自己移/ : /cannot be told whether .* put (it|them) back.* yourself/).test(text)) wrong('does not say why the one that was interrupted stays');
    if (lists.stays.filter(r => r.why === 'unclear').length !== T.stay_by.unclear) wrong('the list does not have the one that was interrupted');
  }
  // before the user goes on: it will stay, and that is said on the page and in the list
  if (T.cut && !away && /^(stopped|resume)$/.test(state.stage)) {
    seen[`${state.stage}, one is cut off`] = 1;
    if (!(zh ? /被打断了，接着来会先看一看，还在原处的就留下、不再移|接着来还是停下，都不会再移：还在原处的就留在原处，因为分不清/ : /interrupted while moving \(when you go on, what is still in its place stays there\)|whether you go on or stop: what is still in its place stays there, because it cannot be told/).test(text)) wrong('does not say that the one that was interrupted will stay');
    const rows = lists.stays.filter(r => r.cut), l = p.lists.stays;
    if (!rows.length) wrong('the list does not know which one was interrupted');
    if (l && !(zh ? /还在原处的就留下，不再移/ : /what is still in its place stays there/).test(l.text)) wrong('the list does not say that the one that was interrupted will stay');
    if (state.stage === 'resume' && T.to_move === T.cut && !turns && !T.not_in_photos && !T.vanished && !state.ended) { seen['only the one that is cut off'] = 1; if (!(zh ? /接着来不会再移原片/ : /No more originals move/).test(text)) wrong('says that more originals move'); }
  }
  if ((zh ? /跟着移/ : /other follows/).test(text)) wrong('says that the other one follows');
  if (away && T.cut && !(zh ? /就说不准它怎么样了/ : /it stays uncertain/).test(text)) wrong('promises something about the one that cannot be looked at');
  // nothing is stopped yet: when the user leaves, the disk may still be away
  if (!away && T.cut && (zh ? /都不会再移/ : /whether you go on or stop/).test(text) && !(zh ? /就说不准它怎么样了/ : /it stays uncertain/).test(text)) wrong('promises what becomes of it, whether it can be looked at or not');
  // files that could not be cleaned: said where, or not at all
  if (/stopped|finished/.test(state.stage)) {
    const half = (zh ? /没转完的半截文件/ : /Half-written files may be left/).test(text);
    const kept = (zh ? /旁边没有照片，照样没动/ : /next to (it|them) and (was|were) left alone/).test(text);
    if (kept !== state.unsure.length > 0 || !state.unsure.every(h => text.includes(h))) wrong('what it says of movies that were left is not so');
    if (kept) { seen[`${state.stage}, movies left`] = 1; if ((zh ? /没有留下半截/ : /no half-written files are left/i).test(text)) wrong('says that nothing half is left, and that a movie is'); }
    const temporary = (zh ? /可能还有没删掉的临时文件/ : /Temporary files may be left/).test(text);
    if (temporary !== state.parts.length > 0 || !state.parts.every(h => text.includes(h))) wrong('what it says of temporary files is not so');
    if (temporary) { seen[`${state.stage}, temporary files`] = 1; if ((zh ? /没有留下半截/ : /no half-written files are left/i).test(text)) wrong('says that nothing half is left, and that temporary files are'); }
    // nobody knows whose it is, so nothing is said of another copy
    if (kept && (!(zh ? /分不清，所以都留着/ : /That cannot be told, so nothing was deleted/).test(text) || (zh ? /另外转好/ : /converted elsewhere/).test(text))) wrong('promises that there is another copy of a movie that was left');
    // the folder may have movies of the user: nobody is told to delete by the looks
    if (half && (zh ? /MOV、没有同名|没有同名照片的/ : /any MOV without/).test(text)) wrong('tells the user to delete movies by their looks');
    if (half !== state.halves.length > 0 || !state.halves.every(h => text.includes(h))) wrong('what it says of half files is not so');
    if (half) { seen[`${state.stage}, half files`] = 1; if ((zh ? /没有留下半截/ : /no half-written files are left/i).test(text)) wrong('says both that there are half files and that there are none'); }
  }
  // that they cannot be read is not said to be damage, and there is a way to go on
  if (state.stop === 'dest_gone' && !(zh ? /网络断了/ : /the network down/).test(text)) wrong('does not say that it may be the network');
  if (state.stop === 'dest_unread') { seen.dest_unread = 1; if (!(zh ? /现在看不了/ : /cannot be read now/).test(text) || !(zh ? /不是说新文件坏了/ : /does not mean that the files are damaged/).test(text) || (zh ? /核对不上|放新文件的地方不见了/ : /not confirmed|folder is gone/).test(text) || !['start', 'here'].every(a => p.acts.includes(a))) wrong('does not say that the new files cannot be read, or no way to go on'); if (!text.includes(st.shut)) wrong(`does not say where: ${st.shut}`); }
  // only the book cannot be read: not the disk, not the new files; which file, what to do, what that may cost, and a way without it
  if (state.stop === 'book_unread' || state.import.error === 'book' && !win) {
    const stopped = state.stop === 'book_unread';
    seen[stopped ? 'book_unread' : 'finished, book'] = 1;
    if (!/\.stillmoves-imported$/.test(st.shut) || !text.includes(st.shut)) wrong(`does not say which file: ${st.shut}`);
    if (!(zh ? /记着哪些已放进“照片”的文件读不了/ : /file that notes what is in Photos cannot be read/).test(text) || !(zh ? /不是新文件坏了/ : /new files are not the problem/).test(text) || !(zh ? /移走的话，以前放过的可能会再放一遍/ : /what was added before may be added again/).test(text)) wrong('does not say what is wrong with the book, or what to do');
    if ((zh ? /新文件现在看不了|网络断开|网络断了/ : /new files cannot be read|network/).test(text)) wrong('blames the disk or the new files for the book');
    if (!(stopped ? ['start', 'keep', 'here'] : ['import']).every(a => p.acts.includes(a))) wrong('no way on, or no way without Photos');
    const still = (zh ? /能移的原片还是会/ : /can be moved still go to/).test(text);
    if (stopped && still !== (state.plan.trash && !state.ended && T.to_move + T.not_in_photos > 0)) wrong('what it says of the originals if the files stay in the folder is not so');
    if (still) seen['book_unread, originals still go'] = 1;
    if (still && !T.to_move) seen['book_unread, all for iPhone'] = 1;
  }
  if (state.stop === 'source_denied') { seen.source_denied = 1; if (!(zh ? /看不了/ : /cannot be looked at/).test(text) || (zh ? /拔掉|不见了/ : /unplugged|are gone/).test(text) || !p.acts.includes('here')) wrong('does not say that the originals cannot be looked at, or no way out'); if (!text.includes(st.shut ?? st.source)) wrong(`does not say where: ${st.shut}`); if (st.shut) seen['source_denied, which folder'] = 1; }
  // what is said before starting, and what then happened
  if (then) {
    seen.before = (seen.before ?? 0) + 1;
    const d = (p.dialog ?? '').replace(/\s+/g, ' '), get = re => +(d.match(re)?.[1] ?? 0), none = zh ? /这批的原片都会留下/ : /[Aa]ll originals of this batch will stay/;
    const most = get(zh ? /最多移走 (\d+) 张/ : /At most (\d+) photos? moved/), stay = get(zh ? /一定留下 (\d+) 张/ : /(\d+) photos? always stays?/);
    const lose = get(zh ? /(\d+) 张会丢东西/ : /(\d+) loses? something/), share = get(zh ? /(\d+) 张和别的照片共用/ : /(\d+) shares? /);
    if (most + stay !== T.total) wrong(`at most ${most} and ${stay} for certain are not ${T.total}: ${d}`);
    if (most !== then.moved || stay !== then.stayed) wrong(`said ${most} and ${stay}, but ${then.moved} moved and ${then.stayed} stayed`);
    if (lose !== (then.by.lost ?? 0) || share !== (then.by.shared ?? 0)) wrong(`said ${lose} lose and ${share} share, but ${JSON.stringify(then.by)}`);
    // what was left out from the start, such as files that were not copied completely
    const out = T.before - (T.before_by.coming ?? 0), left = get(zh ? /(?:没拷完或有别的问题|有问题)的 (\d+) 个，这次不转/ : /(\d+) (?:incomplete or with another problem|with a problem), not converted/);
    if (left !== out) wrong(`${out} have a problem, but it says ${left}: ${d}`);
    if (out) seen['before, some with a problem'] = 1;
    if (none.test(d) !== !then.moved || none.test(text) !== !then.moved) wrong('all stay, or not? ' + d);
    // the trash is only called too small where it is
    const says = zh ? { enough: /回收站放得下/, tight: /可能不够放/, off: /设成了直接删除/, unknown: /每移一张以前都会查/ } : { enough: /has room for them now/, tight: /may not have room/, off: /set to delete at once/, unknown: /Before each one, the room/ };
    for (const [s, x] of Object.entries(p.space)) for (const [k, re] of Object.entries(says)) if (re.test(x) !== (win && !!then.moved && k === (s === 'null' ? 'unknown' : s))) wrong(`room is ${s}, but it says: ${x}`);
    if (p.buttons.includes('go') !== !!then.moved) wrong('buttons: ' + p.buttons);
    if (stay && !(zh ? new RegExp(`(一定留下 ${stay} 张|都会留下)`) : new RegExp(`(Staying for certain: ${stay} photo|will stay)`)).test(text)) wrong(`the page does not say that ${stay} stay: ${text}`);
  }
  // Do more originals go when the user goes on, or while the work goes on? What it says, and what the engine then did.
  // After “Stop Here” none may go, and it has to say so.
  if (state.plan.trash && state.stage !== 'review') {
    const will = (zh ? /核对过才移|能移的才移|移走能移的原片|能移的原片会移到|正在核对，移走原片|张原片还没移/ : /(?:They|The others) move only after|those that can be moved go only after|move the originals that can be moved|originals that can be moved go to|Checking and moving originals|originals? not (?:completely )?moved yet/i).exec(text)?.[0];
    const stay = (zh ? /你点过“到此为止”，没移的都留着/ : /You chose “Stop Here”, so those that have not moved stay/).test(text);
    if (state.ended && will) wrong(`the user stopped here, but it says “${will}”`);
    if (goes !== undefined) {
      const what = `${state.stage}${state.stage === 'working' ? ' ' + state.live.phase : ''}, ${state.ended ? 'stopped here' : goes ? 'moves' : 'moves nothing'}`;
      seen[what] = (seen[what] ?? 0) + 1;
      // “those that can be moved” is true of none, unless it is certain that nothing moves any more. One that was
      // interrupted may turn out to be gone, so that nothing more moves; until then it is not called untouched.
      const vague = !state.ended && !T.vanished && (/能移的|can be moved/.test(will) || T.cut > 0 && !/张原片还?没移(?!完)|\d originals? not moved/.test(text));
      if (!!will !== goes > 0 && !(vague && !goes)) wrong(`${goes} originals go to the trash after this, but it says ${will ? `“${will}”` : 'nothing of it'}: ${text}`);
      if (stay !== state.ended) wrong(`the user ${state.ended ? 'stopped' : 'did not stop'} here, and it says ${stay ? 'so' : 'nothing of it'}`);
      if (state.stage === 'resume' && (zh ? /这一批选了移走原片/ : /This batch moves originals/).test(text) !== goes > 0 && !(vague && !goes)) wrong(`${goes} originals go to the trash if the user goes on, and there is ${goes ? 'no' : 'a'} warning`);
    } else if (/^(stopped|resume|working)$/.test(state.stage)) wrong('nobody tried what happens when the user goes on');
  }
  // how many will be converted when the user goes on, and how many will not
  if (turns !== undefined) {
    const num = re => +(text.match(re)?.[1] ?? 0), more = num(zh ? /还剩 (\d+) 张/ : /(\d+) photos? left/), not = num(zh ? /另外 (\d+) 张这次先不转/ : /(\d+) other photos? will not be converted/), rest = T.total - T.done - T.failed - turns;
    // what is wrong with the place comes first there, and photos_denied says nothing of it
    if (!/^(photos_denied|dest_.*|disk_full|vanished)$/.test(state.stop) && (more !== turns || not !== rest)) wrong(`says that ${more} are converted next and ${not} are not, really ${turns} and ${rest}`);
    if (T.left && T.not_in_photos && !T.pending && !T.to_move && !state.ended) seen['Photos first, others left'] = (seen['Photos first, others left'] ?? 0) + 1;
    if (rest) seen[`${state.stage}, some wait`] = (seen[`${state.stage}, some wait`] ?? 0) + 1;
  }
  if (state.stop === 'unnoted') {
    seen.unnoted = (seen.unnoted ?? 0) + 1;
    if (T.total === T.done + T.failed && !T.to_move && !T.not_in_photos && !T.vanished) wrong('nothing is open, so there was nothing to note');
    if (!(zh ? /还没停下来.*没能记下/ : /not over yet.*could not be noted/).test(text) || !p.acts.includes('here')) wrong('does not say that stopping here was not noted, or offers no other try');
    // stopped here before, and then something was tried again: that one counts, and only the new one was not noted
    const first = (zh ? /你的选择才算数。.*你点之前，原片一张都不会动。/ : /Your choice counts only once .* No original moves until you click something\./).test(text), again = (zh ? /上次点的“到此为止”还算数，没记下的是这一次/ : /earlier “Stop Here” still counts; only this one could not be noted/).test(text);
    if (first === state.ended || again !== state.ended) wrong(`the user ${state.ended ? 'stopped here before' : 'had not stopped here'}, but it says: ${text}`);
    if (state.ended) seen['unnoted, stopped here before'] = (seen['unnoted, stopped here before'] ?? 0) + 1;
    const others = (zh ? /也可以先换一批/ : /You can also choose others first/).test(text);
    if (p.acts.includes('reset') === T.cut > 0 || others !== p.acts.includes('reset')) wrong('leaving is offered while it is open what became of an original, or the other way round');
    if (T.vanished) seen['unnoted, one is lost'] = (seen['unnoted, one is lost'] ?? 0) + 1;
  }
  // only who has read that it could not be noted, and tries once more, has to be told that nothing changed
  if (p.here && (p.here.true || !!p.here.false !== (state.stop === 'unnoted') || p.here.false && !(zh ? /还是没能记下/ : /still could not be noted/).test(p.here.false))) wrong(`“Stop Here” answers ${JSON.stringify(p.here)}`);
  // the names of new files are what they really are, whatever the program spoke when it made them
  if (state.stage === 'finished' && state.plan.place === 'beside' && T.beside && !state.dests.length) {
    for (const e of ['-照样', '-stillmoves']) if (text.includes(`“${e}”`) !== T.endings.includes(e)) wrong(`the new files have ${T.endings} in the name, but it says: ${text.slice(0, 200)}`);
    if (!T.endings.includes(state.plan.suffix)) seen['names in the other language'] = 1;
  }
  // everything is converted, but not everything is done
  if (/^(stopped|resume)$/.test(state.stage) && T.total === T.done + T.failed) {
    const all = text + ' ' + p.bar, move = zh ? /(\d+) 张原片(?:还)?没移/ : /(\d+) originals? not (?:completely )?moved/, photos = zh ? /(\d+) 张还没放进“照片”/ : /(\d+) photos? not in Photos yet/;
    seen[`${state.stage} after converting`] = (seen[`${state.stage} after converting`] ?? 0) + 1;
    if (all.includes('100%') || new RegExp(`${T.total} / ${T.total}\\b`).test(all)) wrong('looks finished: ' + all);
    if (!/^(vanished|photos_denied)$/.test(state.stop)) for (const [re, n] of [[move, T.to_move], [photos, T.not_in_photos]]) if (+(text.match(re)?.[1] ?? 0) !== n) wrong(`left to do: ${text.match(re)?.[0]}, really ${n}`);
    if (state.stop === 'paused' && T.to_move + T.not_in_photos && !move.test(p.bar) && !photos.test(p.bar)) wrong(`the title only says “${p.bar}”`);
  }
  // the numbers
  if (zh && state.plan.trash && !busy) {
    const num = re => { const m = text.match(re); return m && +m[1]; }, is = (what, got, want) => { if (got !== null && got !== want) wrong(`${what}: ${got}, really ${want}`); };
    const lost = [[/下落不明 (\d+) 张/, /(\d+) 张的原片不在原处，也没法确认/], [/原处的文件变了 (\d+) 张/, /(\d+) 张的原片，原处的文件已经不是/], [/看不到还在不在 (\d+) 张/, /(\d+) 张的原片，看不到/]].reduce((a, [x, y]) => a + (num(x) ?? num(y) ?? 0), 0);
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
      // a place stands on its own, not in the middle of a sentence
      const lines = l.text.split('\n').map(x => x.trim()), of = lists.stays.filter(r => !kind || r.why === kind);
      for (const r of of) for (const f of [...r.detail.split('\n').filter(x => /[\\/]/.test(x)), ...r.went, ...r.made]) { seen.places = 1; if (!lines.includes(f)) wrong(`${act}: ${f} does not stand on its own`); }
      // a single file has no MOV
      of.forEach((r, i) => { const two = /(?<!\.)MOV/.test(l.each[i]); if (/^(refused|path_long|gone)$/.test(r.why)) { seen[`${r.why}, ${r.pair ? 'pair' : 'single'}`] = 1; if (two !== r.pair) wrong(`${act}: ${r.name} is ${r.pair ? 'a pair' : 'a single file'}, but it says: ${l.each[i]}`); } });
      for (const [k, v] of l.chips) { const c = lists.stays.filter(r => r.why === k).length; if (c !== v) wrong(`${act}: ${k} ${v}, really ${c}`); }
    }
    if (list === 'losses' && state.stage !== 'review' && state.plan.trash && !act.endsWith('earlier_spoiled')) {
      const stay = (zh ? /你点过“到此为止”，别的没移的也都留着/ : /You chose “Stop Here”, so the others that have not moved stay too/).test(l.text), move = (zh ? /能移的会照你选的移走/ : /move as you chose, if they can be moved/).test(l.text);
      if (state.ended) seen['losses, stopped here'] = (seen['losses, stopped here'] ?? 0) + 1;
      if (stay !== state.ended || move !== (!state.ended && !T.vanished)) wrong(`${act}: the user ${state.ended ? 'stopped' : 'did not stop'} here, ${T.vanished} are lost, but it says: ${l.text.slice(0, 200)}`);
    }
    if (l.retry && state.stage === 'resume') wrong('offers to try again, which it cannot do now');
    // trying again goes on with moving originals, if that was chosen
    if (list === 'problems') {
      if (l.can !== !!again) wrong(`${act}: can ${l.can ? '' : 'not '}be tried again, but the engine ${again ? 'does' : 'does not'}`);
      // what the engine really did afterwards. Nothing is said if something is lost: that comes first
      const says = { moves: (zh ? /能移的原片也会移到(废纸篓|回收站)/ : /originals that can be moved go to the/).test(l.note), stays: (zh ? /到此为止.*原片也留着/ : /Stop Here.*their originals stay/).test(l.note), others: (zh ? /前面还没移的，能移的也会接着移/ : /So do those that were not moved yet, if they can be/).test(l.note) };
      const quiet = !again || !state.plan.trash || !!T.vanished, really = { moves: !quiet && again.moved > 0, stays: !quiet && !again.moved, others: !quiet && again.others > 0 };
      for (const k of Object.keys(says)) if (really[k]) seen[`${state.stage}, tried again: ${k}`] = (seen[`${state.stage}, tried again: ${k}`] ?? 0) + 1;
      if (JSON.stringify(says) !== JSON.stringify(really)) wrong(`${act}: trying again really did ${JSON.stringify(again)}, but it says “${l.note}”`);
    }
    if (T.failed_by.missing && (zh ? /都还在/ : /all still there/).test(l.why)) wrong(`${act} says “${l.why}”`);
  }
}

/** In the page: draws a list with every reason there is, and measures whether its labels stay in their places. */
async function measure(names, rows) {
  const main = document.querySelector('#main'), nap = () => new Promise(r => setTimeout(r, 0)), out = { wide: 0, tags: 0, wrong: [] };
  await document.fonts.ready;
  for (const view of names) {
    main.querySelector(`[data-act^="${view}"]`).click();
    for (let i = 0; i < 4; i++) await nap();
    // a button may open only some of them
    for (let c; (c = main.querySelector('.rn-chip[aria-pressed="true"]'));) { c.click(); for (let i = 0; i < 4; i++) await nap(); }
    const drawn = main.querySelectorAll('[data-row]').length;
    if (drawn !== rows[view]) out.wrong.push(`${view} at ${innerWidth}: ${drawn} rows, not ${rows[view]}`);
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
  const codes = f => { const s = text.slice(text.indexOf(`function ${f}(code`)); return [...s.slice(0, s.indexOf('\n}')).matchAll(/^    ([a-z_]+): \[/gm)].map(m => m[1]); };
  const at = (i, o) => ({ i, name: `20261224_${100000 + i}.heic`, folder: 'DCIM/Camera/2026 New Zealand', detail: '', retry: true, ...o });
  const by = l => Object.fromEntries(l.map(c => [c, 1])), base = pages.find(p => p.state.stage === 'finished' && p.state.plan.trash).state;
  const [problems, stays, losses, hints] = ['problem', 'stay', 'loss', 'hint'].map(codes);
  if (problems.length < 15 || stays.length < 23 || losses.length < 16 || hints.length < 4) bad.push('the reasons were not found in text.js');
  const T = { ...base.tally, total: 60, done: 40, failed: 20, before: 0, before_by: {}, failed_by: by(problems.filter(c => c !== 'coming')), stayed: 23, stay_by: by(stays), keep: 9, keep_by: by(losses), hinted: 4, hint_by: by(hints), skipped: 1, vanished: 1, minor: 1, to_move: 0 };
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
    const m = await run(`(${measure})(['problems', 'stays', 'losses', 'hints', 'skips'], ${JSON.stringify(Object.fromEntries(Object.entries(lists).map(([k, l]) => [k, l.length])))})`);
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

/** Spaces where nobody sees them are marked, in names, folders and places, and the text itself stays as it is. */
async function spaces(sessionId) {
  const s = (m, p) => send(m, p, sessionId), base = pages.find(p => p.state.stage === 'finished' && p.state.plan.trash && p.state.dests.length).state;
  // name, folder, how many are marked
  const names = [['a.heic ', 'x', 1], ['b .heic', 'x', 1], [' c.heic', 'x /y', 2], ['d  e.heic', 'x', 1], ['f g.heic', 'two words/y', 0], ['h.heic\u3000', 'x', 1], ['i & <b> .heic', '', 1]];
  const stays = names.map(([name, folder], i) => ({ i, name, folder, why: 'lost', detail: '', went: [], made: [], pair: false, retry: false }));
  const dest = '/x/new /in (converted) ';
  for (const zh of [true, false]) {
    const me = ++turn, state = { ...base, zh, os: 'mac', dests: [dest], tally: { ...base.tally, stayed: names.length, stay_by: { lost: names.length } } };
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state, lists: { stays: { rows: stays } }, os: 'mac', zh, me })})` });
    await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
    const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('the names: never ready'); await new Promise(r => setTimeout(r, 20)); }
    const got = await run(`(${async () => {
      const main = document.querySelector('#main'), nap = async () => { for (let i = 0; i < 6; i++) await new Promise(r => setTimeout(r, 0)); };
      await document.fonts.ready;
      const gaps = e => [...e.querySelectorAll('.zy-gap')].map(g => ({ width: g.getBoundingClientRect().width, line: getComputedStyle(g).borderBottomWidth, text: g.textContent }));
      const place = [...main.querySelectorAll('.zy-path')].map(e => ({ text: e.textContent, gaps: gaps(e) }));
      main.querySelector('[data-act="stays"]').click(); await nap();
      return { place, rows: [...main.querySelectorAll('[data-row]')].map(r => ({ name: r.querySelector('.zy-issue__name').textContent, folder: r.querySelector('.zy-issue__dir').textContent, gaps: gaps(r), note: r.querySelector('.zy-gaps')?.innerText ?? '' })) };
    }})()`);
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    if (process.env.STILLMOVES_SHOT) for (const [k, theme] of ['day', 'night'].entries()) { await run(`document.documentElement.dataset.theme = '${theme}'`); fs.writeFileSync(`${process.env.STILLMOVES_SHOT}-${zh ? 'zh' : 'en'}-${k}.png`, Buffer.from((await s('Page.captureScreenshot')).data, 'base64')); }
    const visible = g => g.width >= 5 && parseFloat(g.line) >= 1.5, p = got.place.find(x => x.text === dest);
    if (!p || p.gaps.length !== 2 || !p.gaps.every(visible)) bad.push(`spaces in a place: ${JSON.stringify(got.place)}`);
    names.forEach(([name, folder, n], i) => {
      const r = got.rows[i];
      if (r.name !== name || r.folder !== folder) bad.push(`“${name}” in “${folder}” is shown as ${JSON.stringify(r)}`);
      if (r.gaps.length !== n || !r.gaps.every(visible) || !!r.note !== n > 0) bad.push(`${n} spaces to be marked in “${name}” in “${folder}”: ${JSON.stringify(r)}`);
    });
  }
}

/** The list of what is missing is open while the user puts it back: title, rows and choices follow. */
async function comesBack(sessionId) {
  const s = (m, p) => send(m, p, sessionId), of = n => pages.find(p => p.name === n && p.state.stage === 'resume');
  const was = of('killed right after b.MOV / opened again'), now = of('killed right after b.MOV, seen, then put back, new window / opened again');
  for (const zh of [true, false]) {
    const me = ++turn, book = p => Object.fromEntries(Object.entries(p.lists).map(([k, rows]) => [k, { rows }])), st = p => ({ ...p.state, zh, os: 'mac' });
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: st(was), lists: book(was), os: 'mac', zh, me })})` });
    await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
    const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('the list: never ready'); await new Promise(r => setTimeout(r, 20)); }
    const [a, b] = await run(`(${async (book, state) => {
      const main = document.querySelector('#main'), nap = async () => { for (let i = 0; i < 6; i++) await new Promise(r => setTimeout(r, 0)); };
      const see = () => ({ text: main.innerText, rows: main.querySelectorAll('[data-row]').length, pressed: main.querySelectorAll('.rn-chip[aria-pressed="true"]').length, list: !!main.querySelector('#list:not([hidden])') });
      main.querySelector('[data-act="stays:vanished"]').click(); await nap();
      const first = see();
      window.__later(book); window.__take({ payload: state }); await nap();
      return [first, see()];
    }})(${JSON.stringify(book(now))}, ${JSON.stringify(st(now))})`);
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    const lost = zh ? /下落不明/ : /Not accounted for/, back = zh ? /后来看到在原处/ : /Found in place later/;
    if (a.rows !== 1 || !a.list || !lost.test(a.text)) bad.push(`the list of what is missing: ${JSON.stringify(a)}`);
    if (b.rows !== now.lists.stays.length || !b.list || b.pressed || lost.test(b.text) || !back.test(b.text)) bad.push(`the list after it came back: ${JSON.stringify(b)}`);
  }
}

/** The batch of last time takes long to open: the window says so and offers nothing. Then it shows the batch, and what was sent earlier and comes later does not undo that. */
async function opens(sessionId) {
  const s = (m, p) => send(m, p, sessionId), rest = pages.find(p => p.state.stage === 'resume').state;
  for (const zh of [true, false]) for (const os of ['mac', 'win']) {
    const me = ++turn, early = { ...rest, stage: 'opening', zh, os, round: 0, tally: Object.fromEntries(Object.entries(rest.tally).map(([k, v]) => [k, typeof v === 'number' ? 0 : Array.isArray(v) ? [] : v && typeof v === 'object' ? {} : v])), source: '', dests: [] }, late = { ...rest, zh, os, round: 1 };
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: early, lists: {}, os, zh, me })})` });
    await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
    const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('the batch of last time: never ready'); await new Promise(r => setTimeout(r, 20)); }
    const [a, b, c] = await run(`(${async (early, late) => {
      const main = document.querySelector('#main'), nap = async () => { for (let i = 0; i < 6; i++) await new Promise(r => setTimeout(r, 0)); };
      const see = () => ({ text: main.innerText, acts: main.querySelectorAll('[data-act]').length }), all = [see()];
      for (const p of [late, early]) { window.__take({ payload: p }); await nap(); all.push(see()); }
      return all;
    }})(${JSON.stringify(early)}, ${JSON.stringify(late)})`);
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    if (process.env.STILLMOVES_SHOT) { await run(`window.__take({ payload: ${JSON.stringify({ ...early, round: 2 })} })`); fs.writeFileSync(`${process.env.STILLMOVES_SHOT}-opening-${zh}-${os}.png`, Buffer.from((await s('Page.captureScreenshot')).data, 'base64')); }
    if (!(zh ? /正在打开上次那批/ : /Opening the last batch/).test(a.text) || a.acts || /undefined|null/.test(a.text)) bad.push(`while the last batch is opened: ${JSON.stringify(a)}`);
    if (!b.acts || b.text === a.text) bad.push(`the last batch is open: ${JSON.stringify(b)}`);
    if (c.text !== b.text) bad.push(`an old word came late: ${JSON.stringify(c)}`);
  }
}

/** A disk does not answer, or cannot be reached: what the window says then, and that it says something else once that is over. */
async function silence(sessionId) {
  const s = (m, p) => send(m, p, sessionId), of = stage => pages.find(p => p.state.stage === stage).state;
  for (const zh of [true, false]) for (const os of ['mac', 'win']) {
    const me = ++turn, start = { ...of('review'), zh, os, round: 0 };
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: start, lists: {}, os, zh, me })})` });
    await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
    const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('silence: never ready'); await new Promise(r => setTimeout(r, 20)); }
    const show = (state, drag = null) => run(`(${async (state, drag) => {
      window.__drag({ payload: null }); window.__take({ payload: state }); window.__drag({ payload: drag });
      for (let i = 0; i < 4; i++) await new Promise(r => setTimeout(r, 0));
      const main = document.querySelector('#main');
      return { text: main.innerText, acts: [...main.querySelectorAll('[data-act]')].map(b => b.dataset.act), off: [...main.querySelectorAll('[data-act][disabled]')].map(b => b.dataset.act) };
    }})(${JSON.stringify({ ...state, zh, os, round: 1 })}, ${JSON.stringify(drag)})`);
    const shot = async name => { if (process.env.STILLMOVES_SHOT) fs.writeFileSync(`${process.env.STILLMOVES_SHOT}-${name}-${zh}-${os}.png`, Buffer.from((await s('Page.captureScreenshot')).data, 'base64')); };
    const must = (what, got, yes, no = []) => {
      for (const x of yes) if (!x.test(got.text)) bad.push(`${what} (${zh ? 'zh' : 'en'}, ${os}) does not say ${x}: ${got.text}`);
      for (const x of [/undefined|null|NaN/].concat(no)) if (x.test(got.text)) bad.push(`${what} (${zh ? 'zh' : 'en'}, ${os}) says ${x}: ${got.text}`);
      count++;
    };
    const leaving = await show({ ...of('resume'), stage: 'leaving' });
    must('leaving', leaving, zh ? [/正在收尾/, /照原样留着/] : [/Finishing up/, /stays as it was/]);
    if (leaving.acts.length) bad.push(`leaving offers ${leaving.acts}`);
    // a disk does not answer: every page that waits says for which, for how long and what can be done, and nothing that is not true then
    const one = { folders: ['/x/Net/in'], secs: 37 }, two = { folders: ['/x/in', '/x/Net/in'], secs: 37 };
    const note = zh ? /没有回应[^]*\/x\/Net\/in[^]*已经等了 37 秒。看看网络、插头和电源[^]*自己接着来[^]*等系统自己放弃/ : /not answer[^]*\/x\/Net\/in[^]*Waiting for 37 s\. Check the network[^]*by itself[^]*only the system can give up/;
    const soon = zh ? /马上|可以直接关窗口|等手上这几张/ : /You can just close|Finishing the current|Stopping after|right away/, silent = zh ? /没有回应|系统放弃/ : /does not answer|give up/;
    const works = of('working'), import_ = { ...of('finished'), import: { ...of('finished').import, running: true, error: null, done: 1, total: 3 } };
    const held = { working: works, closing: { ...works, closing: true }, scanning: { ...of('review'), stage: 'scanning' }, opening: { ...of('resume'), stage: 'opening' }, leaving: { ...of('resume'), stage: 'leaving' }, ...(os === 'mac' ? { importing: import_ } : {}) };
    for (const [name, state] of Object.entries(held)) for (const waiting of [one, two]) {
      must(`${name}, a disk is silent`, await show({ ...state, waiting }), [note, zh ? /可能要好几分钟，有时更久/ : /several minutes, sometimes longer/, waiting === two ? (zh ? /这两个文件夹里，有一个/ : /One of these two/) : (zh ? /这个文件夹没有回应/ : /This folder does not/)], name === 'working' || name === 'closing' ? [soon] : []);
      if (waiting === one) await shot(`silent-${name}`);
      if (!/opening|leaving/.test(name)) must(`${name}, it answers again`, await show({ ...state, waiting: null }), [], [silent]);
    }
    must('closing waits for a disk', await show({ ...works, closing: true, waiting: one }), [zh ? /要等它有回应，或者系统放弃，才能关/ : /can close once that folder answers/]);
    must('closing', await show({ ...works, closing: true, waiting: null }), [zh ? /等手上这几张收尾，然后就关/ : /Finishing the current files, then closing/], [/马上/]);
    await show({ ...works, waiting: one });
    await run(`document.querySelector('[data-act="pause"]').click()`);
    must('pausing waits for a disk', await show({ ...works, waiting: one }), [zh ? /要等它有回应，或者系统放弃，才能停/ : /can stop once that folder answers/], [soon]);
    must('pausing', await show({ ...works, waiting: null }), [zh ? /等手上这几张弄完就停/ : /Stopping after the current files/], [silent]);
    await show({ ...of('review') });
    for (const [d, zhs, ens] of [[{ all: 3, folders: null }, /拖进来 3 样东西。/, /^3 things\. It/m], [{ all: 1, folders: null }, /1 样东西/, /^one thing\. It/m], [{ all: 3, folders: 1 }, /1 个文件夹、2 个文件/, /1 folder and 2 files/], [{ all: 2, folders: 2 }, /拖进来 2 个文件夹。/, /^2 folders\. It/m]])
      must(`${JSON.stringify(d)} is held over it`, await show(of('review'), d), [zh ? zhs : ens]);
    // a movie that may be half a result is not nothing
    for (const unsure of [[], ['/x/Net/a.MOV']]) {
      const none = zh ? /没有留下半截/ : /no half-written files are left/i, movie = zh ? /旁边没有照片，照样没动/ : /next to it and was left alone/;
      must(`${unsure.length} movies left`, await show({ ...of('stopped'), stop: 'dest_denied', halves: [], unsure }), [unsure.length ? movie : none], [unsure.length ? none : movie]);
    }
    // “Convert” cannot be clicked: that is never without a reason, and it is over once the disk is there
    const fine = { path: '/x/in (new)', parent: null, problem: null, at: null, free: 1 << 30, need: 1 << 20 }, review = of('review');
    const why = { waiting: zh ? /还不能开始。正在等 .*Net.* 回应/ : /cannot start yet\. Waiting for .*Net.* to answer/, away: zh ? /还不能开始。现在找不到 .*Net/ : /cannot start yet\. .*Net.* cannot be found now/, crowded: zh ? /还不能开始。还没能去看这个地方：好几个别的文件夹一直没有回应，最早的是 .*Net/ : /cannot start yet\. This place has not been looked at yet: several other folders do not answer, the first of them is .*Net/, denied: zh ? /还不能开始。.*Net.* 写不进去/ : /cannot start yet\. Nothing can be written to .*Net/ };
    for (const place of os === 'mac' ? ['folder', 'beside', 'library'] : ['folder', 'beside']) for (const parent of [null, '/x/Net']) {
      const plan = { ...review.plan, place, trash: false }, base = { ...review, place, plan, photos: 'yes' };
      for (const [problem, says] of Object.entries(why)) {
        const p = await show({ ...base, dest: { ...fine, path: /waiting|crowded/.test(problem) ? '' : '/x/Net/in', parent, problem, at: '/x/Net' } });
        must(`${place}, ${problem}`, p, [says]);
        await shot(`${place}-${problem}`);
        if (!p.off.includes('start')) bad.push(`${place}, ${problem}: it can be started`);
      }
      const p = await show({ ...base, dest: { ...fine, parent } });
      must(`${place}, there again`, p, [], [zh ? /还不能开始|找不到|写不进去|没能去看/ : /cannot start yet|cannot be found|Nothing can be written/]);
      if (p.off.length || !p.acts.includes('start')) bad.push(`${place}: it cannot be started: ${p.off}`);
    }
    if (os === 'mac') for (const [photos, says] of [['asking', zh ? /还不能开始。先答一下系统的问题/ : /cannot start yet\. First answer/], ['no', zh ? /还不能开始。系统没让/ : /cannot start yet\. Photos does not let/]]) {
      const p = await show({ ...review, place: 'library', plan: { ...review.plan, place: 'library' }, photos, dest: fine });
      must(`Photos: ${photos}`, p, [says]);
      if (!p.off.includes('start')) bad.push(`Photos, ${photos}: it can be started`);
    }
    // the dialog is there at once, and fills in what the disks say
    await show({ ...review, dest: { ...fine, parent: '/x/Net' } });
    const dialog = await run(`(${async fine => {
      const nap = async () => { for (let i = 0; i < 4; i++) await new Promise(r => setTimeout(r, 0)); }, box = document.querySelector('#overlay'), out = [];
      const see = () => out.push({ text: box.innerText, off: !!box.querySelector('[data-act="place"]')?.disabled, usual: !!box.querySelector('[data-act="usual"]')?.disabled });
      window.__tries = []; document.querySelector('[data-act="dest"]').click(); await nap(); see();
      const answer = (parent, p) => window.__tries.find(t => t[0] === parent)[1]({ ...fine, parent, ...p });
      answer(null, {}); await nap(); see();
      answer('/x/Net', { problem: 'away', at: '/x/Net' }); await nap(); see();
      window.__tries = []; for (let i = 0; i < 100 && !window.__tries.length; i++) await new Promise(r => setTimeout(r, 50));
      answer('/x/Net', { path: '/x/Net/in' }); await nap(); see();
      box.querySelector('[data-act="close"]').click();
      return out;
    }})(${JSON.stringify(fine)})`);
    const says = zh ? [/正在看能不能放[^]*正在等/, /推荐。[^]*正在等/, /现在找不到/, /放得下/] : [/Looking whether[^]*Waiting for/, /Recommended\.[^]*Waiting for/, /cannot be found now/, /free on that disk/];
    dialog.forEach((d, i) => { must(`the dialog, ${i}`, d, [says[i]]); if (d.off !== i < 3 || d.usual !== i < 1) bad.push(`the dialog, ${i} (${zh}, ${os}): ${JSON.stringify(d)}`); });
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  }
}

/** English that does not go with its number: “1 photos”, “2 photo”, “1 photo stay”, “the 1 that lose”. */
function numbers(text) {
  const nouns = 'photo|original|file|pair|folder|link|movie|path|disk', verbs = 'are|were|have|stay|lose|lack|share|go|need|do';
  const all = [
    new RegExp(`(?<![\\d,./])1 (?:[a-z]+ )?(?:${nouns})s\\b`, 'i'), new RegExp(`(?<![\\d,.])(?:0|[2-9]|\\d\\d+) (?:${nouns})\\b(?!s)`, 'i'),
    new RegExp(`(?<![\\d,./])1 (?:(?:${nouns}) |always |that |for (?:iPhone|Samsung) |already for (?:iPhone|Samsung) |of the new files )*(?:${verbs})\\b`, 'i'),
    /\bthe 1\b (?!skipped)/i, /\bothers? 1\b/i, /\bthese 1\b/i, /  /, /[a-z] \d+ (?:photos?|pairs?)[.,)]/i, /: [^.:]*: [^.:]*: /,
  ];
  // “the last 1 photo” and the like are fine after these
  const fine = /\b(?:of|than|convert|other|to|took|not|see the|move the other|here:|most|certain:|not take|with|the|earlier,|there are|,) \d+ (?:photos?|pairs?)[.,)]/i;
  return all.map(re => text.match(re)?.[0]).filter(m => m && !fine.test(m));
}
/** Chinese that speaks of one as if there were several: “1 张都转好了”, “1 张…它们”, “转好的 0 张都在”. */
function ones(text) {
  const all = [/(?<![\d,./])1 [张对个][^，。；：| ]{0,8}都/, /(?<![\d,./])1 [张对个][^。；|]{0,24}(?:它们|这些)/, /(?<![\d,./])1 张移的时候/, /转好的 0 张/];
  // “1 张丢了一点东西”, and then of all of the kind
  return all.map(re => text.match(re)?.[0]).filter(Boolean);
}
/** Every page of the program, with each of its numbers 0, 1 and 2. */
async function grammar(sessionId, zh) {
  const s = (m, p) => send(m, p, sessionId), out = [], want = { review: 0, working: 0, stopped: 0, resume: 0, finished: 0 };
  const set = (o, n) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, typeof v === 'number' ? n : v && typeof v === 'object' ? set(v, n) : v]));
  const first = (stage, trash) => pages.find(p => p.state.stage === stage && p.state.plan.trash === trash) ?? pages.find(p => p.state.stage === stage), todo = [];
  const some = ['half', 'broken'], makers = { Xiaomi: 1, Google: 1 };
  for (const n of [0, 1, 2]) for (const trash of [true, false]) for (const stage of Object.keys(want)) for (const place of ['folder', 'library', 'beside']) {
    const b = first(stage, trash).state, by = l => Object.fromEntries(l.map(k => [k, n]));
    const T = { ...set(b.tally, n), total: 4 * n, before: 3 * n, makers: Object.fromEntries(Object.keys(makers).map(k => [k, n])), before_by: { ...by(some), coming: n }, failed_by: by(['missing', 'broken']), keep_by: by(['samsung_sound', 'samsung_depth']), hint_by: by(['android_mark_unusual', 'no_capture_time']), stay_by: by(['lost', 'shared', 'gone', 'split', 'vanished', 'altered', 'unseen', 'swapped', 'stopped']) };
    if (!n) for (const k of Object.keys(T)) if (/_by$|makers/.test(k)) T[k] = {};
    const shapes = [T, { ...T, vanished: 0, cut: 0, stay_by: by(['lost', 'stopped']), failed_by: n ? { broken: n } : {} }, { ...T, failed: 0, failed_by: {}, vanished: 0, stay_by: {}, total: 2 * n, to_move: 0 }];
    if (stage === 'review') shapes.push({ ...T, movable: 0 }, { ...T, total: 0 });
    if (stage === 'finished') shapes.push({ ...T, done: 0, failed: n || 1, left: 0 }, { ...T, total: n, before: 0, before_by: {}, failed: 0, failed_by: {}, left: 0, not_in_photos: 0, vanished: 0, cut: 0, stay_by: {}, to_move: 0 });
    if (/stopped|resume/.test(stage)) shapes.push({ ...T, total: 2 * n }, { ...T, total: 2 * n, not_in_photos: 0 });
    for (const t of shapes) for (const stop of stage === 'stopped' ? ['paused', 'disk_full', 'source_gone', 'source_denied', 'journal', 'unnoted', 'dest_gone', 'dest_denied', 'dest_unread', 'book_unread', 'photos_denied', 'vanished'] : [null]) for (const which of stage === 'review' ? ['both', 'iphone', 'samsung'] : ['both']) for (const ended of trash && /working|stopped|resume/.test(stage) ? [false, true] : [false]) {
      todo.push({ ...b, stop, ended, live: set(b.live, n), zh, os: place === 'library' || todo.length % 2 ? 'mac' : 'win', first: [], tally: t, counts: set(b.counts, n), place, plan: { ...b.plan, trash, which, place, album: 'Still Moves' }, dests: ['/x/in (converted)'], import: { ...b.import, running: false, error: null, spoiled: n, refused: n } });
      want[stage]++;
    }
  }
  const me = ++turn, { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${program})(${JSON.stringify({ state: todo[0], lists: {}, os: 'mac', zh, me })})` });
  await s('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/index.html` });
  const run = async expression => { const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
  for (let i = 0; !await run(`window.__ready === ${me}`).catch(() => false); i++) { if (i > 1500) throw new Error('the numbers: never ready'); await new Promise(r => setTimeout(r, 20)); }
  for (let i = 0; i < todo.length; i += 50) {
    out.push(...await run(`(${async states => {
      const main = document.querySelector('#main'), nap = () => new Promise(r => setTimeout(r, 0)), all = [];
      // a full stop at the end of every line, so that two of them are not taken for one sentence
      const words = e => e.innerText.split('\n').map(x => x.trim()).filter(Boolean).join(' | ');
      for (const p of states) {
        window.__take({ payload: p });
        all.push(words(main), document.querySelector('#sub').textContent);
        if (p.stage === 'review' && p.plan.trash && p.tally.total) { main.querySelector('[data-act="start"]')?.click(); await nap(); const d = document.querySelector('#overlay'); all.push(words(d)); d.querySelector('[data-act="close"]')?.click(); }
      }
      return all;
    }})(${JSON.stringify(todo.slice(i, i + 50))})`));
  }
  await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  const texts = [...new Set(out)];
  if (process.env.STILLMOVES_WORDS) fs.writeFileSync(process.env.STILLMOVES_WORDS + (zh ? '.zh' : ''), texts.join('\n'));
  const odd = new Map();
  for (const x of texts) for (const m of (zh ? ones : numbers)(x)) odd.set(m, x.slice(Math.max(0, x.indexOf(m) - 60), x.indexOf(m) + 80));
  for (const [m, x] of odd) bad.push(`the number does not go with the words: “${m}” in “${x}”`);
  return texts.length;
}

let count = 0, tags = 0, words = 0;
// at work, many batches look the same
const alike = new Set(), rest = pages.filter(({ state: { ran_ms, scan_ms, source, dests, live: { ms, bytes, current, ...live }, ...state }, goes }) => {
  const k = JSON.stringify([state, live, goes]);
  return state.stage !== 'working' || !alike.has(k) && alike.add(k);
});
const jobs = rest.flatMap(p => [[true, false], [true, true], [false, false]].map(([zh, win]) => [p, zh, win]));
// Photos is only on the Mac
const todo = jobs.filter(([p, , win]) => !win || p.state.plan.place !== 'library');
try {
  tags = await layout(await tab());
  words = await grammar(await tab(), false) + await grammar(await tab(), true);
  await spaces(await tab());
  await comesBack(await tab());
  await opens(await tab());
  await silence(await tab());
  await Promise.all(Array.from({ length: 4 }, async () => { const t = await tab(); for (let j; (j = todo.shift());) { await look(t, ...j); count++; } }));
} finally {
  const over = new Promise(ok => browser.on('exit', ok));
  ws.close(); browser.kill(); await over; server.close();
  fs.rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}

// what has to have been tried, or the checks above mean nothing
for (const need of ['source_denied', 'dest_unread', 'book_unread', 'book_unread, originals still go', 'book_unread, all for iPhone', 'finished, book', 'finished, half files', 'finished, temporary files', 'stopped, temporary files', 'stopped, half files', 'finished, movies left', 'source_denied, which folder', 'before, some with a problem', 'names in the other language', 'places', 'refused, single', 'path_long, single', 'gone, single', 'resume says back', 'stopped says back', 'finished says back', 'resume says unclear', 'finished says unclear', 'resume, one is cut off', 'stopped, one is cut off', 'only the one that is cut off', 'swapped', 'finished says vanished', 'resume says vanished', 'finished says altered', 'resume says altered', 'finished says unseen', 'stopped says altered', 'stopped says unseen', 'altered, and its movie went', 'unseen, and its movie went', 'before', 'stopped stays:vanished', 'finished stays:vanished', 'resume stays:vanished', 'finished stays:split', 'stopped stays:split', 'resume stays:split', 'resume problems', 'finished new', 'finished reveal', 'finished, tried again: moves', 'finished, tried again: stays', 'finished, tried again: others', 'stopped, tried again: others', 'stopped after converting', 'resume after converting', 'stopped, stopped here', 'resume, stopped here', 'working convert, stopped here', 'working import, stopped here', 'stopped, moves', 'resume, moves', 'working convert, moves', 'working import, moves', 'working move, moves', 'stopped, moves nothing', 'resume, moves nothing', 'stopped, some wait', 'resume, some wait', 'losses, stopped here', 'unnoted', 'unnoted, stopped here before', 'unnoted, one is lost', 'Photos first, others left']) if (!seen[need]) bad.push(`never tried: ${need}`);
console.log(`${pages.length} endings, ${count} pages, ${tags} labels measured, ${words} texts with numbers, lists opened: ${Object.entries(seen).map(x => x.join(' ')).join(', ')}`);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
