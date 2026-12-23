#!/usr/bin/env node
// Opens the built Windows app and looks into its window: does the page know that it is on Windows, and does it start
// in the right language and colours? A small script handed to WebView2 tells it so (`window` in src-tauri/src/main.rs),
// and nothing short of a real window shows whether that arrived in time.
// usage: node scripts/check-window.mjs PATH/TO/still-moves.exe [PORT]     Windows only; the app must not be open already
// PORT is only for administrators. Run by one, WebView2 ignores what this script asks for and opens a debugging port
// only if a policy of the machine says so, as desktop.yml sets it on GitHub's. Then this is the port in that policy.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';

const exe = path.resolve(process.argv[2] ?? 'target/release/still-moves.exe'), given = process.argv[3];
const nap = ms => new Promise(r => setTimeout(r, ms));
const bad = [];

const free = () => new Promise((ok, no) => {
  const s = net.createServer().on('error', no).listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)); });
});
const answers = port => fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1000) }).then(() => true, () => false);

/** What `p` brings, if it brings it soon: a page that hangs never answers. */
function soon(what, p) {
  let t;
  const late = new Promise((_, no) => { t = setTimeout(() => no(new Error(`no answer to ${what} in 20 seconds`)), 20_000); });
  return Promise.race([p, late]).finally(() => clearTimeout(t));
}

async function until(what, app, f) {
  for (const end = Date.now() + 60_000; Date.now() < end; await nap(100)) {
    if (app.exitCode !== null) throw new Error(`the app ended by itself (${app.exitCode}). Is it already open? Is WebView2 there?`);
    const v = await f();
    if (v) return v;
  }
  throw new Error('waited a minute for ' + what);
}

/** A connection to the page, over the debugging port of WebView2. */
async function connect(app, port) {
  const url = await until(`the window at port ${port}. If this is run by an administrator, see the top of this script`, app, async () => {
    try {
      const all = await (await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(2000) })).json();
      return all.find(t => t.type === 'page' && t.url.startsWith('http://tauri.localhost'))?.webSocketDebuggerUrl;
    } catch { return null; }
  });
  const ws = new WebSocket(url), waiting = new Map(), errors = [];
  const lost = new Promise((_, no) => { ws.onclose = ws.onerror = () => no(new Error('lost the connection to the page')); });
  lost.catch(() => {}); // nobody has to be waiting when it happens
  await soon('the first call', Promise.race([lost, new Promise(ok => { ws.onopen = ok; })]));
  ws.onmessage = m => {
    const d = JSON.parse(m.data);
    if (d.id) { waiting.get(d.id)?.(d); waiting.delete(d.id); }
    if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text);
  };
  let n = 0;
  const send = (method, params = {}) => soon(method, Promise.race([lost, new Promise(r => {
    waiting.set(++n, r); ws.send(JSON.stringify({ id: n, method, params }));
  })]));
  const ask = async expression => (await send('Runtime.evaluate', { expression, returnByValue: true })).result?.result?.value;
  return { send, ask, errors, close: () => ws.close() };
}

// `zh` is the first thing the page's own scripts set: note what they had to go by at that moment, because language and
// colours are put right later and would hide a late start.
const NOTE = `(() => { let v; Object.defineProperty(window, 'zh', { configurable: true, get: () => v, set(x) {
  const d = document.documentElement; window.atFirst ??= { os: d.dataset.os, lang: d.lang, theme: d.dataset.theme }; v = x; } }); })()`;
const DRAWN = `!!document.querySelector('#bar')?.firstElementChild && !!document.querySelector('#main')?.innerText`;

/** Opens the app once. False if there was no looking into it. */
async function look(lang, theme) {
  const wrong = t => bad.push(`${lang}, ${theme}: ${t}`);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'stillmoves-window-')), port = given ?? await free();
  let app, gone, page;
  try {
    fs.writeFileSync(path.join(dir, 'settings.json'), JSON.stringify({ lang, theme }));
    app = spawn(exe, { stdio: 'ignore', env: { ...process.env, STILLMOVES_STATE_DIR: dir, ...!given && {
      WEBVIEW2_USER_DATA_FOLDER: path.join(dir, 'web'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=' + port,
    } } });
    gone = new Promise(r => { app.once('exit', r); app.once('error', r); });
    page = await connect(app, port);
    await until('the page', app, () => page.ask(DRAWN));
    if (await page.ask('MAC') !== false) wrong('the first start shows the Mac version');
    await page.send('Runtime.enable'); await page.send('Page.enable');
    await page.send('Page.addScriptToEvaluateOnNewDocument', { source: NOTE });
    await page.send('Page.reload');
    await until('the page to come back', app, () => page.ask(`!!window.atFirst && ${DRAWN}`));
    const got = await page.ask('({ ...window.atFirst, mac: MAC, menus: document.querySelectorAll(".zy-menubar__btn").length })');
    const want = { os: 'win', lang: lang === 'zh' ? 'zh-CN' : 'en', theme, mac: false, menus: 4 };
    for (const k of Object.keys(want)) if (got?.[k] !== want[k]) wrong(`${k} is ${got?.[k]}, not ${want[k]}`);
    for (const e of page.errors) wrong('the page fails with ' + e.split('\n')[0]);
    return true;
  } catch (e) {
    wrong(e.message);
    return false;
  } finally {
    page?.close();
    app?.kill();
    await gone;
    // the browser outlives the app for a moment, and with it the port and the files
    for (let i = 0; i < 60 && await answers(port); i++) await nap(100);
    for (let i = 0; i < 60; i++) try { fs.rmSync(dir, { recursive: true, force: true }); break; } catch { await nap(100); }
  }
}

const stop = t => { console.error(t); process.exitCode = 2; };
if (process.platform !== 'win32') stop('This check needs Windows.');
else if (!fs.existsSync(exe)) stop('no such program: ' + exe);
else if (given && await answers(given)) stop(`something else is at port ${given}`);
else {
  // a window that cannot be looked into will not open up at the next try either
  all: for (const lang of ['zh', 'en']) for (const theme of ['day', 'night']) if (!await look(lang, theme)) break all;
  if (bad.length) { console.error(bad.join('\n')); process.exitCode = 1; }
  else console.log('The window starts as the Windows version, in both languages, by day and by night.');
}
// Ends by itself once the connections are closed; leaving in the middle of that makes Node fall over on Windows.
setTimeout(() => process.exit(), 10_000).unref();
